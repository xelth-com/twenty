//! The model of the workspace changes while a request runs (WP-087, step 5): a hook stops the request after it took its state, or after
//! its answer is made, and the test changes the model in the store. The change is made as `change_model` will be asked for it, its
//! records by hand: rewriting them in the same transaction comes with step 7d.

use crate::common;

use std::collections::BTreeSet;
use std::future::Future;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crm_auth::{
    set_password, Argon2Hasher, MembershipId, Password, Policy, RngCoreAdapter, StoredMembership,
    ThrottleLimits, Timestamp, UserId, WorkspaceId,
};
use crm_gateway::app::{self, Extras};
use crm_gateway::config::{Config, Unserved};
use crm_gateway::identity::{Identity, IdentityConfig};
use crm_gateway::native::{Native, UNSUPPORTED_CODE};
use crm_gateway::snapshot::Models;
use crm_gateway::state::{ReadStage, StateServing, MAX_ATTEMPTS};
use crm_state::norm::RootKey;
use crm_state::viewstate::{Held, StoredViewRow};
use crm_store::model::{ModelChange, ModelError, ModelExpected, ModelRow, StateRows};
use crm_store::{
    read_state, table_of, AuthStore, Change, CommitFault, EventKind, IdentityImport, ImportedUser,
    MembershipRecord, Options, RecordKey, ReplaceKind, StandaloneStore, StateChange, Store,
    WriteBatch,
};
use crm_views::{Kind, Row};
use rand_core::OsRng;
use serde_json::{json, Map, Value};
use tokio::net::TcpListener;
use tokio::sync::Notify;
use uuid::Uuid;

const WORKSPACE: &str = "20202020-1c25-4d02-bf25-6aeccf7ea419";
const APPLICATION: &str = "c2a8c66c-6085-41e3-a809-38b0d6dc515a";
const THING: &str = "10000000-0000-4000-8000-000000000003";
const MEMBER_OBJECT: &str = "10000000-0000-4000-8000-000000000004";
const MEMBER: &str = "20202020-0687-4c41-b707-ed1bfca972a7";
const VECTOR: &str = "20000000-0000-4000-8000-000000000099";
const SEARCHED: &str = "40000000-0000-4000-8000-000000000001";
const PASSWORD: &str = "correct horse battery staple";
const EMAIL: &str = "ann@example.test";
const AT: &str = "2026-12-25T10:00:00.000000Z";
const FIRST: &str = "01f76e15-6f6f-459b-afe4-7a8c82f56b81";
const SECOND: &str = "01f76e15-6f6f-459b-afe4-7a8c82f56b82";
const NOW: Timestamp = Timestamp(1_800_000_000_000);

fn run<F>(future: F)
where
    F: Future<Output = ()> + Send + 'static,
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
    let mut fields: Vec<Value> = [THING, MEMBER_OBJECT]
        .iter()
        .flat_map(|object| columns.iter().map(move |column| (object, column)))
        .enumerate()
        .map(|(n, (object, (name, kind, nullable, default)))| {
            json!({"id": format!("20000000-0000-4000-8000-{n:012}"),
                   "universalIdentifier": format!("30000000-0000-4000-8000-{n:012}"),
                   "name": name, "type": kind, "isNullable": nullable, "isUnique": false, "isActive": true, "isSystem": false,
                   "defaultValue": default, "options": null, "settings": null, "morphId": null, "objectMetadataId": object,
                   "relation": null, "morphRelations": null})
        })
        .collect();
    let mut vector = fields[7].clone();
    for (key, value) in [
        ("id", VECTOR),
        ("universalIdentifier", VECTOR),
        ("name", "searchVector"),
        ("type", "TS_VECTOR"),
    ] {
        vector[key] = value.into();
    }
    let name = fields[7]["id"].clone();
    fields.push(vector);
    let object = |id: &str, singular: &str, plural: &str| {
        json!({"id": id, "universalIdentifier": id, "nameSingular": singular, "namePlural": plural,
               "isActive": true, "isSystem": false, "isRemote": false, "applicationId": null})
    };
    let mut thing = object(THING, "thing", "things");
    thing["isSearchable"] = json!(true);
    thing["labelIdentifierFieldMetadataId"] = name.clone();
    thing["searchFieldMetadataList"] = json!([{"id": SEARCHED, "fieldMetadataId": name, "tsVectorFieldMetadataId": VECTOR, "position": 0}]);
    json!({
        "workspaceId": WORKSPACE,
        "objects": [thing, object(MEMBER_OBJECT, "workspaceMember", "workspaceMembers")],
        "fields": fields,
        "applications": [],
    })
}

