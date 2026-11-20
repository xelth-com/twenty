//! [`AuthStore`] on the embedded engine. Read `crate::auth` first: what is stored, why every write
//! takes one lock, and where the compare-and-set writes of `crm-auth` are applied.
//!
//! **Layout.** One table per kind (`crm_auth_*`, `schema.rs`). A row holds the serialised `crm-auth`
//! value in `data` (the crate's own types, so a round trip cannot drift from them) and, beside it, the
//! columns a lookup or a constraint needs (`email_key`, `live_key`, the three secret hashes, ...);
//! both come from one function per kind, so they cannot disagree. A secret is never in a row: the
//! columns and `data` hold hashes.

use std::collections::{HashMap, HashSet};

use crm_auth::{
    record_attempt, ApiKeyId, ApiKeyRevocation, AttemptCounter, LoginTokenConsumption,
    MembershipId, PasswordChange, PasswordHash, PasswordRehash, RoleId, SecretHash,
    SessionRevocation, SessionRotation, SessionTouch, StoredApiKey, StoredLoginToken,
    StoredMembership, StoredSession, StoredUser, ThrottleDecision, ThrottleLimits, ThrottleOutcome,
    Timestamp, UserId, WorkspaceId,
};
use serde::de::DeserializeOwned;
use serde::Serialize;

use super::{abandon, db_error, into_rows, Object, StandaloneStore, SurrealValue, Value};
use crate::auth::{
    normalise_email, AttemptKeys, AuthStore, IdentityImport, IdentityMark, IdentityWritten,
    MembershipRecord, SessionBy,
};
use crate::StoreError;

const USER: &str = "crm_auth_user";
const SESSION: &str = "crm_auth_session";
const LOGIN_TOKEN: &str = "crm_auth_login_token";
const API_KEY: &str = "crm_auth_api_key";

type Tx = surrealdb::method::Transaction<surrealdb::engine::local::Db>;

fn unavailable(what: impl std::fmt::Display) -> StoreError {
    StoreError::Unavailable(format!("identity store: {what}"))
}

/// A `crm-auth` value as the `data` of a row.
fn data_of<T: Serialize>(value: &T) -> Result<Value, StoreError> {
    serde_json::to_value(value)
        .map(SurrealValue::into_value)
        .map_err(|e| unavailable(format!("a value could not be serialised: {e}")))
}

/// The `crm-auth` value in the `data` of a row read back.
fn value_of<T: DeserializeOwned>(row: &Value) -> Result<T, StoreError> {
    let Value::Object(row) = row else {
        return Err(unavailable("a row is not an object"));
    };
    let data = row
        .get("data")
        .cloned()
        .ok_or_else(|| unavailable("a row has no `data`"))?;
    serde_json::from_value(data.into_json_value())
        .map_err(|e| unavailable(format!("a stored value does not load: {e}")))
}

fn row(entries: Vec<(&str, Value)>) -> Value {
    let mut object = Object::new();
    for (name, value) in entries {
        object.insert(name, value);
    }
    Value::Object(object)
}

fn vars(entries: Vec<(&str, Value)>) -> Object {
    let mut object = Object::new();
    for (name, value) in entries {
        object.insert(name, value);
    }
    object
}

fn int(i: i64) -> Value {
    Value::Number(surrealdb::types::Number::Int(i))
}

fn text(s: &str) -> Value {
    Value::String(s.to_string())
}

fn opt_text(value: Option<String>) -> Value {
    value.map_or(Value::Null, Value::String)
}

fn user_row(user: &StoredUser) -> Result<Value, StoreError> {
    Ok(row(vec![
        ("email", text(&user.email)),
        (
            "email_key",
            opt_text(user.deleted_at.is_none().then(|| user.email.clone())),
        ),
        ("data", data_of(user)?),
    ]))
}

fn session_row(session: &StoredSession) -> Result<Value, StoreError> {
    Ok(row(vec![
        ("token_hash", Value::String(session.token_hash.to_hex())),
        ("access_hash", Value::String(session.access_hash.to_hex())),
        ("refresh_hash", Value::String(session.refresh_hash.to_hex())),
        ("user_id", text(session.user_id.as_str())),
        ("workspace_id", text(session.workspace_id.as_str())),
        ("created_at", int(session.created_at.0)),
        ("revoked", Value::Bool(session.revoked_at.is_some())),
        ("data", data_of(session)?),
    ]))
}

