//! Shared helpers of the tail of the porting queue (Q-040 to Q-055). Everything here is new code of the tail
//! worker: it exists so that the tail modules do not edit the modules of the first part of the queue (which another
//! worker is repairing) and so that the types the tail items share are defined once. See
//! `eck/docs/PORT_TAIL_LOG.md` for what each tail module relies on.

/// A value that may be `undefined` (key absent), `null` or present: the three states upstream's TypeScript
/// distinguishes with `isUndefined` / `isNull` / `isDefined`.
#[derive(Debug, Clone, PartialEq)]
pub enum Nullish<T> {
    Undefined,
    Null,
    Value(T),
}

impl<T> Nullish<T> {
    /// `isDefined(x)` of twenty-shared (`x !== undefined && x !== null`; see
    /// `packages/twenty-shared/src/utils/validation/isDefined.ts`).
    pub fn is_defined(&self) -> bool {
        matches!(self, Nullish::Value(_))
    }

    pub fn value(&self) -> Option<&T> {
        match self {
            Nullish::Value(v) => Some(v),
            _ => None,
        }
    }
}

/// `ViewFilterOperand` of `packages/twenty-shared/src/types/ViewFilterOperand.ts`, every member, same strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ViewFilterOperand {
    Is,
    IsNotNull,
    IsNot,
    LessThanOrEqual,
    GreaterThanOrEqual,
    IsBefore,
    IsAfter,
    Contains,
    DoesNotContain,
    IsEmpty,
    IsNotEmpty,
    IsRelative,
    IsInPast,
    IsInFuture,
    IsToday,
    VectorSearch,
}

impl ViewFilterOperand {
    pub const ALL: [ViewFilterOperand; 16] = [
        ViewFilterOperand::Is,
        ViewFilterOperand::IsNotNull,
        ViewFilterOperand::IsNot,
        ViewFilterOperand::LessThanOrEqual,
        ViewFilterOperand::GreaterThanOrEqual,
        ViewFilterOperand::IsBefore,
        ViewFilterOperand::IsAfter,
        ViewFilterOperand::Contains,
        ViewFilterOperand::DoesNotContain,
        ViewFilterOperand::IsEmpty,
        ViewFilterOperand::IsNotEmpty,
        ViewFilterOperand::IsRelative,
        ViewFilterOperand::IsInPast,
        ViewFilterOperand::IsInFuture,
        ViewFilterOperand::IsToday,
        ViewFilterOperand::VectorSearch,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            ViewFilterOperand::Is => "IS",
            ViewFilterOperand::IsNotNull => "IS_NOT_NULL",
            ViewFilterOperand::IsNot => "IS_NOT",
            ViewFilterOperand::LessThanOrEqual => "LESS_THAN_OR_EQUAL",
            ViewFilterOperand::GreaterThanOrEqual => "GREATER_THAN_OR_EQUAL",
            ViewFilterOperand::IsBefore => "IS_BEFORE",
            ViewFilterOperand::IsAfter => "IS_AFTER",
            ViewFilterOperand::Contains => "CONTAINS",
            ViewFilterOperand::DoesNotContain => "DOES_NOT_CONTAIN",
            ViewFilterOperand::IsEmpty => "IS_EMPTY",
            ViewFilterOperand::IsNotEmpty => "IS_NOT_EMPTY",
            ViewFilterOperand::IsRelative => "IS_RELATIVE",
            ViewFilterOperand::IsInPast => "IS_IN_PAST",
            ViewFilterOperand::IsInFuture => "IS_IN_FUTURE",
            ViewFilterOperand::IsToday => "IS_TODAY",
            ViewFilterOperand::VectorSearch => "VECTOR_SEARCH",
        }
    }

    pub fn parse(text: &str) -> Option<ViewFilterOperand> {
        ViewFilterOperand::ALL
            .iter()
            .copied()
            .find(|o| o.as_str() == text)
    }
}

/// `Object.entries(object)` order of a JSON object: integer-like keys (canonical array indices, `0` ..
/// `4294967294`, no leading zeros or signs) first in ascending numeric order, then the other keys in insertion
/// order. `serde_json` (built with `preserve_order`) keeps the order of the source text, which differs from
/// JavaScript's whenever an integer-like key is not first.
pub fn object_entries_in_js_order(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Vec<(&String, &serde_json::Value)> {
    fn array_index(key: &str) -> Option<u64> {
        if key.is_empty() || key.len() > 10 || !key.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if key.len() > 1 && key.starts_with('0') {
            return None;
        }
        let value: u64 = key.parse().ok()?;
        if value <= 4_294_967_294 {
            Some(value)
        } else {
            None
        }
    }
    let mut indexed: Vec<(u64, &String, &serde_json::Value)> = Vec::new();
    let mut others: Vec<(&String, &serde_json::Value)> = Vec::new();
    for (key, value) in object {
        match array_index(key) {
            Some(index) => indexed.push((index, key, value)),
            None => others.push((key, value)),
        }
    }
    indexed.sort_by_key(|entry| entry.0);
    indexed
        .into_iter()
        .map(|(_, key, value)| (key, value))
        .chain(others)
        .collect()
}

/// JavaScript's string comparison (`a < b`): by UTF-16 code unit, which differs from Rust's byte order for
/// supplementary-plane characters against U+E000..U+FFFF.
pub fn js_string_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Helpers for tests that replay `eck/contract/js-golden/*.json` files (format: `eck/contract/js-golden/README.md`).
#[cfg(test)]
pub mod golden {
    use serde_json::Value;

    /// The `rows` of a golden file.
    pub fn rows(text: &str) -> Vec<Value> {
        let doc: Value = serde_json::from_str(text).expect("golden file is valid JSON");
        doc["rows"].as_array().expect("rows").clone()
    }

    /// `{"$js": "<tag>"}` -> `<tag>`.
    pub fn tag(value: &Value) -> Option<&str> {
        value.as_object().and_then(|o| {
            if !o.is_empty() {
                o.get("$js").and_then(|t| t.as_str())
            } else {
                None
            }
        })
    }

    pub fn is_undefined(value: &Value) -> bool {
        tag(value) == Some("undefined")
    }

    /// Property of an object input: `None` when the key is absent OR carries the `undefined` tag.
    pub fn get<'a>(object: &'a Value, key: &str) -> Option<&'a Value> {
        object.get(key).filter(|v| !is_undefined(v))
    }

    /// A tagged or plain JSON number as `f64` (`NaN`, `Infinity`, `-Infinity`, `-0` tags included).
    pub fn number(value: &Value) -> f64 {
        match tag(value) {
            Some("NaN") => f64::NAN,
            Some("Infinity") => f64::INFINITY,
            Some("-Infinity") => f64::NEG_INFINITY,
            Some("-0") => -0.0,
            _ => value.as_f64().expect("number"),
        }
    }

    /// Replace the tagged `undefined` of an object's properties by absence (recursively), so a result can be
    /// compared with `==`; arrays keep their positions (a tagged undefined in an array stays `null`).
    pub fn strip_undefined(value: &Value) -> Value {
        match value {
            Value::Object(map) if tag(value).is_none() => {
                let mut out = serde_json::Map::new();
                for (k, v) in map {
                    if !is_undefined(v) {
                        out.insert(k.clone(), strip_undefined(v));
                    }
                }
                Value::Object(out)
            }
            Value::Array(items) => Value::Array(
                items
                    .iter()
                    .map(|v| {
                        if is_undefined(v) {
                            Value::Null
                        } else {
                            strip_undefined(v)
                        }
                    })
                    .collect(),
            ),
            other => other.clone(),
        }
    }
}
