//! Executed tests of native identity (WP-065b): the gateway router with a `Native` that has identity on, an
//! in-memory store holding an imported identity, and a stub standing for the reference. Every test talks to the
//! gateway over HTTP, as a browser or a script would.
//!
//! The stub counts what reaches the reference and keeps the headers that matter (`Cookie`, `Authorization`), so the
//! tests can say what the development-mode bridge sends and, as important, what it never does: our cookie, our
//! tokens and our keys never reach it; the reference's session never reaches the client.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::extract::{Request, State};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use axum::Router;
use crm_auth::{
    issue_api_key, revoke_api_key, set_password, Argon2Hasher, MembershipId, Password, Policy,
    RngCoreAdapter, RoleId, StoredMembership, ThrottleLimits, Timestamp, UserId, WorkspaceId,
};
use crm_core::metadata::workspace_from_api_json;
use crm_core::order::TextOrder;
use crm_gateway::app;
use crm_gateway::bridge::{Bridge, UNKNOWN_REFERENCE_SESSION};
use crm_gateway::config::{Config, NativeConfig, Unserved};
use crm_gateway::identity::{Identity, IdentityConfig};
use crm_gateway::native::Native;
use crm_store::{
    Applied, AuthStore, Bindings, Change, Event, IdentityImport, ImportedUser, IndexSpec,
    IndexState, MembershipRecord, Options as StoreOptions, RecordKey, StandaloneStore, Store,
    StoreError, WriteBatch,
};
use rand_core::OsRng;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use uuid::Uuid;

const WORKSPACE: &str = "20202020-1c25-4d02-bf25-6aeccf7ea419";
const THING: &str = "10000000-0000-4000-8000-000000000003";
const MEMBER_OBJECT: &str = "10000000-0000-4000-8000-000000000004";
const ANN_MEMBER: &str = "20202020-0687-4c41-b707-ed1bfca972a7";
const BOB_MEMBER: &str = "20202020-1553-45c6-a028-5a9064cce07f";
const PASSWORD: &str = "correct horse battery staple";

fn definitions() -> Value {
    let field = |object: &str, n: u32, name: &str, kind: &str, nullable: bool, default: Value| {
        json!({"id": format!("20000000-0000-4000-8000-{n:012}"), "universalIdentifier": format!("30000000-0000-4000-8000-{n:012}"),
               "name": name, "type": kind, "isNullable": nullable, "isUnique": false, "isActive": true, "isSystem": false,
               "defaultValue": default, "options": null, "settings": null, "morphId": null, "objectMetadataId": object,
               "relation": null, "morphRelations": null})
    };
    let actor = json!({"name": "''", "source": "'MANUAL'"});
    let object = |id: &str, singular: &str, plural: &str| {
        json!({"id": id, "universalIdentifier": id, "nameSingular": singular, "namePlural": plural,
               "isActive": true, "isSystem": false, "isRemote": false, "applicationId": null})
    };
    let mut fields = Vec::new();
    for (object_id, base) in [(THING, 0u32), (MEMBER_OBJECT, 100u32)] {
        fields.extend([
            field(object_id, base + 1, "id", "UUID", false, json!("uuid")),
            field(object_id, base + 2, "position", "POSITION", false, json!(0)),
            field(
                object_id,
                base + 3,
                "createdAt",
                "DATE_TIME",
                false,
                json!("now"),
            ),
            field(
                object_id,
                base + 4,
                "updatedAt",
                "DATE_TIME",
                false,
                json!("now"),
            ),
            field(
                object_id,
                base + 5,
                "deletedAt",
                "DATE_TIME",
                true,
                Value::Null,
            ),
            field(
                object_id,
                base + 6,
                "createdBy",
                "ACTOR",
                false,
                actor.clone(),
            ),
            field(
                object_id,
                base + 7,
                "updatedBy",
                "ACTOR",
                false,
                actor.clone(),
            ),
            field(object_id, base + 8, "name", "TEXT", true, Value::Null),
        ]);
    }
    let mut locale = field(THING, 50, "locale", "TEXT", true, Value::Null);
    locale["isSystem"] = true.into();
    fields.push(locale);
    json!({
        "workspaceId": WORKSPACE,
        "objects": [object(THING, "thing", "things"), object(MEMBER_OBJECT, "workspaceMember", "workspaceMembers")],
        "fields": fields,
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
        .worker_threads(4)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async move { tokio::spawn(future).await.unwrap() });
}

// ---- the stub standing for the reference ------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Seen {
    method: String,
    target: String,
    cookie: Option<String>,
    authorization: Option<String>,
    body: String,
}

#[derive(Clone, Default)]
struct Upstream {
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Upstream {
    fn all(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
    fn count(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
    /// What reached the reference besides health probes.
    fn requests(&self) -> Vec<Seen> {
        self.all()
            .into_iter()
            .filter(|s| s.target != "/healthz")
            .collect()
    }
}

const REFERENCE_SESSION: &str = "sess_REFERENCEREFERENCEREFERENCEREFERENCEREFE";

async fn upstream_handler(State(up): State<Upstream>, req: Request) -> Response {
    let method = req.method().to_string();
    let target = req
        .uri()
        .path_and_query()
        .map(|p| p.as_str().to_owned())
        .unwrap_or_default();
    let header = |headers: &axum::http::HeaderMap, name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };
    let (cookie, authorization) = (
        header(req.headers(), "cookie"),
        header(req.headers(), "authorization"),
    );
    let bytes = axum::body::to_bytes(req.into_body(), 1 << 20)
        .await
        .unwrap();
    let body = String::from_utf8_lossy(&bytes).into_owned();
    up.seen.lock().unwrap().push(Seen {
        method,
        target: target.clone(),
        cookie,
        authorization,
        body: body.clone(),
    });
    if target == "/healthz" {
        return "ok".into_response();
    }
    if body.contains("getLoginTokenFromCredentials") {
        return r#"{"data":{"getLoginTokenFromCredentials":{"loginToken":{"token":"reference-login-token"}}}}"#.into_response();
    }
    if body.contains("getAuthTokensFromLoginToken") {
        return (
            [(
                "set-cookie",
                format!("twenty-session={REFERENCE_SESSION}; Path=/; HttpOnly; SameSite=Lax"),
            )],
            r#"{"data":{"getAuthTokensFromLoginToken":{"tokens":{"refreshToken":{"expiresAt":"2030-01-01T00:00:00.000Z"}}}}}"#,
        )
            .into_response();
    }
    if body.contains("signOut") {
        return r#"{"data":{"signOut":true}}"#.into_response();
    }
    // everything else: an answer that also tries to hand the client the reference's session and a wildcard origin
    (
        [
            (
                "set-cookie",
                "twenty-session=sess_LEAKLEAKLEAKLEAKLEAKLEAKLEAKLEAKLEAKLEAKLEAK; Path=/"
                    .to_owned(),
            ),
            ("access-control-allow-origin", "*".to_owned()),
            ("access-control-allow-credentials", "true".to_owned()),
        ],
        r#"{"data":{"from":"upstream"}}"#,
    )
        .into_response()
}

// ---- a store that counts what is read ---------------------------------------------------------------------------------

struct Counting {
    inner: Arc<StandaloneStore>,
    reads: AtomicUsize,
    applies: AtomicUsize,
}

#[async_trait]
impl Store for Counting {
    async fn read(&self, query: &str, bindings: Bindings) -> Result<Vec<Value>, StoreError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.inner.read(query, bindings).await
    }
    async fn apply(&self, batch: WriteBatch) -> Result<Applied, StoreError> {
        self.applies.fetch_add(1, Ordering::SeqCst);
        self.inner.apply(batch).await
    }
    async fn events_after(&self, after: u64, limit: usize) -> Result<Vec<Event>, StoreError> {
        self.inner.events_after(after, limit).await
    }
    async fn ensure_object(&self, workspace: Uuid, object: Uuid) -> Result<(), StoreError> {
        self.inner.ensure_object(workspace, object).await
    }
    async fn ensure_index(
        &self,
        object: Uuid,
        index: &IndexSpec,
    ) -> Result<IndexState, StoreError> {
        self.inner.ensure_index(object, index).await
    }
    async fn indexes(&self, object: Uuid) -> Result<Vec<(IndexSpec, IndexState)>, StoreError> {
        self.inner.indexes(object).await
    }
    fn origin(&self) -> &str {
        self.inner.origin()
    }
}

// ---- the rig ----------------------------------------------------------------------------------------------------------------

#[derive(Clone)]
struct Options {
    bridge: bool,
    https: bool,
    writes: bool,
    /// `/rest` is served here: no reference is configured.
    rest: bool,
    limits: ThrottleLimits,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            bridge: false,
            https: false,
            writes: false,
            rest: false,
            limits: ThrottleLimits {
                window_ms: 900_000,
                max_per_account: 10,
                max_per_address: 50,
            },
        }
    }
}

struct Rig {
    gateway: SocketAddr,
    origin: String,
    upstream: Upstream,
    counting: Arc<Counting>,
    auth: Arc<StandaloneStore>,
    now_ms: Arc<AtomicI64>,
    _dir: tempfile::TempDir,
}

const T0: i64 = 1_795_156_121_000; // 2026-11-20T06:28:41Z

impl Rig {
    fn advance(&self, ms: i64) {
        self.now_ms.fetch_add(ms, Ordering::SeqCst);
    }
    fn client(&self) -> reqwest::Client {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap()
    }
}

fn uid(name: &str) -> UserId {
    UserId::new(format!("user-{name}")).unwrap()
}

fn membership(name: &str, member: &str) -> MembershipRecord {
    MembershipRecord {
        membership: StoredMembership {
            id: MembershipId::new(member).unwrap(),
            user_id: uid(name),
            workspace_id: WorkspaceId::new(WORKSPACE).unwrap(),
            deleted_at: None,
        },
        user_workspace_id: None,
        member_id: member.to_owned(),
        role_id: Some(RoleId::new("role-admin").unwrap()),
    }
}

fn public_workspace() -> serde_json::Map<String, Value> {
    let Value::Object(map) = json!({
        "logo": "", "displayName": "Apple",
        "authProviders": {"sso": [], "google": false, "magicLink": false, "password": true, "microsoft": false},
        "authBypassProviders": {"google": false, "password": false, "microsoft": false},
    }) else {
        unreachable!()
    };
    map
}

