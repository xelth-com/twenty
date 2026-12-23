//! Test support: loads and replays the golden files of
//! `eck/contract/js-golden/` (format: its README.md). Compiled for tests
//! only. The rows are what upstream's real code and Node itself returned;
//! nothing here edits, filters or weakens a row.
//!
//! Tagged JS values (README): `{"$js": "undefined" | "NaN" | "Infinity" |
//! "-Infinity" | "-0" | "Set" | "Date" | "function"}`. An object property
//! whose value is the `undefined` tag equals an absent property.

#![allow(dead_code)] // shared test support: helpers are used by later fixes

use serde_json::{json, Map, Value};

/// What a golden row says the function throws.
#[derive(Debug, Clone)]
pub struct Throws {
    pub message: String,
    pub code: Option<String>,
    pub user_friendly_message: Option<String>,
}

/// One row of a golden file.
#[derive(Debug, Clone)]
pub struct Row {
    /// Position in the file's `rows` array (what a failure report names).
    pub index: usize,
    pub function: Option<String>,
    pub fixture: Option<String>,
    pub input: Value,
    pub output: Option<Value>,
    pub throws: Option<Throws>,
    pub expressible: bool,
    pub optional: bool,
}

#[derive(Debug, Clone)]
pub struct Golden {
    pub function: String,
    pub fixtures: Option<Value>,
    pub rows: Vec<Row>,
}

/// What a Rust function did with a row's input.
#[derive(Debug, Clone)]
pub enum Outcome {
    /// The result in tagged form (see [`num`], [`undefined`]).
    Output(Value),
    Throws {
        message: String,
        code: Option<String>,
        user_friendly_message: Option<String>,
    },
    /// The current Rust API cannot take this input (a failure for a
    /// required row; a counted skip for an `optional` one).
    Unsupported(String),
}

/// JSON allows an unpaired surrogate escape (a backslash-u escape of
/// D800..DFFF without its partner); a Rust `String` cannot hold one and
/// `serde_json` refuses it. Such an escape is replaced by U+FFFD before
/// parsing. It occurs only in rows that no Rust API can take (an object key
/// or a string made of a lone surrogate, `optional` rows): the row still
/// loads and counts, and its result is compared with the text as decoded
/// here.
fn replace_lone_surrogates(json_text: &str) -> String {
    let bytes = json_text.as_bytes();
    let hex4 = |at: usize| -> Option<u32> {
        let digits = json_text.get(at..at + 4)?;
        u32::from_str_radix(digits, 16).ok()
    };
    let mut out = String::with_capacity(json_text.len());
    let mut i = 0;
    let mut last = 0;
    while i < bytes.len() {
        if bytes[i] != b'\\' {
            i += 1;
            continue;
        }
        if bytes.get(i + 1) != Some(&b'u') {
            i += 2; // any other escape, an escaped backslash included
            continue;
        }
        match hex4(i + 2) {
            Some(0xD800..=0xDBFF) => {
                let paired = bytes.get(i + 6) == Some(&b'\\')
                    && bytes.get(i + 7) == Some(&b'u')
                    && matches!(hex4(i + 8), Some(0xDC00..=0xDFFF));
                if paired {
                    i += 12;
                } else {
                    out.push_str(&json_text[last..i]);
                    out.push_str("\\ufffd");
                    i += 6;
                    last = i;
                }
            }
            Some(0xDC00..=0xDFFF) => {
                out.push_str(&json_text[last..i]);
                out.push_str("\\ufffd");
                i += 6;
                last = i;
            }
            _ => i += 6,
        }
    }
    out.push_str(&json_text[last..]);
    out
}

/// Parse a golden file's text.
pub fn load(json_text: &str) -> Golden {
    // a few rows are nested deeper than serde_json's default limit of 128
    // (the dev-dependency enables `unbounded_depth`)
    let text = replace_lone_surrogates(json_text);
    let mut deserializer = serde_json::Deserializer::from_str(&text);
    deserializer.disable_recursion_limit();
    let doc = <Value as serde::Deserialize>::deserialize(&mut deserializer)
        .expect("golden file is valid JSON");
    let rows = doc["rows"]
        .as_array()
        .expect("golden file has rows")
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let throws = row.get("throws").map(|t| Throws {
                message: t["message"].as_str().unwrap_or_default().to_string(),
                code: t.get("code").and_then(|c| c.as_str()).map(String::from),
                user_friendly_message: t
                    .get("userFriendlyMessage")
                    .and_then(|c| c.as_str())
                    .map(String::from),
            });
            Row {
                index,
                function: row
                    .get("function")
                    .and_then(|f| f.as_str())
                    .map(String::from),
                fixture: row
                    .get("fixture")
                    .and_then(|f| f.as_str())
                    .map(String::from),
                input: row.get("input").cloned().unwrap_or(Value::Null),
                output: row.get("output").cloned(),
                throws,
                expressible: row
                    .get("expressible")
                    .and_then(|e| e.as_bool())
                    .unwrap_or(true),
                optional: row
                    .get("optional")
                    .and_then(|e| e.as_bool())
                    .unwrap_or(false),
            }
        })
        .collect();
    Golden {
        function: doc
            .get("function")
            .and_then(|f| f.as_str())
            .unwrap_or_default()
            .to_string(),
        fixtures: doc.get("fixtures").cloned(),
        rows,
    }
}

