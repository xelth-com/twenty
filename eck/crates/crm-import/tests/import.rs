//! Executed tests of the importer against a mock Twenty and a real embedded
//! store: paging, writing, idempotence, rejections, objects the key may not
//! read, `--verify`; and the HTTP client against a small server.

use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use crm_core::document::present;
use crm_core::metadata::{
    workspace_from_api_json, WorkspaceMetadata, APPLICATIONS_QUERY, FIELDS_QUERY, OBJECTS_QUERY,
    WORKSPACE_QUERY,
};
use crm_import::api::{ApiError, Endpoint, HttpApi, RetryPolicy, Secret, TwentyApi};
use crm_import::empty_text::TextLeaf;
use crm_import::fetch::fetch_definitions;
use crm_import::hidden::{hidden_rows, refuse_hidden_rows, refuse_hidden_rows_of_the_mark};
use crm_import::import::{ImportContext, Outcome, Rejects};
use crm_import::mark::{describe_mark, write_mark, WITHHELD_MARKER};
use crm_import::verify::Findings;
use crm_import::{
    import_all, import_exit_code, imported_objects, objects_to_copy, parse_args, summary,
    verified_objects, verify_all, verify_exit_code, verify_report,
};
use crm_store::{read_import_mark, Options, StandaloneStore, Store};
use serde_json::{json, Value};
use uuid::Uuid;

/// The embedded store needs deep stacks; every test body runs as a task on
/// a runtime whose workers have 10 MiB (the store's own tests do the same).
fn run<F>(body: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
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

const WORKSPACE: &str = "20202020-1c25-4d02-bf25-6aeccf7ea419";
const NOTE: &str = "00000000-0000-4000-8000-000000000001";
const SECRET: &str = "00000000-0000-4000-8000-000000000002";

fn uuid(n: u64) -> String {
    format!("11111111-0000-4000-8000-{n:012}")
}

fn field(n: u64, object: &str, name: &str, field_type: &str, extra: Value) -> Value {
    let mut node = json!({
        "id": uuid(1000 + n),
        "universalIdentifier": uuid(1000 + n),
        "objectMetadataId": object,
        "name": name,
        "type": field_type,
        "isNullable": true,
        "isActive": true,
        "defaultValue": null,
        "options": null,
        "settings": null,
        "morphId": null,
        "relation": null,
        "morphRelations": null
    });
    if let Value::Object(extra) = extra {
        for (key, value) in extra {
            node[key.as_str()] = value;
        }
    }
    node
}

fn fields_of(object: &str, base: u64) -> Vec<Value> {
    vec![
        field(base, object, "id", "UUID", json!({"isNullable": false})),
        field(base + 1, object, "name", "TEXT", json!({})),
        field(base + 2, object, "createdAt", "DATE_TIME", json!({})),
        field(base + 3, object, "deletedAt", "DATE_TIME", json!({})),
        field(base + 4, object, "position", "POSITION", json!({})),
        field(base + 5, object, "fullName", "FULL_NAME", json!({})),
        field(
            base + 6,
            object,
            "company",
            "RELATION",
            json!({"settings": {"relationType": "MANY_TO_ONE", "joinColumnName": "companyId"},
                   "relation": {"type": "MANY_TO_ONE", "targetObjectMetadata": {"id": uuid(7)}, "targetFieldMetadata": {"id": uuid(8)}}}),
        ),
        field(
            base + 7,
            object,
            "tasks",
            "RELATION",
            json!({"settings": {"relationType": "ONE_TO_MANY"}}),
        ),
        field(base + 8, object, "searchVector", "TS_VECTOR", json!({})),
        field(base + 9, object, "attachments", "FILES", json!({})),
    ]
}

/// A mock of Twenty: two objects (`notes`, the key may read; `secrets`, it
/// may not), the notes' records held in a list the test can change.
struct MockTwenty {
    notes: Mutex<Vec<Value>>,
    page_requests: Mutex<Vec<(String, Value)>>,
    /// WP-052: per text leaf of the notes (`name`, `fullName.firstName`, `fullName.lastName`), the ids of the records
    /// that hold `''` in the reference, and those that hold null (every other record holds a value there).
    empties: Mutex<std::collections::HashMap<&'static str, Vec<String>>>,
    nulls: Mutex<std::collections::HashMap<&'static str, Vec<String>>>,
    /// Leaves whose question the API answers with an error (an operator it does not offer).
    unaskable: Mutex<Vec<&'static str>>,
    /// The questions asked about empty texts (the text of each query).
    questions: Mutex<Vec<String>>,
}

/// The three text leaves of the mock's notes, as the importer names them.
fn mock_leaves() -> Vec<(&'static str, TextLeaf)> {
    let leaf = |display: &'static str, path: &[&str]| {
        (
            display,
            TextLeaf {
                path: path.iter().map(|s| s.to_string()).collect(),
                display: display.to_string(),
            },
        )
    };
    vec![
        leaf("name", &["name"]),
        leaf("fullName.firstName", &["fullName", "firstName"]),
        leaf("fullName.lastName", &["fullName", "lastName"]),
    ]
}

impl MockTwenty {
    fn new(notes: Vec<Value>) -> Self {
        MockTwenty {
            notes: Mutex::new(notes),
            page_requests: Mutex::new(Vec::new()),
            empties: Mutex::new(Default::default()),
            nulls: Mutex::new(Default::default()),
            unaskable: Mutex::new(Vec::new()),
            questions: Mutex::new(Vec::new()),
        }
    }

