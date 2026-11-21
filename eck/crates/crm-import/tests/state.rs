//! The state import (WP-062) against a mock of the reference that replays the committed recorded
//! answers (document 11), and a real embedded store: the requests asked, what is left out, what the
//! store holds, `--verify`, and a second import that changes nothing.

use std::path::PathBuf;

use async_trait::async_trait;
use crm_import::api::{ApiError, Endpoint, TwentyApi};
use crm_import::state::{fetch_state, import_state, verify_state, StateFiles};
use crm_state::query::{collect_fields, parse, pick_operation};
use crm_store::{read_state_mark, read_state_rows, Options, StandaloneStore};
use serde_json::{json, Value};

fn eck() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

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

/// Answers a request with the recorded answer of its root field (and id); an id that was not recorded
/// is answered `null`, as the reference answers a lookup that finds nothing.
struct Recorded {
    schema: crm_state::schema::Schema,
    /// The frontend's own `ObjectMetadataItems` with the answer recorded for it.
    frontend: (String, Value),
}

impl Recorded {
    fn new(schema: crm_state::schema::Schema) -> Recorded {
        let text =
            std::fs::read_to_string(eck().join("corpus/v2.59.3/01-navigation.jsonl")).unwrap();
        let record: Value = text
            .lines()
            .filter(|l| l.contains("\"ObjectMetadataItems\""))
            .map(|l| serde_json::from_str::<Value>(l).unwrap())
            .find(|r| r["request"]["body"]["operationName"] == "ObjectMetadataItems")
            .unwrap();
        let query = record["request"]["body"]["query"]
            .as_str()
            .unwrap()
            .to_string();
        Recorded {
            schema,
            frontend: (query, record["response"]["body"].clone()),
        }
    }
}

#[async_trait]
impl TwentyApi for Recorded {
    async fn post(
        &self,
        endpoint: Endpoint,
        query: &str,
        variables: Value,
    ) -> Result<Value, ApiError> {
        assert_eq!(endpoint, Endpoint::Metadata);
        if query == self.frontend.0 {
            return Ok(self.frontend.1.clone());
        }
        let doc = parse(query).unwrap();
        let op = pick_operation(&doc, None).unwrap();
        let roots = collect_fields(
            &self.schema,
            &op.fragments,
            &[op.selection],
            &self.schema.query,
        )
        .unwrap();
        assert_eq!(roots.len(), 1, "one root field per request");
        let field = roots[0].name.clone();
        let file = match variables
            .as_object()
            .and_then(|m| m.values().next())
            .and_then(Value::as_str)
        {
            Some(id) => format!("{field}.{id}.key.json"),
            None => format!("{field}.key.json"),
        };
        // a root asked in parts (`currentWorkspace`, WP-066): the operation is `FullCurrentWorkspace<Part>`, the answer is that part's
        // recorded one, and - the importer having asked for the entity's id with every part - it carries the id of the scalars part
        if field == "currentWorkspace" {
            let name = op.name.unwrap_or_default();
            let part = name
                .strip_prefix("FullCurrentWorkspace")
                .map(|rest| {
                    let mut c = rest.chars();
                    c.next()
                        .map(|f| f.to_lowercase().collect::<String>() + c.as_str())
                        .unwrap_or_default()
                })
                .unwrap_or_default();
            let dir = eck().join("contract/v2.59.3/non-record-state");
            let read = |f: String| -> Value {
                serde_json::from_str(&std::fs::read_to_string(dir.join(f)).unwrap()).unwrap()
            };
            let mut answer = read(format!("currentWorkspace.part-{part}.key.json"));
            let id = read("currentWorkspace.part-scalars.key.json".to_string())["data"]
                ["currentWorkspace"]["id"]
                .clone();
            answer["data"]["currentWorkspace"]["id"] = id;
            return Ok(answer);
        }
        let path = eck().join("contract/v2.59.3/non-record-state").join(file);
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(serde_json::from_str(&text).unwrap()),
            Err(_) => Ok(json!({"data": {field: null}})),
        }
    }
}

