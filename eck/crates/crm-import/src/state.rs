//! `--state`: the workspace's non-record state, as the metadata API answers it, imported into the
//! store as a normalised copy (WP-062; `crm-state` makes the copy, `Store::replace_state` keeps it).
//!
//! What is asked: for every root query field the data file imports (`eck/compat/workspace-state.json`)
//! its full-selection query (`eck/contract/<release>/schema/full-selection/<field>.graphql`) with the
//! fields that are never imported taken out (`crm_state::prune`); the forms of a field's arguments
//! the data file lists besides the plain one (the frontend's `objects(paging: {first: 1000})`); and
//! for a field whose argument is an id, one request per entity of the type that id names. Queries
//! only; the answers go to the normaliser, never to a file. Besides the GraphQL answers the flat rows of the six
//! REST list routes of the views (`/rest/metadata/views`, `viewFields`, ... as the key, cursor pages of 60) go to
//! the normaliser too (WP-064): the REST row is the base of a view row, a key both have must agree, a row only
//! one source has stops the import of views.
//!
//! `--verify`: the same requests again, into memory, compared with what the store holds: every
//! entity's document and every root's top, as text.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Map, Value};

use crm_core::metadata::FIELDS_QUERY;
use crm_state::config::Config as StateConfig;
use crm_state::norm::{Conflict, Normaliser, State};
use crm_state::prune::{prune, with_arguments, with_root_identity};
use crm_state::schema::Schema;
use crm_state::viewstate::KINDS;
use crm_store::{read_state_rows, StateImport, StateWritten, Store};

use crate::api::{Endpoint, GraphqlErrors, TwentyApi};
use crate::fetch::all_nodes;

/// The files the import is made from.
pub struct StateFiles {
    pub schema: Schema,
    pub config: StateConfig,
    /// `contract/<release>/schema/full-selection`.
    pub queries: PathBuf,
    /// `corpus/<release>`: the recorded requests the frontend's own queries are taken from.
    pub corpus: PathBuf,
}

impl StateFiles {
    /// From the `eck` directory of a checkout, for one release.
    pub fn load(eck: &Path, release: &str) -> Result<StateFiles> {
        let contract = eck.join("contract").join(release);
        let schema_path = contract.join("schema/metadata.json");
        let schema_text = std::fs::read_to_string(&schema_path)
            .with_context(|| format!("reading {}", schema_path.display()))?;
        let schema = Schema::from_introspection(&serde_json::from_str(&schema_text)?)
            .map_err(|e| anyhow!("{}: {e}", schema_path.display()))?;
        let config_path = eck.join("compat/workspace-state.json");
        let config = StateConfig::parse(
            &std::fs::read_to_string(&config_path)
                .with_context(|| format!("reading {}", config_path.display()))?,
        )
        .map_err(|e| anyhow!("{}: {e}", config_path.display()))?;
        Ok(StateFiles {
            schema,
            config,
            queries: contract.join("schema/full-selection"),
            corpus: eck.join("corpus").join(release),
        })
    }
}

/// One request of a pass.
struct Request {
    field: String,
    query: String,
    variables: Value,
}

/// What one pass over the API came to.
pub struct StateFetch {
    pub requests: usize,
    /// Requests per root field.
    pub per_field: BTreeMap<String, usize>,
    /// Requests the server answered with errors: (field, variables, messages).
    pub failures: Vec<(String, Value, String)>,
    pub conflicts: Vec<Conflict>,
    pub left_out: Vec<String>,
    pub seconds: f64,
    pub state: State,
    /// The keys of the flat view rows that no source of this import had, per type: (type, key, rows).
    pub absent_keys: Vec<(String, String, usize)>,
    /// What each REST list came to: (route, rows, pages). Empty when the API has no REST routes.
    pub rest: Vec<(String, usize, usize)>,
}

/// The page size of the REST list routes of the reference (`limit` is accepted; this is its default).
const REST_PAGE: usize = 60;
/// A list that needs more pages than this is not read to its end: something is wrong.
const REST_MAX_PAGES: usize = 500;

