//! The stale mark and the routing of `/metadata` (WP-064 stage 3, part A): through the gateway router, over real HTTP, with a
//! store that counts every stale mark and a proxy that counts every request it is sent - once with a reference configured,
//! once with none (`Extras::no_upstream`).
//!
//! * With **no upstream** nothing is ever marked stale: what would be forwarded is refused by name before any write.
//! * A document whose root fields, **resolved through fragments** (named or inline), include a view mutation is never
//!   forwarded and never marks anything; it goes to the native route, which refuses every shape it did not observe.
//! * A **JSON array** (a batch): any element with a view mutation refuses the whole body by name; with an upstream the old rule
//!   (mark, forward) stays for a batch that holds none.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::extract::{Request, State};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use axum::Router;
use crm_core::metadata::model::{FieldMetadata, ObjectMetadata, WorkspaceMetadata};
use crm_core::metadata::FieldType;
use crm_core::order::TextOrder;
use crm_gateway::app::{self, Extras};
use crm_gateway::config::{Config, Unserved};
use crm_gateway::native::{Native, UNSUPPORTED_CODE};
use crm_state::config::Config as StateConfig;
use crm_state::norm::Normaliser;
use crm_state::schema::Schema;
use crm_store::{
    read_state_mark, Applied, Bindings, Event, IndexSpec, IndexState, Options as StoreOptions,
    StandaloneStore, StateChange, StateChangeWritten, StateImport, StateWriteError, StateWritten,
    Store, StoreError, WriteBatch,
};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use uuid::Uuid;

const VIEW: &str = "33f6e1f1-22e8-49a7-a622-09e79e403907";

/// The release the gateway is built for (`eck/REFERENCE_VERSION`): its recordings are read.
const RELEASE: &str = env!("ECK_REFERENCE_VERSION");

fn eck() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(eck().join(rel)).unwrap()
}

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

const ROOT: &str = "timelineActivityTypes";

fn state_read() -> Value {
    json!({
        "query": read(&format!("contract/{RELEASE}/schema/full-selection/{ROOT}.graphql")),
        "variables": {}
    })
}

fn import() -> StateImport {
    let schema = Schema::from_introspection(
        &serde_json::from_str(&read(&format!("contract/{RELEASE}/schema/metadata.json"))).unwrap(),
    )
    .unwrap();
    let mut n = Normaliser::new(&schema);
    let answer: Value = serde_json::from_str(&read(&format!(
        "contract/{RELEASE}/non-record-state/{ROOT}.key.json"
    )))
    .unwrap();
    n.ingest_response(
        state_read()["query"].as_str().unwrap(),
        None,
        &Value::Null,
        &answer,
    )
    .unwrap();
    let (state, _) = n.finish().unwrap();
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

/// A store that counts the stale marks and every other write.
struct Counting {
    inner: Arc<StandaloneStore>,
    stale: AtomicUsize,
    writes: AtomicUsize,
}

#[async_trait]
impl Store for Counting {
    async fn read(&self, q: &str, b: Bindings) -> Result<Vec<Value>, StoreError> {
        self.inner.read(q, b).await
    }
    async fn apply(&self, batch: WriteBatch) -> Result<Applied, StoreError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.inner.apply(batch).await
    }
    async fn events_after(&self, after: u64, limit: usize) -> Result<Vec<Event>, StoreError> {
        self.inner.events_after(after, limit).await
    }
    async fn ensure_object(&self, w: Uuid, o: Uuid) -> Result<(), StoreError> {
        self.inner.ensure_object(w, o).await
    }
    async fn ensure_index(&self, o: Uuid, s: &IndexSpec) -> Result<IndexState, StoreError> {
        self.inner.ensure_index(o, s).await
    }
    async fn indexes(&self, o: Uuid) -> Result<Vec<(IndexSpec, IndexState)>, StoreError> {
        self.inner.indexes(o).await
    }
    async fn replace_state(&self, i: StateImport) -> Result<StateWritten, StoreError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.inner.replace_state(i).await
    }
    async fn write_state_change(
        &self,
        change: StateChange,
    ) -> Result<StateChangeWritten, StateWriteError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.inner.write_state_change(change).await
    }
    async fn mark_state_stale(&self, at: &str, reason: &str) -> Result<(), StoreError> {
        self.stale.fetch_add(1, Ordering::SeqCst);
        self.inner.mark_state_stale(at, reason).await
    }
    fn origin(&self) -> &str {
        self.inner.origin()
    }
}

/// The proxy behind the gateway: counts what it is sent.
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
    store: Arc<Counting>,
    configured: bool,
}