/// The tag name of a `{"$js": ...}` value.
pub fn tag(value: &Value) -> Option<&str> {
    value.get("$js").and_then(|t| t.as_str())
}

/// The tagged `undefined`.
pub fn undefined() -> Value {
    json!({ "$js": "undefined" })
}

/// A number in tagged form: NaN, the infinities and `-0` become tags.
pub fn num(number: f64) -> Value {
    if number.is_nan() {
        return json!({ "$js": "NaN" });
    }
    if number == f64::INFINITY {
        return json!({ "$js": "Infinity" });
    }
    if number == f64::NEG_INFINITY {
        return json!({ "$js": "-Infinity" });
    }
    if number == 0.0 && number.is_sign_negative() {
        return json!({ "$js": "-0" });
    }
    serde_json::Number::from_f64(number)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

/// A tagged or plain JSON number as `f64` (`None` for other tags and non
/// numbers).
pub fn as_f64_tagged(value: &Value) -> Option<f64> {
    match tag(value) {
        Some("NaN") => Some(f64::NAN),
        Some("Infinity") => Some(f64::INFINITY),
        Some("-Infinity") => Some(f64::NEG_INFINITY),
        Some("-0") => Some(-0.0),
        Some(_) => None,
        None => value.as_f64(),
    }
}

/// Tagged to plain JSON. `Ok(None)` is `undefined` (also a property whose
/// value is the tag: it is dropped). NaN, the infinities, `-0`, `Set`,
/// `Date` and `function` cannot live in a `serde_json::Value`: `Err`.
pub fn clean(value: &Value) -> Result<Option<Value>, String> {
    match value {
        Value::Object(map) if map.contains_key("$js") => match tag(value) {
            Some("undefined") => Ok(None),
            other => Err(format!("tagged {}", other.unwrap_or("?"))),
        },
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                match clean(item)? {
                    Some(x) => out.push(x),
                    None => return Err("nested undefined in array".into()),
                }
            }
            Ok(Some(Value::Array(out)))
        }
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, item) in map {
                if let Some(cleaned) = clean(item)? {
                    out.insert(key.clone(), cleaned);
                }
            }
            Ok(Some(Value::Object(out)))
        }
        other => Ok(Some(other.clone())),
    }
}

/// [`clean`] where `undefined` is an error too.
pub fn clean_required(value: &Value) -> Result<Value, String> {
    clean(value)?.ok_or_else(|| "undefined".to_string())
}

/// `request.query.<key>` of a request-shaped input as a cleaned value.
pub fn query_param(input: &Value, key: &str) -> Result<Option<Value>, String> {
    match input.get("query").and_then(|q| q.get(key)) {
        None => Ok(None),
        Some(value) => clean(value),
    }
}

/// Equality of two tagged values: objects compare as sets of defined
/// properties (a property tagged `undefined` equals an absent one), numbers
/// by `f64` value, everything else structurally.
pub fn tagged_eq(a: &Value, b: &Value) -> bool {
    // a negative zero that a JSON parser produced is the tagged `-0`
    let negative_zero = |v: &Value| v.as_f64().is_some_and(|x| x == 0.0 && x.is_sign_negative());
    if (negative_zero(a) && tag(b) == Some("-0")) || (negative_zero(b) && tag(a) == Some("-0")) {
        return true;
    }
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| tagged_eq(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            let defined = |m: &Map<String, Value>| -> Vec<String> {
                m.iter()
                    .filter(|(_, v)| tag(v) != Some("undefined"))
                    .map(|(k, _)| k.clone())
                    .collect()
            };
            let (kx, ky) = (defined(x), defined(y));
            kx.len() == ky.len()
                && kx
                    .iter()
                    .all(|k| y.get(k).is_some_and(|other| tagged_eq(&x[k], other)))
        }
        _ => a == b,
    }
}