fn item_of(record: &str) -> String {
    record.replace("01f76e15", "0b3f0f1a")
}

fn item(record: &str, position: usize) -> Value {
    let id = item_of(record);
    json!({
        "id": id, "universalIdentifier": id, "applicationId": APPLICATION, "type": "RECORD", "position": position,
        "targetRecordId": record, "targetObjectMetadataId": THING, "userWorkspaceId": null, "isActive": true,
        "createdAt": "2026-11-01T00:00:00.000Z", "updatedAt": "2026-11-01T00:00:00.000Z",
    })
}

/// The definitions, and a menu item for each of the two records.
async fn hold_state(store: &StandaloneStore) {
    let mut state = common::state_of(&definitions());
    let listed = RootKey {
        field: "navigationMenuItems".into(),
        args: "{}".into(),
    };
    state.roots.insert(listed, json!([]));
    for (ord, record) in [FIRST, SECOND].into_iter().enumerate() {
        let held = Held {
            ord: ord as _,
            row: Row::from_value(Kind::NavigationMenuItem, item(record, ord)).unwrap(),
            absent: BTreeSet::new(),
        };
        let key = (Kind::NavigationMenuItem, item_of(record));
        state.views.rows.insert(key, held);
    }
    state.views.next_ord = 2;
    state.views.custom_application_id = Some(APPLICATION.into());
    state.hashes = [("navigationMenuItem".to_owned(), "token".to_owned())].into();
    store
        .set_import_mark(&common::mark_of(&definitions()))
        .await
        .unwrap();
    store
        .replace_state(common::import_of(&state))
        .await
        .unwrap();
}

async fn hold_member(store: &StandaloneStore) {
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
            public_workspace: Map::new(),
            reference: "Twenty v2.74.0".into(),
            source: "http://127.0.0.1:3700".into(),
            at: AT.into(),
            at_ms: NOW,
        })
        .await
        .unwrap();
    let stored = store.user_by_id(&user).await.unwrap().unwrap();
    let change = set_password(
        &Argon2Hasher::new(),
        &mut RngCoreAdapter(OsRng),
        &stored,
        &Password::new(PASSWORD).unwrap(),
        NOW,
    )
    .unwrap();
    assert!(store.set_password(&change).await.unwrap());
}

fn key(object: &str, id: &str) -> RecordKey {
    RecordKey {
        workspace: WORKSPACE.parse().unwrap(),
        object: object.parse().unwrap(),
        id: id.parse().unwrap(),
    }
}

async fn hold_records(store: &StandaloneStore) {
    let thing = |id: &str, position: u32| {
        json!({"id": id, "name": "w", "position": position, "deletedAt": null,
               "createdAt": AT, "updatedAt": AT})
    };
    let member = json!({"id": MEMBER, "name": {"firstName": "Ann", "lastName": "Apple"}});
    let changes = [
        (THING, FIRST, thing(FIRST, 1)),
        (THING, SECOND, thing(SECOND, 2)),
        (MEMBER_OBJECT, MEMBER, member),
    ]
    .into_iter()
    .map(|(object, id, data)| Change::Create {
        key: key(object, id),
        data: data.as_object().unwrap().clone(),
    })
    .collect();
    let batch = WriteBatch::new(AT, json!({"source": "IMPORT"}), changes);
    store.apply(batch).await.unwrap();
}

struct Rig {
    gateway: SocketAddr,
    origin: String,
    client: reqwest::Client,
    token: String,
    store: Arc<StandaloneStore>,
    serving: Arc<StateServing>,
}