fn membership_row(record: &MembershipRecord) -> Result<Value, StoreError> {
    let m = &record.membership;
    let membership = serde_json::to_value(m)
        .map_err(|e| unavailable(format!("a membership could not be serialised: {e}")))?;
    let data = serde_json::json!({
        "membership": membership,
        "user_workspace_id": record.user_workspace_id,
        "member_id": record.member_id,
        "role_id": record.role_id.as_ref().map(RoleId::as_str),
    })
    .into_value();
    Ok(row(vec![
        ("user_id", text(m.user_id.as_str())),
        ("workspace_id", text(m.workspace_id.as_str())),
        ("member_id", text(&record.member_id)),
        (
            "live_key",
            opt_text(
                m.deleted_at
                    .is_none()
                    .then(|| format!("{}|{}", m.user_id.as_str(), m.workspace_id.as_str())),
            ),
        ),
        ("data", data),
    ]))
}

fn membership_of(found: &Value) -> Result<MembershipRecord, StoreError> {
    let Value::Object(found) = found else {
        return Err(unavailable("a membership row is not an object"));
    };
    let data = found
        .get("data")
        .cloned()
        .ok_or_else(|| unavailable("a membership row has no `data`"))?
        .into_json_value();
    let membership: StoredMembership = serde_json::from_value(
        data.get("membership")
            .cloned()
            .ok_or_else(|| unavailable("a membership row has no membership"))?,
    )
    .map_err(|e| unavailable(format!("a stored membership does not load: {e}")))?;
    let field = |name: &str| data.get(name).and_then(|v| v.as_str()).map(str::to_owned);
    Ok(MembershipRecord {
        membership,
        user_workspace_id: field("user_workspace_id"),
        member_id: field("member_id")
            .ok_or_else(|| unavailable("a membership row has no member id"))?,
        role_id: field("role_id")
            .map(RoleId::new)
            .transpose()
            .map_err(|_| unavailable("a stored role id is not an id"))?,
    })
}

fn key_row(key: &StoredApiKey) -> Result<Value, StoreError> {
    Ok(row(vec![
        ("secret_hash", Value::String(key.secret_hash.to_hex())),
        ("created_at", int(key.created_at.0)),
        ("data", data_of(key)?),
    ]))
}

fn login_token_row(token: &StoredLoginToken) -> Result<Value, StoreError> {
    Ok(row(vec![
        ("user_id", text(token.user_id.as_str())),
        ("data", data_of(token)?),
    ]))
}

/// Runs `query` in the transaction and returns the rows of each statement; any statement that failed
/// is an error (a failed statement does not stop the later ones, but the commit would be refused).
async fn exec(tx: &Tx, query: &str, bound: Object) -> Result<Vec<Vec<Value>>, StoreError> {
    let mut results = tx
        .query(query)
        .bind(Value::Object(bound))
        .await
        .map_err(db_error)?;
    let mut out = Vec::new();
    for index in 0..results.num_statements() {
        out.push(into_rows(results.take::<Value>(index).map_err(db_error)?)?);
    }
    Ok(out)
}

async fn first_row(tx: &Tx, query: &str, bound: Object) -> Result<Option<Value>, StoreError> {
    Ok(exec(tx, query, bound)
        .await?
        .into_iter()
        .next()
        .and_then(|rows| rows.into_iter().next()))
}

async fn commit(tx: Tx) -> Result<(), StoreError> {
    tx.commit().await.map(|_| ()).map_err(db_error)
}

/// A row by record id, with its `data` as `T`. The table is one of this file's constants; the key
/// is a binding.
async fn read_by_id<T: DeserializeOwned>(
    tx: &Tx,
    table: &str,
    key: &str,
) -> Result<Option<T>, StoreError> {
    let query = match table {
        USER => "SELECT data FROM type::record('crm_auth_user', $k)",
        SESSION => "SELECT data FROM type::record('crm_auth_session', $k)",
        LOGIN_TOKEN => "SELECT data FROM type::record('crm_auth_login_token', $k)",
        API_KEY => "SELECT data FROM type::record('crm_auth_api_key', $k)",
        _ => return Err(unavailable("a read of an unknown table")),
    };
    match first_row(tx, query, vars(vec![("k", text(key))])).await? {
        Some(found) => Ok(Some(value_of(&found)?)),
        None => Ok(None),
    }
}

