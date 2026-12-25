//! Integration tests of native writes (WP-037): the gateway router with a `Native` that has writes on, an in-memory
//! store, and a mock upstream standing for the reference. The upstream tells who is calling (development mode) and
//! counts what reaches `/graphql`: with writes on, a mutation of an imported object must never be among it.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::extract::{Request, State};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use axum::Router;
use base64::Engine;
use crm_core::metadata::workspace_from_api_json;
use crm_core::order::TextOrder;
use crm_gateway::app;
use crm_gateway::config::{Config, NativeConfig, Unserved};
use crm_gateway::native::{Native, SERVED_HEADER, UNSUPPORTED_CODE};
use crm_store::{Options as StoreOptions, StandaloneStore, Store};
use serde_json::{json, Value};
use tokio::net::TcpListener;

const WORKSPACE: &str = "20202020-1c25-4d02-bf25-6aeccf7ea419";
const THING: &str = "10000000-0000-4000-8000-000000000003";

fn definitions() -> Value {
    let field = |n: u32, name: &str, kind: &str, nullable: bool, default: Value| {
        json!({"id": format!("20000000-0000-4000-8000-{n:012}"), "universalIdentifier": format!("30000000-0000-4000-8000-{n:012}"),
               "name": name, "type": kind, "isNullable": nullable, "isUnique": false, "isActive": true, "isSystem": false,
               "defaultValue": default, "options": null, "settings": null, "morphId": null, "objectMetadataId": THING,
               "relation": null, "morphRelations": null})
    };
    let actor = json!({"name": "''", "source": "'MANUAL'"});
    json!({
        "workspaceId": WORKSPACE,
        "objects": [{"id": THING, "universalIdentifier": THING, "nameSingular": "thing", "namePlural": "things",
                     "isActive": true, "isSystem": false, "isRemote": false, "applicationId": null}],
        "fields": [
            field(1, "id", "UUID", false, json!("uuid")),
            field(2, "position", "POSITION", false, json!(0)),
            field(3, "createdAt", "DATE_TIME", false, json!("now")),
            field(4, "updatedAt", "DATE_TIME", false, json!("now")),
            field(5, "deletedAt", "DATE_TIME", true, Value::Null),
            field(6, "createdBy", "ACTOR", false, actor.clone()),
            field(7, "updatedBy", "ACTOR", false, actor),
            field(8, "name", "TEXT", true, Value::Null),
        ],
        "applications": [],
    })
}

