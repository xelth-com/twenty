//! What a change of the data model does to the records of an object (WP-087, 3.3): rules, each a pure function of the stored record, and
//! conditions the records must meet afterwards. Whoever needs the record after a change - the store, a reader of the event log, a test -
//! gets it from [`apply_rules`].

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::document::Data;
use crate::leaf::is_identifier;

mod follow;

pub use follow::records_follow;

/// What happens to every record of one object, soft-deleted ones too.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordEdit {
    pub object: Uuid,
    /// In this order, each on the outcome of the one before.
    pub rules: Vec<Rule>,
    /// Read after the rules. One that does not hold refuses the whole change.
    pub conditions: Vec<Condition>,
}

/// The form in which the log of the records keeps rules. A rule that changes its meaning, or a new one, is a new form.
pub const RULES_VERSION: u64 = 1;

/// Keys are stored keys, values are in stored form. "Empty" is absent, null, or an object with parts whose every part is empty; the `{}`
/// of a RAW_JSON field is a value. As JSON it is the form [`RULES_VERSION`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "rule", rename_all = "camelCase", deny_unknown_fields)]
pub enum Rule {
    /// Sets the key where it is empty.
    Fill {
        key: String,
        value: Value,
    },
    Drop {
        key: String,
    },
    /// The value goes to `to`, `from` is gone. An empty one goes, and `to` stays.
    Move {
        from: String,
        to: String,
    },
    /// Text equal to a first of a pair becomes its second, all pairs at once; in a list, each element.
    MapValues {
        key: String,
        pairs: Vec<(String, Option<String>)>,
    },
    /// Removes the records and the table of an object that is removed.
    RemoveAll,
}

/// A path is the segments under the record's data.
#[derive(Debug, Clone, PartialEq)]
pub enum Condition {
    /// No two records have the same values at all paths.
    NoDuplicates {
        paths: Vec<Vec<String>>,
        /// Soft-deleted records are not compared.
        live_only: bool,
    },
    /// The path is empty in no record.
    NoNulls { path: Vec<String> },
}

/// Why the records do not allow a change; `ids`: up to 100, by id.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ModelRefusal {
    /// `values`: what the records `ids` share, one per path of the condition.
    #[error("records of the object {object} have the same values (condition {condition})")]
    Duplicates {
        object: Uuid,
        condition: usize,
        values: Vec<Value>,
        ids: Vec<Uuid>,
    },
    #[error("records of the object {object} have no value (condition {condition})")]
    Nulls {
        object: Uuid,
        condition: usize,
        ids: Vec<Uuid>,
    },
    #[error("records of the object {object} hold something under `{key}` already")]
    Occupied {
        object: Uuid,
        key: String,
        ids: Vec<Uuid>,
    },
    /// Of all objects of the change together.
    #[error("the change {what} {records} records, more than the {limit} it may")]
    TooLarge {
        what: Budget,
        records: u64,
        limit: u64,
    },
}

/// What the size of a change is measured in. A [`Rule::RemoveAll`] counts as neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Budget {
    /// The records whose document the rules of their object change.
    Edits,
    /// The records a rule or a condition is asked of, found or not.
    Looks,
}

impl fmt::Display for Budget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Budget::Edits => "edits",
            Budget::Looks => "looks at",
        })
    }
}

/// What the rules make of one record.
#[derive(Debug, Clone, PartialEq)]
pub enum Applied {
    /// Its document holds what it held: it is not written.
    Untouched,
    Edited(Data),
    Removed,
}

/// A record that holds a value where a rule would move another to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occupied {
    pub key: String,
}

