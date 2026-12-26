//! Writes of navigation menu items on `/metadata` (WP-075), through `StateServing::handle`: a state with one object and three items
//! (the workspace's, Alice's, Bob's), a store in memory, and a caller that answers the reads of records.
//!
//! * a write is stored, answered with the identifier the caller may see, read back in the list of whom it concerns, and announced: a
//!   favorite to its owner, an item of the workspace to everybody;
//! * a refusal of the rule and an identifier that cannot be told leave the store and the streams alone;
//! * a list with items of users in it is not answered when nobody is known to be asking;
//! * the items of a deleted record go with it.

use crate::common;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use axum::Error;
use bytes::Bytes;
use crm_gateway::config::Unserved;
use crm_gateway::state::{Callers, Current, StateServing, StateVerdict, ViewCaller, FRAME_DELAY};
use crm_gateway::stream::{response_with, Alive, Caps, Streams};
use crm_state::config::Config as StateConfig;
use crm_state::norm::State;
use crm_state::viewstate::Held;
use crm_store::{read_state_mark, Options, StandaloneStore, StateImport, Store};
use crm_views::{CallerKind, Kind, Row};
use futures_util::{Stream, StreamExt};
use serde_json::{json, Value};

const WS: &str = "20202020-1c25-4d02-bf25-6aeccf7ea419";
const APP: &str = "c2a8c66c-6085-41e3-a809-38b0d6dc515a";
const OBJ: &str = "2ab92952-e431-4607-ae85-0cee76f46de2";
const LABEL: &str = "0b3f0f1a-0000-4000-8000-000000000001";
const ALICE: &str = "20202020-1e7c-43d9-a5db-685b5069d816";
const BOB: &str = "20202020-3957-4908-9c36-2929a23f8353";
const PERSON: &str = "01f76e15-6f6f-459b-afe4-7a8c82f56b83";
const SHARED: &str = "0b3f0f1a-0000-4000-8000-000000000011";
const OF_ALICE: &str = "0b3f0f1a-0000-4000-8000-000000000012";
const OF_BOB: &str = "0b3f0f1a-0000-4000-8000-000000000013";
const NEW: &str = "0b3f0f1a-0000-4000-8000-000000000021";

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

fn item(id: &str, owner: Option<&str>, position: u32) -> Row {
    Row::from_value(
        Kind::NavigationMenuItem,
        json!({
            "id": id, "universalIdentifier": id, "applicationId": APP, "type": "RECORD", "position": position,
            "targetRecordId": PERSON, "targetObjectMetadataId": OBJ, "userWorkspaceId": owner, "isActive": true,
            "createdAt": "2026-11-01T00:00:00.000Z", "updatedAt": "2026-11-01T00:00:00.000Z",
        }),
    )
    .unwrap()
}

fn state() -> State {
    let row = |kind: &str, id: &str, doc: Value| (kind.to_owned(), id.to_owned(), doc.to_string());
    let mut state = State::from_rows(
        [
            row(
                "Object",
                OBJ,
                json!({"id": OBJ, "nameSingular": "person", "namePlural": "people",
                    "labelIdentifierFieldMetadataId": LABEL, "imageIdentifierFieldMetadataId": null}),
            ),
            row(
                "Field",
                LABEL,
                json!({"id": LABEL, "objectMetadataId": OBJ, "name": "name", "type": "FULL_NAME", "options": null}),
            ),
        ],
        [row("navigationMenuItems", "{}", json!([]))],
    )
    .unwrap();
    for (ord, row) in [
        item(SHARED, None, 0),
        item(OF_ALICE, Some(ALICE), 1),
        item(OF_BOB, Some(BOB), 2),
    ]
    .into_iter()
    .enumerate()
    {
        state.views.rows.insert(
            (Kind::NavigationMenuItem, row.id().to_owned()),
            Held {
                ord: ord as _,
                row,
                absent: BTreeSet::new(),
            },
        );
    }
    state.views.next_ord = 3;
    state.views.custom_application_id = Some(APP.into());
    state.hashes = [
        "agent",
        "navigationMenuItem",
        "objectMetadata",
        "pageLayout",
        "view",
        "workflow",
    ]
    .map(|c| (c.to_owned(), format!("token-{c}")))
    .into();
    state
}

struct Who {
    user: Option<&'static str>,
    reads_people: bool,
    records: Result<(), String>,
}

const PLAIN: Who = Who {
    user: Some(ALICE),
    reads_people: true,
    records: Ok(()),
};

#[async_trait]
impl Callers for Who {
    async fn view_caller(&self, _: &Current) -> Result<ViewCaller, String> {
        Ok(ViewCaller {
            kind: if self.user.is_some() {
                CallerKind::User
            } else {
                CallerKind::Key
            },
            user_workspace_id: self.user.map(str::to_owned),
            workspace_id: WS.into(),
            flags: ["LAYOUTS".to_owned()].into(),
            readable_objects: BTreeSet::new(),
        })
    }