/// An identity of two members, `ann` and `bob`, each with the password `PASSWORD` - and a `workspaceMember` record for ann.
async fn seed(store: &Arc<StandaloneStore>) {
    store
        .replace_identity(IdentityImport {
            workspace: WorkspaceId::new(WORKSPACE).unwrap(),
            users: ["ann", "bob"]
                .iter()
                .map(|n| ImportedUser {
                    id: uid(n),
                    email: format!("{n}@example.test"),
                })
                .collect(),
            memberships: vec![membership("ann", ANN_MEMBER), membership("bob", BOB_MEMBER)],
            roles: 1,
            public_workspace: public_workspace(),
            reference: "Twenty v2.59.3".into(),
            source: "http://127.0.0.1:3411".into(),
            at: "2026-11-20T06:00:00.000000Z".into(),
            at_ms: Timestamp(T0),
        })
        .await
        .unwrap();
    for name in ["ann", "bob"] {
        let user = store.user_by_id(&uid(name)).await.unwrap().unwrap();
        let change = set_password(
            &Argon2Hasher::new(),
            &mut RngCoreAdapter(OsRng),
            &user,
            &Password::new(PASSWORD).unwrap(),
            Timestamp(T0),
        )
        .unwrap();
        assert!(store.set_password(&change).await.unwrap());
    }
    store
        .ensure_object(WORKSPACE.parse().unwrap(), MEMBER_OBJECT.parse().unwrap())
        .await
        .unwrap();
    let mut data = serde_json::Map::new();
    data.insert(
        "name".into(),
        json!({"firstName": "Ann", "lastName": "Apple"}),
    );
    data.insert("locale".into(), json!("fr-FR"));
    store
        .apply(WriteBatch {
            at: "2026-11-20T06:00:00.000000Z".into(),
            actor: json!({"source": "IMPORT"}),
            changes: vec![Change::Create {
                key: RecordKey {
                    workspace: WORKSPACE.parse().unwrap(),
                    object: MEMBER_OBJECT.parse().unwrap(),
                    id: ANN_MEMBER.parse().unwrap(),
                },
                data,
            }],
        })
        .await
        .unwrap();
}

async fn new_rig(options: Options) -> Rig {
    let defs = definitions();
    let dir = tempfile::tempdir().unwrap();
    let defs_path = dir.path().join("definitions.json");
    std::fs::write(&defs_path, defs.to_string()).unwrap();
    let ws = workspace_from_api_json(&defs).unwrap();
    let auth = Arc::new(
        StandaloneStore::in_memory(StoreOptions::default())
            .await
            .unwrap(),
    );
    seed(&auth).await;
    rig_on(
        options,
        auth,
        dir,
        defs_path,
        ws,
        Arc::new(AtomicI64::new(T0)),
        Upstream::default(),
    )
    .await
}

async fn rig_on(
    options: Options,
    auth: Arc<StandaloneStore>,
    dir: tempfile::TempDir,
    defs_path: std::path::PathBuf,
    ws: crm_core::metadata::WorkspaceMetadata,
    now_ms: Arc<AtomicI64>,
    upstream: Upstream,
) -> Rig {
    // what a role allows is WP-067's own test (`tests/permissions.rs`); here every caller may do everything
    let allow_everything = crm_perm::Computed {
        permission_flags: Vec::new(),
        objects: ws
            .objects()
            .iter()
            .map(|o| crm_perm::ObjectPermissions {
                object_id: o.id.to_string(),
                can_create: true,
                can_read: true,
                can_read_some: true,
                can_update: true,
                can_soft_delete: true,
                can_destroy: true,
                unreadable_fields: Vec::new(),
                uneditable_fields: Vec::new(),
                rule: None,
            })
            .collect(),
    };
    let counting = Arc::new(Counting {
        inner: auth.clone(),
        reads: AtomicUsize::new(0),
        applies: AtomicUsize::new(0),
    });
    let mut native = Native::new(
        counting.clone() as Arc<dyn Store>,
        ws,
        &["thing".to_string()],
        if options.rest {
            Unserved::Refuse
        } else {
            Unserved::Forward
        },
        TextOrder::Refuse,
    )
    .unwrap();
    native.ensure_objects().await.unwrap();
    let upstream_addr = serve(
        TcpListener::bind("127.0.0.1:0").await.unwrap(),
        Router::new()
            .fallback(any(upstream_handler))
            .with_state(upstream.clone()),
    )
    .await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gateway = listener.local_addr().unwrap();
    let origin = format!(
        "{}://127.0.0.1:{}",
        if options.https { "https" } else { "http" },
        gateway.port()
    );
    let upstream_url = format!("http://{upstream_addr}");
    let config = IdentityConfig {
        public_origins: vec![origin.clone()],
        limits: options.limits,
        policy: Policy::OBSERVED,
        bridge_upstream: options.bridge.then(|| upstream_url.clone()),
    };
    let bridge = options
        .bridge
        .then(|| Bridge::new(gateway, &upstream_url).unwrap());
    let clock_source = now_ms.clone();
    let identity = Identity::from_parts(
        auth.clone() as Arc<dyn AuthStore>,
        config,
        WorkspaceId::new(WORKSPACE).unwrap(),
        public_workspace(),
        bridge,
        Arc::new(move || Timestamp(clock_source.load(Ordering::SeqCst))),
    )
    .unwrap();
    native.set_identity(Arc::new(identity));
    native.set_permissions(
        crm_gateway::permissions::Permissions::new(&definitions())
            .unwrap()
            .fixed_for_tests(allow_everything),
    );
    if options.writes {
        let native_config = NativeConfig {
            store: dir.path().join("store"),
            definitions: defs_path,
            objects: None,
            unserved: Unserved::Forward,
            text_order: TextOrder::Refuse,
            writes: true,
        };
        native
            .enable_writes(&native_config, &upstream_url)
            .await
            .unwrap();
        native.set_effects(&effect_state(&definitions())).unwrap();
    }
    let gateway_config = Config {
        listen: gateway,
        upstream: upstream_url,
        connect_timeout: std::time::Duration::from_millis(5000),
    };
    let extras = app::Extras {
        no_upstream: options.rest,
        ..app::Extras::default()
    };
    if options.rest {
        native.set_rest(crm_gateway::rest::RestMetadata::new(&definitions()));
    }
    let router = app::router_full(&gateway_config, None, Some(Arc::new(native)), extras).unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    Rig {
        gateway,
        origin,
        upstream,
        counting,
        auth,
        now_ms,
        _dir: dir,
    }
}