    /// The answer to one of the importer's questions about empty texts: the records that satisfy the condition the
    /// query holds, as `{id}` nodes (a condition the mock does not know satisfies nobody).
    fn question(&self, query: &str, first: usize, after: &Value) -> Value {
        self.questions.lock().unwrap().push(query.to_string());
        let ids: Vec<String> = self
            .notes
            .lock()
            .unwrap()
            .iter()
            .map(|n| n["id"].as_str().unwrap().to_string())
            .collect();
        for (display, leaf) in mock_leaves() {
            let asked =
                query.contains(&leaf.empty_filter()) || query.contains(&leaf.non_null_filter());
            if asked && self.unaskable.lock().unwrap().contains(&display) {
                return json!({"errors": [{"message": format!("Field \"{display}\" does not offer this operator"), "extensions": {"code": "BAD_USER_INPUT"}}], "data": null});
            }
        }
        let mut matched: Vec<String> = Vec::new();
        for (display, leaf) in mock_leaves() {
            if query.contains(&leaf.empty_filter()) {
                if let Some(held) = self.empties.lock().unwrap().get(display) {
                    matched.extend(held.iter().cloned());
                }
            }
            if query.contains(&leaf.non_null_filter()) {
                // the nulls the test names; else every record shown "" here that the reference does not hold an `''` for
                let named = self.nulls.lock().unwrap().get(display).cloned();
                let nulls = named.unwrap_or_else(|| {
                    let empties = self
                        .empties
                        .lock()
                        .unwrap()
                        .get(display)
                        .cloned()
                        .unwrap_or_default();
                    self.notes
                        .lock()
                        .unwrap()
                        .iter()
                        .filter(|note| {
                            let mut shown: &Value = note;
                            for key in &leaf.path {
                                shown = &shown[key.as_str()];
                            }
                            (shown.is_null() || *shown == "")
                                && !empties.contains(&note["id"].as_str().unwrap().to_string())
                        })
                        .map(|note| note["id"].as_str().unwrap().to_string())
                        .collect()
                });
                matched.extend(ids.iter().filter(|id| !nulls.contains(id)).cloned());
            }
        }
        matched.sort();
        matched.dedup();
        let nodes: Vec<Value> = matched.iter().map(|id| json!({"id": id})).collect();
        json!({"data": {"notes": Self::connection(&nodes, first, after, Some(nodes.len()))}})
    }

    fn connection(nodes: &[Value], first: usize, after: &Value, total: Option<usize>) -> Value {
        let start = after
            .as_str()
            .and_then(|c| c.strip_prefix('c'))
            .and_then(|n| n.parse::<usize>().ok())
            .map_or(0, |n| n + 1);
        let end = (start + first).min(nodes.len());
        let slice = &nodes[start.min(nodes.len())..end];
        let edges: Vec<Value> = slice
            .iter()
            .enumerate()
            .map(|(i, node)| json!({"cursor": format!("c{}", start + i), "node": node}))
            .collect();
        let mut connection = json!({
            "pageInfo": {
                "hasNextPage": end < nodes.len(),
                "endCursor": if end > start { json!(format!("c{}", end - 1)) } else { Value::Null }
            },
            "edges": edges,
        });
        if let Some(total) = total {
            connection["totalCount"] = json!(total);
        }
        connection
    }
}

#[async_trait]
impl TwentyApi for MockTwenty {
    async fn post(
        &self,
        endpoint: Endpoint,
        query: &str,
        variables: Value,
    ) -> Result<Value, ApiError> {
        let after = variables.get("after").cloned().unwrap_or(Value::Null);
        match endpoint {
            Endpoint::Metadata => {
                if query == WORKSPACE_QUERY {
                    Ok(json!({"data": {"currentWorkspace": {"id": WORKSPACE}}}))
                } else if query == APPLICATIONS_QUERY {
                    Ok(json!({"data": {"findManyApplications": [
                        {"id": uuid(50), "universalIdentifier": "20202020-64aa-4b6f-b003-9c74b97cee20", "name": "Standard"}
                    ]}}))
                } else if query == OBJECTS_QUERY {
                    let objects = vec![
                        json!({"id": NOTE, "universalIdentifier": NOTE, "nameSingular": "note", "namePlural": "notes", "isActive": true, "isSystem": false, "isRemote": false, "applicationId": uuid(50)}),
                        json!({"id": SECRET, "universalIdentifier": SECRET, "nameSingular": "secret", "namePlural": "secrets", "isActive": true, "isSystem": false, "isRemote": false, "applicationId": uuid(50)}),
                    ];
                    let nodes: Vec<Value> = objects;
                    Ok(json!({"data": {"objects": Self::connection(&nodes, 200, &after, None)}}))
                } else if query == FIELDS_QUERY {
                    let mut nodes = fields_of(NOTE, 0);
                    nodes.extend(fields_of(SECRET, 100));
                    // Pages of 4, to see the cursor followed.
                    Ok(json!({"data": {"fields": Self::connection(&nodes, 4, &after, None)}}))
                } else {
                    panic!("an unexpected metadata query: {query}");
                }
            }
            Endpoint::Graphql => {
                let root: String = query
                    .trim_start_matches(|c| c != '{')
                    .trim_start_matches(['{', ' '])
                    .chars()
                    .take_while(|c| c.is_alphanumeric())
                    .collect();
                self.page_requests
                    .lock()
                    .unwrap()
                    .push((root.clone(), after.clone()));
                if root == "secrets" {
                    return Ok(json!({"errors": [{
                        "message": "Object permission denied for secrets",
                        "extensions": {"code": "FORBIDDEN"}
                    }], "data": null}));
                }
                assert_eq!(root, "notes");
                assert!(query.contains("deletedAt: {is: NOT_NULL}"));
                assert!(!query.contains("searchVector"));
                let first = query
                    .split("first: ")
                    .nth(1)
                    .and_then(|rest| rest.split(',').next())
                    .and_then(|n| n.trim().parse::<usize>().ok())
                    .expect("a page size");
                // the questions of WP-052 carry their condition in an `and`; the records' query in an `or`
                if query.contains("filter: {and:") {
                    return Ok(self.question(query, first, &after));
                }
                // The server adds a file's signed url even when it is not
                // selected (seen on the reference).
                let mut notes = self.notes.lock().unwrap().clone();
                for note in &mut notes {
                    if let Some(Value::Array(files)) = note.get_mut("attachments") {
                        for file in files {
                            file["url"] = json!("http://localhost/file/signed?token=abc");
                        }
                    }
                }
                Ok(json!({"data": {"notes":
                    Self::connection(&notes, first, &after, Some(notes.len()))}}))
            }
        }
    }
}