/// Object key order of two values (a `{"$js": ...}` tagged number is a leaf): `true` when every object that both
/// values hold lists its keys in the same order. [`tagged_eq`] compares objects as sets, this checks the order.
pub fn key_order_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y))
            if !x.contains_key("$js") && !y.contains_key("$js") =>
        {
            x.keys().eq(y.keys()) && x.iter().all(|(k, v)| key_order_eq(v, &y[k]))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| key_order_eq(p, q))
        }
        _ => true,
    }
}

/// Counts of one replay.
#[derive(Debug, Default, Clone, Copy)]
pub struct Stats {
    /// Rows in the file.
    pub rows: usize,
    /// Required rows that were replayed (the N of GLM_FIXES.md).
    pub replayed: usize,
    /// Optional rows replayed through the port.
    pub optional_replayed: usize,
    /// Optional rows the port's API cannot take (counted, not hidden).
    pub optional_skipped: usize,
    /// Optional rows replayed whose result differs from the golden one (a
    /// declared difference, e.g. `JSON.parse` vs serde_json: counted, listed
    /// in the log; a mismatch of a REQUIRED row panics).
    pub optional_mismatched: usize,
    /// Rows with `expressible: false`.
    pub not_expressible: usize,
}

fn describe(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Output(value) => format!("output {value}"),
        Outcome::Throws {
            message,
            code,
            user_friendly_message,
        } => format!("throws {message:?} code={code:?} friendly={user_friendly_message:?}"),
        Outcome::Unsupported(why) => format!("unsupported ({why})"),
    }
}

fn matches(row: &Row, outcome: &Outcome) -> bool {
    match (&row.throws, &row.output, outcome) {
        (
            Some(expected),
            _,
            Outcome::Throws {
                message,
                code,
                user_friendly_message,
            },
        ) => {
            message == &expected.message
                && match &expected.code {
                    Some(c) => code.as_deref() == Some(c.as_str()),
                    None => true,
                }
                && match &expected.user_friendly_message {
                    Some(f) => user_friendly_message.as_deref() == Some(f.as_str()),
                    None => true,
                }
        }
        (None, Some(expected), Outcome::Output(got)) => tagged_eq(expected, got),
        _ => false,
    }
}

/// Replay every row of `golden` through `run`. Rows with
/// `expressible: false` are skipped and counted. Panics (reporting the
/// first five failures: file row index, input, expected, got) when a
/// replayed row differs; `GOLDEN_SHOW=<n>` raises the number reported. A
/// panic inside `run` is caught and reported as a failing row.
pub fn replay<F>(name: &str, golden: &Golden, mut run: F) -> Stats
where
    F: FnMut(&Row) -> Outcome,
{
    let mut stats = Stats {
        rows: golden.rows.len(),
        ..Stats::default()
    };
    let mut failures: Vec<String> = Vec::new();
    let mut failed = 0usize;
    for row in &golden.rows {
        if !row.expressible {
            stats.not_expressible += 1;
            continue;
        }
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(row)));
        let outcome = caught.unwrap_or_else(|_| Outcome::Unsupported("PANIC".to_string()));
        let panicked = matches!(&outcome, Outcome::Unsupported(why) if why == "PANIC");
        if row.optional && !panicked {
            if let Outcome::Unsupported(_) = outcome {
                stats.optional_skipped += 1;
                continue;
            }
            stats.optional_replayed += 1;
        } else if !row.optional {
            stats.replayed += 1;
        }
        if !matches(row, &outcome) && row.optional {
            stats.optional_mismatched += 1;
            if std::env::var("GOLDEN_SHOW_OPTIONAL").is_ok() {
                eprintln!(
                    "optional mismatch {name} row {} ({:?}): input {} -> {}",
                    row.index,
                    row.function,
                    row.input.to_string().chars().take(100).collect::<String>(),
                    describe(&outcome).chars().take(80).collect::<String>()
                );
            }
        } else if !matches(row, &outcome) {
            failed += 1;
            let show: usize = std::env::var("GOLDEN_SHOW")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(5);
            if failures.len() < show {
                let expected = match (&row.throws, &row.output) {
                    (Some(t), _) => format!(
                        "throws {:?} code={:?} friendly={:?}",
                        t.message, t.code, t.user_friendly_message
                    ),
                    (None, Some(o)) => format!("output {o}"),
                    _ => "nothing".to_string(),
                };
                failures.push(format!(
                    "  {name} row {} (function {:?}{}{}):\n    input    {}\n    expected {}\n    got      {}",
                    row.index,
                    row.function,
                    row.fixture
                        .as_ref()
                        .map(|f| format!(", fixture {f}"))
                        .unwrap_or_default(),
                    if row.optional { ", optional" } else { "" },
                    row.input,
                    expected,
                    describe(&outcome)
                ));
            }
        }
    }
    if failed > 0 {
        panic!(
            "{name}: {failed} of {} replayed rows fail; first {}:\n{}",
            stats.replayed + stats.optional_replayed,
            failures.len(),
            failures.join("\n")
        );
    }
    stats
}