    async fn records(&self, _: &Current, body: &Value, as_caller: bool) -> Result<Value, String> {
        self.records.clone()?;
        if as_caller && !self.reads_people {
            return Ok(json!({"data": null, "errors": [{
                "message": "Entity performing the request does not have permission",
                "extensions": {"code": "FORBIDDEN", "subCode": "PERMISSION_DENIED"}}]}));
        }
        assert_eq!(body["variables"]["filter"]["id"]["in"], json!([PERSON]));
        Ok(json!({"data": {"people": {"edges": [
            {"node": {"id": PERSON, "name": {"firstName": "Ada", "lastName": "Lovelace"}}}
        ]}}}))
    }
}

struct Rig {
    serving: Arc<StateServing>,
    store: Arc<StandaloneStore>,
    streams: Arc<Streams>,
}

async fn rig() -> Rig {
    let store = Arc::new(
        StandaloneStore::in_memory(Options::default())
            .await
            .unwrap(),
    );
    let reference = StateConfig::parse(include_str!("../../../../compat/workspace-state.json"))
        .unwrap()
        .reference;
    store
        .replace_state(StateImport::from_stored(
            state().to_stored(),
            reference,
            "http://127.0.0.1:3411".into(),
            "2026-11-20T10:00:00.000000Z".into(),
            vec![],
        ))
        .await
        .unwrap();
    let serving = Arc::new(
        StateServing::open(store.clone(), Unserved::Refuse, common::no_model())
            .await
            .unwrap(),
    );
    let streams = Streams::new(Caps {
        per_session: 4,
        total: 8,
        queries: 4,
        queued: 8,
    });
    serving.attach_streams(streams.clone());
    Rig {
        serving,
        store,
        streams,
    }
}

type Chunks = std::pin::Pin<Box<dyn Stream<Item = Result<Bytes, Error>> + Send>>;

impl Rig {
    async fn ask(&self, query: &str, variables: Value, who: Option<&dyn Callers>) -> StateVerdict {
        let body = json!({"query": query, "variables": variables}).to_string();
        self.serving.handle(body.as_bytes(), None, who).await
    }

    async fn listed(&self, who: &Who) -> Vec<(String, Value)> {
        let query = "{ navigationMenuItems { id targetRecordIdentifier { labelIdentifier } } }";
        let answer = match self.ask(query, json!({}), Some(who)).await {
            StateVerdict::Answer(answer) => answer,
            other => panic!("{other:?}"),
        };
        answer["data"]["navigationMenuItems"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| {
                (
                    i["id"].as_str().unwrap().to_owned(),
                    i["targetRecordIdentifier"]["labelIdentifier"].clone(),
                )
            })
            .collect()
    }

    async fn revision(&self) -> u64 {
        read_state_mark(self.store.as_ref())
            .await
            .unwrap()
            .unwrap()
            .revision
    }

    async fn stream(&self, id: &str, user: &str) -> Chunks {
        let guard = self
            .streams
            .open_as(id, user, WS, user, false, "en")
            .unwrap();
        let alive: Alive = Arc::new(|| Box::pin(async { true }));
        let hour = Duration::from_secs(3600);
        let mut chunks: Chunks = Box::pin(
            response_with(guard, hour, hour, alive)
                .into_body()
                .into_data_stream(),
        );
        for _ in 0..2 {
            chunks.next().await.unwrap().unwrap();
        }
        chunks
    }
}

/// The events of the next frame; none when no frame comes.
async fn events(chunks: &mut Chunks) -> Option<Value> {
    let wait = FRAME_DELAY + Duration::from_secs(3);
    let chunk = tokio::time::timeout(wait, chunks.next()).await.ok()??;
    let text = String::from_utf8(chunk.unwrap().to_vec()).unwrap();
    let data = text.strip_prefix("event: next\ndata: ").unwrap().trim();
    let frame: Value = serde_json::from_str(data).unwrap();
    Some(frame["data"]["onEventSubscription"]["metadataEvents"].clone())
}

fn reply(verdict: StateVerdict) -> Value {
    match verdict {
        StateVerdict::Reply { status: 200, body } => body,
        other => panic!("{other:?}"),
    }
}

const CREATE: &str = "mutation C($inputs: [CreateNavigationMenuItemInput!]!) { createManyNavigationMenuItems(inputs: $inputs) { id targetRecordIdentifier { labelIdentifier } } }";
const DELETE: &str =
    "mutation D($ids: [UUID!]!) { deleteManyNavigationMenuItems(ids: $ids) { id } }";

fn favorite() -> Value {
    json!({"inputs": [{"id": NEW, "type": "RECORD", "targetRecordId": PERSON, "targetObjectMetadataId": OBJ,
        "userWorkspaceId": ALICE, "position": 9}]})
}

fn ids(listed: &[(String, Value)]) -> Vec<&str> {
    listed.iter().map(|(id, _)| id.as_str()).collect()
}

