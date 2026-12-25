//! The state import (WP-062) against a mock of the reference that replays the committed recorded
//! answers (document 11), and a real embedded store: the requests asked, what is left out, what the
//! store holds, `--verify`, and a second import that changes nothing.

use std::path::PathBuf;

use async_trait::async_trait;
use crm_import::api::{ApiError, Endpoint, TwentyApi};
use crm_import::state::{fetch_state, import_state, verify_state, StateFiles};
use crm_import::{parse_args, Locales};
use crm_state::locale::LocaleTexts;
use crm_state::query::{collect_fields, parse, pick_operation};
use crm_store::{read_state_locale, read_state_mark, read_state_rows, Options, StandaloneStore};
use serde_json::{json, Value};

fn eck() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// The release the checkout serves (`eck/REFERENCE_VERSION`): the test reads its contract files and its corpus.
fn release() -> String {
    std::fs::read_to_string(eck().join("REFERENCE_VERSION"))
        .unwrap()
        .trim()
        .to_string()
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
        let text = std::fs::read_to_string(
            eck().join(format!("corpus/{}/01-navigation.jsonl", release())),
        )
        .unwrap();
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
            let dir = eck().join(format!("contract/{}/non-record-state", release()));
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
        let path = eck()
            .join(format!("contract/{}/non-record-state", release()))
            .join(file);
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(serde_json::from_str(&text).unwrap()),
            Err(_) => Ok(json!({"data": {field: null}})),
        }
    }
}

#[test]
fn the_state_is_imported_verified_and_imported_again_without_change() {
    run(async {
        let files = StateFiles::load(&eck(), &release()).unwrap();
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
            &[],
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
            .map(|i| {
                // the views are rows now, not entities: counted from the rows
                counts.get(&i.entity).copied().unwrap_or_else(|| {
                    done.fetch
                        .state
                        .views
                        .rows
                        .keys()
                        .filter(|(k, _)| crm_state::viewstate::type_of(*k) == i.entity)
                        .count()
                })
            })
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
        let stored = read_state_rows(&store).await.unwrap();
        assert_eq!(stored.format, crm_state::viewstate::STATE_FORMAT);
        let (entities, roots) = (stored.entities.clone(), stored.roots.clone());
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
        assert_eq!(
            (mark.format, mark.revision),
            (crm_state::viewstate::STATE_FORMAT, 0)
        );
        assert_eq!(mark.view_rows as usize, stored.view_rows.len());
        assert!(!stored.view_rows.is_empty(), "the views are rows");
        assert!(stored
            .entities
            .iter()
            .all(|(t, _, _)| t != "View" && t != "ViewField"));
        assert!(mark.stale.is_none());

        // --verify: the same requests again, compared with the store
        let (_, verified) = verify_state(&api, &store, &files, false).await.unwrap();
        assert!(verified.is_clean(), "{:?}", verified.differences);
        assert_eq!(verified.entities_compared, entities.len());
        assert_eq!(verified.roots_compared, roots.len());
        assert_eq!(verified.view_rows_compared, stored.view_rows.len());

        // a second import changes nothing
        let again = import_state(
            &api,
            &store,
            &files,
            "http://127.0.0.1:3411",
            "2026-11-20T11:00:00.000000Z",
            &[],
            false,
        )
        .await
        .unwrap()
        .written
        .unwrap();
        assert_eq!((again.created, again.updated, again.removed), (0, 0, 0));
        // the entities, the roots, the view rows and the control row
        assert_eq!(
            again.unchanged,
            entities.len() + roots.len() + stored.view_rows.len() + 1
        );
        let _ = fetch_state;
    });
}

/// The recorded answers, where another locale shows the labels of the timeline activity types with its name before them, and no skill.
struct Speaking(Recorded);

#[async_trait]
impl TwentyApi for Speaking {
    async fn post(
        &self,
        endpoint: Endpoint,
        query: &str,
        variables: Value,
    ) -> Result<Value, ApiError> {
        self.0.post(endpoint, query, variables).await
    }

