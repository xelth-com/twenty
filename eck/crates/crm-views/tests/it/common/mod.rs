#![allow(dead_code)]
// (helpers of the recorded tests) The recordings of WP-064a as a table: every recorded mutation case whose stored "before" can be rebuilt from the recordings of
// its run (`corpus/tools/derive-view-cases.mjs`, `tests/recorded/cases.json`), run through the rule; the outcome equals the recorded
// answer - ids and times the server made excepted, matched by position (a recorded id that the world does not know stands for the
// id the source made, and one recorded id may stand for one made id only) - and, for the cases of the events part, the recorded frames.
//
// A case is **equal** (the rule's answer is the recording's), **refused by name** (the rule says `unsupported`; the recording is a
// case the specification refuses by name or the recordings do not settle: counted per reason, not compared) or **different**.
// The table fails on any different one. Nothing here is a hand-made expectation: the expectations are the recordings.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crm_views::rows::{Kind, Row};
use crm_views::{
    apply, Caller, CallerKind, Context, FieldMeta, Meta, Mutation, ObjectMeta, Outcome, Rules,
    Source, Stored, ViewFieldGroupRef, ViewRow,
};
use serde_json::{Map, Value};

pub fn eck(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path)
}

pub fn read(path: PathBuf) -> Value {
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub const MADE: &str = "00000000-0000-4000-8000-";
pub const NOW: &str = "2099-01-01T00:00:00.000Z";

/// Ids, times and tokens that are recognisable as made by the rule.
#[derive(Default)]
pub struct Made {
    n: u64,
}

impl Source for Made {
    fn id(&mut self) -> String {
        self.n += 1;
        format!("{MADE}{:012}", self.n)
    }
    fn now(&mut self) -> String {
        NOW.to_string()
    }
    fn token(&mut self) -> String {
        self.n += 1;
        format!("token-{}", self.n)
    }
}

/// Recorded values that stand for values the rule made, one for one.
#[derive(Default)]
pub struct Unify {
    exp_to_mine: BTreeMap<String, String>,
    mine_to_exp: BTreeMap<String, String>,
}

impl Unify {
    fn bind(&mut self, exp: &str, mine: &str) -> bool {
        match (self.exp_to_mine.get(exp), self.mine_to_exp.get(mine)) {
            (None, None) => {
                self.exp_to_mine.insert(exp.into(), mine.into());
                self.mine_to_exp.insert(mine.into(), exp.into());
                true
            }
            (Some(m), Some(e)) => m == mine && e == exp,
            _ => false,
        }
    }
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, c)| {
            if [8, 13, 18, 23].contains(&i) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

/// Two texts equal but for one id the rule made, `(made, recorded)`: "viewField <id> not found".
fn id_in_text<'a>(recorded: &'a str, mine: &'a str) -> Option<(&'a str, &'a str)> {
    let at = mine.find(MADE)?;
    let (a, b) = (recorded.get(at..at + 36)?, mine.get(at..at + 36)?);
    (is_uuid(a)
        && recorded.get(..at) == mine.get(..at)
        && recorded.get(at + 36..) == mine.get(at + 36..))
    .then_some((b, a))
}

fn is_time(s: &str) -> bool {
    s.len() >= 20 && s.as_bytes()[4] == b'-' && s.contains('T')
}

/// `exp` (recorded) against `mine`. `strict`: the same keys (a refusal); otherwise the keys of `exp` are the projection of a selection.
/// `skip_null_keys`: keys the import does not have, which are `null` in a row the rule read from the world.
pub fn eq(
    exp: &Value,
    mine: &Value,
    strict: bool,
    skip_null: &[String],
    u: &mut Unify,
    path: &str,
) -> Result<(), String> {
    match (exp, mine) {
        (Value::Object(e), Value::Object(m)) => {
            for (k, ev) in e {
                if k == "__typename" {
                    continue;
                }
                let p = format!("{path}/{k}");
                match m.get(k) {
                    None => return Err(format!("{p}: missing in the rule's answer")),
                    Some(Value::Null) if skip_null.contains(k) && !ev.is_null() => {}
                    Some(Value::Null)
                        if path.contains("flatEntityMinimalInformation") && !ev.is_null() => {}
                    Some(mv) => eq(ev, mv, strict, skip_null, u, &p)?,
                }
            }
            if strict {
                for k in m.keys() {
                    if !e.contains_key(k) && k != "__typename" {
                        return Err(format!("{path}/{k}: not in the recording"));
                    }
                }
            }
            Ok(())
        }
        (Value::Array(e), Value::Array(m)) => {
            if e.len() != m.len() {
                return Err(format!(
                    "{path}: {} items recorded, {} made",
                    e.len(),
                    m.len()
                ));
            }
            let keyed = |v: &Value| v.get("id").and_then(Value::as_str).map(str::to_string);
            if e.iter().all(|x| keyed(x).is_some())
                && m.iter().all(|x| keyed(x).is_some())
                && !path.ends_with("/properties/updatedFields")
            {
                // lists of rows: by id where the id is known, then in order
                let mut free: Vec<&Value> = m.iter().collect();
                let mut rest: Vec<&Value> = Vec::new();
                for x in e {
                    let id = keyed(x).unwrap_or_default();
                    if let Some(pos) = free
                        .iter()
                        .position(|y| keyed(y).as_deref() == Some(id.as_str()))
                    {
                        let y = free.remove(pos);
                        eq(x, y, strict, skip_null, u, &format!("{path}[{id}]"))?;
                    } else {
                        rest.push(x);
                    }
                }
                for (x, y) in rest.into_iter().zip(free) {
                    eq(x, y, strict, skip_null, u, &format!("{path}[made]"))?;
                }
                return Ok(());
            }
            for (i, (x, y)) in e.iter().zip(m).enumerate() {
                eq(x, y, strict, skip_null, u, &format!("{path}[{i}]"))?;
            }
            Ok(())
        }
        (Value::Number(a), Value::Number(b)) if a.as_f64() == b.as_f64() => Ok(()),
        (Value::String(a), Value::String(b)) => {
            if a == b {
                Ok(())
            } else if b.starts_with(MADE) || b.starts_with("token-") {
                if (is_uuid(a)) && u.bind(a, b) {
                    Ok(())
                } else {
                    Err(format!(
                        "{path}: recorded {a}, the rule made {b}, which does not stand for it"
                    ))
                }
            } else if b == NOW && is_time(a) {
                Ok(())
            } else if let Some((made, recorded)) = id_in_text(a, b) {
                if u.bind(recorded, made) {
                    Ok(())
                } else {
                    Err(format!(
                        "{path}: recorded {a:?}, the rule says {b:?}: another id"
                    ))
                }
            } else {
                Err(format!("{path}: recorded {a:?}, the rule says {b:?}"))
            }
        }
        (a, b) if a == b => Ok(()),
        (a, b) => Err(format!("{path}: recorded {a}, the rule says {b}")),
    }
}

// ---- the fixtures ------------------------------------------------------------------------------------------------------------------------
pub struct Table {
    pub cases: Value,
    pub meta: Meta,
    pub context: Context,
    pub callers: Map<String, Value>,
    pub not_in_import: BTreeMap<String, Vec<String>>,
}

pub fn table() -> Table {
    let cases = read(eck("crates/crm-views/tests/recorded/cases.json"));
    let m = read(eck("crates/crm-views/tests/recorded/meta.json"));
    let mut meta = Meta::default();
    for (id, f) in m["fields"].as_object().into_iter().flatten() {
        meta.fields.insert(
            id.clone(),
            FieldMeta {
                object_metadata_id: f["objectMetadataId"].as_str().unwrap_or_default().into(),
                field_type: f["type"].as_str().unwrap_or_default().into(),
                universal_identifier: f["universalIdentifier"].as_str().map(str::to_string),
                options: f["options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect(),
                relation_type: f["relationType"].as_str().map(str::to_string),
                relation_target_object_id: f["relationTargetObjectId"].as_str().map(str::to_string),
                is_active: f["isActive"].as_bool().unwrap_or(false),
            },
        );
    }
    for (id, o) in m["objects"].as_object().into_iter().flatten() {
        meta.objects.insert(
            id.clone(),
            ObjectMeta {
                label_identifier_field_metadata_id: o["labelIdentifierFieldMetadataId"]
                    .as_str()
                    .map(str::to_string),
                index_view_id: o["indexViewId"].as_str().map(str::to_string),
                readable: true,
            },
        );
    }
    let context = Context {
        workspace_id: cases["context"]["workspaceId"]
            .as_str()
            .unwrap_or_default()
            .into(),
        application_id: cases["context"]["applicationId"]
            .as_str()
            .unwrap_or_default()
            .into(),
    };
    let callers = cases["callers"].as_object().cloned().unwrap_or_default();
    let rules = Rules::embedded();
    let mut not_in_import = BTreeMap::new();
    if let Some(Value::Object(m)) = rules.get("flat.not_in_the_import") {
        for (k, v) in m {
            not_in_import.insert(
                k.clone(),
                v.as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect(),
            );
        }
    }
    Table {
        cases,
        meta,
        context,
        callers,
        not_in_import,
    }
}

pub fn caller(t: &Table, who: &str) -> Caller {
    let c = &t.callers[who];
    Caller {
        kind: if c["kind"] == "key" {
            CallerKind::Key
        } else {
            CallerKind::User
        },
        user_workspace_id: c["userWorkspaceId"].as_str().map(str::to_string),
        flags: c["flags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect(),
    }
}

pub fn stored(world: &Value) -> Stored {
    let mut s = Stored::default();
    for v in world["views"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
    {
        let row: ViewRow = serde_json::from_value(v.clone())
            .unwrap_or_else(|e| panic!("a view of the world: {e}: {v}"));
        s.views.push(row);
    }
    for r in world["rows"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
    {
        let kind = Kind::from_name(r["__kind"].as_str().unwrap_or_default()).expect("a kind");
        if kind == Kind::ViewFieldGroup {
            s.view_field_groups.push(
                serde_json::from_value::<ViewFieldGroupRef>(r.clone()).expect("a view field group"),
            );
            continue;
        }
        match Row::from_value(kind, r.clone())
            .unwrap_or_else(|e| panic!("a row of the world: {e}: {r}"))
        {
            Row::View(_) => {}
            Row::ViewField(x) => s.view_fields.push(x),
            Row::ViewFilter(x) => s.view_filters.push(x),
            Row::ViewFilterGroup(x) => s.view_filter_groups.push(x),
            Row::ViewSort(x) => s.view_sorts.push(x),
            Row::ViewGroup(x) => s.view_groups.push(x),
            Row::NavigationMenuItem(_) => {}
        }
    }
    s
}

pub fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_lowercase().collect::<String>() + c.as_str())
        .unwrap_or_default()
}

/// One case run: the outcome and the made-id source.
pub fn run_case(t: &Table, case: &Value) -> (Value, Outcome) {
    run_case_via(t, case, false)
}

/// The singular mutations the frontend does not send (`createViewField`, `createViewGroup`, `updateViewGroup`) are refused by name;
/// their recordings are also evidence for the clauses of the plural mutation the frontend does send, which validates the same way:
/// `via_plural` runs the plural with the one input (WP-064 decision 1 keeps the singular itself refused).
pub fn plural_of(op: &str) -> Option<&'static str> {
    match op {
        "CreateViewField" => Some("createManyViewFields"),
        "CreateViewGroup" => Some("createManyViewGroups"),
        "UpdateViewGroup" => Some("updateManyViewGroups"),
        _ => None,
    }
}

/// The recording of a case, as `{request: {variables}, response: {status, body}}`: a file of `view-writes`, or a line of a corpus session.
pub fn recording_of(case: &Value) -> Value {
    let file = case["file"].as_str().unwrap_or_default();
    match case["seq"].as_u64() {
        None => read(eck(&format!("contract/v2.74.0/view-writes/{file}"))),
        Some(seq) => {
            let text = std::fs::read_to_string(eck(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
            let line = text
                .lines()
                .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                .find(|r| r["seq"].as_u64() == Some(seq))
                .unwrap_or_else(|| panic!("{file}: no record {seq}"));
            serde_json::json!({
                "request": {"variables": line["request"]["body"]["variables"].clone()},
                "response": {"status": line["response"]["status"].clone(), "body": line["response"]["body"].clone()},
            })
        }
    }
}

pub fn run_case_via(t: &Table, case: &Value, via_plural: bool) -> (Value, Outcome) {
    run_case_in(t, case, via_plural, &|_| {})
}

/// The same with the stored state changed first (`tweak` gets the world of the case, `{views, rows}`).
pub fn run_case_in(
    t: &Table,
    case: &Value,
    via_plural: bool,
    tweak: &dyn Fn(&mut Value),
) -> (Value, Outcome) {
    run_case_rules(t, case, via_plural, Rules::embedded(), tweak)
}

/// The same with other rules (a data file changed in a test).
pub fn run_case_rules(
    t: &Table,
    case: &Value,
    via_plural: bool,
    rules: &Rules,
    tweak: &dyn Fn(&mut Value),
) -> (Value, Outcome) {
    let rec = recording_of(case);
    let mut world = case["world"]
        .as_str()
        .map(|w| t.cases["worlds"][w].clone())
        .unwrap_or(Value::Null);
    tweak(&mut world);
    let st = stored(&world);
    let who = caller(t, case["caller"].as_str().unwrap_or_default());
    let op = case["op"].as_str().unwrap_or_default();
    let (name, vars) = match plural_of(op).filter(|_| via_plural) {
        Some(p) => (
            p.to_string(),
            serde_json::json!({"inputs": [rec["request"]["variables"]["input"].clone()]}),
        ),
        None => (lower_first(op), rec["request"]["variables"].clone()),
    };
    let mut src = Made::default();
    let out = apply(
        rules,
        &who,
        &t.context,
        &t.meta,
        &st,
        Mutation {
            name: &name,
            variables: &vars,
        },
        &mut src,
    );
    (rec, out)
}

pub const DECISIONS: [&str; 7] = [
    "mutation-not-served",
    "index-view-not-observed",
    "view-type",
    "unlisted",
    "object-not-readable",
    "reference-database-error",
    "guest-and-no-view",
];

pub fn compare(t: &Table, case: &Value) -> Result<&'static str, String> {
    compare_via(t, case, false)
}

pub fn compare_via(t: &Table, case: &Value, via_plural: bool) -> Result<&'static str, String> {
    let (rec, out) = run_case_via(t, case, via_plural);
    let body = &rec["response"]["body"];
    let status = rec["response"]["status"].as_u64().unwrap_or(0) as u16;
    let mut u = Unify::default();
    match out {
        Outcome::Unsupported(x) => Err(format!("unsupported:{}:{}", x.code, x.detail)),
        Outcome::Refusal(r) => {
            if r.status != status {
                return Err(format!(
                    "HTTP {status} recorded, {} made ({})",
                    r.status, r.key
                ));
            }
            if body.get("errors").is_none() {
                return Err(format!(
                    "the recording is an answer, the rule refuses ({})",
                    r.key
                ));
            }
            eq(body, &r.body, true, &[], &mut u, "body")
                .map(|_| "refusal")
                .map_err(|e| format!("{e} ({})", r.key))
        }
        Outcome::Effects(e) => {
            if body.get("errors").is_some() {
                return Err("the recording is a refusal, the rule makes effects".into());
            }
            let root = body["data"]
                .as_object()
                .and_then(|m| m.values().next())
                .cloned()
                .unwrap_or(Value::Null);
            let skip: Vec<String> = Vec::new();
            let answer = if via_plural {
                e.answer.get(0).cloned().unwrap_or(Value::Null)
            } else {
                e.answer.clone()
            };
            eq(&root, &answer, false, &skip, &mut u, "answer").map(|_| "effects")?;
            if let Some(ev) = t.cases["events"].get(case["case"].as_str().unwrap_or_default()) {
                compare_events(t, ev, &e, &mut u)?;
            }
            Ok("effects")
        }
    }
}

fn compare_events(
    t: &Table,
    ev: &Value,
    e: &crm_views::Effects,
    u: &mut Unify,
) -> Result<(), String> {
    let frames = ev["frames"].as_array().cloned().unwrap_or_default();
    if frames.len() != e.frames.len() {
        return Err(format!(
            "{} frames recorded, {} made",
            frames.len(),
            e.frames.len()
        ));
    }
    for (i, (rf, mf)) in frames.iter().zip(&e.frames).enumerate() {
        let rf = rf.as_array().cloned().unwrap_or_default();
        if rf.len() != mf.len() {
            return Err(format!(
                "frame {i}: {} events recorded, {} made",
                rf.len(),
                mf.len()
            ));
        }
        // the events of one kind in a frame may come in any order: the reference's order is the database's
        let mut left: Vec<Value> = mf.iter().map(|x| x.to_value()).collect();
        for r in &rf {
            let kind = r["metadataName"].as_str().unwrap_or_default();
            let skip = t.not_in_import.get(kind).cloned().unwrap_or_default();
            let mut found = None;
            for (j, m) in left.iter().enumerate() {
                let mut trial = Unify {
                    exp_to_mine: u.exp_to_mine.clone(),
                    mine_to_exp: u.mine_to_exp.clone(),
                };
                if r["type"] == m["type"]
                    && r["metadataName"] == m["metadataName"]
                    && eq(r, m, false, &skip, &mut trial, &format!("frame{i}")).is_ok()
                {
                    found = Some((j, trial));
                    break;
                }
            }
            match found {
                Some((j, trial)) => {
                    left.remove(j);
                    *u = trial;
                }
                None => {
                    // report the nearest: the first of the same type and name
                    let m = left
                        .iter()
                        .find(|m| r["type"] == m["type"] && r["metadataName"] == m["metadataName"]);
                    let why = m
                        .map(|m| {
                            eq(r, m, false, &skip, &mut Unify::default(), "event")
                                .err()
                                .unwrap_or_default()
                        })
                        .unwrap_or_else(|| "no event of that type and name".into());
                    return Err(format!("frame {i}: {} {kind}: {why}", r["type"]));
                }
            }
        }
    }
    Ok(())
}