/// The part of the workspace state the rule of what a write leaves behind is made from, with no timeline activity types.
fn effect_state(definitions: &Value) -> Value {
    let node = |object: &Value| {
        json!({"node": {"id": object["id"], "universalIdentifier": object["universalIdentifier"], "nameSingular": object["nameSingular"],
                        "isSystem": object["isSystem"], "isAuditLogged": true, "labelIdentifierFieldMetadataId": null,
                        "fieldsList": [], "indexMetadataList": []}})
    };
    let edges: Vec<Value> = definitions["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(node)
        .collect();
    json!({"objects": {"edges": edges}, "timelineActivityTypes": [], "navigationMenuItems": []})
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

#[derive(Clone, Default)]
struct Upstream {
    /// `(path, body)` of every request the upstream saw.
    seen: Arc<Mutex<Vec<(String, String)>>>,
}

impl Upstream {
    fn graphql_requests(&self) -> usize {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|(p, _)| p == "/graphql")
            .count()
    }
}

async fn upstream_handler(State(up): State<Upstream>, req: Request) -> Response {
    let path = req.uri().path().to_string();
    let (_, body) = req.into_parts();
    let bytes = axum::body::to_bytes(body, 1 << 20).await.unwrap();
    up.seen
        .lock()
        .unwrap()
        .push((path.clone(), String::from_utf8_lossy(&bytes).into_owned()));
    match path.as_str() {
        "/healthz" => "ok".into_response(),
        "/metadata" => r#"{"data":{"apiKey":{"id":"x","name":"mock-key"}}}"#.into_response(),
        _ => ([("x-from", "upstream")], r#"{"data":{"from":"upstream"}}"#).into_response(),
    }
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
    _dir: tempfile::TempDir,
}

async fn rig(writes: bool, unserved: Unserved) -> Rig {
    rig_scoped(writes, unserved, false).await
}

/// `viewer_scoped`: the object is one whose records depend on who asks (the import mark's list, WP-052).
async fn rig_scoped(writes: bool, unserved: Unserved, viewer_scoped: bool) -> Rig {
    let defs = definitions();
    let dir = tempfile::tempdir().unwrap();
    let defs_path = dir.path().join("definitions.json");
    std::fs::write(&defs_path, defs.to_string()).unwrap();
    let ws = workspace_from_api_json(&defs).unwrap();
    let store: Arc<dyn Store> = Arc::new(
        StandaloneStore::in_memory(StoreOptions::default())
            .await
            .unwrap(),
    );
    let mut native = Native::new(
        store,
        ws,
        &["thing".to_string()],
        unserved,
        TextOrder::Refuse,
    )
    .unwrap();
    if viewer_scoped {
        native.set_viewer_scoped(std::collections::HashSet::from([THING.parse().unwrap()]));
    }
    native.ensure_objects().await.unwrap();
    let upstream = Upstream::default();
    let upstream_addr = serve(
        Router::new()
            .fallback(any(upstream_handler))
            .with_state(upstream.clone()),
    )
    .await;
    let config = NativeConfig {
        store: dir.path().join("store"),
        definitions: defs_path,
        objects: None,
        unserved,
        text_order: TextOrder::Refuse,
        writes,
    };
    if writes {
        native
            .enable_writes(&config, &format!("http://{upstream_addr}"))
            .await
            .unwrap();
        native.set_effects(&effect_state(&definitions())).unwrap();
    }
    let gateway_config = Config {
        listen: "127.0.0.1:0".parse().unwrap(),
        upstream: format!("http://{upstream_addr}"),
        connect_timeout: std::time::Duration::from_millis(5000),
    };
    let router = app::router_with(&gateway_config, None, Some(Arc::new(native))).unwrap();
    Rig {
        gateway: serve(router).await,
        upstream,
        _dir: dir,
    }
}

/// An API key token as the reference issues it, as far as the gateway reads it: the claims, not the signature.
fn api_key_token() -> String {
    let b64 = |v: &Value| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(v.to_string());
    format!(
        "{}.{}.sig",
        b64(&json!({"alg": "HS256"})),
        b64(&json!({"type": "API_KEY", "jti": "e480433e-8c94-43af-b990-28e14064f0f4"}))
    )
}

async fn post(rig: &Rig, body: Value, token: Option<&str>) -> (reqwest::header::HeaderMap, Value) {
    let mut request = reqwest::Client::new()
        .post(format!("http://{}/graphql", rig.gateway))
        .json(&body);
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    let response = request.send().await.unwrap();
    let headers = response.headers().clone();
    (headers, response.json::<Value>().await.unwrap())
}

const CREATE: &str =
    "mutation { createThing(data: {name: \"w\"}) { id name createdBy { source name } } }";

#[test]
fn with_writes_on_a_mutation_is_performed_here_by_the_caller_the_reference_names_and_never_forwarded(
) {
    run(async {
        let rig = rig(true, Unserved::Forward).await;
        let token = api_key_token();
        let (headers, body) = post(&rig, json!({"query": CREATE}), Some(&token)).await;
        assert_eq!(headers.get(SERVED_HEADER).unwrap(), "native", "{body}");
        assert_eq!(body["data"]["createThing"]["name"], "w");
        assert_eq!(
            body["data"]["createThing"]["createdBy"],
            json!({"source": "API", "name": "mock-key"})
        );
        // the caller was asked of the reference, with the caller's own credential; nothing else reached it
        let seen = rig.upstream.seen.lock().unwrap().clone();
        assert_eq!(seen.iter().filter(|(p, _)| p == "/metadata").count(), 1);
        assert_eq!(rig.upstream.graphql_requests(), 0);
        // the answer is cached briefly per credential: the second write does not ask again
        let (_, again) = post(&rig, json!({"query": CREATE}), Some(&token)).await;
        assert_eq!(
            again["data"]["createThing"]["createdBy"]["name"],
            "mock-key"
        );
        assert_eq!(
            rig.upstream
                .seen
                .lock()
                .unwrap()
                .iter()
                .filter(|(p, _)| p == "/metadata")
                .count(),
            1
        );
        // and the record is there for a read
        let (_, read) = post(
            &rig,
            json!({"query": "{ things { totalCount } }"}),
            Some(&token),
        )
        .await;
        assert_eq!(read["data"]["things"]["totalCount"], 2);
        assert_eq!(rig.upstream.graphql_requests(), 0);
    });
}

#[test]
fn with_writes_on_a_mutation_that_cannot_be_served_or_attributed_is_refused_and_never_forwarded_whatever_unserved_says(
) {
    run(async {
        let rig = rig(true, Unserved::Forward).await;
        // no credential: nobody to attribute it to
        let (headers, body) = post(&rig, json!({"query": CREATE}), None).await;
        assert!(headers.get(SERVED_HEADER).is_none());
        assert_eq!(
            body["errors"][0]["extensions"]["code"],
            "eck_caller_unresolved"
        );
        // a refusal of the executor (upsert) and of the classifier (a root field that is not a record operation next to ours)
        let token = api_key_token();
        let (_, upsert) = post(
            &rig,
            json!({"query": "mutation { createThing(data: {name: \"w\"}, upsert: true) { id } }"}),
            Some(&token),
        )
        .await;
        assert_eq!(upsert["errors"][0]["extensions"]["code"], UNSUPPORTED_CODE);
        assert!(upsert["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("upsert"));
        let (_, mixed) = post(&rig, json!({"query": "mutation { createThing(data: {name: \"w\"}) { id } somethingElse(x: 1) { id } }"}), Some(&token)).await;
        assert_eq!(mixed["errors"][0]["extensions"]["code"], UNSUPPORTED_CODE);
        let (_, two) = post(&rig, json!({"query": "mutation { a: createThing(data: {name: \"w\"}) { id } b: createThing(data: {name: \"x\"}) { id } }"}), Some(&token)).await;
        assert_eq!(two["errors"][0]["extensions"]["code"], UNSUPPORTED_CODE);
        assert_eq!(rig.upstream.graphql_requests(), 0, "nothing was forwarded");
        let (_, read) = post(
            &rig,
            json!({"query": "{ things { totalCount } }"}),
            Some(&token),
        )
        .await;
        assert_eq!(
            read["data"]["things"]["totalCount"], 0,
            "and nothing was written"
        );
    });
}

#[test]
fn with_writes_off_a_mutation_goes_the_way_every_unserved_request_goes() {
    run(async {
        let forward = rig(false, Unserved::Forward).await;
        let (_, body) = post(&forward, json!({"query": CREATE}), None).await;
        assert_eq!(body, json!({"data": {"from": "upstream"}}));
        assert_eq!(forward.upstream.graphql_requests(), 1);
        let refuse = rig(false, Unserved::Refuse).await;
        let (_, body) = post(&refuse, json!({"query": CREATE}), None).await;
        assert_eq!(body["errors"][0]["extensions"]["code"], UNSUPPORTED_CODE);
        assert_eq!(refuse.upstream.graphql_requests(), 0);
    });
}

#[test]
fn native_writes_refuse_to_start_without_a_reachable_reference() {
    run(async {
        let defs = definitions();
        let dir = tempfile::tempdir().unwrap();
        let defs_path = dir.path().join("definitions.json");
        std::fs::write(&defs_path, defs.to_string()).unwrap();
        let ws = workspace_from_api_json(&defs).unwrap();
        let store: Arc<dyn Store> = Arc::new(
            StandaloneStore::in_memory(StoreOptions::default())
                .await
                .unwrap(),
        );
        let mut native = Native::new(
            store,
            ws,
            &["thing".to_string()],
            Unserved::Refuse,
            TextOrder::Refuse,
        )
        .unwrap();
        let config = NativeConfig {
            store: dir.path().join("store"),
            definitions: defs_path,
            objects: None,
            unserved: Unserved::Refuse,
            text_order: TextOrder::Refuse,
            writes: true,
        };
        let error = native
            .enable_writes(&config, "http://127.0.0.1:1")
            .await
            .unwrap_err();
        assert!(format!("{error:#}").contains("reference"), "{error:#}");
    });
}

/// WP-052: an object whose records depend on who asks. A read is refused by name, or forwarded like any unserved one
/// when `ECK_CRM_UNSERVED=forward`; a write is refused by name and never forwarded, whatever `unserved` says, and
/// nothing is written.
#[test]
fn a_viewer_scoped_object_is_refused_for_a_read_forwarded_when_unserved_says_so_and_never_written()
{
    run(async {
        let token = api_key_token();
        let read = json!({"query": "{ things { totalCount } }"});
        // refuse: by name
        let refuse = rig_scoped(true, Unserved::Refuse, true).await;
        let (headers, body) = post(&refuse, read.clone(), Some(&token)).await;
        assert!(headers.get(SERVED_HEADER).is_none());
        assert_eq!(body["errors"][0]["extensions"]["code"], UNSUPPORTED_CODE);
        assert!(
            body["errors"][0]["message"]
                .as_str()
                .unwrap()
                .contains("records of `thing` depend on who asks; sessions are not built yet"),
            "{body}"
        );
        assert_eq!(refuse.upstream.graphql_requests(), 0);
        // forward: the read goes to the reference like any unserved read
        let forward = rig_scoped(true, Unserved::Forward, true).await;
        let (headers, body) = post(&forward, read, Some(&token)).await;
        assert!(headers.get(SERVED_HEADER).is_none());
        assert_eq!(body, json!({"data": {"from": "upstream"}}));
        assert_eq!(forward.upstream.graphql_requests(), 1);
        // a write is refused by name, never forwarded, and writes nothing, in both modes
        for rig in [&refuse, &forward] {
            let before = rig.upstream.graphql_requests();
            let (headers, body) = post(rig, json!({"query": CREATE}), Some(&token)).await;
            assert!(headers.get(SERVED_HEADER).is_none());
            assert_eq!(
                body["errors"][0]["extensions"]["code"], UNSUPPORTED_CODE,
                "{body}"
            );
            assert!(body["errors"][0]["message"]
                .as_str()
                .unwrap()
                .contains("depend on who asks"));
            assert_eq!(
                rig.upstream.graphql_requests(),
                before,
                "a write is never forwarded"
            );
        }
        // with nothing scoped the same object is served, and the write is performed
        let open = rig_scoped(true, Unserved::Refuse, false).await;
        let (headers, _) = post(&open, json!({"query": CREATE}), Some(&token)).await;
        assert_eq!(headers.get(SERVED_HEADER).unwrap(), "native");
    });
}