fn note(n: u64, name: Value) -> Value {
    json!({
        "id": uuid(n),
        "name": name,
        "createdAt": "2024-05-01T12:00:00.123Z",
        "deletedAt": if n == 3 { json!("2024-06-01T00:00:00.000Z") } else { Value::Null },
        "position": if n == 2 { json!(2.5) } else { json!(n) },
        "fullName": {"firstName": format!("First{n}"), "lastName": ""},
        "companyId": if n.is_multiple_of(2) { json!(uuid(900 + n)) } else { Value::Null },
        "attachments": [{"fileId": uuid(800 + n), "label": format!("file{n}.txt"), "extension": ".txt"}],
    })
}

fn notes(count: u64) -> Vec<Value> {
    (1..=count)
        .map(|n| note(n, json!(format!("note {n}"))))
        .collect()
}

async fn workspace_of(api: &dyn TwentyApi) -> WorkspaceMetadata {
    let document = fetch_definitions(api).await.expect("definitions");
    workspace_from_api_json(&document).expect("the model")
}

fn ctx<'a>(api: &'a dyn TwentyApi, store: &'a dyn Store, page: usize) -> ImportContext<'a> {
    ImportContext {
        api,
        store,
        workspace: Uuid::parse_str(WORKSPACE).unwrap(),
        page,
        at: "2026-11-19T10:00:00.000000Z".to_string(),
    }
}

async fn store() -> StandaloneStore {
    StandaloneStore::in_memory(Options::default())
        .await
        .expect("a store")
}

/// The definitions are paged through (the mock gives four fields a page) and
/// the model is what the mock holds.
async fn definitions_are_fetched_page_by_page() {
    let api = MockTwenty::new(notes(1));
    let document = fetch_definitions(&api).await.unwrap();
    assert_eq!(document["workspaceId"], WORKSPACE);
    assert_eq!(document["objects"].as_array().unwrap().len(), 2);
    assert_eq!(document["fields"].as_array().unwrap().len(), 20);
    let workspace = workspace_from_api_json(&document).unwrap();
    let note = workspace.object_by_name_singular("note").unwrap();
    assert_eq!(note.fields.len(), 10);
    assert!(note.is_standard_app);
}

/// A first import creates every record (the deleted one included), pages of
/// three over eight records make three pages, the bad record goes to the
/// rejects file with its id and the reason, and a second import leaves
/// everything alone.
async fn import_pages_creates_rejects_and_is_repeatable() {
    let mut records = notes(7);
    records.push(note(8, json!(8))); // a text field holding a number
    let api = MockTwenty::new(records);
    let workspace = workspace_of(&api).await;
    let store = store().await;
    let objects = objects_to_copy(&workspace, Some(&["notes".to_string()])).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let rejects_path = dir.path().join("rejected.jsonl");

    let mut rejects = Rejects::create(&rejects_path).unwrap();
    let reports = import_all(&ctx(&api, &store, 3), &objects, &mut rejects).await;
    let first = &reports[0];
    assert_eq!(first.outcome, Outcome::Done);
    assert_eq!((first.read, first.created, first.unchanged), (8, 7, 0));
    assert_eq!((first.replaced, first.rejected, first.pages), (0, 1, 3));
    assert_eq!(first.api_total, Some(8));
    assert_eq!(
        import_exit_code(&reports),
        1,
        "a rejection is a non-zero exit"
    );

    let rejected = std::fs::read_to_string(&rejects_path).unwrap();
    let lines: Vec<Value> = rejected
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["object"], "note");
    assert_eq!(lines[0]["id"], uuid(8));
    assert!(lines[0]["error"].as_str().unwrap().contains("name"));

    // What is stored: the canonical form, the deleted one too.
    let object = workspace.object_by_name_singular("note").unwrap();
    let rows =
        crm_import::import::stored_rows(&store, object.id, &(1..=8).map(uuid).collect::<Vec<_>>())
            .await
            .unwrap();
    assert_eq!(rows.len(), 7, "the rejected record was not written");
    let deleted = &rows[&uuid(3)];
    assert_eq!(deleted.data["deletedAt"], "2024-06-01T00:00:00.000000Z");
    assert_eq!(deleted.data["fullName"]["lastName"], Value::Null);
    assert_eq!(deleted.rev, 1);
    assert!(!deleted.data.contains_key("searchVector"));
    assert!(!deleted.data.contains_key("tasks"));
    // The signed url the server added is not stored.
    assert_eq!(
        deleted.data["attachments"],
        json!([{"fileId": uuid(803), "label": "file3.txt", "extension": ".txt"}])
    );
    assert_eq!(
        present(object, &deleted.data)["fullName"]["lastName"],
        json!("")
    );

    // The same import again changes nothing.
    let mut rejects = Rejects::discard();
    let reports = import_all(&ctx(&api, &store, 3), &objects, &mut rejects).await;
    let second = &reports[0];
    assert_eq!((second.read, second.created, second.unchanged), (8, 0, 7));
    assert_eq!((second.replaced, second.rejected), (0, 1));
    let rows = crm_import::import::stored_rows(&store, object.id, &[uuid(1)])
        .await
        .unwrap();
    assert_eq!(
        rows[&uuid(1)].rev,
        1,
        "an unchanged record is not rewritten"
    );
}

/// A record that differs is replaced at its current revision, the others are
/// left alone.
async fn a_changed_record_is_replaced() {
    let api = MockTwenty::new(notes(5));
    let workspace = workspace_of(&api).await;
    let store = store().await;
    let objects = objects_to_copy(&workspace, Some(&["note".to_string()])).unwrap();
    let mut rejects = Rejects::discard();
    import_all(&ctx(&api, &store, 60), &objects, &mut rejects).await;

    api.notes.lock().unwrap()[1] = note(2, json!("renamed"));
    let reports = import_all(&ctx(&api, &store, 60), &objects, &mut rejects).await;
    let r = &reports[0];
    assert_eq!(
        (r.created, r.unchanged, r.replaced, r.rejected),
        (0, 4, 1, 0)
    );
    assert_eq!(import_exit_code(&reports), 0);
    let object = workspace.object_by_name_singular("note").unwrap();
    let rows = crm_import::import::stored_rows(&store, object.id, &[uuid(2), uuid(1)])
        .await
        .unwrap();
    assert_eq!(rows[&uuid(2)].data["name"], "renamed");
    assert_eq!(rows[&uuid(2)].rev, 2);
    assert_eq!(rows[&uuid(1)].rev, 1);
}

