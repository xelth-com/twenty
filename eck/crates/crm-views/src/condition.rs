//! The tree of a visibility restriction (`conditionalAvailability`): the reference's schema of its nodes, then the names it may use.
//! A tree with one fault of a recorded kind is refused in the reference's words; any other faulty tree is unsettled.

use serde_json::{Map, Value};

use crate::rules::Rules;

pub enum Condition {
    Valid,
    Fault {
        path: String,
        fault: String,
    },
    /// A variable, function or operator that is not there for navigation items: the first one, the node before its children.
    Unknown(String),
    Unsettled(String),
}

struct Walk<'a> {
    rules: &'a Rules,
    faults: Vec<(String, String)>,
    unsettled: Option<String>,
    nodes: u64,
    unknown: Option<String>,
}

pub fn check(rules: &Rules, node: &Value) -> Condition {
    let mut walk = Walk {
        rules,
        faults: Vec::new(),
        unsettled: None,
        nodes: 0,
        unknown: None,
    };
    walk.node(node, "");
    let max = rules
        .get("condition.max_nodes")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    match (walk.unsettled, walk.faults.len()) {
        (Some(why), _) => Condition::Unsettled(why),
        (None, 0) if walk.nodes > max => Condition::Unsettled("a restriction too large".into()),
        (None, 0) => walk.unknown.map_or(Condition::Valid, Condition::Unknown),
        (None, 1) => {
            let (path, fault) = walk.faults.remove(0);
            Condition::Fault { path, fault }
        }
        _ => Condition::Unsettled("a restriction with several faults".into()),
    }
}

fn is_identifier(s: &str) -> bool {
    let first = |c: char| c.is_ascii_alphabetic() || c == '_' || c == '$';
    s.starts_with(first) && s.chars().all(|c| first(c) || c.is_ascii_digit())
}