    async fn metadata_in(
        &self,
        locale: &str,
        query: &str,
        variables: Value,
    ) -> Result<Option<Value>, ApiError> {
        let mut answer = self.0.post(Endpoint::Metadata, query, variables).await?;
        if let Some(Value::Array(types)) = answer["data"].get_mut("timelineActivityTypes") {
            for t in types {
                t["label"] = json!(format!("{locale} {}", t["label"].as_str().unwrap()));
            }
        }
        if answer["data"].get("skills").is_some() {
            answer["data"]["skills"] = json!([]);
        }
        Ok(Some(answer))
    }
}

#[test]
fn the_other_locales_are_kept_as_what_differs() {
    run(async {
        let files = StateFiles::load(&eck(), &release()).unwrap();
        let api = Speaking(Recorded::new(files.schema.clone()));
        let store = StandaloneStore::in_memory(Options::default())
            .await
            .unwrap();
        let locales = ["de-DE".to_string(), "fr-FR".to_string()];
        let import = |locales: Vec<String>| {
            let (api, store, files) = (&api, &store, &files);
            async move {
                import_state(
                    api,
                    store,
                    files,
                    "http://127.0.0.1:3411",
                    "2026-11-20T10:00:00.000000Z",
                    &locales,
                    false,
                )
                .await
                .unwrap()
            }
        };
        let done = import(locales.to_vec()).await;
        assert!(done.fetch.failures.is_empty(), "{:?}", done.fetch.failures);
        let mark = read_state_mark(&store).await.unwrap().unwrap();
        assert_eq!(mark.locales, locales);
        let (generation, text) = read_state_locale(&store, "de-DE").await.unwrap().unwrap();
        assert_eq!(generation, mark.generation);
        let texts = LocaleTexts::from_text("de-DE", &text).unwrap();
        let state = &done.fetch.state;
        let counts = state.entity_counts();
        let (translated, unseen) = texts.counts();
        assert_eq!(translated, counts["TimelineActivityType"]);
        assert!(unseen >= counts["Skill"], "{unseen}");
        let (id, label) = state
            .entities
            .iter()
            .find(|(k, _)| k.type_name == "TimelineActivityType")
            .map(|(k, doc)| (k.id.clone(), doc["label"].as_str().unwrap().to_string()))
            .unwrap();
        assert_eq!(
            texts
                .text("TimelineActivityType", &id, "label", &label)
                .unwrap(),
            format!("de-DE {label}")
        );
        assert!(read_state_locale(&store, "it-IT").await.unwrap().is_none());
        let (_, verified) = verify_state(&api, &store, &files, false).await.unwrap();
        assert!(verified.is_clean(), "{:?}", verified.differences);
        assert_eq!(verified.locales_compared, 2);
        // an import without them leaves none behind
        import(vec![]).await;
        assert!(read_state_locale(&store, "de-DE").await.unwrap().is_none());
    });
}

#[test]
fn the_locales_of_an_import_are_all_of_them_unless_said() {
    let files = StateFiles::load(&eck(), &release()).unwrap();
    let of = |more: &[&str]| {
        let mut args = vec![
            "--state-only",
            "--from",
            "x",
            "--key-file",
            "k",
            "--to",
            "t",
        ];
        args.extend(more);
        let args: Vec<String> = args.into_iter().map(String::from).collect();
        parse_args(&args)
            .unwrap()
            .locales
            .of(&files.config.locales, "en")
    };
    assert_eq!(of(&[]).unwrap().len(), 34);
    assert_eq!(of(&["--locales", "none"]).unwrap(), Vec::<String>::new());
    assert_eq!(
        of(&["--locales", "de-DE, fr-FR"]).unwrap(),
        ["de-DE", "fr-FR"]
    );
    assert!(of(&["--locales", "de"]).is_err());
    assert!(of(&["--locales", "en"]).is_err());
    assert_eq!(
        Locales::All.of(&files.config.locales, "en").unwrap().len(),
        34
    );
}

