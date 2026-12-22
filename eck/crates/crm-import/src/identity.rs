//! `--identity`: who may sign in, from what the API key can read (WP-065b).
//!
//! **What is read.** The `workspaceMember` records (`/graphql`: the record's id, `userId`,
//! `userEmail`), and the roles with their members (`getRoles` of `/metadata`: which role each member
//! has). Nothing else is readable by a key: `currentUser.userWorkspaces` is refused to it, and
//! `userWorkspaceId` is null in every member of `getRoles`, so **the reference's user-workspace id is
//! not imported** (the membership keeps it only when `getRoles` happens to show it) and a membership's
//! id here is its workspace member's id.
//!
//! **What is written.** One user per distinct `userId` (the e-mail lower-cased) **with no password**,
//! one membership per member record, the role of each member, and the identity mark; all of it in
//! one transaction (`AuthStore::replace_identity`). A password is never imported - not read, not
//! asked for, not stored; passwords enter the store only through `eck-crm user set-password`.
//!
//! **`--verify`** reads the same two sources again and compares them with the store: the number of
//! users and of memberships, every member's user and e-mail, and every member's role.

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use anyhow::{anyhow, bail, Result};
use crm_auth::{MembershipId, RoleId, StoredMembership, Timestamp, UserId, WorkspaceId};
use crm_store::{
    normalise_email, AuthStore, IdentityImport, IdentityWritten, ImportedUser, MembershipRecord,
};
use serde_json::{json, Map, Value};

use crate::api::{Endpoint, TwentyApi};
use crate::fetch::data_of;

/// The `workspaceMember` records, a page at a time (`userId` is a system field; a key may select it).
pub const MEMBERS_QUERY: &str = "query IdentityMembers($after: String) { workspaceMembers(first: 60, after: $after) { totalCount edges { node { id userId userEmail } } pageInfo { hasNextPage endCursor } } }";

/// The roles and the members each one has.
pub const ROLES_QUERY: &str = "query IdentityRoles { getRoles { id label canBeAssignedToUsers workspaceMembers { id userId userEmail userWorkspaceId } } }";

/// What the login page needs of the workspace: public data, asked of the reference without a credential's help.
pub const PUBLIC_QUERY: &str = "query IdentityPublic($origin: String!) { getPublicWorkspaceDataByDomain(origin: $origin) { id logo displayName accentColor uiScale authProviders { sso { id name type status issuer } google magicLink password microsoft } authBypassProviders { google password microsoft } } }";

/// A `workspaceMember` record, as far as identity reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberRecord {
    pub id: String,
    pub user_id: Option<String>,
    pub email: Option<String>,
}

/// A member as a role lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleMember {
    pub id: String,
    pub user_id: Option<String>,
    pub email: Option<String>,
    pub user_workspace_id: Option<String>,
}

/// A role and its members.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleInfo {
    pub id: String,
    pub label: String,
    pub members: Vec<RoleMember>,
}

/// What one pass over the API read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityFetch {
    pub members: Vec<MemberRecord>,
    /// `totalCount` of the first page of the records.
    pub total: Option<u64>,
    pub roles: Vec<RoleInfo>,
    /// The public data of the workspace (`id` is the workspace's; not `workspaceUrls`).
    pub public_workspace: Map<String, Value>,
    pub requests: u64,
}

fn text(node: &Value, name: &str) -> Option<String> {
    node.get(name)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .filter(|s| !s.is_empty())
}

