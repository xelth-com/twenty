//! The rule of what a write leaves behind (`crm_exec::effects`), replayed over the recordings of the reference
//! (`contract/v2.74.0/write-effects/`, made by `corpus/tools/write-effects.mjs`): from the written records alone the rule has to come
//! to the rows the reference had after each step.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

use crm_core::document::{canonicalize, key_entries, present, Data};
use crm_core::metadata::{workspace_from_api_json, FieldType, ObjectMetadata, WorkspaceMetadata};
use crm_exec::effects::{
    joined, joined_properties, only_shown, shown_names, source_of, Action, EffectRules, OnDelete,
    RecordEvent, Seen,
};
use serde_json::{json, Value};
use uuid::Uuid;

/// The id of the key the recordings were made with.
/// The member whose requests were recorded.
const MEMBER: &str = "20202020-0687-4c41-b707-ed1bfca972a7";
const KEY_ID: &str = "20202020-f401-4d8a-a731-64d007c27bad";
const KEY_NAME: &str = "My api key";

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contract/v2.74.0/write-effects")
}

fn read(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(folder().join(name)).unwrap()).unwrap()
}

type Rows = HashMap<Uuid, BTreeMap<String, Data>>;

/// A recorded row as the store holds it: what the API does not show of an actor's context is what is known of the caller.
fn held(object: &ObjectMetadata, row: &Value) -> Data {
    let mut data = Data::new();
    for entry in key_entries(object) {
        let Some(value) = row.get(&entry.key) else {
            continue;
        };
        let mut value = value.clone();
        if entry.field.field_type == FieldType::Actor && value["context"].is_object() {
            if let Some(context) = value["context"].as_object_mut() {
                context.retain(|_, part| !part.is_null());
            }
            if value["name"] == KEY_NAME {
                value["context"] = json!({ "apiKeyId": KEY_ID });
            }
        }
        data.insert(entry.key, value);
    }
    canonicalize(object, &data).unwrap_or_else(|e| panic!("{}: {e:?}", object.name_singular))
}

struct Replay<'a> {
    workspace: &'a WorkspaceMetadata,
    rules: &'a EffectRules,
    rows: Rows,
    timeline: Vec<Data>,
    made: usize,
    /// Writes the reference answered with an error after a part of them was done; the engine refuses them by name.
    halves: usize,
}

