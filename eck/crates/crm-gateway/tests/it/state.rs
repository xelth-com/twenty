//! Native serving of workspace state (WP-062): the gateway router with a `Native` that has a stored
//! state (built from committed recorded answers), a mock upstream on an ephemeral port, and real HTTP
//! between them. Acceptance 4: the stale mark - a forwarded mutation sets it, state reads are no
//! longer served, a re-import clears it, and an operation of the data file's no-state list does not
//! set it.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::extract::{Request, State};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use axum::Router;
use crm_core::metadata::model::{FieldMetadata, ObjectMetadata, WorkspaceMetadata};
use crm_core::metadata::FieldType;
use crm_core::order::TextOrder;
use crm_gateway::app;
use crm_gateway::config::{Config, Unserved};
use crm_gateway::native::{Native, SERVED_HEADER, UNSUPPORTED_CODE};
use crm_state::config::Config as StateConfig;
use crm_state::locale::LocaleTexts;
use crm_state::norm::Normaliser;
use crm_state::schema::Schema;
use crm_store::{read_state_mark, Options as StoreOptions, StandaloneStore, StateImport, Store};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use uuid::Uuid;

/// The release the gateway is built for (`eck/REFERENCE_VERSION`): its recordings are read.
const RELEASE: &str = env!("ECK_REFERENCE_VERSION");

fn eck() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(eck().join(rel)).unwrap()
}

/// Runs on a worker thread of a runtime with 10 MiB stacks (the embedded engine overflows an
/// ordinary test thread's).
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

fn workspace() -> WorkspaceMetadata {
    let id = FieldMetadata {
        id: Uuid::new_v4(),
        universal_identifier: "idField".into(),
        name: "id".into(),
        field_type: FieldType::Uuid,
        is_nullable: true,
        is_active: true,
        default_value: None,
        options: None,
        settings: None,
        relation: None,
    };
    WorkspaceMetadata::new(
        Uuid::from_u128(0x2020_2020_1c25_4d02_bf25_6aec_cf7e_a419),
        vec![ObjectMetadata {
            id: Uuid::from_u128(0x1000),
            name_singular: "person".into(),
            name_plural: "people".into(),
            is_active: true,
            is_system: false,
            is_standard_app: true,
            node_owned: false,
            fields: vec![id],
        }],
    )
}

/// The query and the recorded answer of one root field of document 11.
fn recorded(field: &str) -> (String, Value) {
    let query = read(&format!(
        "contract/{RELEASE}/schema/full-selection/{field}.graphql"
    ));
    let answer: Value = serde_json::from_str(&read(&format!(
        "contract/{RELEASE}/non-record-state/{field}.key.json"
    )))
    .unwrap();
    (query, answer)
}

/// The rows of an import of the roots named, made the way the importer makes them.
fn import_of(fields: &[&str]) -> StateImport {
    let schema = Schema::from_introspection(
        &serde_json::from_str(&read(&format!("contract/{RELEASE}/schema/metadata.json"))).unwrap(),
    )
    .unwrap();
    let mut n = Normaliser::new(&schema);
    for f in fields {
        let (q, a) = recorded(f);
        n.ingest_response(&q, None, &Value::Null, &a).unwrap();
    }
    let (state, conflicts) = n.finish().unwrap();
    assert!(conflicts.is_empty());
    StateImport::from_stored(
        state.to_stored(),
        StateConfig::parse(&read("compat/workspace-state.json"))
            .unwrap()
            .reference,
        "http://127.0.0.1:3411".into(),
        "2026-11-20T10:00:00.000000Z".into(),
        vec![],
    )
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
    store: Arc<StandaloneStore>,
}

const ROOTS: [&str; 2] = ["timelineActivityTypes", "findManyLogicFunctions"];

async fn rig(unserved: Unserved) -> Rig {
    let store = Arc::new(
        StandaloneStore::in_memory(StoreOptions::default())
            .await
            .unwrap(),
    );
    store.replace_state(import_of(&ROOTS)).await.unwrap();
    let mut native = Native::new(
        store.clone(),
        workspace(),
        &["person".to_string()],
        unserved,
        TextOrder::Refuse,
    )
    .await
    .unwrap();
    native.enable_state();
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
        store,
    }
}

async fn post(rig: &Rig, body: Value) -> (reqwest::StatusCode, reqwest::header::HeaderMap, Value) {
    let response = reqwest::Client::new()
        .post(format!("http://{}/metadata", rig.gateway))
        .json(&body)
        .send()
        .await
        .unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    (status, headers, response.json::<Value>().await.unwrap())
}

fn native(headers: &reqwest::header::HeaderMap) -> bool {
    headers.get(SERVED_HEADER).is_some_and(|v| v == "native")
}