impl RecordEdit {
    /// Whether the rules and conditions can be meant: a mistake of whoever planned them, whatever the records hold.
    pub fn check(&self) -> Result<(), String> {
        let object = self.object;
        if self.rules.contains(&Rule::RemoveAll)
            && (self.rules.len() > 1 || !self.conditions.is_empty())
        {
            return Err(format!(
                "the records of {object} are removed: nothing else can be done to them"
            ));
        }
        for rule in &self.rules {
            for key in rule.keys() {
                if !is_identifier(key) || matches!(key, "id" | "deletedAt") {
                    return Err(format!("no rule for {object} may name the key {key:?}"));
                }
            }
            match rule {
                Rule::Fill { key, value } if is_empty(Some(value)) => {
                    return Err(format!("`{key}` of {object} is filled with nothing"));
                }
                Rule::Move { from, to } if from == to => {
                    return Err(format!("`{from}` of {object} is moved to itself"));
                }
                Rule::MapValues { key, pairs } => {
                    let mut seen = HashSet::new();
                    for (from, _) in pairs {
                        if !seen.insert(from) {
                            return Err(format!(
                                "the value {from:?} of `{key}` of {object} is mapped twice"
                            ));
                        }
                    }
                }
                _ => {}
            }
        }
        for condition in &self.conditions {
            let paths = condition.paths();
            let named = |path: &Vec<String>| {
                !path.is_empty() && path.iter().all(|segment| is_identifier(segment))
            };
            if paths.is_empty() || !paths.iter().all(named) {
                return Err(format!("a condition for {object} names no path"));
            }
        }
        Ok(())
    }
}

impl Rule {
    fn keys(&self) -> Vec<&str> {
        match self {
            Rule::Fill { key, .. } | Rule::Drop { key } | Rule::MapValues { key, .. } => {
                vec![key.as_str()]
            }
            Rule::Move { from, to } => vec![from.as_str(), to.as_str()],
            Rule::RemoveAll => Vec::new(),
        }
    }
}

impl Condition {
    pub fn paths(&self) -> &[Vec<String>] {
        match self {
            Condition::NoDuplicates { paths, .. } => paths,
            Condition::NoNulls { path } => std::slice::from_ref(path),
        }
    }

    /// The values no other record may have too; `None`: this record is not compared. As a write judges it: under one path an empty text
    /// is unset, under several only null is.
    pub fn compared<'a>(&self, record: &'a Data) -> Option<Vec<&'a Value>> {
        let Condition::NoDuplicates { paths, live_only } = self else {
            return None;
        };
        if *live_only && record.get("deletedAt").is_some_and(|at| !at.is_null()) {
            return None;
        }
        let unset = |value: &Value| {
            value.is_null() || (paths.len() == 1 && value.as_str().is_some_and(str::is_empty))
        };
        paths
            .iter()
            .map(|path| at(record, path).filter(|value| !unset(value)))
            .collect()
    }

    /// Whether a record breaks this alone.
    pub fn broken_by(&self, record: &Data) -> bool {
        match self {
            Condition::NoNulls { path } => is_empty(at(record, path)),
            Condition::NoDuplicates { .. } => false,
        }
    }
}

fn at<'a>(record: &'a Data, path: &[String]) -> Option<&'a Value> {
    let (first, rest) = path.split_first()?;
    rest.iter()
        .try_fold(record.get(first)?, |value, segment| value.get(segment))
}

/// The record after the rules.
pub fn apply_rules(record: &Data, rules: &[Rule]) -> Result<Applied, Occupied> {
    let mut next = record.clone();
    for rule in rules {
        match rule {
            Rule::Fill { key, value } => {
                if is_empty(next.get(key)) {
                    next.insert(key.clone(), value.clone());
                }
            }
            Rule::Drop { key } => {
                next.remove(key);
            }
            Rule::Move { from, to } => {
                let moved = next.remove(from).unwrap_or(Value::Null);
                if is_empty(next.get(to)) {
                    if !moved.is_null() {
                        next.insert(to.clone(), moved);
                    }
                } else if !is_empty(Some(&moved)) {
                    return Err(Occupied { key: to.clone() });
                }
            }
            Rule::MapValues { key, pairs } => {
                if let Some(mapped) = next.get(key).and_then(|value| mapped(value, pairs)) {
                    next.insert(key.clone(), mapped);
                }
            }
            Rule::RemoveAll => return Ok(Applied::Removed),
        }
    }
    Ok(if same(record, &next) {
        Applied::Untouched
    } else {
        Applied::Edited(next)
    })
}

