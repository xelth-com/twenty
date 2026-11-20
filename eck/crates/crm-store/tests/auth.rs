//! Executed tests of the identity tables (WP-065b): every `AuthStore` operation against a real embedded
//! SurrealDB 4.0.0, in memory and on disk, and the race of two exchanges of one login token.

use std::sync::Arc;

use crm_auth::{
    exchange_login_token, issue_api_key, issue_secret, revoke_api_key, set_password, sign_in,
    sign_out, ApiKeyId, AttemptCounter, ClientInfo, Exchange, HashError, MembershipId, Password,
    PasswordChange, PasswordHash, PasswordHasher, PasswordRehash, Policy, RandomError, RoleId,
    SecretHash, SecretKind, SecureRandom, SessionTouch, StoredMembership, StoredUser,
    ThrottleDecision, ThrottleLimits, Timestamp, UserId, Verification, WorkspaceId,
    DUMMY_ARGON2_HASH,
};
use crm_store::{
    AttemptKeys, AuthStore, IdentityImport, ImportedUser, MembershipRecord, Options, SessionBy,
    StandaloneStore, StoreError,
};

/// The embedded engine needs deep stacks (see `store.rs`).
fn run<F>(body: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        if let Err(e) = tokio::spawn(body).await {
            std::panic::resume_unwind(e.into_panic());
        }
    });
}

macro_rules! tests {
    ($($name:ident),* $(,)?) => {
        mod t {
            $(
                #[test]
                fn $name() {
                    super::run(super::$name());
                }
            )*
        }
    };
}

struct TestRng(u64);

impl SecureRandom for TestRng {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), RandomError> {
        for chunk in buf.chunks_mut(8) {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            let bytes = (z ^ (z >> 31)).to_le_bytes();
            chunk.copy_from_slice(&bytes[..chunk.len()]);
        }
        Ok(())
    }
}

/// Accepts every password: the store never sees one, and Argon2 is not what these tests are about.
struct Accepting;

impl PasswordHasher for Accepting {
    fn hash(&self, _: &Password, _: &[u8; 16]) -> Result<PasswordHash, HashError> {
        PasswordHash::new(DUMMY_ARGON2_HASH)
    }
    fn verify(&self, _: &Password, _: &PasswordHash) -> Verification {
        Verification::Verified {
            rehash_wanted: false,
        }
    }
}

const ORIGIN: &str = "http://127.0.0.1:3460";

fn uid(name: &str) -> UserId {
    UserId::new(format!("user-{name}")).unwrap()
}
fn ws() -> WorkspaceId {
    WorkspaceId::new("workspace-1").unwrap()
}
fn email(name: &str) -> String {
    format!("{name}@example.test")
}

fn record(name: &str) -> MembershipRecord {
    MembershipRecord {
        membership: StoredMembership {
            id: MembershipId::new(format!("membership-{name}")).unwrap(),
            user_id: uid(name),
            workspace_id: ws(),
            deleted_at: None,
        },
        user_workspace_id: None,
        member_id: format!("member-{name}"),
        role_id: Some(RoleId::new("role-1").unwrap()),
    }
}

fn public() -> serde_json::Map<String, serde_json::Value> {
    let serde_json::Value::Object(map) = serde_json::json!({
        "displayName": "Example", "logo": "",
        "authProviders": {"sso": [], "google": false, "magicLink": false, "password": true, "microsoft": false},
        "authBypassProviders": {"google": false, "password": false, "microsoft": false},
    }) else {
        unreachable!()
    };
    map
}

fn import(names: &[&str], at_ms: i64) -> IdentityImport {
    IdentityImport {
        workspace: ws(),
        users: names
            .iter()
            .map(|n| ImportedUser {
                id: uid(n),
                email: email(n),
            })
            .collect(),
        memberships: names.iter().map(|n| record(n)).collect(),
        roles: 3,
        public_workspace: public(),
        reference: "Twenty v2.59.3".into(),
        source: "http://127.0.0.1:3411".into(),
        at: "2026-11-20T10:00:00.000000Z".into(),
        at_ms: Timestamp(at_ms),
    }
}

async fn store() -> StandaloneStore {
    StandaloneStore::in_memory(Options::default())
        .await
        .unwrap()
}

