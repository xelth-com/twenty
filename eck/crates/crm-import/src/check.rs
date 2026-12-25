//! `--check-definitions`: is the `definitions.json` beside a store what its state holds? (WP-087, section 5.)
//!
//! The document built from the state ([`State::definitions_document`]) against the file: the objects in order, the
//! fields in order, every key as text (so the order of the keys inside `options` and `settings` counts), the
//! applications by id, and the model the two give. The branch fields of the morph relations are not in the state yet:
//! a field of the file that is missing there is allowed, and counted, only if a head of the state names it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{Map, Value};

use crm_core::metadata::workspace_from_api_json;
use crm_state::norm::State;
use crm_store::{read_state_rows, Options, StandaloneStore};

use crate::beside;

const SHOWN: usize = 20;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct DefinitionsCheck {
    /// Objects, fields and applications: (in the file, in the state).
    pub objects: (usize, usize),
    pub fields: (usize, usize),
    pub applications: (usize, usize),
    /// The branch fields of morph relations that only the file has: `object.field id`.
    pub missing_tails: Vec<String>,
    /// Everything else that is not the same.
    pub differences: Vec<String>,
}

pub fn check_exit_code(check: &DefinitionsCheck) -> i32 {
    i32::from(!check.differences.is_empty())
}

pub fn check_report(check: &DefinitionsCheck) -> String {
    let mut out = String::new();
    for (name, (file, state)) in [
        ("objects", check.objects),
        ("fields", check.fields),
        ("applications", check.applications),
    ] {
        let _ = writeln!(out, "{name}: {file} in the file, {state} in the state");
    }
    let _ = writeln!(
        out,
        "{} branch fields of morph relations are not in the state (expected until the state holds them)",
        check.missing_tails.len()
    );
    for tail in &check.missing_tails {
        let _ = writeln!(out, "  missing {tail}");
    }
    let _ = writeln!(out, "{} differences", check.differences.len());
    for difference in check.differences.iter().take(SHOWN) {
        let _ = writeln!(out, "  {difference}");
    }
    if check.differences.len() > SHOWN {
        let _ = writeln!(out, "  ... and {} more", check.differences.len() - SHOWN);
    }
    out
}

/// Opens the store at `to` (which writes to it: the engine does so on opening) and compares.
pub async fn check_definitions(to: &Path) -> Result<DefinitionsCheck> {
    let path = beside(to).join("definitions.json");
    let text = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let file: Value =
        serde_json::from_slice(&text).with_context(|| format!("{} is not JSON", path.display()))?;
    let store = StandaloneStore::open_existing(
        to,
        Options {
            query_timeout: Duration::from_secs(120),
        },
    )
    .await
    .with_context(|| format!("opening the store at {}", to.display()))?;
    let rows = read_state_rows(&store)
        .await
        .map_err(|e| anyhow!("reading the stored state: {e}"))?;
    let state = State::from_stored(rows).map_err(|e| anyhow!("{e}"))?;
    let built = state.definitions_document().map_err(|e| anyhow!("{e}"))?;
    compare_definitions(&file, &built)
}

/// The nodes of one list of a document with their ids.
fn nodes<'a>(document: &'a Value, list: &str) -> Result<Vec<(&'a str, &'a Map<String, Value>)>> {
    let Some(entries) = document.get(list).and_then(Value::as_array) else {
        bail!("the definitions have no list `{list}`");
    };
    let mut seen = BTreeSet::new();
    entries
        .iter()
        .map(|entry| {
            let node = entry
                .as_object()
                .ok_or_else(|| anyhow!("`{list}` holds an entry that is no object"))?;
            let id = node
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("`{list}` holds an entry without an id"))?;
            if !seen.insert(id) {
                bail!("`{list}` holds {id} twice");
            }
            Ok((id, node))
        })
        .collect()
}

fn short(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return "nothing".into();
    };
    let text = value.to_string();
    if text.chars().count() > 80 {
        format!("{}...", text.chars().take(80).collect::<String>())
    } else {
        text
    }
}

