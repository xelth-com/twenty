//! The data of the rule (`compat/view-rules.json`, derived from the recordings by `corpus/tools/derive-view-rules.mjs`) and what
//! is built from it: the refusals in the reference's four forms. No message of the reference is a literal in this crate.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::{json, Map, Value};

const EMBEDDED: &str = include_str!("../../../compat/view-rules.json");

/// The data file, parsed once.
#[derive(Debug)]
pub struct Rules {
    raw: Value,
}

/// A refusal in the reference's words: the HTTP status and the whole body.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    /// The key of the clause in the data file (`refusals` or `inner_errors`), for a test and a log - never shown to a user.
    pub key: String,
    pub status: u16,
    pub body: Value,
}

/// A request the rule does not serve, with the reason. The caller refuses it by name; it is never an effect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsupported {
    /// A short stable code, one of [`REASONS`].
    pub code: &'static str,
    pub detail: String,
}

/// The reasons a request is `unsupported` (listed in `docs/notes/view-editing.md` (b)).
pub const REASONS: &[(&str, &str)] = &[
    ("mutation-not-served", "a mutation outside the seventeen of the frontend (WP-064 decision 1); the data file says why per mutation"),
    ("index-view-not-observed", "a write to an engine-owned default view (key INDEX) or to a child of one that the observation did not show: only an updateView of name, icon or isCompact on a view that holds the override entry the observation met is served (`index_views.write`); a destroy never"),
    ("view-type", "a view of a type other than TABLE and KANBAN, made, switched to, or written (decision 1; doc 14 open 8)"),
    ("unlisted", "an UNLISTED view: its reads and events depend on who asks (decision 2; doc 14 rule 14)"),
    ("object-not-readable", "a view of an object the caller may not read (decision 3; doc 14 open 2)"),
    ("guest-and-no-view", "a caller without the views flag writing to a view that does not exist: permission or lookup first is not observed (doc 14 open 4)"),
    ("reference-database-error", "the reference answers with its own database's text (an id that exists, a null in a column that is not null, an id that is no uuid): an accident of another database (decision 4)"),
    ("not-observed", "a case the recordings do not settle (listed per clause in the note)"),
    ("lookup-not-recorded", "a referenced id that does not exist, for a mutation and argument the probes did not cover"),
    ("operand-not-observed", "a filter on a field type or with an operand the probes did not cover (decision 4)"),
    ("value-not-observed", "a filter value of a kind the probes did not cover for that field type and operand"),
    ("row-shape", "the stored row or the input does not fit the row type"),
    ("release-not-recorded", "the view rows are those of the release the engine serves and the rule's recordings are of another: a write to them is not settled (WP-071 stage 6 records the writes of v2.65.1)"),
    ("other-workspace", "a view of another workspace than the caller's (WP-064 stage 3, part I): one workspace per store"),
];

#[derive(Debug)]
pub enum Stop {
    Refuse(Refusal),
    Unsupported(Unsupported),
}

pub type Res<T> = Result<T, Stop>;

pub fn unsupported<T>(code: &'static str, detail: impl Into<String>) -> Res<T> {
    Err(Stop::Unsupported(Unsupported {
        code,
        detail: detail.into(),
    }))
}

