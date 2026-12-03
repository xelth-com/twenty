//! The continuity check on in-memory databases holding made-up rows of a live store and of stores migrated from it.

use crm_storediff::{check_continuity, continuity_summary, load_continuity_from_db};
use surrealdb::engine::local::{Db, Mem};
use surrealdb::Surreal;

/// The embedded engine overflows the stack of an ordinary test thread: the body runs on a worker with 10 MiB.
fn run_test<F>(future: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
        .expect("runtime");
    runtime.block_on(async move { tokio::spawn(future).await.expect("test body") });
}

async fn run(db: &Surreal<Db>, statement: &str) {
    let mut answer = db.query(statement).await.expect("query");
    answer
        .take::<surrealdb::types::Value>(0)
        .expect("statement");
}

struct Lineage {
    origin: &'static str,
    password_hash: &'static str,
    session_refresh_hash: &'static str,
    key_hash: &'static str,
    events: &'static [(i64, &'static str, &'static str)],
    extra_state_events: i64,
    extra_session: bool,
}

const EVENTS: &[(i64, &str, &str)] = &[
    (1, "created", "a"),
    (2, "updated", "b"),
    (3, "destroyed", "c"),
];

const LIVE: Lineage = Lineage {
    origin: "origin-1",
    password_hash: "$argon2id$one",
    session_refresh_hash: "refresh-1",
    key_hash: "key-1",
    events: EVENTS,
    extra_state_events: 0,
    extra_session: false,
};

async fn store(lineage: &Lineage, event_counter: i64) -> Surreal<Db> {
    let db = Surreal::new::<Mem>(()).await.expect("mem");
    db.use_ns("eck").use_db("crm").await.expect("use");
    run(
        &db,
        &format!(
            "CREATE crm_meta:store SET origin = '{}', schema = 2, seq = {event_counter}",
            lineage.origin
        ),
    )
    .await;
    run(&db, "CREATE crm_state_seq:current SET seq = 5").await;
    run(
        &db,
        &format!(
            "CREATE crm_auth_user:u1 SET email = 'a@b.c', email_key = 'a@b.c', data = {{ password_hash: '{}', name: 'A' }}",
            lineage.password_hash
        ),
    )
    .await;
    run(
        &db,
        &format!(
            "CREATE crm_auth_session:s1 SET token_hash = 't', access_hash = 'a', refresh_hash = '{}', user_id = 'u1', workspace_id = 'w', created_at = 10, revoked = false, data = {{}}",
            lineage.session_refresh_hash
        ),
    )
    .await;
    if lineage.extra_session {
        run(
            &db,
            "CREATE crm_auth_session:s2 SET token_hash = 't2', access_hash = 'a2', refresh_hash = 'r2', user_id = 'u1', workspace_id = 'w', created_at = 11, revoked = false, data = {}",
        )
        .await;
    }
    run(
        &db,
        &format!(
            "CREATE crm_auth_api_key:k1 SET secret_hash = '{}', created_at = 3, data = {{ label: 'k' }}",
            lineage.key_hash
        ),
    )
    .await;
    for (seq, kind, rid) in lineage.events {
        run(
            &db,
            &format!(
                "CREATE type::record('crm_event', 'e{seq}') SET origin = '{}', seq = {seq}, batch = 'b', workspace = 'w', object = 'o', rid = '{rid}', kind = '{kind}', before = null, after = null, actor = 'x', at = 't'",
                lineage.origin
            ),
        )
        .await;
    }
    for n in 0..(3 + lineage.extra_state_events) {
        run(
            &db,
            &format!(
                "CREATE type::record('crm_state_event', 's{n}') SET seq = {}, batch = 'b', kind = 'created', what = 'entity', name = 'n{n}', before = null, after = 'x', at = 't'",
                n + 1
            ),
        )
        .await;
    }
    db
}

async fn read(lineage: &Lineage, counter: i64, label: &str) -> crm_storediff::Continuity {
    let db = store(lineage, counter).await;
    load_continuity_from_db(&db, label).await.expect("load")
}

