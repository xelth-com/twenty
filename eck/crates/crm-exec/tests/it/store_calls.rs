//! The safety net under the permission gate (WP-067, instruction 2): the store is wrapped so that every table a request reads or
//! writes is recorded, and the recorded record corpus and the recorded permission cases run through the real executor, over a
//! copy of the imported store, for every caller. Asserted:
//!
//! (a) every table touched by an answered request belongs to an object of that request's access (the engine's own event writes
//!     happen inside `Store::apply` and are not tables of a change: the one exception);
//! (b) a request that was refused, matched nothing or was unsupported touched no table at all. A create refused for the record it
//!     points at is the exception: it reads its own table (positions, taken ids) first, so (a) covers it.
//!
//! The access is the one the executor built from the compiled form and handed back in `Executed::accesses`: the same value the rule
//! decided on. Needs a copy of the store of an import (`ECK_WP067_NET_STORE`: a directory holding `store/` and `definitions.json`; the
//! requests write into it, so never the store of a running gateway). It is ignored in a plain run, so that it is never counted as passed.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use crm_core::classify::{
    classify, parse, Classification, ClassifyOptions, OperationKind, DEFAULT_MAX_ROOT_FIELDS,
};
use crm_core::metadata::workspace_from_api_json;
use crm_core::order::TextOrder;
use crm_exec::effects::EffectRules;
use crm_exec::{Caller, ExecError, Executed, Executor, Gate, Options, WriteSetup};
use crm_perm::{compute, Computed, FlagDef, Intrinsics, ObjectDef, RoleDef};
use crm_store::{
    read_import_mark, Applied, Bindings, Event, IndexSpec, IndexState, Options as StoreOptions,
    StandaloneStore, Store, StoreError, WriteBatch,
};
use serde_json::{Map, Value};
use uuid::Uuid;

/// The release whose recordings are the answers: the one the engine is built for, like the rule table.
fn release() -> &'static str {
    include_str!("../../../../REFERENCE_VERSION").trim()
}