/// `file` against `built`, both `{workspaceId, objects, fields, applications}`.
pub fn compare_definitions(file: &Value, built: &Value) -> Result<DefinitionsCheck> {
    let mut check = DefinitionsCheck::default();
    if file.get("workspaceId") != built.get("workspaceId") {
        check.differences.push(format!(
            "workspaceId: file {}, state {}",
            short(file.get("workspaceId")),
            short(built.get("workspaceId"))
        ));
    }

    let file_objects = nodes(file, "objects")?;
    let built_objects = nodes(built, "objects")?;
    let object_names: BTreeMap<&str, &str> = file_objects
        .iter()
        .chain(&built_objects)
        .filter_map(|(id, node)| Some((*id, node.get("nameSingular")?.as_str()?)))
        .collect();
    let object_name = |id: &str, _: &Map<String, Value>| {
        format!("object {} {id}", object_names.get(id).unwrap_or(&"?"))
    };
    let field_name = |id: &str, node: &Map<String, Value>| {
        let text = |key: &str| node.get(key).and_then(Value::as_str).unwrap_or("?");
        let object = object_names.get(text("objectMetadataId")).unwrap_or(&"?");
        format!("field {object}.{} {id}", text("name"))
    };
    let application_name = |id: &str, _: &Map<String, Value>| format!("application {id}");

    let built_fields = nodes(built, "fields")?;
    let tails: BTreeSet<&str> = built_fields
        .iter()
        .filter_map(|(_, node)| node.get("morphRelations")?.as_array())
        .flatten()
        .filter_map(|entry| entry.pointer("/sourceFieldMetadata/id")?.as_str())
        .collect();
    let held: BTreeSet<&str> = built_fields.iter().map(|(id, _)| *id).collect();
    let (file_fields, missing): (Vec<_>, Vec<_>) = nodes(file, "fields")?
        .into_iter()
        .partition(|(id, _)| held.contains(id) || !tails.contains(id));
    check.missing_tails = missing
        .iter()
        .map(|(id, node)| field_name(id, node))
        .collect();

    let mut file_applications = nodes(file, "applications")?;
    let mut built_applications = nodes(built, "applications")?;
    file_applications.sort_by_key(|(id, _)| *id);
    built_applications.sort_by_key(|(id, _)| *id);

    check.objects = (file_objects.len(), built_objects.len());
    check.fields = (file_fields.len() + missing.len(), built_fields.len());
    check.applications = (file_applications.len(), built_applications.len());
    let found = &mut check.differences;
    compare_lists(
        "objects",
        &file_objects,
        &built_objects,
        &object_name,
        found,
    );
    compare_lists("fields", &file_fields, &built_fields, &field_name, found);
    compare_lists(
        "applications",
        &file_applications,
        &built_applications,
        &application_name,
        found,
    );

    let mut without_tails = file.clone();
    if let Some(fields) = without_tails
        .get_mut("fields")
        .and_then(Value::as_array_mut)
    {
        let missing: BTreeSet<&str> = missing.iter().map(|(id, _)| *id).collect();
        fields.retain(|node| {
            node.get("id")
                .and_then(Value::as_str)
                .is_none_or(|id| !missing.contains(id))
        });
    }
    let model = |document: &Value, name: &str| {
        workspace_from_api_json(document)
            .map_err(|e| anyhow!("the definitions of the {name} do not load: {e}"))
    };
    if model(&without_tails, "file")? != model(built, "state")? {
        check
            .differences
            .push("the two give different models of the workspace".into());
    }
    Ok(check)
}

type Node<'a> = (&'a str, &'a Map<String, Value>);