/// An object the key may not read is listed, and the import goes on.
async fn an_object_the_key_may_not_read_is_listed_and_skipped() {
    let api = MockTwenty::new(notes(2));
    let workspace = workspace_of(&api).await;
    let store = store().await;
    let objects = objects_to_copy(&workspace, None).unwrap();
    assert_eq!(objects.len(), 2);
    let mut rejects = Rejects::discard();
    let reports = import_all(&ctx(&api, &store, 60), &objects, &mut rejects).await;
    let secrets = reports.iter().find(|r| r.object == "secrets").unwrap();
    assert!(matches!(&secrets.outcome, Outcome::NotReadable(why) if why.contains("permission")));
    let notes = reports.iter().find(|r| r.object == "notes").unwrap();
    assert_eq!((notes.outcome.clone(), notes.created), (Outcome::Done, 2));
    assert_eq!(
        import_exit_code(&reports),
        0,
        "not readable is not a failure"
    );
    let text = summary(&reports);
    assert!(text.contains("not readable: 1"), "{text}");
    assert!(text.contains("secrets"), "{text}");
    assert!(text.contains("1 objects imported"), "{text}");
}

/// A name that is no object, and an unknown one, are refused up front.
async fn object_names_are_checked() {
    let api = MockTwenty::new(vec![]);
    let workspace = workspace_of(&api).await;
    assert!(objects_to_copy(&workspace, Some(&["nope".to_string()])).is_err());
    let both = objects_to_copy(
        &workspace,
        Some(&["note".to_string(), "secrets".to_string()]),
    )
    .unwrap();
    assert_eq!(both.len(), 2);
}

/// `--verify`: clean after an import; then a changed value, a record the
/// store lacks and a record the API no longer shows are each reported.
async fn verify_compares_present_stored_with_the_api() {
    let api = MockTwenty::new(notes(6));
    let workspace = workspace_of(&api).await;
    let store = store().await;
    let objects = objects_to_copy(&workspace, Some(&["notes".to_string()])).unwrap();
    let mut rejects = Rejects::discard();
    import_all(&ctx(&api, &store, 4), &objects, &mut rejects).await;

    let mut findings = Findings::new(10);
    let results = verify_all(&api, &store, &objects, 4, &mut findings).await;
    assert_eq!(results[0].compared, 6);
    assert_eq!(
        verify_exit_code(&results),
        0,
        "{}",
        verify_report(&results, &findings)
    );
    assert!(findings.kept.is_empty());

    {
        let mut records = api.notes.lock().unwrap();
        records[0] = note(1, json!("changed after the import")); // a difference
        records.remove(5); // 6 is no longer shown: extra in the store
        records.push(note(7, json!("new"))); // missing in the store
    }
    let mut findings = Findings::new(10);
    let results = verify_all(&api, &store, &objects, 4, &mut findings).await;
    let r = &results[0];
    assert_eq!(r.compared, 5);
    assert_eq!(r.differences, 1);
    assert_eq!(r.missing_in_store, 1);
    assert_eq!(r.extra_in_store, 1);
    assert_eq!(verify_exit_code(&results), 1);
    let name = findings
        .kept
        .iter()
        .find(|d| d.key == "name")
        .expect("the name differs");
    assert_eq!(name.id, uuid(1));
    assert_eq!(name.stored, json!("note 1"));
    assert_eq!(name.api, json!("changed after the import"));
    let text = verify_report(&results, &findings);
    assert!(text.contains("note.name: 1"), "{text}");
    assert!(text.contains("note.<record>: 2"), "{text}");
}

/// WP-053: the mark carries the format of the import. A run that covers every object of the mark writes the current
/// format; a run on a few objects cannot vouch for the others and keeps the older format of a store that was not
/// imported anew; `--mark-only` (`replace`) says the store as a whole is current, which is how an older store is
/// re-marked without a re-import.
async fn the_mark_carries_the_import_format() {
    let api = MockTwenty::new(notes(2));
    let workspace = workspace_of(&api).await;
    let store = store().await;
    let all = objects_to_copy(&workspace, None).unwrap();
    let some = objects_to_copy(&workspace, Some(&["notes".to_string()])).unwrap();
    let mut rejects = Rejects::discard();
    import_all(&ctx(&api, &store, 3), &some, &mut rejects).await;
    let at = "2026-11-19T10:00:00.000000Z";
    let origin = "http://127.0.0.1:3411";
    let id = workspace.workspace_id();
    let fresh = write_mark(&store, id, origin, at, &all, false, None)
        .await
        .unwrap();
    assert_eq!(fresh.format, crm_store::IMPORT_FORMAT);
    assert!(
        fresh.objects.len() > some.len(),
        "the test needs an untouched object"
    );
    assert!(describe_mark(&fresh).contains(&format!("format {}", crm_store::IMPORT_FORMAT)));
    assert_eq!(
        read_import_mark(&store).await.unwrap().unwrap().format,
        crm_store::IMPORT_FORMAT
    );

    // a store marked before the format existed (it reads as format 1)
    let old = crm_store::ImportMark { format: 1, ..fresh };
    store.set_import_mark(&old).await.unwrap();
    // a run on one object cannot vouch for the rest: the older format stays
    let partial = write_mark(&store, id, origin, at, &some, false, None)
        .await
        .unwrap();
    assert_eq!(partial.format, 1);
    assert_eq!(read_import_mark(&store).await.unwrap().unwrap().format, 1);
    // a run over every object of the mark (a full import, a full --verify) writes the current format
    let whole = write_mark(&store, id, origin, at, &all, false, None)
        .await
        .unwrap();
    assert_eq!(whole.format, crm_store::IMPORT_FORMAT);
    // --mark-only: the objects it names replace the mark, and the format is the current one; what the mark held
    // (the viewer-scoped list) is kept
    let note = whole.objects[0].id;
    write_mark(&store, id, origin, at, &all, false, Some(&[note]))
        .await
        .unwrap();
    store
        .set_import_mark(&crm_store::ImportMark {
            format: 1,
            ..read_import_mark(&store).await.unwrap().unwrap()
        })
        .await
        .unwrap();
    let remarked = write_mark(&store, id, origin, at, &some, true, None)
        .await
        .unwrap();
    assert_eq!(remarked.format, crm_store::IMPORT_FORMAT);
    assert_eq!(remarked.viewer_scoped, [note]);
    assert_eq!(remarked.objects.len(), some.len());
}

