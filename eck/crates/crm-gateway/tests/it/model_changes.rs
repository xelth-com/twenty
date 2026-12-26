//! `StateServing::change_model` (WP-087, 3.2) end to end, over two small objects: what is asked and answered, what is refused before the
//! store is called, what a commit of unknown outcome leaves, and what a gateway started again serves.

use crate::common;

use std::future::Future;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use crm_core::model_edit::{Budget, Condition, ModelRefusal, RecordEdit, Rule};
use crm_core::order::TextOrder;
use crm_gateway::config::Unserved;
use crm_gateway::native::{Native, Verdict};
use crm_gateway::snapshot::{ModelConfig, Models};
use crm_gateway::state::model::{Asked, ModelEvent, ModelEventKind, ModelVerdict, Plan, Planned};
use crm_gateway::state::{Callers, Current, StateServing, ViewCaller, MAX_ATTEMPTS};
use crm_gateway::stream::{response_with, Alive, Caps, Streams};
use crm_state::edit::StateEdit;
use crm_state::norm::{EntityKey, RootKey, State};
use crm_store::model::{ModelChange, ModelExpected, ModelLimits, ModelRow, StateRows};
use crm_store::{
    read_state, read_state_mark, read_workspace, Change, CommitFault, EventKind, Options,
    RecordKey, StandaloneStore, StateChange, Store, WriteBatch,
};
use crm_views::CallerKind;
use serde_json::{json, Map, Value};
use uuid::Uuid;

const WORKSPACE: &str = "20202020-1c25-4d02-bf25-6aeccf7ea419";
const THING: &str = "10000000-0000-4000-8000-000000000003";
const PART: &str = "10000000-0000-4000-8000-000000000004";
const CAT: &str = "10000000-0000-4000-8000-000000000009";
const USER: &str = "20202020-0687-4c41-b707-ed1bfca972a7";
const AT: &str = "2026-12-25T10:00:00.000000Z";
const RENAME: &str = "mutation Rename($input: UpdateOneFieldMetadataInput!) { updateOneField(input: $input) { id called: name } }";
const MAKE: &str = "mutation Make($input: CreateOneObjectInput!) { createOneObject(input: $input) { id nameSingular } }";
const REMOVE: &str = "mutation Remove($input: DeleteOneObjectInput!) { deleteOneObject(input: $input) { nameSingular } }";

fn run<F>(future: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(16 * 1024 * 1024)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async move { tokio::spawn(future).await.unwrap() });
}

const COLUMNS: [(&str, &str); 6] = [
    ("id", "UUID"),
    ("createdAt", "DATE_TIME"),
    ("updatedAt", "DATE_TIME"),
    ("deletedAt", "DATE_TIME"),
    ("name", "TEXT"),
    ("size", "NUMBER"),
];

fn field_id(object: &str, name: &str) -> String {
    let n = COLUMNS.iter().position(|(column, _)| *column == name);
    let n = n.unwrap() + 10;
    format!("20000000-0000-4000-8000-0000000{}{n:04}", &object[35..])
}

fn definitions() -> Value {
    let fields = |object: &str| -> Vec<Value> {
        let fields = COLUMNS.iter().map(|(name, kind)| {
            let id = field_id(object, name);
            json!({"id": id, "universalIdentifier": id, "name": name, "type": kind, "isNullable": true, "isUnique": false,
                   "isActive": true, "isSystem": false, "defaultValue": null, "options": null, "settings": null, "morphId": null,
                   "objectMetadataId": object, "relation": null, "morphRelations": null})
        });
        fields.collect()
    };
    let object = |id: &str, singular: &str, plural: &str| {
        json!({"id": id, "universalIdentifier": id, "nameSingular": singular, "namePlural": plural,
               "isActive": true, "isSystem": false, "isRemote": false, "applicationId": null})
    };
    json!({
        "workspaceId": WORKSPACE,
        "objects": [object(THING, "thing", "things"), object(PART, "part", "parts")],
        "fields": Value::Array([fields(THING), fields(PART)].concat()),
        "applications": [],
    })
}

struct Rig {
    native: Native,
    serving: Arc<StateServing>,
    streams: Arc<Streams>,
    store: Arc<StandaloneStore>,
}