async fn serve(listener: TcpListener, router: Router) -> SocketAddr {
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

// ---- requests ------------------------------------------------------------------------------------------------------------

struct Answer {
    status: u16,
    headers: reqwest::header::HeaderMap,
    json: Value,
    text: String,
}

impl Answer {
    fn code(&self) -> Option<String> {
        self.json["errors"][0]["extensions"]["code"]
            .as_str()
            .map(str::to_owned)
    }
    fn message(&self) -> Option<String> {
        self.json["errors"][0]["message"]
            .as_str()
            .map(str::to_owned)
    }
    fn cookies(&self) -> Vec<String> {
        self.headers
            .get_all("set-cookie")
            .iter()
            .map(|v| v.to_str().unwrap().to_owned())
            .collect()
    }
}

const GRAPHQL_JSON: &str = "application/graphql-response+json,application/json;q=0.9";

async fn send(
    rig: &Rig,
    method: &str,
    route: &str,
    headers: &[(&str, String)],
    body: Option<Value>,
) -> Answer {
    let mut request = rig
        .client()
        .request(
            method.parse().unwrap(),
            format!("http://{}{route}", rig.gateway),
        )
        .header("accept", GRAPHQL_JSON);
    for (name, value) in headers {
        request = request.header(*name, value.as_str());
    }
    if let Some(body) = body {
        request = request.json(&body);
    }
    let response = request.send().await.unwrap();
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    let text = response.text().await.unwrap();
    Answer {
        status,
        headers,
        json: serde_json::from_str(&text).unwrap_or(Value::Null),
        text,
    }
}

const LOGIN: &str = "mutation GetLoginTokenFromCredentials($email: String!, $password: String!, $captchaToken: String, $origin: String!) { getLoginTokenFromCredentials(email: $email, password: $password, captchaToken: $captchaToken, origin: $origin) { loginToken { token expiresAt } } }";
const EXCHANGE: &str = "mutation getAuthTokensFromLoginToken($loginToken: String!, $origin: String!) { getAuthTokensFromLoginToken(loginToken: $loginToken, origin: $origin) { tokens { accessOrWorkspaceAgnosticToken { token expiresAt } refreshToken { token expiresAt } } } }";
const SESSIONS: &str = "query CurrentUserSessions { currentUserSessions { id workspaceId authProvider isImpersonating userAgent ipAddress country region city createdAt lastActiveAt expiresAt isCurrent } }";
const SIGN_OUT: &str =
    "mutation SignOut($refreshToken: String) { signOut(refreshToken: $refreshToken) }";
const THINGS: &str = "query Things { things { totalCount } }";
const CREATE: &str = "mutation { createThing(data: {name: \"w\"}) { id name createdBy { source name workspaceMemberId } } }";

fn op(name: &str, query: &str, variables: Value) -> Value {
    json!({"operationName": name, "query": query, "variables": variables})
}

fn session_headers(rig: &Rig, cookie: &str) -> Vec<(&'static str, String)> {
    vec![
        ("cookie", format!("twenty-session={cookie}")),
        ("x-twenty-session-cookie", "1".into()),
        ("origin", rig.origin.clone()),
    ]
}

struct SignedIn {
    cookie: String,
    access: String,
    login: Answer,
    exchange: Answer,
}

async fn sign_in_as(rig: &Rig, email: &str) -> SignedIn {
    let marker = vec![
        ("x-twenty-session-cookie", "1".to_owned()),
        ("origin", rig.origin.clone()),
    ];
    let login = send(
        rig,
        "POST",
        "/metadata",
        &marker,
        Some(op(
            "GetLoginTokenFromCredentials",
            LOGIN,
            json!({"email": email, "password": PASSWORD, "origin": rig.origin}),
        )),
    )
    .await;
    let token = login.json["data"]["getLoginTokenFromCredentials"]["loginToken"]["token"]
        .as_str()
        .unwrap_or_else(|| panic!("no login token: {}", login.text))
        .to_owned();
    let exchange = send(
        rig,
        "POST",
        "/metadata",
        &marker,
        Some(op(
            "getAuthTokensFromLoginToken",
            EXCHANGE,
            json!({"loginToken": token, "origin": rig.origin}),
        )),
    )
    .await;
    let tokens = &exchange.json["data"]["getAuthTokensFromLoginToken"]["tokens"];
    let cookie = exchange
        .cookies()
        .iter()
        .find_map(|c| {
            c.strip_prefix("twenty-session=")
                .map(|v| v.split(';').next().unwrap().to_owned())
        })
        .unwrap_or_else(|| panic!("no cookie: {}", exchange.text));
    SignedIn {
        cookie,
        access: tokens["accessOrWorkspaceAgnosticToken"]["token"]
            .as_str()
            .unwrap()
            .to_owned(),
        login,
        exchange,
    }
}

async fn sign_in(rig: &Rig) -> SignedIn {
    sign_in_as(rig, "ann@example.test").await
}

// ---- the exchange, case by case --------------------------------------------------------------------------------------------

#[test]
fn the_sign_in_exchange_answers_what_the_reference_answers_in_each_recorded_case() {
    run(async {
        let rig = new_rig(Options::default()).await;
        let marker = vec![
            ("x-twenty-session-cookie", "1".to_owned()),
            ("origin", rig.origin.clone()),
        ];
        // 01 / 02 / 03: the public questions (the workspace's own address, a member, no member)
        let a = send(&rig, "POST", "/metadata", &marker, Some(op("GetPublicWorkspaceDataByDomain", "query GetPublicWorkspaceDataByDomain($origin: String!) { getPublicWorkspaceDataByDomain(origin: $origin) { id displayName workspaceUrls { subdomainUrl customUrl __typename } authProviders { password __typename } } }", json!({"origin": rig.origin})))).await;
        assert_eq!(a.status, 200);
        assert_eq!(
            a.headers["content-type"],
            "application/graphql-response+json; charset=utf-8"
        );
        assert_eq!(
            a.json["data"]["getPublicWorkspaceDataByDomain"],
            json!({"id": WORKSPACE, "displayName": "Apple",
                   "workspaceUrls": {"subdomainUrl": format!("{}/", rig.origin), "customUrl": null, "__typename": "WorkspaceUrls"},
                   "authProviders": {"password": true, "__typename": "AuthProviders"}})
        );
        let check = |email: &'static str| {
            op("CheckUserExists", "query CheckUserExists($email: String!) { checkUserExists(email: $email) { exists availableWorkspacesCount isEmailVerified } }", json!({"email": email}))
        };
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &marker,
            Some(check("ANN@example.test")),
        )
        .await;
        assert_eq!(
            a.json["data"]["checkUserExists"],
            json!({"exists": true, "availableWorkspacesCount": 1, "isEmailVerified": true})
        );
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &marker,
            Some(check("nobody@example.test")),
        )
        .await;
        assert_eq!(
            a.json["data"]["checkUserExists"],
            json!({"exists": false, "availableWorkspacesCount": 0, "isEmailVerified": false})
        );

        // 04 / 05: login token, then the exchange: no cookie at the first, the cookie at the second
        let me = sign_in(&rig).await;
        assert!(
            me.login.cookies().is_empty(),
            "the login token sets no cookie"
        );
        let login_expires = me.login.json["data"]["getLoginTokenFromCredentials"]["loginToken"]
            ["expiresAt"]
            .as_str()
            .unwrap();
        assert_eq!(
            login_expires, "2026-11-20T06:43:41.000Z",
            "a login token lives 900 s"
        );
        assert!(
            me.login.json["data"]["getLoginTokenFromCredentials"]["loginToken"]["token"]
                .as_str()
                .unwrap()
                .starts_with("lgn_")
        );
        let tokens = &me.exchange.json["data"]["getAuthTokensFromLoginToken"]["tokens"];
        assert_eq!(
            tokens["accessOrWorkspaceAgnosticToken"]["expiresAt"],
            "2026-11-20T06:58:41.000Z"
        );
        assert_eq!(tokens["refreshToken"], Value::Null, "{tokens}");
        let cookies = me.exchange.cookies();
        assert_eq!(cookies.len(), 1);
        assert_eq!(
            cookies[0],
            format!("twenty-session={}; Path=/; Expires=Wed, 19 May 2027 06:28:41 GMT; HttpOnly; SameSite=Lax", me.cookie)
        );
        assert!(me.cookie.starts_with("sess_") && me.cookie.len() == 48);
        assert_eq!(
            me.exchange.headers["content-type"],
            "application/graphql-response+json; charset=utf-8"
        );

        // 07: the session, by the cookie (the marker header, the Origin, no Authorization)
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &session_headers(&rig, &me.cookie),
            Some(op("CurrentUserSessions", SESSIONS, json!({}))),
        )
        .await;
        let list = a.json["data"]["currentUserSessions"].as_array().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["workspaceId"], WORKSPACE);
        assert_eq!(list[0]["authProvider"], "password");
        assert_eq!(list[0]["isImpersonating"], false);
        assert_eq!(list[0]["isCurrent"], true);
        assert_eq!(list[0]["createdAt"], "2026-11-20T06:28:41.000Z");
        assert_eq!(list[0]["expiresAt"], "2027-05-19T06:28:41.000Z");
        assert_eq!(list[0]["userAgent"], Value::Null);
        assert_eq!(list[0]["country"], Value::Null);
        assert!(list[0]["ipAddress"]
            .as_str()
            .unwrap()
            .starts_with("::ffff:127.0.0.1"));
        // 08: the access token alone, as Bearer
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &[("authorization", format!("Bearer {}", me.access))],
            Some(op("CurrentUserSessions", SESSIONS, json!({}))),
        )
        .await;
        assert_eq!(
            a.json["data"]["currentUserSessions"]
                .as_array()
                .unwrap()
                .len(),
            1,
            "{}",
            a.text
        );
        // 10: the cookie without the marker header is no credential; 11: but a navigation reads it
        let cookie_only = vec![
            ("cookie", format!("twenty-session={}", me.cookie)),
            ("origin", rig.origin.clone()),
        ];
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &cookie_only,
            Some(op("GetCurrentUser", SESSIONS, json!({}))),
        )
        .await;
        assert_eq!(a.message().as_deref(), Some("Missing authentication token"));
        assert_eq!(a.json["data"], Value::Null);
        assert_eq!(
            a.headers["content-type"],
            "application/graphql-response+json; charset=utf-8"
        );
        assert_eq!(
            a.json["errors"][0]["extensions"].to_string(),
            r#"{"subCode":"UNAUTHENTICATED","userFriendlyMessage":"You must be authenticated to perform this action.","code":"UNAUTHENTICATED"}"#
        );
        let mut navigate = cookie_only.clone();
        navigate.push(("sec-fetch-mode", "navigate".into()));
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &navigate,
            Some(op("CurrentUserSessions", SESSIONS, json!({}))),
        )
        .await;
        assert_eq!(
            a.json["data"]["currentUserSessions"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        // 12 / 13 / 15: a cookie, an unsafe method, an origin that is not ours: 403
        for origin in [Some("http://evil.example"), None, Some("null"), Some("")] {
            let mut h = vec![
                ("cookie", format!("twenty-session={}", me.cookie)),
                ("x-twenty-session-cookie", "1".to_owned()),
            ];
            if let Some(o) = origin {
                h.push(("origin", o.to_owned()));
            }
            let a = send(
                &rig,
                "POST",
                "/metadata",
                &h,
                Some(op("CurrentUserSessions", SESSIONS, json!({}))),
            )
            .await;
            assert_eq!(a.status, 403, "{origin:?}");
            assert_eq!(
                a.json,
                json!({"statusCode": 403, "messages": ["Request origin is not allowed for cookie-authenticated requests"], "error": "CSRF_ORIGIN_MISMATCH"})
            );
        }
        // 14: our own origin in capitals is ours
        let mut upper = session_headers(&rig, &me.cookie);
        upper.retain(|(n, _)| *n != "origin");
        upper.push(("origin", rig.origin.to_uppercase()));
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &upper,
            Some(op("CurrentUserSessions", SESSIONS, json!({}))),
        )
        .await;
        assert_eq!(a.status, 200);
        assert!(
            a.json["data"]["currentUserSessions"].is_array(),
            "{}",
            a.text
        );
        // 16: a Bearer is not subject to the origin check
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &[
                ("authorization", format!("Bearer {}", me.access)),
                ("origin", "http://evil.example".into()),
            ],
            Some(op("CurrentUserSessions", SESSIONS, json!({}))),
        )
        .await;
        assert!(a.json["data"]["currentUserSessions"].is_array());
        // 17: a GET is not subject to it either (a query the proxy forwards: asked of the stub)
        // 18: a session token as a Bearer
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &[("authorization", format!("Bearer {}", me.cookie))],
            Some(op("CurrentUserSessions", SESSIONS, json!({}))),
        )
        .await;
        assert_eq!(
            a.message().as_deref(),
            Some("Session tokens are only accepted from the session cookie")
        );
        assert_eq!(a.headers["content-type"], "application/json");
        assert!(a.json.get("data").is_none());
        assert_eq!(
            a.json["errors"][0]["extensions"].to_string(),
            r#"{"userFriendlyMessage":{"id":"z+7x/s","message":"You must be authenticated to perform this action."},"subCode":"UNAUTHENTICATED","code":"UNAUTHENTICATED"}"#
        );
        // 19: the same cookie under the __Host- name
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &[
                ("cookie", format!("__Host-twenty-session={}", me.cookie)),
                ("x-twenty-session-cookie", "1".into()),
                ("origin", rig.origin.clone()),
            ],
            Some(op("CurrentUserSessions", SESSIONS, json!({}))),
        )
        .await;
        assert!(a.json["data"]["currentUserSessions"].is_array());
        // 20: a cookie value that is not a session token
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &[
                ("cookie", "twenty-session=zzzzzzzzzzzzzzzzzzzzzzzzzz".into()),
                ("x-twenty-session-cookie", "1".into()),
                ("origin", rig.origin.clone()),
            ],
            Some(op("CurrentUserSessions", SESSIONS, json!({}))),
        )
        .await;
        assert_eq!(a.message().as_deref(), Some("Missing authentication token"));
        // 21: well-formed, unknown: refused, and the cookies are cleared
        let unknown = format!("sess_{}", "A".repeat(43));
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &session_headers(&rig, &unknown),
            Some(op("GetCurrentUser", SESSIONS, json!({}))),
        )
        .await;
        assert_eq!(
            a.message().as_deref(),
            Some("Session is invalid or has expired.")
        );
        assert_eq!(
            a.cookies(),
            [
                "__Host-twenty-session=; Path=/; Expires=Thu, 01 Jan 1970 00:00:00 GMT; HttpOnly; SameSite=Lax",
                "twenty-session=; Path=/; Expires=Thu, 01 Jan 1970 00:00:00 GMT; HttpOnly; SameSite=Lax"
            ]
        );
        // 22: no credential
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &marker,
            Some(op("CurrentUserSessions", SESSIONS, json!({}))),
        )
        .await;
        assert_eq!(a.message().as_deref(), Some("Missing authentication token"));
        // the reference checks a presented credential before any operation, public ones included
        let public = op("GetPublicWorkspaceDataByDomain", "query GetPublicWorkspaceDataByDomain($origin: String!) { getPublicWorkspaceDataByDomain(origin: $origin) { id } }", json!({"origin": rig.origin}));
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &session_headers(&rig, &unknown),
            Some(public.clone()),
        )
        .await;
        assert_eq!(
            a.message().as_deref(),
            Some("Session is invalid or has expired.")
        );
        assert_eq!(a.cookies().len(), 2);
        let mut foreign = session_headers(&rig, &unknown);
        foreign.retain(|(n, _)| *n != "origin");
        foreign.push(("origin", "http://evil.example".into()));
        assert_eq!(
            send(&rig, "POST", "/metadata", &foreign, Some(public.clone()))
                .await
                .status,
            403
        );
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &[
                ("authorization", "Bearer garbage".into()),
                ("origin", rig.origin.clone()),
            ],
            Some(public.clone()),
        )
        .await;
        assert_eq!(a.message().as_deref(), Some("Token invalid."));
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &[
                ("cookie", "twenty-session=zzz".into()),
                ("x-twenty-session-cookie", "1".into()),
                ("origin", rig.origin.clone()),
            ],
            Some(public.clone()),
        )
        .await;
        assert_eq!(
            a.json["data"]["getPublicWorkspaceDataByDomain"]["id"],
            WORKSPACE
        );
        // signOut with no credential at all: true, and nothing happens (probed on the reference)
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &marker,
            Some(op("SignOut", SIGN_OUT, json!({}))),
        )
        .await;
        assert_eq!(a.json, json!({"data": {"signOut": true}}));
        assert!(a.cookies().is_empty());

        // 24: a login token used twice
        let second = sign_in(&rig).await;
        let token = second.login.json["data"]["getLoginTokenFromCredentials"]["loginToken"]
            ["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let again = send(
            &rig,
            "POST",
            "/metadata",
            &marker,
            Some(op(
                "getAuthTokensFromLoginToken",
                EXCHANGE,
                json!({"loginToken": token, "origin": rig.origin}),
            )),
        )
        .await;
        assert_eq!(
            again.message().as_deref(),
            Some("Login token has already been used")
        );
        assert_eq!(
            again.json["errors"][0]["extensions"].to_string(),
            r#"{"userFriendlyMessage":"You must be authenticated to perform this action.","subCode":"UNAUTHENTICATED","code":"UNAUTHENTICATED"}"#
        );
        assert_eq!(again.json["data"], Value::Null);
        // 82 / 83: garbage, and an access token, as a login token
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &marker,
            Some(op(
                "getAuthTokensFromLoginToken",
                EXCHANGE,
                json!({"loginToken": "garbage-login-token-xxxx", "origin": rig.origin}),
            )),
        )
        .await;
        assert_eq!(a.message().as_deref(), Some("Token invalid."));
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &marker,
            Some(op(
                "getAuthTokensFromLoginToken",
                EXCHANGE,
                json!({"loginToken": me.access, "origin": rig.origin}),
            )),
        )
        .await;
        assert_eq!(a.message().as_deref(), Some("Expected a login token"));
        assert_eq!(a.code().as_deref(), Some("FORBIDDEN"));
        assert_eq!(
            a.json["errors"][0]["extensions"]["subCode"],
            "INVALID_JWT_TOKEN_TYPE"
        );
        // 25 / 26: a wrong password, an unknown e-mail
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &marker,
            Some(op(
                "GetLoginTokenFromCredentials",
                LOGIN,
                json!({"email": "ann@example.test", "password": "nope", "origin": rig.origin}),
            )),
        )
        .await;
        assert_eq!(
            a.json,
            json!({"errors": [{"message": "Wrong password", "extensions": {"subCode": "FORBIDDEN_EXCEPTION", "userFriendlyMessage": "Wrong password.", "code": "FORBIDDEN"}}], "data": null})
        );
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &marker,
            Some(op(
                "GetLoginTokenFromCredentials",
                LOGIN,
                json!({"email": "nobody@example.test", "password": "nope", "origin": rig.origin}),
            )),
        )
        .await;
        assert_eq!(
            a.json,
            json!({"errors": [{"message": "User not found", "extensions": {"subCode": "USER_NOT_FOUND", "userFriendlyMessage": "User not found.", "code": "UNAUTHENTICATED"}}], "data": null})
        );
        // 28: a login token is bound to the origin it was issued for (the reference does not bind it: by design)
        let third = sign_in(&rig).await;
        let token = third.login.json["data"]["getLoginTokenFromCredentials"]["loginToken"]["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let _ = token;
        let issued = send(
            &rig,
            "POST",
            "/metadata",
            &marker,
            Some(op(
                "GetLoginTokenFromCredentials",
                LOGIN,
                json!({"email": "ann@example.test", "password": PASSWORD, "origin": rig.origin}),
            )),
        )
        .await;
        let held = issued.json["data"]["getLoginTokenFromCredentials"]["loginToken"]["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &marker,
            Some(op(
                "getAuthTokensFromLoginToken",
                EXCHANGE,
                json!({"loginToken": held, "origin": "http://other.example"}),
            )),
        )
        .await;
        assert_eq!(a.message().as_deref(), Some("Token invalid."));
        assert!(a.cookies().is_empty());
        // 30: right credentials, an origin that is no workspace: a login token is issued (as the reference does)
        let a = send(&rig, "POST", "/metadata", &marker, Some(op("GetLoginTokenFromCredentials", LOGIN, json!({"email": "ann@example.test", "password": PASSWORD, "origin": "http://other.example"})))).await;
        assert!(
            a.json["data"]["getLoginTokenFromCredentials"]["loginToken"]["token"].is_string(),
            "{}",
            a.text
        );

        // 42 / 43 / 44 / 46: sign out by the cookie; the cookie, the access token, a second sign-out after it
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &session_headers(&rig, &second.cookie),
            Some(op("SignOut", SIGN_OUT, json!({}))),
        )
        .await;
        assert_eq!(a.json, json!({"data": {"signOut": true}}));
        assert_eq!(a.cookies().len(), 2);
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &session_headers(&rig, &second.cookie),
            Some(op("GetCurrentUser", SESSIONS, json!({}))),
        )
        .await;
        assert_eq!(
            a.message().as_deref(),
            Some("Session is invalid or has expired.")
        );
        assert_eq!(a.cookies().len(), 2);
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &[("authorization", format!("Bearer {}", second.access))],
            Some(op("CurrentUserSessions", SESSIONS, json!({}))),
        )
        .await;
        assert_eq!(
            a.message().as_deref(),
            Some("Session is invalid or has expired."),
            "an access token stops working at sign-out"
        );
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &session_headers(&rig, &second.cookie),
            Some(op("SignOut", SIGN_OUT, json!({}))),
        )
        .await;
        assert_eq!(
            a.message().as_deref(),
            Some("Session is invalid or has expired.")
        );
        // 47: sign-out is per session
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &session_headers(&rig, &me.cookie),
            Some(op("CurrentUserSessions", SESSIONS, json!({}))),
        )
        .await;
        assert!(a.json["data"]["currentUserSessions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["isCurrent"] == true));
        // 48: a refreshToken argument changes nothing
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &session_headers(&rig, &third.cookie),
            Some(op(
                "SignOut",
                SIGN_OUT,
                json!({"refreshToken": "ref_of_an_earlier_release"}),
            )),
        )
        .await;
        assert_eq!(a.json, json!({"data": {"signOut": true}}));
        // nothing of all this reached the reference
        assert_eq!(rig.upstream.requests().len(), 0);
    });
}