async fn with_users(s: &StandaloneStore, names: &[&str]) {
    s.replace_identity(import(names, 1_000)).await.unwrap();
    for n in names {
        let user = s.user_by_id(&uid(n)).await.unwrap().unwrap();
        let change = set_password(
            &Accepting,
            &mut TestRng(7),
            &user,
            &Password::new("pw").unwrap(),
            Timestamp(1_000),
        )
        .unwrap();
        assert!(s.set_password(&change).await.unwrap());
    }
}

/// A login token and its exchange, ready to apply.
async fn exchange(s: &StandaloneStore, name: &str, seed: u64, now: i64) -> Exchange {
    let mut rng = TestRng(seed);
    let user = s.user_by_id(&uid(name)).await.unwrap().unwrap();
    let member = s.membership(&uid(name), &ws()).await.unwrap().unwrap();
    let issued = sign_in(
        &Accepting,
        &mut rng,
        Some(&user),
        Some(&member.membership),
        &Password::new("pw").unwrap(),
        ORIGIN,
        Timestamp(now),
        &Policy::OBSERVED,
    )
    .unwrap();
    s.issue_login_token(&issued.stored, None).await.unwrap();
    let stored = s.login_token(&issued.stored.token_hash).await.unwrap();
    assert_eq!(stored.as_ref(), Some(&issued.stored));
    exchange_login_token(
        &mut rng,
        issued.shown.expose(),
        ORIGIN,
        &ws(),
        stored.as_ref(),
        Some(&member.membership),
        ClientInfo::default(),
        Timestamp(now),
        &Policy::OBSERVED,
    )
    .unwrap()
}

// ---- the import ----------------------------------------------------------------------------------

async fn the_import_creates_users_without_passwords_and_is_idempotent() {
    let s = store().await;
    assert_eq!(s.read_identity_mark().await.unwrap(), None);
    let w = s
        .replace_identity(import(&["ann", "bob"], 1_000))
        .await
        .unwrap();
    assert_eq!((w.users_created, w.memberships_created), (2, 2));
    let users = s.list_users().await.unwrap();
    assert_eq!(users.len(), 2);
    assert!(users.iter().all(|u| u.password_hash.is_none()));
    // looked up by e-mail, whatever its case
    assert_eq!(
        s.user_by_email("ANN@Example.TEST")
            .await
            .unwrap()
            .unwrap()
            .id,
        uid("ann")
    );
    assert_eq!(s.user_by_email("nobody@example.test").await.unwrap(), None);
    let mark = s.read_identity_mark().await.unwrap().unwrap();
    assert_eq!((mark.users, mark.memberships, mark.roles), (2, 2, 3));
    assert_eq!(mark.public_workspace, public());
    assert_eq!(mark.workspace, ws());
    // again: nothing is written
    let w = s
        .replace_identity(import(&["ann", "bob"], 2_000))
        .await
        .unwrap();
    assert_eq!(
        (
            w.users_unchanged,
            w.users_created,
            w.users_updated,
            w.users_removed
        ),
        (2, 0, 0, 0)
    );
    assert_eq!((w.memberships_unchanged, w.memberships_created), (2, 0));
    // a membership by user and workspace, by id, of a user, of the workspace
    let m = s.membership(&uid("ann"), &ws()).await.unwrap().unwrap();
    assert_eq!(m.member_id, "member-ann");
    assert_eq!(m.role_id.as_ref().map(RoleId::as_str), Some("role-1"));
    assert_eq!(m.user_workspace_id, None);
    assert_eq!(
        s.membership_by_id(&m.membership.id).await.unwrap().unwrap(),
        m
    );
    assert_eq!(s.memberships_of_user(&uid("ann")).await.unwrap().len(), 1);
    assert_eq!(s.memberships_of_workspace(&ws()).await.unwrap().len(), 2);
    assert_eq!(
        s.membership(&uid("ann"), &WorkspaceId::new("other").unwrap())
            .await
            .unwrap(),
        None
    );
}