fn compare_lists(
    list: &str,
    file: &[Node],
    built: &[Node],
    name: &dyn Fn(&str, &Map<String, Value>) -> String,
    out: &mut Vec<String>,
) {
    let in_file: BTreeMap<&str, &Map<String, Value>> = file.iter().copied().collect();
    let in_built: BTreeMap<&str, &Map<String, Value>> = built.iter().copied().collect();
    for (id, node) in file {
        let Some(other) = in_built.get(id) else {
            out.push(format!("{}: not in the state", name(id, node)));
            continue;
        };
        let more = other.keys().filter(|key| !node.contains_key(*key));
        for key in node.keys().chain(more) {
            let (a, b) = (node.get(key), other.get(key));
            // as text: equal JSON whose keys are in another order is not the same document
            if a.map(Value::to_string) != b.map(Value::to_string) {
                out.push(format!(
                    "{}.{key}: file {}, state {}",
                    name(id, node),
                    short(a),
                    short(b)
                ));
            }
        }
    }
    for (id, node) in built {
        if !in_file.contains_key(id) {
            out.push(format!("{}: not in the file", name(id, node)));
        }
    }
    let common = |nodes: &[Node], other: &BTreeMap<&str, &Map<String, Value>>| -> Vec<String> {
        nodes
            .iter()
            .filter(|(id, _)| other.contains_key(id))
            .map(|(id, _)| (*id).to_owned())
            .collect()
    };
    let (a, b) = (common(file, &in_built), common(built, &in_file));
    if let Some(place) = a.iter().zip(&b).position(|(x, y)| x != y) {
        out.push(format!(
            "the order of the {list}: at {place} the file has {} and the state {}",
            a[place], b[place]
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const WORKSPACE: &str = "20202020-0000-4000-8000-000000000001";

    fn id(n: u32) -> String {
        format!("20202020-0000-4000-8000-{n:012}")
    }

    fn field(n: u32, name: &str, settings: Value) -> Value {
        json!({ "id": id(n), "universalIdentifier": id(n), "name": name, "type": "TEXT",
                "isNullable": true, "isUnique": false, "isActive": true, "isSystem": false,
                "defaultValue": null, "options": null, "settings": settings, "morphId": null,
                "objectMetadataId": id(10), "relation": null, "morphRelations": null })
    }

    fn head() -> Value {
        let mut head = field(28, "target", json!({}));
        head["type"] = json!("MORPH_RELATION");
        head["morphId"] = json!(id(90));
        head["morphRelations"] = json!([{ "type": "MANY_TO_ONE", "sourceFieldMetadata": { "id": id(27) },
            "targetObjectMetadata": { "id": id(10) }, "targetFieldMetadata": { "id": id(21) } }]);
        head
    }

    fn document(fields: Vec<Value>) -> Value {
        let object = |n: u32, singular: &str| {
            json!({ "id": id(n), "universalIdentifier": id(n), "nameSingular": singular,
                    "namePlural": format!("{singular}s"), "isActive": true, "isSystem": false,
                    "isRemote": false, "applicationId": id(80) })
        };
        json!({ "workspaceId": WORKSPACE, "objects": [object(10, "note"), object(11, "pet")],
                "fields": fields,
                "applications": [{ "id": id(80), "universalIdentifier": id(81), "name": "App" },
                                 { "id": id(82), "universalIdentifier": id(83), "name": "Other" }] })
    }

    fn settings() -> Value {
        json!({ "a": 1, "b": 2 })
    }

    fn built() -> Value {
        document(vec![
            head(),
            field(22, "body", settings()),
            field(21, "title", json!({})),
        ])
    }

    #[test]
    fn equal_but_for_a_tail_a_head_names() {
        let file = document(vec![
            head(),
            field(27, "targetPet", json!({})),
            field(22, "body", settings()),
            field(21, "title", json!({})),
        ]);
        let mut file = file;
        file["applications"].as_array_mut().unwrap().reverse();
        let check = compare_definitions(&file, &built()).unwrap();
        assert_eq!(check.differences, Vec::<String>::new());
        assert_eq!(
            check.missing_tails,
            [format!("field note.targetPet {}", id(27))]
        );
        assert_eq!((check.fields, check.objects), ((4, 3), (2, 2)));
        assert_eq!(check_exit_code(&check), 0);
        assert!(check_report(&check).contains("4 in the file, 3 in the state"));
    }

    #[test]
    fn a_missing_field_no_head_names_is_a_difference() {
        let mut file = built();
        let more = field(20, "stray", json!({}));
        file["fields"].as_array_mut().unwrap().push(more);
        let check = compare_definitions(&file, &built()).unwrap();
        assert!(check.missing_tails.is_empty());
        assert_eq!(
            check.differences,
            [
                format!("field note.stray {}: not in the state", id(20)),
                "the two give different models of the workspace".into()
            ]
        );
        assert_eq!(check_exit_code(&check), 1);
        // and the other way round
        let check = compare_definitions(&built(), &file).unwrap();
        assert!(check.differences[0].ends_with("not in the file"));
    }

    #[test]
    fn the_order_of_keys_objects_and_fields_and_every_value_count() {
        let differences = |change: &dyn Fn(&mut Value)| {
            let mut state = built();
            change(&mut state);
            compare_definitions(&built(), &state).unwrap().differences
        };
        let reordered = differences(&|state| {
            state["fields"][1]["settings"] = json!({ "b": 2, "a": 1 });
        });
        assert!(reordered[0].starts_with("field note.body") && reordered[0].contains(".settings:"));

        let swapped = differences(&|state| state["fields"].as_array_mut().unwrap().swap(1, 2));
        assert!(swapped[0].starts_with("the order of the fields: at 1"));

        let swapped = differences(&|state| state["objects"].as_array_mut().unwrap().swap(0, 1));
        assert!(swapped[0].starts_with("the order of the objects: at 0"));

        let renamed = differences(&|state| state["applications"][0]["name"] = json!("X"));
        assert_eq!(renamed.len(), 1);
        assert!(renamed[0].contains(".name: file \"App\", state \"X\""));

        let moved = differences(&|state| state["workspaceId"] = json!(id(2)));
        assert_eq!(moved.len(), 2, "the id and the model: {moved:?}");
    }

    #[test]
    fn the_report_shows_the_first_twenty_differences() {
        let check = DefinitionsCheck {
            differences: (0..25).map(|n| format!("difference {n}")).collect(),
            ..Default::default()
        };
        let report = check_report(&check);
        assert!(report.contains("25 differences"));
        assert!(report.contains("difference 19") && !report.contains("difference 20"));
        assert!(report.contains("and 5 more"));
    }
}