/// One pass: asks every request, in the order that lets the ids be known, and normalises the answers.
pub async fn fetch_state(
    api: &dyn TwentyApi,
    files: &StateFiles,
    progress: bool,
) -> Result<StateFetch> {
    let started = Instant::now();
    let mut normaliser = Normaliser::new(&files.schema);
    let mut omitted: Vec<(String, String)> = Vec::new();
    let mut per_field: BTreeMap<String, usize> = BTreeMap::new();
    let mut failures = Vec::new();
    let mut requests = 0usize;

    let id_fields: Vec<&str> = files.config.ids.iter().map(|i| i.field.as_str()).collect();
    let mut pruned: BTreeMap<String, String> = BTreeMap::new();
    // a root asked in parts (`currentWorkspace`): the query of each part, with the entity's id selected so that the
    // parts merge into one entity (WP-066)
    let mut part_queries: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for root in files.config.roots.iter().filter(|r| r.import) {
        if !root.parts.is_empty() {
            let mut queries = Vec::new();
            for part in &root.parts {
                let path = files
                    .queries
                    .join(format!("{}.part-{part}.graphql", root.field));
                let text = std::fs::read_to_string(&path)
                    .with_context(|| format!("reading {}", path.display()))?;
                let identified = with_root_identity(&text, &root.field)
                    .map_err(|e| anyhow!("{} part {part}: {e}", root.field))?;
                let p = prune(&files.schema, &files.config, &identified)
                    .map_err(|e| anyhow!("{} part {part}: {e}", root.field))?;
                omitted.extend(p.omitted);
                queries.push(p.query);
            }
            part_queries.insert(root.field.clone(), queries);
            continue;
        }
        let path = files.queries.join(format!("{}.graphql", root.field));
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        let p = prune(&files.schema, &files.config, &text)
            .map_err(|e| anyhow!("{}: {e}", root.field))?;
        omitted.extend(p.omitted);
        pruned.insert(root.field.clone(), p.query);
    }

    // The plain form of every field that needs no id, then the listed forms.
    let mut plan: Vec<Request> = Vec::new();
    for root in files.config.roots.iter().filter(|r| r.import) {
        if id_fields.contains(&root.field.as_str()) {
            continue;
        }
        if let Some(queries) = part_queries.get(&root.field) {
            for query in queries {
                plan.push(Request {
                    field: root.field.clone(),
                    query: query.clone(),
                    variables: json!({}),
                });
            }
            continue;
        }
        plan.push(Request {
            field: root.field.clone(),
            query: pruned[&root.field].clone(),
            variables: json!({}),
        });
    }
    for form in &files.config.forms {
        let base = pruned.get(&form.field).ok_or_else(|| {
            anyhow!(
                "the form of {} names a field that is not imported",
                form.field
            )
        })?;
        let query = with_arguments(base, &form.field, &form.args)
            .map_err(|e| anyhow!("{}: {e}", form.field))?;
        plan.push(Request {
            field: form.field.clone(),
            query,
            variables: json!({}),
        });
    }
    let total_hint = plan.len();
    for request in plan {
        ask(
            api,
            &mut normaliser,
            request,
            &mut requests,
            &mut per_field,
            &mut failures,
        )
        .await?;
        if progress && requests.is_multiple_of(10) {
            eprintln!("  {requests} requests ...");
        }
    }
    let _ = total_hint;

    // The id fields: one request per entity of the type the id names.
    for source in &files.config.ids {
        if !files.config.root(&source.field).is_some_and(|r| r.import) {
            continue;
        }
        let ids = normaliser.entity_ids(&source.entity);
        let query = pruned
            .get(&source.field)
            .ok_or_else(|| anyhow!("{} is not imported", source.field))?
            .clone();
        for id in ids {
            let mut variables = Map::new();
            variables.insert(source.arg.clone(), Value::String(id));
            ask(
                api,
                &mut normaliser,
                Request {
                    field: source.field.clone(),
                    query: query.clone(),
                    variables: Value::Object(variables),
                },
                &mut requests,
                &mut per_field,
                &mut failures,
            )
            .await?;
            if progress && requests.is_multiple_of(100) {
                eprintln!("  {requests} requests ...");
            }
        }
    }

    // The frontend's own queries, as recorded: what the full selection cannot reach (it does not enter
    // a type twice on a path) is in the copy only if the query that selects it was asked.
    for (operation, _) in &files.config.frontend_queries {
        let (query, variables) = recorded_request(&files.corpus, operation)?;
        let field = format!("(frontend) {operation}");
        ask(
            api,
            &mut normaliser,
            Request {
                field,
                query,
                variables,
            },
            &mut requests,
            &mut per_field,
            &mut failures,
        )
        .await?;
    }

    // The flat rows of the REST lists of the views, as the key: the base of the view rows.
    let mut rest: Vec<(String, usize, usize)> = Vec::new();
    for kind in KINDS {
        let route = format!("{}s", kind.name());
        let Some((rows, pages)) = rest_list(api, &route).await? else {
            break;
        };
        requests += pages;
        *per_field.entry(format!("(REST) {route}")).or_insert(0) += pages;
        rest.push((route, rows.len(), pages));
        normaliser
            .ingest_rest(kind, &rows)
            .map_err(|e| anyhow!("REST {}s: {e}", kind.name()))?;
    }
    let (mut state, conflicts) = normaliser
        .finish()
        .map_err(|e| anyhow!("the import of the workspace state stops: {e}"))?;
    // the branch fields of the morph relations are in no object's list (WP-087): only the paged query has them whole
    let (nodes, pages) = all_nodes(api, FIELDS_QUERY, "fields").await?;
    requests += pages;
    *per_field.entry("(paged) fields".into()).or_insert(0) += pages;
    state
        .add_morph_tails(&nodes)
        .map_err(|e| anyhow!("the import of the workspace state stops: {e}"))?;
    let mut absent: BTreeMap<(String, String), usize> = BTreeMap::new();
    for ((kind, _), held) in &state.views.rows {
        for key in &held.absent {
            *absent
                .entry((
                    crm_state::viewstate::type_of(*kind).to_string(),
                    key.clone(),
                ))
                .or_insert(0) += 1;
        }
    }
    // A root the reader derives from another one is not stored: the rule answers it, and a write to the
    // whole list is then a write to every form.
    state.roots.retain(|key, _| {
        let args: Map<String, Value> = serde_json::from_str(&key.args).unwrap_or_default();
        !files.config.derives(&key.field, &args)
    });
    omitted.sort();
    omitted.dedup();
    let mut left_out: Vec<String> = omitted
        .into_iter()
        .map(|(t, f)| format!("{t}.{f}"))
        .collect();
    for r in files.config.roots.iter().filter(|r| !r.import) {
        left_out.push(format!("root {}", r.field));
    }
    Ok(StateFetch {
        requests,
        per_field,
        failures,
        conflicts,
        left_out,
        seconds: started.elapsed().as_secs_f64(),
        state,
        absent_keys: absent.into_iter().map(|((t, k), n)| (t, k, n)).collect(),
        rest,
    })
}

