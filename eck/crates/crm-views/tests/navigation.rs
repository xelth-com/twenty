//! Every recorded write of a navigation menu item, run through the rule: the same answer, the same rows, the same hashes and the same
//! frames for each reader, or refused by name. Never different.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crm_views::navigation::{self, Stored};
use crm_views::rows::{NavigationMenuItemRow, Row};
use crm_views::{Caller, CallerKind, Context, Mutation, Outcome, Source};
use serde_json::{json, Map, Value};

const WORKSPACE: &str = "20202020-1c25-4d02-bf25-6aeccf7ea419";
const NOW: &str = "<now>";
const TOKEN: &str = "<token>";

fn recordings() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contract/v2.74.0/navigation-writes")
}

fn read(path: PathBuf) -> Value {
    serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap()
}

struct Recorded(Vec<String>);

impl Source for Recorded {
    fn id(&mut self) -> String {
        self.0.remove(0)
    }
    fn now(&mut self) -> String {
        NOW.into()
    }
    fn token(&mut self) -> String {
        TOKEN.into()
    }
}

struct World {
    context: Context,
    users: BTreeMap<String, String>,
    stored: Stored,
    baseline: Vec<Value>,
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn str_of(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_owned()
}

fn world() -> World {
    let state = recordings().join("state");
    let world = read(state.join("world.json"));
    let custom = list(&world["applications"])
        .iter()
        .find(|a| a["name"] == "Custom")
        .unwrap()
        .clone();
    World {
        context: Context {
            workspace_id: WORKSPACE.into(),
            application_id: str_of(&custom, "id"),
        },
        users: serde_json::from_value(world["userWorkspaces"].clone()).unwrap(),
        stored: Stored {
            objects: list(&world["objects"])
                .iter()
                .map(|o| str_of(o, "id"))
                .collect(),
            views: list(&world["views"])
                .iter()
                .map(|o| str_of(o, "id"))
                .collect(),
            page_layouts: list(&world["pages"])
                .iter()
                .map(|o| (str_of(o, "id"), str_of(o, "type")))
                .collect(),
            ..Stored::default()
        },
        baseline: list(&read(state.join("baseline.json"))["rows"]).to_vec(),
    }
}

/// The rows a part of a recording speaks of, over the rows before it.
fn over(mut rows: Vec<Value>, part: &Value) -> Vec<Value> {
    let gone: BTreeSet<&str> = list(&part["gone"])
        .iter()
        .filter_map(Value::as_str)
        .collect();
    rows.retain(|r| !gone.contains(r["id"].as_str().unwrap()));
    for row in list(&part["rows"]) {
        match rows.iter_mut().find(|r| r["id"] == row["id"]) {
            Some(slot) => *slot = row.clone(),
            None => rows.push(row.clone()),
        }
    }
    rows
}

fn item(answered: &Value) -> NavigationMenuItemRow {
    let mut v = answered.clone();
    v["agentChatChannelId"] = v["inboxChannelId"].take();
    // stored, sent in events, and not a field of the answer
    v["workspaceId"] = json!(WORKSPACE);
    serde_json::from_value(v).unwrap()
}

/// Ours against the recording: a time of the write must be a new time there, a token a token; everything else is equal.
fn differs(ours: &Value, theirs: &Value, path: &str, out: &mut Vec<String>) {
    match (ours, theirs) {
        (Value::Object(a), Value::Object(b)) => {
            let same = a.len() == b.len() && a.keys().all(|k| b.contains_key(k));
            if same && !a.keys().eq(b.keys()) {
                out.push(format!("{path}: the keys in another order"));
            }
            let keys: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            for k in keys {
                differs(
                    a.get(k).unwrap_or(&json!("<none>")),
                    b.get(k).unwrap_or(&json!("<none>")),
                    &format!("{path}.{k}"),
                    out,
                );
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (n, (x, y)) in a.iter().zip(b).enumerate() {
                differs(x, y, &format!("{path}[{n}]"), out);
            }
        }
        (Value::String(a), Value::String(b)) if a == NOW => {
            if !(b.len() == 24 && b.starts_with("2026-12-25T") && b.ends_with('Z')) {
                out.push(format!("{path}: a time of the write, there {b}"));
            }
        }
        (Value::String(a), Value::String(b)) if a == TOKEN && b.len() == 36 => {}
        (Value::Number(a), Value::Number(b)) if a.as_f64() == b.as_f64() => {}
        (a, b) if a == b => {}
        (a, b) => out.push(format!("{path}: {a} / {b}")),
    }
}

/// The answer as the frontend's document selects it, without the identifier that the records give.
fn selected(answer: &Value, theirs: &Value) -> Value {
    let rows = list(answer).iter().zip(list(theirs)).map(|(ours, theirs)| {
        let mut row = Map::new();
        for key in theirs.as_object().unwrap().keys() {
            let v = match key.as_str() {
                "__typename" => json!("NavigationMenuItem"),
                "targetRecordIdentifier" => continue,
                k => ours.get(k).cloned().unwrap_or(json!("<not in the answer>")),
            };
            row.insert(key.clone(), v);
        }
        Value::Object(row)
    });
    let extra = list(answer).iter().skip(list(theirs).len()).cloned();
    rows.chain(extra).collect()
}

fn without_identifiers(v: &Value) -> Value {
    match v {
        Value::Object(m) => m
            .iter()
            .filter(|(k, _)| *k != "targetRecordIdentifier")
            .map(|(k, x)| (k.clone(), without_identifiers(x)))
            .collect::<Map<_, _>>()
            .into(),
        Value::Array(a) => a.iter().map(without_identifiers).collect(),
        other => other.clone(),
    }
}

#[derive(Default)]
struct Tally {
    equal: usize,
    refused_equal: usize,
    by_name: Vec<String>,
    other_order: Vec<String>,
    different: Vec<String>,
}

fn run_case(world: &World, case: &Value, tally: &mut Tally) {
    let id = str_of(case, "case");
    let operation = str_of(&case["request"], "operationName");
    if operation.is_empty() || operation.starts_with("Get") {
        return;
    }
    let field = format!("{}{}", operation[..1].to_lowercase(), &operation[1..]);
    let before = over(world.baseline.clone(), &case["before"]);
    let rules = navigation::rules();
    let mut stored = world.stored.clone();
    stored.items = before
        .iter()
        .map(|r| navigation::stored_form(rules, &world.context.application_id, item(r)))
        .collect();
    if id.starts_with("C.view.") {
        // the view is made by the run itself, after the world was written down
        let views = list(&case["request"]["variables"]["inputs"]);
        stored
            .views
            .extend(views.iter().map(|i| str_of(i, "viewId")));
    }
    // recorded with the role: `admin (Admin)`
    let who = str_of(case, "caller");
    let who = who.split(' ').next().unwrap_or_default().to_owned();
    let user = world.users.get(&who).cloned();
    assert!(user.is_some() || who == "key", "an unknown caller: {who}");
    let caller = Caller {
        kind: if user.is_some() {
            CallerKind::User
        } else {
            CallerKind::Key
        },
        user_workspace_id: user,
        flags: ["admin", "demo", "key"]
            .contains(&who.as_str())
            .then(|| "LAYOUTS".to_owned())
            .into_iter()
            .collect(),
    };
    let body = &case["response"]["body"];
    let answered = &body["data"][&field];
    let made: Vec<String> = list(&case["request"]["variables"]["inputs"])
        .iter()
        .enumerate()
        .filter(|(_, i)| i.get("id").is_none())
        .map(|(n, _)| str_of(&answered[n], "id"))
        .collect();
    let mut different = Vec::new();
    let outcome = navigation::apply(
        rules,
        &caller,
        &world.context,
        &stored,
        Mutation {
            name: &field,
            variables: &case["request"]["variables"],
        },
        &mut Recorded(made),
    );
    match outcome {
        Outcome::Unsupported(u) => tally
            .by_name
            .push(format!("{id}: {} ({})", u.code, u.detail)),
        Outcome::Refusal(r) => {
            if json!(r.status) != case["response"]["status"] {
                different.push(format!("status {}", r.status));
            }
            differs(&r.body, body, "body", &mut different);
            tally.refused_equal += usize::from(different.is_empty());
        }
        Outcome::Effects(e) => {
            if !list(&body["errors"]).is_empty() {
                different.push(format!("served, there {}", body["errors"][0]["message"]));
            }
            // a reset answers the whole menu by position; items at one position come as the reference's database gives them
            let settled = |rows: &Value| -> Value {
                let mut rows = list(rows).to_vec();
                let at = |r: &Value| r["position"].as_f64().unwrap_or_default();
                assert!(rows.iter().map(at).is_sorted(), "{id}: not by position");
                rows.sort_by(|a, b| {
                    at(a)
                        .total_cmp(&at(b))
                        .then_with(|| str_of(a, "id").cmp(&str_of(b, "id")))
                });
                rows.into()
            };
            let (ours, theirs) = if field.starts_with("reset") {
                (settled(&e.answer), settled(answered))
            } else {
                (e.answer.clone(), answered.clone())
            };
            differs(
                &selected(&ours, &theirs),
                &without_identifiers(&theirs),
                "answer",
                &mut different,
            );
            let mut moved: Vec<&str> = e.hash_moves.iter().map(|(n, _)| n.as_str()).collect();
            moved.sort_unstable();
            let theirs: Vec<&str> = list(&case["hashes"])
                .iter()
                .filter_map(Value::as_str)
                .collect();
            // a collection that never had a token is not listed before it has one: the first case of all
            if moved != theirs && id != "G.favorite.record" {
                different.push(format!("hashes {moved:?} / {theirs:?}"));
            }

            let mut rows: BTreeMap<String, Value> = before
                .iter()
                .map(|r| (str_of(r, "id"), item(r).effective()))
                .map(|(id, r)| (id, r.answer()))
                .collect();
            for (_, gone) in &e.removes {
                rows.remove(gone);
            }
            for put in &e.puts {
                let Row::NavigationMenuItem(r) = put else {
                    panic!("{id}: a row of another kind")
                };
                rows.insert(r.id.clone(), r.answer());
            }
            let after: BTreeMap<String, Value> = over(before.clone(), &case["change"])
                .iter()
                .map(|r| (str_of(r, "id"), item(r).answer()))
                .collect();
            differs(&json!(rows), &json!(after), "rows", &mut different);

            for (name, user) in &world.users {
                let ours: Vec<Value> = e
                    .frames
                    .iter()
                    .map(|f| navigation::frame_for(f, Some(user)))
                    .filter(|f| !f.is_empty())
                    .map(|f| f.iter().map(crm_views::Event::to_value).collect())
                    .collect();
                let recorded = &case["frames"][name];
                for (event, theirs) in e.frames.iter().flatten().filter_map(|ev| {
                    let theirs = list(recorded)
                        .iter()
                        .flat_map(list)
                        .find(|t| t["recordId"] == json!(ev.record_id))?;
                    Some((ev, theirs))
                }) {
                    // null is an answer too: a record that is not there
                    let after = &theirs["properties"]["after"];
                    let told = &after["targetRecordIdentifier"];
                    let unasked =
                        after.is_object() && after.get("targetRecordIdentifier").is_none();
                    if navigation::target_of(event).is_some() && unasked {
                        different.push(format!("{name}: an identifier in an event, there none"));
                    }
                    if navigation::target_of(event).is_none() && !told.is_null() {
                        different.push(format!("{name}: no identifier in an event, there one"));
                    }
                }
                let theirs = without_identifiers(&Value::Array(list(recorded).to_vec()));
                let mut found = Vec::new();
                differs(&json!(ours), &theirs, &format!("frames.{name}"), &mut found);
                if found.is_empty() {
                    continue;
                }
                let sorted = |frames: &[Value]| -> Value {
                    frames
                        .iter()
                        .map(|f| {
                            let mut f = list(f).to_vec();
                            f.sort_by_key(|e| str_of(e, "recordId"));
                            Value::Array(f)
                        })
                        .collect()
                };
                let mut still = Vec::new();
                differs(
                    &sorted(&ours),
                    &sorted(list(&theirs)),
                    &format!("frames.{name}"),
                    &mut still,
                );
                if still.is_empty() {
                    tally.other_order.push(format!("{id} ({name})"));
                }
                different.extend(still);
            }
            tally.equal += usize::from(different.is_empty());
        }
    }
    if !different.is_empty() {
        different.truncate(6);
        tally
            .different
            .push(format!("{id}: {}", different.join("\n      ")));
    }
}

#[test]
fn every_recorded_write_is_equal_or_refused_by_name() {
    let world = world();
    let mut tally = Tally::default();
    let mut files: Vec<PathBuf> = fs::read_dir(recordings().join("cases"))
        .unwrap()
        .map(|f| f.unwrap().path())
        .collect();
    files.sort();
    for file in files {
        run_case(&world, &read(file), &mut tally);
    }
    println!(
        "served and equal {}, refused and equal {}, by name {}, same events in another order {}, different {}",
        tally.equal,
        tally.refused_equal,
        tally.by_name.len(),
        tally.other_order.len(),
        tally.different.len()
    );
    println!("by name:\n  {}", tally.by_name.join("\n  "));
    println!("another order:\n  {}", tally.other_order.join("\n  "));
    assert!(
        tally.different.is_empty(),
        "different:\n  {}",
        tally.different.join("\n  ")
    );
}