async fn the_import_keeps_passwords_and_removes_what_it_no_longer_lists() {
    let s = store().await;
    with_users(&s, &["ann", "bob"]).await;
    let bob_sessions = {
        let e = exchange(&s, "bob", 11, 5_000).await;
        assert!(s.apply_exchange(&e.consumption, &e.session).await.unwrap());
        e.session
    };
    // the e-mail of ann changes, bob is gone, cy is new
    let mut next = import(&["ann", "cy"], 9_000);
    next.users[0].email = "Ann.New@Example.test".into();
    let w = s.replace_identity(next).await.unwrap();
    assert_eq!(
        (
            w.users_created,
            w.users_updated,
            w.users_removed,
            w.memberships_removed
        ),
        (1, 1, 1, 1)
    );
    assert_eq!(w.sessions_revoked, 1);
    let ann = s.user_by_id(&uid("ann")).await.unwrap().unwrap();
    assert_eq!(ann.email, "ann.new@example.test");
    assert!(
        ann.password_hash.is_some(),
        "a password survives the import"
    );
    assert_eq!(s.user_by_email(&email("ann")).await.unwrap(), None);
    assert_eq!(
        s.user_by_email("ann.new@example.test")
            .await
            .unwrap()
            .unwrap()
            .id,
        uid("ann")
    );
    // bob: deleted, not found by e-mail, his membership gone, his session revoked
    let bob = s.user_by_id(&uid("bob")).await.unwrap().unwrap();
    assert_eq!(bob.deleted_at, Some(Timestamp(9_000)));
    assert_eq!(s.user_by_email(&email("bob")).await.unwrap(), None);
    assert_eq!(s.membership(&uid("bob"), &ws()).await.unwrap(), None);
    let found = s
        .session_by(SessionBy::Token, &bob_sessions.token_hash)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.revoked_at, Some(Timestamp(9_000)));
    // a user that comes back is live again, with the password he had
    let w = s
        .replace_identity(import(&["ann", "bob", "cy"], 10_000))
        .await
        .unwrap();
    assert_eq!(
        w.users_updated, 2,
        "bob is live again, ann has her old e-mail back"
    );
    let bob = s.user_by_email(&email("bob")).await.unwrap().unwrap();
    assert!(bob.password_hash.is_some() && bob.deleted_at.is_none());
}

async fn a_bad_import_writes_nothing() {
    let s = store().await;
    let mut twice = import(&["ann", "bob"], 1_000);
    twice.users[1].email = "ANN@example.test".into();
    assert!(matches!(
        s.replace_identity(twice).await,
        Err(StoreError::Invalid(_))
    ));
    let mut stranger = import(&["ann"], 1_000);
    stranger.memberships.push(record("zed"));
    assert!(matches!(
        s.replace_identity(stranger).await,
        Err(StoreError::Invalid(_))
    ));
    let mut elsewhere = import(&["ann"], 1_000);
    elsewhere.memberships[0].membership.workspace_id = WorkspaceId::new("other").unwrap();
    assert!(matches!(
        s.replace_identity(elsewhere).await,
        Err(StoreError::Invalid(_))
    ));
    let mut dup = import(&["ann"], 1_000);
    dup.users.push(dup.users[0].clone());
    assert!(matches!(
        s.replace_identity(dup).await,
        Err(StoreError::Invalid(_))
    ));
    assert!(s.list_users().await.unwrap().is_empty());
    assert_eq!(s.read_identity_mark().await.unwrap(), None);
}

// ---- passwords -----------------------------------------------------------------------------------