/// A gateway over what the store holds.
async fn start(store: &Arc<StandaloneStore>) -> anyhow::Result<Rig> {
    let config = ModelConfig::new(None, TextOrder::Refuse, Path::new("memory"));
    let models = Models::OfState(config);
    let over = store.clone() as Arc<dyn Store>;
    let native = Native::over(over, models, Unserved::Refuse).await?;
    native.ensure_objects().await?;
    let serving = native.state().clone();
    let streams = Streams::new(Caps {
        per_session: 4,
        total: 8,
        queries: 4,
        queued: 8,
    });
    serving.attach_streams(streams.clone());
    Ok(Rig {
        native,
        serving,
        streams,
        store: store.clone(),
    })
}

fn record(object: &str, n: u128, data: Value) -> Change {
    let id = Uuid::from_u128(n);
    let mut data = data.as_object().unwrap().clone();
    data.insert("id".into(), json!(id));
    data.insert("deletedAt".into(), Value::Null);
    Change::Create {
        key: RecordKey {
            workspace: WORKSPACE.parse().unwrap(),
            object: object.parse().unwrap(),
            id,
        },
        data,
    }
}

async fn rig() -> Rig {
    let store = StandaloneStore::in_memory(Options::default()).await;
    let store = Arc::new(store.unwrap());
    let mut state = common::state_of(&definitions());
    let token = |collection: &str| (collection.to_owned(), format!("{collection} 1"));
    state.hashes = vec![token("objectMetadata"), token("fieldMetadata")];
    let mark = common::mark_of(&definitions());
    store.set_import_mark(&mark).await.unwrap();
    store
        .replace_state(common::import_of(&state))
        .await
        .unwrap();
    let records = vec![
        record(THING, 1, json!({"name": "one", "size": 1})),
        record(THING, 2, json!({"name": "two", "size": null})),
        record(PART, 3, json!({"name": "three"})),
    ];
    let batch = WriteBatch::new(AT, json!({"source": "IMPORT"}), records);
    store.apply(batch).await.unwrap();
    start(&store).await.unwrap()
}

struct Who(&'static [&'static str]);

#[async_trait]
impl Callers for Who {
    async fn view_caller(&self, _: &Current) -> Result<ViewCaller, String> {
        Ok(ViewCaller {
            kind: CallerKind::User,
            user_workspace_id: Some(USER.into()),
            workspace_id: WORKSPACE.into(),
            flags: self.0.iter().map(|flag| flag.to_string()).collect(),
            readable_objects: Default::default(),
        })
    }

    async fn actor(&self, _: &Current) -> Result<Value, String> {
        Ok(json!({ "source": "MANUAL", "name": "Ann" }))
    }
}

const ADMIN: Who = Who(&["DATA_MODEL"]);

fn asked(query: &str) -> Asked<'_> {
    Asked {
        query,
        operation_name: None,
        locale: "en",
        right: "DATA_MODEL",
    }
}

fn key(type_name: &str, id: &str) -> EntityKey {
    EntityKey {
        type_name: type_name.into(),
        id: id.into(),
    }
}

fn doc(state: &State, type_name: &str, id: &str) -> Map<String, Value> {
    state.entity(type_name, id).unwrap().clone()
}

fn refer(type_name: &str, id: &str) -> Value {
    json!({ "$ref": type_name, "id": id })
}

fn edit_of(object: &str, rules: Vec<Rule>, conditions: Vec<Condition>) -> RecordEdit {
    RecordEdit {
        object: object.parse().unwrap(),
        rules,
        conditions,
    }
}

/// The field `from` of an object is called `to`, in the model and in its records.
fn rename(state: &State, object: &str, from: &str, to: &str) -> Plan {
    let id = field_id(object, from);
    let before = doc(state, "Field", &id);
    let mut after = before.clone();
    after.insert("name".into(), to.into());
    let rule = Rule::Move {
        from: from.into(),
        to: to.into(),
    };
    let [old, new] = [&before, &after].map(|doc| json!({ "id": doc["id"], "name": doc["name"] }));
    Plan {
        answer: refer("Field", &id),
        frames: vec![vec![ModelEvent {
            collection: "fieldMetadata".into(),
            kind: ModelEventKind::Updated,
            id: id.clone(),
            before: Some(old),
            after: Some(new),
            updated_fields: Some(vec!["name".into()]),
        }]],
        state: StateEdit {
            put_entities: vec![(key("Field", &id), after)],
            moved: vec!["fieldMetadata".into()],
            ..StateEdit::default()
        },
        records: vec![edit_of(object, vec![rule], vec![])],
    }
}

