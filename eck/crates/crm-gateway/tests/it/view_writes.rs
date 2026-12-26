//! View writes on `/metadata` (WP-064 stage 2b-2), through `StateServing::handle`: a store that counts what is written to it,
//! a state with one object, one TABLE view of it and the tokens a rename moves, and a caller that is told to the gateway as
//! `Callers`.
//!
//! * a write is committed (the store holds it, the next read answers it), the frames of it go to every stream of the workspace;
//! * a **refused or unsupported write makes no store call** (the counting store: `write_state_change`, `replace_state`,
//!   `mark_state_stale`, `apply` all zero), sends no frame, and is answered as the rule says;
//! * a document that mixes a view mutation with anything else is refused by name; with no caller (native identity off) too;
//! * "the state moved" (another writer got in between): the state is read again and the rule applied again; always moved: refused
//!   by name after the bounded number of attempts; a store fault: refused by name, the state in memory as it was, no frame.

use crate::common;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use crm_gateway::config::Unserved;
use crm_gateway::state::{
    Callers, Current, ReadHook, ReadStage, StateServing, StateVerdict, ViewCaller, FRAME_DELAY,
};
use crm_gateway::stream::{frame_text, Caps, Streams};
use crm_state::config::Config as StateConfig;
use crm_state::locale::{LocaleTexts, SeenTexts};
use crm_state::norm::State;
use crm_state::viewstate::Held;
use crm_store::{
    read_state, read_state_mark, Applied, Bindings, Event, IndexSpec, IndexState, Options,
    StandaloneStore, StateChange, StateChangeWritten, StateImport, StateWriteError, StateWritten,
    Store, StoreError, WriteBatch,
};
use crm_views::{CallerKind, Kind, Row};
use serde_json::{json, Value};
use uuid::Uuid;

const WS: &str = "20202020-1c25-4d02-bf25-6aeccf7ea419";
const APP: &str = "c2a8c66c-6085-41e3-a809-38b0d6dc515a";
const OBJ: &str = "2ab92952-e431-4607-ae85-0cee76f46de2";
const LABEL: &str = "0b3f0f1a-0000-4000-8000-000000000001";
const V1: &str = "33f6e1f1-22e8-49a7-a622-09e79e403907";
const MEMBER: &str = "20202020-3957-4908-9c36-2929a23f8353";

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

fn reference() -> String {
    StateConfig::parse(include_str!("../../../../compat/workspace-state.json"))
        .unwrap()
        .reference
}

/// One object with a name field, one TABLE view of it.
fn state() -> State {
    let object = json!({"id": OBJ, "labelIdentifierFieldMetadataId": LABEL}).to_string();
    let field =
        json!({"id": LABEL, "objectMetadataId": OBJ, "type": "TEXT", "options": null}).to_string();
    let mut st = State::from_rows(
        vec![
            ("Object".to_string(), OBJ.to_string(), object),
            ("Field".to_string(), LABEL.to_string(), field),
        ],
        vec![],
    )
    .unwrap();
    let view = json!({
        "anyFieldFilterValue": null, "applicationId": APP, "calendarEndFieldMetadataId": null,
        "calendarFieldMetadataId": null, "calendarLayout": null, "createdAt": "2026-11-01T00:00:00.000Z",
        "createdByUserWorkspaceId": null, "groupLoadLimit": 8, "icon": "IconTable", "id": V1,
        "isActive": true, "isCompact": false, "isSystemSideEffect": false, "kanbanAggregateOperation": null,
        "kanbanAggregateOperationFieldMetadataId": null, "kanbanColumnWidth": null, "key": null,
        "mainGroupByFieldMetadataId": null, "name": "All things", "objectMetadataId": OBJ,
        "openRecordIn": "SIDE_PANEL", "position": 1, "shouldDisplayGroupsAsTabs": false,
        "shouldHideEmptyGroups": false, "type": "TABLE", "universalIdentifier": "45ba8a0c-c4bc-426c-94f1-3df3ac193b81",
        "updatedAt": "2026-11-01T00:00:00.000Z", "isPrivate": false, "workspaceId": WS
    });
    st.views.rows.insert(
        (Kind::View, V1.to_string()),
        Held {
            ord: 0,
            row: Row::from_value(Kind::View, view).unwrap(),
            absent: BTreeSet::new(),
        },
    );
    st.views.next_ord = 1;
    st.views.custom_application_id = Some(APP.to_string());
    st.hashes = vec![
        ("view".into(), "token-view-0".into()),
        ("viewField".into(), "token-view-field-0".into()),
    ];
    // the other collections a `createView` moves (WP-064 stage 3, part D)
    for c in [
        "fieldMetadata",
        "navigationMenuItem",
        "objectMetadata",
        "viewFieldGroup",
        "viewFilter",
        "viewFilterGroup",
        "viewGroup",
        "viewSort",
    ] {
        st.hashes.push((c.into(), format!("token-{c}-0")));
    }
    st
}

/// A store that counts what is written to it, and can be told to misbehave.
struct Counting {
    inner: Arc<StandaloneStore>,
    writes: AtomicUsize,
    other_writes: AtomicUsize,
    /// What another writer does just before the write at hand reaches the store: each call takes one off the list.
    before: Mutex<Vec<StateChange>>,
    /// Every write reaching the store is a fault.
    fault: Mutex<bool>,
    /// Every write reaching the store finds the state moved (another writer got in: made up here).
    always_moved: Mutex<bool>,
    /// Every write reaching the store commits, and its outcome is reported unknown (WP-064 stage 3, part C).
    unknown: Mutex<bool>,
}

#[async_trait]
impl Store for Counting {
    async fn read(&self, q: &str, b: Bindings) -> Result<Vec<Value>, StoreError> {
        self.inner.read(q, b).await
    }
    async fn apply(&self, batch: WriteBatch) -> Result<Applied, StoreError> {
        self.other_writes.fetch_add(1, Ordering::SeqCst);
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
        self.other_writes.fetch_add(1, Ordering::SeqCst);
        self.inner.replace_state(i).await
    }
    async fn write_state_change(
        &self,
        change: StateChange,
    ) -> Result<StateChangeWritten, StateWriteError> {
        self.writes.fetch_add(1, Ordering::SeqCst);
        if *self.fault.lock().unwrap() {
            return Err(StateWriteError::Fault(StoreError::Unavailable(
                "the disk is full".into(),
            )));
        }
        if *self.always_moved.lock().unwrap() {
            return Err(StateWriteError::Moved("another writer".into()));
        }
        if *self.unknown.lock().unwrap() {
            self.inner.write_state_change(change).await?;
            return Err(StateWriteError::Unknown(
                "the commit reported an error and the mark cannot be read".into(),
            ));
        }
        let competitor = {
            let mut before = self.before.lock().unwrap();
            if before.is_empty() {
                None
            } else {
                Some(before.remove(0))
            }
        };
        if let Some(c) = competitor {
            self.inner.write_state_change(c).await.unwrap();
        }
        self.inner.write_state_change(change).await
    }
    async fn mark_state_stale(&self, at: &str, reason: &str) -> Result<(), StoreError> {
        self.other_writes.fetch_add(1, Ordering::SeqCst);
        self.inner.mark_state_stale(at, reason).await
    }
    fn origin(&self) -> &str {
        self.inner.origin()
    }
}

struct Who(Result<ViewCaller, String>);

#[async_trait]
impl Callers for Who {
    async fn view_caller(&self, _: &Current) -> Result<ViewCaller, String> {
        self.0.clone()
    }
}

fn caller(flags: &[&str]) -> Who {
    Who(Ok(ViewCaller {
        kind: CallerKind::User,
        user_workspace_id: Some(MEMBER.into()),
        workspace_id: WS.into(),
        flags: flags.iter().map(|f| f.to_string()).collect(),
        readable_objects: [OBJ.to_string()].into(),
    }))
}