async fn a_password_is_set_and_a_rehash_applies_only_to_the_hash_that_was_verified() {
    let s = store().await;
    s.replace_identity(import(&["ann"], 1_000)).await.unwrap();
    let user = s.user_by_id(&uid("ann")).await.unwrap().unwrap();
    assert!(user.password_hash.is_none());
    let hash = |text: &str| PasswordHash::new(text).unwrap();
    let change = |text: &str| PasswordChange {
        user_id: uid("ann"),
        new_hash: hash(text),
        changed_at: Timestamp(2_000),
    };
    assert!(s.set_password(&change("$argon2id$one")).await.unwrap());
    // no such user: false, nothing written
    let nobody = PasswordChange {
        user_id: uid("nobody"),
        new_hash: hash("$argon2id$x"),
        changed_at: Timestamp(2_000),
    };
    assert!(!s.set_password(&nobody).await.unwrap());
    let rehash = PasswordRehash {
        user_id: uid("ann"),
        new_hash: hash("$argon2id$two"),
    };
    // the hash that was verified is not the one stored: nothing is written
    assert!(!s.rehash_password(&rehash, &hash("$2b$old")).await.unwrap());
    assert_eq!(
        s.user_by_id(&uid("ann"))
            .await
            .unwrap()
            .unwrap()
            .password_hash,
        Some(hash("$argon2id$one"))
    );
    assert!(s
        .rehash_password(&rehash, &hash("$argon2id$one"))
        .await
        .unwrap());
    assert_eq!(
        s.user_by_id(&uid("ann"))
            .await
            .unwrap()
            .unwrap()
            .password_hash,
        Some(hash("$argon2id$two"))
    );
    // a rehash that rides on a login token does not fail the token when it does not apply
    let mut rng = TestRng(3);
    let issued = sign_in(
        &Accepting,
        &mut rng,
        s.user_by_id(&uid("ann")).await.unwrap().as_ref(),
        Some(&record("ann").membership),
        &Password::new("pw").unwrap(),
        ORIGIN,
        Timestamp(3_000),
        &Policy::OBSERVED,
    )
    .unwrap();
    s.issue_login_token(&issued.stored, Some((&rehash, &hash("$2b$old"))))
        .await
        .unwrap();
    assert!(s
        .login_token(&issued.stored.token_hash)
        .await
        .unwrap()
        .is_some());
}

// ---- the exchange and the race ----------------------------------------------------------------------

async fn a_login_token_is_exchanged_once_and_the_session_is_found_three_ways() {
    let s = store().await;
    with_users(&s, &["ann"]).await;
    let e = exchange(&s, "ann", 21, 10_000).await;
    assert!(s.apply_exchange(&e.consumption, &e.session).await.unwrap());
    // the second exchange of the same token: nothing is written
    let again = exchange_second(&s, &e).await;
    assert!(!again);
    let stored = s
        .login_token(&e.consumption.token_hash)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.consumed_at, Some(Timestamp(10_000)));
    for by in [SessionBy::Token, SessionBy::Access, SessionBy::Refresh] {
        let hash = match by {
            SessionBy::Token => &e.session.token_hash,
            SessionBy::Access => &e.session.access_hash,
            SessionBy::Refresh => &e.session.refresh_hash,
        };
        assert_eq!(
            s.session_by(by, hash).await.unwrap().as_ref(),
            Some(&e.session)
        );
    }
    // another hash finds nothing (and a token's hash is no access hash)
    assert_eq!(
        s.session_by(SessionBy::Access, &e.session.token_hash)
            .await
            .unwrap(),
        None
    );
    // a token that was never stored cannot be exchanged
    let mut rng = TestRng(99);
    let (_shown, ghost_hash) = issue_secret(SecretKind::LoginToken, &mut rng).unwrap();
    let ghost = crm_auth::LoginTokenConsumption {
        token_hash: ghost_hash,
        consumed_at: Timestamp(1),
    };
    assert!(!s.apply_exchange(&ghost, &e.session).await.unwrap());
}

/// The same consumption again, with another session: refused, and the other session is not stored.
async fn exchange_second(s: &StandaloneStore, first: &Exchange) -> bool {
    let mut other = first.session.clone();
    other.id = crm_auth::SessionId::new("another-session").unwrap();
    let ok = s.apply_exchange(&first.consumption, &other).await.unwrap();
    let sessions = s.sessions_of_user(&uid("ann"), &ws()).await.unwrap();
    assert!(sessions.iter().all(|x| x.id != other.id));
    ok
}