async fn stale_reason(rig: &Rig) -> Option<String> {
    read_state_mark(rig.store.as_ref())
        .await
        .unwrap()
        .unwrap()
        .stale
        .map(|s| s.reason)
}

#[test]
fn a_state_read_is_answered_from_the_store_equal_to_the_recorded_answer() {
    run(async {
        let rig = rig(Unserved::Refuse).await;
        for field in ROOTS {
            let (query, answer) = recorded(field);
            let (status, headers, body) =
                post(&rig, json!({"query": query, "variables": {}})).await;
            assert_eq!(status, 200);
            assert!(native(&headers), "{field}");
            assert_eq!(
                body.to_string(),
                json!({"data": answer["data"]}).to_string(),
                "{field}: equal, key order included"
            );
        }
        assert!(
            rig.upstream.bodies.lock().unwrap().is_empty(),
            "nothing reached the upstream"
        );
        // a request of a field that is not imported is the proxy's, and the reference's validation error
        // for a field that does not exist is the reference's own shape
        let (_, headers, body) =
            post(&rig, json!({"query": "{ timelineActivityTypes { nmae } }"})).await;
        assert!(native(&headers));
        assert_eq!(
            body["errors"][0]["extensions"]["code"],
            "GRAPHQL_VALIDATION_FAILED"
        );
        assert_eq!(
            body["errors"][0]["message"],
            "Cannot query field \"nmae\" on type \"TimelineActivityType\". Did you mean \"name\"?"
        );
        assert!(body.get("data").is_none());
        let (_, headers, body) = post(&rig, json!({"query": "{ currentUser { id } }"})).await;
        assert!(!native(&headers));
        assert_eq!(body["data"]["from"], "upstream");
        assert_eq!(stale_reason(&rig).await, None);
    });
}

/// The texts of a locale that shows every label of the timeline activity types in capitals.
fn in_capitals(locale: &str) -> LocaleTexts {
    let schema = Schema::from_introspection(
        &serde_json::from_str(&read(&format!("contract/{RELEASE}/schema/metadata.json"))).unwrap(),
    )
    .unwrap();
    let config = StateConfig::parse(&read("compat/workspace-state.json")).unwrap();
    let (query, answer) = recorded("timelineActivityTypes");
    let pass = |answer: &Value| {
        let mut n = Normaliser::new(&schema);
        n.ingest_response(&query, None, &Value::Null, answer)
            .unwrap();
        n.seen_texts(&config).unwrap()
    };
    LocaleTexts::from_passes(locale, &pass(&answer), &pass(&capitals(&answer)))
}

fn capitals(answer: &Value) -> Value {
    let mut answer = answer.clone();
    for t in answer["data"]["timelineActivityTypes"]
        .as_array_mut()
        .unwrap()
    {
        t["label"] = json!(t["label"].as_str().unwrap().to_uppercase());
    }
    answer
}

#[test]
fn only_the_imported_languages_are_served() {
    run(async {
        let rig = rig(Unserved::Refuse).await;
        let (query, recorded_answer) = recorded("timelineActivityTypes");
        let ask = |locale: Option<&'static str>| {
            let url = format!("http://{}/metadata", rig.gateway);
            let body = json!({"query": query.clone(), "variables": {}});
            async move {
                let mut request = reqwest::Client::new().post(url).json(&body);
                if let Some(l) = locale {
                    request = request.header("x-locale", l);
                }
                let response = request.send().await.unwrap();
                (
                    native(response.headers()),
                    response.json::<Value>().await.unwrap(),
                )
            }
        };
        assert!(ask(None).await.0, "no x-locale is the stored language");
        assert!(ask(Some("en")).await.0);
        let (served, body) = ask(Some("de-DE")).await;
        assert!(!served);
        assert_eq!(body["errors"][0]["extensions"]["code"], UNSUPPORTED_CODE);
        assert!(
            body["errors"][0]["message"]
                .as_str()
                .unwrap()
                .contains("de-DE"),
            "{body}"
        );
        // imported in it, it is served; the header is read as the reference reads it, and another language stays refused
        rig.store
            .replace_state(
                import_of(&ROOTS)
                    .with_locales(vec![("de-DE".into(), in_capitals("de-DE").to_text())]),
            )
            .await
            .unwrap();
        for asked in ["de-DE", "de", "de-AT"] {
            let (served, body) = ask(Some(asked)).await;
            assert!(served, "{asked}: {body}");
            assert_eq!(
                body.to_string(),
                json!({"data": capitals(&recorded_answer)["data"]}).to_string()
            );
        }
        assert_eq!(
            ask(Some("xx")).await.1.to_string(),
            json!({"data": recorded_answer["data"]}).to_string(),
            "a locale the reference does not know is English"
        );
        assert!(!ask(Some("fr-FR")).await.0);
    });
}