tests!(
    the_mark_carries_the_import_format,
    definitions_are_fetched_page_by_page,
    import_pages_creates_rejects_and_is_repeatable,
    a_changed_record_is_replaced,
    an_object_the_key_may_not_read_is_listed_and_skipped,
    object_names_are_checked,
    verify_compares_present_stored_with_the_api,
    http_client_paces_retries_and_sends_the_key,
    the_import_mark_counts_the_store_and_lists_only_what_was_copied,
    verified_objects_are_the_clean_ones,
    an_empty_text_is_kept_apart_from_null_and_verified_field_by_field,
    a_text_the_api_will_not_be_asked_about_stays_null_and_is_listed,
    a_row_that_names_one_the_key_was_not_shown_refuses_the_import,
    the_mark_carries_the_viewer_scoped_objects,
);

/// The mark lists the objects that were copied (not the one the key could not
/// read), counts the store's rows (the soft-deleted one too), finds the field
/// that holds the reference's placeholder, keeps the other objects' entries
/// when asked to, and is replaced when the store was marked for another
/// workspace.
async fn the_import_mark_counts_the_store_and_lists_only_what_was_copied() {
    let mut records = notes(5);
    records[1]["name"] = json!(WITHHELD_MARKER);
    let api = MockTwenty::new(records);
    let workspace = workspace_of(&api).await;
    let store = store().await;
    let objects = objects_to_copy(&workspace, None).unwrap();
    assert_eq!(objects.len(), 2, "notes and secrets");
    let mut rejects = Rejects::discard();
    let reports = import_all(&ctx(&api, &store, 3), &objects, &mut rejects).await;
    assert_eq!(import_exit_code(&reports), 0);
    let copied = imported_objects(&objects, &reports);
    assert_eq!(
        copied.len(),
        1,
        "the object the key may not read is not copied"
    );
    let at = "2026-11-19T10:00:00.000000Z";
    let workspace_id = workspace.workspace_id();
    assert_eq!(read_import_mark(&store).await.unwrap(), None);

    let mark = write_mark(
        &store,
        workspace_id,
        "http://127.0.0.1:3411/some/path?x=1",
        at,
        &copied,
        false,
        None,
    )
    .await
    .unwrap();
    assert_eq!(mark.workspace, workspace_id);
    assert_eq!(mark.source, "http://127.0.0.1:3411");
    assert_eq!(mark.at, at);
    assert_eq!(mark.objects.len(), 1);
    assert_eq!(mark.objects[0].id, copied[0].id);
    assert_eq!(mark.objects[0].name, "note");
    assert_eq!(mark.objects[0].records, 5, "the soft-deleted record counts");
    assert_eq!(mark.objects[0].withheld, ["name"]);
    assert_eq!(read_import_mark(&store).await.unwrap(), Some(mark.clone()));
    assert!(describe_mark(&mark).contains("withheld"));

    // an import of other objects keeps this one in the mark ...
    let secrets: Vec<&crm_core::metadata::ObjectMetadata> = objects
        .iter()
        .copied()
        .filter(|object| object.name_singular == "secret")
        .collect();
    assert_eq!(secrets.len(), 1);
    let kept = write_mark(
        &store,
        workspace_id,
        "http://127.0.0.1:3411",
        at,
        &secrets,
        false,
        None,
    )
    .await
    .unwrap();
    assert_eq!(kept.objects.len(), 2);
    assert_eq!(
        kept.objects
            .iter()
            .find(|o| o.name == "secret")
            .unwrap()
            .records,
        0
    );
    assert_eq!(
        kept.objects
            .iter()
            .find(|o| o.name == "note")
            .unwrap()
            .records,
        5
    );
    // ... unless the mark is to be exactly these
    let replaced = write_mark(
        &store,
        workspace_id,
        "http://127.0.0.1:3411",
        at,
        &secrets,
        true,
        None,
    )
    .await
    .unwrap();
    assert_eq!(replaced.objects.len(), 1);
    // a mark of another workspace is never merged
    let other = Uuid::from_u128(77);
    let other_mark = write_mark(
        &store,
        other,
        "http://127.0.0.1:3411",
        at,
        &copied,
        false,
        None,
    )
    .await
    .unwrap();
    assert_eq!(other_mark.objects.len(), 1);
    assert_eq!(other_mark.workspace, other);
}

/// `--verify` marks the objects that were compared clean.
async fn verified_objects_are_the_clean_ones() {
    let api = MockTwenty::new(notes(4));
    let workspace = workspace_of(&api).await;
    let store = store().await;
    let objects = objects_to_copy(&workspace, None).unwrap();
    let mut rejects = Rejects::discard();
    import_all(&ctx(&api, &store, 3), &objects, &mut rejects).await;
    let mut findings = Findings::new(10);
    let results = verify_all(&api, &store, &objects, 3, &mut findings).await;
    assert_eq!(verify_exit_code(&results), 0);
    let clean = verified_objects(&objects, &results);
    assert_eq!(clean.len(), 1);
    assert_eq!(clean[0].name_singular, "note");
}