async fn rig() -> Rig {
    let store = Arc::new(
        StandaloneStore::in_memory(Options::default())
            .await
            .unwrap(),
    );
    hold_member(&store).await;
    hold_state(&store).await;
    hold_records(&store).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gateway = listener.local_addr().unwrap();
    let origin = format!("http://127.0.0.1:{}", gateway.port());
    let allowed = common::everything(&definitions(), vec!["LAYOUTS".into()]);
    let models = Models::OfState(common::serving(&["thing"]).fixed_for_tests(allowed));
    let mut native = Native::over(store.clone() as Arc<dyn Store>, models, Unserved::Refuse)
        .await
        .unwrap();
    native.ensure_objects().await.unwrap();
    native.enable_state();
    let identity = Identity::from_parts(
        store.clone() as Arc<dyn AuthStore>,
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
        Map::new(),
        None,
        Arc::new(move || NOW),
    );
    native.set_identity(Arc::new(identity.unwrap()));
    let nowhere = "http://127.0.0.1:9";
    native.enable_writes(nowhere).await.unwrap();
    let serving = native.state().clone();
    let extras = Extras {
        no_upstream: true,
        ..Extras::default()
    };
    let config = Config {
        listen: gateway,
        upstream: nowhere.into(),
        connect_timeout: Duration::from_millis(5000),
    };
    let router = app::router_full(&config, None, Some(Arc::new(native)), extras).unwrap();
    tokio::spawn(async move {
        let service = router.into_make_service_with_connect_info::<SocketAddr>();
        axum::serve(listener, service).await.unwrap();
    });
    let mut rig = Rig {
        gateway,
        origin,
        client: reqwest::Client::builder().no_proxy().build().unwrap(),
        token: String::new(),
        store,
        serving,
    };
    rig.sign_in().await;
    rig
}

impl Rig {
    async fn sign_in(&mut self) {
        let origin = &self.origin;
        let login = self
            .post("/metadata", &format!(
                "mutation {{ getLoginTokenFromCredentials(email: \"{EMAIL}\", password: \"{PASSWORD}\", origin: \"{origin}\") {{ loginToken {{ token }} }} }}"
            ))
            .await;
        let token = login["data"]["getLoginTokenFromCredentials"]["loginToken"]["token"]
            .as_str()
            .unwrap_or_else(|| panic!("no login token: {login}"));
        let signed_in = self
            .post("/metadata", &format!(
                "mutation {{ getAuthTokensFromLoginToken(loginToken: \"{token}\", origin: \"{origin}\") {{ tokens {{ accessOrWorkspaceAgnosticToken {{ token }} }} }} }}"
            ))
            .await;
        let tokens = &signed_in["data"]["getAuthTokensFromLoginToken"]["tokens"];
        self.token = tokens["accessOrWorkspaceAgnosticToken"]["token"]
            .as_str()
            .unwrap_or_else(|| panic!("no session: {signed_in}"))
            .to_owned();
    }

    async fn post(&self, endpoint: &str, query: &str) -> Value {
        self.post_with(endpoint, json!({ "query": query })).await
    }

    /// Moves an item of the menu, and asks for `selection` of it.
    async fn move_item(&self, record: &str, position: u32, selection: &str) -> Value {
        let query = format!(
            "mutation U($inputs: [UpdateOneNavigationMenuItemInput!]!) {{ updateManyNavigationMenuItems(inputs: $inputs) {{ {selection} }} }}"
        );
        let inputs = json!([{"id": item_of(record), "update": {"position": position}}]);
        let body = json!({"query": query, "variables": {"inputs": inputs}});
        self.post_with("/metadata", body).await
    }

    async fn post_with(&self, endpoint: &str, body: Value) -> Value {
        let mut request = self
            .client
            .post(format!("http://{}{endpoint}", self.gateway))
            .header("origin", &self.origin)
            .json(&body);
        if self.token.is_empty() {
            request = request.header("x-twenty-session-cookie", "1");
        } else {
            request = request.bearer_auth(&self.token);
        }
        request.send().await.unwrap().json().await.unwrap()
    }

    async fn ask(&self, query: &str) -> Value {
        self.post("/graphql", query).await
    }

    async fn rest(&self, path: &str) -> (u16, Value) {
        let request = self
            .client
            .get(format!("http://{}{path}", self.gateway))
            .bearer_auth(&self.token);
        let response = request.send().await.unwrap();
        (response.status().as_u16(), response.json().await.unwrap())
    }