#[test]
fn the_stale_mark() {
    run(async {
        let rig = rig(Unserved::Refuse).await;
        let (query, _) = recorded("timelineActivityTypes");
        let read = json!({"query": query, "variables": {}});

        // an operation of the no-state list does not set the mark: analytics, the live-update registry, the sign-in exchange
        for mutation in [
            "mutation { trackAnalytics(type: PAGEVIEW, name: \"Twenty\", properties: {}) { success } }",
            "mutation { addQueryToEventStream(input: {eventStreamId: \"a\", queryId: \"b\", queryInput: {}}) }",
            "mutation { getAuthTokensFromLoginToken(loginToken: \"x\", origin: \"o\") { tokens { accessOrWorkspaceAgnosticToken { token } } } }",
        ] {
            let (_, headers, body) = post(&rig, json!({"query": mutation})).await;
            assert!(!native(&headers));
            assert_eq!(body["data"]["from"], "upstream", "{mutation}: forwarded");
        }
        assert_eq!(
            stale_reason(&rig).await,
            None,
            "the listed operations changed nothing"
        );
        let (_, headers, _) = post(&rig, read.clone()).await;
        assert!(native(&headers), "still served");

        // a document that does not parse is the reference's to reject: no mark
        let (_, headers, _) = post(&rig, json!({"query": "mutation { updateView("})).await;
        assert!(!native(&headers));
        assert_eq!(stale_reason(&rig).await, None);

        // one of the seventeen view mutations is served by this gateway, never forwarded and never a reason for the mark
        // (WP-064): with no caller known (this rig has no native identity) it is refused by name
        let (_, headers, body) = post(&rig, json!({"query": "mutation UpdateView($id: String!, $input: UpdateViewInput!) { updateView(id: $id, input: $input) { id } }", "variables": {"id": "v", "input": {"name": "x"}}})).await;
        assert!(!native(&headers));
        assert_eq!(
            body["errors"][0]["extensions"]["code"], UNSUPPORTED_CODE,
            "{body}"
        );
        assert!(
            body["errors"][0]["message"]
                .as_str()
                .unwrap()
                .contains("native identity"),
            "{body}"
        );
        assert_eq!(
            stale_reason(&rig).await,
            None,
            "a refused view write does not mark the state"
        );
        assert!(
            rig.upstream
                .bodies
                .lock()
                .unwrap()
                .iter()
                .all(|b| !b.contains("UpdateViewInput")),
            "the view mutation was not forwarded"
        );

        // the sixteen the rule refuses by name (a delete among them) are not forwarded either, and set no mark
        let (_, headers, body) = post(&rig, json!({"query": "mutation DeleteView($id: String!) { deleteView(id: $id) { id } }", "variables": {"id": "v"}})).await;
        assert!(!native(&headers));
        assert_eq!(
            body["errors"][0]["extensions"]["code"], UNSUPPORTED_CODE,
            "{body}"
        );
        assert_eq!(stale_reason(&rig).await, None);

        // a mutation that is no view mutation and not on the list: forwarded, and the mark is set before it goes
        let (_, headers, body) = post(&rig, json!({"query": "mutation CreateOneField($input: CreateOneFieldMetadataInput!) { createOneField(input: $input) { id } }", "variables": {"input": {}}})).await;
        assert!(!native(&headers));
        assert_eq!(
            body["data"]["from"], "upstream",
            "the mutation went on to the reference"
        );
        let reason = stale_reason(&rig).await.expect("the mark is set");
        assert!(reason.contains("createOneField"), "{reason}");

        // state reads are no longer served: refused by name, and the log says why
        let (status, headers, body) = post(&rig, read.clone()).await;
        assert_eq!(status, 200);
        assert!(!native(&headers));
        assert_eq!(body["errors"][0]["extensions"]["code"], UNSUPPORTED_CODE);
        assert!(
            body["errors"][0]["message"]
                .as_str()
                .unwrap()
                .contains("stale"),
            "{body}"
        );
        assert!(
            rig.upstream
                .bodies
                .lock()
                .unwrap()
                .iter()
                .all(|b| !b.contains("timelineActivityTypes")),
            "a refused read is not forwarded"
        );

        // a re-import replaces the state and clears the mark; reads are served again
        let written = rig.store.replace_state(import_of(&ROOTS)).await.unwrap();
        assert_eq!(
            (written.created, written.updated, written.removed),
            (0, 0, 0),
            "the same state: nothing changed"
        );
        assert_eq!(stale_reason(&rig).await, None);
        let (_, headers, _) = post(&rig, read.clone()).await;
        assert!(native(&headers));
    });
}