struct Rig {
    serving: Arc<StateServing>,
    store: Arc<Counting>,
    streams: Arc<Streams>,
}

async fn rig() -> Rig {
    rig_of(state(), vec![]).await
}

async fn rig_of(state: State, locales: Vec<(String, String)>) -> Rig {
    let inner = Arc::new(
        StandaloneStore::in_memory(Options::default())
            .await
            .unwrap(),
    );
    inner
        .replace_state(
            StateImport::from_stored(
                state.to_stored(),
                reference(),
                "http://127.0.0.1:3411".into(),
                "2026-11-20T10:00:00.000000Z".into(),
                vec![],
            )
            .with_locales(locales),
        )
        .await
        .unwrap();
    let store = Arc::new(Counting {
        inner,
        writes: AtomicUsize::new(0),
        other_writes: AtomicUsize::new(0),
        before: Mutex::new(Vec::new()),
        fault: Mutex::new(false),
        always_moved: Mutex::new(false),
        unknown: Mutex::new(false),
    });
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

fn rename(name: &str) -> Vec<u8> {
    json!({
        "operationName": "UpdateView",
        "query": "mutation UpdateView($id: String!, $input: UpdateViewInput!) { updateView(id: $id, input: $input) { id name __typename } }",
        "variables": {"id": V1, "input": {"name": name}}
    })
    .to_string()
    .into_bytes()
}

async fn names(rig: &Rig) -> Value {
    names_in(rig, "en").await
}

async fn names_in(rig: &Rig, locale: &str) -> Value {
    let body = json!({"query": "query GetViews { getViews { id name } }"}).to_string();
    match rig
        .serving
        .handle(body.as_bytes(), Some(locale), None)
        .await
    {
        StateVerdict::Answer(v) => v["data"]["getViews"].clone(),
        other => panic!("{other:?}"),
    }
}

fn counted(rig: &Rig) -> (usize, usize) {
    (
        rig.store.writes.load(Ordering::SeqCst),
        rig.store.other_writes.load(Ordering::SeqCst),
    )
}

fn reply(v: StateVerdict) -> (u16, Value) {
    match v {
        StateVerdict::Reply { status, body } => (status, body),
        other => panic!("not a reply of the rule: {other:?}"),
    }
}

async fn chunk(
    body: &mut (impl futures_util::Stream<Item = Result<bytes::Bytes, axum::Error>> + Unpin),
) -> Option<String> {
    use futures_util::StreamExt;
    match tokio::time::timeout(Duration::from_secs(5), body.next()).await {
        Ok(Some(Ok(b))) => Some(String::from_utf8(b.to_vec()).unwrap()),
        _ => None,
    }
}

async fn silent(
    body: &mut (impl futures_util::Stream<Item = Result<bytes::Bytes, axum::Error>> + Unpin),
) -> bool {
    use futures_util::StreamExt;
    tokio::time::timeout(FRAME_DELAY + Duration::from_millis(150), body.next())
        .await
        .is_err()
}

fn open_stream(
    rig: &Rig,
    id: &str,
) -> impl futures_util::Stream<Item = Result<bytes::Bytes, axum::Error>> + Unpin {
    open_stream_in(rig, id, "en")
}

fn open_stream_in(
    rig: &Rig,
    id: &str,
    locale: &str,
) -> impl futures_util::Stream<Item = Result<bytes::Bytes, axum::Error>> + Unpin {
    let guard = rig.streams.open_in(id, "alice", WS, false, locale).unwrap();
    let alive: crm_gateway::stream::Alive = Arc::new(|| Box::pin(async { true }));
    let response = crm_gateway::stream::response_with(
        guard,
        Duration::from_secs(3600),
        Duration::from_secs(3600),
        alive,
    );
    Box::pin(response.into_body().into_data_stream())
}

#[test]
fn a_view_write_is_committed_answered_announced_and_read_back() {
    run(async {
        let rig = rig().await;
        let mut a = open_stream(&rig, "s-a");
        let mut b = open_stream(&rig, "s-b");
        for s in [&mut a, &mut b] {
            chunk(s).await.unwrap();
            chunk(s).await.unwrap();
        }
        let before = read_state_mark(rig.store.as_ref()).await.unwrap().unwrap();
        let who = caller(&["VIEWS"]);
        let (status, body) = reply(
            rig.serving
                .handle(&rename("Renamed"), None, Some(&who))
                .await,
        );
        assert_eq!(status, 200);
        assert_eq!(
            body,
            json!({"data": {"updateView": {"id": V1, "name": "Renamed", "__typename": "View"}}}),
            "answered through the request's selection, in its order"
        );
        assert_eq!(counted(&rig), (1, 0));
        // the store holds it: the revision is one more, the generation the same, the row has the name, the tokens moved
        let (mark, rows) = read_state(rig.store.as_ref()).await.unwrap();
        assert_eq!(mark.revision, before.revision + 1);
        assert_eq!(mark.generation, before.generation);
        assert!(rows.view_rows[0].text.contains("\"name\":\"Renamed\""));
        assert_ne!(
            rows.hashes[0].1, "token-view-0",
            "the view collection's hash moved"
        );
        assert_eq!(rows.hashes[1].1, "token-view-field-0", "the others did not");
        // the next read answers it, from the state in memory
        assert_eq!(names(&rig).await, json!([{"id": V1, "name": "Renamed"}]));
        // the frames went to every stream of the workspace, with the hash the state holds
        let token = rows.hashes[0].1.clone();
        for (s, id) in [(&mut a, "s-a"), (&mut b, "s-b")] {
            let frame = chunk(s).await.unwrap();
            let data = frame.strip_prefix("event: next\ndata: ").unwrap().trim();
            let v: Value = serde_json::from_str(data).unwrap();
            let events = &v["data"]["onEventSubscription"]["metadataEvents"];
            assert_eq!(v["data"]["onEventSubscription"]["eventStreamId"], id);
            assert_eq!(events.as_array().unwrap().len(), 1);
            assert_eq!(events[0]["type"], "UPDATED");
            assert_eq!(events[0]["metadataName"], "view");
            assert_eq!(events[0]["recordId"], V1);
            assert_eq!(events[0]["updatedCollectionHash"], token);
            assert_eq!(events[0]["properties"]["updatedFields"], json!(["name"]));
            assert_eq!(frame, frame_text(id, false, events));
        }
        // the engine's own events of the change are in the store
        let events = rig
            .store
            .read(
                "SELECT what, name FROM crm_state_event ORDER BY seq DESC LIMIT 2",
                Bindings::new(),
            )
            .await
            .unwrap();
        let names: BTreeSet<String> = events[0]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                format!(
                    "{}:{}",
                    r["what"].as_str().unwrap(),
                    r["name"].as_str().unwrap()
                )
            })
            .collect();
        assert_eq!(
            names,
            BTreeSet::from(["control:control".to_string(), format!("view_row:view/{V1}")])
        );
    });
}