    /// Does `what` with the store the first `times` requests stand at `stage`; counts how often one took its state.
    fn hook<F>(
        &self,
        stage: ReadStage,
        times: usize,
        what: impl Fn(Arc<StandaloneStore>, usize) -> F + Send + Sync + 'static,
    ) -> Arc<AtomicUsize>
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let taken = Arc::new(AtomicUsize::new(0));
        let (counted, store, met) = (taken.clone(), self.store.clone(), AtomicUsize::new(0));
        self.serving.set_read_hook(Some(Arc::new(move |now| {
            if now == ReadStage::Taken {
                counted.fetch_add(1, Ordering::SeqCst);
            }
            let n = if now == stage {
                met.fetch_add(1, Ordering::SeqCst)
            } else {
                times
            };
            let then = (n < times).then(|| what(store.clone(), n));
            Box::pin(async move {
                if let Some(then) = then {
                    then.await;
                }
            })
        })));
        taken
    }

    async fn things(&self) -> Vec<Map<String, Value>> {
        rows(&self.store)
            .await
            .into_iter()
            .map(|(_, d)| d)
            .collect()
    }

    async fn items(&self) -> Vec<String> {
        let (_, state) = read_state(self.store.as_ref()).await.unwrap();
        state.view_rows.into_iter().map(|r| r.id).collect()
    }

    /// The items in the menu once there are `n`.
    async fn items_once(&self, n: usize) -> Vec<String> {
        for _ in 0..200 {
            let items = self.items().await;
            if items.len() == n {
                return items;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("the menu holds {:?}, not {n}", self.items().await);
    }
}

async fn rows(store: &StandaloneStore) -> Vec<(u64, Map<String, Value>)> {
    let table = table_of(THING.parse::<Uuid>().unwrap());
    let found = store
        .read(
            "SELECT rev, data FROM type::table($t) ORDER BY data.position",
            Map::from_iter([("t".to_owned(), json!(table))]),
        )
        .await
        .unwrap();
    found[0]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            let data = row["data"].as_object().unwrap().clone();
            (row["rev"].as_u64().unwrap(), data)
        })
        .collect()
}

/// Gives the field `from` of things the name `to`, in the model and in the records.
async fn rename(store: &StandaloneStore, from: &str, to: &str) {
    // a write of the menu may come between
    while let Err(error) = rename_in_model(store, from, to).await {
        assert!(matches!(error, ModelError::Moved(_)), "{error}");
    }
    let changes = rows(store)
        .await
        .into_iter()
        .map(|(rev, mut data)| {
            let value = data.remove(from).unwrap_or(Value::Null);
            data.insert(to.into(), value);
            Change::Replace {
                key: key(THING, data["id"].as_str().unwrap()),
                data,
                expect: rev,
                kind: ReplaceKind::Updated,
            }
        })
        .collect();
    let batch = WriteBatch::new(AT, json!({}), changes);
    store.apply(batch).await.unwrap();
}

async fn rename_in_model(store: &StandaloneStore, from: &str, to: &str) -> Result<(), ModelError> {
    let (mark, state) = read_state(store).await.unwrap();
    let field = state.entities.iter().find_map(|(kind, id, text)| {
        let doc: Value = serde_json::from_str(text).unwrap();
        (kind == "Field" && doc["name"] == from && doc["objectMetadataId"] == THING)
            .then(|| (id.clone(), doc))
    });
    let (id, mut doc) = field.unwrap_or_else(|| panic!("no field {from}"));
    doc["name"] = to.into();
    let mut control = state.control;
    control.revision = mark.revision + 1;
    let change = ModelChange {
        id: Uuid::new_v4().to_string(),
        at: AT.into(),
        actor: json!({}),
        expect: ModelExpected {
            generation: mark.generation,
            revision: mark.revision,
            model_revision: mark.model_revision,
        },
        state: StateRows {
            put_entities: vec![("Field".into(), id, doc.to_string())],
            remove_entities: vec![],
            put_roots: vec![],
            remove_roots: vec![],
            put_rows: vec![],
            remove_rows: vec![],
            locales: vec![],
            hashes: state.hashes,
            control,
            view_rows: mark.view_rows,
        },
        model: Some(ModelRow::default()),
        tables: vec![],
        records: vec![],
    };
    store.change_model(change).await.map(|_| ())
}