/// Whether two documents hold the same, an absent key being a null one.
fn same(a: &Data, b: &Data) -> bool {
    let within = |a: &Data, b: &Data| {
        a.iter()
            .all(|(key, value)| b.get(key).unwrap_or(&Value::Null) == value)
    };
    within(a, b) && within(b, a)
}

/// Absent, null, or an object with parts whose every part is empty. `{}` is a value.
pub fn is_empty(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => true,
        Some(Value::Object(parts)) => {
            !parts.is_empty() && parts.values().all(|part| is_empty(Some(part)))
        }
        Some(_) => false,
    }
}

/// `None`: no pair speaks of the value.
fn mapped(value: &Value, pairs: &[(String, Option<String>)]) -> Option<Value> {
    let of = |text: &str| {
        let (_, to) = pairs.iter().find(|(from, _)| from == text)?;
        Some(to.clone().map_or(Value::Null, Value::String))
    };
    match value {
        Value::String(text) => of(text),
        Value::Array(elements) => {
            let mapped: Vec<Option<Value>> = elements
                .iter()
                .map(|element| element.as_str().and_then(of))
                .collect();
            if mapped.iter().all(Option::is_none) {
                return None;
            }
            let mut kept: Vec<Value> = Vec::new();
            for (element, mapped) in elements.iter().zip(mapped) {
                let element = mapped.unwrap_or_else(|| element.clone());
                if !element.is_null() && !kept.contains(&element) {
                    kept.push(element);
                }
            }
            Some(if kept.is_empty() {
                Value::Null
            } else {
                Value::Array(kept)
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn data(value: Value) -> Data {
        value.as_object().unwrap().clone()
    }

    fn fill(key: &str, value: Value) -> Rule {
        let key = key.into();
        Rule::Fill { key, value }
    }

    fn drop_of(key: &str) -> Rule {
        Rule::Drop { key: key.into() }
    }

    fn moved(from: &str, to: &str) -> Rule {
        Rule::Move {
            from: from.into(),
            to: to.into(),
        }
    }

    fn map(key: &str, pairs: &[(&str, Option<&str>)]) -> Rule {
        Rule::MapValues {
            key: key.into(),
            pairs: pairs
                .iter()
                .map(|(from, to)| (from.to_string(), to.map(str::to_string)))
                .collect(),
        }
    }

    /// The record after the rules; the record itself where it is not edited.
    fn after(record: Value, rules: &[Rule]) -> Value {
        match apply_rules(&data(record.clone()), rules).unwrap() {
            Applied::Untouched => record,
            Applied::Edited(next) => Value::Object(next),
            Applied::Removed => panic!("removed"),
        }
    }

    fn untouched(record: Value, rules: &[Rule]) {
        assert_eq!(apply_rules(&data(record), rules), Ok(Applied::Untouched));
    }

    #[test]
    fn a_fill_sets_what_is_empty_and_nothing_else() {
        let price = json!({"amountMicros": null, "currencyCode": "EUR"});
        let rule = [fill("price", price.clone())];
        for empty in [
            json!({}),
            json!({"price": null}),
            json!({"price": {"amountMicros": null, "currencyCode": null}}),
        ] {
            assert_eq!(after(empty, &rule), json!({ "price": price }));
        }
        untouched(
            json!({"price": {"amountMicros": 1, "currencyCode": null}}),
            &rule,
        );
        let rule = [fill("a", json!("x"))];
        for value in [json!(""), json!(false), json!(0), json!([]), json!({})] {
            untouched(json!({ "a": value }), &rule);
        }
    }

    #[test]
    fn a_drop_of_nothing_is_no_edit() {
        assert_eq!(
            after(json!({"a": "", "b": 1}), &[drop_of("a")]),
            json!({"b": 1})
        );
        untouched(json!({"b": 1}), &[drop_of("a")]);
        untouched(json!({"a": null, "b": 1}), &[drop_of("a")]);
        let parts = json!({"a": {"amountMicros": null, "currencyCode": null}});
        assert_eq!(after(parts, &[drop_of("a")]), json!({}));
    }

    #[test]
    fn a_move_takes_the_value_along_and_never_over_another() {
        let rule = [moved("a", "b")];
        assert_eq!(after(json!({"a": 1}), &rule), json!({"b": 1}));
        assert_eq!(after(json!({"a": 1, "b": null}), &rule), json!({"b": 1}));
        assert_eq!(after(json!({"a": "", "c": 2}), &rule)["b"], json!(""));
        untouched(json!({"c": 1}), &rule);
        untouched(json!({"a": null}), &rule);
        untouched(json!({"a": null, "b": 2}), &rule);
        assert_eq!(
            apply_rules(&data(json!({"a": 1, "b": 2})), &rule),
            Err(Occupied { key: "b".into() })
        );
        let parts = json!({"a": {"x": null}, "b": 2});
        assert_eq!(after(parts, &rule), json!({"b": 2}));
        let no_parts = data(json!({"a": {}, "b": 2}));
        assert!(apply_rules(&no_parts, &rule).is_err());
    }

    #[test]
    fn two_names_swap_through_a_third() {
        let rules = [moved("a", "c"), moved("b", "a"), moved("c", "b")];
        assert_eq!(
            after(json!({"a": 1, "b": 2}), &rules),
            json!({"a": 2, "b": 1})
        );
        assert_eq!(after(json!({"a": 1}), &rules), json!({"b": 1}));
        untouched(json!({"a": 1, "b": 1}), &rules);
    }

    #[test]
    fn all_pairs_are_mapped_at_once() {
        let swap = [map("a", &[("A", Some("B")), ("B", Some("A"))])];
        assert_eq!(after(json!({"a": "A"}), &swap), json!({"a": "B"}));
        assert_eq!(after(json!({"a": "B"}), &swap), json!({"a": "A"}));
        assert_eq!(
            after(json!({"a": ["A", "C", "B"]}), &swap),
            json!({"a": ["B", "C", "A"]})
        );
        untouched(json!({"a": "C"}), &swap);
        untouched(json!({"a": null}), &swap);
        untouched(json!({}), &swap);
        untouched(json!({"a": ["A"]}), &[map("a", &[("A", Some("A"))])]);
    }

    #[test]
    fn a_list_loses_what_is_mapped_to_nothing_and_what_became_a_double() {
        let rule = [map("a", &[("A", None), ("B", Some("C"))])];
        assert_eq!(after(json!({"a": "A"}), &rule), json!({"a": null}));
        assert_eq!(
            after(json!({"a": ["B", "A", "D", "C"]}), &rule),
            json!({"a": ["C", "D"]})
        );
        assert_eq!(after(json!({"a": ["A"]}), &rule), json!({"a": null}));
        untouched(json!({"a": []}), &rule);
        untouched(json!({"a": ["D", "D"]}), &rule);
    }

    #[test]
    fn rules_run_in_their_order() {
        let rules = [
            fill("a", json!("A")),
            map("a", &[("A", Some("B"))]),
            moved("a", "b"),
        ];
        assert_eq!(after(json!({"a": null}), &rules), json!({"b": "B"}));
        assert_eq!(
            apply_rules(&data(json!({"a": 1})), &[Rule::RemoveAll]),
            Ok(Applied::Removed)
        );
    }

    #[test]
    fn duplicates_are_judged_as_a_write_judges_them() {
        let path = |path: &str| path.split('.').map(str::to_string).collect::<Vec<_>>();
        let one = Condition::NoDuplicates {
            paths: vec![path("emails.primaryEmail")],
            live_only: true,
        };
        let held = data(json!({"emails": {"primaryEmail": "a@example.dev"}}));
        assert_eq!(one.compared(&held), Some(vec![&json!("a@example.dev")]));
        for other in [
            json!({"emails": {"primaryEmail": ""}}),
            json!({"emails": {"primaryEmail": null}}),
            json!({"emails": null}),
            json!({}),
            json!({"emails": {"primaryEmail": "a@example.dev"}, "deletedAt": "2026-12-25T09:30:00.000000Z"}),
        ] {
            assert_eq!(one.compared(&data(other)), None);
        }
        let several = Condition::NoDuplicates {
            paths: vec![path("a"), path("b")],
            live_only: false,
        };
        let deleted = data(json!({"a": "", "b": 1, "deletedAt": "2026-12-25T09:30:00.000000Z"}));
        assert_eq!(
            several.compared(&deleted),
            Some(vec![&json!(""), &json!(1)])
        );
        assert_eq!(several.compared(&data(json!({"a": "x"}))), None);
    }

    #[test]
    fn an_empty_text_is_a_value_where_none_may_be_null() {
        let path = vec!["a".to_string()];
        let condition = Condition::NoNulls { path };
        assert!(!condition.broken_by(&data(json!({"a": ""}))));
        assert!(condition.broken_by(&data(json!({"a": null}))));
        assert!(condition.broken_by(&data(json!({}))));
    }

    #[test]
    fn a_value_of_parts_is_none_when_every_part_is() {
        let no_nulls = |path: &str| Condition::NoNulls {
            path: path.split('.').map(str::to_string).collect(),
        };
        let half = data(json!({"a": {"amountMicros": 1, "currencyCode": null}}));
        assert!(!no_nulls("a").broken_by(&half));
        assert!(no_nulls("a.currencyCode").broken_by(&half));
        let none = data(json!({"a": {"amountMicros": null, "currencyCode": null}}));
        assert!(no_nulls("a").broken_by(&none));
        assert!(no_nulls("a.amountMicros").broken_by(&data(json!({"a": null}))));
        assert!(!no_nulls("a").broken_by(&data(json!({"a": {}}))));
    }

    #[test]
    fn a_change_that_is_too_large_says_in_what() {
        let refusal = |what| ModelRefusal::TooLarge {
            what,
            records: 7,
            limit: 5,
        };
        assert_eq!(
            refusal(Budget::Edits).to_string(),
            "the change edits 7 records, more than the 5 it may"
        );
        assert!(refusal(Budget::Looks).to_string().contains("looks at 7"));
    }

    #[test]
    fn an_edit_nobody_can_mean_is_an_error() {
        let edit = |rules: Vec<Rule>, conditions: Vec<Condition>| RecordEdit {
            object: Uuid::nil(),
            rules,
            conditions,
        };
        let no_nulls = |path: Vec<String>| Condition::NoNulls { path };
        assert_eq!(edit(vec![Rule::RemoveAll], vec![]).check(), Ok(()));
        let rules = vec![fill("a", json!("x")), moved("a", "b"), drop_of("c")];
        assert_eq!(
            edit(rules, vec![no_nulls(vec!["b".into()])]).check(),
            Ok(())
        );
        for (rules, conditions) in [
            (vec![Rule::RemoveAll, drop_of("a")], vec![]),
            (vec![Rule::RemoveAll], vec![no_nulls(vec!["a".into()])]),
            (vec![drop_of("a.b")], vec![]),
            (vec![drop_of("id")], vec![]),
            (vec![fill("a", Value::Null)], vec![]),
            (vec![moved("a", "a")], vec![]),
            (vec![map("a", &[("A", None), ("A", Some("B"))])], vec![]),
            (vec![], vec![no_nulls(vec![])]),
            (
                vec![],
                vec![Condition::NoDuplicates {
                    paths: vec![],
                    live_only: true,
                }],
            ),
        ] {
            assert!(edit(rules, conditions).check().is_err());
        }
    }
}