impl Replay<'_> {
    fn object(&self, name: &str) -> &ObjectMetadata {
        self.workspace.object_by_name_singular(name).unwrap()
    }

    fn seen(&self, object: Uuid, events: &[RecordEvent]) -> Seen {
        self.rules
            .wanted(object, events)
            .into_iter()
            .map(|wanted| {
                let rows = self.rows.get(&wanted.object).into_iter().flatten();
                let live = rows
                    .filter(|(_, row)| row["deletedAt"].is_null())
                    .filter(|(_, row)| {
                        row[&wanted.key]
                            .as_str()
                            .is_some_and(|value| wanted.values.iter().any(|v| v == value))
                    })
                    .map(|(_, row)| row.clone())
                    .collect();
                ((wanted.object, wanted.key), live)
            })
            .collect()
    }

    /// Writes the activities of a batch into the model of the timeline.
    fn batch(&mut self, object: Uuid, events: &[RecordEvent], member: Option<&Value>, at: &str) {
        let object = self.workspace.object_by_id(object).unwrap();
        let seen = self.seen(object.id, events);
        let activities = self
            .rules
            .activities(self.workspace, object, events, &seen)
            .unwrap();
        let actor = json!({
            "source": "API", "name": KEY_NAME, "workspaceMemberId": null, "context": { "apiKeyId": KEY_ID },
        });
        let actor = member.is_none().then_some(&actor);
        let mut recent = self.timeline.clone();
        recent.reverse();
        for activity in activities {
            self.made += 1;
            if let Some(row) = joined(&activity, member, actor, &recent).unwrap() {
                let properties = joined_properties(row.get("properties"), &activity.properties);
                let id = row["id"].clone();
                let row = self.timeline.iter_mut().find(|r| r["id"] == id).unwrap();
                row.insert("properties".into(), properties);
                continue;
            }
            let row = json!({
                "id": Uuid::new_v4().to_string(),
                "createdAt": at,
                "timelineActivityTypeSnapshot": activity.snapshot,
                &activity.target_key: activity.target_id,
                "happensAt": activity.happens_at,
                "linkedRecordId": activity.linked.as_ref().map(|(_, id)| id.clone()),
                "linkedObjectMetadataId": activity.linked.as_ref().map(|(object, _)| object.to_string()),
                "linkedRecordCachedName": activity.cached_name,
                "properties": activity.properties,
                "workspaceMemberId": member,
                "createdBy": actor.cloned().unwrap_or_else(
                    || json!({"source": "MANUAL", "name": "System", "workspaceMemberId": null, "context": null})
                ),
            });
            self.timeline.push(row.as_object().unwrap().clone());
        }
    }

    /// The rows the database takes and empties when `ids` of `object` are destroyed.
    fn destroy(&mut self, object: Uuid, ids: Vec<String>) {
        let mut queue = vec![(object, ids)];
        while let Some((object, ids)) = queue.pop() {
            for id in &ids {
                if let Some(rows) = self.rows.get_mut(&object) {
                    rows.remove(id);
                }
            }
            for key in self.rules.incoming(object) {
                let names = |row: &Data| {
                    row.get(&key.key)
                        .and_then(Value::as_str)
                        .is_some_and(|value| ids.iter().any(|id| id == value))
                };
                if Some(key.object) == self.rules.timeline_object() {
                    match key.on_delete {
                        Some(OnDelete::Cascade) => self.timeline.retain(|row| !names(row)),
                        _ => {
                            for row in self.timeline.iter_mut().filter(|row| names(row)) {
                                row.insert(key.key.clone(), Value::Null);
                            }
                        }
                    }
                    continue;
                }
                let Some(rows) = self.rows.get_mut(&key.object) else {
                    continue;
                };
                match key.on_delete {
                    Some(OnDelete::Cascade) => {
                        let gone: Vec<String> = rows
                            .iter()
                            .filter(|(_, row)| names(row))
                            .map(|(id, _)| id.clone())
                            .collect();
                        if !gone.is_empty() {
                            queue.push((key.object, gone));
                        }
                    }
                    Some(OnDelete::SetNull) => {
                        for row in rows.values_mut().filter(|row| names(row)) {
                            row.insert(key.key.clone(), Value::Null);
                        }
                    }
                    None => panic!("{} says nothing of a destroyed record", key.key),
                }
            }
        }
    }

    /// An activity as the reference shows it: what the source record no longer allows to be shown left out.
    fn shown(&self, row: &Data) -> String {
        let timeline = self.object("timelineActivity");
        let mut properties = row["properties"].clone();
        let kept = source_of(self.workspace, timeline, row)
            .filter(|(object, id)| {
                self.rows
                    .get(object)
                    .is_some_and(|rows| rows.contains_key(id))
            })
            .and_then(|(object, _)| self.workspace.object_by_id(object))
            .map(|object| shown_names(object, &Default::default()))
            .unwrap_or_default();
        properties = only_shown(&properties, &kept);
        line(row, &properties)
    }
}

fn line(row: &Data, properties: &Value) -> String {
    let targets: BTreeMap<&String, &Value> = row
        .iter()
        .filter(|(key, value)| key.starts_with("target") && !value.is_null())
        .collect();
    sorted(&json!([
        row["timelineActivityTypeSnapshot"],
        targets,
        row["happensAt"],
        row["linkedRecordId"],
        row["linkedObjectMetadataId"],
        row["linkedRecordCachedName"],
        properties,
        row["workspaceMemberId"],
        row["createdBy"]["source"],
        row["createdBy"]["name"],
    ]))
}