/// `contract/v2.74.0/locales/writes.json`: a name the catalog knows is translated in every answer, the labels of the view's object are filled
/// in, and the frames of a member's stream carry the name translated and not filled in, its `diff` as written.
#[test]
fn a_name_is_answered_in_the_language_of_who_asks() {
    run(async {
        let mut state = state();
        let object = state
            .entities
            .iter_mut()
            .find(|(k, _)| k.type_name == "Object")
            .unwrap()
            .1;
        object.insert("labelPlural".into(), json!("companies"));
        object.insert("labelSingular".into(), json!("Company"));
        let seen = |plural: &str, singular: &str| -> SeenTexts {
            [(
                ("Object".to_string(), OBJ.to_string()),
                [("labelPlural", plural), ("labelSingular", singular)]
                    .map(|(f, t)| (f.to_string(), Some(t.to_string())))
                    .into(),
            )]
            .into()
        };
        let german = LocaleTexts::from_passes(
            "de-DE",
            &seen("companies", "Company"),
            &seen("unternehmen", "Unternehmen"),
        );
        let rig = rig_of(state, vec![("de-DE".into(), german.to_text())]).await;
        let mut english = open_stream_in(&rig, "s-en", "en");
        let mut speaking = open_stream_in(&rig, "s-de", "de-DE");
        // the gateway refuses a stream at its opening on this answer; one that was open before an import dropped its language is closed
        assert!(rig.serving.speaks("en").await.is_ok());
        assert!(rig.serving.speaks("de-DE").await.is_ok());
        assert!(rig
            .serving
            .speaks("fr-FR")
            .await
            .unwrap_err()
            .contains("fr-FR"));
        let mut unheld = open_stream_in(&rig, "s-fr", "fr-FR");
        for s in [&mut english, &mut speaking] {
            chunk(s).await.unwrap();
            chunk(s).await.unwrap();
        }
        chunk(&mut unheld).await.unwrap();
        chunk(&mut unheld).await.unwrap();
        let who = caller(&["VIEWS"]);
        for (typed, in_english, in_german, in_frames) in [
            ("Open", "Open", "Öffnen", "Öffnen"),
            ("open", "open", "open", "open"),
            (
                "All {objectLabelPlural}",
                "All Companies",
                "Alle Unternehmen",
                "Alle {objectLabelPlural}",
            ),
            (
                "{objectLabelSingular} list",
                "Company list",
                "Unternehmen list",
                "{objectLabelSingular} list",
            ),
            (
                "All Companies",
                "All Companies",
                "All Companies",
                "All Companies",
            ),
        ] {
            let (_, body) = reply(
                rig.serving
                    .handle(&rename(typed), Some("de-DE"), Some(&who))
                    .await,
            );
            assert_eq!(body["data"]["updateView"]["name"], in_german, "{typed}");
            assert_eq!(names(&rig).await[0]["name"], in_english, "{typed}");
            assert_eq!(names_in(&rig, "de-DE").await[0]["name"], in_german);
            for (s, name) in [(&mut english, typed), (&mut speaking, in_frames)] {
                let frame = chunk(s).await.unwrap();
                let data = frame.strip_prefix("event: next\ndata: ").unwrap().trim();
                let v: Value = serde_json::from_str(data).unwrap();
                let p = &v["data"]["onEventSubscription"]["metadataEvents"][0]["properties"];
                assert_eq!(p["after"]["name"], name, "{typed}");
                assert_eq!(p["diff"]["name"]["after"], typed);
            }
        }
        assert!(
            chunk(&mut unheld).await.is_none(),
            "a stream in a language the store does not hold is closed"
        );
        // the store keeps which views were named, so another process answers the same
        let again = StateServing::open(rig.store.clone(), Unserved::Refuse, common::no_model())
            .await
            .unwrap();
        let body = rename("Open");
        let _ = reply(rig.serving.handle(&body, Some("de-DE"), Some(&who)).await);
        let again = Rig {
            serving: Arc::new(again),
            store: rig.store.clone(),
            streams: rig.streams.clone(),
        };
        assert_eq!(names_in(&again, "de-DE").await[0]["name"], "Öffnen");

        // a refusal says the same in the caller's language; a language the store does not hold writes nothing
        let (_, body) = reply(
            rig.serving
                .handle(&rename(""), Some("de-DE"), Some(&who))
                .await,
        );
        assert_eq!(body["errors"][0]["message"], "name should not be empty");
        assert_eq!(
            body["errors"][0]["extensions"]["userFriendlyMessage"],
            "Ein Fehler ist aufgetreten."
        );
        let writes = counted(&rig);
        match rig
            .serving
            .handle(&rename("Done"), Some("fr-FR"), Some(&who))
            .await
        {
            StateVerdict::Refused(v) => assert!(
                v["errors"][0]["message"]
                    .as_str()
                    .unwrap()
                    .contains("fr-FR"),
                "{v}"
            ),
            other => panic!("{other:?}"),
        }
        assert_eq!(counted(&rig), writes);
    });
}

#[test]
fn a_refused_or_unsupported_write_makes_no_store_call_and_sends_no_frame() {
    run(async {
        let rig = rig().await;
        let mut a = open_stream(&rig, "s-a");
        chunk(&mut a).await.unwrap();
        chunk(&mut a).await.unwrap();
        let who = caller(&["VIEWS"]);
        let no_flag = caller(&[]);
        let no_one = Who(Err("the caller's role is not in the stored state".into()));

        // the rule's refusal in the reference's words: the caller has no VIEWS flag
        let (status, body) = reply(rig.serving.handle(&rename("x"), None, Some(&no_flag)).await);
        assert_eq!(status, 200);
        assert_eq!(body["data"], Value::Null);
        assert_eq!(body["errors"][0]["extensions"]["code"], "FORBIDDEN");
        assert_eq!(
            body["errors"][0]["message"],
            "You do not have permission to modify this view"
        );
        // HTTP 400 for what GraphQL itself rejects: a name that is not text
        let bad = json!({
            "query": "mutation UpdateView($id: String!, $input: UpdateViewInput!) { updateView(id: $id, input: $input) { id } }",
            "variables": {"id": V1, "input": {"name": 7}}
        })
        .to_string();
        let (status, body) = reply(rig.serving.handle(bad.as_bytes(), None, Some(&who)).await);
        assert_eq!(status, 400);
        assert!(body.get("data").is_none(), "{body}");
        // BAD_USER_INPUT: an empty name
        let (status, body) = reply(rig.serving.handle(&rename(""), None, Some(&who)).await);
        assert_eq!(status, 200);
        assert_eq!(body["errors"][0]["extensions"]["code"], "BAD_USER_INPUT");
        // a view that is not there
        let missing = json!({
            "query": "mutation UpdateView($id: String!, $input: UpdateViewInput!) { updateView(id: $id, input: $input) { id } }",
            "variables": {"id": "33f6e1f1-22e8-49a7-a622-000000000000", "input": {"name": "x"}}
        })
        .to_string();
        let (_, body) = reply(
            rig.serving
                .handle(missing.as_bytes(), None, Some(&who))
                .await,
        );
        assert_eq!(body["errors"][0]["extensions"]["code"], "NOT_FOUND");

        // refused by name: the rule's `unsupported` (a soft delete of a view)
        let unsupported = json!({
            "query": "mutation D($id: String!) { deleteView(id: $id) }",
            "variables": {"id": V1}
        })
        .to_string();
        let v = rig
            .serving
            .handle(unsupported.as_bytes(), None, Some(&who))
            .await;
        assert!(matches!(v, StateVerdict::Refused(_)), "{v:?}");
        // refused by name: a document that mixes a view mutation with anything else
        let mixed = json!({
            "query": "mutation M($id: String!, $input: UpdateViewInput!) { updateView(id: $id, input: $input) { id } trackAnalytics(type: PAGEVIEW, name: \"x\", properties: {}) { success } }",
            "variables": {"id": V1, "input": {"name": "x"}}
        })
        .to_string();
        match rig.serving.handle(mixed.as_bytes(), None, Some(&who)).await {
            StateVerdict::Refused(b) => assert!(
                b["errors"][0]["message"]
                    .as_str()
                    .unwrap()
                    .contains("mixes a view mutation"),
                "{b}"
            ),
            other => panic!("{other:?}"),
        }
        // refused by name: several view mutations in one document
        let two = json!({
            "query": "mutation M($id: String!, $input: UpdateViewInput!) { a: updateView(id: $id, input: $input) { id } updateView(id: $id, input: $input) { id } }",
            "variables": {"id": V1, "input": {"name": "x"}}
        })
        .to_string();
        assert!(matches!(
            rig.serving.handle(two.as_bytes(), None, Some(&who)).await,
            StateVerdict::Refused(_)
        ));
        // refused by name: with no caller (native identity off), and for a caller whose permissions cannot be told
        assert!(matches!(
            rig.serving.handle(&rename("x"), None, None).await,
            StateVerdict::Refused(_)
        ));
        assert!(matches!(
            rig.serving.handle(&rename("x"), None, Some(&no_one)).await,
            StateVerdict::Refused(_)
        ));
        // refused by name: a selection the answer cannot satisfy is refused before the store is written
        let odd = json!({
            "query": "mutation UpdateView($id: String!, $input: UpdateViewInput!) { updateView(id: $id, input: $input) { id isCustom } }",
            "variables": {"id": V1, "input": {"name": "x"}}
        })
        .to_string();
        assert!(matches!(
            rig.serving.handle(odd.as_bytes(), None, Some(&who)).await,
            StateVerdict::Refused(_)
        ));
        // an argument not passed as the variable of its name
        let literal = json!({
            "query": "mutation U($input: UpdateViewInput!) { updateView(id: \"33f6e1f1-22e8-49a7-a622-09e79e403907\", input: $input) { id } }",
            "variables": {"input": {"name": "x"}}
        })
        .to_string();
        assert!(matches!(
            rig.serving
                .handle(literal.as_bytes(), None, Some(&who))
                .await,
            StateVerdict::Refused(_)
        ));

        assert_eq!(
            counted(&rig),
            (0, 0),
            "not one store call: no write, no stale mark, nothing"
        );
        assert!(silent(&mut a).await, "nothing was announced");
        assert_eq!(names(&rig).await, json!([{"id": V1, "name": "All things"}]));
        assert_eq!(
            read_state_mark(rig.store.as_ref())
                .await
                .unwrap()
                .unwrap()
                .revision,
            0
        );
    });
}