impl StandaloneStore {
    /// `begin()` under the auth lock: the guard is returned beside the transaction and is dropped
    /// after it.
    async fn auth_begin(&self) -> Result<(tokio::sync::MutexGuard<'_, ()>, Tx), StoreError> {
        let guard = self.auth_lock.lock().await;
        let tx = self.db.clone().begin().await.map_err(db_error)?;
        Ok((guard, tx))
    }

    /// A read outside any transaction: fixed text, bound values.
    async fn auth_read(&self, query: &str, bound: Object) -> Result<Vec<Value>, StoreError> {
        let mut results = self
            .db
            .query(query)
            .bind(Value::Object(bound))
            .await
            .map_err(db_error)?;
        into_rows(results.take::<Value>(0).map_err(db_error)?)
    }

    async fn auth_values<T: DeserializeOwned>(
        &self,
        query: &str,
        bound: Object,
    ) -> Result<Vec<T>, StoreError> {
        self.auth_read(query, bound)
            .await?
            .iter()
            .map(value_of)
            .collect()
    }

    async fn auth_one<T: DeserializeOwned>(
        &self,
        query: &str,
        bound: Object,
    ) -> Result<Option<T>, StoreError> {
        Ok(self.auth_values(query, bound).await?.into_iter().next())
    }
}

const UPSERT_USER: &str = "UPSERT type::record('crm_auth_user', $k) CONTENT $c RETURN NONE";
const UPSERT_SESSION: &str = "UPSERT type::record('crm_auth_session', $k) CONTENT $c RETURN NONE";
const UPSERT_MEMBERSHIP: &str =
    "UPSERT type::record('crm_auth_membership', $k) CONTENT $c RETURN NONE";
const UPSERT_KEY: &str = "UPSERT type::record('crm_auth_api_key', $k) CONTENT $c RETURN NONE";
const UPSERT_LOGIN_TOKEN: &str =
    "UPSERT type::record('crm_auth_login_token', $k) CONTENT $c RETURN NONE";
const UPSERT_ATTEMPT: &str = "UPSERT type::record('crm_auth_attempt', $k) CONTENT $c RETURN NONE";

async fn put(tx: &Tx, query: &str, key: &str, content: Value) -> Result<(), StoreError> {
    exec(tx, query, vars(vec![("k", text(key)), ("c", content)])).await?;
    Ok(())
}

async fn put_user(tx: &Tx, user: &StoredUser) -> Result<(), StoreError> {
    put(tx, UPSERT_USER, user.id.as_str(), user_row(user)?).await
}

async fn put_session(tx: &Tx, session: &StoredSession) -> Result<(), StoreError> {
    put(
        tx,
        UPSERT_SESSION,
        session.id.as_str(),
        session_row(session)?,
    )
    .await
}

async fn put_membership(tx: &Tx, record: &MembershipRecord) -> Result<(), StoreError> {
    put(
        tx,
        UPSERT_MEMBERSHIP,
        record.membership.id.as_str(),
        membership_row(record)?,
    )
    .await
}

async fn put_key(tx: &Tx, key: &StoredApiKey) -> Result<(), StoreError> {
    put(tx, UPSERT_KEY, key.id.as_str(), key_row(key)?).await
}

async fn put_login_token(tx: &Tx, token: &StoredLoginToken) -> Result<(), StoreError> {
    put(
        tx,
        UPSERT_LOGIN_TOKEN,
        &token.token_hash.to_hex(),
        login_token_row(token)?,
    )
    .await
}

fn counter_of(found: Option<&Value>) -> Result<(Option<AttemptCounter>, u64), StoreError> {
    let Some(Value::Object(found)) = found else {
        return Ok((None, 0));
    };
    let int = |name: &str| -> Result<i64, StoreError> {
        match found.get(name) {
            Some(Value::Number(surrealdb::types::Number::Int(i))) => Ok(*i),
            other => Err(unavailable(format!(
                "an attempt row has no integer {name}: {other:?}"
            ))),
        }
    };
    let count = u32::try_from(int("count")?.max(0)).unwrap_or(u32::MAX);
    let refused = u64::try_from(int("refused")?.max(0)).unwrap_or(0);
    Ok((
        Some(AttemptCounter {
            window_start: Timestamp(int("window_start")?),
            count,
        }),
        refused,
    ))
}