#[test]
fn renew_token_is_refused_by_name_and_never_forwarded() {
    run(async {
        let rig = new_rig(Options {
            bridge: true,
            ..Options::default()
        })
        .await;
        let me = sign_in(&rig).await;
        let before = rig.upstream.count();
        let a = send(&rig, "POST", "/metadata", &session_headers(&rig, &me.cookie), Some(op("RenewToken", "mutation RenewToken($appToken: String!) { renewToken(appToken: $appToken) { tokens { refreshToken { token } } } }", json!({"appToken": "ref_of_an_earlier_release"})))).await;
        assert_eq!(a.code().as_deref(), Some("eck_unsupported"));
        assert!(a.message().unwrap().contains("renewToken"));
        assert_eq!(
            rig.upstream.count(),
            before,
            "nothing was asked of the reference"
        );
        // an identity operation in a form this layer does not serve (an alias) is refused, never forwarded
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &session_headers(&rig, &me.cookie),
            Some(op("X", "mutation X { s: signOut }", json!({}))),
        )
        .await;
        assert_eq!(a.code().as_deref(), Some("eck_unsupported"));
        let a = send(&rig, "POST", "/metadata", &session_headers(&rig, &me.cookie), Some(op("X", "mutation X { signOut getLoginTokenFromCredentials(email: \"a\", password: \"b\", origin: \"c\") { loginToken { token } } }", json!({})))).await;
        assert_eq!(a.code().as_deref(), Some("eck_unsupported"));
        assert_eq!(rig.upstream.count(), before);
    });
}

// ---- no caller, no answer, no read -----------------------------------------------------------------------------------------

#[test]
fn a_request_without_a_caller_is_refused_before_any_store_read_of_records() {
    run(async {
        let rig = new_rig(Options::default()).await;
        let me = sign_in(&rig).await;
        let sign_out_cookie = sign_in(&rig).await;
        let reads = || rig.counting.reads.load(Ordering::SeqCst);
        let records = op("Things", THINGS, json!({}));
        // the control: a signed-in caller does read
        let before = reads();
        let a = send(
            &rig,
            "POST",
            "/graphql",
            &session_headers(&rig, &me.cookie),
            Some(records.clone()),
        )
        .await;
        assert_eq!(a.json["data"]["things"]["totalCount"], 0, "{}", a.text);
        assert!(
            reads() > before,
            "the control must show that a read is counted"
        );
        // no cookie
        let before = reads();
        let a = send(
            &rig,
            "POST",
            "/graphql",
            &[("origin", rig.origin.clone())],
            Some(records.clone()),
        )
        .await;
        assert_eq!(a.message().as_deref(), Some("Authentication required"));
        assert_eq!(a.json["data"], Value::Null, "{}", a.text);
        // a foreign origin, with a perfectly good session
        let mut foreign = session_headers(&rig, &me.cookie);
        foreign.retain(|(n, _)| *n != "origin");
        foreign.push(("origin", "http://evil.example".into()));
        let a = send(&rig, "POST", "/graphql", &foreign, Some(records.clone())).await;
        assert_eq!(a.status, 403);
        // no origin at all
        let a = send(
            &rig,
            "POST",
            "/graphql",
            &[
                ("cookie", format!("twenty-session={}", me.cookie)),
                ("x-twenty-session-cookie", "1".into()),
            ],
            Some(records.clone()),
        )
        .await;
        assert_eq!(a.status, 403);
        // a mutation, with no credential
        let a = send(
            &rig,
            "POST",
            "/graphql",
            &[("origin", rig.origin.clone())],
            Some(json!({"query": CREATE})),
        )
        .await;
        assert_eq!(a.message().as_deref(), Some("Authentication required"));
        // after sign-out
        let out = send(
            &rig,
            "POST",
            "/metadata",
            &session_headers(&rig, &sign_out_cookie.cookie),
            Some(op("SignOut", SIGN_OUT, json!({}))),
        )
        .await;
        assert_eq!(out.json["data"]["signOut"], true);
        let before_dead = reads();
        let a = send(
            &rig,
            "POST",
            "/graphql",
            &session_headers(&rig, &sign_out_cookie.cookie),
            Some(records.clone()),
        )
        .await;
        assert_eq!(
            a.message().as_deref(),
            Some("Session is invalid or has expired.")
        );
        assert_eq!(reads(), before_dead, "a dead session reads no record");
        // the access token of a signed-out session
        let a = send(
            &rig,
            "POST",
            "/graphql",
            &[(
                "authorization",
                format!("Bearer {}", sign_out_cookie.access),
            )],
            Some(records.clone()),
        )
        .await;
        assert_eq!(
            a.message().as_deref(),
            Some("Session is invalid or has expired.")
        );
        // a Bearer that is garbage, a key that is no key, a reference JWT
        for bearer in [
            "garbage",
            "key_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            concat!("eyJhbGciOiJFUzI1NiJ9", ".eyJ0eXBlIjoiQVBJX0tFWSJ9", ".c2ln"),
        ] {
            let a = send(
                &rig,
                "POST",
                "/graphql",
                &[("authorization", format!("Bearer {bearer}"))],
                Some(records.clone()),
            )
            .await;
            assert!(
                a.json["errors"].is_array() && a.json["data"] == Value::Null
                    || a.json.get("data").is_none(),
                "{bearer}: {}",
                a.text
            );
        }
        assert_eq!(reads(), before_dead, "no refused request read a record");
        let _ = before;
        // state reads on /metadata need a caller too (not an identity operation)
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &[
                ("origin", rig.origin.clone()),
                ("x-twenty-session-cookie", "1".into()),
            ],
            Some(op(
                "FindManyApplications",
                "query FindManyApplications { findManyApplications { id } }",
                json!({}),
            )),
        )
        .await;
        assert_eq!(a.message().as_deref(), Some("Missing authentication token"));
        assert_eq!(
            rig.upstream.requests().len(),
            0,
            "nothing refused was forwarded"
        );
    });
}

