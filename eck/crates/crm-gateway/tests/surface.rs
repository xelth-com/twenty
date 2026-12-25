//! The listing of `eck-crm surface` against the router (WP-085): a gateway set up as the product runs (native records, state,
//! identity, start-up and writes on, no reference server) is asked every root field of the released `/metadata` schema and
//! every field listed for the other two endpoints, and each answer is what the listing says.

use std::net::SocketAddr;
use std::sync::Arc;

use crm_auth::{
    set_password, Argon2Hasher, MembershipId, Password, Policy, RngCoreAdapter, StoredMembership,
    ThrottleLimits, Timestamp, UserId, WorkspaceId,
};
use crm_core::metadata::naming::{resolver_name, ResolverMethod};
use crm_core::metadata::workspace_from_api_json;
use crm_core::order::TextOrder;
use crm_gateway::app::{self, Extras};
use crm_gateway::config::{Config, NativeConfig, Unserved};
use crm_gateway::identity::{Identity, IdentityConfig};
use crm_gateway::native::{Native, SERVED_HEADER, UNSUPPORTED_CODE};
use crm_gateway::permissions::Permissions;
use crm_gateway::startup::{Startup, StartupConfig};
use crm_gateway::surface::{record_answer, root_fields, Answer, Class, Decisions, ENDPOINTS};
use crm_state::norm::Normaliser;
use crm_state::query::OpKind;
use crm_state::schema::{Kind, Schema, TypeRef};
use crm_store::{
    AuthStore, Change, IdentityImport, ImportedUser, MembershipRecord, Options, RecordKey,
    StandaloneStore, StateImport, Store, WriteBatch,
};
use rand_core::OsRng;
use serde_json::{json, Value};
use tokio::net::TcpListener;

const WORKSPACE: &str = "20202020-1c25-4d02-bf25-6aeccf7ea419";
const THING: &str = "10000000-0000-4000-8000-000000000003";
const MEMBER_OBJECT: &str = "10000000-0000-4000-8000-000000000004";
const MEMBER: &str = "20202020-0687-4c41-b707-ed1bfca972a7";
const PASSWORD: &str = "correct horse battery staple";
const EMAIL: &str = "ann@example.test";
const RELEASE: &str = env!("ECK_REFERENCE_VERSION");
const GENERIC: &str = "no reference server is configured";

fn read(rel: &str) -> String {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel);
    std::fs::read_to_string(path).unwrap()
}