fn listing() -> RootKey {
    RootKey {
        field: "objects".into(),
        args: r#"{"paging":{"first":1000}}"#.into(),
    }
}

fn list_of(ids: &[&str]) -> Value {
    let edges = ids.iter().map(|id| json!({ "node": refer("Object", id) }));
    json!({ "edges": edges.collect::<Vec<_>>(), "pageInfo": { "hasNextPage": false } })
}

/// The object cat, with the fields things have.
const MINIMAL: &str = "MinimalObjectMetadata";

fn minimal(objects: &[&str]) -> (RootKey, Value) {
    let root = RootKey {
        field: "minimalMetadata".into(),
        args: "{}".into(),
    };
    let listed: Vec<Value> = objects.iter().map(|id| refer(MINIMAL, id)).collect();
    (root, json!({ "objectMetadataItems": listed }))
}

fn make(state: &State) -> Plan {
    let mut object = doc(state, "Object", THING);
    let names = [
        ("nameSingular", "cat"),
        ("namePlural", "cats"),
        ("id", CAT),
        ("universalIdentifier", CAT),
    ];
    for (name, value) in names {
        object.insert(name.into(), value.into());
    }
    let ids = COLUMNS.map(|(name, _)| field_id(CAT, name));
    let fields = ids.iter().map(|id| refer("Field", id)).collect();
    object.insert("fieldsList".into(), Value::Array(fields));
    let fields = COLUMNS.iter().zip(&ids).map(|((name, _), id)| {
        let mut field = doc(state, "Field", &field_id(THING, name));
        field.insert("id".into(), json!(id));
        field.insert("universalIdentifier".into(), json!(id));
        field.insert("objectMetadataId".into(), CAT.into());
        (key("Field", id), field)
    });
    let mut put_entities: Vec<_> = fields.collect();
    let copied = ["id", "nameSingular", "namePlural"].iter();
    let copied = copied.map(|name| (name.to_string(), object[*name].clone()));
    put_entities.push((key(MINIMAL, CAT), copied.collect()));
    put_entities.push((key("Object", CAT), object));
    Plan {
        answer: refer("Object", CAT),
        frames: vec![],
        state: StateEdit {
            put_entities,
            put_roots: vec![(listing(), list_of(&[THING, PART, CAT])), minimal(&[CAT])],
            moved: vec!["objectMetadata".into(), "fieldMetadata".into()],
            ..StateEdit::default()
        },
        records: vec![],
    }
}

fn remove(state: &State, object: &str) -> Plan {
    let fields = doc(state, "Object", object)["fieldsList"].clone();
    let fields = fields.as_array().unwrap().iter();
    let mut gone: Vec<_> = fields
        .map(|field| key("Field", field["id"].as_str().unwrap()))
        .collect();
    gone.push(key("Object", object));
    let copied = state.entity(MINIMAL, object).is_some();
    gone.extend(copied.then(|| key(MINIMAL, object)));
    let objects = [THING, PART, CAT].into_iter();
    let left: Vec<&str> = objects
        .filter(|id| *id != object && state.entity("Object", id).is_some())
        .collect();
    Plan {
        answer: refer("Object", object),
        frames: vec![],
        state: StateEdit {
            remove_entities: gone,
            put_roots: [(listing(), list_of(&left))]
                .into_iter()
                .chain(copied.then(|| minimal(&[])))
                .collect(),
            moved: vec!["objectMetadata".into(), "fieldMetadata".into()],
            ..StateEdit::default()
        },
        records: vec![edit_of(object, vec![Rule::RemoveAll], vec![])],
    }
}

type Making<'a> = dyn Fn(&State) -> Plan + Send + Sync + 'a;