async fn two_exchanges_of_one_login_token_race_and_exactly_one_session_is_made() {
    let s = Arc::new(store().await);
    with_users(&s, &["ann"]).await;
    for round in 0..6u64 {
        let first = exchange(&s, "ann", 100 + round * 10, 20_000 + round as i64).await;
        // the other racers exchange the SAME login token: same consumption, their own sessions
        let racers: Vec<_> = (0..4)
            .map(|i| {
                let mut session = first.session.clone();
                if i > 0 {
                    session.id = crm_auth::SessionId::new(format!("racer-{round}-{i}")).unwrap();
                    let mut rng = TestRng(1000 + round * 10 + i);
                    session.token_hash = issue_secret(SecretKind::Session, &mut rng).unwrap().1;
                    session.access_hash =
                        issue_secret(SecretKind::AccessToken, &mut rng).unwrap().1;
                    session.refresh_hash =
                        issue_secret(SecretKind::RefreshToken, &mut rng).unwrap().1;
                }
                let s = s.clone();
                let consumption = first.consumption.clone();
                tokio::spawn(async move { s.apply_exchange(&consumption, &session).await.unwrap() })
            })
            .collect();
        let mut wins = 0;
        for r in racers {
            if r.await.unwrap() {
                wins += 1;
            }
        }
        assert_eq!(wins, 1, "round {round}: exactly one exchange wins");
        let sessions = s.sessions_of_user(&uid("ann"), &ws()).await.unwrap();
        assert_eq!(
            sessions.len(),
            round as usize + 1,
            "one session per round, no more"
        );
    }
}

async fn a_failed_exchange_leaves_the_token_unconsumed() {
    let s = store().await;
    with_users(&s, &["ann"]).await;
    let first = exchange(&s, "ann", 31, 10_000).await;
    assert!(s
        .apply_exchange(&first.consumption, &first.session)
        .await
        .unwrap());
    let second = exchange(&s, "ann", 32, 10_001).await;
    // a session id that exists: the whole transaction is void, the token stays unconsumed
    let mut clash = second.session.clone();
    clash.id = first.session.id.clone();
    assert!(matches!(
        s.apply_exchange(&second.consumption, &clash).await,
        Err(StoreError::Invalid(_))
    ));
    let token = s
        .login_token(&second.consumption.token_hash)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(token.consumed_at, None);
    assert!(s
        .apply_exchange(&second.consumption, &second.session)
        .await
        .unwrap());
}

// ---- sessions ------------------------------------------------------------------------------------------

async fn a_session_is_touched_forward_rotated_once_and_revoked_once() {
    let s = store().await;
    with_users(&s, &["ann", "bob"]).await;
    let e = exchange(&s, "ann", 41, 10_000).await;
    assert!(s.apply_exchange(&e.consumption, &e.session).await.unwrap());
    let touch = |at: i64| SessionTouch {
        session_id: e.session.id.clone(),
        last_active_at: Timestamp(at),
    };
    assert!(s.touch_session(&touch(400_000)).await.unwrap());
    assert!(
        !s.touch_session(&touch(400_000)).await.unwrap(),
        "never to the same time"
    );
    assert!(
        !s.touch_session(&touch(300_000)).await.unwrap(),
        "never back"
    );
    let found = s
        .session_by(SessionBy::Token, &e.session.token_hash)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.last_active_at, Timestamp(400_000));
    assert_eq!(found.created_at, Timestamp(10_000));
    // the rotation is a compare-and-set on the refresh hash
    let mut rng = TestRng(555);
    let renewal = crm_auth::renew(
        &mut rng,
        e.issued.refresh.secret.expose(),
        Some(&found),
        Timestamp(500_000),
        &Policy::OBSERVED,
    )
    .unwrap();
    assert!(s.rotate_session(&renewal.rotation).await.unwrap());
    assert!(
        !s.rotate_session(&renewal.rotation).await.unwrap(),
        "a refresh token works once"
    );
    let rotated = s
        .session_by(SessionBy::Access, &renewal.rotation.access_hash)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(rotated.refresh_hash, renewal.rotation.refresh_hash);
    assert_eq!(
        s.session_by(SessionBy::Access, &e.session.access_hash)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        s.session_by(SessionBy::Refresh, &e.session.refresh_hash)
            .await
            .unwrap(),
        None
    );
    // sign-out
    let revocation = sign_out(&rotated, Timestamp(600_000));
    assert!(s.revoke_session(&revocation).await.unwrap());
    assert!(
        !s.revoke_session(&revocation).await.unwrap(),
        "the second sign-out changes nothing"
    );
    let dead = s
        .session_by(SessionBy::Token, &e.session.token_hash)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(dead.revoked_at, Some(Timestamp(600_000)));
    // revoking a session that does not exist
    let ghost = crm_auth::SessionRevocation {
        session_id: crm_auth::SessionId::new("ghost").unwrap(),
        revoked_at: Timestamp(1),
    };
    assert!(!s.revoke_session(&ghost).await.unwrap());
}