/// WP-052: the API shows `""` for an empty text and for a null; the reference's filters tell them apart, and the
/// store keeps what they say. Here `name` holds `''` in record 2 and null in record 3 (both shown `""`), `lastName`
/// holds `''` in records 1 and 4 and null in 2, 3 and 5. The second import changes nothing, `--verify` counts both
/// kinds per field and agrees, and a reference that says otherwise is a difference.
async fn an_empty_text_is_kept_apart_from_null_and_verified_field_by_field() {
    let mut records = notes(5);
    records[1]["name"] = json!(""); // 2: '' in the reference
    records[2]["name"] = json!(""); // 3: null in the reference, shown ""
    let api = MockTwenty::new(records);
    api.empties.lock().unwrap().insert("name", vec![uuid(2)]);
    api.empties
        .lock()
        .unwrap()
        .insert("fullName.lastName", vec![uuid(1), uuid(4)]);
    api.nulls.lock().unwrap().insert("name", vec![uuid(3)]);
    api.nulls
        .lock()
        .unwrap()
        .insert("fullName.lastName", vec![uuid(2), uuid(3), uuid(5)]);
    let workspace = workspace_of(&api).await;
    let store = store().await;
    let objects = objects_to_copy(&workspace, Some(&["notes".to_string()])).unwrap();
    let mut rejects = Rejects::discard();
    let reports = import_all(&ctx(&api, &store, 3), &objects, &mut rejects).await;
    assert_eq!(import_exit_code(&reports), 0);
    assert_eq!(
        reports[0].empty_text,
        [
            ("name".to_string(), 1),
            ("fullName.lastName".to_string(), 2)
        ]
    );
    assert!(reports[0].empty_text_unasked.is_empty());
    let object = workspace.object_by_name_singular("note").unwrap();
    let rows =
        crm_import::import::stored_rows(&store, object.id, &(1..=5).map(uuid).collect::<Vec<_>>())
            .await
            .unwrap();
    let name = |n: u64| rows[&uuid(n)].data["name"].clone();
    let last = |n: u64| rows[&uuid(n)].data["fullName"]["lastName"].clone();
    assert_eq!(
        name(2),
        json!(""),
        "the record the reference named holds ''"
    );
    assert_eq!(
        name(3),
        Value::Null,
        "shown \"\", but a null in the reference"
    );
    assert_eq!(name(1), json!("note 1"));
    assert_eq!(
        [last(1), last(2), last(3), last(4), last(5)],
        [json!(""), Value::Null, Value::Null, json!(""), Value::Null]
    );
    // what the API shows of the two is the same
    assert_eq!(present(object, &rows[&uuid(2)].data)["name"], json!(""));
    assert_eq!(present(object, &rows[&uuid(3)].data)["name"], json!(""));
    let text = summary(&reports);
    assert!(text.contains("notes.name: 1"), "{text}");
    assert!(text.contains("notes.fullName.lastName: 2"), "{text}");

    // the same import again changes nothing
    let reports = import_all(&ctx(&api, &store, 3), &objects, &mut rejects).await;
    assert_eq!(
        (
            reports[0].created,
            reports[0].unchanged,
            reports[0].replaced
        ),
        (0, 5, 0)
    );

    // --verify: the counts of '' and of null per field, the store against the reference
    let mut findings = Findings::new(10);
    let results = verify_all(&api, &store, &objects, 3, &mut findings).await;
    let report = verify_report(&results, &findings);
    assert_eq!(verify_exit_code(&results), 0, "{report}");
    assert!(
        report.contains(
            "notes.name: '' in the store 1, in the reference 1; null in the store 1, in the reference 1"
        ),
        "{report}"
    );
    assert!(
        report.contains(
            "notes.fullName.lastName: '' in the store 2, in the reference 2; null in the store 3, in the reference 3"
        ),
        "{report}"
    );
    assert!(report.contains("3 text fields checked"), "{report}");

    // a reference that holds a null where the store holds '' (it changed after the import)
    api.empties.lock().unwrap().insert("name", vec![]);
    api.nulls
        .lock()
        .unwrap()
        .insert("name", vec![uuid(2), uuid(3)]);
    let mut findings = Findings::new(10);
    let results = verify_all(&api, &store, &objects, 3, &mut findings).await;
    let report = verify_report(&results, &findings);
    assert_eq!(verify_exit_code(&results), 1, "{report}");
    assert!(report.contains("1 counts differ"), "{report}");
    assert!(report.contains("name (empty text, null)"), "{report}");
    assert!(verified_objects(&objects, &results).is_empty());
}

/// A text the API will not answer the question for (an operator it does not offer) is listed, stays null whatever
/// it is shown as, and the other fields are still kept apart; `--verify` lists it as not askable, not as a difference.
async fn a_text_the_api_will_not_be_asked_about_stays_null_and_is_listed() {
    let api = MockTwenty::new(notes(3));
    api.empties.lock().unwrap().insert("name", vec![uuid(1)]);
    api.empties
        .lock()
        .unwrap()
        .insert("fullName.lastName", vec![uuid(2)]);
    api.unaskable.lock().unwrap().push("fullName.firstName");
    let workspace = workspace_of(&api).await;
    let store = store().await;
    let objects = objects_to_copy(&workspace, Some(&["notes".to_string()])).unwrap();
    let mut rejects = Rejects::discard();
    let reports = import_all(&ctx(&api, &store, 3), &objects, &mut rejects).await;
    assert_eq!(reports[0].outcome, Outcome::Done);
    assert_eq!(reports[0].empty_text_unasked.len(), 1);
    assert_eq!(reports[0].empty_text_unasked[0].0, "fullName.firstName");
    assert_eq!(
        reports[0].empty_text,
        [
            ("name".to_string(), 1),
            ("fullName.lastName".to_string(), 1)
        ]
    );
    let text = summary(&reports);
    assert!(text.contains("notes.fullName.firstName"), "{text}");
    // the question was asked as one for the object first, and (it failed) leaf by leaf
    assert!(api.questions.lock().unwrap().len() >= 4);
    let mut findings = Findings::new(10);
    let results = verify_all(&api, &store, &objects, 3, &mut findings).await;
    let report = verify_report(&results, &findings);
    assert_eq!(results[0].empty_text.unchecked.len(), 1, "{report}");
    assert!(report.contains("1 not askable"), "{report}");
}