/// Every row of one REST list route of the metadata API (`/rest/metadata/<route>`): cursor pages of [`REST_PAGE`],
/// read to the end and counted against `totalCount`. `None`: the API has no REST routes. Returns the rows and the number
/// of requests.
async fn rest_list(api: &dyn TwentyApi, route: &str) -> Result<Option<(Vec<Value>, usize)>> {
    let mut rows: Vec<Value> = Vec::new();
    let mut after: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let mut path = format!("/rest/metadata/{route}?limit={REST_PAGE}");
        if let Some(cursor) = &after {
            path.push_str("&starting_after=");
            path.push_str(cursor);
        }
        let Some(body) = api
            .rest_get(&path)
            .await
            .map_err(|e| anyhow!("REST {route}: {e}"))?
        else {
            return Ok(None);
        };
        pages += 1;
        let page = body
            .get("data")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("REST {route}: the answer has no `data` list"))?;
        rows.extend(page.iter().cloned());
        let info = body.get("pageInfo");
        let more = info
            .and_then(|i| i.get("hasNextPage"))
            .and_then(Value::as_bool)
            .ok_or_else(|| anyhow!("REST {route}: the answer has no `pageInfo.hasNextPage`"))?;
        if !more {
            if let Some(total) = body.get("totalCount").and_then(Value::as_u64) {
                if total != rows.len() as u64 {
                    bail!(
                        "REST {route}: totalCount is {total} and {} rows were read",
                        rows.len()
                    );
                }
            }
            return Ok(Some((rows, pages)));
        }
        let next = info
            .and_then(|i| i.get("endCursor"))
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("REST {route}: a next page and no `endCursor`"))?;
        if after.as_deref() == Some(next) || pages >= REST_MAX_PAGES {
            bail!("REST {route}: the list does not come to an end ({pages} pages)");
        }
        after = Some(next.to_string());
    }
}