fn counter_row(counter: &AttemptCounter, refused: u64) -> Value {
    row(vec![
        ("window_start", int(counter.window_start.0)),
        ("count", int(i64::from(counter.count))),
        ("refused", int(i64::try_from(refused).unwrap_or(i64::MAX))),
    ])
}

const ATTEMPT_ROW: &str =
    "SELECT window_start, count, refused FROM type::record('crm_auth_attempt', $k)";

fn attempt_keys(keys: &AttemptKeys<'_>) -> Result<(String, String), StoreError> {
    let valid = |s: &str| {
        !s.is_empty()
            && s.len() <= 128
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'.' | b'_' | b'-'))
    };
    if !valid(keys.account) || !valid(keys.address) {
        return Err(StoreError::Invalid(
            "an attempt key is empty, too long or not made of [A-Za-z0-9:._-]".into(),
        ));
    }
    Ok((
        format!("account/{}", keys.account),
        format!("address/{}", keys.address),
    ))
}

/// Commits a transaction whose work succeeded, abandons one whose work failed.
async fn finish<T>(tx: Tx, result: Result<T, StoreError>) -> Result<T, StoreError> {
    match result {
        Ok(value) => {
            commit(tx).await?;
            Ok(value)
        }
        Err(e) => abandon(tx, e).await,
    }
}

/// The write of a rehash, if the user's hash is still `expect`.
async fn rehash_in(
    tx: &Tx,
    rehash: &PasswordRehash,
    expect: &PasswordHash,
) -> Result<bool, StoreError> {
    let Some(mut user) = read_by_id::<StoredUser>(tx, USER, rehash.user_id.as_str()).await? else {
        return Ok(false);
    };
    if user.deleted_at.is_some() || user.password_hash.as_ref() != Some(expect) {
        return Ok(false);
    }
    user.password_hash = Some(rehash.new_hash.clone());
    put_user(tx, &user).await?;
    Ok(true)
}

/// Revokes every live session of a user inside the transaction; the number revoked.
async fn revoke_sessions(tx: &Tx, user: &UserId, at: Timestamp) -> Result<u64, StoreError> {
    let rows = exec(
        tx,
        "SELECT data FROM crm_auth_session WHERE user_id = $u AND revoked = false",
        vars(vec![("u", text(user.as_str()))]),
    )
    .await?
    .into_iter()
    .next()
    .unwrap_or_default();
    let mut revoked = 0;
    for found in &rows {
        let mut session: StoredSession = value_of(found)?;
        let revocation = SessionRevocation {
            session_id: session.id.clone(),
            revoked_at: at,
        };
        if revocation.apply_to(&mut session) {
            put_session(tx, &session).await?;
            revoked += 1;
        }
    }
    Ok(revoked)
}