impl Rig {
    async fn change(&self, query: &str, plan: &Making<'_>) -> ModelVerdict {
        self.change_as(query, &ADMIN, plan).await
    }

    async fn change_as(&self, query: &str, who: &Who, plan: &Making<'_>) -> ModelVerdict {
        let plan = |current: &Current, _: &ViewCaller, _: &mut dyn crm_views::Source| {
            Planned::Change(Box::new(plan(current.state())))
        };
        self.serving.change_model(asked(query), who, &plan).await
    }

    /// The data of a read of records, or the words it is refused with.
    async fn read(&self, query: &str) -> Result<Value, String> {
        let body = json!({ "query": query }).to_string();
        match self.native.handle(body.as_bytes()).await {
            Verdict::Answer(answer) if answer["errors"].is_null() => Ok(answer["data"].clone()),
            Verdict::Answer(answer) | Verdict::Refused(answer) => Err(answer.to_string()),
            Verdict::Forward => Err("not one of ours".into()),
        }
    }

    async fn totals(&self, plural: &str) -> Result<Value, String> {
        let answer = self
            .read(&format!("{{ {plural} {{ totalCount }} }}"))
            .await?;
        Ok(answer[plural]["totalCount"].clone())
    }

    /// Everything a change could have written.
    async fn held(&self) -> String {
        let store = self.store.as_ref();
        let state = read_state(store).await.unwrap();
        let events = self.store.events_after(0, 1000).await.unwrap();
        format!("{state:?} {events:?}")
    }
}

fn unsupported(verdict: ModelVerdict, why: &str) {
    let told = verdict.told().unwrap_or_else(|| panic!("{verdict:?}"));
    let error = &told["errors"][0];
    assert_eq!(
        error["extensions"]["code"], "eck_unsupported",
        "{verdict:?}"
    );
    assert!(
        error["message"].as_str().unwrap().contains(why),
        "{why}: {verdict:?}"
    );
}