/// Another process puts an item into the menu, or only counts the state up.
async fn change_menu(store: &StandaloneStore, record: Option<&str>) {
    let (mark, state) = read_state(store).await.unwrap();
    let mut control = state.control;
    control.revision += 1;
    let put_rows: Vec<StoredViewRow> = record
        .into_iter()
        .map(|record| StoredViewRow {
            kind: Kind::NavigationMenuItem.name().into(),
            id: item_of(record),
            ord: control.next_ord,
            text: item(record, 9).to_string(),
        })
        .collect();
    let added = put_rows.len() as u64;
    control.next_ord += added;
    let change = StateChange {
        id: Uuid::new_v4().to_string(),
        expect_generation: mark.generation,
        expect_revision: mark.revision,
        put_rows,
        remove_rows: vec![],
        remove_entities: vec![],
        hashes: state.hashes,
        control,
        view_rows: mark.view_rows + added,
        at: AT.into(),
    };
    store.write_state_change(change).await.unwrap();
}

async fn go_stale(store: Arc<StandaloneStore>, _: usize) {
    store.mark_state_stale(AT, "a mutation").await.unwrap();
}

/// `name` becomes `title`, and at the next change `name` again.
async fn turn(store: Arc<StandaloneStore>, n: usize) {
    match n % 2 {
        0 => rename(&store, "name", "title").await,
        _ => rename(&store, "title", "name").await,
    }
}

fn code(answer: &Value) -> &str {
    answer["errors"][0]["extensions"]["code"]
        .as_str()
        .unwrap_or_else(|| panic!("no code: {answer}"))
}

fn assert_stale(answer: &Value) {
    assert_eq!(code(answer), UNSUPPORTED_CODE, "{answer}");
    let message = answer["errors"][0]["message"].as_str().unwrap();
    assert!(message.contains("stale"), "{answer}");
}

const PLAIN_MENU: &str = "{ navigationMenuItems { id } }";
const MENU: &str = "{ navigationMenuItems { id targetRecordIdentifier { labelIdentifier } } }";

fn labels(answer: &Value) -> Vec<&str> {
    let items = answer["data"]["navigationMenuItems"].as_array();
    let items = items.unwrap_or_else(|| panic!("no menu: {answer}")).iter();
    items
        .map(|item| &item["targetRecordIdentifier"]["labelIdentifier"])
        .map(|label| {
            label
                .as_str()
                .unwrap_or_else(|| panic!("no label: {answer}"))
        })
        .collect()
}

