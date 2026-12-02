//! Executed tests of the local commands (WP-065b): `user set-password`, `user list`, `key issue`, `key revoke`,
//! `key list`, `session revoke-all`, each run on a store directory on disk, as the binary runs them.

use std::io::Cursor;

use crm_auth::{
    exchange_login_token, sign_in, Argon2Hasher, ClientInfo, MembershipId, Password, Policy,
    RngCoreAdapter, SecretHash, SecretKind, StoredMembership, Timestamp, UserId, WorkspaceId,
};
use crm_gateway::commands::{is_command, run_with};
use crm_store::{
    AuthStore, IdentityImport, ImportedUser, MembershipRecord, Options, SessionBy, StandaloneStore,
};
use rand_core::OsRng;
use serde_json::json;

fn run<F>(future: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async move { tokio::spawn(future).await.unwrap() });
}

const WS: &str = "20202020-1c25-4d02-bf25-6aeccf7ea419";

async fn seed(path: &std::path::Path) {
    let s = StandaloneStore::open(path, Options::default())
        .await
        .unwrap();
    let serde_json::Value::Object(public) = json!({"displayName": "x"}) else {
        unreachable!()
    };
    s.replace_identity(IdentityImport {
        workspace: WorkspaceId::new(WS).unwrap(),
        users: vec![ImportedUser {
            id: UserId::new("user-ann").unwrap(),
            email: "ann@example.test".into(),
        }],
        memberships: vec![MembershipRecord {
            membership: StoredMembership {
                id: MembershipId::new("member-ann").unwrap(),
                user_id: UserId::new("user-ann").unwrap(),
                workspace_id: WorkspaceId::new(WS).unwrap(),
                deleted_at: None,
            },
            user_workspace_id: None,
            member_id: "member-ann".into(),
            role_id: None,
        }],
        roles: 1,
        public_workspace: public,
        reference: "Twenty v2.59.3".into(),
        source: "http://127.0.0.1:3411".into(),
        at: "2026-11-20T06:00:00.000000Z".into(),
        at_ms: Timestamp(1_795_156_000_000),
    })
    .await
    .unwrap();
    drop(s);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
}

async fn command(args: &[&str], stdin: &str) -> (anyhow::Result<()>, String) {
    let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
    let mut out = Vec::new();
    let result = run_with(
        &args,
        &mut Cursor::new(stdin.as_bytes().to_vec()),
        false,
        &mut out,
    )
    .await;
    // a command's store is dropped when it ends; the engine finishes shutting down before the next one opens it
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    (result, String::from_utf8(out).unwrap())
}