#[test]
fn two_exchanges_of_one_login_token_over_http_make_exactly_one_session() {
    run(async {
        let rig = Arc::new(new_rig(Options::default()).await);
        let marker = vec![
            ("x-twenty-session-cookie", "1".to_owned()),
            ("origin", rig.origin.clone()),
        ];
        for round in 0..3 {
            let login = send(&rig, "POST", "/metadata", &marker, Some(op("GetLoginTokenFromCredentials", LOGIN, json!({"email": "ann@example.test", "password": PASSWORD, "origin": rig.origin})))).await;
            let token = login.json["data"]["getLoginTokenFromCredentials"]["loginToken"]["token"]
                .as_str()
                .unwrap()
                .to_owned();
            let tasks: Vec<_> = (0..4)
                .map(|_| {
                    let (rig, marker, token) = (rig.clone(), marker.clone(), token.clone());
                    tokio::spawn(async move {
                        send(
                            &rig,
                            "POST",
                            "/metadata",
                            &marker,
                            Some(op(
                                "getAuthTokensFromLoginToken",
                                EXCHANGE,
                                json!({"loginToken": token, "origin": rig.origin}),
                            )),
                        )
                        .await
                    })
                })
                .collect();
            let mut won = 0;
            for t in tasks {
                let a = t.await.unwrap();
                if a.json["data"]["getAuthTokensFromLoginToken"].is_object() {
                    won += 1;
                } else {
                    assert_eq!(
                        a.message().as_deref(),
                        Some("Login token has already been used"),
                        "{}",
                        a.text
                    );
                }
            }
            assert_eq!(won, 1, "round {round}");
        }
        let sessions = rig
            .auth
            .sessions_of_user(&uid("ann"), &WorkspaceId::new(WORKSPACE).unwrap())
            .await
            .unwrap();
        assert_eq!(sessions.len(), 3);
    });
}

// ---- the throttle ---------------------------------------------------------------------------------------------------------------

#[test]
fn sign_in_is_throttled_per_account_and_a_throttled_attempt_runs_no_check() {
    run(async {
        let rig = new_rig(Options {
            limits: ThrottleLimits {
                window_ms: 900_000,
                max_per_account: 2,
                max_per_address: 50,
            },
            ..Options::default()
        })
        .await;
        let marker = vec![
            ("x-twenty-session-cookie", "1".to_owned()),
            ("origin", rig.origin.clone()),
        ];
        let login = |email: &'static str, password: &'static str| {
            op(
                "GetLoginTokenFromCredentials",
                LOGIN,
                json!({"email": email, "password": password, "origin": rig.origin}),
            )
        };
        // only failures count: three sign-ins in a row that succeed are not throttled
        for _ in 0..3 {
            let a = send(
                &rig,
                "POST",
                "/metadata",
                &marker,
                Some(login("ann@example.test", PASSWORD)),
            )
            .await;
            assert!(
                a.json["data"]["getLoginTokenFromCredentials"].is_object(),
                "{}",
                a.text
            );
        }
        // two failures are answered as failures
        for _ in 0..2 {
            let a = send(
                &rig,
                "POST",
                "/metadata",
                &marker,
                Some(login("ann@example.test", "wrong")),
            )
            .await;
            assert_eq!(a.message().as_deref(), Some("Wrong password"));
        }
        // the third is throttled - even with the right password: no check runs for a throttled attempt
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &marker,
            Some(login("ann@example.test", PASSWORD)),
        )
        .await;
        assert_eq!(a.code().as_deref(), Some("eck_throttled"));
        assert_eq!(
            a.message().as_deref(),
            Some("Too many attempts. Try again later.")
        );
        assert_eq!(a.status, 200);
        let retry: u64 = a.headers["retry-after"].to_str().unwrap().parse().unwrap();
        assert!((1..=900).contains(&retry), "{retry}");
        // it is itself counted
        let account = {
            use sha2::{Digest, Sha256};
            let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
            (
                hex(&Sha256::digest(b"account\0ann@example.test")),
                hex(&Sha256::digest(b"address\0::ffff:127.0.0.1")),
            )
        };
        let refused = rig
            .auth
            .throttle_refused(crm_store::AttemptKeys {
                account: &account.0,
                address: &account.1,
            })
            .await
            .unwrap();
        assert_eq!(refused.0, 1, "one refused attempt of the account");
        // another account is not throttled by it
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &marker,
            Some(login("bob@example.test", PASSWORD)),
        )
        .await;
        assert!(a.json["data"]["getLoginTokenFromCredentials"].is_object());
        // the window ends: the account signs in again
        rig.advance(900_001);
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &marker,
            Some(login("ann@example.test", PASSWORD)),
        )
        .await;
        assert!(
            a.json["data"]["getLoginTokenFromCredentials"].is_object(),
            "{}",
            a.text
        );
    });
}

// ---- no mutation on a GET ---------------------------------------------------------------------------------------------------------

#[test]
fn a_mutation_never_runs_on_a_get_and_a_query_by_get_is_forwarded() {
    run(async {
        let rig = new_rig(Options::default()).await;
        let me = sign_in(&rig).await;
        for route in ["/metadata", "/graphql"] {
            let q = urlencoding_query("mutation { signOut }");
            let a = send(
                &rig,
                "GET",
                &format!("{route}?query={q}"),
                &session_headers(&rig, &me.cookie),
                None,
            )
            .await;
            assert_eq!(a.status, 405, "{route}");
            assert_eq!(
                a.message().as_deref(),
                Some("Can only perform a mutation operation from a POST request.")
            );
            assert_eq!(a.headers["allow"], "POST");
            let a = send(
                &rig,
                "GET",
                &format!("{route}?query={q}"),
                &[("origin", rig.origin.clone())],
                None,
            )
            .await;
            assert_eq!(a.status, 405);
        }
        // the session lives: nothing was signed out
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &session_headers(&rig, &me.cookie),
            Some(op("CurrentUserSessions", SESSIONS, json!({}))),
        )
        .await;
        assert!(a.json["data"]["currentUserSessions"].is_array());
        assert_eq!(
            rig.upstream.requests().len(),
            0,
            "no mutation by GET reached the reference"
        );
        // an identity query is not served over GET: refused by name, not forwarded
        let q = urlencoding_query("{ currentUserSessions { id } }");
        let a = send(
            &rig,
            "GET",
            &format!("/metadata?query={q}"),
            &session_headers(&rig, &me.cookie),
            None,
        )
        .await;
        assert_eq!(a.code().as_deref(), Some("eck_unsupported"));
        assert_eq!(rig.upstream.requests().len(), 0);
        // another spelling of an endpoint is not a way round its door
        for route in [
            "/metadata/",
            "/graphql/",
            "/GRAPHQL",
            "/Metadata",
            "//metadata",
        ] {
            let a = send(&rig, "POST", route, &[("origin", rig.origin.clone())], Some(op("GetPublicWorkspaceDataByDomain", "query GetPublicWorkspaceDataByDomain($origin: String!) { getPublicWorkspaceDataByDomain(origin: $origin) { id } }", json!({"origin": rig.origin})))).await;
            assert_eq!(a.status, 404, "{route}");
        }
        assert_eq!(rig.upstream.requests().len(), 0);
        // any other query by GET goes to the reference
        let q = urlencoding_query("{ currentUser { email } }");
        let a = send(
            &rig,
            "GET",
            &format!("/metadata?query={q}"),
            &session_headers(&rig, &me.cookie),
            None,
        )
        .await;
        assert_eq!(a.json["data"]["from"], "upstream");
        assert_eq!(rig.upstream.requests().len(), 1);
        assert_eq!(rig.upstream.requests()[0].method, "GET");
    });
}

fn urlencoding_query(query: &str) -> String {
    reqwest::Url::parse_with_params("http://x/", [("query", query)])
        .unwrap()
        .query()
        .unwrap()
        .trim_start_matches("query=")
        .to_owned()
}

// ---- the origin rule ----------------------------------------------------------------------------------------------------------------

#[test]
fn only_a_configured_origin_is_told_it_may_send_credentials_and_a_cookie_is_secure_on_https() {
    run(async {
        let rig = new_rig(Options {
            bridge: true,
            ..Options::default()
        })
        .await;
        let me = sign_in(&rig).await;
        let marker = vec![("x-twenty-session-cookie", "1".to_owned())];
        let with_origin = |origin: &str| {
            let mut h = marker.clone();
            h.push(("origin", origin.to_owned()));
            h
        };
        // an answer of ours: the configured origin is echoed with credentials allowed, any other gets nothing
        let q = op(
            "CheckUserExists",
            "query CheckUserExists($email: String!) { checkUserExists(email: $email) { exists } }",
            json!({"email": "ann@example.test"}),
        );
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &with_origin(&rig.origin),
            Some(q.clone()),
        )
        .await;
        assert_eq!(
            a.headers["access-control-allow-origin"],
            rig.origin.as_str()
        );
        assert_eq!(a.headers["access-control-allow-credentials"], "true");
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &with_origin("http://evil.example"),
            Some(q.clone()),
        )
        .await;
        assert!(a.headers.get("access-control-allow-origin").is_none());
        assert!(a.headers.get("access-control-allow-credentials").is_none());
        // a refusal of ours, too
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &with_origin("http://evil.example"),
            Some(op("CurrentUserSessions", SESSIONS, json!({}))),
        )
        .await;
        assert!(a.headers.get("access-control-allow-origin").is_none());
        // a forwarded answer: the reference's wildcard with credentials is replaced by our rule
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &session_headers(&rig, &me.cookie),
            Some(op("Other", "query Other { currentUser { id } }", json!({}))),
        )
        .await;
        assert_eq!(a.json["data"]["from"], "upstream");
        assert_eq!(
            a.headers["access-control-allow-origin"],
            rig.origin.as_str()
        );
        let mut evil = session_headers(&rig, &me.cookie);
        evil.retain(|(n, _)| *n != "origin");
        evil.push(("origin", "http://evil.example".into()));
        // (a foreign origin with a cookie is refused 403 before anything is forwarded)
        assert_eq!(
            send(
                &rig,
                "POST",
                "/metadata",
                &evil,
                Some(op("Other", "query Other { currentUser { id } }", json!({})))
            )
            .await
            .status,
            403
        );
        let a = send(
            &rig,
            "GET",
            "/healthz-ish",
            &[("origin", "http://evil.example".into())],
            None,
        )
        .await;
        assert!(
            a.headers.get("access-control-allow-origin").is_none(),
            "the reference's wildcard never reaches a foreign origin"
        );
        assert!(a.headers.get("access-control-allow-credentials").is_none());

        // https: Secure, on the cookie and on the clearing cookies
        let https = new_rig(Options {
            https: true,
            ..Options::default()
        })
        .await;
        let h = vec![
            ("x-twenty-session-cookie", "1".to_owned()),
            ("origin", https.origin.clone()),
        ];
        let login = send(
            &https,
            "POST",
            "/metadata",
            &h,
            Some(op(
                "GetLoginTokenFromCredentials",
                LOGIN,
                json!({"email": "ann@example.test", "password": PASSWORD, "origin": https.origin}),
            )),
        )
        .await;
        let token = login.json["data"]["getLoginTokenFromCredentials"]["loginToken"]["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let a = send(
            &https,
            "POST",
            "/metadata",
            &h,
            Some(op(
                "getAuthTokensFromLoginToken",
                EXCHANGE,
                json!({"loginToken": token, "origin": https.origin}),
            )),
        )
        .await;
        let cookie = &a.cookies()[0];
        assert!(
            cookie.ends_with("; HttpOnly; SameSite=Lax; Secure"),
            "{cookie}"
        );
        let value = cookie
            .strip_prefix("twenty-session=")
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned();
        let out = send(
            &https,
            "POST",
            "/metadata",
            &session_headers(&https, &value),
            Some(op("SignOut", SIGN_OUT, json!({}))),
        )
        .await;
        assert!(
            out.cookies().iter().all(|c| c.ends_with("; Secure")),
            "{:?}",
            out.cookies()
        );
    });
}

