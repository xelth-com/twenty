//! What a native write leaves behind (WP-073), over an in-memory store with the reference's own definitions: one transaction with the
//! record, and nothing at all when a part of it cannot be derived. The rule itself is tested in `effects.rs`, over the recordings.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use crm_core::classify::{
    classify, parse, Classification, ClassifyOptions, DEFAULT_MAX_ROOT_FIELDS,
};
use crm_core::metadata::{workspace_from_api_json, WorkspaceMetadata};
use crm_core::order::TextOrder;
use crm_exec::effects::EffectRules;
use crm_exec::{Caller, ExecError, Executor, Gate, Options, WriteSetup};
use crm_perm::{CallerKind, Computed, Intrinsics, ObjectPermissions};
use crm_store::{
    object_source, Change, IndexState, Options as StoreOptions, RecordKey, StandaloneStore, Store,
    WriteBatch,
};
use serde_json::{json, Value};

const KEY: &str = "50000000-0000-4000-8000-000000000001";
const PERSON: &str = "60000000-0000-4000-8000-000000000001";
const OTHER: &str = "60000000-0000-4000-8000-000000000002";
const COMPANY: &str = "60000000-0000-4000-8000-000000000003";
const NOTE: &str = "60000000-0000-4000-8000-000000000004";
const LINK: &str = "60000000-0000-4000-8000-000000000005";

fn recorded(name: &str) -> Value {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let file = folder
        .join("../../contract/v2.74.0/write-effects")
        .join(name);
    serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
}

struct Rig {
    store: Arc<dyn Store>,
    definitions: Value,
    workspace: WorkspaceMetadata,
    options: Options,
    setup: WriteSetup,
}

impl Rig {
    async fn new() -> Rig {
        let definitions = recorded("definitions.json");
        let workspace = workspace_from_api_json(&definitions).unwrap();
        let store = StandaloneStore::in_memory(StoreOptions::default()).await;
        let store: Arc<dyn Store> = Arc::new(store.unwrap());
        for object in workspace.objects() {
            let id = workspace.workspace_id();
            store.ensure_object(id, object.id).await.unwrap();
        }
        let state = recorded("state.json");
        let effects = EffectRules::new(&workspace, &state);
        let setup = WriteSetup::from_definitions(&definitions, effects).unwrap();
        Rig {
            options: Options {
                served: workspace.objects().iter().map(|o| o.id).collect(),
                text_order: TextOrder::Refuse,
                withheld: Default::default(),
                viewer_scoped: Default::default(),
                text_scan_max: crm_exec::TEXT_ORDER_SCAN_MAX,
                search_scan_max: crm_exec::SEARCH_SCAN_MAX,
                group_by_bytes_max: crm_exec::GROUP_BY_BYTES_MAX,
            },
            store,
            workspace,
            setup,
            definitions,
        }
    }

    async fn run(&self, query: &str) -> Result<Value, String> {
        self.run_as(query, None).await
    }

    /// As a member whose role allows `computed`; without it nobody is asked for rights.
    async fn run_as(&self, query: &str, computed: Option<&Computed>) -> Result<Value, String> {
        let intrinsics = Intrinsics::builtin().unwrap();
        let intrinsics = intrinsics.with_fields(&self.definitions);
        let text = |object: &Value, key: &str| object[key].as_str().unwrap().to_owned();
        let objects = self.definitions["objects"].as_array().unwrap().iter();
        let universal: HashMap<_, _> = objects
            .map(|o| {
                (
                    text(o, "id").parse().unwrap(),
                    text(o, "universalIdentifier"),
                )
            })
            .collect();
        let gate = computed.map(|computed| Gate {
            computed,
            enforcement: intrinsics.enforcement(),
            universal: &universal,
            caller: CallerKind::Session,
            audit: None,
        });
        let document = parse(query).unwrap();
        let options = ClassifyOptions {
            max_root_fields: DEFAULT_MAX_ROOT_FIELDS,
            record_derived_static_fields: &[],
        };
        let Classification::Records(request) = classify(&document, None, &self.workspace, &options)
        else {
            panic!("not a record request: {query}");
        };
        let executor = Executor {
            store: self.store.as_ref(),
            workspace: &self.workspace,
            options: &self.options,
            gate: gate.as_ref(),
        };
        let none = serde_json::Map::new();
        let result = if query.starts_with("mutation") {
            let caller = Caller::api_key(KEY, "a key");
            executor
                .execute_write(&self.setup, &request, &document, &none, &caller, None)
                .await
        } else {
            executor.execute(&request, &document, &none).await
        };
        match result {
            Ok(executed) if executed.errors.is_empty() => Ok(executed.data),
            Ok(executed) => Ok(json!({ "errors": executed.errors })),
            Err(ExecError::Unsupported(why)) => Err(why),
            Err(e) => panic!("{e}"),
        }
    }

