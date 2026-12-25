//! Whether what a change does to the records of an object follows its definition (WP-087, 3.2, check 7). Asked before anything is written:
//! what fails here is a mistake of whoever planned the change, not of the client.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::{is_empty, Condition, RecordEdit, Rule};
use crate::document::{canonicalize, key_entries, Data, KeyEntry, KeyKind};
use crate::metadata::{FieldMetadata, ObjectMetadata};

/// What a key holds after some of the rules.
#[derive(Clone, Copy)]
enum Held<'a> {
    /// What the records held under this key before the change.
    Was(&'a KeyEntry<'a>),
    Filled,
}

fn by_key<'a>(entries: &'a [KeyEntry<'a>]) -> BTreeMap<&'a str, &'a KeyEntry<'a>> {
    entries.iter().map(|e| (e.key.as_str(), e)).collect()
}

fn options(field: &FieldMetadata) -> BTreeSet<&str> {
    let options = field.options.as_ref().and_then(Value::as_array);
    let values = options.into_iter().flatten().map(|o| o["value"].as_str());
    values.flatten().collect()
}

/// Whether a key can hold what another held: the ids of all relations are alike.
fn same_kind(a: &KeyEntry<'_>, b: &KeyEntry<'_>) -> bool {
    a.kind == b.kind && (a.kind == KeyKind::Join || a.field.field_type == b.field.field_type)
}

/// `before` and `after`: the object, which stays. Every stored key that goes is dropped or moved, a new one is empty or filled, a value that
/// no option has any more is mapped, and what may not be empty from now on is asked for.
pub fn records_follow(
    before: &ObjectMetadata,
    after: &ObjectMetadata,
    edit: Option<&RecordEdit>,
) -> Result<(), String> {
    let name = &before.name_singular;
    let (old_entries, new_entries) = (key_entries(before), key_entries(after));
    let (old, new) = (by_key(&old_entries), by_key(&new_entries));
    let mut held: BTreeMap<&str, Held<'_>> =
        old.iter().map(|(key, e)| (*key, Held::Was(e))).collect();
    let mut mapped: BTreeSet<(&str, &str)> = BTreeSet::new();
    for rule in edit.map(|e| e.rules.as_slice()).unwrap_or_default() {
        match rule {
            Rule::Fill { key, value } => {
                let given = Data::from_iter([(key.clone(), value.clone())]);
                match canonicalize(after, &given) {
                    Ok(stored) if stored.get(key) == Some(value) => {}
                    Ok(_) => {
                        return Err(format!(
                        "`{key}` of {name} is filled with a value that is not in the stored form"
                    ))
                    }
                    Err(e) => return Err(format!("`{key}` of {name} cannot be filled: {e}")),
                }
                held.entry(key).or_insert(Held::Filled);
            }
            Rule::Drop { key } => {
                if held.remove(key.as_str()).is_none() {
                    return Err(format!("{name} has no key `{key}` to drop"));
                }
            }
            Rule::Move { from, to } => {
                let Some(moved) = held.remove(from.as_str()) else {
                    return Err(format!("{name} has no key `{from}` to move"));
                };
                if let (Held::Was(moved), Some(Held::Was(there))) = (moved, held.get(to.as_str())) {
                    if !same_kind(moved, there) {
                        return Err(format!(
                            "`{from}` of {name} moves to `{to}`, which holds another type"
                        ));
                    }
                }
                held.entry(to).or_insert(moved);
            }
            Rule::MapValues { key, pairs } => {
                let of = match held.get(key.as_str()) {
                    Some(Held::Was(entry)) => entry.key.as_str(),
                    Some(Held::Filled) => key.as_str(),
                    None => return Err(format!("{name} has no key `{key}` to map values of")),
                };
                mapped.extend(pairs.iter().map(|(from, _)| (of, from.as_str())));
            }
            Rule::RemoveAll => {
                return Err(format!(
                    "the records of {name} are removed, and the object stays"
                ))
            }
        }
    }
    for (key, holds) in &held {
        let Some(entry) = new.get(key) else {
            return Err(format!(
                "`{key}` is no key of {name} after the change, and no rule takes it out of the records"
            ));
        };
        let Held::Was(was) = holds else { continue };
        if !same_kind(was, entry) {
            return Err(format!(
                "`{key}` of {name} becomes another type: no rule converts a value"
            ));
        }
        let left = options(entry.field);
        let lost = options(was.field)
            .into_iter()
            .find(|value| !left.contains(value) && !mapped.contains(&(was.key.as_str(), value)));
        if let Some(value) = lost {
            return Err(format!(
                "`{key}` of {name} has no option {value:?} any more, and no rule maps it"
            ));
        }
    }
    let targets = edit
        .into_iter()
        .flat_map(|e| &e.rules)
        .flat_map(|r| match r {
            Rule::MapValues { pairs, .. } => pairs.as_slice(),
            _ => &[],
        });
    let known: BTreeSet<&str> = new_entries.iter().flat_map(|e| options(e.field)).collect();
    for to in targets.filter_map(|(_, to)| to.as_deref()) {
        if !known.contains(to) {
            return Err(format!(
                "a value of {name} is mapped to {to:?}, which no option has"
            ));
        }
    }
    let conditions = edit.map(|e| e.conditions.as_slice()).unwrap_or_default();
    for path in conditions.iter().flat_map(Condition::paths) {
        if !path
            .first()
            .is_some_and(|key| new.contains_key(key.as_str()))
        {
            return Err(format!(
                "a condition for {name} names {path:?}, which is no key after the change"
            ));
        }
    }
    for (key, entry) in &new {
        let holds = held.get(key);
        if holds.is_none() && !is_empty(entry.field.default_value.as_ref()) {
            return Err(format!(
                "`{key}` of {name} is new and has a default, and no rule fills it"
            ));
        }
        let could_be_empty = match holds {
            Some(Held::Was(was)) => was.field.is_nullable,
            _ => true,
        };
        let asked = |c: &Condition| matches!(c, Condition::NoNulls { path } if path.len() == 1 && path[0] == *key);
        if !entry.field.is_nullable && could_be_empty && !conditions.iter().any(asked) {
            return Err(format!(
                "`{key}` of {name} may not be empty from now on, and no condition asks the records"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::metadata::FieldType;
    use crate::test_support::{field, person};

    fn object(fields: Vec<FieldMetadata>) -> ObjectMetadata {
        ObjectMetadata { fields, ..person() }
    }

    fn select(name: &str, values: &[&str]) -> FieldMetadata {
        FieldMetadata {
            options: Some(values.iter().map(|v| json!({ "value": v })).collect()),
            ..field(name, FieldType::Select)
        }
    }

    fn edit(rules: Vec<Rule>, conditions: Vec<Condition>) -> RecordEdit {
        let object = person().id;
        RecordEdit {
            object,
            rules,
            conditions,
        }
    }

    fn moved(from: &str, to: &str) -> Rule {
        let (from, to) = (from.into(), to.into());
        Rule::Move { from, to }
    }

    fn why(before: &ObjectMetadata, after: &ObjectMetadata, rules: Vec<Rule>) -> String {
        records_follow(before, after, Some(&edit(rules, vec![]))).unwrap_err()
    }

    #[test]
    fn a_key_that_goes_is_dropped_or_moved() {
        let before = object(vec![
            field("a", FieldType::Text),
            field("b", FieldType::Text),
        ]);
        let after = object(vec![
            field("c", FieldType::Text),
            field("b", FieldType::Text),
        ]);
        let none = records_follow(&before, &after, None).unwrap_err();
        assert!(none.contains("`a` is no key"), "{none}");
        for rule in [moved("a", "c"), Rule::Drop { key: "a".into() }] {
            records_follow(&before, &after, Some(&edit(vec![rule], vec![]))).unwrap();
        }
        assert!(why(&before, &after, vec![moved("a", "d")]).contains("`d` is no key"));
        assert!(why(&before, &after, vec![moved("x", "c")]).contains("no key `x`"));
        // two names swapped, by a third
        let swap = vec![moved("a", "t"), moved("b", "a"), moved("t", "b")];
        records_follow(&before, &before, Some(&edit(swap, vec![]))).unwrap();
        let number = object(vec![
            field("c", FieldType::Number),
            field("b", FieldType::Text),
        ]);
        assert!(why(&before, &number, vec![moved("a", "c")]).contains("another type"));
        assert!(why(&before, &before, vec![Rule::RemoveAll]).contains("the object stays"));
    }

    #[test]
    fn a_new_key_is_empty_or_filled_by_its_default() {
        let before = object(vec![field("a", FieldType::Text)]);
        let vip = FieldMetadata {
            default_value: Some(json!(false)),
            ..field("vip", FieldType::Boolean)
        };
        let after = object(vec![field("a", FieldType::Text), vip]);
        let fill = |value: Value| Rule::Fill {
            key: "vip".into(),
            value,
        };
        assert!(why(&before, &after, vec![]).contains("has a default"));
        assert!(why(&before, &after, vec![fill(json!("no"))]).contains("cannot be filled"));
        records_follow(
            &before,
            &after,
            Some(&edit(vec![fill(json!(false))], vec![])),
        )
        .unwrap();

        let needed = FieldMetadata {
            is_nullable: false,
            ..field("b", FieldType::Text)
        };
        let after = object(vec![field("a", FieldType::Text), needed]);
        assert!(why(&before, &after, vec![]).contains("may not be empty"));
        let path = vec!["b".to_string()];
        let asked = edit(vec![], vec![Condition::NoNulls { path }]);
        records_follow(&before, &after, Some(&asked)).unwrap();
        records_follow(&after, &after, None).unwrap();
    }

    #[test]
    fn a_value_no_option_has_any_more_is_mapped() {
        let before = object(vec![select("stage", &["NEW", "WON"])]);
        let after = object(vec![select("phase", &["NEW", "DONE"])]);
        let map = |key: &str, to: Option<&str>| Rule::MapValues {
            key: key.into(),
            pairs: vec![("WON".into(), to.map(str::to_owned))],
        };
        let renamed = || moved("stage", "phase");
        assert!(why(&before, &after, vec![renamed()]).contains("no option \"WON\""));
        for rules in [
            vec![renamed(), map("phase", Some("DONE"))],
            vec![map("stage", None), renamed()],
        ] {
            records_follow(&before, &after, Some(&edit(rules, vec![]))).unwrap();
        }
        let elsewhere = vec![renamed(), map("phase", Some("LOST"))];
        assert!(why(&before, &after, elsewhere).contains("which no option has"));
    }
}