#[test]
fn a_renamed_field_is_answered_told_and_served() {
    run(async {
        let rig = rig().await;
        let guard = |id: &str, user: &str, locale: &str| {
            let streams = &rig.streams;
            streams
                .open_as(id, id, WORKSPACE, user, false, locale)
                .unwrap()
        };
        let hour = Duration::from_secs(3600);
        let alive: Alive = Arc::new(|| Box::pin(async { true }));
        let heard = response_with(guard("mine", USER, "en"), hour, hour, alive);
        let mut heard = heard.into_body().into_data_stream();
        let _other = guard("theirs", "somebody", "de-DE");
        assert_eq!(rig.streams.open_count(), 2);
        let before = read_state_mark(rig.store.as_ref()).await.unwrap().unwrap();

        let verdict = rig
            .change(RENAME, &|s| rename(s, THING, "name", "title"))
            .await;
        let id = field_id(THING, "name");
        assert_eq!(
            verdict,
            ModelVerdict::Done {
                answer: json!({ "updateOneField": { "id": id, "called": "title" } }),
                edited: vec![(THING.parse().unwrap(), 2)],
            }
        );
        let titles = rig
            .read("{ things { edges { node { title } } } }")
            .await
            .unwrap();
        assert_eq!(titles["things"]["edges"][0]["node"]["title"], "one");
        assert!(rig
            .read("{ things { edges { node { name } } } }")
            .await
            .is_err());
        assert_eq!(
            rig.serving.models_built(),
            0,
            "the snapshot made for the check is the one that serves"
        );

        let mark = read_state_mark(rig.store.as_ref()).await.unwrap().unwrap();
        assert_eq!(mark.model_revision, before.revision + 1);
        let events = rig.store.events_after(0, 1000).await.unwrap();
        let event = events.last().unwrap();
        assert_eq!(Some(&event.batch), mark.change.as_ref());
        assert_eq!(event.actor["name"], "Ann");
        assert!(matches!(&event.kind, EventKind::Model(edit) if edit.edited == 2));

        use futures_util::StreamExt;
        let mut said = String::new();
        while !said.contains("fieldMetadata") {
            let next = tokio::time::timeout(Duration::from_secs(5), heard.next()).await;
            said += std::str::from_utf8(&next.unwrap().unwrap().unwrap()).unwrap();
        }
        let hash = read_state(rig.store.as_ref()).await.unwrap().1.hashes;
        let (_, hash) = hash
            .into_iter()
            .find(|(c, _)| c == "fieldMetadata")
            .unwrap();
        assert_ne!(hash, "fieldMetadata 1");
        for part in [
            format!(r#""updatedCollectionHash":"{hash}""#),
            r#""type":"UPDATED""#.into(),
            r#""diff":{"name":{"before":"name","after":"title"}}"#.into(),
        ] {
            assert!(said.contains(&part), "{part}: {said}");
        }
        assert_eq!(
            rig.streams.open_count(),
            1,
            "another language was not observed: its stream is closed"
        );
    });
}

#[test]
fn an_object_made_here_is_served_by_a_gateway_started_again() {
    run(async {
        let rig = rig().await;
        let made = rig.change(MAKE, &make).await;
        assert_eq!(
            made,
            ModelVerdict::Done {
                answer: json!({ "createOneObject": { "id": CAT, "nameSingular": "cat" } }),
                edited: vec![],
            }
        );
        assert_eq!(rig.totals("cats").await.unwrap(), 0);
        let records = vec![record(CAT, 7, json!({"name": "Tom"}))];
        let batch = WriteBatch::new(AT, json!({}), records);
        rig.store.apply(batch).await.unwrap();

        // a write of the views says nothing of the objects made here, and loses nothing of them
        let (mark, state) = read_state(rig.store.as_ref()).await.unwrap();
        let mut control = state.control;
        control.revision += 1;
        let views = StateChange {
            id: "views".into(),
            expect_generation: mark.generation,
            expect_revision: mark.revision,
            put_rows: vec![],
            remove_rows: vec![],
            remove_entities: vec![],
            hashes: state.hashes,
            control,
            view_rows: mark.view_rows,
            at: AT.into(),
        };
        rig.store.write_state_change(views).await.unwrap();

        let rig = start(&rig.store).await.unwrap();
        assert_eq!(rig.totals("cats").await.unwrap(), 1);
        assert_eq!(rig.totals("things").await.unwrap(), 2);

        // both go: the one made here leaves no trace, the imported one is passed over from now on
        let removed = rig.change(REMOVE, &|s| remove(s, CAT)).await;
        let answer = json!({ "deleteOneObject": { "nameSingular": "cat" } });
        let edited = vec![(CAT.parse().unwrap(), 1)];
        assert_eq!(removed, ModelVerdict::Done { answer, edited });
        let removed = rig.change(REMOVE, &|s| remove(s, PART)).await;
        assert!(matches!(removed, ModelVerdict::Done { .. }), "{removed:?}");
        for rig in [&rig, &start(&rig.store).await.unwrap()] {
            assert!(rig.totals("cats").await.is_err());
            assert!(rig.totals("parts").await.is_err());
            assert_eq!(rig.totals("things").await.unwrap(), 2);
        }
        let row = read_workspace(rig.store.as_ref())
            .await
            .unwrap()
            .model
            .unwrap();
        assert_eq!((row.made.len(), row.removed.len()), (0, 1));
    });
}

#[test]
fn what_is_refused_is_refused_before_the_store() {
    run(async {
        let rig = rig().await;
        let before = rig.held().await;
        let named = |s: &State| rename(s, THING, "name", "title");
        let nobody = rig.change_as(RENAME, &Who(&["VIEWS"]), &named).await;
        let ModelVerdict::Refused { status: 200, body } = nobody else {
            panic!("{nobody:?}")
        };
        let extensions = &body["errors"][0]["extensions"];
        assert_eq!(extensions["subCode"], "PERMISSION_DENIED");
        assert_eq!(extensions["code"], "FORBIDDEN");

        let called = Arc::new(AtomicUsize::new(0));
        let counted = called.clone();
        let nothing = move |_: &State| -> Plan {
            counted.fetch_add(1, Ordering::SeqCst);
            panic!("planned")
        };
        for (query, why) in [
            ("mutation M($input: UpdateOneFieldMetadataInput!) { updateOneField(input: $input) { colour } }", "colour"),
            ("{ objects { edges { node { id } } } }", "not a mutation"),
            ("mutation M($input: DeleteOneFieldInput!) { a: deleteOneField(input: $input) { id } b: deleteOneField(input: $input) { id } }", ""),
        ] {
            unsupported(rig.change(query, &nothing).await, why);
        }
        assert_eq!(
            called.load(Ordering::SeqCst),
            0,
            "the document is judged before anything is planned"
        );

        type Case<'c> = (&'c str, Box<dyn Fn(&mut Plan) + Send + Sync>);
        let cases: Vec<Case<'_>> = vec![
            ("no rule takes it out", Box::new(|p| p.records.clear())),
            (
                "edited twice",
                Box::new(|p| p.records.push(p.records[0].clone())),
            ),
            (
                "were not imported",
                Box::new(|p| p.records.push(edit_of(CAT, vec![], vec![]))),
            ),
            (
                "and the object stays",
                Box::new(|p| p.records = vec![edit_of(THING, vec![Rule::RemoveAll], vec![])]),
            ),
            (
                "nothing of the state",
                Box::new(|p| p.state = StateEdit::default()),
            ),
            (
                "viewFilter",
                Box::new(|p| p.frames[0][0].collection = "viewFilter".into()),
            ),
            (
                "has no `type`",
                Box::new(|p| p.state.put_entities[0].1.retain(|key, _| key != "type")),
            ),
        ];
        for (why, spoil) in cases {
            let verdict = rig
                .change(RENAME, &|s| {
                    let mut plan = rename(s, THING, "name", "title");
                    spoil(&mut plan);
                    plan
                })
                .await;
            unsupported(verdict, why);
        }
        // a selection the answer cannot satisfy
        let query = "mutation M($input: UpdateOneFieldMetadataInput!) { updateOneField(input: $input) { id label } }";
        unsupported(rig.change(query, &named).await, "label");
        // the object goes and its records are forgotten
        let forgotten = |s: &State| Plan {
            records: vec![],
            ..remove(s, PART)
        };
        unsupported(rig.change(REMOVE, &forgotten).await, "its records stay");
        assert_eq!(rig.held().await, before);

        // a plan of nothing is answered and calls no store
        let same = |_: &State| Plan {
            state: StateEdit::default(),
            records: vec![],
            frames: vec![],
            answer: refer("Field", &field_id(THING, "name")),
        };
        let done = rig.change(RENAME, &same).await;
        assert!(
            matches!(&done, ModelVerdict::Done { answer, .. } if answer["updateOneField"]["called"] == "name")
        );
        assert_eq!(rig.held().await, before);
    });
}