fn eck(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

fn json_file(path: &str) -> Value {
    serde_json::from_str(
        &std::fs::read_to_string(eck(path)).unwrap_or_else(|e| panic!("{path}: {e}")),
    )
    .unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The relations of the definitions: which object names which.
struct Around {
    names: Vec<(Uuid, Uuid)>,
    timeline: String,
}

impl Around {
    fn new(workspace: &crm_core::metadata::WorkspaceMetadata) -> Around {
        let mut names = Vec::new();
        for object in workspace.objects() {
            for field in &object.fields {
                let many_to_one = field
                    .settings
                    .as_ref()
                    .is_some_and(|settings| settings["relationType"] == "MANY_TO_ONE");
                let target = field.relation.as_ref().and_then(|r| r.target_object_id);
                if let (true, Some(target)) = (many_to_one, target) {
                    names.push((object.id, target));
                }
            }
        }
        let timeline = workspace.object_by_name_singular("timelineActivity");
        Around {
            names,
            timeline: crm_store::table_of(timeline.expect("a timeline").id),
        }
    }

    fn of(&self, object: Uuid) -> Vec<String> {
        let mut reached = vec![object];
        let mut next = 0;
        while next < reached.len() {
            for (from, to) in &self.names {
                if *to == reached[next] && !reached.contains(from) {
                    reached.push(*from);
                }
            }
            next += 1;
        }
        let named = self.names.iter().filter(|(from, _)| *from == object);
        reached.extend(named.map(|(_, to)| *to));
        let tables = reached.into_iter().map(crm_store::table_of);
        tables.chain([self.timeline.clone()]).collect()
    }
}

struct Touching {
    inner: StandaloneStore,
    seen: Arc<Mutex<Vec<String>>>,
}

impl Touching {
    fn note(&self, table: String) {
        if let Ok(mut seen) = self.seen.lock() {
            seen.push(table);
        }
    }
}

#[async_trait]
impl Store for Touching {
    async fn read(&self, q: &str, b: Bindings) -> Result<Vec<Value>, StoreError> {
        for value in b.values() {
            if let Some(text) = value.as_str() {
                if text.starts_with("crm_r_") {
                    self.note(text.to_string());
                }
            }
        }
        self.inner.read(q, b).await
    }
    async fn apply(&self, batch: WriteBatch) -> Result<Applied, StoreError> {
        for change in &batch.changes {
            self.note(change.key().table());
        }
        self.inner.apply(batch).await
    }
    async fn events_after(&self, a: u64, l: usize) -> Result<Vec<Event>, StoreError> {
        self.inner.events_after(a, l).await
    }
    async fn ensure_object(&self, w: Uuid, o: Uuid) -> Result<(), StoreError> {
        self.inner.ensure_object(w, o).await
    }
    async fn ensure_index(&self, o: Uuid, i: &IndexSpec) -> Result<IndexState, StoreError> {
        self.inner.ensure_index(o, i).await
    }
    async fn indexes(&self, o: Uuid) -> Result<Vec<(IndexSpec, IndexState)>, StoreError> {
        self.inner.indexes(o).await
    }
    fn origin(&self) -> &str {
        self.inner.origin()
    }
}

fn recorded(file: &str, operation: &str) -> Value {
    let text = std::fs::read_to_string(eck(file)).expect("a committed corpus file");
    for line in text.lines().filter(|l| l.contains(operation)) {
        let record: Value = serde_json::from_str(line).expect("a recorded line");
        if record["request"]["body"]["operationName"] == operation {
            return record["response"]["body"]["data"].clone();
        }
    }
    panic!("no {operation} in {file}");
}

/// The four recorded roles' permissions (`compute`), the key being Admin.
fn callers(intrinsics: &Intrinsics) -> BTreeMap<&'static str, Computed> {
    let roles = json_file(&format!(
        "contract/{}/non-record-state/getRoles.session.json",
        release()
    ));
    let flags = json_file(&format!(
        "contract/{}/non-record-state/getPermissionFlags.session.json",
        release()
    ));
    let catalogue: Vec<FlagDef> = flags["data"]["getPermissionFlags"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|f| FlagDef::from_json(f).expect("a flag"))
        .collect();
    let file = &format!("corpus/{}/01-navigation.jsonl", release());
    let objects: Vec<ObjectDef> = recorded(file, "ObjectMetadataItems")["objects"]["edges"]
        .as_array()
        .expect("edges")
        .iter()
        .map(|e| ObjectDef::from_json(&e["node"]).expect("an object"))
        .collect();
    let mut feature_flags = std::collections::BTreeMap::new();
    for f in recorded(file, "GetCurrentUser")["currentUser"]["currentWorkspace"]["featureFlags"]
        .as_array()
        .expect("flags")
    {
        feature_flags.insert(
            f["key"].as_str().expect("key").to_owned(),
            f["value"].as_bool().expect("value"),
        );
    }
    let mut out = BTreeMap::new();
    for (caller, label) in [
        ("admin", "Admin"),
        ("member", "Member"),
        ("guest", "Guest"),
        ("demo", "Object-restricted"),
    ] {
        let role = roles["data"]["getRoles"]
            .as_array()
            .expect("roles")
            .iter()
            .find(|r| r["label"] == label)
            .map(|r| RoleDef::from_json(r).expect("a role"))
            .expect("a role");
        out.insert(
            caller,
            compute(intrinsics, &role, &objects, &catalogue, &feature_flags).expect("computed"),
        );
    }
    let admin = out["admin"].clone();
    out.insert("key", admin);
    out
}

/// A request to run: its text, who asks, where it comes from.
struct Case {
    id: String,
    caller: &'static str,
    query: String,
    variables: Map<String, Value>,
    /// What the reference answered (the whole body), for a recorded permission case.
    recorded: Option<Value>,
}

fn permission_cases() -> Vec<Case> {
    let mut out = Vec::new();
    for dir in ["A-records", "A-fields", "A-relations", "A-system"] {
        let path = eck(&format!("contract/{}/permissions/{dir}", release()));
        let mut names: Vec<_> = std::fs::read_dir(path)
            .expect("a recorded directory")
            .map(|e| e.expect("entry").file_name().into_string().expect("name"))
            .filter(|n| n.ends_with(".json") && !n.ends_with(".after.json"))
            .collect();
        names.sort();
        for name in names {
            let rec = json_file(&format!("contract/{}/permissions/{dir}/{name}", release()));
            if rec["tags"]["api"] != "graphql" || rec["request"]["route"] != "/graphql" {
                continue;
            }
            let who = rec["caller"]
                .as_str()
                .and_then(|c| c.split(' ').next())
                .unwrap_or("");
            let caller = match who {
                "admin" => "admin",
                "member" => "member",
                "guest" => "guest",
                "demo" => "demo",
                "key" => "key",
                _ => continue,
            };
            out.push(Case {
                id: name.trim_end_matches(".json").to_owned(),
                caller,
                // a fixture's recording abbreviates the data of its create
                query: rec["request"]["query"]
                    .as_str()
                    .unwrap_or("")
                    .replace("data:...", "data:{}"),
                variables: Map::new(),
                recorded: Some(rec["response"]["body"].clone()),
            });
        }
    }
    out
}

/// Every record read of the recorded corpus (find-many, find-one, aggregate, group-by), as Admin.
fn corpus_cases() -> Vec<Case> {
    let mut out = Vec::new();
    let dir = eck(&format!("corpus/{}", release()));
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .expect("the corpus")
        .map(|e| e.expect("entry").path())
        .filter(|p| p.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    files.sort();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("a corpus file");
        for (n, line) in text.lines().filter(|l| !l.is_empty()).enumerate() {
            let Ok(record) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let request = &record["request"];
            let name = request["body"]["operationName"].as_str().unwrap_or("");
            // WP-070 stage 1: the group-by operations of the corpus (`<Plural>GroupByRecords`, `<Plural>GroupByAggregates`)
            let is_read = ["FindMany", "FindOne", "Aggregate"]
                .iter()
                .any(|p| name.starts_with(p))
                || name.contains("GroupBy");
            if request["path"] != "/graphql" || !is_read {
                continue;
            }
            let (Some(query), variables) = (
                request["body"]["query"].as_str(),
                request["body"]["variables"]
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
            ) else {
                continue;
            };
            out.push(Case {
                id: format!(
                    "{}#{n} {name}",
                    file.file_name().and_then(|f| f.to_str()).unwrap_or("?")
                ),
                caller: "admin",
                query: query.to_owned(),
                variables,
                recorded: None,
            });
        }
    }
    out
}

/// The class of an answer: a permission refusal (`FORBIDDEN`, or the table's fixed bad request), an error of the arguments, or past
/// permission (answered, or an error of a later stage).
fn class_of(body: &Value) -> &'static str {
    let Some(e) = body["errors"].get(0) else {
        return "passed";
    };
    let (code, sub) = (
        e["extensions"]["code"].as_str().unwrap_or(""),
        e["extensions"]["subCode"].as_str().unwrap_or(""),
    );
    if code == "FORBIDDEN"
        || e["message"].as_str().is_some_and(|m| {
            m.starts_with("Please use /deleteUserFromWorkspace") || m.ends_with("your current role")
        })
    {
        "refused"
    } else if sub == "INVALID_ARGS_DATA" || sub == "INVALID_QUERY_INPUT" {
        "validation"
    } else {
        "passed"
    }
}