async fn the_sessions_of_a_user_are_listed_newest_first_and_revoked_all_at_once() {
    let s = store().await;
    with_users(&s, &["ann", "bob"]).await;
    let mut made = Vec::new();
    for (i, (name, at)) in [
        ("ann", 10_000),
        ("ann", 30_000),
        ("bob", 20_000),
        ("ann", 20_000),
    ]
    .into_iter()
    .enumerate()
    {
        let e = exchange(&s, name, 60 + i as u64, at).await;
        assert!(s.apply_exchange(&e.consumption, &e.session).await.unwrap());
        made.push(e.session);
    }
    let ann: Vec<i64> = s
        .sessions_of_user(&uid("ann"), &ws())
        .await
        .unwrap()
        .iter()
        .map(|x| x.created_at.0)
        .collect();
    assert_eq!(ann, vec![30_000, 20_000, 10_000]);
    assert_eq!(
        s.sessions_of_user(&uid("ann"), &WorkspaceId::new("other").unwrap())
            .await
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        s.revoke_user_sessions(&uid("ann"), Timestamp(40_000))
            .await
            .unwrap(),
        3
    );
    assert_eq!(
        s.revoke_user_sessions(&uid("ann"), Timestamp(50_000))
            .await
            .unwrap(),
        0
    );
    for x in s.sessions_of_user(&uid("ann"), &ws()).await.unwrap() {
        assert_eq!(x.revoked_at, Some(Timestamp(40_000)));
    }
    // bob's is untouched
    let bob = s.sessions_of_user(&uid("bob"), &ws()).await.unwrap();
    assert_eq!(bob.len(), 1);
    assert_eq!(bob[0].revoked_at, None);
}

// ---- keys ------------------------------------------------------------------------------------------------

async fn an_api_key_is_stored_found_by_hash_and_revoked_once() {
    let s = store().await;
    let mut rng = TestRng(77);
    let issued = issue_api_key(
        &mut rng,
        ws(),
        RoleId::new("role-1").unwrap(),
        "ci key",
        Some(Timestamp(9_000_000)),
        Timestamp(1_000),
    )
    .unwrap();
    s.insert_api_key(&issued.stored).await.unwrap();
    assert!(matches!(
        s.insert_api_key(&issued.stored).await,
        Err(StoreError::Invalid(_))
    ));
    let hash = SecretHash::from_presented(SecretKind::ApiKey, issued.shown.expose()).unwrap();
    assert_eq!(
        s.api_key(&hash).await.unwrap().as_ref(),
        Some(&issued.stored)
    );
    assert_eq!(
        s.api_key_by_id(&issued.stored.id).await.unwrap().as_ref(),
        Some(&issued.stored)
    );
    assert_eq!(
        s.api_key_by_id(&ApiKeyId::new("none").unwrap())
            .await
            .unwrap(),
        None
    );
    assert_eq!(s.list_api_keys().await.unwrap().len(), 1);
    let revocation = revoke_api_key(&issued.stored, Timestamp(2_000));
    assert!(s.revoke_api_key(&revocation).await.unwrap());
    assert!(!s.revoke_api_key(&revocation).await.unwrap());
    assert_eq!(
        s.api_key(&hash).await.unwrap().unwrap().revoked_at,
        Some(Timestamp(2_000))
    );
}

// ---- the throttle --------------------------------------------------------------------------------------------