#[test]
fn a_stale_state_read_is_forwarded_when_unserved_is_forward() {
    run(async {
        let rig = rig(Unserved::Forward).await;
        let (query, _) = recorded("timelineActivityTypes");
        let read = json!({"query": query, "variables": {}});
        let (_, headers, _) = post(&rig, read.clone()).await;
        assert!(native(&headers));
        // not JSON at all: it may be a file upload, so the state is stale; the request goes on
        let response = reqwest::Client::new()
            .post(format!("http://{}/metadata", rig.gateway))
            .header("content-type", "multipart/form-data; boundary=x")
            .body("--x--")
            .send()
            .await
            .unwrap();
        assert_eq!(response.headers().get("x-from").unwrap(), "upstream");
        assert!(stale_reason(&rig).await.unwrap().contains("not JSON"));
        let (_, headers, body) = post(&rig, read).await;
        assert!(!native(&headers));
        assert_eq!(
            body["data"]["from"], "upstream",
            "forwarded, the reference answers"
        );
    });
}

#[test]
fn replacing_the_state_makes_events_for_what_changed() {
    run(async {
        let store = StandaloneStore::in_memory(StoreOptions::default())
            .await
            .unwrap();
        let first = store.replace_state(import_of(&ROOTS)).await.unwrap();
        assert!(
            first.created > 0 && first.updated == 0 && first.removed == 0 && first.unchanged == 0
        );
        assert_eq!(
            first.last_seq - first.first_seq + 1,
            first.created as u64,
            "one event per row"
        );
        // the same import again: nothing to write, no event
        let again = store.replace_state(import_of(&ROOTS)).await.unwrap();
        assert_eq!((again.created, again.updated, again.removed), (0, 0, 0));
        assert_eq!(again.unchanged, first.created);
        assert_eq!(again.first_seq, 0);
        // fewer roots: the rows of the others are gone
        let fewer = store.replace_state(import_of(&ROOTS[..1])).await.unwrap();
        assert!(fewer.removed > 0, "{fewer:?}");
        assert_eq!(fewer.first_seq, first.last_seq + 1, "the sequence goes on");
    });
}

/// The store of a gateway that was started on a state of an older format (format 1: what the code before view rows wrote; format 2:
/// the view rows of v2.59.3): the gateway does not start native state, and says which command imports the state again. No converter
/// and no second reader (one of format 4 or 5 is filled by `crm-import`, one of format 2 migrated by `crm-migrate`).
#[test]
fn a_store_of_format_1_is_not_opened_for_native_state_and_the_message_names_the_command() {
    a_store_of_an_older_format_is_not_opened(1, "version: 1");
}

#[test]
fn a_store_of_format_2_is_not_opened_for_native_state_and_the_message_names_the_command() {
    a_store_of_an_older_format_is_not_opened(
        2,
        "version: 2, format: 2, revision: 0, view_rows: 0, change: null",
    );
}

#[test]
fn a_store_of_format_4_is_not_opened_for_native_state_and_the_message_names_the_command() {
    // its navigation menu items are answers, not rows
    a_store_of_an_older_format_is_not_opened(
        4,
        "version: 2, format: 4, revision: 0, view_rows: 0, change: null",
    );
}

fn a_store_of_an_older_format_is_not_opened(format: u32, mark_fields: &'static str) {
    run(async move {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store");
        drop(
            StandaloneStore::open(&path, StoreOptions::default())
                .await
                .unwrap(),
        );
        crm_store::wait_until_closed(&path).await.unwrap();
        {
            let db = surrealdb::Surreal::new::<surrealdb::engine::local::SurrealKv>(path.clone())
                .await
                .unwrap();
            db.use_ns("eck").use_db("crm").await.unwrap();
            let reference = StateConfig::parse(&read("compat/workspace-state.json"))
                .unwrap()
                .reference;
            db.query(format!(
                "UPSERT crm_state_mark:current SET data = {{ {mark_fields}, generation: 'g', reference: '{reference}',                  source: 'http://127.0.0.1:3411', at: '2026-11-20T10:00:00.000000Z', entities: 0, roots: 0, left_out: [], stale: null }}"
            ))
            .await
            .unwrap()
            .check()
            .unwrap();
        }
        crm_store::wait_until_closed(&path).await.unwrap();
        let store = Arc::new(
            StandaloneStore::open_existing(&path, StoreOptions::default())
                .await
                .unwrap(),
        );
        let person = ["person".to_string()];
        let opened = || {
            Native::new(
                store.clone(),
                workspace(),
                &person,
                Unserved::Refuse,
                TextOrder::Refuse,
            )
        };
        let refused = format!("{:#}", opened().await.err().unwrap());
        assert!(refused.contains(&format!("format {format}")), "{refused}");
        assert!(refused.contains("reads format 6"), "{refused}");
        assert!(refused.contains("--fill-definitions"), "{refused}");
        assert!(
            refused.contains("crm-import --state-only"),
            "the message names the command: {refused}"
        );
        // after the import of the current format the same store opens
        store.replace_state(import_of(&ROOTS)).await.unwrap();
        opened().await.map(|_| ()).unwrap();
    });
}
