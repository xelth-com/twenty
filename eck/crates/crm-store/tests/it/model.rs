//! A change of the model in the store (WP-087): the rows of an edited state, the revision of the model, the log without secrets, and a
//! batch of records that was made from another model; and what a change does to records and tables. On a small state.

use std::collections::BTreeMap;

use crm_core::model_edit::{
    apply_rules, Applied, Budget, Condition, ModelRefusal, RecordEdit, Rule,
};
use crm_state::viewstate::{StoredControl, STATE_FORMAT};
use crm_store::model::{
    EditedObject, ModelChange, ModelError, ModelExpected, ModelLimits, ModelRow, StateRows,
};
use crm_store::{
    read_state, read_state_locales, read_state_mark, read_workspace, table_of, Change, CommitFault,
    Data, EventKind, ModelStamp, Options, RecordKey, StandaloneStore, StateChange, StateImport,
    StateWriteError, Store, StoreError, WriteBatch,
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
    import(&store).await;
    store
}

async fn import(store: &StandaloneStore) {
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
}

async fn stamp(store: &StandaloneStore) -> ModelStamp {
    read_state_mark(store).await.unwrap().unwrap().model()
}

fn beside(change: &str) -> Option<ModelRow> {
    Some(ModelRow {
        change: Some(change.into()),
        ..ModelRow::default()
    })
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
    change.model = beside(id);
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
    c.model = beside("change-1");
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
            "created model",
        ]
    );
    assert!(events.iter().all(|e| e["batch"] == "change-1"));
    assert_eq!(events[4]["after"], r#"{"id":"x","inviteHash":"***"}"#);
    assert_eq!(written.last_seq - written.first_seq + 1, 7);
    assert_eq!(
        read_workspace(&store).await.unwrap().model,
        beside("change-1")
    );

    // an import is the model again
    import(&store).await;
    assert_eq!(read_workspace(&store).await.unwrap().model, None);
    let last = self::events(&store, 0).await.pop().unwrap();
    assert_eq!(
        (&last["kind"], &last["name"]),
        (&json!("destroyed"), &json!("model"))
    );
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
    c.model = beside("c");
    refused(store.change_model(c).await, "Object/o2 to remove");
    let mut c = renamed(&store, "c").await;
    c.state.remove_entities = vec![pair("Object", "o1")];
    refused(store.change_model(c).await, "named twice");
    let mut c = change(&store, "c").await;
    c.state.locales = vec![pair("fr-FR", "{}")];
    refused(store.change_model(c).await, "fr-FR");
    let mut c = change(&store, "c").await;
    c.model = beside("c");
    refused(store.change_model(c).await, "every change of a definition");
    let mut c = renamed(&store, "c").await;
    c.model = None;
    refused(store.change_model(c).await, "every change of a definition");
    let mut c = renamed(&store, "c").await;
    c.tables = vec![Uuid::from_u128(1), Uuid::from_u128(1)];
    refused(store.change_model(c).await, "twice in one change");
    let mut c = renamed(&store, "c").await;
    let rules = vec![dropped("id")];
    c.records = vec![edited(CATS, rules, vec![])];
    refused(store.change_model(c).await, "may name the key \"id\"");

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

const CATS: u128 = 2;
const DOGS: u128 = 3;

fn edited(object: u128, rules: Vec<Rule>, conditions: Vec<Condition>) -> RecordEdit {
    let object = Uuid::from_u128(object);
    RecordEdit {
        object,
        rules,
        conditions,
    }
}

fn dropped(key: &str) -> Rule {
    Rule::Drop { key: key.into() }
}

fn filled(key: &str, value: Value) -> Rule {
    let key = key.into();
    Rule::Fill { key, value }
}

fn moved(from: &str, to: &str) -> Rule {
    let (from, to) = (from.into(), to.into());
    Rule::Move { from, to }
}

/// Records 1, 2, ... of an object.
async fn hold(store: &StandaloneStore, object: u128, records: Vec<Value>) {
    let changes = records
        .into_iter()
        .zip(1..)
        .map(|(data, n)| Change::Create {
            key: RecordKey {
                workspace: Uuid::from_u128(1),
                object: Uuid::from_u128(object),
                id: Uuid::from_u128(n),
            },
            data: data.as_object().unwrap().clone(),
        });
    let batch = WriteBatch::new(AT, json!({}), changes.collect());
    store.apply(batch).await.unwrap();
}

/// (revision, document) by the record's number.
async fn held(store: &StandaloneStore, object: u128) -> BTreeMap<u128, (u64, Data)> {
    let read = "SELECT record::id(id) AS id, rev, data FROM type::table($t)";
    let table = json!({ "t": table_of(Uuid::from_u128(object)) });
    let bindings = table.as_object().unwrap().clone();
    let rows = store.read(read, bindings).await.unwrap();
    let rows = rows[0].as_array().unwrap().iter().map(|row| {
        let id: Uuid = row["id"].as_str().unwrap().parse().unwrap();
        let data = row["data"].as_object().unwrap().clone();
        (id.as_u128(), (row["rev"].as_u64().unwrap(), data))
    });
    rows.collect()
}

fn cats() -> Vec<Value> {
    vec![
        json!({"name": "Tom", "stage": "NEW", "old": "x", "gone": 1, "deletedAt": null}),
        json!({"name": "Ada", "stage": "WON", "old": null, "deletedAt": null}),
        json!({"name": "Tom", "stage": "WON", "vip": true, "gone": null, "deletedAt": "2026-12-24T00:00:00.000000Z"}),
        json!({"name": null, "vip": false, "new": "y"}),
        json!({"name": "", "stage": "WON", "vip": null}),
    ]
}

fn rules() -> Vec<Rule> {
    let pairs = vec![("NEW".to_string(), Some("OPEN".to_string()))];
    let key = "stage".into();
    vec![
        moved("old", "new"),
        dropped("gone"),
        filled("vip", json!(false)),
        Rule::MapValues { key, pairs },
    ]
}

async fn rules_edit_the_records_of_an_object_and_the_log_carries_them() {
    let store = store().await;
    hold(&store, CATS, cats()).await;
    hold(&store, DOGS, vec![json!({"name": "Rex"})]).await;
    let before = held(&store, CATS).await;
    let mut c = renamed(&store, "dog").await;
    c.actor = json!({ "source": "MANUAL" });
    let nothing = edited(DOGS, vec![dropped("tail")], vec![]);
    c.records = vec![edited(CATS, rules(), vec![]), nothing];
    c.tables = vec![Uuid::from_u128(9)];
    let written = store.change_model(c).await.unwrap();
    let cats = EditedObject {
        object: Uuid::from_u128(CATS),
        records: 3,
        seq: 7,
    };
    assert_eq!(
        written.edited,
        [cats],
        "an object none of whose records moves has no event"
    );

    let after = held(&store, CATS).await;
    let first =
        json!({"name": "Tom", "stage": "OPEN", "new": "x", "vip": false, "deletedAt": null});
    assert_eq!(after[&1], (2, first.as_object().unwrap().clone()));
    let (rev, second) = &after[&2];
    assert_eq!(
        (*rev, &second["vip"], &second["stage"]),
        (2, &json!(false), &json!("WON"))
    );
    assert_eq!(
        after[&3], before[&3],
        "an absent key is a null one: not written"
    );
    assert_eq!(after[&4], before[&4]);
    assert_eq!(after[&5].0, 2);
    assert_eq!(
        held(&store, 9).await.len(),
        0,
        "the table of a new object is there"
    );

    // who follows the log arrives at the same records
    let events = store.events_after(6, 10).await.unwrap();
    assert_eq!(events.len(), 1);
    let event = &events[0];
    assert_eq!(
        (event.key.object, event.key.id),
        (Uuid::from_u128(CATS), None)
    );
    assert_eq!(
        (event.batch.as_str(), &event.actor),
        ("dog", &json!({ "source": "MANUAL" }))
    );
    assert_eq!((&event.before, &event.after), (&None, &None));
    let EventKind::Model(edit) = &event.kind else {
        panic!("{event:?}")
    };
    assert_eq!(
        (edit.revision_before, edit.revision_after, edit.edited),
        (4, 5, 3)
    );
    assert_eq!(edit.change, "dog");
    for (n, (rev, data)) in before {
        let followed = match apply_rules(&data, &edit.rules).unwrap() {
            Applied::Untouched => (rev, data),
            Applied::Edited(data) => (rev + 1, data),
            Applied::Removed => panic!("{n}"),
        };
        assert_eq!(after[&n], followed);
    }

    // the log goes on behind it
    hold(&store, 9, vec![json!({"name": "first"})]).await;
    let last = store.events_after(7, 10).await.unwrap();
    assert_eq!((last.len(), last[0].seq), (1, 8));
}

async fn a_change_the_records_do_not_allow_changes_nothing() {
    let store = store().await;
    hold(&store, CATS, cats()).await;
    let before = (everything(&store).await, held(&store, CATS).await);
    let object = Uuid::from_u128(CATS);
    let ids = |all: &[u128]| all.iter().map(|n| Uuid::from_u128(*n)).collect::<Vec<_>>();
    let unique = |paths: &[&str], live_only| Condition::NoDuplicates {
        paths: paths.iter().map(|p| vec![p.to_string()]).collect(),
        live_only,
    };
    let path = vec!["name".to_string()];
    let condition = 0;
    let too_large = |what, records, limit| ModelRefusal::TooLarge {
        what,
        records,
        limit,
    };
    let cases = [
        (
            vec![moved("vip", "stage")],
            vec![],
            ModelRefusal::Occupied {
                object,
                key: "stage".into(),
                ids: ids(&[3]),
            },
        ),
        (
            rules(),
            vec![Condition::NoNulls { path }],
            ModelRefusal::Nulls {
                object,
                condition,
                ids: ids(&[4]),
            },
        ),
        (
            vec![],
            vec![unique(&["name"], false)],
            ModelRefusal::Duplicates {
                object,
                condition,
                values: vec![json!("Tom")],
                ids: ids(&[1, 3]),
            },
        ),
        // read after the rules: the filled value is the one twice there
        (
            rules(),
            vec![unique(&["name"], true), unique(&["stage", "vip"], true)],
            ModelRefusal::Duplicates {
                object,
                condition: 1,
                values: vec![json!("WON"), json!(false)],
                ids: ids(&[2, 5]),
            },
        ),
    ];
    for (rules, conditions, why) in cases {
        let mut c = renamed(&store, "dog").await;
        c.records = vec![edited(CATS, rules, conditions)];
        assert_eq!(store.change_model(c).await, Err(ModelError::Refused(why)));
    }

    // the budgets are of the whole change; a removal counts as neither
    hold(&store, DOGS, vec![json!({"name": "Rex"}); 3]).await;
    let both = || {
        vec![
            edited(CATS, rules(), vec![]),
            edited(DOGS, vec![dropped("name")], vec![]),
        ]
    };
    for (edits, looks, why) in [
        (5, 100, too_large(Budget::Edits, 6, 5)),
        (100, 7, too_large(Budget::Looks, 8, 7)),
    ] {
        store.set_model_limits(ModelLimits { edits, looks });
        let mut c = renamed(&store, "dog").await;
        c.records = both();
        assert_eq!(store.change_model(c).await, Err(ModelError::Refused(why)));
    }
    let after = (everything(&store).await, held(&store, CATS).await);
    assert_eq!(after, before);
    assert_eq!(store.events_after(0, 100).await.unwrap().len(), 8);

    let (edits, looks) = (0, 0);
    store.set_model_limits(ModelLimits { edits, looks });
    let mut c = renamed(&store, "dog").await;
    c.records = vec![edited(DOGS, vec![Rule::RemoveAll], vec![])];
    store.change_model(c).await.unwrap();
}

async fn a_removed_object_takes_its_records_and_its_table() {
    let store = store().await;
    hold(&store, CATS, cats()).await;
    store
        .ensure_object(Uuid::from_u128(1), Uuid::from_u128(DOGS))
        .await
        .unwrap();
    let mut c = renamed(&store, "none").await;
    let all = |object| edited(object, vec![Rule::RemoveAll], vec![]);
    c.records = vec![all(CATS), all(DOGS)];
    let written = store.change_model(c).await.unwrap();
    let records: Vec<_> = written
        .edited
        .iter()
        .map(|e| (e.object.as_u128(), e.records))
        .collect();
    assert_eq!(records, [(CATS, 5)], "no record, no event");
    let event = store.events_after(5, 10).await.unwrap().remove(0);
    assert_eq!(event.key.workspace, Uuid::from_u128(1));
    let tables = store.read("INFO FOR DB", Map::new()).await.unwrap();
    for object in [CATS, DOGS] {
        let table = table_of(Uuid::from_u128(object));
        assert!(tables[0]["tables"].get(&table).is_none(), "{table}");
    }
    // the store no longer takes the table for granted
    hold(&store, CATS, vec![json!({"name": "again"})]).await;
    assert_eq!(held(&store, CATS).await.len(), 1);
}

async fn more_records_than_one_page_are_edited() {
    let store = store().await;
    let limits = ModelLimits {
        edits: 1_100,
        looks: 1_100,
    };
    store.set_model_limits(limits);
    let many = (0..1_100).map(|n| json!({ "n": n })).collect();
    hold(&store, CATS, many).await;
    let mut c = renamed(&store, "dog").await;
    let n = vec!["n".to_string()];
    let unique = Condition::NoDuplicates {
        paths: vec![n],
        live_only: true,
    };
    c.records = vec![edited(CATS, vec![filled("vip", json!(true))], vec![unique])];
    let written = store.change_model(c).await.unwrap();
    assert_eq!(written.edited[0].records, 1_100);
    let after = held(&store, CATS).await;
    assert!(after
        .values()
        .all(|(rev, data)| *rev == 2 && data["vip"] == true));
}

/// The state, the records, the tables and both logs move together, whatever the commit says.
async fn records_and_state_land_together_or_not_at_all() {
    for (fault, lands) in [
        (CommitFault::WithoutCommit, false),
        (CommitFault::Conflict, false),
        (CommitFault::AfterCommit, true),
        (CommitFault::ConflictAfterCommit, true),
        (CommitFault::AfterCommitRereadFails, true),
    ] {
        let store = store().await;
        hold(&store, CATS, cats()).await;
        hold(&store, DOGS, vec![json!({"name": "Rex"})]).await;
        let before = (everything(&store).await, held(&store, CATS).await);
        let mut c = renamed(&store, "dog").await;
        c.records = vec![
            edited(CATS, rules(), vec![]),
            edited(DOGS, vec![Rule::RemoveAll], vec![]),
        ];
        store.inject_commit_fault(fault);
        let outcome = store.change_model(c).await;
        let said = match &outcome {
            Ok(_) => "written",
            Err(ModelError::Fault(_)) => "fault",
            Err(ModelError::Moved(_)) => "moved",
            Err(ModelError::Unknown(_)) => "unknown",
            Err(ModelError::Refused(_)) => "refused",
        };
        let expected = match fault {
            CommitFault::WithoutCommit => "fault",
            CommitFault::Conflict => "moved",
            CommitFault::AfterCommitRereadFails => "unknown",
            _ => "written",
        };
        assert_eq!(said, expected, "{fault:?}");
        let after = (everything(&store).await, held(&store, CATS).await);
        let events = store.events_after(0, 100).await.unwrap().len();
        if lands {
            assert_eq!((after.1[&1].0, events), (2, 8), "{fault:?}");
            assert_ne!(after.0, before.0);
        } else {
            assert_eq!((after, events), (before, 6), "{fault:?}");
        }
        // the store writes on, in the removed table too
        hold(&store, 9, vec![json!({"name": "next"})]).await;
        if lands {
            hold(&store, DOGS, vec![json!({"name": "Max"})]).await;
        }
        assert_eq!(held(&store, DOGS).await.len(), 1, "{fault:?}");
    }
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
    rules_edit_the_records_of_an_object_and_the_log_carries_them,
    a_change_the_records_do_not_allow_changes_nothing,
    a_removed_object_takes_its_records_and_its_table,
    more_records_than_one_page_are_edited,
    records_and_state_land_together_or_not_at_all,
);