/// The labels of the menu are read from the records: this read looks at the mark in the store, which no swap in memory tells of.
#[test]
fn a_menu_with_labels_is_never_of_two_states() {
    run(async {
        let rig = rig().await;
        assert_eq!(labels(&rig.post("/metadata", MENU).await), ["w", "w"]);

        // the records are renamed, the state in memory is not
        let taken = rig.hook(ReadStage::Taken, 1, turn);
        assert_eq!(labels(&rig.post("/metadata", MENU).await), ["w", "w"]);
        assert_eq!(taken.load(Ordering::SeqCst), 2);

        // a read of no record is of the state it took, whole
        let taken = rig.hook(ReadStage::Taken, 1, |store, _| turn(store, 1));
        let plain = rig.post("/metadata", PLAIN_MENU).await;
        assert_eq!(
            plain["data"]["navigationMenuItems"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(taken.load(Ordering::SeqCst), 1);

        rig.hook(ReadStage::Made, 1, go_stale);
        assert_stale(&rig.post("/metadata", MENU).await);
    });
}

/// A read that lost to the writes each time is made once more with those of this process held back, which hold back no other.
#[test]
fn the_last_making_of_a_menu_looks_at_the_store_as_well() {
    run(async {
        for stale in [false, true] {
            let rig = rig().await;
            let (store, turns) = (rig.store.clone(), AtomicUsize::new(0));
            rig.serving.set_read_hook(Some(Arc::new(move |now| {
                let store = store.clone();
                let n = match now {
                    ReadStage::Taken | ReadStage::HeldBack => turns.fetch_add(1, Ordering::SeqCst),
                    _ => 0,
                };
                Box::pin(async move {
                    match now {
                        ReadStage::HeldBack if stale => go_stale(store, n).await,
                        ReadStage::Taken | ReadStage::HeldBack => turn(store, n).await,
                        _ => {}
                    }
                })
            })));
            let answer = rig.post("/metadata", MENU).await;
            match stale {
                true => assert_stale(&answer),
                false => assert_eq!(code(&answer), "eck_model_moved", "{answer}"),
            }
        }
    });
}

/// An update that changes nothing makes no store call, and its answer shows labels all the same.
#[test]
fn a_menu_write_that_changes_nothing_is_answered_by_one_state() {
    run(async {
        let rig = rig().await;
        const LABEL: &str = "targetRecordIdentifier { labelIdentifier }";
        let expected = json!({"data": {"updateManyNavigationMenuItems": [{"targetRecordIdentifier": {"labelIdentifier": "w"}}]}});
        assert_eq!(rig.move_item(FIRST, 0, LABEL).await, expected);
        let taken = rig.hook(ReadStage::Taken, 1, turn);
        assert_eq!(rig.move_item(FIRST, 0, LABEL).await, expected);
        assert_eq!(taken.load(Ordering::SeqCst), 2);
        rig.hook(ReadStage::Taken, 1, go_stale);
        assert_stale(&rig.move_item(FIRST, 0, LABEL).await);
    });
}

/// What the client of a view write is told where the store did not make it.
#[test]
fn a_view_write_says_whether_it_was_written() {
    run(async {
        let rig = rig().await;
        let taken = rig.hook(ReadStage::Taken, usize::MAX, |store, _| async move {
            store.inject_commit_fault(CommitFault::Conflict);
        });
        let moved = rig.move_item(FIRST, 5, "position").await;
        assert_eq!(code(&moved), "eck_model_moved", "{moved}");
        assert_eq!(taken.load(Ordering::SeqCst), MAX_ATTEMPTS);

        rig.hook(ReadStage::Taken, 1, |store, _| async move {
            store.inject_commit_fault(CommitFault::AfterCommitRereadFails);
        });
        let unknown = rig.move_item(FIRST, 6, "position").await;
        assert_eq!(code(&unknown), "eck_store_error", "{unknown}");
        let message = unknown["errors"][0]["message"].as_str().unwrap();
        assert!(message.contains("do not repeat it"), "{unknown}");
        let menu = rig
            .post("/metadata", "{ navigationMenuItems { position } }")
            .await;
        let menu = menu["data"]["navigationMenuItems"].as_array().unwrap();
        assert!(
            menu.contains(&json!({"position": 6})),
            "it did land: {menu:?}"
        );
    });
}

#[test]
fn a_read_overtaken_by_a_renamed_field_is_answered_by_the_new_model() {
    run(async {
        let rig = rig().await;
        let taken = rig.hook(ReadStage::Taken, 1, turn);
        let answer = rig.ask("{ things { edges { node { title } } } }").await;
        assert_eq!(
            answer,
            json!({"data": {"things": {"edges": [{"node": {"title": "w"}}, {"node": {"title": "w"}}]}}})
        );
        assert_eq!(taken.load(Ordering::SeqCst), 2);

        // the name that is gone is refused, not answered with null
        let taken = rig.hook(ReadStage::Taken, 1, |store, _| turn(store, 1));
        let answer = rig.ask("{ things { edges { node { title } } } }").await;
        assert_eq!(code(&answer), UNSUPPORTED_CODE);
        assert_eq!(answer["data"], Value::Null);
        assert_eq!(taken.load(Ordering::SeqCst), 2);
    });
}

#[test]
fn a_rest_read_and_a_search_are_made_again_whole() {
    run(async {
        let rig = rig().await;
        let taken = rig.hook(ReadStage::Taken, 1, turn);
        let (status, answer) = rig.rest("/rest/things?depth=1").await;
        assert_eq!(status, 200, "{answer}");
        let thing = &answer["data"]["things"][0];
        assert_eq!(thing["title"], "w", "{answer}");
        assert!(thing.get("name").is_none());
        assert_eq!(taken.load(Ordering::SeqCst), 2);

        let taken = rig.hook(ReadStage::Taken, 1, |store, _| turn(store, 1));
        let answer = rig
            .ask("{ search(searchInput: \"w\", limit: 5) { edges { node { recordId label } } } }")
            .await;
        let edges = answer["data"]["search"]["edges"].as_array();
        let mut found: Vec<Value> = edges
            .unwrap_or_else(|| panic!("no search: {answer}"))
            .iter()
            .map(|edge| edge["node"].clone())
            .collect();
        found.sort_by_key(|node| node["recordId"].to_string());
        assert_eq!(
            found,
            [FIRST, SECOND].map(|id| json!({"recordId": id, "label": "w"}))
        );
        assert_eq!(taken.load(Ordering::SeqCst), 2);
    });
}

#[test]
fn a_write_overtaken_by_a_change_of_the_model_is_made_again_and_written_once() {
    run(async {
        let rig = rig().await;
        let taken = rig.hook(ReadStage::Taken, 1, turn);
        let many = "mutation { updateThings(filter: {title: {eq: \"w\"}}, data: {title: \"x\"}) { title } }";
        let answer = rig.ask(many).await;
        assert_eq!(
            answer,
            json!({"data": {"updateThings": [{"title": "x"}, {"title": "x"}]}})
        );
        assert_eq!(taken.load(Ordering::SeqCst), 2);
        assert!(rig.things().await.iter().all(|t| t["title"] == "x"));

        // this one the old model allows as well: the store refuses what was made from it
        let before = rig.store.events_after(0, 1000).await.unwrap().len();
        let taken = rig.hook(ReadStage::Taken, 1, |store, _| turn(store, 1));
        let one = format!(
            "mutation {{ updateThing(id: \"{FIRST}\", data: {{position: 7}}) {{ position }} }}"
        );
        let answer = rig.ask(&one).await;
        assert_eq!(answer, json!({"data": {"updateThing": {"position": 7}}}));
        assert_eq!(taken.load(Ordering::SeqCst), 2);
        let events = rig.store.events_after(0, 1000).await.unwrap();
        // two of the rename, one of the request
        assert_eq!(events.len(), before + 3);
        let written = rig.things().await;
        let written = written.iter().find(|t| t["id"] == FIRST).unwrap();
        assert_eq!(written["name"], "x");
        assert!(!written.contains_key("title"), "nothing of the old model");
    });
}

#[test]
fn a_write_under_a_state_that_went_stale_is_refused() {
    run(async {
        let rig = rig().await;
        let taken = rig.hook(ReadStage::Taken, 1, |store, _| async move {
            store.mark_state_stale(AT, "a mutation").await.unwrap();
        });
        let answer = rig
            .ask("mutation { createThing(data: {name: \"y\"}) { id } }")
            .await;
        assert_eq!(code(&answer), UNSUPPORTED_CODE);
        assert!(
            answer["errors"][0]["message"]
                .as_str()
                .unwrap()
                .contains("stale"),
            "{answer}"
        );
        assert_eq!(taken.load(Ordering::SeqCst), 2);
        assert_eq!(rig.things().await.len(), 2);
    });
}

#[test]
fn a_model_that_changes_every_time_is_refused_by_name() {
    run(async {
        let rig = rig().await;
        for query in [
            "{ things { totalCount } }",
            "mutation { createThing(data: {position: 9}) { id } }",
        ] {
            let taken = rig.hook(ReadStage::Taken, usize::MAX, turn);
            let answer = rig.ask(query).await;
            assert_eq!(code(&answer), "eck_model_moved", "{answer}");
            assert_eq!(answer["data"], Value::Null);
            assert_eq!(taken.load(Ordering::SeqCst), MAX_ATTEMPTS);
        }
        rig.hook(ReadStage::Taken, usize::MAX, turn);
        let (status, answer) = rig.rest("/rest/things").await;
        assert_eq!((status, &answer["code"]), (503, &json!("eck_model_moved")));
        assert_eq!(rig.things().await.len(), 2, "nothing was written");
    });
}

#[test]
fn a_write_that_is_done_is_never_made_again() {
    run(async {
        let rig = rig().await;
        let taken = rig.hook(ReadStage::Made, 1, turn);
        let answer = rig
            .ask("mutation { createThing(data: {name: \"y\"}) { id } }")
            .await;
        assert_eq!(code(&answer), "eck_written_answer_unread", "{answer}");
        assert_eq!(answer["data"], Value::Null);
        assert_eq!(taken.load(Ordering::SeqCst), 1);
        let things = rig.things().await;
        assert_eq!(things.iter().filter(|t| t["title"] == "y").count(), 1);
    });
}

/// The items of a deleted record go whether or not the delete could be answered, and only a change of the model builds one.
#[test]
fn the_items_of_a_deleted_record_go_while_the_model_changes() {
    run(async {
        let rig = rig().await;
        let delete = |id: &str| format!("mutation {{ deleteThing(id: \"{id}\") {{ id }} }}");
        rig.hook(ReadStage::Taken, 1, turn);
        let answer = rig.ask(&delete(FIRST)).await;
        assert_eq!(answer, json!({"data": {"deleteThing": {"id": FIRST}}}));
        let left = rig.items_once(1).await;
        assert_eq!(left, [SECOND.replace("01f76e15", "0b3f0f1a")]);
        assert_eq!(rig.serving.models_built(), 1);

        rig.hook(ReadStage::Made, 1, |store, _| turn(store, 1));
        let answer = rig.ask(&delete(SECOND)).await;
        assert_eq!(code(&answer), "eck_written_answer_unread", "{answer}");
        rig.items_once(0).await;
        let deleted = rig.store.events_after(0, 1000).await.unwrap();
        let deleted = deleted.iter().filter(|e| e.kind == EventKind::Deleted);
        assert_eq!(deleted.count(), 2);
        rig.serving.set_read_hook(None);
        rig.ask("{ things { totalCount } }").await;
        assert_eq!(rig.serving.models_built(), 2);

        // a newer state of the same model is read, and no model is made from it
        change_menu(&rig.store, Some(FIRST)).await;
        let menu = rig.post("/metadata", PLAIN_MENU).await;
        assert_eq!(
            menu,
            json!({"data": {"navigationMenuItems": [{"id": item_of(FIRST)}]}})
        );
        assert_eq!(rig.serving.models_built(), 2);
    });
}

/// Another process moved the state, one request loads it: an answer that is made already is given meanwhile.
#[test]
fn an_answer_in_hand_does_not_wait_for_a_state_being_loaded() {
    run(async {
        let rig = Arc::new(rig().await);
        let (loading, answered) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
        let (first, asked, told, waited) = (
            Arc::new(AtomicUsize::new(0)),
            rig.clone(),
            loading.clone(),
            answered.clone(),
        );
        rig.serving.set_read_hook(Some(Arc::new(move |stage| {
            let first = stage == ReadStage::Made && first.fetch_add(1, Ordering::SeqCst) == 0;
            let (rig, loading, answered) = (asked.clone(), told.clone(), waited.clone());
            Box::pin(async move {
                if first {
                    change_menu(&rig.store, None).await;
                    tokio::spawn(async move { rig.post("/metadata", PLAIN_MENU).await });
                    loading.notified().await;
                } else if stage == ReadStage::Loaded {
                    loading.notify_one();
                    answered.notified().await;
                }
            })
        })));
        let answer = rig.post("/metadata", PLAIN_MENU);
        let answer = tokio::time::timeout(Duration::from_secs(20), answer).await;
        answered.notify_one();
        rig.serving.set_read_hook(None);
        let answer = answer.expect("the answer waited for the state another request loads");
        assert_eq!(answer["errors"], Value::Null, "{answer}");
    });
}

/// The reference's job goes by the ids over the menu of the moment it runs.
#[test]
fn an_item_made_while_its_record_is_deleted_goes_as_well() {
    run(async {
        let rig = rig().await;
        const THIRD: &str = "01f76e15-6f6f-459b-afe4-7a8c82f56b83";
        let data = json!({"id": THIRD, "name": "w", "position": 3, "deletedAt": null, "createdAt": AT, "updatedAt": AT});
        let change = Change::Create {
            key: key(THING, THIRD),
            data: data.as_object().unwrap().clone(),
        };
        let batch = WriteBatch::new(AT, json!({}), vec![change]);
        rig.store.apply(batch).await.unwrap();
        rig.hook(ReadStage::Taken, 1, |store, _| async move {
            change_menu(&store, Some(THIRD)).await;
        });
        let delete = format!("mutation {{ deleteThing(id: \"{THIRD}\") {{ id }} }}");
        let answer = rig.ask(&delete).await;
        assert_eq!(answer, json!({"data": {"deleteThing": {"id": THIRD}}}));
        assert!(!rig.items_once(2).await.contains(&item_of(THIRD)));
    });
}