fn metadata_schema() -> Schema {
    let text = read(&format!("contract/{RELEASE}/schema/metadata.json"));
    Schema::from_introspection(&serde_json::from_str(&text).unwrap()).unwrap()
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

fn definitions() -> Value {
    let actor = json!({"name": "''", "source": "'MANUAL'"});
    let columns = [
        ("id", "UUID", false, json!("uuid")),
        ("position", "POSITION", false, json!(0)),
        ("createdAt", "DATE_TIME", false, json!("now")),
        ("updatedAt", "DATE_TIME", false, json!("now")),
        ("deletedAt", "DATE_TIME", true, Value::Null),
        ("createdBy", "ACTOR", false, actor.clone()),
        ("updatedBy", "ACTOR", false, actor),
        ("name", "TEXT", true, Value::Null),
    ];
    let fields: Vec<Value> = [THING, MEMBER_OBJECT]
    .iter()
    .flat_map(|object| columns.iter().map(move |column| (object, column)))
    .enumerate()
    .map(|(n, (object, (name, kind, nullable, default)))| {
        json!({"id": format!("20000000-0000-4000-8000-{n:012}"), "universalIdentifier": format!("30000000-0000-4000-8000-{n:012}"),
               "name": name, "type": kind, "isNullable": nullable, "isUnique": false, "isActive": true, "isSystem": false,
               "defaultValue": default, "options": null, "settings": null, "morphId": null, "objectMetadataId": object,
               "relation": null, "morphRelations": null})
    })
    .collect();
    let object = |id: &str, singular: &str, plural: &str| {
        json!({"id": id, "universalIdentifier": id, "nameSingular": singular, "namePlural": plural,
               "isActive": true, "isSystem": false, "isRemote": false, "applicationId": null})
    };
    json!({
        "workspaceId": WORKSPACE,
        "objects": [object(THING, "thing", "things"), object(MEMBER_OBJECT, "workspaceMember", "workspaceMembers")],
        "fields": fields,
        "applications": [],
    })
}

/// One stored root: what the others' reader says without their rows is the state layer's own refusal.
fn state_import(root: &str) -> StateImport {
    let schema = metadata_schema();
    let mut n = Normaliser::new(&schema);
    let query = read(&format!(
        "contract/{RELEASE}/schema/full-selection/{root}.graphql"
    ));
    let answer: Value = serde_json::from_str(&read(&format!(
        "contract/{RELEASE}/non-record-state/{root}.key.json"
    )))
    .unwrap();
    n.ingest_response(&query, None, &Value::Null, &answer)
        .unwrap();
    let (mut state, _) = n.finish().unwrap();
    // without it every view mutation is refused before its name is looked at
    state.views.custom_application_id = Some(THING.into());
    StateImport::from_stored(
        state.to_stored(),
        format!("Twenty {RELEASE}"),
        "http://127.0.0.1:3411".into(),
        "2026-11-20T10:00:00.000000Z".into(),
        vec![],
    )
}

async fn seeded(now: Timestamp) -> Arc<StandaloneStore> {
    let store = Arc::new(
        StandaloneStore::in_memory(Options::default())
            .await
            .unwrap(),
    );
    let user = UserId::new("user-ann").unwrap();
    store
        .replace_identity(IdentityImport {
            workspace: WorkspaceId::new(WORKSPACE).unwrap(),
            users: vec![ImportedUser {
                id: user.clone(),
                email: EMAIL.into(),
            }],
            memberships: vec![MembershipRecord {
                membership: StoredMembership {
                    id: MembershipId::new(MEMBER).unwrap(),
                    user_id: user.clone(),
                    workspace_id: WorkspaceId::new(WORKSPACE).unwrap(),
                    deleted_at: None,
                },
                user_workspace_id: None,
                member_id: MEMBER.into(),
                role_id: None,
            }],
            roles: 1,
            public_workspace: serde_json::Map::new(),
            reference: format!("Twenty {RELEASE}"),
            source: "http://127.0.0.1:3411".into(),
            at: "2026-11-20T06:00:00.000000Z".into(),
            at_ms: now,
        })
        .await
        .unwrap();
    let stored = store.user_by_id(&user).await.unwrap().unwrap();
    let change = set_password(
        &Argon2Hasher::new(),
        &mut RngCoreAdapter(OsRng),
        &stored,
        &Password::new(PASSWORD).unwrap(),
        now,
    )
    .unwrap();
    assert!(store.set_password(&change).await.unwrap());
    store
        .replace_state(state_import("timelineActivityTypes"))
        .await
        .unwrap();
    let key = RecordKey {
        workspace: WORKSPACE.parse().unwrap(),
        object: MEMBER_OBJECT.parse().unwrap(),
        id: MEMBER.parse().unwrap(),
    };
    store
        .ensure_object(key.workspace, key.object)
        .await
        .unwrap();
    store
        .apply(WriteBatch {
            at: "2026-11-20T06:00:00.000000Z".into(),
            actor: json!({"source": "IMPORT"}),
            changes: vec![Change::Create {
                key,
                data: serde_json::Map::from_iter([(
                    "name".to_owned(),
                    json!({"firstName": "Ann", "lastName": "Apple"}),
                )]),
            }],
        })
        .await
        .unwrap();
    store
}

struct Rig {
    gateway: SocketAddr,
    origin: String,
    client: reqwest::Client,
    cookie: String,
    _dir: tempfile::TempDir,
}

struct Got {
    native: bool,
    status: u16,
    stream: bool,
    json: Value,
    cookies: Vec<String>,
}

impl Got {
    fn message(&self) -> &str {
        self.json["errors"][0]["message"].as_str().unwrap_or("")
    }

    fn code(&self) -> &str {
        self.json["errors"][0]["extensions"]["code"]
            .as_str()
            .unwrap_or("")
    }
}

impl Rig {
    async fn post(&self, endpoint: &str, query: &str) -> Got {
        let response = self
            .client
            .post(format!("http://{}{endpoint}", self.gateway))
            .header("origin", &self.origin)
            .header("x-twenty-session-cookie", "1")
            .header("cookie", format!("twenty-session={}", self.cookie))
            .json(&json!({ "query": query }))
            .send()
            .await
            .unwrap();
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_owned()
        };
        let stream = header("content-type").starts_with("text/event-stream");
        let native = header(SERVED_HEADER) == "native";
        let status = response.status().as_u16();
        let cookies = response
            .headers()
            .get_all("set-cookie")
            .iter()
            .map(|c| c.to_str().unwrap().to_owned())
            .collect();
        // an event stream has no end to wait for
        let json = if stream {
            Value::Null
        } else {
            serde_json::from_str(&response.text().await.unwrap()).unwrap_or(Value::Null)
        };
        Got {
            native,
            status,
            stream,
            json,
            cookies,
        }
    }
}