#[test]
fn a_store_migrated_without_touching_the_lineage_is_continuous_and_may_append_to_the_journals() {
    run_test(async {
        let live = read(&LIVE, 3, "live").await;
        // the migration appended state events, kept every old one, and wrote no record event
        let migrated = read(
            &Lineage {
                extra_state_events: 4,
                ..LIVE
            },
            3,
            "migrated",
        )
        .await;
        let report = check_continuity(&live, &migrated);
        assert!(report.continuous, "{}", continuity_summary(&report));
        let journal = &report.tables["crm_state_event"];
        assert_eq!(
            (
                journal.rows_live,
                journal.rows_other,
                journal.equal,
                journal.only_in_other
            ),
            (3, 7, 3, 4)
        );
        let events = &report.tables["crm_event"];
        assert_eq!(
            (events.rows_live, events.equal, events.different),
            (3, 3, 0)
        );
        let users = &report.tables["crm_auth_user"];
        assert_eq!(
            (
                users.hash_rows_live,
                users.hashes_equal,
                users.hashes_different
            ),
            (1, 1, 0)
        );
        assert!(report.origin_equal);
    });
}

#[test]
fn a_changed_password_hash_is_told_and_the_summary_shows_no_hash() {
    run_test(async {
        let live = read(&LIVE, 3, "live").await;
        let other = read(
            &Lineage {
                password_hash: "$argon2id$two",
                ..LIVE
            },
            3,
            "other",
        )
        .await;
        let report = check_continuity(&live, &other);
        assert!(!report.continuous);
        let users = &report.tables["crm_auth_user"];
        assert_eq!((users.different, users.hashes_different), (1, 1));
        let text = continuity_summary(&report);
        assert!(text.contains("BROKEN"));
        for secret in ["argon2id", "refresh-1", "key-1"] {
            assert!(!text.contains(secret));
            assert!(!serde_json::to_string(&report)
                .expect("json")
                .contains(secret));
        }
    });
}

#[test]
fn a_session_hash_a_key_hash_an_added_session_a_rewritten_event_and_another_origin_each_break_it() {
    run_test(async {
        let live = read(&LIVE, 3, "live").await;
        let broken = [
            (
                "crm_auth_session",
                Lineage {
                    session_refresh_hash: "refresh-2",
                    ..LIVE
                },
            ),
            (
                "crm_auth_api_key",
                Lineage {
                    key_hash: "key-2",
                    ..LIVE
                },
            ),
            (
                "crm_auth_session",
                Lineage {
                    extra_session: true,
                    ..LIVE
                },
            ),
            (
                "crm_event",
                Lineage {
                    events: &[
                        (1, "created", "a"),
                        (2, "updated", "CHANGED"),
                        (3, "destroyed", "c"),
                    ],
                    ..LIVE
                },
            ),
            (
                "crm_event",
                Lineage {
                    events: &[(1, "created", "a"), (2, "updated", "b")],
                    ..LIVE
                },
            ),
        ];
        for (table, lineage) in &broken {
            let other = read(lineage, 3, "other").await;
            let report = check_continuity(&live, &other);
            assert!(
                !report.tables[*table].continuous,
                "{table}: {}",
                continuity_summary(&report)
            );
            assert!(!report.continuous, "{table}");
        }
        let origin = read(
            &Lineage {
                origin: "origin-2",
                ..LIVE
            },
            3,
            "other",
        )
        .await;
        let report = check_continuity(&live, &origin);
        assert!(!report.origin_equal);
        assert!(!report.continuous);
        let behind = read(&LIVE, 2, "other").await;
        assert!(!check_continuity(&live, &behind).counters_not_behind);
    });
}

#[test]
fn an_event_appended_after_the_old_range_is_allowed_only_in_a_journal() {
    run_test(async {
        let live = read(&LIVE, 3, "live").await;
        let appended = read(
            &Lineage {
                events: &[
                    (1, "created", "a"),
                    (2, "updated", "b"),
                    (3, "destroyed", "c"),
                    (4, "created", "d"),
                ],
                ..LIVE
            },
            4,
            "other",
        )
        .await;
        let report = check_continuity(&live, &appended);
        assert_eq!(report.tables["crm_event"].only_in_other, 1);
        assert!(report.continuous, "{}", continuity_summary(&report));
    });
}