async fn ask(
    api: &dyn TwentyApi,
    normaliser: &mut Normaliser<'_>,
    request: Request,
    requests: &mut usize,
    per_field: &mut BTreeMap<String, usize>,
    failures: &mut Vec<(String, Value, String)>,
) -> Result<()> {
    *requests += 1;
    *per_field.entry(request.field.clone()).or_insert(0) += 1;
    let body = api
        .post(
            Endpoint::Metadata,
            &request.query,
            request.variables.clone(),
        )
        .await
        .map_err(|e| anyhow!("{} {}: {e}", request.field, request.variables))?;
    if let Some(errors) = GraphqlErrors::of(&body) {
        failures.push((request.field, request.variables, errors.text()));
        return Ok(());
    }
    normaliser
        .ingest_response(&request.query, None, &request.variables, &body)
        .map_err(|e| anyhow!("{} {}: {e}", request.field, request.variables))?;
    Ok(())
}

/// The first request of that operation name on `/metadata` in the corpus: its text and variables.
fn recorded_request(corpus: &Path, operation: &str) -> Result<(String, Value)> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(corpus)
        .with_context(|| format!("reading {}", corpus.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    files.sort();
    for file in files {
        let text = std::fs::read_to_string(&file)
            .with_context(|| format!("reading {}", file.display()))?;
        for line in text.lines().filter(|l| l.contains(operation)) {
            let record: Value = serde_json::from_str(line)
                .with_context(|| format!("a line of {} is not JSON", file.display()))?;
            let body = &record["request"]["body"];
            if record["request"]["path"] == "/metadata" && body["operationName"] == operation {
                let query = body["query"]
                    .as_str()
                    .ok_or_else(|| anyhow!("{operation}: the recorded request has no query"))?;
                return Ok((
                    query.to_string(),
                    body.get("variables").cloned().unwrap_or(Value::Null),
                ));
            }
        }
    }
    bail!(
        "no recorded /metadata request named {operation} in {}",
        corpus.display()
    )
}

/// The result of an import.
pub struct StateImported {
    pub fetch: StateFetch,
    pub written: Option<StateWritten>,
}

/// `--state`: one pass, and if nothing failed the whole state replaces the stored one.
pub async fn import_state(
    api: &dyn TwentyApi,
    store: &dyn Store,
    files: &StateFiles,
    source: &str,
    at: &str,
    progress: bool,
) -> Result<StateImported> {
    let fetch = fetch_state(api, files, progress).await?;
    if !fetch.failures.is_empty() {
        return Ok(StateImported {
            fetch,
            written: None,
        });
    }
    let written = store
        .replace_state(StateImport::from_stored(
            fetch.state.to_stored(),
            files.config.reference.clone(),
            origin_of(source),
            at.to_string(),
            fetch.left_out.clone(),
        ))
        .await
        .map_err(|e| anyhow!("writing the state: {e}"))?;
    Ok(StateImported {
        fetch,
        written: Some(written),
    })
}

/// Scheme, host and port of a URL, never its path.
fn origin_of(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let scheme = url
        .split("://")
        .next()
        .filter(|_| url.contains("://"))
        .unwrap_or("http");
    format!("{scheme}://{}", rest.split('/').next().unwrap_or(rest))
}

/// What `--verify` found.
#[derive(Debug, Default)]
pub struct StateVerify {
    pub entities_compared: usize,
    pub roots_compared: usize,
    pub view_rows_compared: usize,
    /// (kind, key, what).
    pub differences: Vec<(String, String, String)>,
    pub missing_in_store: usize,
    pub extra_in_store: usize,
}

impl StateVerify {
    pub fn is_clean(&self) -> bool {
        self.differences.is_empty() && self.missing_in_store == 0 && self.extra_in_store == 0
    }
}

/// `--state --verify`: the same requests again, into memory, compared with the store.
pub async fn verify_state(
    api: &dyn TwentyApi,
    store: &dyn Store,
    files: &StateFiles,
    progress: bool,
) -> Result<(StateFetch, StateVerify)> {
    let fetch = fetch_state(api, files, progress).await?;
    let stored_rows = read_state_rows(store)
        .await
        .map_err(|e| anyhow!("reading the stored state: {e}"))?;
    let stored = State::from_stored(stored_rows.clone()).map_err(|e| anyhow!("{e}"))?;
    let mut v = StateVerify::default();
    for (key, doc) in &fetch.state.entities {
        match stored.entities.get(key) {
            None => {
                v.missing_in_store += 1;
                v.differences.push((
                    "entity".into(),
                    format!("{}/{}", key.type_name, key.id),
                    "not in the store".into(),
                ));
            }
            Some(have) => {
                v.entities_compared += 1;
                let (a, b) = (State::entity_text(have), State::entity_text(doc));
                if a != b {
                    v.differences.push((
                        "entity".into(),
                        format!("{}/{}", key.type_name, key.id),
                        first_difference(have, doc),
                    ));
                }
            }
        }
    }
    v.extra_in_store += stored
        .entities
        .keys()
        .filter(|k| !fetch.state.entities.contains_key(*k))
        .count();
    for (key, top) in &fetch.state.roots {
        match stored.roots.get(key) {
            None => {
                v.missing_in_store += 1;
                v.differences.push((
                    "root".into(),
                    format!("{}({})", key.field, key.args),
                    "not in the store".into(),
                ));
            }
            Some(have) => {
                v.roots_compared += 1;
                let (have_text, top_text) = (have.to_string(), top.to_string());
                if have_text != top_text {
                    v.differences.push((
                        "root".into(),
                        format!("{}({})", key.field, key.args),
                        "the top differs".into(),
                    ));
                }
            }
        }
    }
    v.extra_in_store += stored
        .roots
        .keys()
        .filter(|k| !fetch.state.roots.contains_key(*k))
        .count();
    // The view rows, the hash tokens and the control, as the store keeps them (the revision is the store's own).
    let fresh = fetch.state.to_stored();
    let have: BTreeMap<(&str, &str), (u64, &str)> = stored_rows
        .view_rows
        .iter()
        .map(|r| ((r.kind.as_str(), r.id.as_str()), (r.ord, r.text.as_str())))
        .collect();
    let mut seen: std::collections::BTreeSet<(&str, &str)> = std::collections::BTreeSet::new();
    for r in &fresh.view_rows {
        let key = (r.kind.as_str(), r.id.as_str());
        seen.insert(key);
        match have.get(&key) {
            None => {
                v.missing_in_store += 1;
                v.differences.push((
                    "view row".into(),
                    format!("{}/{}", r.kind, r.id),
                    "not in the store".into(),
                ));
            }
            Some((ord, text)) => {
                v.view_rows_compared += 1;
                if *ord != r.ord || *text != r.text {
                    v.differences.push((
                        "view row".into(),
                        format!("{}/{}", r.kind, r.id),
                        if *ord != r.ord {
                            format!("the place differs: {ord} against {}", r.ord)
                        } else {
                            "the row differs".into()
                        },
                    ));
                }
            }
        }
    }
    v.extra_in_store += have.keys().filter(|k| !seen.contains(*k)).count();
    if stored_rows.hashes != fresh.hashes {
        v.differences.push((
            "hashes".into(),
            "collectionHashes".into(),
            "the tokens differ".into(),
        ));
    }
    let (mut a, mut b) = (stored_rows.control.clone(), fresh.control.clone());
    (a.revision, b.revision) = (0, 0);
    if a != b {
        v.differences.push((
            "control".into(),
            "control".into(),
            "the control differs".into(),
        ));
    }
    Ok((fetch, v))
}

/// The first field of two entity documents that differs.
fn first_difference(stored: &Map<String, Value>, fresh: &Map<String, Value>) -> String {
    for (k, v) in fresh {
        match stored.get(k) {
            None => return format!("{k}: not in the store"),
            Some(s) if s.to_string().ne(&v.to_string()) => return format!("{k}: {s} against {v}"),
            _ => {}
        }
    }
    for k in stored.keys() {
        if !fresh.contains_key(k) {
            return format!("{k}: only in the store");
        }
    }
    "the key order differs".into()
}

/// The text a run prints.
pub fn state_report(
    fetch: &StateFetch,
    written: Option<&StateWritten>,
    verify: Option<&StateVerify>,
) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "workspace state: {} requests in {:.1}s, {} root answers, {} entities",
        fetch.requests,
        fetch.seconds,
        fetch.state.roots.len(),
        fetch.state.entities.len()
    );
    let mut by_type: Vec<_> = fetch.state.entity_counts().into_iter().collect();
    by_type.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let _ = writeln!(
        out,
        "entities by type (the ten largest): {}",
        by_type
            .iter()
            .take(10)
            .map(|(t, n)| format!("{t} {n}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let _ = writeln!(
        out,
        "requests per root field: {}",
        fetch
            .per_field
            .iter()
            .map(|(f, n)| format!("{f} {n}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let _ = writeln!(
        out,
        "view rows: {}",
        fetch
            .state
            .views
            .rows
            .keys()
            .fold(BTreeMap::new(), |mut m: BTreeMap<&str, usize>, (k, _)| {
                *m.entry(crm_state::viewstate::type_of(*k)).or_insert(0) += 1;
                m
            })
            .iter()
            .map(|(t, n)| format!("{t} {n}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let _ = writeln!(
        out,
        "REST lists (route rows/pages): {}",
        if fetch.rest.is_empty() {
            "none (no REST routes)".to_string()
        } else {
            fetch
                .rest
                .iter()
                .map(|(r, n, p)| format!("{r} {n}/{p}"))
                .collect::<Vec<_>>()
                .join(", ")
        }
    );
    let _ = writeln!(
        out,
        "keys of the flat view rows that no source had (type.key rows): {}",
        if fetch.absent_keys.is_empty() {
            "none".to_string()
        } else {
            fetch
                .absent_keys
                .iter()
                .map(|(t, k, n)| format!("{t}.{k} x{n}"))
                .collect::<Vec<_>>()
                .join(", ")
        }
    );
    let _ = writeln!(out, "conflicts: {}", fetch.conflicts.len());
    for c in &fetch.conflicts {
        let _ = writeln!(
            out,
            "  {}:{} {} - first seen at {}, then at {}",
            c.type_name, c.id, c.field, c.first_path, c.second_path
        );
    }
    // not conflicts and not a stop: the order of a view's children is not contract; the order `FindAllViews` shows is taken
    let _ = writeln!(
        out,
        "order contradictions (the order FindAllViews shows is taken): {}",
        fetch.state.order_contradictions.len()
    );
    for c in &fetch.state.order_contradictions {
        let _ = writeln!(
            out,
            "  {} - {}: {} rows, {} neighbouring pairs the other way round",
            c.type_name, c.source, c.rows, c.inversions
        );
    }
    let _ = writeln!(out, "left out: {}", fetch.left_out.join(", "));
    for (field, variables, why) in &fetch.failures {
        let _ = writeln!(out, "FAILED {field} {variables}: {why}");
    }
    if let Some(w) = written {
        let _ = writeln!(
            out,
            "written: {} created, {} updated, {} removed, {} unchanged (events {}..{})",
            w.created, w.updated, w.removed, w.unchanged, w.first_seq, w.last_seq
        );
    }
    if let Some(v) = verify {
        let _ = writeln!(
            out,
            "verify: {} entities, {} roots and {} view rows compared, {} differences, {} missing in the store, {} extra in the store",
            v.entities_compared,
            v.roots_compared,
            v.view_rows_compared,
            v.differences.len(),
            v.missing_in_store,
            v.extra_in_store
        );
        for (kind, key, what) in v.differences.iter().take(50) {
            let _ = writeln!(out, "  {kind} {key}: {what}");
        }
    }
    out
}

/// Exit code of a state import: 0 when nothing failed and every request was answered.
pub fn state_import_exit_code(done: &StateImported) -> i32 {
    if done.fetch.failures.is_empty() && done.written.is_some() {
        0
    } else {
        1
    }
}

pub fn state_verify_exit_code(fetch: &StateFetch, v: &StateVerify) -> i32 {
    if fetch.failures.is_empty() && v.is_clean() {
        0
    } else {
        1
    }
}

/// `bail!` helper for a missing contract directory.
pub fn require_eck(eck: &Path, release: &str) -> Result<()> {
    if !eck
        .join("contract")
        .join(release)
        .join("schema/metadata.json")
        .exists()
    {
        bail!("{} is not the eck directory of a checkout for {release} (no contract/{release}/schema/metadata.json); pass --eck <dir> or --release <name>", eck.display());
    }
    Ok(())
}