// ---- the bridge to the reference ------------------------------------------------------------------------------------------------------

#[test]
fn the_bridge_carries_the_reference_session_and_never_ours_and_never_the_references_to_the_client()
{
    run(async {
        let rig = new_rig(Options {
            bridge: true,
            ..Options::default()
        })
        .await;
        let me = sign_in(&rig).await;
        // sign-in asked the reference twice: the credentials, then the exchange (with the reference's own login token)
        let seen = rig.upstream.requests();
        assert_eq!(seen.len(), 2, "{seen:?}");
        assert!(seen[0].body.contains("getLoginTokenFromCredentials"));
        assert!(seen[1].body.contains("reference-login-token"));
        assert!(seen
            .iter()
            .all(|s| s.cookie.is_none() && s.authorization.is_none()));
        assert!(
            !seen[1].body.contains("lgn_"),
            "our login token is not sent to the reference"
        );
        // a forwarded request: the reference's cookie in place of ours; the client's Authorization removed
        let mut h = session_headers(&rig, &me.cookie);
        h.push(("authorization", format!("Bearer {}", me.access)));
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &h,
            Some(op("Other", "query Other { currentUser { id } }", json!({}))),
        )
        .await;
        assert_eq!(a.json["data"]["from"], "upstream");
        let forwarded = rig.upstream.requests().pop().unwrap();
        assert_eq!(
            forwarded.cookie.as_deref(),
            Some(format!("twenty-session={REFERENCE_SESSION}").as_str())
        );
        assert!(forwarded.authorization.is_none());
        // the reference tried to give the client its own session: removed
        assert!(
            a.cookies()
                .iter()
                .all(|c| !c.contains("LEAK") && !c.contains(REFERENCE_SESSION)),
            "{:?}",
            a.cookies()
        );
        // nothing of ours, anywhere in what the reference saw
        let everything = format!("{:?}", rig.upstream.all());
        for secret in [&me.cookie, &me.access] {
            assert!(
                !everything.contains(secret.as_str()),
                "a secret of ours reached the reference"
            );
        }
        // our other cookies pass; ours under both names never do
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &[
                (
                    "cookie",
                    format!(
                        "theme=dark; twenty-session={}; __Host-twenty-session={}",
                        me.cookie, me.cookie
                    ),
                ),
                ("x-twenty-session-cookie", "1".into()),
                ("origin", rig.origin.clone()),
            ],
            Some(op("Other", "query Other { currentUser { id } }", json!({}))),
        )
        .await;
        assert_eq!(a.json["data"]["from"], "upstream");
        let forwarded = rig.upstream.requests().pop().unwrap();
        assert_eq!(
            forwarded.cookie.as_deref(),
            Some(format!("theme=dark; twenty-session={REFERENCE_SESSION}").as_str())
        );
        // a request with no valid caller is never forwarded (and so carries nothing)
        let count = rig.upstream.count();
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &[
                ("origin", rig.origin.clone()),
                ("x-twenty-session-cookie", "1".into()),
            ],
            Some(op("Other", "query Other { currentUser { id } }", json!({}))),
        )
        .await;
        assert_eq!(a.message().as_deref(), Some("Missing authentication token"));
        assert_eq!(rig.upstream.count(), count);
        // a path that is not GraphQL: forwarded, the cookie of ours replaced; with no session, no cookie at all
        let a = send(
            &rig,
            "GET",
            "/rest/people",
            &[
                ("cookie", format!("twenty-session={}", me.cookie)),
                ("x-twenty-session-cookie", "1".into()),
                ("origin", rig.origin.clone()),
            ],
            None,
        )
        .await;
        assert_eq!(a.json["data"]["from"], "upstream");
        let forwarded = rig.upstream.requests().pop().unwrap();
        assert_eq!(
            forwarded.cookie.as_deref(),
            Some(format!("twenty-session={REFERENCE_SESSION}").as_str())
        );
        let a = send(
            &rig,
            "GET",
            "/rest/people",
            &[
                ("cookie", format!("twenty-session=sess_{}", "B".repeat(43))),
                ("x-twenty-session-cookie", "1".into()),
            ],
            None,
        )
        .await;
        assert_eq!(a.json["data"]["from"], "upstream");
        assert_eq!(
            rig.upstream.requests().pop().unwrap().cookie,
            None,
            "an unknown session of ours is not even sent on"
        );
        // sign-out signs the reference's session out too
        let out = send(
            &rig,
            "POST",
            "/metadata",
            &session_headers(&rig, &me.cookie),
            Some(op("SignOut", SIGN_OUT, json!({}))),
        )
        .await;
        assert_eq!(out.json["data"]["signOut"], true);
        let last = rig.upstream.requests().pop().unwrap();
        assert!(last.body.contains("signOut"));
        assert_eq!(
            last.cookie.as_deref(),
            Some(format!("twenty-session={REFERENCE_SESSION}").as_str())
        );
    });
}

#[test]
fn after_a_restart_the_bridge_is_empty_and_a_forwarded_request_gets_the_references_own_session_refusal(
) {
    run(async {
        let defs = definitions();
        let dir = tempfile::tempdir().unwrap();
        let defs_path = dir.path().join("definitions.json");
        std::fs::write(&defs_path, defs.to_string()).unwrap();
        let auth = Arc::new(
            StandaloneStore::in_memory(StoreOptions::default())
                .await
                .unwrap(),
        );
        seed(&auth).await;
        let now = Arc::new(AtomicI64::new(T0));
        let first = rig_on(
            Options {
                bridge: true,
                ..Options::default()
            },
            auth.clone(),
            dir,
            defs_path.clone(),
            workspace_from_api_json(&defs).unwrap(),
            now.clone(),
            Upstream::default(),
        )
        .await;
        let me = sign_in(&first).await;
        // the same store, a new gateway (the same public origin is not needed: a Bearer carries no origin)
        let dir2 = tempfile::tempdir().unwrap();
        let second = rig_on(
            Options {
                bridge: true,
                ..Options::default()
            },
            auth,
            dir2,
            defs_path,
            workspace_from_api_json(&defs).unwrap(),
            now,
            Upstream::default(),
        )
        .await;
        let a = send(
            &second,
            "POST",
            "/metadata",
            &[("authorization", format!("Bearer {}", me.access))],
            Some(op("Other", "query Other { currentUser { id } }", json!({}))),
        )
        .await;
        assert_eq!(
            a.json["data"]["from"], "upstream",
            "our session is good here"
        );
        let forwarded = second.upstream.requests().pop().unwrap();
        assert_eq!(
            forwarded.cookie.as_deref(),
            Some(format!("twenty-session={UNKNOWN_REFERENCE_SESSION}").as_str())
        );
        assert!(!format!("{:?}", second.upstream.all()).contains(&me.access));
    });
}

#[test]
fn the_bridge_is_refused_unless_the_gateway_listens_on_a_loopback_address() {
    run(async {
        let auth = Arc::new(
            StandaloneStore::in_memory(StoreOptions::default())
                .await
                .unwrap(),
        );
        seed(&auth).await;
        let config = IdentityConfig {
            public_origins: vec!["http://127.0.0.1:3460".into()],
            limits: Options::default().limits,
            policy: Policy::OBSERVED,
            bridge_upstream: Some("http://127.0.0.1:3411".into()),
        };
        for bad in ["0.0.0.0:3460", "192.168.1.5:3460", "[::]:3460"] {
            let err = Identity::open(
                auth.clone() as Arc<dyn AuthStore>,
                config.clone(),
                WORKSPACE,
                bad.parse().unwrap(),
            )
            .await
            .unwrap_err();
            assert!(format!("{err:#}").contains("loopback"), "{bad}: {err:#}");
        }
        assert!(Identity::open(
            auth.clone() as Arc<dyn AuthStore>,
            config.clone(),
            WORKSPACE,
            "127.0.0.1:3460".parse().unwrap()
        )
        .await
        .is_ok());
        // without a bridge there is nothing to fence
        let mut plain = config.clone();
        plain.bridge_upstream = None;
        assert!(Identity::open(
            auth.clone() as Arc<dyn AuthStore>,
            plain,
            WORKSPACE,
            "0.0.0.0:3460".parse().unwrap()
        )
        .await
        .is_ok());
        // a store with no identity, and the identity of another workspace, are refused with what to do
        let empty = Arc::new(
            StandaloneStore::in_memory(StoreOptions::default())
                .await
                .unwrap(),
        );
        let err = Identity::open(
            empty as Arc<dyn AuthStore>,
            config.clone(),
            WORKSPACE,
            "127.0.0.1:3460".parse().unwrap(),
        )
        .await
        .unwrap_err();
        assert!(
            format!("{err:#}").contains("crm-import --identity"),
            "{err:#}"
        );
        let err = Identity::open(
            auth as Arc<dyn AuthStore>,
            config,
            "30303030-0000-4000-8000-000000000001",
            "127.0.0.1:3460".parse().unwrap(),
        )
        .await
        .unwrap_err();
        assert!(
            format!("{err:#}").contains("another") || format!("{err:#}").contains("workspace"),
            "{err:#}"
        );
    });
}

// ---- the caller's language (WP-083) ----------------------------------------------------------------------------------------------------