/// Reads the members, the roles and the workspace's public data. `origin` is what the public question
/// names (the reference answers the same for any origin of its single workspace).
pub async fn fetch_identity(api: &dyn TwentyApi, origin: &str) -> Result<IdentityFetch> {
    let mut requests = 0u64;
    let mut members = Vec::new();
    let mut total = None;
    let mut after = Value::Null;
    loop {
        requests += 1;
        let body = api
            .post(Endpoint::Graphql, MEMBERS_QUERY, json!({ "after": after }))
            .await?;
        let data = data_of(&body, "workspaceMembers")?;
        let connection = data
            .get("workspaceMembers")
            .ok_or_else(|| anyhow!("workspaceMembers: the answer has no such key"))?;
        if total.is_none() {
            total = connection.get("totalCount").and_then(Value::as_u64);
        }
        let edges = connection
            .get("edges")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("workspaceMembers: no edges"))?;
        for edge in edges {
            let node = edge.get("node").unwrap_or(&Value::Null);
            members.push(MemberRecord {
                id: text(node, "id").ok_or_else(|| anyhow!("a workspace member has no id"))?,
                user_id: text(node, "userId"),
                email: text(node, "userEmail"),
            });
        }
        let page = connection.get("pageInfo");
        let more = page
            .and_then(|p| p.get("hasNextPage"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let cursor = page
            .and_then(|p| p.get("endCursor"))
            .cloned()
            .unwrap_or(Value::Null);
        if !more {
            break;
        }
        if cursor.is_null() || cursor == after || edges.is_empty() {
            bail!("workspaceMembers: the server says there is a next page but gives no new cursor");
        }
        after = cursor;
    }

    requests += 1;
    let body = api.post(Endpoint::Metadata, ROLES_QUERY, json!({})).await?;
    let data = data_of(&body, "getRoles")?;
    let mut roles = Vec::new();
    for role in data
        .get("getRoles")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("getRoles: the answer is not a list"))?
    {
        roles.push(RoleInfo {
            id: text(role, "id").ok_or_else(|| anyhow!("a role has no id"))?,
            label: text(role, "label").unwrap_or_default(),
            members: role
                .get("workspaceMembers")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .map(|m| {
                            Ok(RoleMember {
                                id: text(m, "id")
                                    .ok_or_else(|| anyhow!("a role lists a member with no id"))?,
                                user_id: text(m, "userId"),
                                email: text(m, "userEmail"),
                                user_workspace_id: text(m, "userWorkspaceId"),
                            })
                        })
                        .collect::<Result<Vec<_>>>()
                })
                .transpose()?
                .unwrap_or_default(),
        });
    }
    requests += 1;
    let body = api
        .post(
            Endpoint::Metadata,
            PUBLIC_QUERY,
            json!({ "origin": origin }),
        )
        .await?;
    let data = data_of(&body, "getPublicWorkspaceDataByDomain")?;
    let Some(Value::Object(public)) = data.get("getPublicWorkspaceDataByDomain") else {
        bail!("getPublicWorkspaceDataByDomain: the answer is not an object");
    };
    Ok(IdentityFetch {
        members,
        total,
        roles,
        public_workspace: public.clone(),
        requests,
    })
}

/// What the fetch says, before it is written: counts that the report shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IdentityFacts {
    pub members: usize,
    pub users: usize,
    pub roles: usize,
    /// Members with no e-mail or no user id: not imported (they cannot sign in).
    pub skipped: usize,
    /// Members that no role lists.
    pub without_role: usize,
    /// Members whose user-workspace id a role shows.
    pub with_user_workspace_id: usize,
}