/// The gateway with native state; `configured`: a reference behind it, or none at all (the proxy still runs and counts, so a
/// request that reached it anyway would be seen).
async fn rig(configured: bool) -> Rig {
    let inner = Arc::new(
        StandaloneStore::in_memory(StoreOptions::default())
            .await
            .unwrap(),
    );
    inner.replace_state(import()).await.unwrap();
    let store = Arc::new(Counting {
        inner,
        stale: AtomicUsize::new(0),
        writes: AtomicUsize::new(0),
    });
    let mut native = Native::new(
        store.clone(),
        workspace(),
        &["person".to_string()],
        Unserved::Refuse,
        TextOrder::Refuse,
    )
    .unwrap();
    native.enable_state().await.unwrap();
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
    let extras = Extras {
        no_upstream: !configured,
        ..Extras::default()
    };
    let router = app::router_full(&config, None, Some(Arc::new(native)), extras).unwrap();
    Rig {
        gateway: serve(router).await,
        upstream,
        store,
        configured,
    }
}

async fn post_raw(rig: &Rig, content_type: &str, body: String) -> (bool, Value) {
    let response = reqwest::Client::new()
        .post(format!("http://{}/metadata", rig.gateway))
        .header("content-type", content_type)
        .body(body)
        .send()
        .await
        .unwrap();
    let from_upstream = response.headers().get("x-from").is_some();
    let text = response.text().await.unwrap();
    (
        from_upstream,
        serde_json::from_str(&text).unwrap_or(Value::String(text)),
    )
}

async fn post(rig: &Rig, body: Value) -> (bool, Value) {
    post_raw(rig, "application/json", body.to_string()).await
}

fn forwards(rig: &Rig) -> usize {
    rig.upstream.bodies.lock().unwrap().len()
}

fn stale_marks(rig: &Rig) -> usize {
    rig.store.stale.load(Ordering::SeqCst)
}

async fn is_stale(rig: &Rig) -> bool {
    read_state_mark(rig.store.as_ref())
        .await
        .unwrap()
        .unwrap()
        .stale
        .is_some()
}

fn refused_by_name(body: &Value) -> bool {
    body["errors"][0]["extensions"]["code"] == UNSUPPORTED_CODE
}

/// The state is still served: the read is answered from the store.
async fn still_served(rig: &Rig) {
    let (from_upstream, body) = post(rig, state_read()).await;
    assert!(!from_upstream);
    assert!(
        body["data"][ROOT].is_array(),
        "the state read is served: {body}"
    );
}

/// A view mutation inside a fragment at the root, as `named` or inline, in a document that also asks something else (`mixed`).
fn fragment_documents() -> Vec<(&'static str, Value)> {
    let update = format!("updateView(id: \"{VIEW}\", input: {{ name: \"x\" }}) {{ id }}");
    vec![
        (
            "a named root fragment",
            json!({"query": format!("mutation M {{ ...F }} fragment F on Mutation {{ {update} }}"), "operationName": "M"}),
        ),
        (
            "an inline root fragment",
            json!({"query": format!("mutation M {{ ... on Mutation {{ {update} }} }}")}),
        ),
        (
            "an inline fragment in a named fragment",
            json!({"query": format!("mutation M {{ ...F }} fragment F on Mutation {{ ... on Mutation {{ {update} }} }}")}),
        ),
        (
            "a mixed document through a fragment",
            json!({"query": format!("mutation M {{ trackAnalytics(type: PAGEVIEW, name: \"x\", properties: {{}}) {{ success }} ...F }} fragment F on Mutation {{ {update} }}")}),
        ),
        (
            "the variables form inside a fragment",
            json!({
                "query": "mutation UpdateView($id: String!, $input: UpdateViewInput!) { ...F } fragment F on Mutation { updateView(id: $id, input: $input) { id } }",
                "variables": {"id": VIEW, "input": {"name": "x"}}
            }),
        ),
    ]
}

fn create_one_field() -> Value {
    json!({"query": "mutation CreateOneField($input: CreateOneFieldMetadataInput!) { createOneField(input: $input) { id } }", "variables": {"input": {}}})
}

fn plain_update_view() -> Value {
    json!({"query": "mutation UpdateView($id: String!, $input: UpdateViewInput!) { updateView(id: $id, input: $input) { id } }", "variables": {"id": VIEW, "input": {"name": "x"}}})
}

#[test]
fn a_view_mutation_in_a_root_fragment_is_never_forwarded_and_marks_nothing() {
    for configured in [true, false] {
        run(async move {
            let rig = rig(configured).await;
            for (what, doc) in fragment_documents() {
                let (from_upstream, body) = post(&rig, doc).await;
                assert!(
                    !from_upstream,
                    "{what} (upstream {configured}): not forwarded"
                );
                assert!(refused_by_name(&body), "{what}: refused by name: {body}");
            }
            assert_eq!(forwards(&rig), 0, "nothing reached the proxy");
            assert_eq!(stale_marks(&rig), 0, "no stale mark was written");
            assert_eq!(
                rig.store.writes.load(Ordering::SeqCst),
                0,
                "no write at all"
            );
            assert!(!is_stale(&rig).await);
            still_served(&rig).await;
        });
    }
}

