//! The state import (WP-062) against a mock of the reference that replays the committed recorded
//! answers (document 11), and a real embedded store: the requests asked, what is left out, what the
//! store holds, `--verify`, and a second import that changes nothing.

use std::collections::HashMap;
use std::path::PathBuf;

use async_trait::async_trait;
use crm_import::api::{ApiError, Endpoint, TwentyApi};
use crm_import::fill::{fill_definitions, fill_exit_code, fill_report};
use crm_import::state::{fetch_state, import_state, verify_state, StateFiles};
use crm_state::query::{collect_fields, parse, pick_operation, FragDef, Sel};
use crm_state::schema::{Schema, TypeRef};
use crm_store::{read_state, read_state_mark, read_state_rows, Options, StandaloneStore};
use serde_json::{json, Value};
use surrealdb::engine::local::SurrealKv;
use surrealdb::Surreal;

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
    /// What the paged `fields` query answers: the listed fields and the branches of the morph relations.
    fields: Vec<Value>,
}

/// The nodes of `FIELDS_QUERY` that fit a recorded listing. The branches are in no recording: what their head does not
/// say of them is made up.
fn paged_fields(listing: &Value) -> Vec<Value> {
    let ends = |value: &Value, names: &[&str]| {
        if value.is_null() {
            return Value::Null;
        }
        let mut out = json!({ "type": value["type"] });
        for name in names {
            out[*name] = json!({ "id": value[*name]["id"] });
        }
        out
    };
    const TARGET: [&str; 2] = ["targetObjectMetadata", "targetFieldMetadata"];
    const SOURCE: [&str; 3] = ["sourceFieldMetadata", TARGET[0], TARGET[1]];
    let mut out = Vec::new();
    for edge in listing["data"]["objects"]["edges"].as_array().unwrap() {
        let object = &edge["node"];
        for field in object["fieldsList"].as_array().unwrap() {
            let entries = field["morphRelations"].as_array();
            let node = |id: &Value, name: &Value, settings: &Value| {
                json!({ "id": id, "universalIdentifier": id, "name": name, "type": field["type"],
                    "isNullable": field["isNullable"], "isUnique": field["isUnique"],
                    "isActive": field["isActive"], "isSystem": field["isSystem"],
                    "defaultValue": field["defaultValue"], "options": field["options"],
                    "settings": settings, "morphId": field["morphId"], "objectMetadataId": object["id"],
                    "relation": null, "morphRelations": null })
            };
            let mut listed = node(&field["id"], &field["name"], &field["settings"]);
            listed["universalIdentifier"] = field["universalIdentifier"].clone();
            listed["relation"] = ends(&field["relation"], &TARGET);
            listed["morphRelations"] = entries.map_or(field["morphRelations"].clone(), |entries| {
                entries.iter().map(|entry| ends(entry, &SOURCE)).collect()
            });
            out.push(listed);
            for entry in entries.into_iter().flatten() {
                let name = json!(format!("branch{}", out.len()));
                let settings = json!({ "relationType": entry["type"] });
                let mut tail = node(&entry["sourceFieldMetadata"]["id"], &name, &settings);
                tail["relation"] = ends(entry, &TARGET);
                out.push(tail);
            }
        }
    }
    out.sort_by_key(|field| std::cmp::Reverse(field["id"].as_str().unwrap().to_owned()));
    out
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
        let answer = record["response"]["body"].clone();
        Recorded {
            schema,
            fields: paged_fields(&answer),
            frontend: (query, answer),
        }
    }
}

/// `answer`, the frontend's, with every key `selections` ask: one the frontend does not ask is as in `known`, or null.
fn complete(
    schema: &Schema,
    fragments: &HashMap<&str, &FragDef>,
    ty: &TypeRef,
    selections: &[&Sel],
    answer: Option<&Value>,
    known: Option<&Value>,
) -> Value {
    let Some(value) = answer.or(known).filter(|value| !value.is_null()) else {
        return Value::Null;
    };
    match ty {
        TypeRef::NonNull(ty) => complete(schema, fragments, ty, selections, answer, known),
        TypeRef::List(ty) => {
            let id = |item: &Value| item.pointer("/node/id").or(item.get("id")).cloned();
            let known: Vec<&Value> = known
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .collect();
            let items = value.as_array().unwrap().iter().map(|item| {
                let same = known
                    .iter()
                    .find(|other| id(item).is_some() && id(other) == id(item));
                complete(schema, fragments, ty, selections, Some(item), same.copied())
            });
            items.collect()
        }
        TypeRef::Named(name) if schema.kind(name).unwrap().is_composite() => {
            let concrete = value["__typename"].as_str().unwrap_or(name);
            let mut out = serde_json::Map::new();
            for field in collect_fields(schema, fragments, selections, concrete).unwrap() {
                let inner = match schema.field(concrete, &field.name) {
                    Some(definition) => complete(
                        schema,
                        fragments,
                        &definition.ty,
                        &field.selections,
                        answer.and_then(|value| value.get(&field.name)),
                        known.and_then(|value| value.get(&field.name)),
                    ),
                    None => json!(concrete),
                };
                out.insert(field.name, inner);
            }
            Value::Object(out)
        }
        TypeRef::Named(_) => value.clone(),
    }
}