async fn the_throttle_counts_per_account_and_per_address_and_counts_what_it_refuses() {
    let s = store().await;
    let limits = ThrottleLimits {
        window_ms: 900_000,
        max_per_account: 3,
        max_per_address: 5,
    };
    let keys = AttemptKeys {
        account: "acc-1",
        address: "adr-1",
    };
    for i in 0..3 {
        let o = s
            .throttle_attempt(keys, Timestamp(1_000 + i), &limits)
            .await
            .unwrap();
        assert_eq!(o.decision, ThrottleDecision::Allow, "attempt {i}");
    }
    let o = s
        .throttle_attempt(keys, Timestamp(2_000), &limits)
        .await
        .unwrap();
    assert!(matches!(o.decision, ThrottleDecision::Refuse { .. }));
    assert_eq!(
        o.account.count, 3,
        "a refused attempt does not move the window's counter"
    );
    let o = s
        .throttle_attempt(keys, Timestamp(3_000), &limits)
        .await
        .unwrap();
    assert!(
        matches!(o.decision, ThrottleDecision::Refuse { retry_after_ms } if retry_after_ms > 0)
    );
    // the two refusals are themselves counted, on the account's row and on the address's
    assert_eq!(s.throttle_refused(keys).await.unwrap(), (2, 2));
    // another account from the same address is not blocked by the first one's counter
    let other = AttemptKeys {
        account: "acc-2",
        address: "adr-1",
    };
    assert_eq!(
        s.throttle_attempt(other, Timestamp(4_000), &limits)
            .await
            .unwrap()
            .decision,
        ThrottleDecision::Allow
    );
    // the address has now seen 4 allowed attempts; one more is allowed, the next is not
    assert_eq!(
        s.throttle_attempt(other, Timestamp(4_001), &limits)
            .await
            .unwrap()
            .decision,
        ThrottleDecision::Allow
    );
    assert!(matches!(
        s.throttle_attempt(other, Timestamp(4_002), &limits)
            .await
            .unwrap()
            .decision,
        ThrottleDecision::Refuse { .. }
    ));
    // a window that is over starts again
    let later = Timestamp(1_000 + 900_000 + 1);
    assert_eq!(
        s.throttle_attempt(keys, later, &limits)
            .await
            .unwrap()
            .decision,
        ThrottleDecision::Allow
    );
    // keys are checked before anything is stored
    assert!(matches!(
        s.throttle_attempt(
            AttemptKeys {
                account: "has space",
                address: "a"
            },
            later,
            &limits
        )
        .await,
        Err(StoreError::Invalid(_))
    ));
}

async fn a_success_takes_its_attempt_back_and_old_rows_are_dropped() {
    let s = store().await;
    let limits = ThrottleLimits {
        window_ms: 1_000,
        max_per_account: 2,
        max_per_address: 2,
    };
    let keys = AttemptKeys {
        account: "acc-1",
        address: "adr-1",
    };
    // attempt, success, attempt, success, ...: never throttled, because only failures count
    for i in 0..10 {
        let o = s
            .throttle_attempt(keys, Timestamp(100 + i), &limits)
            .await
            .unwrap();
        assert_eq!(o.decision, ThrottleDecision::Allow, "attempt {i}");
        s.throttle_success(keys).await.unwrap();
    }
    // a success with no counters (a window that was dropped) is harmless
    s.throttle_success(AttemptKeys {
        account: "acc-x",
        address: "adr-x",
    })
    .await
    .unwrap();
    // two failures fill the window
    for i in 0..2 {
        assert_eq!(
            s.throttle_attempt(keys, Timestamp(200 + i), &limits)
                .await
                .unwrap()
                .decision,
            ThrottleDecision::Allow
        );
    }
    assert!(matches!(
        s.throttle_attempt(keys, Timestamp(300), &limits)
            .await
            .unwrap()
            .decision,
        ThrottleDecision::Refuse { .. }
    ));
    // rows whose window ended more than two windows ago are gone after the next attempt
    let far = Timestamp(100_000);
    s.throttle_attempt(
        AttemptKeys {
            account: "acc-2",
            address: "adr-2",
        },
        far,
        &limits,
    )
    .await
    .unwrap();
    assert_eq!(s.throttle_refused(keys).await.unwrap(), (0, 0));
    let _ = AttemptCounter {
        window_start: far,
        count: 0,
    };
}

// ---- nothing secret in the tables --------------------------------------------------------------------------------