#[test]
#[ignore = "needs ECK_WP067_NET_STORE, a disposable copy of an imported store of the release"]
fn the_store_is_touched_only_through_the_access_and_not_at_all_by_a_refused_request() {
    let dir = std::env::var("ECK_WP067_NET_STORE")
        .expect("ECK_WP067_NET_STORE names the copy of the store");
    let dir = PathBuf::from(dir);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async move { tokio::spawn(net(dir)).await.unwrap() });
}

async fn net(dir: PathBuf) {
    let definitions: Value = serde_json::from_slice(
        &std::fs::read(dir.join("definitions.json")).expect("definitions.json"),
    )
    .expect("json");
    let workspace = workspace_from_api_json(&definitions).expect("the definitions load");
    let state = json_file("contract/v2.74.0/write-effects/state.json");
    let effects =
        EffectRules::new(&workspace, &state).expect("the rule of what a write leaves behind");
    let setup = WriteSetup::from_definitions(&definitions, Ok(effects)).expect("write setup");
    let around = Around::new(&workspace);
    let inner = StandaloneStore::open_existing(
        &dir.join("store"),
        StoreOptions {
            query_timeout: Duration::from_secs(30),
        },
    )
    .await
    .expect("the copy of the store opens");
    let mark = read_import_mark(&inner)
        .await
        .expect("the mark reads")
        .expect("a marked store");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let store = Touching {
        inner,
        seen: seen.clone(),
    };
    let options = Options {
        served: mark.objects.iter().map(|m| m.id).collect(),
        text_order: TextOrder::Collate,
        withheld: mark
            .objects
            .iter()
            .filter(|m| !m.withheld.is_empty())
            .map(|m| (m.id, m.withheld.iter().cloned().collect()))
            .collect(),
        viewer_scoped: mark.viewer_scoped.iter().copied().collect(),
        text_scan_max: crm_exec::TEXT_ORDER_SCAN_MAX,
        search_scan_max: crm_exec::SEARCH_SCAN_MAX,
        group_by_bytes_max: crm_exec::GROUP_BY_BYTES_MAX,
    };
    let intrinsics = Intrinsics::builtin().expect("the table");
    let computed = callers(&intrinsics);
    let universal: std::collections::HashMap<Uuid, String> = definitions["objects"]
        .as_array()
        .expect("objects")
        .iter()
        .filter_map(|o| {
            Some((
                o["id"].as_str()?.parse().ok()?,
                o["universalIdentifier"].as_str()?.to_owned(),
            ))
        })
        .collect();

    let mut cases = permission_cases();
    let permission_count = cases.len();
    cases.extend(corpus_cases());
    let mut tally: BTreeMap<&str, usize> = BTreeMap::new();
    let mut wrong: Vec<String> = Vec::new();
    for case in &cases {
        let audit = Mutex::new(Vec::new());
        let gate = Gate {
            computed: &computed[case.caller],
            enforcement: intrinsics.enforcement(),
            universal: &universal,
            caller: if case.caller == "key" {
                crm_perm::CallerKind::Key
            } else {
                crm_perm::CallerKind::Session
            },
            audit: Some(&audit),
        };
        let Ok(document) = parse(&case.query) else {
            *tally.entry("unparsed").or_default() += 1;
            continue;
        };
        let classify_options = ClassifyOptions {
            max_root_fields: DEFAULT_MAX_ROOT_FIELDS,
            record_derived_static_fields: &["search"],
        };
        let Classification::Records(request) =
            classify(&document, None, &workspace, &classify_options)
        else {
            *tally.entry("not a record request").or_default() += 1;
            continue;
        };
        let executor = Executor {
            store: &store,
            workspace: &workspace,
            options: &options,
            gate: Some(&gate),
        };
        seen.lock().unwrap().clear();
        let result: Result<Executed, ExecError> = if request.kind == OperationKind::Mutation {
            executor
                .execute_write(
                    &setup,
                    &request,
                    &document,
                    &case.variables,
                    &Caller::api_key("50000000-0000-4000-8000-000000000001", "store-calls"),
                    None,
                )
                .await
        } else {
            executor.execute(&request, &document, &case.variables).await
        };
        let touched: Vec<String> = seen.lock().unwrap().clone();
        // the offline table, with the executor's own access: what the executor answers is the class of the recording and, for a refusal
        // or a validation error, the same entry (the by-name refusals of the engine are not answers)
        if let (Some(recorded), Ok(executed)) = (&case.recorded, &result) {
            let answered = serde_json::json!({ "errors": executed.errors });
            let (mine, theirs) = (class_of(&answered), class_of(recorded));
            let same_entry =
                mine == "passed" || executed.errors.first() == recorded["errors"].get(0);
            if mine != theirs || !same_entry {
                wrong.push(format!(
                    "{}: the executor answers {mine} {:?}, the reference {theirs} {:?}",
                    case.id,
                    executed.errors.first(),
                    recorded["errors"].get(0)
                ));
            } else {
                *tally.entry("equal to the recording").or_default() += 1;
            }
        }
        let audited = audit.lock().unwrap().clone();
        // (b) one access the rule did not let through, or none decided on (a request refused before the rule: validation, not served):
        // no table at all; (a) every access let through: only tables of its objects
        let not_through = audited.iter().any(|(_, through)| !through);
        let kind = match &result {
            Err(ExecError::Unsupported(_)) if not_through => "unsupported by the rule",
            Err(ExecError::Unsupported(_)) => "unsupported by the engine",
            Err(_) => "store failed",
            Ok(executed)
                if executed
                    .errors
                    .iter()
                    .any(|e| e["extensions"]["code"] == "FORBIDDEN") =>
            {
                "refused"
            }
            Ok(_) if audited.is_empty() => "answered before the rule (validation)",
            Ok(_) => "answered",
        };
        *tally.entry(kind).or_default() += 1;
        if let Err(ExecError::Store(e)) = &result {
            wrong.push(format!("{}: the store failed: {e}", case.id));
            continue;
        }
        if not_through || audited.is_empty() {
            if !touched.is_empty() {
                wrong.push(format!("{} ({kind}): touched {touched:?}", case.id));
            }
            continue;
        }
        let mut allowed: HashSet<String> = HashSet::new();
        for (a, _) in &audited {
            let objects = a
                .root
                .iter()
                .chain(a.related.iter())
                .chain(a.scope.iter())
                .chain(a.crossings.iter().map(|c| &c.object))
                .chain(a.ordered_through.iter())
                .chain(a.pointed_at.iter());
            for o in objects {
                allowed.insert(crm_store::table_of(o.id.parse().expect("an object id")));
            }
        }
        // what follows a write the caller was allowed to make is not asked of the rule (WP-073): the rows that name the record, however
        // far, the records it names, the timeline; and what an activity shows is read with the caller's rights over its source
        let root = audited.iter().find_map(|(a, _)| a.root.as_ref());
        if let Some(root) = root.filter(|_| request.kind == OperationKind::Mutation) {
            allowed.extend(around.of(root.id.parse().expect("an object id")));
        }
        if allowed.contains(&around.timeline) {
            let objects = computed[case.caller].objects.iter();
            let readable = objects.filter(|o| o.can_read || o.can_read_some);
            allowed.extend(
                readable.map(|o| crm_store::table_of(o.object_id.parse().expect("an object id"))),
            );
        }
        for table in &touched {
            if !allowed.contains(table) {
                wrong.push(format!(
                    "{} ({kind}): touched {table}, in no access",
                    case.id
                ));
            }
        }
    }
    eprintln!(
        "{} cases ({} permission cases of the recordings, {} record reads of the corpus): {tally:?}; {} wrong",
        cases.len(),
        permission_count,
        cases.len() - permission_count,
        wrong.len()
    );
    assert!(
        wrong.is_empty(),
        "{} case(s):\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(
        tally.get("answered").copied().unwrap_or(0) > 100,
        "{tally:?}"
    );
    assert!(tally.get("refused").copied().unwrap_or(0) > 50, "{tally:?}");
    assert!(
        tally.get("unsupported by the rule").copied().unwrap_or(0) > 0,
        "{tally:?}"
    );
}