async fn a_row_that_names_one_the_key_was_not_shown_refuses_the_import() {
    let mut rows = notes(3);
    rows[0]["companyId"] = rows[1]["id"].clone();
    rows[2]["companyId"] = json!(uuid(404));
    let api = MockTwenty::new(rows);
    let workspace = workspace_of(&api).await;
    let store = store().await;
    let objects = objects_to_copy(&workspace, Some(&["notes".to_string()])).unwrap();
    import_all(&ctx(&api, &store, 3), &objects, &mut Rejects::discard()).await;

    let mut note = objects[0].clone();
    for field in note.fields.iter_mut().filter(|f| f.name == "company") {
        field
            .relation
            .as_mut()
            .expect("a relation")
            .target_object_id = Some(note.id);
    }
    let hidden = hidden_rows(&store, &[&note], &[]).await.unwrap();
    assert_eq!(hidden.len(), 1, "{hidden:?}");
    assert_eq!(
        (hidden[0].column.as_str(), hidden[0].missing),
        ("companyId", 2)
    );
    assert_eq!(hidden[0].example, uuid(404));
    let refusal = refuse_hidden_rows(&store, &[&note], &[])
        .await
        .unwrap_err()
        .to_string();
    assert!(refusal.starts_with("rows-hidden"), "{refusal}");
    // a row that names nothing: an attachment may belong to a message without the API saying so
    let mut attachment = objects[0].clone();
    attachment.fields.retain(|f| f.name != "company");
    refuse_hidden_rows(&store, &[&attachment], &[])
        .await
        .unwrap();
    attachment.name_singular = "attachment".into();
    let refusal = refuse_hidden_rows(&store, &[&attachment], &[])
        .await
        .unwrap_err()
        .to_string();
    assert!(refusal.starts_with("target-not-told: 3 "), "{refusal}");
    // a mark keeps the objects of an earlier run, so a later run of another object is checked against them too
    let id = workspace.workspace_id();
    let secret = workspace.object_by_id(SECRET.parse().unwrap()).unwrap();
    let mut pointing = objects[0].clone();
    for field in pointing.fields.iter_mut().filter(|f| f.name == "company") {
        field
            .relation
            .as_mut()
            .expect("a relation")
            .target_object_id = Some(secret.id);
    }
    refuse_hidden_rows_of_the_mark(&store, &workspace, &[&pointing], None)
        .await
        .unwrap();
    let at = "2026-12-24T10:00:00.000000Z";
    write_mark(&store, id, "http://x", at, &[secret], true, None)
        .await
        .unwrap();
    let refusal = refuse_hidden_rows_of_the_mark(&store, &workspace, &[&pointing], None)
        .await
        .unwrap_err()
        .to_string();
    assert!(
        refusal.contains("of secret named by note.companyId"),
        "{refusal}"
    );
    // rows that depend on who asks, and a target that was not imported, prove nothing
    assert!(hidden_rows(&store, &[&note], &[note.id])
        .await
        .unwrap()
        .is_empty());
    assert!(hidden_rows(&store, &objects, &[]).await.unwrap().is_empty());
}