#[test]
fn the_commands_work_on_a_store_directory_and_print_no_hash_and_no_password() {
    run(async {
        assert!(is_command(&["user".into(), "list".into()]));
        assert!(!is_command(&[]));
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("store");
        seed(&store).await;
        let path = store.to_str().unwrap();

        let (r, out) = command(&["user", "list", "--store", path], "").await;
        r.unwrap();
        assert!(
            out.contains("ann@example.test\tpassword: not set\tlive\tuser-ann"),
            "{out}"
        );

        // the password comes from standard input, one line; a line end is not part of it
        let secret = "a password with spaces and ünïcode";
        let (r, out) = command(
            &[
                "user",
                "set-password",
                "--store",
                path,
                "--email",
                "ANN@example.test",
            ],
            &format!("{secret}\r\n"),
        )
        .await;
        r.unwrap();
        assert_eq!(out.trim(), "password set for ann@example.test");
        assert!(!out.contains(secret));
        let (_, out) = command(&["user", "list", "--store", path], "").await;
        assert!(out.contains("password: set"), "{out}");
        assert!(!out.contains("argon2"), "a hash is never printed: {out}");

        // what was stored verifies the password (and only it) - the crate's own check
        {
            let s = StandaloneStore::open_existing(&store, Options::default())
                .await
                .unwrap();
            let user = s.user_by_email("ann@example.test").await.unwrap().unwrap();
            let hash = user.password_hash.clone().unwrap();
            // (dropped with the block, below)
            assert!(hash
                .as_phc_str()
                .starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
            let member = s
                .membership(&user.id, &WorkspaceId::new(WS).unwrap())
                .await
                .unwrap()
                .unwrap();
            let try_sign_in = |text: &str| {
                sign_in(
                    &Argon2Hasher::new(),
                    &mut RngCoreAdapter(OsRng),
                    Some(&user),
                    Some(&member.membership),
                    &Password::new(text).unwrap(),
                    "http://127.0.0.1:3460",
                    Timestamp(1_795_156_121_000),
                    &Policy::OBSERVED,
                )
                .is_ok()
            };
            assert!(try_sign_in(secret));
            assert!(!try_sign_in("another"));
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;

        // refusals: an empty input, an unknown user, an argument that is not known, a password in the arguments
        let (r, _) = command(
            &[
                "user",
                "set-password",
                "--store",
                path,
                "--email",
                "ann@example.test",
            ],
            "",
        )
        .await;
        assert!(r
            .unwrap_err()
            .to_string()
            .contains("standard input is empty"));
        let (r, _) = command(
            &[
                "user",
                "set-password",
                "--store",
                path,
                "--email",
                "nobody@example.test",
            ],
            "x\n",
        )
        .await;
        assert!(r.unwrap_err().to_string().contains("no user"));
        let (r, _) = command(
            &[
                "user",
                "set-password",
                "--store",
                path,
                "--email",
                "ann@example.test",
                "--password",
                "x",
            ],
            "x\n",
        )
        .await;
        assert!(r.unwrap_err().to_string().contains("unknown option"));
        let (r, _) = command(
            &[
                "user",
                "set-password",
                "--store",
                dir.path().join("none").to_str().unwrap(),
                "--email",
                "a@example.test",
            ],
            "x\n",
        )
        .await;
        assert!(r.is_err());
        assert!(
            !dir.path().join("none").exists(),
            "no command creates a store"
        );

        // keys: issued once with a name and a role, listed, revoked, revoked again
        let (r, out) = command(
            &[
                "key",
                "issue",
                "--store",
                path,
                "--name",
                "ci key",
                "--role",
                "role-admin",
                "--expires-days",
                "30",
            ],
            "",
        )
        .await;
        r.unwrap();
        let key_id = out
            .lines()
            .find_map(|l| l.strip_prefix("id "))
            .unwrap()
            .to_owned();
        let shown = out
            .lines()
            .find_map(|l| l.strip_prefix("secret "))
            .unwrap()
            .to_owned();
        assert!(shown.starts_with("key_") && shown.len() == 47);
        let (_, listed) = command(&["key", "list", "--store", path], "").await;
        assert!(listed.contains(&key_id) && listed.contains("ci key") && listed.contains("live"));
        assert!(
            !listed.contains(&shown),
            "the secret is shown once, by `key issue`"
        );
        {
            let s = StandaloneStore::open_existing(&store, Options::default())
                .await
                .unwrap();
            let hash = SecretHash::from_presented(SecretKind::ApiKey, &shown).unwrap();
            let k = s.api_key(&hash).await.unwrap().unwrap();
            assert_eq!(k.workspace_id.as_str(), WS);
            assert!(k.expires_at.is_some());
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let (r, out) = command(&["key", "revoke", "--store", path, "--id", &key_id], "").await;
        r.unwrap();
        assert!(out.starts_with("revoked "));
        let (_, out) = command(&["key", "revoke", "--store", path, "--id", &key_id], "").await;
        assert!(out.starts_with("already revoked"));
        let (_, listed) = command(&["key", "list", "--store", path], "").await;
        assert!(listed.contains("revoked"));
        let (r, _) = command(
            &["key", "issue", "--store", path, "--name", "", "--role", "r"],
            "",
        )
        .await;
        assert!(r.is_err());

        // sessions: revoke-all for a user
        {
            let s = StandaloneStore::open_existing(&store, Options::default())
                .await
                .unwrap();
            let user = s.user_by_email("ann@example.test").await.unwrap().unwrap();
            let member = s
                .membership(&user.id, &WorkspaceId::new(WS).unwrap())
                .await
                .unwrap()
                .unwrap();
            let issued = sign_in(
                &Argon2Hasher::new(),
                &mut RngCoreAdapter(OsRng),
                Some(&user),
                Some(&member.membership),
                &Password::new(secret).unwrap(),
                "http://o",
                Timestamp(1_795_156_121_000),
                &Policy::OBSERVED,
            )
            .unwrap();
            s.issue_login_token(&issued.stored, None).await.unwrap();
            let ex = exchange_login_token(
                &mut RngCoreAdapter(OsRng),
                issued.shown.expose(),
                "http://o",
                &WorkspaceId::new(WS).unwrap(),
                Some(&issued.stored),
                Some(&member.membership),
                ClientInfo::default(),
                Timestamp(1_795_156_121_000),
                &Policy::OBSERVED,
            )
            .unwrap();
            assert!(s
                .apply_exchange(&ex.consumption, &ex.session)
                .await
                .unwrap());
            drop(s);
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            let (r, out) = command(
                &[
                    "session",
                    "revoke-all",
                    "--store",
                    path,
                    "--email",
                    "ann@example.test",
                ],
                "",
            )
            .await;
            r.unwrap();
            assert!(out.starts_with("revoked 1 sessions"), "{out}");
            let s = StandaloneStore::open_existing(&store, Options::default())
                .await
                .unwrap();
            let found = s
                .session_by(SessionBy::Token, &ex.session.token_hash)
                .await
                .unwrap()
                .unwrap();
            assert!(found.revoked_at.is_some());
        }
    });
}

async fn set(path: &str) {
    command(
        &[
            "user",
            "set-password",
            "--store",
            path,
            "--email",
            "ann@example.test",
        ],
        "a password
",
    )
    .await
    .0
    .unwrap();
}

#[test]
fn set_password_notes_its_step_in_a_seed_record_that_is_there_and_makes_none() {
    use crm_store::seed::{SeedCoverage, SeedParts, Watermark, SEED_VERSION, STEP_SET_PASSWORD};
    use crm_store::{read_seed_record, SeedRecord, Store};
    run(async {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("store");
        seed(&store).await;
        let path = store.to_str().unwrap();
        set(path).await;
        {
            let s = StandaloneStore::open_existing(&store, Options::default())
                .await
                .unwrap();
            assert!(
                read_seed_record(&s).await.unwrap().is_none(),
                "a store with no record stays without"
            );
            s.set_seed_record(&SeedRecord {
                version: SEED_VERSION,
                label: None,
                dump_sha256: None,
                source: "http://127.0.0.1:3431".into(),
                release: "v2.59.3".into(),
                at: "2026-12-02T18:00:00.000000Z".into(),
                parts: SeedParts::default(),
                coverage: SeedCoverage::default(),
                watermark: Watermark::default(),
                steps: vec![],
                recorded: None,
                migrations: vec![],
            })
            .await
            .unwrap();
        }
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        set(path).await;
        set(path).await;
        let s = StandaloneStore::open_existing(&store, Options::default())
            .await
            .unwrap();
        let record = read_seed_record(&s).await.unwrap().unwrap();
        assert_eq!(
            record.steps.len(),
            1,
            "the step is noted once, whatever the number of runs"
        );
        assert_eq!(record.steps[0].name, STEP_SET_PASSWORD);
        assert!(
            record.parts == SeedParts::default(),
            "no part is changed by a password"
        );
    });
}