#[async_trait::async_trait]
impl AuthStore for StandaloneStore {
    async fn replace_identity(
        &self,
        import: IdentityImport,
    ) -> Result<IdentityWritten, StoreError> {
        // Everything that can be checked without the database.
        let mut seen_ids = HashSet::new();
        let mut seen_emails = HashSet::new();
        for user in &import.users {
            let email = normalise_email(&user.email);
            if email.is_empty() || !seen_ids.insert(user.id.clone()) || !seen_emails.insert(email) {
                return Err(StoreError::Invalid(
                    "the identity import lists a user twice or a user with no e-mail, or two users \
                     share an e-mail"
                        .into(),
                ));
            }
        }
        let mut seen_memberships = HashSet::new();
        let mut seen_users = HashSet::new();
        for record in &import.memberships {
            let m = &record.membership;
            if m.workspace_id != import.workspace
                || m.deleted_at.is_some()
                || !seen_ids.contains(&m.user_id)
                || !seen_memberships.insert(m.id.clone())
                || !seen_users.insert(m.user_id.clone())
            {
                return Err(StoreError::Invalid(
                    "a membership of the identity import is not a live one of the import's \
                     workspace, names a user that is not in the import, or is listed twice"
                        .into(),
                ));
            }
        }

        let (_guard, tx) = self.auth_begin().await?;
        let result = async {
            let mut written = IdentityWritten::default();
            // users
            let stored: HashMap<UserId, StoredUser> =
                exec(&tx, "SELECT data FROM crm_auth_user", Object::new())
                    .await?
                    .into_iter()
                    .next()
                    .unwrap_or_default()
                    .iter()
                    .map(|r| value_of::<StoredUser>(r).map(|u| (u.id.clone(), u)))
                    .collect::<Result<_, _>>()?;
            for user in &import.users {
                let email = normalise_email(&user.email);
                match stored.get(&user.id) {
                    Some(old) if old.email == email && old.deleted_at.is_none() => {
                        written.users_unchanged += 1;
                    }
                    old => {
                        let next = StoredUser {
                            id: user.id.clone(),
                            email,
                            password_hash: old.and_then(|o| o.password_hash.clone()),
                            deleted_at: None,
                        };
                        put_user(&tx, &next).await?;
                        if old.is_some() {
                            written.users_updated += 1;
                        } else {
                            written.users_created += 1;
                        }
                    }
                }
            }
            let mut gone: Vec<&StoredUser> = stored
                .values()
                .filter(|u| u.deleted_at.is_none() && !seen_ids.contains(&u.id))
                .collect();
            gone.sort_by(|a, b| a.id.as_str().cmp(b.id.as_str()));
            for old in gone {
                let mut next = old.clone();
                next.deleted_at = Some(import.at_ms);
                put_user(&tx, &next).await?;
                written.users_removed += 1;
                written.sessions_revoked += revoke_sessions(&tx, &old.id, import.at_ms).await?;
            }
            // memberships of the workspace
            let stored: HashMap<MembershipId, MembershipRecord> = exec(
                &tx,
                "SELECT data FROM crm_auth_membership WHERE workspace_id = $w",
                vars(vec![("w", text(import.workspace.as_str()))]),
            )
            .await?
            .into_iter()
            .next()
            .unwrap_or_default()
            .iter()
            .map(|r| membership_of(r).map(|m| (m.membership.id.clone(), m)))
            .collect::<Result<_, _>>()?;
            for record in &import.memberships {
                match stored.get(&record.membership.id) {
                    Some(old) if old == record => written.memberships_unchanged += 1,
                    old => {
                        put_membership(&tx, record).await?;
                        if old.is_some() {
                            written.memberships_updated += 1;
                        } else {
                            written.memberships_created += 1;
                        }
                    }
                }
            }
            let mut removed: Vec<&MembershipRecord> = stored
                .values()
                .filter(|old| {
                    old.membership.deleted_at.is_none()
                        && !seen_memberships.contains(&old.membership.id)
                })
                .collect();
            removed.sort_by(|a, b| a.membership.id.as_str().cmp(b.membership.id.as_str()));
            for old in removed {
                let mut next = old.clone();
                next.membership.deleted_at = Some(import.at_ms);
                put_membership(&tx, &next).await?;
                written.memberships_removed += 1;
            }
            let mark = IdentityMark {
                workspace: import.workspace.clone(),
                reference: import.reference.clone(),
                source: import.source.clone(),
                at: import.at.clone(),
                users: import.users.len() as u64,
                memberships: import.memberships.len() as u64,
                roles: import.roles,
                public_workspace: import.public_workspace.clone(),
            };
            exec(
                &tx,
                "UPSERT crm_auth_mark:current SET data = $mark RETURN NONE",
                vars(vec![(
                    "mark",
                    serde_json::Value::Object(mark.to_data()).into_value(),
                )]),
            )
            .await?;
            Ok::<_, StoreError>(written)
        }
        .await;
        finish(tx, result).await
    }

    async fn read_identity_mark(&self) -> Result<Option<IdentityMark>, StoreError> {
        let rows = self
            .auth_read("SELECT data FROM crm_auth_mark:current", Object::new())
            .await?;
        let Some(Value::Object(found)) = rows.into_iter().next() else {
            return Ok(None);
        };
        let Some(data) = found.get("data").cloned() else {
            return Err(unavailable("the identity mark has no `data`"));
        };
        let serde_json::Value::Object(map) = data.into_json_value() else {
            return Err(unavailable("the identity mark is not an object"));
        };
        IdentityMark::from_data(&map).map(Some).map_err(unavailable)
    }

    async fn user_by_email(&self, email: &str) -> Result<Option<StoredUser>, StoreError> {
        self.auth_one(
            "SELECT data FROM crm_auth_user WHERE email_key = $e LIMIT 1",
            vars(vec![("e", Value::String(normalise_email(email)))]),
        )
        .await
    }