async fn no_shown_secret_is_in_any_table() {
    let s = store().await;
    with_users(&s, &["ann"]).await;
    let e = exchange(&s, "ann", 91, 10_000).await;
    assert!(s.apply_exchange(&e.consumption, &e.session).await.unwrap());
    let mut rng = TestRng(92);
    let key = issue_api_key(
        &mut rng,
        ws(),
        RoleId::new("role-1").unwrap(),
        "k",
        None,
        Timestamp(1),
    )
    .unwrap();
    s.insert_api_key(&key.stored).await.unwrap();
    let login = {
        // the shown login token of a fresh sign-in
        let user = s.user_by_id(&uid("ann")).await.unwrap().unwrap();
        let member = s.membership(&uid("ann"), &ws()).await.unwrap().unwrap();
        let issued = sign_in(
            &Accepting,
            &mut TestRng(93),
            Some(&user),
            Some(&member.membership),
            &Password::new("pw").unwrap(),
            ORIGIN,
            Timestamp(11_000),
            &Policy::OBSERVED,
        )
        .unwrap();
        s.issue_login_token(&issued.stored, None).await.unwrap();
        issued.shown.expose().to_owned()
    };
    s.throttle_attempt(
        AttemptKeys {
            account: "acc",
            address: "adr",
        },
        Timestamp(1),
        &ThrottleLimits {
            window_ms: 1_000,
            max_per_account: 3,
            max_per_address: 3,
        },
    )
    .await
    .unwrap();
    // every row of every identity table, as the database holds it
    let mut dump = String::new();
    for table in [
        "crm_auth_user",
        "crm_auth_membership",
        "crm_auth_session",
        "crm_auth_login_token",
        "crm_auth_api_key",
        "crm_auth_attempt",
        "crm_auth_mark",
    ] {
        use crm_store::Store;
        let rows = s
            .read(&format!("SELECT * FROM {table}"), serde_json::Map::new())
            .await
            .unwrap();
        assert!(!rows[0].as_array().unwrap().is_empty(), "{table} has rows");
        dump.push_str(&rows[0].to_string());
    }
    let secrets = [
        e.issued.session_secret.expose().to_owned(),
        e.issued.access.secret.expose().to_owned(),
        e.issued.refresh.secret.expose().to_owned(),
        key.shown.expose().to_owned(),
        login,
    ];
    for secret in &secrets {
        assert!(!dump.contains(secret.as_str()), "a shown secret is stored");
        // nor its body without the prefix
        let body = secret.split_once('_').unwrap().1;
        assert!(!dump.contains(body), "the body of a shown secret is stored");
    }
    // what is stored is the hash
    assert!(dump.contains(&e.session.token_hash.to_hex()));
    // no password, in any form
    assert!(!dump.contains("\"pw\""));
}

async fn the_tables_survive_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    let hash;
    {
        let s = StandaloneStore::open(&path, Options::default())
            .await
            .unwrap();
        with_users(&s, &["ann"]).await;
        let e = exchange(&s, "ann", 71, 10_000).await;
        assert!(s.apply_exchange(&e.consumption, &e.session).await.unwrap());
        hash = e.session.token_hash.clone();
    }
    // let the dropped engine finish shutting down before the directory is opened again
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let s = StandaloneStore::open_existing(&path, Options::default())
        .await
        .unwrap();
    assert!(s.read_identity_mark().await.unwrap().is_some());
    let user = s.user_by_email(&email("ann")).await.unwrap().unwrap();
    assert!(user.password_hash.is_some());
    assert!(s
        .session_by(SessionBy::Token, &hash)
        .await
        .unwrap()
        .is_some());
    let _: Option<StoredUser> = Some(user);
}

tests!(
    the_import_creates_users_without_passwords_and_is_idempotent,
    the_import_keeps_passwords_and_removes_what_it_no_longer_lists,
    a_bad_import_writes_nothing,
    a_password_is_set_and_a_rehash_applies_only_to_the_hash_that_was_verified,
    a_login_token_is_exchanged_once_and_the_session_is_found_three_ways,
    two_exchanges_of_one_login_token_race_and_exactly_one_session_is_made,
    a_failed_exchange_leaves_the_token_unconsumed,
    a_session_is_touched_forward_rotated_once_and_revoked_once,
    the_sessions_of_a_user_are_listed_newest_first_and_revoked_all_at_once,
    an_api_key_is_stored_found_by_hash_and_revoked_once,
    the_throttle_counts_per_account_and_per_address_and_counts_what_it_refuses,
    a_success_takes_its_attempt_back_and_old_rows_are_dropped,
    no_shown_secret_is_in_any_table,
    the_tables_survive_a_reopen,
);