#[test]
fn the_state_is_imported_verified_and_imported_again_without_change() {
    run(async {
        let files = StateFiles::load(&eck()).unwrap();
        let api = Recorded::new(files.schema.clone());
        let store = StandaloneStore::in_memory(Options::default())
            .await
            .unwrap();

        let done = import_state(
            &api,
            &store,
            &files,
            "http://127.0.0.1:3411/some/path",
            "2026-11-20T10:00:00.000000Z",
            false,
        )
        .await
        .unwrap();
        assert!(done.fetch.failures.is_empty(), "{:?}", done.fetch.failures);
        let written = done.written.expect("written");
        assert!(written.created > 0 && written.updated == 0 && written.removed == 0);
        // the requests: the plain form of every root that needs no id, the listed form of `objects`, one per entity for the id fields
        let counts = done.fetch.state.entity_counts();
        let ids: usize = files
            .config
            .ids
            .iter()
            .filter(|i| files.config.root(&i.field).is_some_and(|r| r.import))
            .map(|i| counts.get(&i.entity).copied().unwrap_or(0))
            .sum();
        let plain = files
            .config
            .roots
            .iter()
            .filter(|r| r.import && !files.config.ids.iter().any(|i| i.field == r.field))
            .count();
        // a root asked in parts is one request per part (WP-066: `currentWorkspace`)
        let extra_parts: usize = files
            .config
            .roots
            .iter()
            .filter(|r| r.import && !r.parts.is_empty())
            .map(|r| r.parts.len() - 1)
            .sum();
        assert_eq!(
            done.fetch.requests,
            plain
                + extra_parts
                + files.config.forms.len()
                + ids
                + files.config.frontend_queries.len()
        );
        assert_eq!(
            done.fetch.per_field.get("objects"),
            Some(&2),
            "the plain form and the form the frontend asks"
        );
        assert_eq!(
            done.fetch.per_field.get("(frontend) ObjectMetadataItems"),
            Some(&1),
            "the frontend's own query"
        );
        // nothing that is never imported was asked for or kept
        assert!(done.fetch.left_out.iter().any(|l| l == "Webhook.secret"));
        assert!(done
            .fetch
            .left_out
            .iter()
            .any(|l| l == "Role.workspaceMembers"));
        assert!(done
            .fetch
            .left_out
            .iter()
            .any(|l| l == "root objectRecordCounts"));
        let (entities, roots) = read_state_rows(&store).await.unwrap();
        assert!(entities
            .iter()
            .all(|(_, _, doc)| !doc.contains("\"workspaceMembers\":")
                && !doc.contains("\"applicationTokenPair\":")));
        assert_eq!(entities.len(), done.fetch.state.entities.len());
        assert_eq!(roots.len(), done.fetch.state.roots.len());
        let mark = read_state_mark(&store).await.unwrap().unwrap();
        assert_eq!(
            mark.source, "http://127.0.0.1:3411",
            "the origin, never the path"
        );
        assert_eq!(mark.entities as usize, entities.len());
        assert!(mark.stale.is_none());

        // --verify: the same requests again, compared with the store
        let (_, verified) = verify_state(&api, &store, &files, false).await.unwrap();
        assert!(verified.is_clean(), "{:?}", verified.differences);
        assert_eq!(verified.entities_compared, entities.len());
        assert_eq!(verified.roots_compared, roots.len());

        // a second import changes nothing
        let again = import_state(
            &api,
            &store,
            &files,
            "http://127.0.0.1:3411",
            "2026-11-20T11:00:00.000000Z",
            false,
        )
        .await
        .unwrap()
        .written
        .unwrap();
        assert_eq!((again.created, again.updated, again.removed), (0, 0, 0));
        assert_eq!(again.unchanged, entities.len() + roots.len());
        let _ = fetch_state;
    });
}

#[test]
fn a_difference_is_found_by_verify() {
    run(async {
        let files = StateFiles::load(&eck()).unwrap();
        let api = Recorded::new(files.schema.clone());
        let store = StandaloneStore::in_memory(Options::default())
            .await
            .unwrap();
        import_state(
            &api,
            &store,
            &files,
            "http://127.0.0.1:3411",
            "2026-11-20T10:00:00.000000Z",
            false,
        )
        .await
        .unwrap();
        // the store changes behind the importer's back
        let (mut entities, roots) = read_state_rows(&store).await.unwrap();
        let victim = entities.iter_mut().find(|(t, _, _)| t == "Skill").unwrap();
        victim.2 = victim.2.replacen("\"name\":", "\"nome\":", 1);
        let mut import = crm_store::StateImport {
            entities,
            roots,
            reference: files.config.reference.clone(),
            source: "http://127.0.0.1:3411".into(),
            at: "2026-11-20T10:30:00.000000Z".into(),
            left_out: vec![],
        };
        import.entities.sort();
        crm_store::Store::replace_state(&store, import)
            .await
            .unwrap();
        let (_, verified) = verify_state(&api, &store, &files, false).await.unwrap();
        assert!(!verified.is_clean());
        assert_eq!(verified.differences.len(), 1, "{:?}", verified.differences);
        assert_eq!(verified.differences[0].0, "entity");
        assert!(verified.differences[0].1.starts_with("Skill/"));
    });
}