/// WP-064 stage 3, part A: a view mutation inside a fragment at the root (named, inline, or beside another field) goes to the
/// native route even for a caller who may write views, and is refused there by name: no store call, no frame, nothing forwarded.
#[test]
fn a_view_mutation_in_a_root_fragment_is_refused_by_name_with_no_store_call() {
    run(async {
        let rig = rig().await;
        let mut a = open_stream(&rig, "s-a");
        chunk(&mut a).await.unwrap();
        chunk(&mut a).await.unwrap();
        let who = caller(&["VIEWS"]);
        let field = "updateView(id: $id, input: $input) { id name }";
        for query in [
            format!("mutation UpdateView($id: String!, $input: UpdateViewInput!) {{ ...F }} fragment F on Mutation {{ {field} }}"),
            format!("mutation UpdateView($id: String!, $input: UpdateViewInput!) {{ ... on Mutation {{ {field} }} }}"),
            format!("mutation UpdateView($id: String!, $input: UpdateViewInput!) {{ ... {{ {field} }} }}"),
        ] {
            let body = json!({"query": query, "variables": {"id": V1, "input": {"name": "Through a fragment"}}})
                .to_string();
            match rig.serving.handle(body.as_bytes(), None, Some(&who)).await {
                StateVerdict::Refused(b) => assert!(
                    b["errors"][0]["message"]
                        .as_str()
                        .unwrap()
                        .contains("fragment"),
                    "{query}: {b}"
                ),
                other => panic!("{query}: {other:?}"),
            }
        }
        assert_eq!(counted(&rig), (0, 0), "not one store call");
        assert!(silent(&mut a).await, "nothing was announced");
        assert_eq!(names(&rig).await, json!([{"id": V1, "name": "All things"}]));
    });
}

/// WP-064 stage 3, part B: only the document the recordings show is served. A document that leaves an argument unbound, declares
/// a variable of another type, declares one more, passes an unknown argument, carries a directive or a default, holds a second
/// operation or a fragment it does not use is refused by name - for a caller who may write views, with no store call and no
/// frame. The rule receives the bound arguments, never the variable map.
#[test]
fn only_the_observed_document_is_served() {
    run(async {
        let rig = rig().await;
        let mut a = open_stream(&rig, "s-a");
        chunk(&mut a).await.unwrap();
        chunk(&mut a).await.unwrap();
        let who = caller(&["VIEWS"]);
        let head = "mutation UpdateView($id: String!, $input: UpdateViewInput!)";
        let call = "updateView(id: $id, input: $input) { id name }";
        let cases: Vec<(&str, String)> = vec![
            (
                "an argument left unbound (the variable is supplied)",
                format!("{head} {{ updateView(id: $id) {{ id name }} }}"),
            ),
            (
                "a variable of another type",
                format!("mutation UpdateView($id: ID!, $input: UpdateViewInput!) {{ {call} }}"),
            ),
            (
                "a nullable variable where the recordings declare a required one",
                format!("mutation UpdateView($id: String, $input: UpdateViewInput!) {{ {call} }}"),
            ),
            (
                "one variable more",
                format!("mutation UpdateView($id: String!, $input: UpdateViewInput!, $x: String) {{ {call} }}"),
            ),
            (
                "the variables in another order",
                format!("mutation UpdateView($input: UpdateViewInput!, $id: String!) {{ {call} }}"),
            ),
            (
                "an unknown argument",
                "mutation UpdateView($id: String!, $input: UpdateViewInput!, $extra: String!) { updateView(id: $id, input: $input, extra: $extra) { id name } }".to_string(),
            ),
            (
                "a directive on the operation",
                format!("{head} @deprecated {{ {call} }}"),
            ),
            (
                "a directive on the root field",
                format!("{head} {{ updateView(id: $id, input: $input) @include(if: true) {{ id name }} }}"),
            ),
            (
                "a default on a variable",
                format!("mutation UpdateView($id: String! = \"{V1}\", $input: UpdateViewInput!) {{ {call} }}"),
            ),
            (
                "an alias on the root field",
                format!("{head} {{ renamed: {call} }}"),
            ),
            (
                "a second operation in the document",
                format!("{head} {{ {call} }} query Other {{ getViews {{ id }} }}"),
            ),
            (
                "a fragment the operation does not use",
                format!("{head} {{ {call} }} fragment Unused on View {{ id }}"),
            ),
            (
                "an argument bound to a variable of another name",
                "mutation UpdateView($id: String!, $input: UpdateViewInput!) { updateView(id: $id, input: $id) { id name } }".to_string(),
            ),
        ];
        for (what, query) in &cases {
            let body = json!({
                "operationName": "UpdateView",
                "query": query,
                "variables": {"id": V1, "input": {"name": "Not observed"}, "x": "x", "extra": "x"}
            })
            .to_string();
            match rig.serving.handle(body.as_bytes(), None, Some(&who)).await {
                StateVerdict::Refused(b) => assert_eq!(
                    b["errors"][0]["extensions"]["code"], "eck_unsupported",
                    "{what}: {b}"
                ),
                other => panic!("{what}: served or answered: {other:?}"),
            }
        }
        assert_eq!(counted(&rig), (0, 0), "not one store call");
        assert!(silent(&mut a).await, "nothing was announced");
        assert_eq!(names(&rig).await, json!([{"id": V1, "name": "All things"}]));
        // the observed document, with a fragment it uses, is still served
        let body = json!({
            "operationName": "UpdateView",
            "query": format!("{head} {{ updateView(id: $id, input: $input) {{ ...V }} }} fragment V on View {{ id name }}"),
            "variables": {"id": V1, "input": {"name": "Observed"}, "unused": 1}
        })
        .to_string();
        let (status, body) = reply(rig.serving.handle(body.as_bytes(), None, Some(&who)).await);
        assert_eq!(status, 200);
        assert_eq!(
            body,
            json!({"data": {"updateView": {"id": V1, "name": "Observed"}}})
        );
        assert_eq!(counted(&rig), (1, 0));
    });
}

