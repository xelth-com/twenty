//! The loader on an in-memory database holding made-up stored rows of two state formats: no format check, no typed row.

use crm_storediff::{
    compare, load_from_db, Options, PART_DEFINITIONS, PART_IDENTITY, PART_RECORDS, PART_ROOTS,
    PART_STATE_ENTITIES, PART_VIEW_ROWS,
};
use serde_json::json;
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

const OBJECT: &str = "0a0b0c0d-0000-4000-8000-000000000001";
const OBJECT_HEX: &str = "0a0b0c0d000040008000000000000001";

async fn database() -> Surreal<Db> {
    let db = Surreal::new::<Mem>(()).await.expect("mem");
    db.use_ns("eck").use_db("crm").await.expect("use");
    db
}

async fn run(db: &Surreal<Db>, statement: &str) {
    let mut answer = db.query(statement).await.expect("query");
    answer
        .take::<surrealdb::types::Value>(0)
        .expect("statement");
}

/// A store as the importer leaves it, with the state of `format` (the loader does not look at it).
async fn store(format: u64, view_name: &str, password: bool) -> Surreal<Db> {
    let db = database().await;
    run(
        &db,
        "CREATE crm_meta:store SET origin = 'o', schema = 2, seq = 0",
    )
    .await;
    run(
        &db,
        &format!("CREATE type::record('crm_r_{OBJECT_HEX}', '11111111-0000-4000-8000-000000000001') SET workspace = 'w', rev = 1, data = {{ id: '11111111-0000-4000-8000-000000000001', city: 'Paris' }}"),
    )
    .await;
    run(
        &db,
        "CREATE crm_state_entity SET type_name = 'Skill', entity_id = 's1', doc = '{\"id\":\"s1\",\"b\":1,\"a\":2}'",
    )
    .await;
    run(&db, "CREATE crm_state_root SET field = 'getViews', args = '', top = '[{\"$ref\":\"View\",\"id\":\"v1\"}]'").await;
    run(
        &db,
        &format!("CREATE crm_state_view_row SET kind = 'view', row_id = 'v1', ord = 4, text = '{{\"id\":\"v1\",\"name\":\"{view_name}\"}}'"),
    )
    .await;
    run(
        &db,
        "CREATE crm_state_control:current SET text = '{\"revision\":3,\"next_ord\":9}'",
    )
    .await;
    run(
        &db,
        &format!("CREATE crm_state_mark:current SET data = {{ format: {format}, entities: 1 }}"),
    )
    .await;
    run(
        &db,
        "CREATE crm_import_mark:current SET data = { objects: 1 }",
    )
    .await;
    let hash = if password {
        "'$argon2id$secret-hash-value'"
    } else {
        "NULL"
    };
    run(
        &db,
        &format!("CREATE crm_auth_user:u1 SET email = 'a@b.c', email_key = 'a@b.c', data = {{ id: 'u1', email: 'a@b.c', password_hash: {hash} }}"),
    )
    .await;
    run(
        &db,
        "CREATE crm_auth_membership:m1 SET user_id = 'u1', workspace_id = 'w', member_id = 'm1', live_key = 'u1/w', data = { id: 'm1', role_id: 'r1' }",
    )
    .await;
    run(&db, "CREATE crm_auth_session:s1 SET token_hash = 't', access_hash = 'a', refresh_hash = 'r', user_id = 'u1', workspace_id = 'w', created_at = 1, revoked = false, data = {}").await;
    db
}

fn definitions() -> serde_json::Value {
    json!({
        "workspaceId": "w",
        "objects": [{"id": OBJECT, "universalIdentifier": "uo", "nameSingular": "person"}],
        "fields": [{"id": "f1", "name": "city", "objectMetadataId": OBJECT}],
        "applications": [{"id": "app", "name": "Custom"}],
    })
}