/// What `complete` left null of an object or a field that `known` has elsewhere: the reference never says two things of one.
fn tell(value: &mut Value, known: &HashMap<&str, &Value>) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(|item| tell(item, known)),
        Value::Object(map) => {
            let node = map
                .get("id")
                .and_then(Value::as_str)
                .and_then(|id| known.get(id));
            for (key, value) in map.iter_mut() {
                if !value.is_null() {
                    tell(value, known);
                } else if let Some(told) = node.and_then(|node| node.get(key)) {
                    if !matches!(key.as_str(), "relation" | "morphRelations") {
                        *value = told.clone();
                    }
                }
            }
        }
        _ => {}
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
        if query == crm_core::metadata::FIELDS_QUERY {
            let from = variables["after"]
                .as_str()
                .map_or(0, |cursor| cursor.parse::<usize>().unwrap());
            let to = (from + 200).min(self.fields.len());
            let edges: Vec<Value> = self.fields[from..to]
                .iter()
                .map(|node| json!({ "node": node }))
                .collect();
            return Ok(json!({ "data": { "fields": { "edges": edges, "pageInfo": {
                "hasNextPage": to < self.fields.len(), "endCursor": to.to_string() } } } }));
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
        // the page of 1000 is recorded in the frontend's selection only; the plain form is a page of 10
        if field == "objects" && !roots[0].field.arguments.is_empty() {
            let path = format!("contract/{}/non-record-state/objects.key.json", release());
            let plain: Value =
                serde_json::from_str(&std::fs::read_to_string(eck().join(path)).unwrap()).unwrap();
            let mut all = complete(
                &self.schema,
                &op.fragments,
                &self.schema.field(&self.schema.query, "objects").unwrap().ty,
                &roots[0].selections,
                Some(&self.frontend.1["data"]["objects"]),
                Some(&plain["data"]["objects"]),
            );
            let nodes = self.frontend.1["data"]["objects"]["edges"]
                .as_array()
                .unwrap();
            let known = nodes
                .iter()
                .map(|edge| &edge["node"])
                .chain(&self.fields)
                .map(|node| (node["id"].as_str().unwrap(), node))
                .collect();
            tell(&mut all, &known);
            return Ok(json!({ "data": { "objects": all } }));
        }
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
                + 5
        );
        assert_eq!(
            done.fetch.per_field.get("(paged) fields"),
            Some(&5),
            "944 fields in pages of 200, the branches of the morph relations among them"
        );
        assert_eq!(done.fetch.state.entity_counts().get("MorphTail"), Some(&82));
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
        let mut row: Value = serde_json::from_str(&r.text).unwrap();
        // keys of the REST row that are not keys of the flat row (the id lists of the children)
        row["viewFieldIds"] = json!([]);
        row["navigationMenuItemIds"] = json!([]);
        by_route.get_mut(&format!("{}s", r.kind)).unwrap().push(row);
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

/// The `definitions.json` a records import of the mock would have written.
fn definitions(state: &crm_state::norm::State, api: &Recorded) -> Value {
    let mut file = state.definitions_document().unwrap();
    file["fields"] = json!(api.fields);
    file
}

/// A store whose state is of format 4: what an import of today writes, without the branches.
async fn store_of_format_4(path: &std::path::Path, import: crm_store::StateImport) {
    let store = StandaloneStore::open(path, Options::default())
        .await
        .unwrap();
    crm_store::Store::replace_state(&store, import)
        .await
        .unwrap();
    drop(store);
    crm_store::wait_until_closed(path).await.unwrap();
    {
        let db = Surreal::new::<SurrealKv>(path.to_path_buf()).await.unwrap();
        db.use_ns("eck").use_db("crm").await.unwrap();
        db.query(
            "LET $tails = (SELECT count() FROM crm_state_entity WHERE type_name = 'MorphTail' GROUP ALL)[0].count; \
             DELETE crm_state_entity WHERE type_name = 'MorphTail'; \
             UPDATE crm_state_mark:current SET data.format = 4, data.revision = 7, data.entities -= $tails;",
        )
        .await
        .unwrap()
        .check()
        .unwrap();
    }
    crm_store::wait_until_closed(path).await.unwrap();
}