#[test]
fn what_the_records_do_not_allow_fails_and_changes_nothing() {
    run(async {
        let rig = rig().await;
        let before = rig.held().await;
        let no_nulls = |s: &State| {
            let mut plan = rename(s, THING, "size", "width");
            let path = vec!["width".to_owned()];
            plan.records[0].conditions = vec![Condition::NoNulls { path }];
            plan
        };
        let failed = rig.change(RENAME, &no_nulls).await;
        let nulls = ModelRefusal::Nulls {
            object: THING.parse().unwrap(),
            condition: 0,
            ids: vec![Uuid::from_u128(2)],
        };
        assert_eq!(failed.told(), None, "the reference has words for it");
        assert_eq!(failed, ModelVerdict::Failed(nulls));

        let (edits, looks) = (1, 100);
        rig.store.set_model_limits(ModelLimits { edits, looks });
        let failed = rig
            .change(RENAME, &|s| rename(s, THING, "name", "title"))
            .await;
        let large = ModelRefusal::TooLarge {
            what: Budget::Edits,
            records: 2,
            limit: 1,
        };
        assert_eq!(failed, ModelVerdict::Failed(large));
        unsupported(failed, "edits 2 records, more than the 1");
        assert_eq!(rig.held().await, before);
        assert_eq!(rig.totals("things").await.unwrap(), 2);
    });
}