    async fn user_by_id(&self, id: &UserId) -> Result<Option<StoredUser>, StoreError> {
        self.auth_one(
            "SELECT data FROM type::record('crm_auth_user', $k)",
            vars(vec![("k", text(id.as_str()))]),
        )
        .await
    }

    async fn list_users(&self) -> Result<Vec<StoredUser>, StoreError> {
        self.auth_values(
            "SELECT data, email FROM crm_auth_user ORDER BY email",
            Object::new(),
        )
        .await
    }

    async fn set_password(&self, change: &PasswordChange) -> Result<bool, StoreError> {
        let (_guard, tx) = self.auth_begin().await?;
        let result = async {
            let Some(mut user) =
                read_by_id::<StoredUser>(&tx, USER, change.user_id.as_str()).await?
            else {
                return Ok(false);
            };
            if user.deleted_at.is_some() {
                return Ok(false);
            }
            user.password_hash = Some(change.new_hash.clone());
            put_user(&tx, &user).await?;
            Ok::<_, StoreError>(true)
        }
        .await;
        finish(tx, result).await
    }

    async fn rehash_password(
        &self,
        rehash: &PasswordRehash,
        expect: &PasswordHash,
    ) -> Result<bool, StoreError> {
        let (_guard, tx) = self.auth_begin().await?;
        let result = rehash_in(&tx, rehash, expect).await;
        finish(tx, result).await
    }

    async fn membership(
        &self,
        user: &UserId,
        workspace: &WorkspaceId,
    ) -> Result<Option<MembershipRecord>, StoreError> {
        let rows = self
            .auth_read(
                "SELECT data FROM crm_auth_membership WHERE live_key = $k LIMIT 1",
                vars(vec![(
                    "k",
                    Value::String(format!("{}|{}", user.as_str(), workspace.as_str())),
                )]),
            )
            .await?;
        rows.first().map(membership_of).transpose()
    }

    async fn membership_by_id(
        &self,
        id: &MembershipId,
    ) -> Result<Option<MembershipRecord>, StoreError> {
        let rows = self
            .auth_read(
                "SELECT data FROM type::record('crm_auth_membership', $k)",
                vars(vec![("k", text(id.as_str()))]),
            )
            .await?;
        rows.first().map(membership_of).transpose()
    }

    async fn memberships_of_user(
        &self,
        user: &UserId,
    ) -> Result<Vec<MembershipRecord>, StoreError> {
        self.auth_read(
            "SELECT data FROM crm_auth_membership WHERE user_id = $u AND live_key != NULL",
            vars(vec![("u", text(user.as_str()))]),
        )
        .await?
        .iter()
        .map(membership_of)
        .collect()
    }

    async fn memberships_of_workspace(
        &self,
        workspace: &WorkspaceId,
    ) -> Result<Vec<MembershipRecord>, StoreError> {
        let mut found: Vec<MembershipRecord> = self
            .auth_read(
                "SELECT data FROM crm_auth_membership WHERE workspace_id = $w AND live_key != NULL",
                vars(vec![("w", text(workspace.as_str()))]),
            )
            .await?
            .iter()
            .map(membership_of)
            .collect::<Result<_, _>>()?;
        found.sort_by(|a, b| a.membership.id.as_str().cmp(b.membership.id.as_str()));
        Ok(found)
    }

    async fn issue_login_token(
        &self,
        token: &StoredLoginToken,
        rehash: Option<(&PasswordRehash, &PasswordHash)>,
    ) -> Result<(), StoreError> {
        let (_guard, tx) = self.auth_begin().await?;
        let result = async {
            put_login_token(&tx, token).await?;
            if let Some((rehash, expect)) = rehash {
                // a rehash that does not apply (the password was set meanwhile) does not fail the token
                rehash_in(&tx, rehash, expect).await?;
            }
            Ok::<_, StoreError>(())
        }
        .await;
        finish(tx, result).await
    }

    async fn login_token(&self, hash: &SecretHash) -> Result<Option<StoredLoginToken>, StoreError> {
        self.auth_one(
            "SELECT data FROM type::record('crm_auth_login_token', $k)",
            vars(vec![("k", Value::String(hash.to_hex()))]),
        )
        .await
    }