impl Rules {
    pub fn embedded() -> &'static Rules {
        static R: OnceLock<Rules> = OnceLock::new();
        R.get_or_init(|| Rules::from_json(EMBEDDED).unwrap_or_else(|_| Rules::none()))
    }

    /// No data: every clause that needs a word of it is `unsupported`.
    pub(crate) fn none() -> Rules {
        Rules { raw: Value::Null }
    }

    pub fn from_json(text: &str) -> Result<Rules, serde_json::Error> {
        Ok(Rules {
            raw: serde_json::from_str(text)?,
        })
    }

    /// A path of the data file, `a.b.c`.
    pub fn get(&self, path: &str) -> Option<&Value> {
        let mut v = &self.raw;
        for p in path.split('.') {
            v = v.get(p)?;
        }
        Some(v)
    }

    /// A key of the data file whose own name has dots in it (`refusals`, `inner_errors`).
    fn entry(&self, section: &str, key: &str) -> Option<&Value> {
        self.raw.get(section)?.get(key)
    }

    pub fn str_list(&self, path: &str) -> Vec<String> {
        self.get(path)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn string(&self, path: &str) -> Option<String> {
        self.get(path).and_then(Value::as_str).map(str::to_string)
    }

    pub fn has_in_list(&self, path: &str, item: &str) -> bool {
        self.get(path)
            .and_then(Value::as_array)
            .is_some_and(|a| a.iter().any(|x| x.as_str() == Some(item)))
    }

    // ---- the four forms ------------------------------------------------------------------------------------------------------

    fn fill<K: AsRef<str>, V: AsRef<str>>(template: &str, params: &[(K, V)]) -> String {
        let mut s = template.to_string();
        for (k, v) in params {
            s = s.replace(&format!("{{{}}}", k.as_ref()), v.as_ref());
        }
        s
    }

    /// A refusal that is one error (the GraphQL coercion form, HTTP 400, no `data`; or the resolver form, HTTP 200, `data` null).
    pub fn plain(&self, key: &str, params: &[(&str, &str)]) -> Res<Stop> {
        let Some(r) = self.entry("refusals", key) else {
            return unsupported("not-observed", format!("no recorded refusal {key}"));
        };
        let text = |k: &str| {
            r.get(k)
                .and_then(Value::as_str)
                .map(|t| Self::fill(t, params))
        };
        let (Some(message), Some(code), Some(friendly)) =
            (text("message"), text("code"), text("userFriendlyMessage"))
        else {
            return unsupported(
                "not-observed",
                format!("the recorded refusal {key} is incomplete"),
            );
        };
        let status = r.get("status").and_then(Value::as_u64).unwrap_or(200) as u16;
        let mut ext = Map::new();
        // the recorded order of the keys, where the data has it
        let ordered = |mut ext: Map<String, Value>| -> Value {
            let keys = r.get("keys").and_then(Value::as_array);
            let first = keys.into_iter().flatten().filter_map(Value::as_str);
            let mut sorted: Map<String, Value> = first
                .filter_map(|k| Some((k.to_owned(), ext.shift_remove(k)?)))
                .collect();
            sorted.extend(ext);
            Value::Object(sorted)
        };
        let body = if status == 400 {
            ext.insert("http".into(), json!({"status": 400}));
            ext.insert("code".into(), json!(code));
            if r.get("carriesValue").and_then(Value::as_bool) == Some(true) {
                let value = params
                    .iter()
                    .find(|(k, _)| *k == "value")
                    .map(|(_, v)| *v)
                    .unwrap_or_default();
                ext.insert("value".into(), json!(value));
            }
            ext.insert("userFriendlyMessage".into(), json!(friendly));
            json!({"errors": [{"message": message, "extensions": ordered(ext)}]})
        } else {
            ext.insert("code".into(), json!(code));
            if let Some(sub) = r.get("subCode") {
                ext.insert("subCode".into(), sub.clone());
            }
            ext.insert("userFriendlyMessage".into(), json!(friendly));
            json!({"errors": [{"message": message, "extensions": ordered(ext)}], "data": null})
        };
        Ok(Stop::Refuse(Refusal {
            key: key.to_string(),
            status,
            body,
        }))
    }

    /// The same, as an error to return.
    pub fn refuse<T>(&self, key: &str, params: &[(&str, &str)]) -> Res<T> {
        Err(self.plain(key, params)?)
    }

    /// `METADATA_VALIDATION_FAILED`: the entries (one per row that failed) with their inner errors, in order.
    pub fn validation<T>(&self, operation: &str, entries: &[Entry]) -> Res<T> {
        let Some(headline) = self
            .get("validation.headlines")
            .and_then(|h| h.get(operation))
            .and_then(Value::as_str)
        else {
            return unsupported(
                "not-observed",
                format!("no recorded validation headline for {operation}"),
            );
        };
        let mut by_name: Vec<(String, Vec<Value>)> = Vec::new();
        let mut first_friendly: Option<String> = None;
        let mut total = 0usize;
        for e in entries {
            let mut inner = Vec::new();
            for (key, params) in &e.errors {
                let Some(i) = self.entry("inner_errors", key) else {
                    return unsupported("not-observed", format!("no recorded inner error {key}"));
                };
                let text = |k: &str| {
                    i.get(k)
                        .and_then(Value::as_str)
                        .map(|t| Self::fill(t, params))
                };
                let (Some(code), Some(message)) = (i.get("code").cloned(), text("message")) else {
                    return unsupported(
                        "not-observed",
                        format!("the inner error {key} is incomplete"),
                    );
                };
                let friendly = text("userFriendlyMessage");
                if first_friendly.is_none() {
                    first_friendly = friendly.clone();
                }
                let mut item =
                    json!({"code": code, "message": message, "userFriendlyMessage": friendly});
                if i.get("carriesValue").and_then(Value::as_bool) == Some(true) {
                    let value = params.iter().find(|(k, _)| *k == "value");
                    item["value"] = json!(value.map(|(_, v)| v));
                }
                inner.push(item);
            }
            let mut fmi = Map::new();
            let keys = self
                .get("validation.flatEntityMinimalInformationKeys")
                .and_then(|k| k.get(e.metadata_name.as_str()))
                .and_then(Value::as_array);
            for k in keys.into_iter().flatten().filter_map(Value::as_str) {
                fmi.insert(
                    k.to_string(),
                    e.identifiers
                        .get(k)
                        .cloned()
                        .map(Value::String)
                        .unwrap_or(Value::Null),
                );
            }
            let item = if e.private {
                json!({"type": e.verb, "metadataName": e.metadata_name, "errors": inner,
                    "flatEntityMinimalInformation": e.identifiers})
            } else if e.verb == "delete" {
                // the one refused delete that is recorded has no status (N.field.destroy-first)
                json!({"errors": inner, "flatEntityMinimalInformation": Value::Object(fmi),
                    "metadataName": e.metadata_name, "type": e.verb})
            } else {
                json!({"status": "fail", "errors": inner, "flatEntityMinimalInformation": Value::Object(fmi),
                    "metadataName": e.metadata_name, "type": e.verb})
            };
            total += 1;
            match by_name.iter_mut().find(|(n, _)| *n == e.metadata_name) {
                Some((_, l)) => l.push(item),
                None => by_name.push((e.metadata_name.clone(), vec![item])),
            }
        }
        let mut errors = Map::new();
        let mut summary = Map::new();
        summary.insert("totalErrors".into(), json!(total));
        let mut counted = Vec::new();
        for (n, l) in by_name {
            summary.insert(n.clone(), json!(l.len()));
            counted.push(format!("{} {}", l.len(), n));
            errors.insert(n, Value::Array(l));
        }
        let many = self.string("validation.manyMessage").unwrap_or_default();
        let friendly = if total > 1 {
            many
        } else {
            first_friendly.unwrap_or_default()
        };
        let body = json!({"errors": [{"message": headline, "extensions": {
            "code": "METADATA_VALIDATION_FAILED", "errors": Value::Object(errors), "summary": Value::Object(summary),
            "userFriendlyMessage": friendly, "message": format!("Validation failed for {}", counted.join(", "))}}],
            "data": null});
        Err(Stop::Refuse(Refusal {
            key: "validation".into(),
            status: 200,
            body,
        }))
    }
}