#[test]
fn a_difference_is_found_by_verify() {
    run(async {
        let files = StateFiles::load(&eck(), &release()).unwrap();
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
            &[],
            false,
        )
        .await
        .unwrap();
        // the store changes behind the importer's back
        let mut stored = read_state_rows(&store).await.unwrap();
        let victim = stored
            .entities
            .iter_mut()
            .find(|(t, _, _)| t == "Skill")
            .unwrap();
        victim.2 = victim.2.replacen("\"name\":", "\"nome\":", 1);
        let import = crm_store::StateImport::from_stored(
            stored,
            files.config.reference.clone(),
            "http://127.0.0.1:3411".into(),
            "2026-11-20T10:30:00.000000Z".into(),
            vec![],
        );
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

/// The REST lists of the views as the reference serves them: `/rest/metadata/<route>?limit=N[&starting_after=<id>]`,
/// cursor pages ordered by id, `{pageInfo, totalCount, data}`; every row carries keys that are not keys of the flat row.
struct WithRest {
    inner: Recorded,
    rows: std::collections::BTreeMap<String, Vec<Value>>,
    /// Says `totalCount` is one more than the rows there are.
    lie_total: bool,
    calls: std::sync::Mutex<Vec<String>>,
}

#[async_trait]
impl TwentyApi for WithRest {
    async fn post(
        &self,
        endpoint: Endpoint,
        query: &str,
        variables: Value,
    ) -> Result<Value, ApiError> {
        self.inner.post(endpoint, query, variables).await
    }

    async fn rest_get(&self, path: &str) -> Result<Option<Value>, ApiError> {
        self.calls.lock().unwrap().push(path.to_string());
        let (route, query) = path
            .strip_prefix("/rest/metadata/")
            .and_then(|p| p.split_once('?'))
            .expect("a list route with a query");
        let param = |name: &str| {
            query
                .split('&')
                .find_map(|kv| kv.strip_prefix(&format!("{name}=")))
        };
        let limit: usize = param("limit").expect("a limit").parse().unwrap();
        let rows = self.rows.get(route).expect("a known route");
        let start = match param("starting_after") {
            Some(cursor) => rows.iter().position(|r| r["id"] == cursor).unwrap() + 1,
            None => 0,
        };
        let end = (start + limit).min(rows.len());
        let page = &rows[start..end];
        Ok(Some(json!({
            "pageInfo": {
                "hasNextPage": end < rows.len(),
                "hasPreviousPage": start > 0,
                "startCursor": page.first().map(|r| r["id"].clone()),
                "endCursor": page.last().map(|r| r["id"].clone()),
            },
            "totalCount": rows.len() + usize::from(self.lie_total && route == "views"),
            "data": page,
        })))
    }
}

/// The rows of the state a GraphQL-only import made, as the REST lists would serve them.
fn rest_of(state: &crm_state::norm::State) -> std::collections::BTreeMap<String, Vec<Value>> {
    let mut by_route: std::collections::BTreeMap<String, Vec<Value>> = Default::default();
    for kind in crm_state::viewstate::KINDS {
        by_route.entry(format!("{}s", kind.name())).or_default();
    }
    for r in state.to_stored().view_rows {
        // the items of the menu are among the stored rows; their import asks no list of REST
        let Some(rows) = by_route.get_mut(&format!("{}s", r.kind)) else {
            continue;
        };
        let mut row: Value = serde_json::from_str(&r.text).unwrap();
        // keys of the REST row that are not keys of the flat row (the id lists of the children)
        row["viewFieldIds"] = json!([]);
        row["navigationMenuItemIds"] = json!([]);
        rows.push(row);
    }
    for rows in by_route.values_mut() {
        rows.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    }
    by_route
}

#[test]
fn the_rest_lists_are_read_page_by_page_and_agree() {
    run(async {
        let files = StateFiles::load(&eck(), &release()).unwrap();
        let plain = fetch_state(&Recorded::new(files.schema.clone()), &files, false)
            .await
            .unwrap();
        assert!(plain.rest.is_empty(), "a mock with no REST routes");
        let api = WithRest {
            inner: Recorded::new(files.schema.clone()),
            rows: rest_of(&plain.state),
            lie_total: false,
            calls: Default::default(),
        };
        let with = fetch_state(&api, &files, false).await.unwrap();
        // every kind was listed, in pages of 60, to the end
        let n = |route: &str| api.rows[route].len();
        for (route, rows, pages) in &with.rest {
            assert_eq!(*rows, n(route), "{route}");
            assert_eq!(*pages, rows.div_ceil(60).max(1), "{route}");
        }
        assert_eq!(with.rest.len(), 6);
        assert!(
            api.calls
                .lock()
                .unwrap()
                .iter()
                .any(|c| c.contains("starting_after=")),
            "the list of the view fields needs more than one page"
        );
        // the REST rows agree with the GraphQL ones: no conflict that GraphQL alone had not, and the same rows
        assert_eq!(with.conflicts.len(), plain.conflicts.len());
        assert_eq!(
            with.state.to_stored().view_rows,
            plain.state.to_stored().view_rows
        );
        assert_eq!(
            with.requests,
            plain.requests + with.rest.iter().map(|r| r.2).sum::<usize>()
        );
    });
}

#[test]
fn a_disagreement_is_a_conflict_a_row_only_rest_has_stops_the_import_and_so_does_a_wrong_total() {
    run(async {
        let files = StateFiles::load(&eck(), &release()).unwrap();
        let plain = fetch_state(&Recorded::new(files.schema.clone()), &files, false)
            .await
            .unwrap();
        let rows = rest_of(&plain.state);
        let rig =
            |rows: std::collections::BTreeMap<String, Vec<Value>>, lie_total: bool| WithRest {
                inner: Recorded::new(files.schema.clone()),
                rows,
                lie_total,
                calls: Default::default(),
            };

        // a key both have, with another value: a conflict, the REST value is kept
        let mut changed = rows.clone();
        let name = changed["views"][0]["name"].clone();
        changed.get_mut("views").unwrap()[0]["name"] = json!("another name");
        let id = changed["views"][0]["id"].as_str().unwrap().to_string();
        let done = fetch_state(&rig(changed, false), &files, false)
            .await
            .unwrap();
        // against the view of `getViews` and against the one of `minimalMetadata`
        assert_eq!(done.conflicts.len(), plain.conflicts.len() + 2);
        let c = done
            .conflicts
            .iter()
            .find(|c| c.type_name == "View" && c.id == id && c.field == "name")
            .expect("the conflict is reported");
        assert_eq!(
            (c.first_path.as_str(), c.second_path.as_str()),
            ("REST", "GraphQL")
        );
        assert_eq!(c.first, json!("another name"));
        assert_eq!(c.second, name);

        // a row only REST has
        let mut extra = rows.clone();
        let view_id = extra["views"][0]["id"].clone();
        extra
            .get_mut("viewSorts")
            .unwrap()
            .push(json!({"id": "ffffffff-ffff-4fff-8fff-ffffffffffff", "viewId": view_id}));
        let why = match fetch_state(&rig(extra, false), &files, false).await {
            Err(e) => format!("{e:#}"),
            Ok(_) => panic!("the import of views must stop"),
        };
        assert!(why.contains("only the REST list has"), "{why}");

        // a total that is not what was read
        let why = match fetch_state(&rig(rows, true), &files, false).await {
            Err(e) => format!("{e:#}"),
            Ok(_) => panic!("the import must stop"),
        };
        assert!(why.contains("totalCount"), "{why}");
    });
}