#[test]
fn a_state_of_format_4_is_filled_from_the_file_and_keeps_every_row() {
    run(async {
        let files = StateFiles::load(&eck(), &release()).unwrap();
        let api = Recorded::new(files.schema.clone());
        let fetched = fetch_state(&api, &files, false).await.unwrap().state;
        let file = definitions(&fetched, &api);
        let import = crm_store::StateImport::from_stored(
            fetched.to_stored(),
            "Twenty test".into(),
            "http://127.0.0.1:3411".into(),
            "2026-11-20T10:00:00.000000Z".into(),
            vec!["Webhook.secret".into()],
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store");
        store_of_format_4(&path, import).await;
        let store = StandaloneStore::open_existing(&path, Options::default())
            .await
            .unwrap();
        let before = read_state(&store).await.unwrap();
        assert_eq!((before.0.format, before.1.format), (4, 4));
        let refused = crm_state::norm::State::from_stored(before.1.clone())
            .unwrap_err()
            .to_string();
        assert!(refused.contains("--fill-definitions"), "{refused}");

        // a file that says something else: named, and nothing is written
        let mut other = file.clone();
        let changed = other["fields"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|field| field["type"] == "TEXT")
            .unwrap();
        changed["settings"] = json!({ "changed": true });
        let at = "2026-12-25T10:00:00.000000Z";
        let filled = fill_definitions(&store, &other, at).await.unwrap();
        assert!(filled.written.is_none());
        assert_eq!(fill_exit_code(&filled), 1);
        let report = fill_report(&filled);
        assert!(
            report.contains(".settings: file {\"changed\":true}")
                && report.contains("nothing written"),
            "{report}"
        );
        let mut short = file.clone();
        short["fields"].as_array_mut().unwrap().remove(0);
        let why = fill_definitions(&store, &short, at).await.unwrap_err();
        assert!(why.to_string().contains("does not hold the field"), "{why}");
        assert_eq!(read_state(&store).await.unwrap(), before);

        let filled = fill_definitions(&store, &file, at).await.unwrap();
        assert_eq!(fill_exit_code(&filled), 0, "{}", fill_report(&filled));
        let written = filled.written.unwrap();
        assert_eq!(
            (written.created, written.updated, written.removed),
            (82, 0, 0)
        );
        assert_eq!(
            written.last_seq - written.first_seq + 1,
            82,
            "an event for each branch, none else"
        );
        let (mark, mut rows) = read_state(&store).await.unwrap();
        assert_eq!(
            (mark.format, mark.revision),
            (crm_state::viewstate::STATE_FORMAT, 7)
        );
        assert_eq!(mark.entities, before.0.entities + 82);
        assert_eq!(
            (&mark.source, &mark.left_out),
            (&before.0.source, &before.0.left_out)
        );
        assert_eq!(mark.at, at);
        let state = crm_state::norm::State::from_stored(rows.clone()).unwrap();
        assert_eq!(
            state.definitions_document().unwrap().to_string(),
            file.to_string()
        );
        rows.entities.retain(|(kind, _, _)| kind != "MorphTail");
        rows.format = 4;
        assert_eq!(rows, before.1, "every other row as it was");

        // once more: nothing to do, nothing written
        let again = fill_definitions(&store, &file, at).await.unwrap();
        assert!(again.written.is_none() && fill_exit_code(&again) == 0);
        assert!(fill_report(&again).contains("already"));
        assert_eq!(read_state(&store).await.unwrap().0, mark);
    });
}

#[test]
fn a_stale_a_damaged_and_an_older_state_are_not_filled() {
    run(async {
        let import = |entities| crm_store::StateImport {
            format: crm_state::viewstate::STATE_FORMAT,
            entities,
            roots: vec![],
            view_rows: vec![crm_state::viewstate::StoredViewRow {
                kind: "view".into(),
                id: "v1".into(),
                ord: 0,
                text: "{}".into(),
            }],
            hashes: vec![],
            control: crm_state::viewstate::StoredControl {
                next_ord: 1,
                ..Default::default()
            },
            reference: "Twenty test".into(),
            source: "http://127.0.0.1:3411".into(),
            at: "2026-11-20T10:00:00.000000Z".into(),
            left_out: vec![],
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store");
        store_of_format_4(
            &path,
            import(vec![("MorphTail".into(), "t".into(), "{}".into())]),
        )
        .await;
        let store = StandaloneStore::open_existing(&path, Options::default())
            .await
            .unwrap();
        crm_store::Store::mark_state_stale(&store, "2026-11-21T10:00:00.000000Z", "a mutation")
            .await
            .unwrap();
        let at = "2026-12-25T10:00:00.000000Z";
        let why = fill_definitions(&store, &json!({}), at).await.unwrap_err();
        assert!(why.to_string().contains("stale since"), "{why}");
        assert!(read_state_mark(&store)
            .await
            .unwrap()
            .unwrap()
            .stale
            .is_some());
        drop(store);
        for (change, said) in [
            (
                "UPDATE crm_state_mark:current SET data.stale = NULL; DELETE crm_state_control",
                "no control record",
            ),
            (
                "UPDATE crm_state_mark:current SET data.format = 2",
                "only format 4 is filled",
            ),
        ] {
            crm_store::wait_until_closed(&path).await.unwrap();
            {
                let db = Surreal::new::<SurrealKv>(path.clone()).await.unwrap();
                db.use_ns("eck").use_db("crm").await.unwrap();
                db.query(change).await.unwrap().check().unwrap();
            }
            crm_store::wait_until_closed(&path).await.unwrap();
            let store = StandaloneStore::open_existing(&path, Options::default())
                .await
                .unwrap();
            let why = fill_definitions(&store, &json!({}), at).await.unwrap_err();
            assert!(why.to_string().contains(said), "{why}");
        }
    });
}