/// JSON text with sorted keys, whole numbers without a fraction.
fn sorted(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let map: BTreeMap<&String, &Value> = map.iter().collect();
            let parts: Vec<String> = map
                .iter()
                .map(|(key, value)| format!("{key:?}:{}", sorted(value)))
                .collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(items) => {
            let parts: Vec<String> = items.iter().map(sorted).collect();
            format!("[{}]", parts.join(","))
        }
        Value::Number(number) => number.as_f64().unwrap().to_string(),
        other => other.to_string(),
    }
}

#[test]
fn the_rule_comes_to_the_rows_the_reference_had() {
    let workspace = workspace_from_api_json(&read("definitions.json")).unwrap();
    let rules = EffectRules::new(&workspace, &read("state.json")).unwrap();
    let mut wrong: Vec<String> = Vec::new();
    let (mut steps, mut rows, mut made, mut halves) = (0, 0, 0, 0);
    for entry in std::fs::read_dir(folder()).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        if name == "definitions.json" || name == "state.json" {
            continue;
        }
        let recording = read(&name);
        let mut replay = Replay {
            workspace: &workspace,
            rules: &rules,
            rows: Rows::new(),
            timeline: Vec::new(),
            made: 0,
            halves: 0,
        };
        let mut recorded: Rows = Rows::new();
        let timeline = rules.timeline_object().unwrap();
        for step in recording["steps"].as_array().unwrap() {
            steps += 1;
            for request in step["requests"].as_array().unwrap() {
                play(&mut replay, request, step);
            }
            for (object, changed) in step["changed"].as_object().unwrap() {
                let object = replay.object(object).clone();
                for (id, row) in changed.as_object().unwrap() {
                    let rows = recorded.entry(object.id).or_default();
                    if row.is_null() {
                        rows.remove(id);
                    } else if object.id == timeline {
                        rows.insert(id.clone(), row.as_object().unwrap().clone());
                    } else {
                        rows.insert(id.clone(), held(&object, row));
                    }
                }
            }
            let place = format!("{name}: {}", step["name"].as_str().unwrap());
            for (object, theirs) in &recorded {
                if *object == timeline {
                    continue;
                }
                let empty = BTreeMap::new();
                let mine = replay.rows.get(object).unwrap_or(&empty);
                let object = workspace.object_by_id(*object).unwrap();
                rows += theirs.len();
                for id in mine.keys().chain(theirs.keys()) {
                    let shown = |rows: &BTreeMap<String, Data>| {
                        rows.get(id).map(|row| Value::Object(present(object, row)))
                    };
                    let (mine, theirs) = (shown(mine), shown(theirs));
                    if mine != theirs {
                        wrong.push(format!(
                            "{place}: {} {id}\n   rule      {}\n   reference {}",
                            object.name_singular,
                            mine.unwrap_or_default(),
                            theirs.unwrap_or_default()
                        ));
                    }
                }
            }
            let mut mine: Vec<String> = replay.timeline.iter().map(|r| replay.shown(r)).collect();
            let mut theirs: Vec<String> = recorded
                .get(&timeline)
                .into_iter()
                .flatten()
                .map(|(_, row)| line(row, &row["properties"]))
                .collect();
            rows += theirs.len();
            mine.sort();
            theirs.sort();
            for row in mine.iter().filter(|row| !theirs.contains(row)) {
                wrong.push(format!("{place}: only the rule has {row}"));
            }
            for row in theirs.iter().filter(|row| !mine.contains(row)) {
                wrong.push(format!("{place}: only the reference has {row}"));
            }
            if mine.len() != theirs.len() {
                wrong.push(format!(
                    "{place}: {} activities, {}",
                    mine.len(),
                    theirs.len()
                ));
            }
        }
        made += replay.made;
        halves += replay.halves;
    }
    println!(
        "{steps} steps, {rows} rows compared, {made} activities derived, {} wrong",
        wrong.len()
    );
    assert!(steps > 200, "the recordings are there");
    assert_eq!(halves, 1, "the restore of a note beside a live link");
    assert!(
        wrong.is_empty(),
        "{}",
        wrong[..wrong.len().min(12)].join("\n")
    );
}

