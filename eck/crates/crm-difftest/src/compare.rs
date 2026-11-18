//! Pure JSON comparison for the differential tester (WP-006).
//!
//! `compare` walks two JSON values and reports every difference with a path
//! such as `/data/people/edges/3/node/name`. No I/O, no globals: everything
//! here is unit-testable in isolation.

#![allow(dead_code)] // wired together by main.rs in the remaining step of WP-006

use serde_json::{Map, Value};
use std::fmt;

/// The class of a difference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// Different scalar, different type, missing or extra key, different
    /// array length, different element.
    Value,
    /// An object has the same keys and values but in a different order.
    KeyOrder,
}

impl Class {
    pub fn as_str(self) -> &'static str {
        match self {
            Class::Value => "value",
            Class::KeyOrder => "key_order",
        }
    }
}

impl fmt::Display for Class {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One side of a comparison: a value, or the absence of a key.
#[derive(Debug, Clone, PartialEq)]
pub enum Side {
    Present(Value),
    Missing,
}

impl Side {
    pub fn present(&self) -> Option<&Value> {
        match self {
            Side::Present(v) => Some(v),
            Side::Missing => None,
        }
    }

    /// Rendering for reports, truncated to `max` characters.
    pub fn render(&self, max: usize) -> String {
        let full = self.to_string();
        if full.chars().count() <= max {
            full
        } else {
            let mut cut: String = full.chars().take(max).collect();
            cut.push('…');
            cut
        }
    }
}

impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Side::Missing => f.write_str("<missing>"),
            Side::Present(v) => write!(f, "{v}"),
        }
    }
}

/// A single difference between two JSON documents.
#[derive(Debug, Clone, PartialEq)]
pub struct Difference {
    pub class: Class,
    pub path: String,
    pub a: Side,
    pub b: Side,
}

/// Compare two JSON values and return every difference.
///
/// Numbers are equal only if `serde_json` considers them equal: `1` and
/// `1.0` are a `value` difference, on purpose.
pub fn compare(a: &Value, b: &Value) -> Vec<Difference> {
    let mut diffs = Vec::new();
    walk(a, b, "", &mut diffs);
    diffs
}

/// The path as reported for a difference at `path` (the root is `/`).
fn display_path(path: &str) -> &str {
    if path.is_empty() {
        "/"
    } else {
        path
    }
}

fn join(path: &str, segment: &str) -> String {
    if path.is_empty() {
        format!("/{segment}")
    } else {
        format!("{path}/{segment}")
    }
}

fn walk(a: &Value, b: &Value, path: &str, out: &mut Vec<Difference>) {
    match (a, b) {
        (Value::Object(ma), Value::Object(mb)) => walk_objects(a, b, ma, mb, path, out),
        (Value::Array(xa), Value::Array(xb)) => walk_arrays(a, b, xa, xb, path, out),
        _ => {
            if a != b {
                out.push(Difference {
                    class: Class::Value,
                    path: display_path(path).to_owned(),
                    a: Side::Present(a.clone()),
                    b: Side::Present(b.clone()),
                });
            }
        }
    }
}

fn walk_objects(
    a: &Value,
    b: &Value,
    ma: &Map<String, Value>,
    mb: &Map<String, Value>,
    path: &str,
    out: &mut Vec<Difference>,
) {
    for (k, va) in ma {
        match mb.get(k) {
            Some(vb) => walk(va, vb, &join(path, k), out),
            None => out.push(Difference {
                class: Class::Value,
                path: join(path, k),
                a: Side::Present(va.clone()),
                b: Side::Missing,
            }),
        }
    }
    for (k, vb) in mb {
        if !ma.contains_key(k) {
            out.push(Difference {
                class: Class::Value,
                path: join(path, k),
                a: Side::Missing,
                b: Side::Present(vb.clone()),
            });
        }
    }
    // Map equality in serde_json is order-independent, so equal maps with
    // different key sequences differ in order and in nothing else.
    if ma.len() == mb.len() && ma == mb && ma.keys().ne(mb.keys()) {
        out.push(Difference {
            class: Class::KeyOrder,
            path: display_path(path).to_owned(),
            a: Side::Present(a.clone()),
            b: Side::Present(b.clone()),
        });
    }
}