#[test]
fn a_favorite_is_stored_answered_and_told_to_its_owner_only() {
    run(async {
        let rig = rig().await;
        let (mut alice, mut bob) = (rig.stream("s-a", ALICE).await, rig.stream("s-b", BOB).await);
        let before = rig.revision().await;
        let answer = reply(rig.ask(CREATE, favorite(), Some(&PLAIN)).await);
        assert_eq!(
            answer["data"]["createManyNavigationMenuItems"],
            json!([{"id": NEW, "targetRecordIdentifier": {"labelIdentifier": "Ada Lovelace"}}])
        );
        assert_eq!(rig.revision().await, before + 1);
        let told = events(&mut alice).await.unwrap();
        assert_eq!(told[0]["type"], "CREATED");
        assert_eq!(told[0]["recordId"], NEW);
        assert_eq!(
            told[0]["properties"]["after"]["targetRecordIdentifier"]["labelIdentifier"],
            "Ada Lovelace"
        );
        assert_eq!(events(&mut bob).await, None);
        assert_eq!(ids(&rig.listed(&PLAIN).await), [SHARED, OF_ALICE, NEW]);
        let bob = Who {
            user: Some(BOB),
            ..PLAIN
        };
        assert_eq!(ids(&rig.listed(&bob).await), [SHARED, OF_BOB]);
        let key = Who {
            user: None,
            ..PLAIN
        };
        assert_eq!(ids(&rig.listed(&key).await), [SHARED]);
        // and the store holds it: another gateway over it answers the same
        let again = Rig {
            serving: Arc::new(
                StateServing::open(rig.store.clone(), Unserved::Refuse, common::no_model())
                    .await
                    .unwrap(),
            ),
            store: rig.store.clone(),
            streams: rig.streams.clone(),
        };
        assert_eq!(again.listed(&PLAIN).await, rig.listed(&PLAIN).await);
    });
}

#[test]
fn an_item_of_the_workspace_is_told_to_everybody() {
    run(async {
        let rig = rig().await;
        let (mut alice, mut bob) = (rig.stream("s-a", ALICE).await, rig.stream("s-b", BOB).await);
        reply(
            rig.ask(DELETE, json!({"ids": [SHARED]}), Some(&PLAIN))
                .await,
        );
        for chunks in [&mut alice, &mut bob] {
            let told = events(chunks).await.unwrap();
            assert_eq!(
                (&told[0]["type"], &told[0]["recordId"]),
                (&json!("DELETED"), &json!(SHARED))
            );
        }
        assert_eq!(ids(&rig.listed(&PLAIN).await), [OF_ALICE]);
    });
}

#[test]
fn what_is_refused_leaves_the_store_and_the_streams_alone() {
    run(async {
        let rig = rig().await;
        let mut alice = rig.stream("s-a", ALICE).await;
        let before = rig.revision().await;
        // another user's favorite: refused as the reference refuses it
        let refused = reply(
            rig.ask(DELETE, json!({"ids": [OF_BOB]}), Some(&PLAIN))
                .await,
        );
        assert!(
            refused["errors"][0]["extensions"]["code"].is_string(),
            "{refused}"
        );
        // an identifier that cannot be told, and nobody asking: refused by name
        let unreadable = Who {
            records: Err("the picture is signed".into()),
            ..PLAIN
        };
        for (query, variables, who) in [
            (CREATE, favorite(), Some(&unreadable as &dyn Callers)),
            (CREATE, favorite(), None),
            ("{ navigationMenuItems { id } }", json!({}), None),
            (
                "{ navigationMenuItems { id targetRecordIdentifier { id } } }",
                json!({}),
                Some(&unreadable),
            ),
            (
                "mutation D($id: UUID!) { deleteNavigationMenuItem(id: $id) { id } }",
                json!({"id": SHARED}),
                Some(&PLAIN),
            ),
        ] {
            let verdict = rig.ask(query, variables, who).await;
            assert!(
                matches!(verdict, StateVerdict::Refused(_)),
                "{query}: {verdict:?}"
            );
        }
        assert_eq!(rig.revision().await, before);
        assert_eq!(events(&mut alice).await, None);
    });
}

#[test]
fn a_record_the_reader_may_not_read_has_no_identifier() {
    run(async {
        let rig = rig().await;
        let who = Who {
            reads_people: false,
            ..PLAIN
        };
        assert_eq!(
            rig.listed(&who).await,
            [
                (SHARED.to_owned(), Value::Null),
                (OF_ALICE.to_owned(), Value::Null)
            ]
        );
    });
}

#[test]
fn the_items_of_a_deleted_record_go_with_it() {
    run(async {
        let rig = rig().await;
        let mut bob = rig.stream("s-b", BOB).await;
        rig.serving
            .records_deleted(WS.to_owned(), [PERSON.to_owned()].into());
        let told = events(&mut bob).await.unwrap();
        let told: Vec<&str> = told
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["recordId"].as_str().unwrap())
            .collect();
        assert_eq!(
            told,
            [SHARED, OF_BOB],
            "of the others' favorites it hears nothing"
        );
        assert!(rig.listed(&PLAIN).await.is_empty());
    });
}