/// One row that failed a rule of the metadata engine: `metadataName`, `create` / `update`, the inner errors (key of
/// `inner_errors`, parameters) and the identifiers of `flatEntityMinimalInformation` by key.
#[derive(Clone, Debug)]
pub struct Entry {
    pub metadata_name: String,
    pub verb: &'static str,
    pub errors: Vec<(String, Vec<(&'static str, String)>)>,
    pub identifiers: BTreeMap<String, String>,
    /// The row is under someone else's private view: such an entry has no status and names the row alone.
    pub private: bool,
}

impl Entry {
    pub fn new(metadata_name: &str, verb: &'static str) -> Entry {
        Entry {
            metadata_name: metadata_name.into(),
            verb,
            errors: Vec::new(),
            identifiers: BTreeMap::new(),
            private: false,
        }
    }

    pub fn error(mut self, key: &str) -> Entry {
        self.errors.push((key.to_string(), Vec::new()));
        self
    }

    pub fn error_with(mut self, key: &str, params: Vec<(&'static str, String)>) -> Entry {
        self.errors.push((key.to_string(), params));
        self
    }

    pub fn identify(mut self, key: &str, value: Option<&str>) -> Entry {
        if let Some(v) = value {
            self.identifiers.insert(key.to_string(), v.to_string());
        }
        self
    }
}
