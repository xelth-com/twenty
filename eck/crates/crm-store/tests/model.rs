//! A change of the model in the store (WP-087): the rows of an edited state, the revision of the model, the log without secrets, and a
//! batch of records that was made from another model. On a small state; the parts of `change_model` that touch records come with 7d.

use crm_state::viewstate::{StoredControl, STATE_FORMAT};
use crm_store::model::{ModelChange, ModelError, ModelExpected, StateRows};
use crm_store::{
    read_state, read_state_locales, read_state_mark, Change, CommitFault, ModelStamp, Options,
    RecordKey, StandaloneStore, StateChange, StateImport, StateWriteError, Store, StoreError,
    WriteBatch,
};
use serde_json::{json, Map, Value};
use uuid::Uuid;

const AT: &str = "2026-12-25T10:00:00.000000Z";

fn run<F>(body: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        if let Err(e) = tokio::spawn(body).await {
            std::panic::resume_unwind(e.into_panic());
        }
    });
}

fn triple(a: &str, b: &str, text: Value) -> (String, String, String) {
    (a.into(), b.into(), text.to_string())
}

fn pair(a: &str, b: &str) -> (String, String) {
    (a.into(), b.into())
}

fn control(revision: u64) -> StoredControl {
    StoredControl {
        revision,
        next_ord: 0,
        custom_application_id: None,
        field_group_order: vec![],
        named: vec![],
    }
}

async fn store() -> StandaloneStore {
    let store = StandaloneStore::in_memory(Options::default())
        .await
        .unwrap();
    store
        .replace_state(StateImport {
            format: STATE_FORMAT,
            entities: vec![
                triple("Object", "o1", json!({"id": "o1", "nameSingular": "cat"})),
                triple("Field", "f1", json!({"id": "f1", "name": "name"})),
                triple("PageLayout", "p1", json!({"id": "p1", "name": "Cat"})),
                triple("Webhook", "w1", json!({"id": "w1", "secret": "s-1"})),
            ],
            roots: vec![triple("objects", "{}", json!([{"id": "o1"}]))],
            view_rows: vec![],
            hashes: vec![pair("object", "t1")],
            control: control(4),
            reference: "Twenty v2.74.0".into(),
            source: "http://127.0.0.1:3700".into(),
            at: AT.into(),
            left_out: vec![],
            locales: vec![pair("de-DE", "{}")],
        })
        .await
        .unwrap();
    store
}

async fn stamp(store: &StandaloneStore) -> ModelStamp {
    read_state_mark(store).await.unwrap().unwrap().model()
}

/// An empty change against the store as it is.
async fn change(store: &StandaloneStore, id: &str) -> ModelChange {
    let mark = read_state_mark(store).await.unwrap().unwrap();
    ModelChange {
        id: id.into(),
        at: AT.into(),
        actor: json!({}),
        expect: ModelExpected {
            generation: mark.generation,
            revision: mark.revision,
            model_revision: mark.model_revision,
        },
        state: StateRows {
            put_entities: vec![],
            remove_entities: vec![],
            put_roots: vec![],
            remove_roots: vec![],
            put_rows: vec![],
            remove_rows: vec![],
            locales: vec![],
            hashes: vec![pair("object", "t2")],
            control: control(mark.revision + 1),
            view_rows: mark.view_rows,
        },
        model: None,
        tables: vec![],
        records: vec![],
    }
}

async fn renamed(store: &StandaloneStore, id: &str) -> ModelChange {
    let mut change = change(store, id).await;
    change.state.put_entities = vec![triple(
        "Object",
        "o1",
        json!({"id": "o1", "nameSingular": id}),
    )];
    change
}

async fn events(store: &StandaloneStore, after: u64) -> Vec<Value> {
    let rows = store
        .read(
            "SELECT seq, batch, kind, what, name, before, after FROM crm_state_event WHERE seq > $after ORDER BY seq",
            serde_json::from_value(json!({ "after": after })).unwrap(),
        )
        .await
        .unwrap();
    rows[0].as_array().unwrap().clone()
}

async fn everything(store: &StandaloneStore) -> (String, usize) {
    (
        format!("{:?}", read_state(store).await.unwrap()),
        events(store, 0).await.len(),
    )
}