#[test]
fn a_member_is_refused_in_the_members_language_and_a_key_or_nobody_in_the_headers() {
    run(async {
        let rig = new_rig(Options::default()).await;
        let me = sign_in(&rig).await;
        let friendly = |a: &Answer| {
            a.json["errors"][0]["extensions"]["userFriendlyMessage"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| panic!("{}", a.text))
        };
        let missing = json!({"query": "{ thing(filter: {id: {eq: \"00000000-0000-4000-8000-000000000000\"}}) { id } }"});
        for locale in ["en", "de-DE"] {
            let mut headers = session_headers(&rig, &me.cookie);
            headers.push(("x-locale", locale.into()));
            let a = send(&rig, "POST", "/graphql", &headers, Some(missing.clone())).await;
            assert_eq!(a.message().as_deref(), Some("Record not found"));
            assert_eq!(
                friendly(&a),
                "Cet enregistrement n'existe pas ou a été supprimé."
            );
        }
        let issued = issue_api_key(
            &mut RngCoreAdapter(OsRng),
            WorkspaceId::new(WORKSPACE).unwrap(),
            RoleId::new("role-admin").unwrap(),
            "ci key",
            None,
            Timestamp(T0),
        )
        .unwrap();
        rig.auth.insert_api_key(&issued.stored).await.unwrap();
        let key = |locale: &str| {
            vec![
                ("authorization", format!("Bearer {}", issued.shown.expose())),
                ("x-locale", locale.to_owned()),
            ]
        };
        let a = send(&rig, "POST", "/graphql", &key("de"), Some(missing.clone())).await;
        assert_eq!(
            friendly(&a),
            "Dieser Datensatz existiert nicht oder wurde gelöscht."
        );
        let a = send(&rig, "POST", "/graphql", &key("en"), Some(missing)).await;
        assert_eq!(
            friendly(&a),
            "This record does not exist or has been deleted."
        );
        // nobody yet: the sign-in, and a request without a token
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &[("origin", rig.origin.clone()), ("x-locale", "de-DE".into())],
            Some(op(
                "GetLoginTokenFromCredentials",
                LOGIN,
                json!({"email": "ann@example.test", "password": "not it", "origin": rig.origin}),
            )),
        )
        .await;
        assert_eq!(friendly(&a), "Falsches Passwort.");
        // the same with a live session is told in the member's language
        for (query, says) in [
            (
                op(
                    "GetLoginTokenFromCredentials",
                    LOGIN,
                    json!({"email": "ann@example.test", "password": "not it", "origin": rig.origin}),
                ),
                "Mot de passe incorrect.",
            ),
            (
                op(
                    "getAuthTokensFromLoginToken",
                    EXCHANGE,
                    json!({"loginToken": "not one", "origin": rig.origin}),
                ),
                "Vous devez être authentifié pour effectuer cette action.",
            ),
        ] {
            let mut headers = session_headers(&rig, &me.cookie);
            headers.push(("x-locale", "de-DE".into()));
            let a = send(&rig, "POST", "/metadata", &headers, Some(query)).await;
            assert_eq!(friendly(&a), says, "{}", a.text);
        }
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &[("x-locale", "de-DE".into())],
            Some(json!({"query": "{ getViews { id } }"})),
        )
        .await;
        assert_eq!(
            friendly(&a),
            "Sie müssen authentifiziert sein, um diese Aktion auszuführen."
        );
    });
}

// ---- who writes ----------------------------------------------------------------------------------------------------------------------

#[test]
fn a_mutation_is_made_by_the_member_or_the_key_the_gateway_authenticated_and_never_asks_the_reference(
) {
    run(async {
        let rig = new_rig(Options {
            writes: true,
            ..Options::default()
        })
        .await;
        let me = sign_in(&rig).await;
        let a = send(
            &rig,
            "POST",
            "/graphql",
            &session_headers(&rig, &me.cookie),
            Some(json!({"query": CREATE})),
        )
        .await;
        assert_eq!(a.headers["x-eck-served"], "native", "{}", a.text);
        assert_eq!(
            a.json["data"]["createThing"]["createdBy"],
            json!({"source": "MANUAL", "name": "Ann Apple", "workspaceMemberId": ANN_MEMBER})
        );
        // by an access token too
        let a = send(
            &rig,
            "POST",
            "/graphql",
            &[("authorization", format!("Bearer {}", me.access))],
            Some(json!({"query": CREATE})),
        )
        .await;
        assert_eq!(
            a.json["data"]["createThing"]["createdBy"]["name"], "Ann Apple",
            "{}",
            a.text
        );
        // and by a key of ours: the actor is the key's name
        let issued = issue_api_key(
            &mut RngCoreAdapter(OsRng),
            WorkspaceId::new(WORKSPACE).unwrap(),
            RoleId::new("role-admin").unwrap(),
            "ci key",
            None,
            Timestamp(T0),
        )
        .unwrap();
        rig.auth.insert_api_key(&issued.stored).await.unwrap();
        let a = send(
            &rig,
            "POST",
            "/graphql",
            &[("authorization", format!("Bearer {}", issued.shown.expose()))],
            Some(json!({"query": CREATE})),
        )
        .await;
        assert_eq!(
            a.json["data"]["createThing"]["createdBy"],
            json!({"source": "API", "name": "ci key", "workspaceMemberId": null}),
            "{}",
            a.text
        );
        // a read by the key
        let a = send(
            &rig,
            "POST",
            "/graphql",
            &[("authorization", format!("Bearer {}", issued.shown.expose()))],
            Some(op("Things", THINGS, json!({}))),
        )
        .await;
        assert_eq!(a.json["data"]["things"]["totalCount"], 3);
        // the reference was asked nothing, and nothing was forwarded
        assert_eq!(rig.upstream.count(), 0);
        // a revoked key is refused as the reference refuses a revoked key (case 67); an expired one as an expired token
        assert!(rig
            .auth
            .revoke_api_key(&revoke_api_key(&issued.stored, Timestamp(T0)))
            .await
            .unwrap());
        let a = send(
            &rig,
            "POST",
            "/graphql",
            &[("authorization", format!("Bearer {}", issued.shown.expose()))],
            Some(op("Things", THINGS, json!({}))),
        )
        .await;
        assert_eq!(
            a.json,
            json!({"errors": [{"message": "This API Key is revoked", "extensions": {"subCode": "FORBIDDEN_EXCEPTION", "userFriendlyMessage": {"id": "q5OVn+", "message": "You do not have permission to perform this action."}, "code": "FORBIDDEN"}}]})
        );
        let short = issue_api_key(
            &mut RngCoreAdapter(OsRng),
            WorkspaceId::new(WORKSPACE).unwrap(),
            RoleId::new("role-admin").unwrap(),
            "short",
            Some(Timestamp(T0 + 60_000)),
            Timestamp(T0),
        )
        .unwrap();
        rig.auth.insert_api_key(&short.stored).await.unwrap();
        let ok = send(
            &rig,
            "POST",
            "/graphql",
            &[("authorization", format!("Bearer {}", short.shown.expose()))],
            Some(op("Things", THINGS, json!({}))),
        )
        .await;
        assert!(ok.json["data"]["things"].is_object());
        rig.advance(61_000);
        let a = send(
            &rig,
            "POST",
            "/graphql",
            &[("authorization", format!("Bearer {}", short.shown.expose()))],
            Some(op("Things", THINGS, json!({}))),
        )
        .await;
        assert_eq!(a.message().as_deref(), Some("Token has expired."));
    });
}

// ---- lifetimes ------------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_lifetimes_are_the_observed_ones_an_access_token_expires_before_its_session_and_a_session_ends_at_its_expiry(
) {
    run(async {
        let rig = new_rig(Options::default()).await;
        let me = sign_in(&rig).await;
        let sessions = |cookie: String| {
            let headers = session_headers(&rig, &cookie);
            let rig = &rig;
            async move {
                send(
                    rig,
                    "POST",
                    "/metadata",
                    &headers,
                    Some(op("CurrentUserSessions", SESSIONS, json!({}))),
                )
                .await
            }
        };
        // 2 minutes later a request does not move lastActiveAt; 5 minutes 15 seconds later it does
        rig.advance(120_000);
        let a = sessions(me.cookie.clone()).await;
        assert_eq!(
            a.json["data"]["currentUserSessions"][0]["lastActiveAt"],
            "2026-11-20T06:28:41.000Z"
        );
        rig.advance(195_000);
        let a = sessions(me.cookie.clone()).await;
        assert_eq!(
            a.json["data"]["currentUserSessions"][0]["lastActiveAt"],
            "2026-11-20T06:33:56.000Z"
        );
        assert_eq!(
            a.json["data"]["currentUserSessions"][0]["expiresAt"], "2027-05-19T06:28:41.000Z",
            "expiresAt never moves"
        );
        // 31 minutes in: the access token is past its own expiry, the cookie is not
        rig.advance(31 * 60_000);
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &[("authorization", format!("Bearer {}", me.access))],
            Some(op("CurrentUserSessions", SESSIONS, json!({}))),
        )
        .await;
        assert_eq!(a.message().as_deref(), Some("Token has expired."));
        assert!(a.cookies().is_empty());
        assert!(sessions(me.cookie.clone()).await.json["data"]["currentUserSessions"].is_array());
        // 31 days of silence is an idle session; a session is gone at its absolute expiry in any case
        rig.advance(31 * 86_400_000);
        let a = sessions(me.cookie.clone()).await;
        assert_eq!(
            a.message().as_deref(),
            Some("Session is invalid or has expired.")
        );
        let fresh = sign_in(&rig).await;
        assert!(
            sessions(fresh.cookie.clone()).await.json["data"]["currentUserSessions"].is_array()
        );
        rig.advance(181 * 86_400_000);
        assert_eq!(
            sessions(fresh.cookie).await.message().as_deref(),
            Some("Session is invalid or has expired.")
        );
    });
}

// ---- the configuration ------------------------------------------------------------------------------------------------------------------------