#[test]
fn every_part_is_read_as_stored_whatever_the_state_format() {
    run_test(async {
        for format in [2, 3] {
            let db = store(format, "All", true).await;
            let snapshot = load_from_db(&db, Some(&definitions()), "A")
                .await
                .expect("loads");
            assert_eq!(snapshot.parts[PART_RECORDS]["record:person"].len(), 1);
            let record = &snapshot.parts[PART_RECORDS]["record:person"]
                ["11111111-0000-4000-8000-000000000001"];
            assert_eq!(record["city"], "Paris");
            assert_eq!(record["$rev"], 1);
            assert_eq!(snapshot.parts[PART_STATE_ENTITIES]["Skill"]["s1"]["a"], 2);
            assert_eq!(
                snapshot.parts[PART_ROOTS]["getViews"][""][0]["$ref"],
                "View"
            );
            let row = &snapshot.parts[PART_VIEW_ROWS]["view"]["v1"];
            assert_eq!(
                (row["name"].as_str(), row["$ord"].as_i64()),
                (Some("All"), Some(4))
            );
            assert_eq!(
                snapshot.parts[PART_DEFINITIONS]["field"]["f1"]["$objectNameSingular"],
                "person"
            );
            assert_eq!(snapshot.marks["crm_state_mark:current"]["format"], format);
            assert_eq!(snapshot.marks["crm_state_control:current"]["revision"], 3);
            assert_eq!(snapshot.marks["crm_import_mark:current"]["objects"], 1);
            assert!(snapshot.marks.contains_key("crm_meta:store"));
            assert_eq!(
                snapshot.tables["crm_auth_session"], 1,
                "sessions are counted, not read"
            );
            assert_eq!(snapshot.tables["crm_state_entity"], 1);
        }
    });
}

#[test]
fn identity_shows_whether_a_password_is_set_and_never_a_hash() {
    run_test(async {
        let set = load_from_db(&store(3, "All", true).await, None, "A")
            .await
            .expect("loads");
        let unset = load_from_db(&store(3, "All", false).await, None, "B")
            .await
            .expect("loads");
        let user = &set.parts[PART_IDENTITY]["user"]["u1"];
        assert_eq!(user["data"]["password_hash"], "set");
        assert_eq!(
            unset.parts[PART_IDENTITY]["user"]["u1"]["data"]["password_hash"],
            "unset"
        );
        assert_eq!(
            set.parts[PART_IDENTITY]["membership"]["m1"]["data"]["role_id"],
            "r1"
        );
        let text = serde_json::to_string(&set.parts).expect("json");
        assert!(!text.contains("argon2") && !text.contains("secret-hash-value"));
        let report = compare(&set, &unset, &Options::default());
        assert_eq!(
            report.parts[PART_IDENTITY]["user"].changed_keys["data.password_hash"],
            1
        );
        let text = serde_json::to_string(&report).expect("json");
        assert!(!text.contains("argon2") && !text.contains("secret-hash-value"));
    });
}

#[test]
fn two_stores_of_two_formats_compare_with_the_difference_named() {
    run_test(async {
        let a = load_from_db(&store(2, "All", true).await, Some(&definitions()), "A")
            .await
            .expect("loads");
        let b = load_from_db(
            &store(3, "Everything", true).await,
            Some(&definitions()),
            "B",
        )
        .await
        .expect("loads");
        let report = compare(&a, &b, &Options::default());
        assert_eq!(report.parts[PART_VIEW_ROWS]["view"].changed_keys["name"], 1);
        assert_eq!(report.parts[PART_RECORDS]["record:person"].equal, 1);
        assert_eq!(
            report.marks["crm_state_mark:current"].changes[0].key,
            "format"
        );
        assert!(report.marks["crm_state_control:current"].equal);
    });
}

#[test]
fn a_database_with_no_table_of_ours_loads_empty() {
    run_test(async {
        let db = database().await;
        let snapshot = load_from_db(&db, None, "empty").await.expect("loads");
        assert!(snapshot.parts.is_empty() && snapshot.marks.is_empty());
    });
}