fn walk_arrays(
    a: &Value,
    b: &Value,
    xa: &[Value],
    xb: &[Value],
    path: &str,
    out: &mut Vec<Difference>,
) {
    if xa.len() != xb.len() {
        out.push(Difference {
            class: Class::Value,
            path: display_path(path).to_owned(),
            a: Side::Present(a.clone()),
            b: Side::Present(b.clone()),
        });
    }
    // Arrays compare in order, element by element, over the common prefix.
    for (i, (va, vb)) in xa.iter().zip(xb).enumerate() {
        walk(va, vb, &join(path, &i.to_string()), out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn equal_documents() {
        let a =
            json!({"data": {"people": {"edges": [{"node": {"name": "Alice"}}]}}, "errors": null});
        assert!(compare(&a, &a).is_empty());
        assert!(compare(&json!([1, "x", null]), &json!([1, "x", null])).is_empty());
    }

    #[test]
    fn changed_scalar_deep_in_nested_array() {
        let a = json!({"data": {"people": {"edges": [
            {"node": {"name": "Alice"}},
            {"node": {"name": "Bob"}},
        ]}}});
        let mut b = a.clone();
        b["data"]["people"]["edges"][1]["node"]["name"] = json!("Robert");
        let diffs = compare(&a, &b);
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].path, "/data/people/edges/1/node/name");
        assert_eq!(diffs[0].class, Class::Value);
    }

    #[test]
    fn missing_key() {
        let diffs = compare(&json!({"a": 1}), &json!({}));
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].class, Class::Value);
        assert_eq!(diffs[0].path, "/a");
        assert_eq!(diffs[0].b, Side::Missing);
        assert_eq!(diffs[0].a, Side::Present(json!(1)));
    }

    #[test]
    fn extra_key() {
        let diffs = compare(&json!({"a": 1}), &json!({"a": 1, "b": 2}));
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].class, Class::Value);
        assert_eq!(diffs[0].path, "/b");
        assert_eq!(diffs[0].a, Side::Missing);
    }

    #[test]
    fn arrays_of_different_length() {
        let diffs = compare(&json!({"edges": [1, 2]}), &json!({"edges": [1, 2, 3]}));
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].class, Class::Value);
        assert_eq!(diffs[0].path, "/edges");
    }

    #[test]
    fn one_versus_one_point_zero() {
        let diffs = compare(&json!({"n": 1}), &json!({"n": 1.0}));
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].class, Class::Value);
        assert_eq!(diffs[0].path, "/n");
        assert_eq!(diffs[0].a.to_string(), "1");
        assert_eq!(diffs[0].b.to_string(), "1.0");
    }

    #[test]
    fn null_versus_missing_key() {
        let diffs = compare(&json!({"x": null}), &json!({}));
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].class, Class::Value);
        assert_eq!(diffs[0].path, "/x");
        assert_eq!(diffs[0].a, Side::Present(Value::Null));
        assert_eq!(diffs[0].b, Side::Missing);
    }

    #[test]
    fn key_order_only() {
        let a = json!({"a": 1, "b": 2});
        let b = json!({"b": 2, "a": 1});
        let diffs = compare(&a, &b);
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].class, Class::KeyOrder);
        assert_eq!(diffs[0].path, "/");
    }

    #[test]
    fn different_types() {
        let diffs = compare(&json!({"x": "1"}), &json!({"x": 1}));
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].class, Class::Value);
        assert_eq!(diffs[0].path, "/x");
    }

    #[test]
    fn render_truncates() {
        let side = Side::Present(json!("x".repeat(300)));
        assert_eq!(side.render(200).chars().count(), 201);
        assert_eq!(Side::Missing.render(200), "<missing>");
    }
}