/// A tagged golden value as the validators' [`crate::js::JsValue`]: the tags
/// `undefined`, `NaN`, `Infinity`, `-Infinity` and `-0` map to
/// `Undefined` / `Number`; any other value is borrowed from `holder`, the
/// cleaned plain JSON of `value` (build it with [`clean`]). A tag nested in
/// an array or object cannot be borrowed (`Err`).
pub fn js_value_of<'a>(
    value: &'a Value,
    holder: &'a Option<Value>,
) -> Result<crate::js::JsValue<'a>, String> {
    use crate::js::JsValue;
    match tag(value) {
        Some("undefined") => Ok(JsValue::Undefined),
        Some("NaN") => Ok(JsValue::Number(f64::NAN)),
        Some("Infinity") => Ok(JsValue::Number(f64::INFINITY)),
        Some("-Infinity") => Ok(JsValue::Number(f64::NEG_INFINITY)),
        Some("-0") => Ok(JsValue::Number(-0.0)),
        Some(other) => Err(format!("tagged {other}")),
        None => match holder {
            Some(cleaned) => Ok(JsValue::from(Some(cleaned))),
            None => Err("nested tag".into()),
        },
    }
}

/// The tagged form of a [`crate::js::JsValue`] result.
pub fn tagged_js_value(value: &crate::js::JsValue<'_>) -> Value {
    use crate::js::JsValue;
    match value {
        JsValue::Undefined => undefined(),
        JsValue::Number(number) => num(*number),
        other => other.to_json(),
    }
}

/// A value without the composite parts of v2.74.0: for rows whose upstream code is gone in that release, which
/// can only be generated from v2.59.3.
pub(crate) fn without_new_parts(value: &Value) -> Value {
    let new_part = |name: &str, rich_text: bool| {
        matches!(name, "categories" | "primaryPhoneCategory") || (rich_text && name == "files")
    };
    let name_of = |item: &Value| item["name"].as_str().map(String::from).unwrap_or_default();
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(key, _)| !new_part(key, map.contains_key("markdown")))
                .map(|(key, item)| (key.clone(), without_new_parts(item)))
                .collect(),
        ),
        Value::Array(items) => {
            let rich_text = items.iter().any(|item| name_of(item) == "markdown");
            Value::Array(
                items
                    .iter()
                    .filter(|item| !new_part(&name_of(item), rich_text))
                    .map(without_new_parts)
                    .collect(),
            )
        }
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_loader_decodes_all_tags() {
        let golden = load(include_str!(
            "../../../contract/js-golden/lodash-camelcase.json"
        ));
        assert_eq!(golden.rows.len(), 638);
        assert!(golden.rows.iter().all(|r| r.expressible && !r.optional));

        // The tag rules, on a hand-made document.
        let doc = load(
            r#"{"function":"f","rows":[
              {"input":{"$js":"NaN"},"output":{"$js":"-0"}},
              {"input":1,"throws":{"message":"m","code":null,"class":"C"}},
              {"input":{"$js":"function"},"expressible":false,"output":1},
              {"input":2,"output":{"a":{"$js":"undefined"}},"optional":true,"why":"w"}]}"#,
        );
        assert_eq!(doc.rows.len(), 4);
        assert_eq!(
            as_f64_tagged(&doc.rows[0].input).map(f64::is_nan),
            Some(true)
        );
        assert!(as_f64_tagged(doc.rows[0].output.as_ref().unwrap())
            .is_some_and(|z| z == 0.0 && z.is_sign_negative()));
        assert_eq!(doc.rows[1].throws.as_ref().unwrap().code, None);
        assert!(!doc.rows[2].expressible);
        assert!(doc.rows[3].optional);
        assert_eq!(clean(&undefined()), Ok(None));
        assert!(clean(&json!({"$js": "Set", "values": []})).is_err());
        assert_eq!(
            clean(&json!({"a": {"$js": "undefined"}, "b": 1})),
            Ok(Some(json!({"b": 1})))
        );
        // undefined property == absent property; numbers compare by value.
        assert!(tagged_eq(&json!({"a": {"$js": "undefined"}}), &json!({})));
        assert!(tagged_eq(&json!(1), &json!(1.0)));
        assert!(!tagged_eq(&json!({"a": 1}), &json!({"a": 2})));
        assert!(!tagged_eq(&num(f64::NAN), &num(0.0)));
        assert_eq!(num(-0.0), json!({"$js": "-0"}));
        assert_eq!(num(f64::NEG_INFINITY), json!({"$js": "-Infinity"}));
    }
}