async fn rig() -> Rig {
    let now = Timestamp(1_800_000_000_000);
    let store = seeded(now).await;
    let dir = tempfile::tempdir().unwrap();
    let defs_path = dir.path().join("definitions.json");
    std::fs::write(&defs_path, definitions().to_string()).unwrap();
    let workspace = workspace_from_api_json(&definitions()).unwrap();
    let allowed = crm_perm::Computed {
        permission_flags: vec!["VIEWS".into()],
        objects: workspace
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
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gateway = listener.local_addr().unwrap();
    let origin = format!("http://127.0.0.1:{}", gateway.port());
    let mut native = Native::new(
        store.clone() as Arc<dyn Store>,
        workspace,
        &["thing".to_string()],
        Unserved::Refuse,
        TextOrder::Refuse,
    )
    .unwrap();
    native.ensure_objects().await.unwrap();
    native.enable_state().await.unwrap();
    native.set_identity(Arc::new(
        Identity::from_parts(
            store as Arc<dyn AuthStore>,
            IdentityConfig {
                public_origins: vec![origin.clone()],
                limits: ThrottleLimits {
                    window_ms: 900_000,
                    max_per_account: 100,
                    max_per_address: 100,
                },
                policy: Policy::OBSERVED,
                bridge_upstream: None,
            },
            WorkspaceId::new(WORKSPACE).unwrap(),
            serde_json::Map::new(),
            None,
            Arc::new(move || now),
        )
        .unwrap(),
    ));
    native.set_permissions(
        Permissions::new(&definitions())
            .unwrap()
            .fixed_for_tests(allowed),
    );
    let nowhere = "http://127.0.0.1:9";
    native
        .enable_writes(
            &NativeConfig {
                store: dir.path().join("store"),
                definitions: defs_path,
                objects: None,
                unserved: Unserved::Refuse,
                text_order: TextOrder::Refuse,
                writes: true,
            },
            nowhere,
        )
        .await
        .unwrap();
    let extras = Extras {
        startup: Some(Arc::new(Startup::new(StartupConfig::default()).unwrap())),
        no_upstream: true,
        ..Extras::default()
    };
    let config = Config {
        listen: gateway,
        upstream: nowhere.into(),
        connect_timeout: std::time::Duration::from_millis(5000),
    };
    let router = app::router_full(&config, None, Some(Arc::new(native)), extras).unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let mut rig = Rig {
        gateway,
        origin,
        client: reqwest::Client::builder().no_proxy().build().unwrap(),
        cookie: String::new(),
        _dir: dir,
    };
    let login = rig
        .post(
            "/metadata",
            &format!(
                "mutation {{ getLoginTokenFromCredentials(email: \"{EMAIL}\", password: \"{PASSWORD}\", origin: \"{}\") {{ loginToken {{ token }} }} }}",
                rig.origin
            ),
        )
        .await;
    let token = login.json["data"]["getLoginTokenFromCredentials"]["loginToken"]["token"]
        .as_str()
        .unwrap_or_else(|| panic!("no login token: {}", login.json));
    let signed_in = rig
        .post(
            "/metadata",
            &format!(
                "mutation {{ getAuthTokensFromLoginToken(loginToken: \"{token}\", origin: \"{}\") {{ tokens {{ refreshToken {{ token }} }} }} }}",
                rig.origin
            ),
        )
        .await;
    rig.cookie = signed_in
        .cookies
        .iter()
        .find_map(|c| c.strip_prefix("twenty-session="))
        .and_then(|c| c.split(';').next())
        .unwrap_or_else(|| panic!("no session: {}", signed_in.json))
        .to_owned();
    rig
}

/// The smallest value of an input type, as a GraphQL literal.
fn literal(schema: &Schema, ty: &TypeRef) -> String {
    match ty.nullable() {
        TypeRef::List(_) => "[]".into(),
        TypeRef::NonNull(inner) => literal(schema, inner),
        TypeRef::Named(name) => match (schema.kind(name), name.as_str()) {
            (Some(Kind::Enum), _) => schema.type_def(name).unwrap().enum_values[0].clone(),
            (Some(Kind::InputObject), _) => {
                let fields: Vec<String> = schema
                    .type_def(name)
                    .unwrap()
                    .input_fields
                    .iter()
                    .filter(|f| f.is_required())
                    .map(|f| format!("{}: {}", f.name, literal(schema, &f.ty)))
                    .collect();
                format!("{{{}}}", fields.join(", "))
            }
            (_, "Int" | "Float") => "1".into(),
            (_, "Boolean") => "true".into(),
            (_, "JSON" | "RawJSONScalar") => "{}".into(),
            (_, "DateTime") => "\"2026-01-01T00:00:00.000Z\"".into(),
            _ => "\"00000000-0000-4000-8000-000000000001\"".into(),
        },
    }
}

fn document(schema: &Schema, kind: &str, field: &str) -> String {
    let root = match kind {
        "mutation" => schema.mutation.as_deref().unwrap(),
        "subscription" => schema.subscription.as_deref().unwrap(),
        _ => schema.query.as_str(),
    };
    let def = schema.field(root, field).unwrap();
    let args: Vec<String> = def
        .args
        .iter()
        .filter(|a| a.is_required())
        .map(|a| format!("{}: {}", a.name, literal(schema, &a.ty)))
        .collect();
    let args = if args.is_empty() {
        String::new()
    } else {
        format!("({})", args.join(", "))
    };
    let leaf = schema.kind(def.ty.named()).is_none_or(Kind::is_leaf);
    let selection = if leaf { "" } else { " { __typename }" };
    format!("{kind} {{ {field}{args}{selection} }}")
}

fn op_kind(kind: &str) -> OpKind {
    match kind {
        "mutation" => OpKind::Mutation,
        "subscription" => OpKind::Subscription,
        _ => OpKind::Query,
    }
}

/// Whether what the router answered is what the listing says; the difference otherwise.
fn compare(endpoint: &str, kind: &str, field: &str, said: &Answer, got: &Got) -> Option<String> {
    let message = got.message();
    let ok = match said {
        Answer::Generic => Decisions::embedded()
            .field(endpoint, op_kind(kind), field)
            .is_some_and(|d| {
                got.status == 200
                    && got.code() == UNSUPPORTED_CODE
                    && message.contains(GENERIC)
                    && message.ends_with(&format!("; `{field}`: {}", d.text()))
            }),
        Answer::Refused { reason } => {
            got.code() == UNSUPPORTED_CODE
                && message.contains(reason.as_str())
                && !message.contains(GENERIC)
        }
        // served: answered, or refused for this rig's empty store or this document's shape, never as a whole
        Answer::Native { .. } | Answer::Partial { .. } => {
            got.native
                || got.stream
                || got.json.get("data").is_some_and(|d| !d.is_null())
                || (!message.is_empty()
                    && !message.contains(GENERIC)
                    && !message.contains(&format!("{field} is not served"))
                    && !message.contains("mutation-not-served"))
        }
    };
    (!ok).then(|| {
        format!(
            "{endpoint} {kind} {field}: listed as {said:?}, answered {} {}",
            got.status, got.json
        )
    })
}

#[test]
fn the_router_does_with_every_root_field_what_the_listing_says() {
    run(async {
        let rig = rig().await;
        let schema = metadata_schema();
        let mut all: Vec<_> = ENDPOINTS
            .into_iter()
            .flat_map(|e| root_fields(e).unwrap().into_iter().map(move |l| (e, l)))
            .collect();
        // it ends the session the others are asked in
        all.sort_by_key(|(_, l)| l.field == "signOut");
        assert!(all.len() > 500, "{} fields", all.len());
        let mut wrong = Vec::new();
        for (endpoint, l) in all {
            let query = if endpoint == "/metadata" {
                document(&schema, l.kind, &l.field)
            } else {
                format!("{} {{ {} {{ __typename }} }}", l.kind, l.field)
            };
            let got = rig.post(endpoint, &query).await;
            wrong.extend(compare(endpoint, l.kind, &l.field, &l.answer, &got));
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    });
}

#[test]
fn the_router_does_with_every_record_method_what_the_listing_says() {
    run(async {
        let rig = rig().await;
        for method in ResolverMethod::ALL {
            let name = resolver_name("thing", "things", &method).unwrap();
            let kind = if method.is_read() {
                "query"
            } else {
                "mutation"
            };
            let got = rig
                .post("/graphql", &format!("{kind} {{ {name} {{ __typename }} }}"))
                .await;
            let refused = got.message().contains(&format!("the {method:?} operation"));
            assert_eq!(
                refused,
                !record_answer(method).is_served(),
                "{name}: {}",
                got.json
            );
            assert!(!got.message().contains(GENERIC), "{name}: {}", got.json);
        }
    });
}

/// Every root field of the released record schema is an operation of one of the methods listed.
#[test]
fn the_record_schema_has_no_other_method() {
    let schema: Value =
        serde_json::from_str(&read(&format!("contract/{RELEASE}/schema/graphql.json"))).unwrap();
    let schema = Schema::from_introspection(&schema).unwrap();
    let names = |root: &str| -> Vec<String> {
        schema
            .type_def(root)
            .unwrap()
            .fields
            .iter()
            .map(|f| f.name.clone())
            .collect()
    };
    let mut fields = names(&schema.query);
    let singular_and_plural: Vec<(String, String)> = fields
        .iter()
        .filter_map(|f| f.strip_suffix("GroupBy"))
        .map(|plural| {
            // `people` and `person`: the object whose `update<Singular>` and `update<Plural>` answer the same type
            let update = schema.field(schema.mutation.as_deref().unwrap(), &updates(plural));
            let ty = update.unwrap().ty.named().to_owned();
            (lower_first(&ty), plural.to_owned())
        })
        .collect();
    fields.extend(names(schema.mutation.as_deref().unwrap()));
    let known: std::collections::BTreeSet<String> = singular_and_plural
        .iter()
        .flat_map(|(s, p)| {
            ResolverMethod::ALL
                .iter()
                .filter_map(move |m| resolver_name(s, p, m))
        })
        .collect();
    let other: Vec<&String> = fields.iter().filter(|f| !known.contains(*f)).collect();
    assert!(other.is_empty(), "{other:?}");
}

fn updates(plural: &str) -> String {
    resolver_name("x", plural, &ResolverMethod::UpdateMany).unwrap()
}

fn lower_first(name: &str) -> String {
    let mut c = name.chars();
    c.next()
        .map(|f| f.to_lowercase().chain(c).collect())
        .unwrap_or_default()
}

#[test]
fn every_operation_of_the_frontend_asks_only_for_listed_fields() {
    let text = read(&format!("contract/{RELEASE}/frontend/operations.json"));
    let operations: Value = serde_json::from_str(&text).unwrap();
    let mut listed = std::collections::BTreeSet::new();
    for endpoint in ENDPOINTS {
        for l in root_fields(endpoint).unwrap() {
            listed.insert((endpoint.to_owned(), l.kind.to_owned(), l.field));
        }
    }
    let operations = operations["operations"].as_array().unwrap();
    assert!(operations.len() > 400);
    for op in operations.iter().filter(|o| o["placeholder"] != true) {
        let text = |key: &str| op[key].as_str().unwrap().to_owned();
        for field in op["rootFields"].as_array().unwrap() {
            let key = (
                text("endpoint"),
                text("kind"),
                field.as_str().unwrap().to_owned(),
            );
            assert!(listed.contains(&key), "{}: {key:?}", text("name"));
        }
    }
}

#[test]
fn no_operation_of_the_frontend_asks_a_field_decided_as_not_sent() {
    let text = read(&format!("contract/{RELEASE}/frontend/operations.json"));
    let operations: Value = serde_json::from_str(&text).unwrap();
    let not_sent = |endpoint: &str, kind: &str, field: &str| {
        Decisions::embedded()
            .field(endpoint, op_kind(kind), field)
            .is_some_and(|d| d.class == Class::NotSent)
    };
    assert!(not_sent("/metadata", "mutation", "renewToken"));
    for op in operations["operations"].as_array().unwrap() {
        let text = |key: &str| op[key].as_str().unwrap();
        for field in op["rootFields"].as_array().unwrap() {
            let field = field.as_str().unwrap();
            assert!(
                !not_sent(text("endpoint"), text("kind"), field),
                "{} asks {field}, which is decided as never sent",
                text("name")
            );
        }
    }
}
