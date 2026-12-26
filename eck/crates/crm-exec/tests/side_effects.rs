//! What a native write leaves behind (WP-073), over an in-memory store with the reference's own definitions: one transaction with the
//! record, and nothing at all when a part of it cannot be derived. The rule itself is tested in `effects.rs`, over the recordings.

use std::path::PathBuf;
use std::sync::Arc;

use crm_core::classify::{
    classify, parse, Classification, ClassifyOptions, DEFAULT_MAX_ROOT_FIELDS,
};
use crm_core::metadata::{workspace_from_api_json, WorkspaceMetadata};
use crm_core::order::TextOrder;
use crm_exec::effects::EffectRules;
use crm_exec::{Caller, ExecError, Executor, Options, WriteSetup};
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
        }
    }

    async fn run(&self, query: &str) -> Result<Value, String> {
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
            gate: None,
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
        let event = rig.workspace.object_by_name_singular("calendarEvent");
        for (n, title) in [(6, crm_core::select::WITHHELD_MARKER), (7, "Kick-off")] {
            let id = format!("60000000-0000-4000-8000-00000000000{n}");
            let Value::Object(data) = json!({ "id": id, "title": title }) else {
                unreachable!()
            };
            let held = WriteBatch::new(
                "2026-12-25T00:00:00.000000Z",
                json!({}),
                vec![Change::Create {
                    key: RecordKey {
                        workspace: rig.workspace.workspace_id(),
                        object: event.unwrap().id,
                        id: id.parse().unwrap(),
                    },
                    data,
                }],
            );
            rig.store.apply(held).await.unwrap();
            let events = rig.events().await.len();
            let link = rig
                .run(&format!(
                    r#"mutation {{ createCalendarEventTarget(data: {{calendarEventId: "{id}", targetPersonId: "{PERSON}"}}) {{ id }} }}"#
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
        let participant = rig.workspace.object_by_name_singular("messageParticipant");
        let Value::Object(data) = json!({ "id": LINK, "handle": "ada@example.com" }) else {
            unreachable!()
        };
        let held = WriteBatch::new(
            "2026-12-25T00:00:00.000000Z",
            json!({}),
            vec![Change::Create {
                key: RecordKey {
                    workspace: rig.workspace.workspace_id(),
                    object: participant.unwrap().id,
                    id: LINK.parse().unwrap(),
                },
                data,
            }],
        );
        rig.store.apply(held).await.unwrap();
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