/// WP-052: the mark carries the objects whose records depend on who asks, from the file the importer is given;
/// `None` keeps what the mark held, a mark without the key reads as an empty list, a file naming an object the
/// definitions do not have is refused.
async fn the_mark_carries_the_viewer_scoped_objects() {
    let api = MockTwenty::new(notes(2));
    let workspace = workspace_of(&api).await;
    let store = store().await;
    let objects = objects_to_copy(&workspace, Some(&["notes".to_string()])).unwrap();
    let mut rejects = Rejects::discard();
    import_all(&ctx(&api, &store, 3), &objects, &mut rejects).await;
    let at = "2026-11-19T10:00:00.000000Z";
    let workspace_id = workspace.workspace_id();
    let note = objects[0].id;

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("viewer-scope.json");
    let write = |value: Value| std::fs::write(&file, value.to_string()).unwrap();
    write(json!({"taken": "x", "viewer_scoped": [note.to_string(), note.to_string()]}));
    assert_eq!(
        crm_import::read_viewer_scoped(&file, &workspace).unwrap(),
        [note],
        "sorted and without repeats"
    );
    write(json!([note.to_string()]));
    assert_eq!(
        crm_import::read_viewer_scoped(&file, &workspace).unwrap(),
        [note]
    );
    write(json!({"viewer_scoped": [uuid(999)]}));
    let error = crm_import::read_viewer_scoped(&file, &workspace)
        .unwrap_err()
        .to_string();
    assert!(error.contains("no object of these definitions"), "{error}");
    write(json!({"viewer_scoped": ["nope"]}));
    assert!(crm_import::read_viewer_scoped(&file, &workspace).is_err());
    write(json!({"other": []}));
    assert!(crm_import::read_viewer_scoped(&file, &workspace).is_err());

    let origin = "http://127.0.0.1:3411";
    let written = write_mark(
        &store,
        workspace_id,
        origin,
        at,
        &objects,
        false,
        Some(&[note]),
    )
    .await
    .unwrap();
    assert_eq!(written.viewer_scoped, [note]);
    assert_eq!(
        read_import_mark(&store)
            .await
            .unwrap()
            .unwrap()
            .viewer_scoped,
        [note]
    );
    assert!(describe_mark(&written).contains("viewer-scoped objects (note)"));
    // a later run that is given no file keeps the list (also one that replaces the objects); an empty list clears it
    let kept = write_mark(&store, workspace_id, origin, at, &objects, false, None)
        .await
        .unwrap();
    assert_eq!(kept.viewer_scoped, [note]);
    let by_mark_only = write_mark(&store, workspace_id, origin, at, &objects, true, None)
        .await
        .unwrap();
    assert_eq!(by_mark_only.viewer_scoped, [note]);
    let cleared = write_mark(&store, workspace_id, origin, at, &objects, false, Some(&[]))
        .await
        .unwrap();
    assert!(cleared.viewer_scoped.is_empty());
    // the option parses, with and without --mark-only
    let config = parse_args(&args(&[
        "--from",
        "http://x:1",
        "--key-file",
        "k",
        "--to",
        "/s/store",
        "--viewer-scoped",
        "v.json",
    ]))
    .unwrap();
    assert_eq!(config.viewer_scoped.unwrap().to_str(), Some("v.json"));
    let config = parse_args(&args(&[
        "--mark-only",
        "--from",
        "http://x:1",
        "--to",
        "/s/store",
        "--objects",
        "a",
        "--viewer-scoped",
        "v.json",
    ]))
    .unwrap();
    assert!(config.viewer_scoped.is_some());
    let config = parse_args(&args(&[
        "--from",
        "http://x:1",
        "--key-file",
        "k",
        "--to",
        "/s/store",
    ]))
    .unwrap();
    assert!(config.viewer_scoped.is_none());
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

#[test]
fn mark_only_needs_named_objects_and_no_key() {
    let ok = parse_args(&args(&[
        "--mark-only",
        "--from",
        "http://x:1",
        "--to",
        "/s/store",
        "--objects",
        "person,company",
    ]))
    .unwrap();
    assert!(ok.mark_only && ok.key_file.is_none());
    assert_eq!(ok.objects.unwrap(), ["person", "company"]);
    // the store cannot tell an empty object from one the key could not read: the objects are named
    let error = parse_args(&args(&[
        "--mark-only",
        "--from",
        "http://x:1",
        "--to",
        "/s/store",
    ]))
    .unwrap_err();
    assert!(error.contains("--objects"), "{error}");
    let error = parse_args(&args(&[
        "--mark-only",
        "--verify",
        "--from",
        "http://x:1",
        "--to",
        "/s",
        "--objects",
        "a",
    ]))
    .unwrap_err();
    assert!(error.contains("--verify"), "{error}");
    // a normal run still needs the key
    let error = parse_args(&args(&["--from", "http://x:1", "--to", "/s/store"])).unwrap_err();
    assert!(error.contains("--key-file"), "{error}");
}

// ----------------------------------------------------------------------
// The HTTP client

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::Router;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

struct Served {
    calls: AtomicUsize,
    tokens: Mutex<Vec<String>>,
}

async fn serve() -> (String, Arc<Served>) {
    let state = Arc::new(Served {
        calls: AtomicUsize::new(0),
        tokens: Mutex::new(Vec::new()),
    });
    async fn handler(
        State(state): State<Arc<Served>>,
        headers: HeaderMap,
        body: String,
    ) -> (StatusCode, String) {
        let call = state.calls.fetch_add(1, Ordering::SeqCst);
        state.tokens.lock().unwrap().push(
            headers
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string(),
        );
        let query: Value = serde_json::from_str(&body).unwrap();
        match (call, query["query"].as_str().unwrap()) {
            (0, _) => (
                StatusCode::OK,
                r#"{"errors":[{"message":"Rate limit exceeded"}]}"#.to_string(),
            ),
            (1, _) => (StatusCode::SERVICE_UNAVAILABLE, "tunnel down".to_string()),
            (_, "{ refused }") => (
                StatusCode::BAD_REQUEST,
                r#"{"errors":[{"message":"nope","extensions":{"code":"BAD_USER_INPUT"}}]}"#
                    .to_string(),
            ),
            (_, "{ plain }") => (StatusCode::UNAUTHORIZED, "no".to_string()),
            _ => (StatusCode::OK, r#"{"data":{"ok":true}}"#.to_string()),
        }
    }
    let app = Router::new()
        .route("/graphql", post(handler))
        .route("/metadata", post(handler))
        .with_state(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{address}"), state)
}

/// A rate-limit answer and a 503 are asked again, the key travels as a
/// bearer token, a GraphQL error is an answer (also on HTTP 400), a bare 401
/// is an error that does not hold the key, and the window is kept.
async fn http_client_paces_retries_and_sends_the_key() {
    let (base, served) = serve().await;
    let key = "super-secret-key-value";
    let retry = RetryPolicy {
        connection_retries: 3,
        connection_delay: Duration::from_millis(5),
        rate_retries: 3,
        rate_delay: Duration::from_millis(5),
    };
    let api = HttpApi::new(
        &base,
        Secret::new(key),
        2,
        Duration::from_millis(300),
        retry,
    )
    .unwrap();

    let started = std::time::Instant::now();
    let answer = api
        .post(Endpoint::Graphql, "{ fine }", json!({}))
        .await
        .unwrap();
    assert_eq!(answer["data"]["ok"], true);
    assert_eq!(
        served.calls.load(Ordering::SeqCst),
        3,
        "rate limit, 503, ok"
    );
    assert!(served
        .tokens
        .lock()
        .unwrap()
        .iter()
        .all(|t| t == &format!("Bearer {key}")));
    // Three requests in a window that holds two: the third waited.
    assert!(started.elapsed() >= Duration::from_millis(250));
    assert_eq!(api.requests_sent(), 3);

    let refused = api
        .post(Endpoint::Metadata, "{ refused }", json!({}))
        .await
        .unwrap();
    assert_eq!(refused["errors"][0]["message"], "nope");

    let error = api
        .post(Endpoint::Graphql, "{ plain }", json!({}))
        .await
        .unwrap_err();
    assert!(matches!(error, ApiError::Status { status: 401, .. }));
    assert!(!error.to_string().contains(key));
    assert!(!format!("{:?}", Secret::new(key)).contains(key));

    // Nothing listens there: the retries run out and the error is a
    // transport error, without the key.
    let dead = HttpApi::new(
        "http://127.0.0.1:1",
        Secret::new(key),
        60,
        Duration::from_secs(60),
        RetryPolicy {
            connection_retries: 2,
            connection_delay: Duration::from_millis(5),
            rate_retries: 0,
            rate_delay: Duration::from_millis(5),
        },
    )
    .unwrap();
    let error = dead
        .post(Endpoint::Graphql, "{ x }", json!({}))
        .await
        .unwrap_err();
    assert!(matches!(error, ApiError::Transport(_)));
    assert_eq!(dead.requests_sent(), 3, "the first try and two more");
    assert!(!error.to_string().contains(key));
}