fn play(replay: &mut Replay<'_>, request: &Value, step: &Value) {
    let object = replay.object(request["object"].as_str().unwrap()).clone();
    let kind = request["kind"].as_str().unwrap();
    let answer = request["answer"]["data"].as_object();
    let answer = answer.and_then(|data| data.values().next().cloned());
    let answered: Vec<Value> = match answer {
        Some(Value::Array(rows)) => rows,
        Some(row @ Value::Object(_)) => vec![row],
        _ => {
            let changed = step["changed"].as_object().unwrap();
            let alone = step["requests"].as_array().unwrap().len() == 1;
            if alone && !changed.is_empty() {
                replay.halves += 1;
                for (name, rows) in changed {
                    let object = replay.object(name).clone();
                    for (id, row) in rows.as_object().unwrap() {
                        if Some(object.id) == replay.rules.timeline_object() {
                            replay.timeline.push(row.as_object().unwrap().clone());
                        } else {
                            let rows = replay.rows.entry(object.id).or_default();
                            rows.insert(id.clone(), held(&object, row));
                        }
                    }
                }
            }
            return;
        }
    };
    // a member's request asks for the id only: the row is the one read back
    let read_back = &step["changed"][object.name_singular.as_str()];
    let answered: Vec<Value> = answered
        .into_iter()
        .map(|row| match row.get("updatedAt") {
            Some(_) => row,
            None => {
                let id = row["id"].as_str().unwrap();
                read_back
                    .get(id)
                    .filter(|r| !r.is_null())
                    .cloned()
                    .unwrap_or(row)
            }
        })
        .collect();
    let action = match kind {
        "createOne" | "createMany" => Action::Created,
        "updateOne" | "updateMany" => Action::Updated,
        "deleteOne" | "deleteMany" => Action::Deleted,
        "restoreOne" | "restoreMany" => Action::Restored,
        "destroyOne" | "destroyMany" => {
            let ids = answered
                .iter()
                .map(|row| row["id"].as_str().unwrap().to_string())
                .collect();
            replay.destroy(object.id, ids);
            return;
        }
        other => panic!("{other}"),
    };
    let member = match request["caller"].as_str().unwrap() {
        "key" => None,
        _ => Some(json!(MEMBER)),
    };
    let mut events = Vec::new();
    let mut at = String::new();
    for row in &answered {
        let after = held(&object, row);
        let id = row["id"].as_str().unwrap().to_string();
        at = row["updatedAt"].as_str().unwrap().to_string();
        let before = replay
            .rows
            .entry(object.id)
            .or_default()
            .insert(id.clone(), after.clone());
        events.push(RecordEvent {
            object: object.id,
            id,
            action,
            before,
            after: Some(after),
        });
    }
    let mut batches = vec![(object.id, events)];
    if let (Some((child, key)), Action::Deleted | Action::Restored) =
        (replay.rules.companion(object.id), action)
    {
        let changed = &step["changed"][replay.rules.name_of(child)];
        let holder = replay.workspace.object_by_id(child).unwrap();
        let mut events = Vec::new();
        for (id, row) in replay.rows.entry(child).or_default().iter_mut() {
            let named = batches[0]
                .1
                .iter()
                .any(|event| row[key] == event.id.as_str());
            let deleted = !row["deletedAt"].is_null();
            if !named || (action == Action::Deleted && deleted) {
                continue;
            }
            let before = row.clone();
            // the instants are the reference's own
            let moved = held(holder, &changed[id]);
            row.insert("updatedAt".into(), moved["updatedAt"].clone());
            row.insert(
                "deletedAt".into(),
                match action {
                    Action::Deleted => moved["deletedAt"].clone(),
                    _ => Value::Null,
                },
            );
            events.push(RecordEvent {
                object: child,
                id: id.clone(),
                action,
                before: Some(before),
                after: Some(row.clone()),
            });
        }
        batches.push((child, events));
    }
    for (object, events) in batches {
        if !events.is_empty() {
            replay.batch(object, &events, member.as_ref(), &at);
        }
    }
}