#[test]
fn an_update_that_changes_nothing_is_answered_and_writes_nothing() {
    run(async {
        let rig = rig().await;
        let who = caller(&["VIEWS"]);
        let (status, body) = reply(
            rig.serving
                .handle(&rename("All things"), None, Some(&who))
                .await,
        );
        assert_eq!(status, 200);
        assert_eq!(body["data"]["updateView"]["name"], "All things");
        assert_eq!(
            counted(&rig),
            (0, 0),
            "no row, no event, no hash, no store call"
        );
    });
}

#[test]
fn when_the_state_moved_it_is_read_again_and_the_rule_applied_again() {
    run(async {
        let rig = rig().await;
        // another writer gets in just before ours reaches the store: it renames the view too and moves the revision
        let stored = state().to_stored();
        let mut row = stored.view_rows[0].clone();
        row.text = row.text.replace("All things", "Another writer");
        row.ord = stored.control.next_ord;
        let mut control = stored.control.clone();
        control.revision = 1;
        control.next_ord += 1;
        let generation = read_state_mark(rig.store.as_ref())
            .await
            .unwrap()
            .unwrap()
            .generation;
        rig.store.before.lock().unwrap().push(StateChange {
            id: "another-writer".into(),
            expect_generation: generation,
            expect_revision: 0,
            put_rows: vec![row],
            remove_rows: vec![],
            remove_entities: vec![],
            hashes: vec![
                ("view".into(), "token-view-other".into()),
                ("viewField".into(), "token-view-field-0".into()),
            ],
            control,
            view_rows: 1,
            at: "2026-11-22T11:00:00.000000Z".into(),
        });
        let who = caller(&["VIEWS"]);
        let (status, body) = reply(rig.serving.handle(&rename("Ours"), None, Some(&who)).await);
        assert_eq!(status, 200);
        assert_eq!(body["data"]["updateView"]["name"], "Ours");
        assert_eq!(
            rig.serving.models_built(),
            0,
            "a write of views is no new model"
        );
        // the first try found the mark moved, the second landed on top of the other writer's state
        assert_eq!(counted(&rig).0, 2);
        let (mark, _) = read_state(rig.store.as_ref()).await.unwrap();
        assert_eq!(mark.revision, 2);
        assert_eq!(names(&rig).await, json!([{"id": V1, "name": "Ours"}]));

        // a state that always moves is refused by name after a bounded number of tries, and changes nothing
        let rig = self::rig().await;
        *rig.store.always_moved.lock().unwrap() = true;
        let mut a = open_stream(&rig, "s-a");
        chunk(&mut a).await.unwrap();
        chunk(&mut a).await.unwrap();
        match rig.serving.handle(&rename("Never"), None, Some(&who)).await {
            StateVerdict::Refused(b) => {
                assert!(
                    b["errors"][0]["message"]
                        .as_str()
                        .unwrap()
                        .contains("moved"),
                    "{b}"
                )
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(counted(&rig).0, crm_gateway::state::MAX_ATTEMPTS);
        assert_eq!(names(&rig).await, json!([{"id": V1, "name": "All things"}]));
        assert!(silent(&mut a).await);
    });
}

#[test]
fn a_store_fault_is_refused_by_name_leaves_the_state_as_it_was_and_sends_no_frame() {
    run(async {
        let rig = rig().await;
        *rig.store.fault.lock().unwrap() = true;
        let mut a = open_stream(&rig, "s-a");
        chunk(&mut a).await.unwrap();
        chunk(&mut a).await.unwrap();
        let who = caller(&["VIEWS"]);
        match rig.serving.handle(&rename("Lost"), None, Some(&who)).await {
            StateVerdict::Refused(b) => assert!(
                b["errors"][0]["message"]
                    .as_str()
                    .unwrap()
                    .contains("disk is full"),
                "{b}"
            ),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            counted(&rig).0,
            1,
            "a fault is not retried as if the state had moved"
        );
        assert_eq!(names(&rig).await, json!([{"id": V1, "name": "All things"}]));
        assert!(silent(&mut a).await);
        // the fault gone, the same write lands
        *rig.store.fault.lock().unwrap() = false;
        let (status, _) = reply(rig.serving.handle(&rename("Found"), None, Some(&who)).await);
        assert_eq!(status, 200);
        assert_eq!(names(&rig).await, json!([{"id": V1, "name": "Found"}]));
    });
}

/// WP-064 stage 3, part C: a write whose outcome the store reports unknown is refused by name, the state in memory is dropped
/// (the next read loads what the store holds - here the write did land) and every stream of the workspace is closed.
#[test]
fn a_write_whose_outcome_is_unknown_drops_the_state_and_closes_the_streams() {
    run(async {
        let rig = rig().await;
        *rig.store.unknown.lock().unwrap() = true;
        let mut a = open_stream(&rig, "s-a");
        chunk(&mut a).await.unwrap();
        chunk(&mut a).await.unwrap();
        let who = caller(&["VIEWS"]);
        match rig.serving.handle(&rename("Maybe"), None, Some(&who)).await {
            StateVerdict::Refused(b) => {
                let error = &b["errors"][0];
                assert_eq!(error["extensions"]["code"], "eck_store_error", "{b}");
                let message = error["message"].as_str().unwrap();
                assert!(message.contains("do not repeat it"), "{b}");
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(
            rig.streams.open_count(),
            0,
            "the workspace's streams are closed"
        );
        use futures_util::StreamExt;
        assert!(
            matches!(
                tokio::time::timeout(Duration::from_secs(5), a.next()).await,
                Ok(None)
            ),
            "the stream ended, with no frame of the write"
        );
        // the state in memory was dropped: the next read is what the store holds
        assert_eq!(names(&rig).await, json!([{"id": V1, "name": "Maybe"}]));
    });
}

#[test]
fn a_stale_state_and_a_foreign_import_are_met() {
    run(async {
        let rig = rig().await;
        let who = caller(&["VIEWS"]);
        // an import in between moves the generation: the next write reads the state again (the same revision number)
        let imported = {
            let mut st = state();
            st.views.rows.values_mut().for_each(|h| {
                if let Row::View(v) = &mut h.row {
                    v.name = "Imported".into();
                }
            });
            st
        };
        rig.store
            .inner
            .replace_state(StateImport::from_stored(
                imported.to_stored(),
                reference(),
                "http://127.0.0.1:3411".into(),
                "2026-11-22T10:00:00.000000Z".into(),
                vec![],
            ))
            .await
            .unwrap();
        assert_eq!(names(&rig).await, json!([{"id": V1, "name": "Imported"}]));
        let (status, _) = reply(
            rig.serving
                .handle(&rename("After import"), None, Some(&who))
                .await,
        );
        assert_eq!(status, 200);
        assert_eq!(
            names(&rig).await,
            json!([{"id": V1, "name": "After import"}])
        );

        // a state marked stale is not written to
        rig.store
            .inner
            .mark_state_stale("2026-11-22T12:00:00.000000Z", "a forwarded mutation")
            .await
            .unwrap();
        match rig.serving.handle(&rename("Stale"), None, Some(&who)).await {
            StateVerdict::Refused(b) => {
                assert!(
                    b["errors"][0]["message"]
                        .as_str()
                        .unwrap()
                        .contains("stale"),
                    "{b}"
                )
            }
            other => panic!("{other:?}"),
        }
    });
}

fn create_view(id: &str, name: &str) -> Vec<u8> {
    json!({
        "operationName": "CreateView",
        "query": "mutation CreateView($input: CreateViewInput!) { createView(input: $input) { id name objectMetadataId __typename } }",
        "variables": {"input": {"id": id, "name": name, "icon": "IconList", "objectMetadataId": OBJ}}
    })
    .to_string()
    .into_bytes()
}

/// The `metadataEvents` of the next frame of a stream (the frame's text checked by the caller).
async fn next_events(
    body: &mut (impl futures_util::Stream<Item = Result<bytes::Bytes, axum::Error>> + Unpin),
) -> Value {
    let frame = chunk(body).await.expect("a frame");
    let data = frame.strip_prefix("event: next\ndata: ").unwrap().trim();
    let v: Value = serde_json::from_str(data).unwrap();
    v["data"]["onEventSubscription"]["metadataEvents"].clone()
}

/// The view rows the store holds, by id: the name of each.
async fn stored_views(rig: &Rig) -> std::collections::BTreeMap<String, String> {
    let (_, rows) = read_state(rig.store.as_ref()).await.unwrap();
    rows.view_rows
        .iter()
        .filter(|r| r.kind == "view")
        .map(|r| {
            let v: Value = serde_json::from_str(&r.text).unwrap();
            (r.id.clone(), v["name"].as_str().unwrap().to_string())
        })
        .collect()
}

/// WP-064 stage 3, part D: two view writes through the gateway at once, one of them a `createView`. Both land, one after the
/// other; each answer's ids are the stored rows' ids; the frames come in commit order (the order of the store's events).
#[test]
fn two_view_writes_at_once_land_in_turn_and_are_announced_in_commit_order() {
    run(async {
        let rig = rig().await;
        let mut a = open_stream(&rig, "s-a");
        chunk(&mut a).await.unwrap();
        chunk(&mut a).await.unwrap();
        let made = "5f0c3c1e-6d8e-4a43-9b51-1f0e8b0e0001";
        let (one, two) = {
            let (s1, s2) = (rig.serving.clone(), rig.serving.clone());
            let w1 = tokio::spawn(async move {
                let who = caller(&["VIEWS"]);
                s1.handle(&rename("Raced"), None, Some(&who)).await
            });
            let w2 = tokio::spawn(async move {
                let who = caller(&["VIEWS"]);
                s2.handle(&create_view(made, "Made in a race"), None, Some(&who))
                    .await
            });
            (w1.await.unwrap(), w2.await.unwrap())
        };
        let (s1, b1) = reply(one);
        let (s2, b2) = reply(two);
        assert_eq!((s1, s2), (200, 200), "{b1} {b2}");
        assert_eq!(b1["data"]["updateView"]["id"], V1);
        assert_eq!(b2["data"]["createView"]["id"], made);
        let views = stored_views(&rig).await;
        assert_eq!(views.get(V1).map(String::as_str), Some("Raced"));
        assert_eq!(views.get(made).map(String::as_str), Some("Made in a race"));
        assert_eq!(views.len(), 2, "nothing doubled");
        assert_eq!(
            read_state_mark(rig.store.as_ref())
                .await
                .unwrap()
                .unwrap()
                .revision,
            2,
            "two revisions, one per write"
        );
        // the commit order, from the store's events of the two view rows
        let events = rig
            .store
            .read(
                "SELECT name, seq FROM crm_state_event WHERE what = 'view_row' AND kind != 'destroyed' ORDER BY seq",
                Bindings::new(),
            )
            .await
            .unwrap();
        let order: Vec<String> = events[0]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["name"].as_str().unwrap().to_string())
            .filter(|n| n.starts_with("view/"))
            .collect();
        let first = next_events(&mut a).await;
        let second = next_events(&mut a).await;
        let announced: Vec<String> = [&first, &second]
            .iter()
            .map(|e| {
                let row = e
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|x| x["metadataName"] == "view")
                    .expect("a view event");
                format!("view/{}", row["recordId"].as_str().unwrap())
            })
            .collect();
        let committed: Vec<String> = order
            .iter()
            .filter(|n| *n == &format!("view/{V1}") || *n == &format!("view/{made}"))
            .cloned()
            .collect();
        // the import made V1 first; the two writes are the last two view events, one each
        let committed = committed[committed.len().saturating_sub(2)..].to_vec();
        assert_eq!(announced, committed, "the frames in commit order");
    });
}

/// A rename by `serving`, as a session with the right.
async fn renamed(serving: &Arc<StateServing>, name: &str) {
    let who = caller(&["VIEWS"]);
    let (status, body) = reply(serving.handle(&rename(name), None, Some(&who)).await);
    assert_eq!(status, 200, "{body}");
}

/// What a state read does at `stage` (tests only).
fn at_stage<F>(stage: ReadStage, what: impl Fn() -> F + Send + Sync + 'static) -> ReadHook
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    Arc::new(move |now| {
        let then = (now == stage).then(&what);
        Box::pin(async move {
            if let Some(then) = then {
                then.await;
            }
        })
    })
}

/// The frames of two view writes reach a stream in the order of the writes.
#[test]
fn the_frames_of_two_writes_keep_the_order_of_the_writes() {
    run(async {
        let rig = rig().await;
        let mut a = open_stream(&rig, "s-a");
        chunk(&mut a).await.unwrap();
        chunk(&mut a).await.unwrap();
        let mut tokens = Vec::new();
        for name in ["One", "Two"] {
            renamed(&rig.serving, name).await;
            let (_, rows) = read_state(rig.store.as_ref()).await.unwrap();
            tokens.push(rows.hashes[0].1.clone());
        }
        assert_ne!(tokens[0], tokens[1]);
        for token in &tokens {
            assert_eq!(
                next_events(&mut a).await[0]["updatedCollectionHash"],
                *token
            );
        }
    });
}

/// A read whose answer was made before a view write committed is made again on the newer state: the page of v2.74.0 puts
/// an answer over what the frames of the write gave it.
#[test]
fn a_read_overtaken_by_a_view_write_answers_the_newer_state() {
    run(async {
        let rig = rig().await;
        let mut a = open_stream(&rig, "s-a");
        chunk(&mut a).await.unwrap();
        chunk(&mut a).await.unwrap();
        let (serving, once) = (rig.serving.clone(), Arc::new(AtomicUsize::new(0)));
        rig.serving
            .set_read_hook(Some(at_stage(ReadStage::Made, move || {
                let (serving, once) = (serving.clone(), once.clone());
                async move {
                    if once.fetch_add(1, Ordering::SeqCst) == 0 {
                        renamed(&serving, "Renamed").await;
                    }
                }
            })));
        assert_eq!(
            names(&rig).await,
            json!([{"id": V1, "name": "Renamed"}]),
            "the answer made from the state before the rename is not given"
        );
        rig.serving.set_read_hook(None);
        let events = next_events(&mut a).await;
        assert_eq!(events[0]["type"], "UPDATED");
        assert_eq!(events[0]["recordId"], V1);
    });
}

/// A read overtaken every time makes its answer four times and drops it; the fifth is made with the view writes held back:
/// a write sent meanwhile waits for it, and the answer is the newest state.
#[test]
fn a_read_overtaken_every_time_is_made_with_the_view_writes_held_back() {
    run(async {
        let rig = rig().await;
        let renames = Arc::new(AtomicUsize::new(0));
        let waited = Arc::new(Mutex::new(None));
        let (serving, counted, late) = (rig.serving.clone(), renames.clone(), waited.clone());
        rig.serving.set_read_hook(Some(Arc::new(move |stage| {
            let (serving, counted, late) = (serving.clone(), counted.clone(), late.clone());
            Box::pin(async move {
                match stage {
                    ReadStage::Made => {
                        let n = counted.fetch_add(1, Ordering::SeqCst) + 1;
                        renamed(&serving, &format!("Renamed {n}")).await;
                    }
                    ReadStage::HeldBack => {
                        let write = tokio::spawn(async move { renamed(&serving, "Late").await });
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        *late.lock().unwrap() = Some((write.is_finished(), write));
                    }
                    ReadStage::Taken | ReadStage::Loaded => {}
                    ReadStage::Looked => panic!("overtaken every time, and yet nothing newer"),
                }
            })
        })));
        assert_eq!(names(&rig).await, json!([{"id": V1, "name": "Renamed 4"}]));
        assert_eq!(renames.load(Ordering::SeqCst), 4);
        rig.serving.set_read_hook(None);
        let (done_while_held, write) = waited.lock().unwrap().take().unwrap();
        assert!(
            !done_while_held,
            "a view write went through while the answer was made"
        );
        write.await.unwrap();
        assert_eq!(names(&rig).await, json!([{"id": V1, "name": "Late"}]));
    });
}

/// A write committed after a read looked for a newer state: the answer, made before it, is out before its frames, which
/// leave `FRAME_DELAY` after the commit. The page then has the frames last.
#[test]
fn the_frames_of_a_write_leave_after_an_answer_made_just_before_it() {
    run(async {
        let rig = rig().await;
        let mut a = open_stream(&rig, "s-a");
        chunk(&mut a).await.unwrap();
        chunk(&mut a).await.unwrap();
        let serving = rig.serving.clone();
        rig.serving
            .set_read_hook(Some(at_stage(ReadStage::Looked, move || {
                let serving = serving.clone();
                async move { renamed(&serving, "After the look").await }
            })));
        assert_eq!(names(&rig).await, json!([{"id": V1, "name": "All things"}]));
        rig.serving.set_read_hook(None);
        use futures_util::StreamExt;
        assert!(
            tokio::time::timeout(Duration::from_millis(1), a.next())
                .await
                .is_err(),
            "the frame of the write was out before the answer"
        );
        assert_eq!(next_events(&mut a).await[0]["type"], "UPDATED");
        assert_eq!(
            names(&rig).await,
            json!([{"id": V1, "name": "After the look"}])
        );
    });
}

/// Frames of a write still on their way when the streams are closed for a write of unknown outcome are not sent: a client
/// that connects again has read the state, and they are older than it.
#[test]
fn frames_on_their_way_are_dropped_when_the_streams_are_closed() {
    run(async {
        let rig = rig().await;
        let mut a = open_stream(&rig, "s-a");
        chunk(&mut a).await.unwrap();
        chunk(&mut a).await.unwrap();
        renamed(&rig.serving, "Sent").await;
        *rig.store.unknown.lock().unwrap() = true;
        let who = caller(&["VIEWS"]);
        assert!(matches!(
            rig.serving.handle(&rename("Maybe"), None, Some(&who)).await,
            StateVerdict::Refused(_)
        ));
        assert_eq!(rig.streams.open_count(), 0);
        let mut again = open_stream(&rig, "s-b");
        chunk(&mut again).await.unwrap();
        chunk(&mut again).await.unwrap();
        assert!(silent(&mut again).await, "a frame of before the cut");
    });
}

/// WP-064 stage 3, part D: a `createView` whose state moved under it is made again on the new state: it lands once, with the
/// id it was asked with, and is announced once.
#[test]
fn a_create_view_whose_state_moved_is_made_again_once() {
    run(async {
        let rig = rig().await;
        let stored = state().to_stored();
        let mut row = stored.view_rows[0].clone();
        row.text = row.text.replace("All things", "Another writer");
        row.ord = stored.control.next_ord;
        let mut control = stored.control.clone();
        control.revision = 1;
        control.next_ord += 1;
        let generation = read_state_mark(rig.store.as_ref())
            .await
            .unwrap()
            .unwrap()
            .generation;
        rig.store.before.lock().unwrap().push(StateChange {
            id: "another-writer".into(),
            expect_generation: generation,
            expect_revision: 0,
            put_rows: vec![row],
            remove_rows: vec![],
            remove_entities: vec![],
            hashes: {
                let mut h = state().hashes;
                h[0].1 = "token-view-other".into();
                h
            },
            control,
            view_rows: 1,
            at: "2026-11-22T11:00:00.000000Z".into(),
        });
        let mut a = open_stream(&rig, "s-a");
        chunk(&mut a).await.unwrap();
        chunk(&mut a).await.unwrap();
        let made = "5f0c3c1e-6d8e-4a43-9b51-1f0e8b0e0002";
        let who = caller(&["VIEWS"]);
        let (status, body) = reply(
            rig.serving
                .handle(&create_view(made, "After a move"), None, Some(&who))
                .await,
        );
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["data"]["createView"]["id"], made);
        assert_eq!(counted(&rig).0, 2, "moved once, made again once");
        let views = stored_views(&rig).await;
        assert_eq!(views.len(), 2, "the other writer's view and ours, once");
        assert_eq!(views.get(V1).map(String::as_str), Some("Another writer"));
        assert_eq!(views.get(made).map(String::as_str), Some("After a move"));
        let events = next_events(&mut a).await;
        assert!(
            events
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["type"] == "CREATED" && e["recordId"] == made),
            "{events}"
        );
        assert!(silent(&mut a).await, "announced once");
    });
}