    async fn write(&self, mutation: &str) -> Value {
        let answer = self.run(&format!("mutation {{ {mutation} }}")).await;
        let answer = answer.unwrap_or_else(|why| panic!("{mutation}: {why}"));
        assert!(answer.get("errors").is_none(), "{mutation}: {answer}");
        answer
    }

    /// Puts a row there as an import does: no rule looks at it, nothing follows from it.
    async fn put(&self, object: &str, id: &str, data: Value) {
        let object = self.workspace.object_by_name_singular(object).unwrap();
        let Value::Object(mut data) = data else {
            unreachable!()
        };
        data.insert("id".into(), id.into());
        let row = Change::Create {
            key: RecordKey {
                workspace: self.workspace.workspace_id(),
                object: object.id,
                id: id.parse().unwrap(),
            },
            data,
        };
        let batch = WriteBatch::new("2026-12-25T00:00:00.000000Z", json!({}), vec![row]);
        self.store.apply(batch).await.unwrap();
    }

    async fn rows(&self, object: &str) -> Vec<Value> {
        let object = self.workspace.object_by_name_singular(object).unwrap();
        let (source, bindings) = object_source(object.id);
        let statement = format!("SELECT data FROM {source} ORDER BY data.createdAt ASC LIMIT 100;");
        let found = self.store.read(&statement, bindings).await.unwrap();
        let rows = found[0].as_array().unwrap().iter();
        rows.map(|row| row["data"].clone()).collect()
    }

    /// The type and the person of every activity, in the order made.
    async fn activities(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .rows("timelineActivity")
            .await
            .iter()
            .map(|row| {
                let name = row["timelineActivityTypeSnapshot"]["name"]
                    .as_str()
                    .unwrap();
                let kind = &row["timelineActivityTypeSnapshot"]["id"];
                assert_eq!(&row["timelineActivityTypeId"], kind);
                let person = if row["targetPersonId"].is_null() {
                    ""
                } else {
                    " (person)"
                };
                format!("{name}{person}")
            })
            .collect();
        names.sort();
        names
    }

