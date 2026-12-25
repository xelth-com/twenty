//! Integration tests of native serving (WP-036): the gateway router with a
//! `Native` on an in-memory store, a mock upstream on an ephemeral port, and
//! real HTTP between them.

mod common;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::extract::{Request, State};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use axum::Router;
use crm_core::document::canonicalize;
use crm_core::metadata::model::{FieldMetadata, ObjectMetadata, RelationInfo, WorkspaceMetadata};
use crm_core::metadata::{FieldType, RelationType};
use crm_core::order::TextOrder;
use crm_gateway::app;
use crm_gateway::config::{Config, NativeConfig, Unserved};
use crm_gateway::native::{Native, Verdict, SERVED_HEADER, UNSUPPORTED_CODE};
use crm_gateway::snapshot::Models;
use crm_store::{Change, Options as StoreOptions, RecordKey, StandaloneStore, Store, WriteBatch};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use uuid::Uuid;

const WORKSPACE: u128 = 0x2020_2020_1c25_4d02_bf25_6aec_cf7e_a419;
const PERSON: u128 = 0x1000;
const COMPANY: u128 = 0x2000;

fn field(name: &str, field_type: FieldType) -> FieldMetadata {
    FieldMetadata {
        id: Uuid::new_v4(),
        universal_identifier: format!("{name}Field"),
        name: name.to_string(),
        field_type,
        is_nullable: true,
        is_active: true,
        default_value: None,
        options: None,
        settings: None,
        relation: None,
    }
}

fn workspace() -> WorkspaceMetadata {
    let mut company = field("company", FieldType::Relation);
    company.relation = Some(RelationInfo {
        relation_type: Some(RelationType::ManyToOne),
        target_object_id: Some(Uuid::from_u128(COMPANY)),
        target_field_id: None,
        morph_id: None,
    });
    let object =
        |id: u128, singular: &str, plural: &str, fields: Vec<FieldMetadata>| ObjectMetadata {
            id: Uuid::from_u128(id),
            name_singular: singular.into(),
            name_plural: plural.into(),
            is_active: true,
            is_system: false,
            is_standard_app: true,
            node_owned: false,
            fields,
        };
    WorkspaceMetadata::new(
        Uuid::from_u128(WORKSPACE),
        vec![
            object(
                PERSON,
                "person",
                "people",
                vec![
                    field("id", FieldType::Uuid),
                    field("name", FieldType::FullName),
                    field("position", FieldType::Position),
                    field("deletedAt", FieldType::DateTime),
                    company,
                ],
            ),
            object(
                COMPANY,
                "company",
                "companies",
                vec![
                    field("id", FieldType::Uuid),
                    field("name", FieldType::Text),
                    field("deletedAt", FieldType::DateTime),
                ],
            ),
        ],
    )
    .with_system_fields(|_| Some(false))
}

/// Runs on a worker thread of a runtime with 10 MiB stacks (the embedded
/// engine overflows an ordinary test thread's).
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

async fn store_with_three_people(ws: &WorkspaceMetadata) -> Arc<dyn Store> {
    let store = StandaloneStore::in_memory(StoreOptions::default())
        .await
        .unwrap();
    let person = ws.object_by_id(Uuid::from_u128(PERSON)).unwrap();
    let changes = (1..=3u128)
        .map(|n| {
            let id = Uuid::from_u128(0x2020_2020_0000_4000_8000_0000_0000_0000 + n);
            let input = json!({"id": id.to_string(), "name": {"firstName": format!("P{n}")}, "position": n});
            Change::Create {
                key: RecordKey {
                    workspace: Uuid::from_u128(WORKSPACE),
                    object: person.id,
                    id,
                },
                data: canonicalize(person, input.as_object().unwrap()).unwrap(),
            }
        })
        .collect();
    store
        .apply(WriteBatch::new(
            "2026-11-19T00:00:00.000000Z",
            json!({}),
            changes,
        ))
        .await
        .unwrap();
    store
        .replace_state(common::import_of(&crm_state::norm::State::default()))
        .await
        .unwrap();
    Arc::new(store)
}

#[derive(Clone, Default)]
struct Upstream {
    bodies: Arc<Mutex<Vec<String>>>,
}