/// Who asks, told anew at every call: the answers are taken off a list, the last one stays; the calls are counted.
struct Changing {
    answers: Mutex<Vec<Result<ViewCaller, String>>>,
    calls: AtomicUsize,
}

#[async_trait]
impl Callers for Changing {
    async fn view_caller(&self, _: &Current) -> Result<ViewCaller, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let mut answers = self.answers.lock().unwrap();
        if answers.len() > 1 {
            answers.remove(0)
        } else {
            answers[0].clone()
        }
    }
}

/// WP-064 stage 3, part E: the caller is computed for the attempt, inside the lock, again on every retry. A write whose state
/// moved, and whose caller lost the VIEWS flag in between, is refused on the second attempt in the rule's words, and nothing
/// of it lands.
#[test]
fn the_caller_is_computed_again_for_every_attempt() {
    run(async {
        let rig = rig().await;
        let stored = state().to_stored();
        let mut row = stored.view_rows[0].clone();
        row.text = row.text.replace("All things", "Another writer");
        row.ord = stored.control.next_ord;
        let mut control = stored.control.clone();
        control.revision = 1;
        control.next_ord += 1;
        let generation = read_state_mark(rig.store.as_ref())
            .await
            .unwrap()
            .unwrap()
            .generation;
        rig.store.before.lock().unwrap().push(StateChange {
            id: "another-writer".into(),
            expect_generation: generation,
            expect_revision: 0,
            put_rows: vec![row],
            remove_rows: vec![],
            remove_entities: vec![],
            hashes: vec![
                ("view".into(), "token-view-other".into()),
                ("viewField".into(), "token-view-field-0".into()),
            ],
            control,
            view_rows: 1,
            at: "2026-11-22T11:00:00.000000Z".into(),
        });
        let with_flag = caller(&["VIEWS"]).0;
        let without = caller(&[]).0;
        let who = Changing {
            answers: Mutex::new(vec![with_flag, without]),
            calls: AtomicUsize::new(0),
        };
        let (status, body) = reply(rig.serving.handle(&rename("Ours"), None, Some(&who)).await);
        assert_eq!(who.calls.load(Ordering::SeqCst), 2, "once for each attempt");
        assert_eq!(status, 200);
        assert_eq!(
            body["errors"][0]["extensions"]["code"], "FORBIDDEN",
            "{body}"
        );
        assert_eq!(
            counted(&rig).0,
            1,
            "the second attempt did not reach the store"
        );
        assert_eq!(
            names(&rig).await,
            json!([{"id": V1, "name": "Another writer"}]),
            "nothing of the refused write landed"
        );
    });
}