#[test]
fn a_batch_with_a_view_mutation_is_refused_whole_and_marks_nothing() {
    for configured in [true, false] {
        run(async move {
            let rig = rig(configured).await;
            let mut fragment = fragment_documents().remove(0).1;
            fragment.as_object_mut().unwrap().remove("operationName");
            for (what, batch) in [
                (
                    "a plain view mutation first",
                    json!([plain_update_view(), create_one_field()]),
                ),
                (
                    "a plain view mutation last",
                    json!([create_one_field(), plain_update_view()]),
                ),
                (
                    "a view mutation through a fragment",
                    json!([create_one_field(), fragment]),
                ),
                ("only a view mutation", json!([plain_update_view()])),
            ] {
                let (from_upstream, body) = post(&rig, batch).await;
                assert!(!from_upstream, "{what} (upstream {configured})");
                assert!(refused_by_name(&body), "{what}: {body}");
            }
            assert_eq!(forwards(&rig), 0);
            assert_eq!(stale_marks(&rig), 0);
            assert!(!is_stale(&rig).await);
            still_served(&rig).await;
        });
    }
}

#[test]
fn a_batch_without_a_view_mutation_keeps_the_old_rule_only_with_an_upstream() {
    for configured in [true, false] {
        run(async move {
            let rig = rig(configured).await;
            let (from_upstream, body) =
                post(&rig, json!([create_one_field(), create_one_field()])).await;
            if rig.configured {
                assert!(from_upstream, "forwarded: {body}");
                assert_eq!(forwards(&rig), 1);
                assert_eq!(stale_marks(&rig), 1, "marked before it went");
                assert!(is_stale(&rig).await);
            } else {
                assert!(!from_upstream);
                assert!(refused_by_name(&body), "{body}");
                assert_eq!(forwards(&rig), 0);
                assert_eq!(stale_marks(&rig), 0, "no reference: nothing marked");
                still_served(&rig).await;
            }
        });
    }
}

#[test]
fn a_body_that_is_not_json_marks_the_state_only_with_an_upstream() {
    for configured in [true, false] {
        run(async move {
            let rig = rig(configured).await;
            for (content_type, body) in [
                ("multipart/form-data; boundary=x", "--x--".to_string()),
                ("application/json", "not json".to_string()),
                ("application/json", "\"a string\"".to_string()),
                ("application/json", "{\"no\": \"query\"}".to_string()),
            ] {
                let (from_upstream, answer) = post_raw(&rig, content_type, body.clone()).await;
                assert_eq!(
                    from_upstream, rig.configured,
                    "{content_type} {body}: {answer}"
                );
                if !rig.configured {
                    assert!(refused_by_name(&answer), "{body}: {answer}");
                }
            }
            if rig.configured {
                assert_eq!(forwards(&rig), 4);
                assert!(stale_marks(&rig) >= 1);
            } else {
                assert_eq!(forwards(&rig), 0);
                assert_eq!(stale_marks(&rig), 0);
                still_served(&rig).await;
            }
        });
    }
}

#[test]
fn a_forwarded_class_mutation_with_no_upstream_is_refused_before_any_write() {
    for configured in [true, false] {
        run(async move {
            let rig = rig(configured).await;
            let (from_upstream, body) = post(&rig, create_one_field()).await;
            if rig.configured {
                assert!(from_upstream, "{body}");
                assert_eq!(stale_marks(&rig), 1);
                assert!(is_stale(&rig).await);
            } else {
                assert!(!from_upstream);
                assert!(refused_by_name(&body), "{body}");
                assert!(
                    body["errors"][0]["message"]
                        .as_str()
                        .unwrap()
                        .contains("no reference server"),
                    "{body}"
                );
                assert_eq!(forwards(&rig), 0);
                assert_eq!(stale_marks(&rig), 0);
                assert_eq!(rig.store.writes.load(Ordering::SeqCst), 0);
                still_served(&rig).await;
            }
        });
    }
}