async fn an_edited_state_is_written_with_the_revision_of_its_model() {
    let store = store().await;
    let mark = read_state_mark(&store).await.unwrap().unwrap();
    assert_eq!(
        (mark.revision, mark.model_revision),
        (4, 4),
        "an import is a new model"
    );
    let before = events(&store, 0).await.len() as u64;

    let mut c = change(&store, "change-1").await;
    c.state.put_entities = vec![
        triple("Object", "o1", json!({"id": "o1", "nameSingular": "dog"})),
        triple("Field", "f2", json!({"id": "f2", "name": "age"})),
        triple("PageLayout", "p1", json!({"id": "p1", "name": "Cat"})),
    ];
    c.state.remove_entities = vec![pair("Field", "f1")];
    c.state.put_roots = vec![
        triple("objects", "{}", json!([{"id": "o1"}])),
        triple("fields", "{}", json!([{"id": "f2"}])),
        triple(
            "currentWorkspace",
            "{}",
            json!({"id": "x", "inviteHash": "h-1"}),
        ),
    ];
    c.state.locales = vec![pair("de-DE", r#"{"a":1}"#)];
    let written = store.change_model(c).await.unwrap();
    assert_eq!((written.revision, written.model_revision), (5, 5));

    let (mark, rows) = read_state(&store).await.unwrap();
    assert_eq!((mark.revision, mark.model_revision), (5, 5));
    assert_eq!((mark.entities, mark.roots), (4, 3));
    assert_eq!(mark.change.as_deref(), Some("change-1"));
    let fields: Vec<&str> = rows
        .entities
        .iter()
        .filter(|(t, _, _)| t == "Field")
        .map(|(_, id, _)| id.as_str())
        .collect();
    assert_eq!(fields, ["f2"]);
    assert_eq!(rows.hashes, [pair("object", "t2")]);
    assert!(
        rows.roots.iter().any(|(_, _, top)| top.contains("h-1")),
        "the row holds the value"
    );
    assert_eq!(
        read_state_locales(&store).await.unwrap(),
        [pair("de-DE", r#"{"a":1}"#)]
    );

    // what was put as it stood makes no event, and no event shows the secret
    let events = events(&store, before).await;
    let names: Vec<String> = events
        .iter()
        .map(|e| {
            format!(
                "{} {}",
                e["kind"].as_str().unwrap(),
                e["name"].as_str().unwrap()
            )
        })
        .collect();
    assert_eq!(
        names,
        [
            "updated Object/o1",
            "created Field/f2",
            "destroyed Field/f1",
            "created fields({})",
            "created currentWorkspace({})",
            "updated control",
        ]
    );
    assert!(events.iter().all(|e| e["batch"] == "change-1"));
    assert_eq!(events[4]["after"], r#"{"id":"x","inviteHash":"***"}"#);
    assert_eq!(written.last_seq - written.first_seq + 1, 6);
}

async fn a_secret_is_in_no_event_of_an_import_either() {
    let store = store().await;
    let shown: Vec<Value> = events(&store, 0)
        .await
        .into_iter()
        .filter(|e| e["name"] == "Webhook/w1")
        .collect();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0]["after"], r#"{"id":"w1","secret":"***"}"#);
}

async fn what_is_no_part_of_the_model_leaves_its_revision() {
    let store = store().await;
    let model = stamp(&store).await;
    let mut c = change(&store, "change-1").await;
    c.state.put_entities = vec![
        triple("PageLayout", "p1", json!({"id": "p1", "name": "Dog"})),
        triple("RoleHidden", "r1", json!({"id": "r1"})),
        triple("Webhook", "w1", json!({"id": "w1", "secret": "s-2"})),
    ];
    c.state.put_roots = vec![triple("webhooks", "{}", json!([]))];
    let written = store.change_model(c).await.unwrap();
    assert_eq!((written.revision, written.model_revision), (5, 4));
    assert_eq!(stamp(&store).await, model);
}

async fn what_no_list_names_is_refused_and_a_view_write_changes_no_model() {
    let store = store().await;
    let before = everything(&store).await;
    let refused = |outcome: Result<_, ModelError>, why: &str| match outcome {
        Err(ModelError::Fault(StoreError::Invalid(said))) => {
            assert!(said.contains(why), "{said}")
        }
        other => panic!("{why}: {other:?}"),
    };
    let mut c = change(&store, "c").await;
    c.state.put_entities = vec![triple("Skill", "s1", json!({}))];
    refused(store.change_model(c).await, "the type Skill");
    let mut c = change(&store, "c").await;
    c.state.remove_roots = vec![pair("skills", "{}")];
    refused(store.change_model(c).await, "the root skills");
    let mut c = change(&store, "c").await;
    c.state.remove_entities = vec![pair("Object", "o2")];
    refused(store.change_model(c).await, "Object/o2 to remove");
    let mut c = renamed(&store, "c").await;
    c.state.remove_entities = vec![pair("Object", "o1")];
    refused(store.change_model(c).await, "named twice");
    let mut c = change(&store, "c").await;
    c.state.locales = vec![pair("fr-FR", "{}")];
    refused(store.change_model(c).await, "fr-FR");
    let mut c = change(&store, "c").await;
    c.tables = vec![Uuid::from_u128(1)];
    refused(store.change_model(c).await, "not built");

    let c = change(&store, "c").await;
    let views = StateChange {
        id: c.id,
        expect_generation: c.expect.generation,
        expect_revision: c.expect.revision,
        put_rows: vec![],
        remove_rows: vec![],
        remove_entities: vec![pair("Object", "o1")],
        hashes: c.state.hashes,
        control: c.state.control,
        view_rows: 0,
        at: c.at,
    };
    match store.write_state_change(views).await {
        Err(StateWriteError::Fault(StoreError::Invalid(why))) => {
            assert!(why.contains("does not change the model"), "{why}")
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(everything(&store).await, before);
}

async fn a_change_made_from_another_model_is_moved() {
    let store = store().await;
    let mut c = renamed(&store, "c").await;
    c.expect.model_revision = 3;
    let before = everything(&store).await;
    assert!(matches!(
        store.change_model(c).await,
        Err(ModelError::Moved(_))
    ));
    assert_eq!(everything(&store).await, before);

    // a state that went stale is no move: to plan again would not help
    let c = renamed(&store, "c").await;
    store.mark_state_stale(AT, "a mutation").await.unwrap();
    assert!(matches!(
        store.change_model(c).await,
        Err(ModelError::Fault(_))
    ));
}

async fn the_mark_says_whether_a_change_landed() {
    let store = store().await;
    let before = everything(&store).await;
    store.inject_commit_fault(CommitFault::WithoutCommit);
    let c = renamed(&store, "a").await;
    assert!(matches!(
        store.change_model(c).await,
        Err(ModelError::Fault(_))
    ));
    store.inject_commit_fault(CommitFault::Conflict);
    let c = renamed(&store, "a").await;
    assert!(matches!(
        store.change_model(c).await,
        Err(ModelError::Moved(_))
    ));
    assert_eq!(everything(&store).await, before);

    for (fault, id) in [
        (CommitFault::AfterCommit, "b"),
        (CommitFault::ConflictAfterCommit, "c"),
    ] {
        store.inject_commit_fault(fault);
        let c = renamed(&store, id).await;
        let written = store.change_model(c).await.expect("it landed");
        let mark = read_state_mark(&store).await.unwrap().unwrap();
        assert_eq!(mark.change.as_deref(), Some(id));
        assert_eq!(mark.model_revision, written.model_revision);
    }
    store.inject_commit_fault(CommitFault::AfterCommitRereadFails);
    let c = renamed(&store, "d").await;
    assert!(matches!(
        store.change_model(c).await,
        Err(ModelError::Unknown(_))
    ));
}

fn record(n: u128) -> Vec<Change> {
    vec![Change::Create {
        key: RecordKey {
            workspace: Uuid::from_u128(1),
            object: Uuid::from_u128(2),
            id: Uuid::from_u128(n),
        },
        data: Map::from_iter([("name".to_owned(), json!("x"))]),
    }]
}

async fn records_are_written_only_from_the_model_they_were_made_from() {
    let store = store().await;
    let model = stamp(&store).await;
    let of = |model: &ModelStamp, n: u128| {
        let mut batch = WriteBatch::new(AT, json!({}), record(n));
        batch.model = Some(model.clone());
        batch
    };
    let batch = |n: u128| of(&model, n);
    store.apply(batch(1)).await.unwrap();

    // a write of the state that is no change of the model does not stand in the way
    let c = change(&store, "views").await;
    store.change_model(c).await.unwrap();
    store.apply(batch(2)).await.unwrap();

    let c = renamed(&store, "dog").await;
    store.change_model(c).await.unwrap();
    assert_eq!(store.apply(batch(3)).await, Err(StoreError::ModelMoved));
    assert_eq!(
        store.events_after(0, 10).await.unwrap().len(),
        2,
        "nothing was written"
    );
    store
        .apply(WriteBatch::new(AT, json!({}), record(3)))
        .await
        .expect("a batch that names no model is not asked");

    let now = stamp(&store).await;
    store.mark_state_stale(AT, "a mutation").await.unwrap();
    assert_eq!(store.apply(of(&now, 4)).await, Err(StoreError::ModelMoved));
}

macro_rules! tests {
    ($($name:ident),* $(,)?) => {
        mod t {
            $(
                #[test]
                fn $name() {
                    super::run(super::$name());
                }
            )*
        }
    };
}

tests!(
    an_edited_state_is_written_with_the_revision_of_its_model,
    a_secret_is_in_no_event_of_an_import_either,
    what_is_no_part_of_the_model_leaves_its_revision,
    what_no_list_names_is_refused_and_a_view_write_changes_no_model,
    a_change_made_from_another_model_is_moved,
    the_mark_says_whether_a_change_landed,
    records_are_written_only_from_the_model_they_were_made_from,
);