/// The import the fetch makes, or the reason there is none (a role listing a member the records do not,
/// a member in two roles, two users with one e-mail, one user id with two e-mails).
pub fn build_import(
    fetch: &IdentityFetch,
    workspace: &WorkspaceId,
    reference: &str,
    source: &str,
    at: &str,
) -> Result<(IdentityImport, IdentityFacts)> {
    let mut facts = IdentityFacts {
        members: fetch.members.len(),
        roles: fetch.roles.len(),
        ..IdentityFacts::default()
    };
    // member id -> (role id, what the role shows of the member)
    let mut role_of: BTreeMap<&str, (&str, &RoleMember)> = BTreeMap::new();
    for role in &fetch.roles {
        for member in &role.members {
            if let Some((other, _)) = role_of.insert(member.id.as_str(), (role.id.as_str(), member))
            {
                bail!(
                    "member {} is in two roles ({other} and {}): not an import this code can make",
                    member.id,
                    role.id
                );
            }
        }
    }
    let known: BTreeSet<&str> = fetch.members.iter().map(|m| m.id.as_str()).collect();
    if let Some(stranger) = role_of.keys().find(|id| !known.contains(**id)) {
        bail!("a role lists the member {stranger}, whom the workspace member records do not");
    }
    let mut users: BTreeMap<String, String> = BTreeMap::new();
    let mut memberships = Vec::new();
    let mut seen_members = BTreeSet::new();
    for member in &fetch.members {
        if !seen_members.insert(member.id.as_str()) {
            bail!("the workspace member {} is listed twice", member.id);
        }
        let role = role_of.get(member.id.as_str());
        // the record names the user; the role's listing is the fallback for what the record lacks
        let user_id = member
            .user_id
            .clone()
            .or_else(|| role.and_then(|(_, m)| m.user_id.clone()));
        let email = member
            .email
            .clone()
            .or_else(|| role.and_then(|(_, m)| m.email.clone()))
            .map(|e| normalise_email(&e));
        let (Some(user_id), Some(email)) = (user_id, email) else {
            facts.skipped += 1;
            continue;
        };
        match users.get(&user_id) {
            Some(known) if *known != email => {
                bail!("the user {user_id} has two e-mail addresses in the members' records")
            }
            _ => {
                users.insert(user_id.clone(), email);
            }
        }
        if role.is_none() {
            facts.without_role += 1;
        }
        let user_workspace_id = role.and_then(|(_, m)| m.user_workspace_id.clone());
        if user_workspace_id.is_some() {
            facts.with_user_workspace_id += 1;
        }
        let bad = |what: &str, id: &str| anyhow!("{what} `{id}` is not an id this store takes");
        memberships.push(MembershipRecord {
            membership: StoredMembership {
                id: MembershipId::new(member.id.clone()).map_err(|_| bad("member", &member.id))?,
                user_id: UserId::new(user_id.clone()).map_err(|_| bad("user", &user_id))?,
                workspace_id: workspace.clone(),
                deleted_at: None,
            },
            user_workspace_id,
            member_id: member.id.clone(),
            role_id: role
                .map(|(r, _)| RoleId::new(r.to_owned()).map_err(|_| bad("role", r)))
                .transpose()?,
        });
    }
    let mut by_email: BTreeMap<&str, &str> = BTreeMap::new();
    for (id, email) in &users {
        if let Some(other) = by_email.insert(email.as_str(), id.as_str()) {
            bail!("the users {other} and {id} share an e-mail address");
        }
    }
    facts.users = users.len();
    let imported_users = users
        .into_iter()
        .map(|(id, email)| {
            Ok(ImportedUser {
                id: UserId::new(id.clone()).map_err(|_| anyhow!("user `{id}` is not an id"))?,
                email,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let since = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    Ok((
        IdentityImport {
            workspace: workspace.clone(),
            users: imported_users,
            memberships,
            roles: fetch.roles.len() as u64,
            public_workspace: fetch.public_workspace.clone(),
            reference: reference.to_owned(),
            source: source.to_owned(),
            at: at.to_owned(),
            at_ms: Timestamp(i64::try_from(since.as_millis()).unwrap_or(i64::MAX)),
        },
        facts,
    ))
}

/// The result of an import.
pub struct IdentityDone {
    pub fetch_requests: u64,
    pub facts: IdentityFacts,
    pub written: IdentityWritten,
    /// The records' `totalCount` against the members read.
    pub count_mismatch: Option<(u64, usize)>,
}

/// Imports the identity: reads, builds, writes.
pub async fn import_identity(
    api: &dyn TwentyApi,
    store: &dyn AuthStore,
    workspace: &WorkspaceId,
    reference: &str,
    source: &str,
    at: &str,
) -> Result<IdentityDone> {
    let fetch = fetch_identity(api, source).await?;
    let count_mismatch = fetch
        .total
        .filter(|t| *t != fetch.members.len() as u64)
        .map(|t| (t, fetch.members.len()));
    let (import, facts) = build_import(&fetch, workspace, reference, source, at)?;
    let written = store.replace_identity(import).await?;
    Ok(IdentityDone {
        fetch_requests: fetch.requests,
        facts,
        written,
        count_mismatch,
    })
}

/// The report of an import.
pub fn identity_report(done: &IdentityDone) -> String {
    let f = &done.facts;
    let w = &done.written;
    let mut out = format!(
        "identity: {} requests; {} workspace members, {} users, {} roles; skipped (no e-mail or user id) {}; \
         members no role lists {}; members whose user-workspace id a role shows {}\n\
         written: users created {}, updated {}, removed {}, unchanged {}; memberships created {}, updated {}, \
         removed {}, unchanged {}; sessions revoked {}\n",
        done.fetch_requests,
        f.members,
        f.users,
        f.roles,
        f.skipped,
        f.without_role,
        f.with_user_workspace_id,
        w.users_created,
        w.users_updated,
        w.users_removed,
        w.users_unchanged,
        w.memberships_created,
        w.memberships_updated,
        w.memberships_removed,
        w.memberships_unchanged,
        w.sessions_revoked,
    );
    if let Some((total, read)) = done.count_mismatch {
        out.push_str(&format!(
            "!! the server counts {total} workspace members, {read} were read\n"
        ));
    }
    out
}

/// The result of a verification.
pub struct IdentityVerified {
    pub fetch_requests: u64,
    pub facts: IdentityFacts,
    pub stored_users: usize,
    pub stored_memberships: usize,
    pub roles_compared: usize,
    pub differences: Vec<String>,
}

/// Reads the same two sources again and compares them with the store: users, memberships, every
/// member's e-mail and role. Returns what differs (empty: nothing).
pub async fn verify_identity(
    api: &dyn TwentyApi,
    store: &dyn AuthStore,
    workspace: &WorkspaceId,
    origin: &str,
    limit: usize,
) -> Result<IdentityVerified> {
    let fetch = fetch_identity(api, origin).await?;
    let (expected, facts) = build_import(&fetch, workspace, "", "http://verify", "")?;
    let mut differences = Vec::new();
    let mut note = |what: String| {
        if differences.len() < limit {
            differences.push(what);
        }
    };
    let live: Vec<_> = store
        .list_users()
        .await?
        .into_iter()
        .filter(|u| u.deleted_at.is_none())
        .collect();
    let stored_memberships = store.memberships_of_workspace(workspace).await?;
    if live.len() != expected.users.len() {
        note(format!(
            "users: the store holds {}, the reference shows {}",
            live.len(),
            expected.users.len()
        ));
    }
    if stored_memberships.len() != expected.memberships.len() {
        note(format!(
            "memberships: the store holds {}, the reference shows {}",
            stored_memberships.len(),
            expected.memberships.len()
        ));
    }
    let stored_by_user: BTreeMap<&str, &str> = live
        .iter()
        .map(|u| (u.id.as_str(), u.email.as_str()))
        .collect();
    for user in &expected.users {
        match stored_by_user.get(user.id.as_str()) {
            None => note(format!("user {}: missing from the store", user.id.as_str())),
            Some(email) if *email != user.email => {
                note(format!("user {}: the e-mail differs", user.id.as_str()))
            }
            Some(_) => {}
        }
    }
    let stored_by_member: BTreeMap<&str, &MembershipRecord> = stored_memberships
        .iter()
        .map(|m| (m.member_id.as_str(), m))
        .collect();
    let mut roles_compared = 0;
    for want in &expected.memberships {
        let Some(have) = stored_by_member.get(want.member_id.as_str()) else {
            note(format!("member {}: missing from the store", want.member_id));
            continue;
        };
        roles_compared += 1;
        if have.role_id != want.role_id {
            note(format!(
                "member {}: the role differs (store {:?}, reference {:?})",
                want.member_id,
                have.role_id.as_ref().map(RoleId::as_str),
                want.role_id.as_ref().map(RoleId::as_str)
            ));
        }
        if have.membership.user_id != want.membership.user_id {
            note(format!("member {}: the user differs", want.member_id));
        }
    }
    let expected_members: BTreeSet<&str> = expected
        .memberships
        .iter()
        .map(|m| m.member_id.as_str())
        .collect();
    for have in &stored_memberships {
        if !expected_members.contains(have.member_id.as_str()) {
            note(format!("member {}: not in the reference", have.member_id));
        }
    }
    match store.read_identity_mark().await? {
        None => note("the store has no identity mark".into()),
        Some(mark) => {
            if mark.public_workspace != expected.public_workspace {
                note("the workspace's public data differ from the mark's".into());
            }
        }
    }
    Ok(IdentityVerified {
        fetch_requests: fetch.requests,
        facts,
        stored_users: live.len(),
        stored_memberships: stored_memberships.len(),
        roles_compared,
        differences,
    })
}

/// The report of a verification.
pub fn identity_verify_report(v: &IdentityVerified) -> String {
    let mut out = format!(
        "identity verify: {} requests; the reference shows {} members, {} users, {} roles; the store holds {} users and {} memberships; \
         roles compared {}; differences {}\n",
        v.fetch_requests,
        v.facts.members,
        v.facts.users,
        v.facts.roles,
        v.stored_users,
        v.stored_memberships,
        v.roles_compared,
        v.differences.len()
    );
    for d in &v.differences {
        out.push_str("  DIFFERENT ");
        out.push_str(d);
        out.push('\n');
    }
    out
}

/// The exit code of an import: 0.
pub fn identity_import_exit_code(_done: &IdentityDone) -> i32 {
    0
}

/// The exit code of a verification: 0 when nothing differs, 1 otherwise.
pub fn identity_verify_exit_code(v: &IdentityVerified) -> i32 {
    i32::from(!v.differences.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: &str, user: Option<&str>, email: Option<&str>) -> MemberRecord {
        MemberRecord {
            id: id.into(),
            user_id: user.map(Into::into),
            email: email.map(Into::into),
        }
    }

    fn role(id: &str, members: &[&str]) -> RoleInfo {
        RoleInfo {
            id: id.into(),
            label: id.into(),
            members: members
                .iter()
                .map(|m| RoleMember {
                    id: (*m).into(),
                    user_id: None,
                    email: None,
                    user_workspace_id: None,
                })
                .collect(),
        }
    }

    fn fetch(members: Vec<MemberRecord>, roles: Vec<RoleInfo>) -> IdentityFetch {
        IdentityFetch {
            total: Some(members.len() as u64),
            members,
            roles,
            public_workspace: Map::new(),
            requests: 2,
        }
    }

    fn build(f: &IdentityFetch) -> Result<(IdentityImport, IdentityFacts)> {
        build_import(
            f,
            &WorkspaceId::new("w").unwrap(),
            "Twenty v2.59.3",
            "http://127.0.0.1:3411",
            "2026-11-20T10:00:00.000000Z",
        )
    }

    #[test]
    fn users_memberships_and_roles_are_made_and_no_password_is_in_them() {
        let f = fetch(
            vec![
                member("m1", Some("u1"), Some("Ann@Example.test")),
                member("m2", Some("u2"), Some("bob@example.test")),
                member("m3", Some("u3"), Some("cy@example.test")),
            ],
            vec![role("r1", &["m1", "m2"]), role("r2", &[])],
        );
        let (import, facts) = build(&f).unwrap();
        assert_eq!(
            (facts.members, facts.users, facts.roles, facts.without_role),
            (3, 3, 2, 1)
        );
        assert_eq!(import.users.len(), 3);
        assert_eq!(import.users[0].email, "ann@example.test");
        let by_member: BTreeMap<&str, Option<&str>> = import
            .memberships
            .iter()
            .map(|m| (m.member_id.as_str(), m.role_id.as_ref().map(RoleId::as_str)))
            .collect();
        assert_eq!(by_member["m1"], Some("r1"));
        assert_eq!(by_member["m3"], None);
        assert!(import
            .memberships
            .iter()
            .all(|m| m.membership.id.as_str() == m.member_id && m.user_workspace_id.is_none()));
    }

    #[test]
    fn a_member_without_an_e_mail_or_a_user_is_skipped_and_counted() {
        let f = fetch(
            vec![
                member("m1", Some("u1"), Some("a@example.test")),
                member("m2", Some("u2"), None),
                member("m3", None, Some("c@example.test")),
            ],
            vec![],
        );
        let (import, facts) = build(&f).unwrap();
        assert_eq!(
            (facts.skipped, import.users.len(), import.memberships.len()),
            (2, 1, 1)
        );
    }

    #[test]
    fn what_cannot_be_imported_is_refused_by_name() {
        // a role lists a member the records do not
        assert!(build(&fetch(
            vec![member("m1", Some("u1"), Some("a@example.test"))],
            vec![role("r1", &["m1", "m9"])]
        ))
        .unwrap_err()
        .to_string()
        .contains("m9"));
        // a member in two roles
        assert!(build(&fetch(
            vec![member("m1", Some("u1"), Some("a@example.test"))],
            vec![role("r1", &["m1"]), role("r2", &["m1"])]
        ))
        .unwrap_err()
        .to_string()
        .contains("two roles"));
        // two users with one e-mail
        assert!(build(&fetch(
            vec![
                member("m1", Some("u1"), Some("a@example.test")),
                member("m2", Some("u2"), Some("A@example.test")),
            ],
            vec![]
        ))
        .unwrap_err()
        .to_string()
        .contains("share an e-mail"));
        // one user, two e-mails
        assert!(build(&fetch(
            vec![
                member("m1", Some("u1"), Some("a@example.test")),
                member("m2", Some("u1"), Some("b@example.test")),
            ],
            vec![]
        ))
        .unwrap_err()
        .to_string()
        .contains("two e-mail"));
    }
}