impl Walk<'_> {
    fn fault(&mut self, path: &str, key: &str, params: &[(&str, &str)]) {
        let Some(mut text) = self.rules.string(&format!("condition.faults.{key}")) else {
            return self.unsettle(format!("a restriction with a fault of the kind {key}"));
        };
        for (name, value) in params {
            text = text.replace(&format!("{{{name}}}"), value);
        }
        self.faults.push((path.to_owned(), text));
    }

    fn unsettle(&mut self, why: impl Into<String>) {
        self.unsettled.get_or_insert(why.into());
    }

    fn name(&mut self, list: &str, name: &str) {
        if self.unknown.is_none() && !self.rules.has_in_list(&format!("condition.{list}"), name) {
            self.unknown = Some(name.to_owned());
        }
    }

    fn node(&mut self, node: &Value, path: &str) {
        self.nodes += 1;
        let m = match node {
            Value::Object(m) => m,
            Value::Array(_) => return self.fault(path, "array", &[]),
            Value::Number(_) => return self.fault(path, "number", &[]),
            Value::String(_) => return self.fault(path, "string", &[]),
            _ => return self.fault(path, "other", &[]),
        };
        let at = |key: &str| match path {
            "" => key.to_owned(),
            p => format!("{p}.{key}"),
        };
        match m.get("type").and_then(Value::as_str) {
            Some("LITERAL") => {
                self.keys(m, path, &["value"]);
                match m.get("value") {
                    Some(Value::Null) => self.fault(&at("value"), "value", &[]),
                    Some(Value::String(_) | Value::Number(_) | Value::Bool(_)) => {}
                    _ => self.unsettle("a literal without a plain value"),
                }
            }
            Some("VARIABLE") => {
                self.keys(m, path, &["path"]);
                let Some(variable) = m.get("path").and_then(Value::as_str) else {
                    return self.unsettle("a variable without a path");
                };
                if !variable.split('.').all(is_identifier) {
                    return self.fault(&at("path"), "path", &[]);
                }
                if variable
                    .split('.')
                    .any(|s| ["__proto__", "constructor", "prototype"].contains(&s))
                {
                    return self.unsettle("a variable of a forbidden name");
                }
                let first = variable.split('.').next().unwrap_or_default();
                self.name("variables", first);
            }
            Some("FIELD") => {
                self.keys(
                    m,
                    path,
                    &[
                        "record",
                        "fieldUniversalIdentifier",
                        "relationFieldUniversalIdentifier",
                        "subFieldName",
                        "isPreviousValue",
                    ],
                );
                let said = |k: &str| {
                    m.get(k)
                        .is_none_or(|v| v.as_str().is_some_and(|s| !s.is_empty()))
                };
                let fits = m.contains_key("fieldUniversalIdentifier")
                    && [
                        "fieldUniversalIdentifier",
                        "relationFieldUniversalIdentifier",
                        "subFieldName",
                    ]
                    .into_iter()
                    .all(said)
                    && m.get("isPreviousValue").is_none_or(Value::is_boolean)
                    && m.get("record")
                        .is_none_or(|v| v.as_str().is_some_and(is_identifier));
                if !fits {
                    return self.unsettle("a field that is not as the schema has it");
                }
                match m.get("record").and_then(Value::as_str) {
                    Some(record) => self.name("variables", record),
                    None => {
                        self.unknown.get_or_insert_with(|| "record".to_owned());
                    }
                }
            }
            Some("COMPARISON") => {
                self.keys(m, path, &["operator", "left", "right"]);
                match m.get("operator") {
                    Some(Value::String(o)) if self.rules.has_in_list("condition.operators", o) => {}
                    Some(Value::String(_)) => self.fault(&at("operator"), "operator", &[]),
                    _ => self.unsettle("a comparison without an operator"),
                }
                self.child(m, "left", &at("left"));
                self.child(m, "right", &at("right"));
            }
            Some("GROUP") => {
                self.keys(m, path, &["logicalOperator", "children"]);
                if !matches!(
                    m.get("logicalOperator").and_then(Value::as_str),
                    Some("AND" | "OR")
                ) {
                    self.unsettle("a group without a logical operator");
                }
                match m.get("children").and_then(Value::as_array) {
                    None => self.unsettle("a group without children"),
                    Some(c) if c.is_empty() => self.fault(&at("children"), "children", &[]),
                    Some(c) => self.list(c, &at("children")),
                }
            }
            Some("NOT") => {
                self.keys(m, path, &["child"]);
                self.child(m, "child", &at("child"));
            }
            Some("FUNCTION_CALL") => {
                self.keys(m, path, &["functionName", "arguments"]);
                match m.get("functionName").and_then(Value::as_str) {
                    Some(f) if is_identifier(f) => self.name("functions", f),
                    _ => self.unsettle("a call without the name of a function"),
                }
                match m.get("arguments").and_then(Value::as_array) {
                    None => self.unsettle("a call without arguments"),
                    Some(c) => self.list(c, &at("arguments")),
                }
            }
            _ => self.fault(&at("type"), "type", &[]),
        }
    }

    fn list(&mut self, nodes: &[Value], path: &str) {
        for (n, child) in nodes.iter().enumerate() {
            self.node(child, &format!("{path}.{n}"));
        }
    }

    fn child(&mut self, m: &Map<String, Value>, key: &str, path: &str) {
        match m.get(key) {
            Some(child) => self.node(child, path),
            None => self.unsettle(format!("a node without {key}")),
        }
    }

    fn keys(&mut self, m: &Map<String, Value>, path: &str, known: &[&str]) {
        let other: Vec<&String> = m
            .keys()
            .filter(|k| *k != "type" && !known.contains(&k.as_str()))
            .collect();
        match other[..] {
            [] => {}
            [key] => self.fault(path, "key", &[("key", key)]),
            _ => self.unsettle("a node with several unknown keys"),
        }
    }
}