    async fn linked_note(&self) {
        self.write(&format!(
            r#"createPerson(data: {{id: "{PERSON}", name: {{firstName: "Ada"}}}}) {{ id }}"#
        ))
        .await;
        self.write(&format!(
            r#"createNote(data: {{id: "{NOTE}", title: "first"}}) {{ id }}"#
        ))
        .await;
        self.write(&format!(r#"createNoteTarget(data: {{id: "{LINK}", noteId: "{NOTE}", targetPersonId: "{PERSON}"}}) {{ id }}"#)).await;
    }

    async fn events(&self) -> Vec<crm_store::Event> {
        self.store.events_after(0, 1000).await.unwrap()
    }
}

fn run<F: std::future::Future<Output = ()> + Send + 'static>(future: F) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async move { tokio::spawn(future).await.unwrap() });
}

#[test]
fn a_link_an_update_and_a_soft_delete_write_the_timeline_with_the_record() {
    run(async {
        let rig = Rig::new().await;
        rig.linked_note().await;
        assert_eq!(
            rig.activities().await,
            [
                "noteLinked (person)",
                "recordCreated",
                "recordCreated (person)"
            ]
        );
        let batches: std::collections::HashSet<String> =
            rig.events().await.into_iter().map(|e| e.batch).collect();
        assert_eq!(batches.len(), 3, "a write and its activities are one batch");

        // a second update within ten minutes joins the first one's row
        for title in ["second", "third"] {
            rig.write(&format!(
                r#"updateNote(id: "{NOTE}", data: {{title: "{title}"}}) {{ id }}"#
            ))
            .await;
        }
        let rows = rig.rows("timelineActivity").await;
        let updated: Vec<&Value> = rows
            .iter()
            .filter(|row| row["timelineActivityTypeSnapshot"]["action"] == "updated")
            .collect();
        assert_eq!(updated.len(), 2, "the note's own row and its person's");
        for row in updated {
            assert_eq!(
                row["properties"]["diff"],
                json!({"title": {"before": "first", "after": "third"}})
            );
            assert_eq!(row["createdBy"]["context"], json!({ "apiKeyId": KEY }));
        }

        rig.write(&format!(r#"deleteNote(id: "{NOTE}") {{ id }}"#))
            .await;
        assert!(!rig.rows("noteTarget").await[0]["deletedAt"].is_null());
        assert!(rig
            .activities()
            .await
            .contains(&"noteUnlinked (person)".into()));
        rig.write(&format!(r#"restoreNote(id: "{NOTE}") {{ id }}"#))
            .await;
        assert!(rig.rows("noteTarget").await[0]["deletedAt"].is_null());
    });
}

#[test]
fn the_look_at_the_recent_activities_does_not_scan_the_timeline() {
    run(async {
        let rig = Rig::new().await;
        rig.linked_note().await;
        let (timeline, index) = rig.setup.effects.as_ref().unwrap().index().unwrap();
        while rig.store.ensure_index(timeline, &index).await.unwrap() != IndexState::Ready {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let (source, bindings) = object_source(timeline);
        let statement = format!(
            "SELECT record::id(id) AS id, rev, data FROM {source} WHERE data.targetPersonId IN ['{PERSON}'] AND data.createdAt > '2026-01-01T00:00:00.000Z' AND (data.deletedAt = NONE OR data.deletedAt = NULL) ORDER BY data.id ASC LIMIT 10 EXPLAIN;"
        );
        let plan = rig.store.read(&statement, bindings).await.unwrap();
        let plan = json!(plan).to_string();
        assert!(plan.contains("IndexScan"), "{plan}");
        rig.write(&format!(
            r#"updatePerson(id: "{PERSON}", data: {{jobTitle: "x"}}) {{ id }}"#
        ))
        .await;
        rig.write(&format!(
            r#"updatePerson(id: "{PERSON}", data: {{jobTitle: "y"}}) {{ id }}"#
        ))
        .await;
        let updated = rig.activities().await;
        let updated = updated
            .iter()
            .filter(|name| name.starts_with("recordUpdated"));
        assert_eq!(updated.count(), 1, "the second joined the first");
    });
}

#[test]
fn a_destroy_takes_and_empties_by_the_foreign_keys_and_says_so_in_the_event() {
    run(async {
        let rig = Rig::new().await;
        rig.linked_note().await;
        rig.write(&format!(
            r#"createCompany(data: {{id: "{COMPANY}", name: "a company"}}) {{ id }}"#
        ))
        .await;
        rig.write(&format!(
            r#"updatePerson(id: "{PERSON}", data: {{companyId: "{COMPANY}"}}) {{ id }}"#
        ))
        .await;
        let before = rig.rows("person").await[0].clone();
        rig.write(&format!(r#"destroyCompany(id: "{COMPANY}") {{ id }}"#))
            .await;
        let after = rig.rows("person").await[0].clone();
        assert!(after["companyId"].is_null());
        assert_eq!(after["updatedAt"], before["updatedAt"]);
        let events = rig.events().await;
        let last = events.last().unwrap();
        let of_batch: Vec<_> = events.iter().filter(|e| e.batch == last.batch).collect();
        assert_eq!(last.actor["byForeignKeyFrom"], 1);
        assert_eq!(of_batch[0].key.id.unwrap().to_string(), COMPANY);
        assert!(
            of_batch.len() >= 3,
            "the person's column and the company's activity"
        );

        rig.write(&format!(r#"destroyPerson(id: "{PERSON}") {{ id }}"#))
            .await;
        assert!(rig.rows("noteTarget").await.is_empty());
        assert_eq!(rig.rows("note").await.len(), 1);
        assert_eq!(rig.activities().await, ["recordCreated"], "the note's own");
    });
}

#[test]
fn what_an_activity_shows_goes_with_its_source_record() {
    run(async {
        let rig = Rig::new().await;
        rig.linked_note().await;
        rig.write(&format!(
            r#"updateNote(id: "{NOTE}", data: {{title: "second"}}) {{ id }}"#
        ))
        .await;
        let read = format!(
            r#"{{ timelineActivities(filter: {{targetPersonId: {{eq: "{PERSON}"}}, linkedRecordId: {{eq: "{NOTE}"}}}}) {{ edges {{ node {{ properties }} }} }} }}"#
        );
        let shown = rig.run(&read).await.unwrap().to_string();
        assert!(shown.contains("second"), "{shown}");
        // in the trash it is still there (`contract/v2.74.0/permissions/timeline-trash.json`)
        rig.write(&format!(r#"deleteNote(id: "{NOTE}") {{ id }}"#))
            .await;
        let shown = rig.run(&read).await.unwrap().to_string();
        assert!(shown.contains("second"), "{shown}");
        rig.write(&format!(r#"destroyNote(id: "{NOTE}") {{ id }}"#))
            .await;
        let shown = rig.run(&read).await.unwrap().to_string();
        assert!(
            !shown.contains("second") && shown.contains(r#""diff":{}"#),
            "{shown}"
        );
    });
}

#[test]
fn an_entry_about_a_message_or_an_event_is_shown_while_its_row_is_there() {
    run(async {
        let rig = Rig::new().await;
        let id = |object: usize, n: usize| format!("70000000-0000-4000-8000-0000000000{object}{n}");
        let sources = [
            ("message", "subject"),
            ("calendarEvent", "title"),
            ("messageThread", "subject"),
        ];
        for (at, (name, field)) in sources.into_iter().enumerate() {
            let object = rig.workspace.object_by_name_singular(name).unwrap();
            let (there, hidden) = (id(at, 1), id(at, 2));
            rig.put(name, &there, json!({ field: "now" })).await;
            for (n, source) in [(3, &there), (4, &hidden)] {
                let entry = json!({
                    "linkedObjectMetadataId": object.id.to_string(),
                    "linkedRecordId": source,
                    "properties": { "after": { field: "then" } },
                });
                rig.put("timelineActivity", &id(at, n), entry).await;
            }
        }
        // a role as every one is recorded: it reads these objects in part, and no rule over their rows is told
        let mut role = Computed {
            permission_flags: vec![],
            objects: rig
                .workspace
                .objects()
                .iter()
                .map(|object| ObjectPermissions {
                    object_id: object.id.to_string(),
                    can_create: false,
                    can_read: !sources
                        .iter()
                        .any(|(name, _)| *name == object.name_singular),
                    can_read_some: true,
                    can_update: false,
                    can_soft_delete: false,
                    can_destroy: false,
                    unreadable_fields: vec![],
                    uneditable_fields: vec![],
                    rule: None,
                })
                .collect(),
        };
        let read = |source: String| {
            format!(
                r#"{{ timelineActivities(filter: {{linkedRecordId: {{eq: "{source}"}}}}) {{ edges {{ node {{ properties }} }} }} }}"#
            )
        };
        let after = |answer: Result<Value, String>| {
            answer.unwrap()["timelineActivities"]["edges"][0]["node"]["properties"]["after"].clone()
        };
        for (at, (_, field)) in sources[..2].iter().enumerate() {
            let shown = rig.run_as(&read(id(at, 1)), Some(&role)).await;
            assert_eq!(after(shown), json!({ *field: "then" }));
            let hidden = rig.run_as(&read(id(at, 2)), Some(&role)).await;
            assert_eq!(after(hidden), json!({}));
        }
        // nothing says who reads a thread
        let thread = rig.run_as(&read(id(2, 1)), Some(&role)).await;
        assert!(thread.unwrap_err().contains("some records only"));

        // the role's own rights come first: a field it may not read, an object it may not read at all
        let message = rig.workspace.object_by_name_singular("message").unwrap();
        let subject = message.field_by_name("subject").unwrap().id.to_string();
        let of_message = role
            .objects
            .iter()
            .position(|o| o.object_id == message.id.to_string())
            .unwrap();
        role.objects[of_message].unreadable_fields = vec![subject];
        let shown = rig.run_as(&read(id(0, 1)), Some(&role)).await;
        assert_eq!(after(shown), json!({}));
        role.objects[of_message].unreadable_fields.clear();
        role.objects[of_message].can_read_some = false;
        let shown = rig.run_as(&read(id(0, 1)), Some(&role)).await;
        assert_eq!(after(shown), json!({}));
    });
}

#[test]
fn the_same_link_twice_is_answered_as_the_reference_answers_it() {
    run(async {
        let rig = Rig::new().await;
        rig.linked_note().await;
        let again = format!(
            r#"createNoteTarget(data: {{noteId: "{NOTE}", targetPersonId: "{PERSON}"}}) {{ id }}"#
        );
        let answer = rig.run(&format!("mutation {{ {again} }}")).await.unwrap();
        assert_eq!(
            answer["errors"][0]["message"],
            "A duplicate entry was detected: unique constraint noteTarget.IDX_UNIQUE_af63af1fe284f1d0475a1a2a64b was violated"
        );
        // the note's link is gone with the note, a live one took its place: the restore would bring the first one back beside it
        rig.write(&format!(r#"deleteNoteTarget(id: "{LINK}") {{ id }}"#))
            .await;
        rig.write(&again).await;
        let events = rig.events().await.len();
        let refused = rig
            .run(&format!(
                r#"mutation {{ restoreNote(id: "{NOTE}") {{ id }} }}"#
            ))
            .await;
        assert!(refused.unwrap_err().contains("noteTarget"));
        assert_eq!(rig.events().await.len(), events, "nothing was written");
    });
}

#[test]
fn the_timeline_never_keeps_a_title_that_was_withheld_from_the_import() {
    run(async {
        let rig = Rig::new().await;
        rig.linked_note().await;
        for (n, title) in [(6, crm_core::select::WITHHELD_MARKER), (7, "Kick-off")] {
            let id = format!("60000000-0000-4000-8000-00000000000{n}");
            rig.put("calendarEvent", &id, json!({ "title": title }))
                .await;
            let events = rig.events().await.len();
            let link = rig
                .run(&format!(
                    r#"mutation {{ createCalendarEventParticipant(data: {{calendarEventId: "{id}", personId: "{PERSON}"}}) {{ id }} }}"#
                ))
                .await;
            if title == "Kick-off" {
                link.unwrap();
                let named = rig.rows("timelineActivity").await;
                assert!(named
                    .iter()
                    .any(|row| row["linkedRecordCachedName"] == title));
            } else {
                assert!(link.unwrap_err().contains("withheld from the import"));
                assert_eq!(rig.events().await.len(), events, "nothing was written");
            }
        }
    });
}

#[test]
fn what_cannot_be_derived_is_refused_before_anything_is_written() {
    run(async {
        let mut rig = Rig::new().await;
        rig.write(&format!(r#"createPerson(data: {{id: "{OTHER}", emails: {{primaryEmail: "Ada@example.com"}}}}) {{ id }}"#)).await;
        let handle = json!({ "handle": "ada@example.com" });
        rig.put("messageParticipant", LINK, handle).await;
        let events = rig.events().await.len();
        for (mutation, why) in [
            (
                format!(r#"destroyPerson(id: "{OTHER}") {{ id }}"#),
                "participant",
            ),
            (
                r#"createPerson(data: {emails: {primaryEmail: "new@example.com", additionalEmails: ["ADA@example.com"]}}) { id }"#
                    .to_string(),
                "participant",
            ),
            (
                r#"createTimelineActivity(data: {}) { id }"#.to_string(),
                "timelineActivity",
            ),
        ] {
            let refused = rig.run(&format!("mutation {{ {mutation} }}")).await;
            let refused = refused.expect_err(&mutation);
            assert!(refused.contains(why), "{mutation}: {refused}");
        }
        rig.setup.effects = Err("no timeline activity types".into());
        let refused = rig
            .run(r#"mutation { createCompany(data: {name: "x"}) { id } }"#)
            .await;
        assert!(refused.unwrap_err().contains("workspace state"));
        assert_eq!(rig.events().await.len(), events, "nothing was written");
    });
}