/// WP-064 stage 4, part A: a document that does not parse (a directive on a variable definition; a syntax error) and names a
/// view mutation is refused by name, never forwarded and never a reason for the mark - with and without an upstream. A document
/// that does not parse and names no view mutation goes as before.
#[test]
fn an_unparsable_document_that_names_a_view_mutation_is_refused_by_name() {
    for configured in [true, false] {
        run(async move {
            let rig = rig(configured).await;
            for (what, query) in [
                ("a directive on a variable definition", "mutation UpdateView($id: String! @skip(if: true), $input: UpdateViewInput!) { updateView(id: $id, input: $input) { id } }".to_string()),
                ("a syntax error", "mutation D($id: String!) { destroyView(id: $id) { ".to_string()),
                ("one of the sixteen", "mutation { deleteView(id: \"x\" { id } }".to_string()),
            ] {
                let (from_upstream, body) = post(&rig, json!({"query": query, "variables": {"id": VIEW, "input": {"name": "x"}}})).await;
                assert!(!from_upstream, "{what} (upstream {configured}): not forwarded");
                assert!(refused_by_name(&body), "{what}: {body}");
                assert!(
                    body["errors"][0]["message"].as_str().unwrap().contains("does not parse"),
                    "{what}: {body}"
                );
            }
            assert_eq!(forwards(&rig), 0);
            assert_eq!(stale_marks(&rig), 0);
            // a document that does not parse and names no view mutation: forwarded as before with an upstream (no mark)
            let (from_upstream, _) = post(
                &rig,
                json!({"query": "mutation { trackAnalytics(type: PAGEVIEW "}),
            )
            .await;
            assert_eq!(from_upstream, configured);
            assert_eq!(stale_marks(&rig), 0);
            still_served(&rig).await;
        });
    }
}

/// WP-064 stage 5, part C: in a document that does not parse, a view mutation's name inside a string, a block string or a
/// comment is not a view mutation: the document goes the ordinary way (forwarded with an upstream, the missing-upstream refusal
/// without). The same name outside strings and comments is still refused by name.
#[test]
fn a_view_mutation_named_only_in_a_string_or_a_comment_goes_the_ordinary_way() {
    for configured in [true, false] {
        run(async move {
            let rig = rig(configured).await;
            for (what, query) in [
                (
                    "a string",
                    r#"mutation { trackAnalytics(type: PAGEVIEW, name: "updateView" "#,
                ),
                (
                    "a block string",
                    r#"mutation { trackAnalytics(type: PAGEVIEW, name: """a "quoted" destroyView""" "#,
                ),
                (
                    "a comment",
                    "# createView, then updateView\nmutation { trackAnalytics(type: PAGEVIEW ",
                ),
                (
                    "an escaped quote inside a string",
                    r#"mutation { trackAnalytics(name: "say \"deleteView\"" "#,
                ),
            ] {
                let (from_upstream, body) = post(&rig, json!({ "query": query })).await;
                assert_eq!(
                    from_upstream, configured,
                    "{what} (upstream {configured}): {body}"
                );
                if !configured {
                    let m = body["errors"][0]["message"].as_str().unwrap_or("");
                    assert!(
                        m.contains("no reference server") && !m.contains("does not parse"),
                        "{what}: {body}"
                    );
                }
            }
            // a real occurrence after a string and a comment is still a view mutation
            let (from_upstream, body) = post(
                &rig,
                json!({"query": "# a comment\nmutation { trackAnalytics(name: \"x\") updateView(id: \"v\" "}),
            )
            .await;
            assert!(!from_upstream);
            assert!(
                body["errors"][0]["message"]
                    .as_str()
                    .unwrap()
                    .contains("does not parse"),
                "{body}"
            );
            assert_eq!(stale_marks(&rig), 0);
        });
    }
}

/// WP-064 stage 6, part A: in a document that does not parse, a line end ends an ordinary string whatever stands before it - a
/// backslash before LF, CR or CRLF does not carry the string onto the next line, where a view mutation's name then counts: the
/// document is refused by name, never forwarded, never a reason for the mark - as a single request and as a batch member, with
/// and without an upstream.
#[test]
fn a_backslash_before_a_line_end_does_not_hide_the_next_line() {
    for configured in [true, false] {
        run(async move {
            let rig = rig(configured).await;
            for (what, end) in [("LF", "\n"), ("CR", "\r"), ("CRLF", "\r\n")] {
                let query = format!(
                    "mutation {{ trackAnalytics(type: PAGEVIEW, name: \"abc\\{end}updateView(id: \"v\" "
                );
                let (from_upstream, body) = post(&rig, json!({ "query": query })).await;
                assert!(!from_upstream, "{what} (upstream {configured}): {body}");
                assert!(refused_by_name(&body), "{what}: {body}");
                assert!(
                    body["errors"][0]["message"]
                        .as_str()
                        .unwrap()
                        .contains("does not parse"),
                    "{what}: {body}"
                );
                // the same document as a member of a batch
                let (from_upstream, body) =
                    post(&rig, json!([create_one_field(), { "query": query }])).await;
                assert!(
                    !from_upstream,
                    "{what} in a batch (upstream {configured}): {body}"
                );
                assert!(refused_by_name(&body), "{what} in a batch: {body}");
            }
            assert_eq!(forwards(&rig), 0, "nothing reached the proxy");
            assert_eq!(stale_marks(&rig), 0, "no stale mark");
            still_served(&rig).await;
        });
    }
}