async fn upstream_handler(State(up): State<Upstream>, req: Request) -> Response {
    let (_, body) = req.into_parts();
    let bytes = axum::body::to_bytes(body, 1 << 20).await.unwrap();
    up.bodies
        .lock()
        .unwrap()
        .push(String::from_utf8_lossy(&bytes).into_owned());
    ([("x-from", "upstream")], r#"{"data":{"from":"upstream"}}"#).into_response()
}

async fn serve(router: Router) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    addr
}

struct Rig {
    gateway: SocketAddr,
    upstream: Upstream,
}

async fn rig(objects: &[&str], unserved: Unserved) -> Rig {
    let ws = workspace();
    let store = store_with_three_people(&ws).await;
    let objects: Vec<String> = objects.iter().map(|s| s.to_string()).collect();
    let native = Native::new(store, ws, &objects, unserved, TextOrder::Refuse)
        .await
        .unwrap();
    native.ensure_objects().await.unwrap();
    let upstream = Upstream::default();
    let upstream_addr = serve(
        Router::new()
            .fallback(any(upstream_handler))
            .with_state(upstream.clone()),
    )
    .await;
    let config = Config {
        listen: "127.0.0.1:0".parse().unwrap(),
        upstream: format!("http://{upstream_addr}"),
        connect_timeout: std::time::Duration::from_millis(5000),
    };
    let router = app::router_with(&config, None, Some(Arc::new(native))).unwrap();
    Rig {
        gateway: serve(router).await,
        upstream,
    }
}

async fn post(rig: &Rig, body: Value) -> (reqwest::StatusCode, reqwest::header::HeaderMap, Value) {
    let response = reqwest::Client::new()
        .post(format!("http://{}/graphql", rig.gateway))
        .json(&body)
        .send()
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response.json::<Value>().await.unwrap();
    (status, headers, body)
}

fn query(text: &str) -> Value {
    json!({"query": text, "variables": {}})
}