/// WP-064 stage 3, part C (after acceptance): the commit of a `createView` lands and reports a typed conflict. The store reads
/// the mark, finds the change's id and says it landed: the gateway answers it once, with one store write, one view and one
/// frame - never a second attempt that would make the view again.
#[test]
fn a_create_view_whose_commit_landed_and_said_conflict_is_answered_once() {
    run(async {
        let rig = rig().await;
        let mut a = open_stream(&rig, "s-a");
        chunk(&mut a).await.unwrap();
        chunk(&mut a).await.unwrap();
        rig.store
            .inner
            .inject_commit_fault(crm_store::CommitFault::ConflictAfterCommit);
        let made = "5f0c3c1e-6d8e-4a43-9b51-1f0e8b0e0003";
        let who = caller(&["VIEWS"]);
        let (status, body) = reply(
            rig.serving
                .handle(&create_view(made, "Said conflict"), None, Some(&who))
                .await,
        );
        assert_eq!(status, 200, "{body}");
        assert_eq!(body["data"]["createView"]["id"], made);
        assert_eq!(counted(&rig).0, 1, "one store write, no second attempt");
        let views = stored_views(&rig).await;
        assert_eq!(views.len(), 2, "the view of the state and ours, once");
        assert_eq!(views.get(made).map(String::as_str), Some("Said conflict"));
        assert_eq!(
            read_state_mark(rig.store.as_ref())
                .await
                .unwrap()
                .unwrap()
                .revision,
            1
        );
        let events = next_events(&mut a).await;
        assert!(
            events
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["type"] == "CREATED" && e["recordId"] == made),
            "{events}"
        );
        assert!(silent(&mut a).await, "one set of frames");
    });
}