    async fn apply_exchange(
        &self,
        consumption: &LoginTokenConsumption,
        session: &StoredSession,
    ) -> Result<bool, StoreError> {
        let (_guard, tx) = self.auth_begin().await?;
        let result = async {
            let Some(mut token) =
                read_by_id::<StoredLoginToken>(&tx, LOGIN_TOKEN, &consumption.token_hash.to_hex())
                    .await?
            else {
                return Ok(false);
            };
            // the crate's own compare-and-set, on the row as this transaction reads it
            if !consumption.apply_to(&mut token) {
                return Ok(false);
            }
            if read_by_id::<StoredSession>(&tx, SESSION, session.id.as_str())
                .await?
                .is_some()
            {
                return Err(StoreError::Invalid("a session with this id exists".into()));
            }
            put_login_token(&tx, &token).await?;
            put_session(&tx, session).await?;
            Ok::<_, StoreError>(true)
        }
        .await;
        finish(tx, result).await
    }

    async fn session_by(
        &self,
        by: SessionBy,
        hash: &SecretHash,
    ) -> Result<Option<StoredSession>, StoreError> {
        let query = match by {
            SessionBy::Token => "SELECT data FROM crm_auth_session WHERE token_hash = $h LIMIT 1",
            SessionBy::Access => "SELECT data FROM crm_auth_session WHERE access_hash = $h LIMIT 1",
            SessionBy::Refresh => {
                "SELECT data FROM crm_auth_session WHERE refresh_hash = $h LIMIT 1"
            }
        };
        self.auth_one(query, vars(vec![("h", Value::String(hash.to_hex()))]))
            .await
    }

    async fn sessions_of_user(
        &self,
        user: &UserId,
        workspace: &WorkspaceId,
    ) -> Result<Vec<StoredSession>, StoreError> {
        self.auth_values(
            "SELECT data, created_at FROM crm_auth_session WHERE user_id = $u AND workspace_id = $w \
             ORDER BY created_at DESC",
            vars(vec![
                ("u", text(user.as_str())),
                ("w", text(workspace.as_str())),
            ]),
        )
        .await
    }

    async fn touch_session(&self, touch: &SessionTouch) -> Result<bool, StoreError> {
        let (_guard, tx) = self.auth_begin().await?;
        let result = async {
            let Some(mut session) =
                read_by_id::<StoredSession>(&tx, SESSION, touch.session_id.as_str()).await?
            else {
                return Ok(false);
            };
            if session.last_active_at >= touch.last_active_at {
                return Ok(false);
            }
            session.last_active_at = touch.last_active_at;
            put_session(&tx, &session).await?;
            Ok::<_, StoreError>(true)
        }
        .await;
        finish(tx, result).await
    }

    async fn rotate_session(&self, rotation: &SessionRotation) -> Result<bool, StoreError> {
        let (_guard, tx) = self.auth_begin().await?;
        let result = async {
            let Some(mut session) =
                read_by_id::<StoredSession>(&tx, SESSION, rotation.session_id.as_str()).await?
            else {
                return Ok(false);
            };
            if !rotation.apply_to(&mut session) {
                return Ok(false);
            }
            put_session(&tx, &session).await?;
            Ok::<_, StoreError>(true)
        }
        .await;
        finish(tx, result).await
    }

    async fn revoke_session(&self, revocation: &SessionRevocation) -> Result<bool, StoreError> {
        let (_guard, tx) = self.auth_begin().await?;
        let result = async {
            let Some(mut session) =
                read_by_id::<StoredSession>(&tx, SESSION, revocation.session_id.as_str()).await?
            else {
                return Ok(false);
            };
            if !revocation.apply_to(&mut session) {
                return Ok(false);
            }
            put_session(&tx, &session).await?;
            Ok::<_, StoreError>(true)
        }
        .await;
        finish(tx, result).await
    }

    async fn revoke_user_sessions(&self, user: &UserId, at: Timestamp) -> Result<u64, StoreError> {
        let (_guard, tx) = self.auth_begin().await?;
        let result = revoke_sessions(&tx, user, at).await;
        finish(tx, result).await
    }

    async fn insert_api_key(&self, key: &StoredApiKey) -> Result<(), StoreError> {
        let (_guard, tx) = self.auth_begin().await?;
        let result = async {
            if read_by_id::<StoredApiKey>(&tx, API_KEY, key.id.as_str())
                .await?
                .is_some()
            {
                return Err(StoreError::Invalid("a key with this id exists".into()));
            }
            put_key(&tx, key).await
        }
        .await;
        finish(tx, result).await
    }