#[test]
fn a_native_answer_carries_the_header_and_the_upstream_sees_nothing() {
    run(async {
        let rig = rig(&["person", "company"], Unserved::Refuse).await;
        let (status, headers, body) = post(
            &rig,
            json!({"operationName": "AggregatePeople",
                "query": "query AggregatePeople($filter: PersonFilterInput) { people(filter: $filter) { totalCount __typename } }",
                "variables": {"filter": {}}}),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(headers.get(SERVED_HEADER).unwrap(), "native");
        assert_eq!(
            body,
            json!({"data": {"people": {"totalCount": 3, "__typename": "PersonConnection"}}})
        );
        let (_, _, body) = post(
            &rig,
            query("query { people(first: 2, orderBy: [{position: DescNullsLast}]) { edges { node { name { firstName } } } pageInfo { hasNextPage } } }"),
        )
        .await;
        assert_eq!(
            body["data"]["people"]["edges"],
            json!([{"node": {"name": {"firstName": "P3"}}}, {"node": {"name": {"firstName": "P2"}}}])
        );
        assert!(rig.upstream.bodies.lock().unwrap().is_empty());
    });
}

#[test]
fn a_record_request_that_is_not_served_is_refused_with_a_name_and_never_forwarded() {
    run(async {
        let rig = rig(&["person"], Unserved::Refuse).await;
        // an operator we do not implement
        let (status, headers, body) = post(
            &rig,
            query(
                "query { people(filter: {name: {firstName: {startsWith: \"P\"}}}) { totalCount } }",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(headers.get(SERVED_HEADER).is_none());
        assert_eq!(body["errors"][0]["extensions"]["code"], UNSUPPORTED_CODE);
        let message = body["errors"][0]["message"].as_str().unwrap();
        assert!(
            message.contains("startsWith") && message.contains("firstName"),
            "{message}"
        );
        // an object that is not in the list
        let (_, _, body) = post(&rig, query("query { companies { totalCount } }")).await;
        assert_eq!(body["errors"][0]["extensions"]["code"], UNSUPPORTED_CODE);
        assert!(body["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("company"));
        // a write
        let (_, _, body) = post(&rig, query("mutation { createPerson(data: {}) { id } }")).await;
        assert_eq!(body["errors"][0]["extensions"]["code"], UNSUPPORTED_CODE);
        // an aggregate we do not serve
        let (_, _, body) = post(&rig, query("query { people { countUniqueValuesName } }")).await;
        assert!(body["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("countUniqueValuesName"));
        // records mixed with a static field
        let (_, _, body) = post(
            &rig,
            query("query { people { totalCount } currentUser { id } }"),
        )
        .await;
        assert_eq!(body["errors"][0]["extensions"]["code"], UNSUPPORTED_CODE);
        assert!(
            rig.upstream.bodies.lock().unwrap().is_empty(),
            "nothing reached the upstream"
        );
    });
}

#[test]
fn unserved_forward_hands_the_request_on_unchanged() {
    run(async {
        let rig = rig(&["person"], Unserved::Forward).await;
        let body = query("query { companies { totalCount } }");
        let (status, headers, answer) = post(&rig, body.clone()).await;
        assert_eq!(status, 200);
        assert!(headers.get(SERVED_HEADER).is_none());
        assert_eq!(headers.get("x-from").unwrap(), "upstream");
        assert_eq!(answer, json!({"data": {"from": "upstream"}}));
        let seen = rig.upstream.bodies.lock().unwrap().clone();
        assert_eq!(seen.len(), 1);
        assert_eq!(serde_json::from_str::<Value>(&seen[0]).unwrap(), body);
        // what is served is still served natively
        let (_, headers, _) = post(&rig, query("query { people { totalCount } }")).await;
        assert_eq!(headers.get(SERVED_HEADER).unwrap(), "native");
    });
}

#[test]
fn what_is_not_a_record_request_is_forwarded_whatever_the_mode() {
    run(async {
        let rig = rig(&["person", "company"], Unserved::Refuse).await;
        let (_, headers, body) = post(&rig, query("query { currentUser { id } }")).await;
        assert_eq!(headers.get("x-from").unwrap(), "upstream");
        assert_eq!(body["data"]["from"], "upstream");
        // a batch, and a body that is not JSON, are not classified here
        let client = reqwest::Client::new();
        let batch = client
            .post(format!("http://{}/graphql", rig.gateway))
            .json(&json!([{"query": "query { people { totalCount } }"}]))
            .send()
            .await
            .unwrap();
        assert_eq!(batch.headers().get("x-from").unwrap(), "upstream");
        let text = client
            .post(format!("http://{}/graphql", rig.gateway))
            .body("not json")
            .send()
            .await
            .unwrap();
        assert_eq!(text.headers().get("x-from").unwrap(), "upstream");
        // other methods and paths
        let get = client
            .get(format!("http://{}/graphql", rig.gateway))
            .send()
            .await
            .unwrap();
        assert_eq!(get.headers().get("x-from").unwrap(), "upstream");
        let metadata = client
            .post(format!("http://{}/metadata", rig.gateway))
            .json(&query("query { people { totalCount } }"))
            .send()
            .await
            .unwrap();
        assert_eq!(metadata.headers().get("x-from").unwrap(), "upstream");
        assert_eq!(rig.upstream.bodies.lock().unwrap().len(), 5);
    });
}

// ---- start-up: the store must be the import of the definitions (WP-050) -------------------------------------------

const PET: u128 = 0x3000;

/// `definitions.json` in the metadata API's form: three objects with the least fields a read needs.
fn definitions_json(workspace: u128) -> Value {
    let object = |id: u128, singular: &str, plural: &str| {
        let id = Uuid::from_u128(id).to_string();
        json!({"id": id, "universalIdentifier": id, "nameSingular": singular, "namePlural": plural,
               "isActive": true, "isSystem": false, "isRemote": false, "applicationId": null})
    };
    json!({
        "workspaceId": Uuid::from_u128(workspace).to_string(),
        "objects": [
            object(PERSON, "person", "people"),
            object(COMPANY, "company", "companies"),
            object(PET, "pet", "pets"),
        ],
        "fields": definition_fields(),
        "applications": []
    })
}

/// `id` and `deletedAt` of every object: what a read of a table needs.
fn definition_fields() -> Vec<Value> {
    let mut fields = Vec::new();
    for (n, object) in [PERSON, COMPANY, PET].into_iter().enumerate() {
        for (m, (name, field_type)) in [("id", "UUID"), ("deletedAt", "DATE_TIME")]
            .into_iter()
            .enumerate()
        {
            let id = Uuid::from_u128(0x10_0000 + (n * 10 + m) as u128).to_string();
            fields.push(json!({
                "id": id, "universalIdentifier": id,
                "objectMetadataId": Uuid::from_u128(object).to_string(),
                "name": name, "type": field_type, "isNullable": true, "isUnique": false, "isActive": true, "isSystem": false,
                "defaultValue": null, "options": null, "settings": null, "morphId": null,
                "relation": null, "morphRelations": null
            }));
        }
    }
    fields
}

fn marked(id: u128, name: &str, records: u64) -> crm_store::MarkedObject {
    crm_store::MarkedObject {
        id: Uuid::from_u128(id),
        name: name.into(),
        records,
        withheld: Vec::new(),
    }
}

fn mark_of(workspace: u128, objects: Vec<crm_store::MarkedObject>) -> crm_store::ImportMark {
    crm_store::ImportMark {
        workspace: Uuid::from_u128(workspace),
        source: "http://127.0.0.1:3411".into(),
        at: "2026-11-19T10:00:00.000000Z".into(),
        objects,
        viewer_scoped: Vec::new(),
        format: crm_store::IMPORT_FORMAT,
    }
}

/// A directory holding `definitions.json` and, when `store` is given, `store/` made by the real store: with a mark and the
/// workspace state of those definitions, or empty.
async fn imported(
    definitions_workspace: u128,
    store: Option<Option<crm_store::ImportMark>>,
) -> (tempfile::TempDir, NativeConfig) {
    let dir = tempfile::tempdir().unwrap();
    let state = common::state_of(&definitions_json(definitions_workspace));
    std::fs::write(
        dir.path().join("definitions.json"),
        state.definitions_document().unwrap().to_string(),
    )
    .unwrap();
    if let Some(mark) = store {
        let s = StandaloneStore::open(&dir.path().join("store"), StoreOptions::default())
            .await
            .unwrap();
        if let Some(mark) = mark {
            s.set_import_mark(&mark).await.unwrap();
            s.replace_state(common::import_of(&state)).await.unwrap();
        }
    }
    crm_store::wait_until_closed(&dir.path().join("store"))
        .await
        .unwrap();
    let config = NativeConfig {
        store: dir.path().join("store"),
        definitions: dir.path().join("definitions.json"),
        objects: None,
        unserved: Unserved::Refuse,
        text_order: TextOrder::Refuse,
        writes: false,
    };
    (dir, config)
}

fn listing(root: &std::path::Path) -> std::collections::BTreeSet<String> {
    fn walk(
        base: &std::path::Path,
        dir: &std::path::Path,
        out: &mut std::collections::BTreeSet<String>,
    ) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            out.insert(
                path.strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
            );
            if path.is_dir() {
                walk(base, &path, out);
            }
        }
    }
    let mut out = std::collections::BTreeSet::new();
    walk(root, root, &mut out);
    out
}

const LOOPBACK: &str = "127.0.0.1:3410";

#[test]
fn native_serving_will_not_start_on_a_non_loopback_address() {
    run(async {
        let (_dir, config) = imported(WORKSPACE, None).await;
        for bad in ["0.0.0.0:3410", "192.168.0.7:3410", "[::]:3410"] {
            let err = Native::open(&config, bad.parse().unwrap())
                .await
                .err()
                .unwrap();
            assert!(format!("{err:#}").contains("loopback"), "{bad}: {err:#}");
        }
    });
}

#[test]
fn start_up_needs_the_definitions_file() {
    run(async {
        let (dir, config) = imported(WORKSPACE, None).await;
        std::fs::remove_file(dir.path().join("definitions.json")).unwrap();
        let err = Native::open(&config, LOOPBACK.parse().unwrap())
            .await
            .err()
            .unwrap();
        assert!(format!("{err:#}").contains("definitions.json"), "{err:#}");
    });
}

#[test]
fn start_up_on_a_missing_directory_is_refused_by_name_and_creates_nothing() {
    run(async {
        let (dir, config) = imported(WORKSPACE, None).await;
        let before = listing(dir.path());
        let err = Native::open(&config, LOOPBACK.parse().unwrap())
            .await
            .err()
            .unwrap();
        let text = format!("{err:#}");
        assert!(
            text.contains("no store") && text.contains(&config.store.display().to_string()),
            "{text}"
        );
        assert!(!config.store.exists());
        assert_eq!(listing(dir.path()), before);
    });
}

#[test]
fn start_up_on_an_empty_directory_is_refused_and_it_stays_empty() {
    run(async {
        let (dir, mut config) = imported(WORKSPACE, None).await;
        let empty = dir.path().join("empty");
        std::fs::create_dir(&empty).unwrap();
        config.store = empty.clone();
        let before = listing(dir.path());
        let err = Native::open(&config, LOOPBACK.parse().unwrap())
            .await
            .err()
            .unwrap();
        let text = format!("{err:#}");
        assert!(
            text.contains("no store") && text.contains("holds no SurrealKV database"),
            "{text}"
        );
        assert!(listing(&empty).is_empty());
        assert_eq!(listing(dir.path()), before);
    });
}

#[test]
fn start_up_one_directory_too_high_is_refused_and_creates_nothing() {
    // the incident: the gateway was pointed at the directory above the store
    // and made an empty store there, answering `totalCount: 0` as native
    run(async {
        let (dir, mut config) = imported(
            WORKSPACE,
            Some(Some(mark_of(WORKSPACE, vec![marked(PERSON, "person", 3)]))),
        )
        .await;
        config.store = dir.path().to_path_buf();
        let before = listing(dir.path());
        assert!(before.contains("store/manifest"), "{before:?}");
        let err = Native::open(&config, LOOPBACK.parse().unwrap())
            .await
            .err()
            .unwrap();
        assert!(
            format!("{err:#}").contains("holds no SurrealKV database"),
            "{err:#}"
        );
        assert_eq!(listing(dir.path()), before);
    });
}

#[test]
fn start_up_on_a_store_without_a_mark_is_refused_and_says_what_to_do() {
    run(async {
        let (_dir, config) = imported(WORKSPACE, Some(None)).await;
        let err = Native::open(&config, LOOPBACK.parse().unwrap())
            .await
            .err()
            .unwrap();
        let text = format!("{err:#}");
        assert!(
            text.contains("no import mark")
                && text.contains("--mark-only")
                && text.contains("--verify"),
            "{text}"
        );
    });
}

#[test]
fn start_up_on_a_store_of_an_older_import_format_is_refused_and_says_to_import_again() {
    // a store imported before WP-052 keeps an empty text as null; its mark carries no format, which reads as 1
    run(async {
        let old = crm_store::ImportMark {
            format: 1,
            ..mark_of(WORKSPACE, vec![marked(PERSON, "person", 3)])
        };
        let (_dir, config) = imported(WORKSPACE, Some(Some(old))).await;
        let err = Native::open(&config, LOOPBACK.parse().unwrap())
            .await
            .err()
            .unwrap();
        let text = format!("{err:#}");
        assert!(
            text.contains("import format 1")
                && text.contains("format 2")
                && text.contains("Import again")
                && text.contains("--verify"),
            "{text}"
        );
    });
}

#[test]
fn start_up_on_a_store_of_the_current_import_format_is_served() {
    run(async {
        for format in [crm_store::IMPORT_FORMAT, crm_store::IMPORT_FORMAT + 1] {
            let current = crm_store::ImportMark {
                format,
                ..mark_of(WORKSPACE, vec![marked(PERSON, "person", 3)])
            };
            let (_dir, config) = imported(WORKSPACE, Some(Some(current))).await;
            Native::open(&config, LOOPBACK.parse().unwrap())
                .await
                .map(|_| ())
                .unwrap_or_else(|e| panic!("format {format} must be served: {e:#}"));
        }
    });
}

#[test]
fn start_up_refuses_by_name_a_store_whose_last_migration_did_not_finish_and_serves_one_that_did() {
    use crm_store::seed::{
        Migration, SeedCoverage, SeedParts, SeedRecord, Watermark, MIGRATION_COMPLETE,
        MIGRATION_IN_PROGRESS, SEED_VERSION,
    };
    run(async {
        for (state, served) in [
            (MIGRATION_IN_PROGRESS, false),
            ("anything else", false),
            (MIGRATION_COMPLETE, true),
        ] {
            let current = mark_of(WORKSPACE, vec![marked(PERSON, "person", 3)]);
            let (dir, config) = imported(WORKSPACE, Some(Some(current))).await;
            let store = StandaloneStore::open_existing(&config.store, StoreOptions::default())
                .await
                .unwrap();
            store
                .set_seed_record(&SeedRecord {
                    version: SEED_VERSION,
                    label: None,
                    dump_sha256: None,
                    source: "http://127.0.0.1:3441".into(),
                    release: "v2.65.1".into(),
                    at: "2026-12-03T10:00:00.000000Z".into(),
                    parts: SeedParts::default(),
                    coverage: SeedCoverage::default(),
                    watermark: Watermark::default(),
                    steps: Vec::new(),
                    recorded: None,
                    migrations: vec![Migration {
                        at: "2026-12-03T10:00:00.000000Z".into(),
                        from_release: "v2.59.3".into(),
                        to_release: "v2.65.1".into(),
                        from_seed: "dump".into(),
                        state_events: (1, 2),
                        record_events: 0,
                        state: state.into(),
                    }],
                })
                .await
                .unwrap();
            drop(store);
            crm_store::wait_until_closed(&dir.path().join("store"))
                .await
                .unwrap();
            let opened = Native::open(&config, LOOPBACK.parse().unwrap()).await;
            if served {
                opened
                    .map(|_| ())
                    .unwrap_or_else(|e| panic!("{state}: {e:#}"));
            } else {
                let text = format!("{:#}", opened.err().expect(state));
                assert!(
                    text.starts_with("migration-incomplete") && text.contains("did not finish"),
                    "{state}: {text}"
                );
            }
            drop(dir);
        }
    });
}

#[test]
fn start_up_on_a_store_without_a_workspace_state_is_refused_and_names_the_command() {
    run(async {
        let (dir, config) = imported(WORKSPACE, Some(None)).await;
        let store = StandaloneStore::open_existing(&config.store, StoreOptions::default())
            .await
            .unwrap();
        store
            .set_import_mark(&mark_of(WORKSPACE, vec![marked(PERSON, "person", 3)]))
            .await
            .unwrap();
        drop(store);
        crm_store::wait_until_closed(&dir.path().join("store"))
            .await
            .unwrap();
        let err = Native::open(&config, LOOPBACK.parse().unwrap())
            .await
            .err()
            .unwrap();
        let text = format!("{err:#}");
        assert!(
            text.contains("no imported workspace state")
                && text.contains("crm-import --state-only --from"),
            "{text}"
        );
    });
}

#[test]
fn start_up_with_a_file_that_is_not_what_the_state_holds_is_refused_with_the_difference() {
    run(async {
        let (_dir, config) = imported(
            WORKSPACE,
            Some(Some(mark_of(WORKSPACE, vec![marked(PERSON, "person", 3)]))),
        )
        .await;
        let text = std::fs::read_to_string(&config.definitions).unwrap();
        std::fs::write(&config.definitions, text.replace("companies", "firms")).unwrap();
        let err = Native::open(&config, LOOPBACK.parse().unwrap())
            .await
            .err()
            .unwrap();
        let text = format!("{err:#}");
        assert!(
            text.contains("definitions.json")
                && text.contains(".namePlural: file \"firms\", state \"companies\"")
                && text.contains("--check-definitions"),
            "{text}"
        );
    });
}

#[test]
fn start_up_on_a_store_marked_for_another_workspace_is_refused() {
    run(async {
        let other: u128 = 0x7777;
        let (_dir, config) = imported(
            WORKSPACE,
            Some(Some(mark_of(other, vec![marked(PERSON, "person", 3)]))),
        )
        .await;
        let err = Native::open(&config, LOOPBACK.parse().unwrap())
            .await
            .err()
            .unwrap();
        let text = format!("{err:#}");
        assert!(
            text.contains("workspace")
                && text.contains(&Uuid::from_u128(other).to_string())
                && text.contains(&Uuid::from_u128(WORKSPACE).to_string()),
            "{text}"
        );
    });
}

#[test]
fn start_up_refuses_a_mark_of_objects_the_definitions_do_not_have() {
    run(async {
        let (_dir, config) = imported(
            WORKSPACE,
            Some(Some(mark_of(WORKSPACE, vec![marked(0x9999, "rocket", 1)]))),
        )
        .await;
        let err = Native::open(&config, LOOPBACK.parse().unwrap())
            .await
            .err()
            .unwrap();
        assert!(format!("{err:#}").contains("rocket"), "{err:#}");
    });
}

#[test]
fn start_up_refuses_an_object_that_is_not_in_the_mark() {
    run(async {
        let (_dir, mut config) = imported(
            WORKSPACE,
            Some(Some(mark_of(WORKSPACE, vec![marked(PERSON, "person", 3)]))),
        )
        .await;
        config.objects = Some(vec!["person".into(), "pets".into()]);
        let err = Native::open(&config, LOOPBACK.parse().unwrap())
            .await
            .err()
            .unwrap();
        let text = format!("{err:#}");
        assert!(
            text.contains("pets")
                && text.contains("not in the import mark")
                && text.contains("Marked: person"),
            "{text}"
        );
    });
}

#[test]
fn a_marked_store_starts_serves_what_is_marked_and_never_what_is_not() {
    run(async {
        // person: marked with no record (an empty list is true); company: marked;
        // pet: in the definitions, not in the mark.
        let (_dir, config) = imported(
            WORKSPACE,
            Some(Some(mark_of(
                WORKSPACE,
                vec![marked(PERSON, "person", 0), marked(COMPANY, "company", 0)],
            ))),
        )
        .await;
        let native = Native::open(&config, LOOPBACK.parse().unwrap())
            .await
            .unwrap();
        let body = |text: &str| serde_json::to_vec(&json!({"query": text})).unwrap();
        match native
            .handle(&body("query Q { people { totalCount } }"))
            .await
        {
            crm_gateway::native::Verdict::Answer(answer) => {
                assert_eq!(answer["data"]["people"]["totalCount"], 0);
            }
            other => panic!("{other:?}"),
        }
        match native
            .handle(&body("query Q { pets { totalCount } }"))
            .await
        {
            crm_gateway::native::Verdict::Refused(answer) => {
                let message = answer["errors"][0]["message"].as_str().unwrap();
                assert!(
                    message.contains("pet") && message.contains("not served natively"),
                    "{message}"
                );
                assert_eq!(answer["errors"][0]["extensions"]["code"], UNSUPPORTED_CODE);
            }
            other => panic!("{other:?}"),
        }
    });
}

/// WP-052: the objects the mark lists as viewer-scoped are refused by name with a start-up from the mark, and a
/// mark that lists one the definitions do not have is the mark of other definitions.
#[test]
fn a_viewer_scoped_object_of_the_mark_is_refused_by_name_and_the_others_are_served() {
    run(async {
        let mut mark = mark_of(
            WORKSPACE,
            vec![marked(PERSON, "person", 0), marked(COMPANY, "company", 0)],
        );
        mark.viewer_scoped = vec![Uuid::from_u128(COMPANY)];
        let (_dir, config) = imported(WORKSPACE, Some(Some(mark.clone()))).await;
        let native = Native::open(&config, LOOPBACK.parse().unwrap())
            .await
            .unwrap();
        let body = |text: &str| serde_json::to_vec(&json!({"query": text})).unwrap();
        match native
            .handle(&body("query Q { companies { totalCount } }"))
            .await
        {
            crm_gateway::native::Verdict::Refused(answer) => {
                let message = answer["errors"][0]["message"].as_str().unwrap();
                assert!(
                    message.contains(
                        "records of `company` depend on who asks; sessions are not built yet"
                    ),
                    "{message}"
                );
                assert_eq!(answer["errors"][0]["extensions"]["code"], UNSUPPORTED_CODE);
            }
            other => panic!("{other:?}"),
        }
        match native
            .handle(&body("query Q { people { totalCount } }"))
            .await
        {
            crm_gateway::native::Verdict::Answer(answer) => {
                assert_eq!(answer["data"]["people"]["totalCount"], 0);
            }
            other => panic!("{other:?}"),
        }
        drop(native);
        // an id the definitions do not have
        mark.viewer_scoped = vec![Uuid::from_u128(0x9999)];
        let (_dir, config) = imported(WORKSPACE, Some(Some(mark))).await;
        let err = Native::open(&config, LOOPBACK.parse().unwrap())
            .await
            .err()
            .unwrap();
        let text = format!("{err:#}");
        assert!(
            text.contains("viewer-scoped") && text.contains("definitions"),
            "{text}"
        );
    });
}

/// State and records imported again while the gateway runs: the next request is answered by the model of that import.
#[test]
fn a_state_imported_again_is_served_by_its_own_model() {
    run(async {
        let definitions = definitions_json(WORKSPACE);
        let store = Arc::new(
            StandaloneStore::in_memory(StoreOptions::default())
                .await
                .unwrap(),
        );
        common::hold_model(&store, &definitions).await;
        let models = Models::OfState(common::serving(&["person"]));
        let native = Native::over(store.clone(), models, Unserved::Refuse)
            .await
            .unwrap();
        native.ensure_objects().await.unwrap();
        let counted = |plural: &str| {
            let text = format!("query Q {{ {plural} {{ totalCount }} }}");
            serde_json::to_vec(&json!({ "query": text })).unwrap()
        };
        let answer = json!({"data": {"people": {"totalCount": 0}}});
        assert_eq!(
            native.handle(&counted("people")).await,
            Verdict::Answer(answer)
        );
        assert_eq!(native.handle(&counted("folk")).await, Verdict::Forward);

        let renamed = definitions.to_string().replace("\"people\"", "\"folk\"");
        common::hold_model(&store, &serde_json::from_str(&renamed).unwrap()).await;
        let answer = json!({"data": {"folk": {"totalCount": 0}}});
        assert_eq!(
            native.handle(&counted("folk")).await,
            Verdict::Answer(answer)
        );
        assert_eq!(native.handle(&counted("people")).await, Verdict::Forward);
    });
}

#[test]
fn an_object_named_but_unknown_is_a_start_up_error() {
    run(async {
        let ws = workspace();
        let store = store_with_three_people(&ws).await;
        let err = Native::new(
            store,
            ws,
            &["rocket".to_string()],
            Unserved::Refuse,
            TextOrder::Refuse,
        )
        .await
        .err()
        .unwrap();
        assert!(format!("{err:#}").contains("rocket"), "{err:#}");
    });
}

/// `validate.dup.root`: the same group-by root twice in one document (aliases do not matter) is answered the reference's sentence
/// before any root runs, `data` empty; the same for a list root is not recorded for the group-by and stays refused by name.
#[test]
fn a_group_by_root_twice_is_answered_as_the_reference_answers() {
    run(async {
        let rig = rig(&["person"], Unserved::Refuse).await;
        let (status, headers, body) = post(
            &rig,
            query("{ a: peopleGroupBy(groupBy: [{name: {firstName: true}}], limit: 1) { totalCount } b: peopleGroupBy(groupBy: [{name: {lastName: true}}], limit: 1) { totalCount } }"),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(headers.get(SERVED_HEADER).unwrap(), "native");
        assert_eq!(
            body,
            json!({"data": {}, "errors": [{"message": "Duplicate root resolver: \"peopleGroupBy\"", "extensions": {"code": "BAD_USER_INPUT"}}]})
        );
        let (_, _, body) = post(
            &rig,
            query("{ a: people { totalCount } b: people { totalCount } }"),
        )
        .await;
        assert_eq!(body["errors"][0]["extensions"]["code"], UNSUPPORTED_CODE);
        assert!(rig.upstream.bodies.lock().unwrap().is_empty());
    });
}