#[test]
fn native_identity_needs_its_public_origins_and_reads_its_limits() {
    let from = |vars: &[(&str, &str)]| {
        let vars: Vec<(String, String)> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        IdentityConfig::from_lookup(move |name| {
            vars.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
        })
    };
    assert_eq!(from(&[]).unwrap(), None);
    assert_eq!(from(&[("ECK_CRM_NATIVE_IDENTITY", "off")]).unwrap(), None);
    // on, without origins: start-up fails and says why
    let err = from(&[("ECK_CRM_NATIVE_IDENTITY", "on")]).unwrap_err();
    assert!(
        format!("{err:#}").contains("ECK_CRM_PUBLIC_ORIGINS"),
        "{err:#}"
    );
    assert!(from(&[("ECK_CRM_NATIVE_IDENTITY", "yes")]).is_err());
    for bad in [
        "localhost",
        "ftp://x",
        "http://x/path",
        "http://u:p@x",
        "null",
        "http://x?q=1",
        "  ",
    ] {
        assert!(
            from(&[
                ("ECK_CRM_NATIVE_IDENTITY", "on"),
                ("ECK_CRM_PUBLIC_ORIGINS", bad)
            ])
            .is_err(),
            "{bad:?}"
        );
    }
    let c = from(&[
        ("ECK_CRM_NATIVE_IDENTITY", "on"),
        (
            "ECK_CRM_PUBLIC_ORIGINS",
            "HTTP://127.0.0.1:3460/, https://crm.example.com:443, http://127.0.0.1:3460",
        ),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(
        c.public_origins,
        ["http://127.0.0.1:3460", "https://crm.example.com"]
    );
    assert_eq!(
        (
            c.limits.max_per_account,
            c.limits.max_per_address,
            c.limits.window_ms
        ),
        (10, 50, 900_000)
    );
    assert_eq!(
        c.bridge_upstream, None,
        "an upstream that was not configured is no bridge"
    );
    let c = from(&[
        ("ECK_CRM_NATIVE_IDENTITY", "on"),
        ("ECK_CRM_PUBLIC_ORIGINS", "http://127.0.0.1:3460"),
        ("ECK_CRM_THROTTLE_PER_ACCOUNT", "3"),
        ("ECK_CRM_THROTTLE_PER_ADDRESS", "7"),
        ("ECK_CRM_THROTTLE_WINDOW_SECONDS", "60"),
        ("ECK_CRM_UPSTREAM", "http://127.0.0.1:3411"),
    ])
    .unwrap()
    .unwrap();
    assert_eq!(
        (
            c.limits.max_per_account,
            c.limits.max_per_address,
            c.limits.window_ms
        ),
        (3, 7, 60_000)
    );
    assert_eq!(c.bridge_upstream.as_deref(), Some("http://127.0.0.1:3411"));
    assert!(from(&[
        ("ECK_CRM_NATIVE_IDENTITY", "on"),
        ("ECK_CRM_PUBLIC_ORIGINS", "http://127.0.0.1:3460"),
        ("ECK_CRM_THROTTLE_PER_ACCOUNT", "0")
    ])
    .is_err());
}

const TRACK: &str = "mutation TrackAnalytics($type: AnalyticsType!, $event: String, $name: String, $properties: JSON) { trackAnalytics(type: $type, event: $event, name: $name, properties: $properties) { success } }";

#[test]
fn track_analytics_before_sign_in_is_a_public_operation_that_keeps_nothing_and_is_throttled_per_address(
) {
    run(async {
        let rig = new_rig(Options {
            limits: ThrottleLimits {
                window_ms: 900_000,
                max_per_account: 10,
                max_per_address: 3,
            },
            ..Options::default()
        })
        .await;
        let reads = || rig.counting.reads.load(Ordering::SeqCst);
        let applies = || rig.counting.applies.load(Ordering::SeqCst);
        let upstream_before = rig.upstream.count();
        let track = op(
            "TrackAnalytics",
            TRACK,
            json!({"type": "Page", "name": "Sign in", "properties": {"hostname": "x"}}),
        );
        let (r0, a0) = (reads(), applies());
        // no credential at all: answered, as the reference answers the sign-in page
        for _ in 0..3 {
            let a = send(
                &rig,
                "POST",
                "/metadata",
                &[("origin", rig.origin.clone())],
                Some(track.clone()),
            )
            .await;
            assert_eq!(
                a.json["data"]["trackAnalytics"],
                json!({"success": true}),
                "{}",
                a.text
            );
            assert!(a.json.get("errors").is_none(), "{}", a.text);
        }
        // nothing was read, nothing written, nothing sent to the reference
        assert_eq!((reads(), applies()), (r0, a0));
        assert_eq!(rig.upstream.count(), upstream_before);
        // the fourth from the same address is throttled, like a sign-in attempt
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &[("origin", rig.origin.clone())],
            Some(track.clone()),
        )
        .await;
        assert_eq!(
            a.json["errors"][0]["extensions"]["code"], "eck_throttled",
            "{}",
            a.text
        );
        assert!(a.headers.get("retry-after").is_some());
        // after the window the counter is gone
        rig.advance(901_000);
        let a = send(
            &rig,
            "POST",
            "/metadata",
            &[("origin", rig.origin.clone())],
            Some(track),
        )
        .await;
        assert_eq!(
            a.json["data"]["trackAnalytics"],
            json!({"success": true}),
            "{}",
            a.text
        );
    });
}

// ---- /rest (WP-081) ------------------------------------------------------------------------------------------------------

#[test]
fn rest_asks_for_the_credential_first_and_words_its_refusals_as_the_reference_does() {
    run(async {
        let rig = new_rig(Options {
            rest: true,
            ..Options::default()
        })
        .await;
        let reads = rig.counting.reads.load(Ordering::SeqCst);
        for route in ["/rest/things", "/rest/nothing", "/rest/metadata/objects"] {
            let a = send(&rig, "GET", route, &[], None).await;
            assert_eq!(
                (a.status, a.json),
                (
                    403,
                    json!({"statusCode": 403, "messages": ["Missing authentication token"], "error": "FORBIDDEN_EXCEPTION"})
                )
            );
            let bad = [("authorization", "Bearer abc".to_owned())];
            let a = send(&rig, "GET", route, &bad, None).await;
            assert_eq!(
                (a.status, a.json),
                (
                    401,
                    json!({"statusCode": 401, "messages": ["Token invalid."], "error": "UNAUTHENTICATED"})
                )
            );
        }
        assert_eq!(rig.counting.reads.load(Ordering::SeqCst), reads);
        let a = send(&rig, "GET", "/rest", &[], None).await;
        assert_eq!(a.status, 404);
        assert_eq!(a.json["message"], "Cannot GET /rest");
        assert_eq!(rig.upstream.count(), 0);
    });
}

#[test]
fn rest_reads_records_in_its_own_envelope_and_refuses_the_rest_by_name() {
    run(async {
        let rig = new_rig(Options {
            rest: true,
            writes: true,
            ..Options::default()
        })
        .await;
        let me = sign_in(&rig).await;
        let bearer = [("authorization", format!("Bearer {}", me.access))];
        let created = send(
            &rig,
            "POST",
            "/graphql",
            &bearer,
            Some(json!({"query": CREATE})),
        )
        .await;
        let id = created.json["data"]["createThing"]["id"].clone();
        let get = |route: String| {
            let (rig, bearer) = (&rig, &bearer);
            async move { send(rig, "GET", &route, bearer, None).await }
        };
        let a = get("/rest/things?fields=name,createdBy".into()).await;
        assert_eq!(a.status, 200, "{}", a.text);
        assert_eq!(a.headers["x-eck-served"], "native");
        assert_eq!(a.json["totalCount"], 1);
        let record = &a.json["data"]["things"][0];
        assert_eq!(record["id"], id);
        assert!(record.get("position").is_none());
        // the JSON parts have no names they do not hold
        assert_eq!(record["createdBy"]["name"], "Ann Apple");
        assert!(record["createdBy"]["context"]
            .as_object()
            .is_none_or(|c| c.is_empty()));
        let a = get(format!("/rest/things/{}", id.as_str().unwrap())).await;
        assert_eq!(a.json["data"]["thing"]["id"], id, "{}", a.text);

        let a = get("/rest/things?limit=0".into()).await;
        assert_eq!(a.json["data"]["things"], json!([]));
        assert_eq!(
            a.json["pageInfo"],
            json!({"startCursor": null, "endCursor": null, "hasNextPage": true, "hasPreviousPage": false})
        );

        for (route, status, error, message) in [
            (
                "/rest/thing",
                400,
                "BadRequestException",
                "object 'thing' not found. Did you mean 'things'?",
            ),
            (
                "/rest/things/abc",
                400,
                "BadRequestException",
                "'abc' is not a valid UUID",
            ),
            (
                "/rest/things?limit=x",
                400,
                "BadRequestException",
                "limit 'x' is invalid. Should be an integer",
            ),
            (
                "/rest/things?depth=2",
                400,
                "BadRequestException",
                "'depth=2' parameter invalid. Allowed values are 0, 1",
            ),
            (
                "/rest/things?fields=nope",
                400,
                "BadRequestException",
                "'fields' parameter invalid. Unknown or unreadable fields on 'thing': nope",
            ),
            (
                "/rest/things/20202020-0000-4000-8000-0000000000ff",
                404,
                "NotFoundException",
                "Record not found",
            ),
            (
                "/rest/things?starting_after=x",
                501,
                "NotImplementedException",
                "not served natively: the parameter `starting_after` (cursor pages)",
            ),
            (
                "/rest/things?view_id=x",
                501,
                "NotImplementedException",
                "not served natively: the parameter `view_id`",
            ),
            (
                "/rest/open-api/core",
                501,
                "NotImplementedException",
                "not served natively: the route `/rest/open-api`",
            ),
        ] {
            let a = get(route.into()).await;
            assert_eq!(a.status, status, "{route}: {}", a.text);
            assert_eq!(a.json["error"], error, "{route}");
            assert_eq!(a.json["messages"], json!([message]), "{route}");
            assert_eq!(
                a.json["code"] == "eck_unsupported",
                status == 501,
                "{route}"
            );
        }
        // a system field is no dimension, on both endpoints; when a record was made is one
        for name in ["locale", "position"] {
            let sentence = format!("Field \"{name}\" is not supported in groupBy");
            let a = get(format!(
                "/rest/things/groupBy?group_by=%5B%7B%22{name}%22%3Atrue%7D%5D"
            ))
            .await;
            assert_eq!(
                (a.status, a.json),
                (
                    400,
                    json!({"statusCode": 400, "error": "BadRequestException", "messages": [sentence]})
                )
            );
            let query =
                format!("{{ thingsGroupBy(groupBy: [{{{name}: true}}]) {{ totalCount }} }}");
            let a = send(
                &rig,
                "POST",
                "/graphql",
                &bearer,
                Some(json!({"query": query})),
            )
            .await;
            // the member of this rig speaks French
            assert_eq!(
                a.json,
                json!({"data": {"thingsGroupBy": null}, "errors": [{"message": sentence,
                    "extensions": {"subCode": "INVALID_QUERY_INPUT", "userFriendlyMessage": "Une erreur s'est produite.", "code": "BAD_USER_INPUT"}}]})
            );
        }
        let query = "{ thingsGroupBy(groupBy: [{createdAt: {granularity: MONTH, timeZone: \"UTC\"}}]) { totalCount } }";
        let a = send(
            &rig,
            "POST",
            "/graphql",
            &bearer,
            Some(json!({"query": query})),
        )
        .await;
        assert_eq!(
            a.json,
            json!({"data": {"thingsGroupBy": [{"totalCount": 1}]}})
        );
        let a = send(&rig, "GET", "/rest/?x=1", &[], None).await;
        assert_eq!(a.json["message"], "Cannot GET /rest/?x=1");
        // a write is refused by name and nothing is written
        let applies = rig.counting.applies.load(Ordering::SeqCst);
        for method in ["POST", "PATCH", "PUT", "DELETE"] {
            let a = send(
                &rig,
                method,
                "/rest/things",
                &bearer,
                Some(json!({"name": "x"})),
            )
            .await;
            assert_eq!(
                (a.status, &a.json["code"]),
                (501, &json!("eck_unsupported")),
                "{method}"
            );
        }
        assert_eq!(rig.counting.applies.load(Ordering::SeqCst), applies);
        assert_eq!(rig.upstream.count(), 0);
    });
}