    async fn api_key(&self, hash: &SecretHash) -> Result<Option<StoredApiKey>, StoreError> {
        self.auth_one(
            "SELECT data FROM crm_auth_api_key WHERE secret_hash = $h LIMIT 1",
            vars(vec![("h", Value::String(hash.to_hex()))]),
        )
        .await
    }

    async fn api_key_by_id(&self, id: &ApiKeyId) -> Result<Option<StoredApiKey>, StoreError> {
        self.auth_one(
            "SELECT data FROM type::record('crm_auth_api_key', $k)",
            vars(vec![("k", text(id.as_str()))]),
        )
        .await
    }

    async fn list_api_keys(&self) -> Result<Vec<StoredApiKey>, StoreError> {
        self.auth_values(
            "SELECT data, created_at FROM crm_auth_api_key ORDER BY created_at",
            Object::new(),
        )
        .await
    }

    async fn revoke_api_key(&self, revocation: &ApiKeyRevocation) -> Result<bool, StoreError> {
        let (_guard, tx) = self.auth_begin().await?;
        let result = async {
            let Some(mut key) =
                read_by_id::<StoredApiKey>(&tx, API_KEY, revocation.key_id.as_str()).await?
            else {
                return Ok(false);
            };
            if !revocation.apply_to(&mut key) {
                return Ok(false);
            }
            put_key(&tx, &key).await?;
            Ok::<_, StoreError>(true)
        }
        .await;
        finish(tx, result).await
    }

    async fn throttle_attempt(
        &self,
        keys: AttemptKeys<'_>,
        now: Timestamp,
        limits: &ThrottleLimits,
    ) -> Result<ThrottleOutcome, StoreError> {
        let (account_key, address_key) = attempt_keys(&keys)?;
        let (_guard, tx) = self.auth_begin().await?;
        let result = async {
            let account_row =
                first_row(&tx, ATTEMPT_ROW, vars(vec![("k", text(&account_key))])).await?;
            let address_row =
                first_row(&tx, ATTEMPT_ROW, vars(vec![("k", text(&address_key))])).await?;
            let (account, account_refused) = counter_of(account_row.as_ref())?;
            let (address, address_refused) = counter_of(address_row.as_ref())?;
            let outcome = record_attempt(account, address, now, limits);
            let refused_more =
                u64::from(matches!(outcome.decision, ThrottleDecision::Refuse { .. }));
            // rows whose window is long over are dropped here, so that attempts naming ever new
            // accounts cannot grow the table without bound
            exec(
                &tx,
                "DELETE crm_auth_attempt WHERE window_start < $cutoff RETURN NONE",
                vars(vec![(
                    "cutoff",
                    int(now.0.saturating_sub(limits.window_ms.saturating_mul(2))),
                )]),
            )
            .await?;
            for (key, counter, refused) in [
                (&account_key, &outcome.account, account_refused),
                (&address_key, &outcome.address, address_refused),
            ] {
                put(
                    &tx,
                    UPSERT_ATTEMPT,
                    key,
                    counter_row(counter, refused + refused_more),
                )
                .await?;
            }
            Ok::<_, StoreError>(outcome)
        }
        .await;
        finish(tx, result).await
    }

    async fn throttle_success(&self, keys: AttemptKeys<'_>) -> Result<(), StoreError> {
        let (account_key, address_key) = attempt_keys(&keys)?;
        let (_guard, tx) = self.auth_begin().await?;
        let result = async {
            for key in [account_key, address_key] {
                let found = first_row(&tx, ATTEMPT_ROW, vars(vec![("k", text(&key))])).await?;
                if let (Some(mut counter), refused) = counter_of(found.as_ref())? {
                    counter.count = counter.count.saturating_sub(1);
                    put(&tx, UPSERT_ATTEMPT, &key, counter_row(&counter, refused)).await?;
                }
            }
            Ok::<_, StoreError>(())
        }
        .await;
        finish(tx, result).await
    }

    async fn throttle_refused(&self, keys: AttemptKeys<'_>) -> Result<(u64, u64), StoreError> {
        let (account_key, address_key) = attempt_keys(&keys)?;
        let mut out = [0u64; 2];
        for (slot, key) in out.iter_mut().zip([account_key, address_key]) {
            let rows = self
                .auth_read(ATTEMPT_ROW, vars(vec![("k", text(&key))]))
                .await?;
            *slot = counter_of(rows.first())?.1;
        }
        Ok((out[0], out[1]))
    }
}