#[test]
fn what_a_commit_says_decides_what_is_served() {
    run(async {
        let title = |s: &State| rename(s, THING, "name", "title");
        for (fault, stored) in [
            (CommitFault::WithoutCommit, false),
            (CommitFault::AfterCommitRereadFails, true),
        ] {
            let rig = rig().await;
            let _stream = rig
                .streams
                .open_in("mine", "mine", WORKSPACE, false, "en")
                .unwrap();
            rig.store.inject_commit_fault(fault);
            let verdict = rig.change(RENAME, &title).await;
            let told = verdict.told().unwrap();
            assert_eq!(told["errors"][0]["extensions"]["code"], "eck_store_error");
            assert_eq!(
                matches!(verdict, ModelVerdict::Unknown(_)),
                stored,
                "{verdict:?}"
            );
            assert_eq!(rig.streams.open_count(), usize::from(!stored), "{fault:?}");
            // whatever was told, what is served is what is stored
            let name = if stored { "title" } else { "name" };
            let query = format!("{{ things {{ edges {{ node {{ {name} }} }} }} }}");
            assert!(rig.read(&query).await.is_ok(), "{fault:?}");
        }

        // a move is planned again, from the state read again
        let rig = rig().await;
        let planned = Arc::new(AtomicUsize::new(0));
        let (counted, store) = (planned.clone(), rig.store.clone());
        let moving = move |s: &State, times: usize| {
            if counted.fetch_add(1, Ordering::SeqCst) < times {
                store.inject_commit_fault(CommitFault::Conflict);
            }
            rename(s, THING, "name", "title")
        };
        let moved = rig.change(RENAME, &|s| moving(s, usize::MAX)).await;
        assert_eq!(moved, ModelVerdict::Moved);
        assert_eq!(
            moved.told().unwrap()["errors"][0]["extensions"]["code"],
            "eck_model_moved"
        );
        assert_eq!(planned.swap(0, Ordering::SeqCst), MAX_ATTEMPTS);
        let done = rig.change(RENAME, &|s| moving(s, 1)).await;
        assert!(matches!(done, ModelVerdict::Done { .. }), "{done:?}");
        assert_eq!(planned.load(Ordering::SeqCst), 2);
        assert_eq!(
            rig.store.events_after(0, 100).await.unwrap().len(),
            4,
            "edited once"
        );

        // a state that went stale is no move
        rig.store.mark_state_stale(AT, "a mutation").await.unwrap();
        let stale = rig.change(RENAME, &title).await;
        assert!(matches!(stale, ModelVerdict::Store(_)), "{stale:?}");
    });
}

#[test]
fn a_row_that_contradicts_the_definitions_is_not_served() {
    run(async {
        let [thing, cat]: [Uuid; 2] = [THING, CAT].map(|id| id.parse().unwrap());
        let row = ModelRow::default;
        let withheld = [(cat, ["name".to_owned()].into())].into();
        let cases = [
            (
                ModelRow {
                    made: [cat].into(),
                    ..row()
                },
                "do not have it",
            ),
            (
                ModelRow {
                    made: [thing].into(),
                    ..row()
                },
                "import mark lists it",
            ),
            (
                ModelRow {
                    removed: [thing].into(),
                    ..row()
                },
                "the definitions have it",
            ),
            (
                ModelRow {
                    removed: [cat].into(),
                    ..row()
                },
                "does not list it",
            ),
            (ModelRow { withheld, ..row() }, "do not have it"),
        ];
        for (row, why) in cases {
            let rig = rig().await;
            let (mark, state) = read_state(rig.store.as_ref()).await.unwrap();
            let mut control = state.control;
            control.revision += 1;
            let field = state
                .entities
                .into_iter()
                .find(|(kind, _, _)| kind == "Field");
            let change = ModelChange {
                id: "by hand".into(),
                at: AT.into(),
                actor: json!({}),
                expect: ModelExpected {
                    generation: mark.generation,
                    revision: mark.revision,
                    model_revision: mark.model_revision,
                },
                state: StateRows {
                    put_entities: field.into_iter().collect(),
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
                model: Some(row),
                tables: vec![],
                records: vec![],
            };
            rig.store.change_model(change).await.unwrap();
            let refused = start(&rig.store).await.err().unwrap();
            let refused = format!("{refused:#}");
            assert!(refused.contains(why), "{why}: {refused}");
            // and a gateway that was running answers nothing by it either
            assert!(rig.totals("things").await.is_err());
        }
    });
}