/// WP-064 stage 4, part A: the response selection is validated against the schema before the rule. A document the reference
/// rejects at validation - no selection set on a composite result, a sub-selection on a scalar, a field the type does not have,
/// a fragment that can never apply, at any level - is refused by name: no store call, no frame, nothing renamed.
#[test]
fn a_selection_the_schema_does_not_allow_is_refused_before_the_rule() {
    run(async {
        let rig = rig().await;
        let mut a = open_stream(&rig, "s-a");
        chunk(&mut a).await.unwrap();
        chunk(&mut a).await.unwrap();
        let who = caller(&["VIEWS"]);
        let head = "mutation UpdateView($id: String!, $input: UpdateViewInput!)";
        let call = "updateView(id: $id, input: $input)";
        let cases: Vec<(&str, String)> = vec![
            (
                "no selection set on the View result",
                format!("{head} {{ {call} }}"),
            ),
            (
                "a sub-selection on a scalar",
                format!("{head} {{ {call} {{ id name {{ x }} }} }}"),
            ),
            (
                "a field View does not have",
                format!("{head} {{ {call} {{ id nmae }} }}"),
            ),
            (
                "a composite child with no selection set",
                format!("{head} {{ {call} {{ id viewFields }} }}"),
            ),
            (
                "a sub-selection on a scalar of a child",
                format!("{head} {{ {call} {{ id viewFields {{ id {{ y }} }} }} }}"),
            ),
            (
                "__typename with a sub-selection",
                format!("{head} {{ {call} {{ __typename {{ x }} }} }}"),
            ),
            (
                "a named fragment of another type",
                format!("{head} {{ {call} {{ ...F }} }} fragment F on ViewField {{ id }}"),
            ),
            (
                "an inline fragment of another type",
                format!("{head} {{ {call} {{ ... on ViewField {{ id }} }} }}"),
            ),
            (
                "a fragment that does not exist",
                format!("{head} {{ {call} {{ ...Nowhere }} }}"),
            ),
            (
                "a fragment with a scalar sub-selection",
                format!("{head} {{ {call} {{ ...F }} }} fragment F on View {{ id name {{ x }} }}"),
            ),
        ];
        for (what, query) in &cases {
            let body = json!({
                "operationName": "UpdateView",
                "query": query,
                "variables": {"id": V1, "input": {"name": "Not valid"}}
            })
            .to_string();
            match rig.serving.handle(body.as_bytes(), None, Some(&who)).await {
                StateVerdict::Refused(b) => assert_eq!(
                    b["errors"][0]["extensions"]["code"], "eck_unsupported",
                    "{what}: {b}"
                ),
                other => panic!("{what}: served or answered: {other:?}"),
            }
        }
        assert_eq!(counted(&rig), (0, 0), "not one store call");
        assert!(silent(&mut a).await, "nothing was announced");
        assert_eq!(names(&rig).await, json!([{"id": V1, "name": "All things"}]));
    });
}

/// WP-064 stage 5, part A: the selection check does bounded work. Ten fragments, each spreading the next one ten times, are
/// 10^9 visits when every spread is followed anew; each (fragment, type) checked once, the document is answered at once. The
/// check runs on a thread of its own so that a check that does not end fails the test instead of hanging it.
#[test]
fn a_selection_whose_fragments_share_descendants_is_checked_at_once() {
    let mut fragments = String::new();
    for i in 0..10 {
        let body = if i == 9 {
            "id name".to_string()
        } else {
            (0..10)
                .map(|_| format!("...F{} ", i + 1))
                .collect::<String>()
        };
        fragments.push_str(&format!(" fragment F{i} on View {{ {body} }}"));
    }
    let query = format!(
        "mutation UpdateView($id: String!, $input: UpdateViewInput!) {{ updateView(id: $id, input: $input) {{ ...F0 }} }}{fragments}"
    );
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        run(async move {
            let rig = rig().await;
            let who = caller(&["VIEWS"]);
            let body = json!({"operationName": "UpdateView", "query": query, "variables": {"id": V1, "input": {"name": "Shared"}}})
                .to_string();
            let (status, answer) =
                reply(rig.serving.handle(body.as_bytes(), None, Some(&who)).await);
            let _ = tx.send((status, answer));
        });
    });
    let (status, answer) = rx
        .recv_timeout(Duration::from_secs(60))
        .expect("the check of a selection with shared fragments ends at once");
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["data"]["updateView"]["name"], "Shared");
}

/// WP-064 stage 5, part A: the nesting depth of a selection is bounded - beyond it the document is refused by name, with no
/// store call; a fragment cycle is still refused.
#[test]
fn a_selection_nested_too_deep_or_in_a_cycle_is_refused_by_name() {
    run(async {
        let rig = rig().await;
        let who = caller(&["VIEWS"]);
        let deep = format!("{}id name{}", "... { ".repeat(40), " }".repeat(40));
        let head = "mutation UpdateView($id: String!, $input: UpdateViewInput!)";
        for (what, query) in [
            ("forty nested inline fragments", format!("{head} {{ updateView(id: $id, input: $input) {{ {deep} }} }}")),
            ("a fragment cycle", format!("{head} {{ updateView(id: $id, input: $input) {{ ...A }} }} fragment A on View {{ id ...B }} fragment B on View {{ name ...A }}")),
        ] {
            let body = json!({"operationName": "UpdateView", "query": query, "variables": {"id": V1, "input": {"name": "Too deep"}}})
                .to_string();
            match rig.serving.handle(body.as_bytes(), None, Some(&who)).await {
                StateVerdict::Refused(b) => assert_eq!(b["errors"][0]["extensions"]["code"], "eck_unsupported", "{what}: {b}"),
                other => panic!("{what}: served or answered: {other:?}"),
            }
        }
        assert_eq!(counted(&rig), (0, 0), "not one store call");
        assert_eq!(names(&rig).await, json!([{"id": V1, "name": "All things"}]));
    });
}
