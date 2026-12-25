//! Pagination cursor codec, byte-compatible with Twenty's upstream
//! `cursors.util.ts`.
//!
//! A cursor names one record's position in an ordered list. Upstream builds it
//! as `base64url_without_padding(JSON.stringify({ ...orderByLeafValues, id }))`,
//! where `orderByLeafValues` holds, for each order-by leaf in order, the
//! record's value for that leaf, nested by the leaf's path. Values are
//! embedded verbatim: a timestamp, for example, must arrive as the string
//! Postgres printed it. Which values a cursor carries, and what "after a
//! cursor" selects, is [`crate::page`]'s (which also decodes the cursors
//! clients send, as leniently as Node does).
//!
//! The decoder is deliberately stricter than upstream's Node one (which skips
//! non-base64 characters and accepts any parsed JSON): here an empty cursor is
//! [`CursorError::Empty`], anything that is not base64 in either the standard
//! or the URL-safe alphabet (padding optional) is [`CursorError::NotBase64`],
//! and the decoded bytes must be UTF-8 JSON whose top level is an object. Any
//! error means the caller forwards the request upstream instead of answering
//! with an error of its own.

use base64::{
    alphabet,
    engine::{
        general_purpose::URL_SAFE_NO_PAD, DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig,
    },
    Engine as _,
};
use serde_json::{Map, Value};

/// One order-by leaf: where the value sits in the cursor object, and the value.
#[derive(Debug, Clone, PartialEq)]
pub struct CursorLeaf {
    /// Path of the leaf, e.g. `["createdAt"]` or `["name", "firstName"]`.
    pub path: Vec<String>,
    /// The JSON value to embed. `None` stands for a JavaScript `undefined`:
    /// it is assigned like any other value - the key is created or
    /// overwritten and takes or keeps its position - but keys left undefined
    /// are dropped when the object is serialised. `Some(Value::Null)` is an
    /// ordinary value and is written as `null`.
    pub value: Option<Value>,
}

/// Why a cursor could not be decoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum CursorError {
    /// The cursor is the empty string: upstream treats that as "no cursor".
    #[error("cursor is empty")]
    Empty,
    /// Not base64 under the standard or the URL-safe alphabet, with or
    /// without `=` padding.
    #[error("cursor is not base64")]
    NotBase64,
    /// The decoded bytes are not UTF-8 JSON.
    #[error("cursor does not contain UTF-8 JSON")]
    NotJson,
    /// The JSON is not an object at the top level.
    #[error("cursor JSON is not an object")]
    NotAnObject,
}

/// An insertion-ordered, string-keyed map of [`Node`]s: a vector of pairs
/// with linear lookup (cursors hold a handful of keys). `serde_json::Map`
/// cannot serve here - it is not generic over its value type - and anyway
/// the tree needs a third key state, `undefined`. Overwriting a key keeps
/// its original position, exactly like assigning to an existing property of
/// a JavaScript object.
#[derive(Debug, Default)]
struct OrderedNodes(Vec<(String, Node)>);

impl OrderedNodes {
    fn get(&self, key: &str) -> Option<&Node> {
        self.0
            .iter()
            .find(|(k, _)| k.as_str() == key)
            .map(|(_, node)| node)
    }

    fn get_mut(&mut self, key: &str) -> Option<&mut Node> {
        self.0
            .iter_mut()
            .find(|(k, _)| k.as_str() == key)
            .map(|(_, node)| node)
    }

    /// Insert, keeping the key's original position when it already exists.
    fn insert(&mut self, key: String, node: Node) {
        match self.0.iter_mut().find(|(k, _)| k.as_str() == key) {
            Some((_, slot)) => *slot = node,
            None => self.0.push((key, node)),
        }
    }
}

/// The encoding tree. `serde_json` has no `undefined`, so leaves are assigned
/// into this tree first and converted to [`Value`] only at the end, when
/// undefined keys are skipped. The final object is built as a `serde_json`
/// `Map`, which keeps insertion order because the workspace builds
/// `serde_json` with `preserve_order` (asserted in a test below).
#[derive(Debug)]
enum Node {
    /// A JavaScript `undefined`: assigned, then omitted on serialisation.
    Undefined,
    /// A leaf's JSON value, embedded as-is (`null` included).
    Value(Value),
    /// An object built by walking leaf paths.
    Object(OrderedNodes),
}

impl Node {
    /// Convert to a [`Value`], skipping undefined keys. An object whose
    /// entries are all undefined is still written, as `{}`.
    fn into_value(self) -> Value {
        match self {
            // Only reachable through a parent, which drops undefined entries.
            Node::Undefined => Value::Null,
            Node::Value(value) => value,
            Node::Object(entries) => {
                let mut object = Map::new();
                for (key, node) in entries.0 {
                    if matches!(node, Node::Undefined) {
                        continue;
                    }
                    object.insert(key, node.into_value());
                }
                Value::Object(object)
            }
        }
    }
}

/// Assign `node` at `path` in `root`, mirroring upstream's loop: missing or
/// non-object intermediate keys are replaced by fresh objects (keeping their
/// position), and the last key is simply assigned, whatever it held before.
fn assign(root: &mut OrderedNodes, path: &[String], node: Node) {
    let Some((first, rest)) = path.split_first() else {
        return; // a leaf with an empty path is ignored
    };
    if rest.is_empty() {
        root.insert(first.clone(), node);
        return;
    }
    if !matches!(root.get(first), Some(Node::Object(_))) {
        // Missing, undefined, or an earlier leaf's value: overwrite with an
        // empty object. `insert` keeps the key's original position.
        root.insert(first.clone(), Node::Object(OrderedNodes::default()));
    }
    if let Some(Node::Object(object)) = root.get_mut(first) {
        assign(object, rest, node);
    }
}

/// Build a cursor from a record's order-by leaf values and its id.
///
/// The leaves are embedded in order, nested by their paths; `"id"` is assigned
/// last (an existing top-level `id` key keeps its earlier position and takes
/// this value). The result is the compact JSON serialisation of that object,
/// base64-encoded with the URL-safe alphabet and no padding - byte-for-byte
/// what upstream's `encodeCursor` produces.
pub fn encode_cursor(leaves: &[CursorLeaf], id: &str) -> String {
    let mut root = OrderedNodes::default();
    for leaf in leaves {
        let node = match &leaf.value {
            Some(value) => Node::Value(value.clone()),
            None => Node::Undefined,
        };
        assign(&mut root, &leaf.path, node);
    }
    root.insert("id".to_owned(), Node::Value(Value::String(id.to_owned())));

    let json = serde_json::to_string(&Node::Object(root).into_value())
        .expect("serialising a JSON object cannot fail");
    URL_SAFE_NO_PAD.encode(json.as_bytes())
}

/// Decode a cursor back into its JSON object, key order preserved.
///
/// Both base64 alphabets are accepted, with or without `=` padding. Anything
/// else is an error, as are cursors whose bytes are not UTF-8 JSON or whose
/// JSON is not an object at the top level - stricter than upstream on purpose
/// (see the module documentation).
pub fn decode_cursor(cursor: &str) -> Result<Map<String, Value>, CursorError> {
    if cursor.is_empty() {
        return Err(CursorError::Empty);
    }
    let bytes = URL_SAFE_LENIENT
        .decode(cursor)
        .or_else(|_| STANDARD_LENIENT.decode(cursor))
        .map_err(|_| CursorError::NotBase64)?;
    match serde_json::from_slice::<Value>(&bytes).map_err(|_| CursorError::NotJson)? {
        Value::Object(object) => Ok(object),
        _ => Err(CursorError::NotAnObject),
    }
}

/// Look up a leaf's value in a decoded cursor: walk `path` through nested
/// objects and return the value, or `None` if any segment is missing or a
/// non-object is in the way.
pub fn leaf_value<'a>(decoded: &'a Map<String, Value>, path: &[String]) -> Option<&'a Value> {
    let (head, tail) = path.split_first()?;
    let mut current = decoded.get(head.as_str())?;
    for segment in tail {
        current = current.as_object()?.get(segment.as_str())?;
    }
    Some(current)
}

/// Standard-alphabet engine whose decoding tolerates missing padding, for
/// cursors produced with Node's `'base64'` encoder.
const STANDARD_LENIENT: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// URL-safe-alphabet engine whose decoding tolerates padding, for cursors
/// produced by Node's `'base64url'` and by this module.
const URL_SAFE_LENIENT: GeneralPurpose = GeneralPurpose::new(
    &alphabet::URL_SAFE,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

/// As Node decodes once the letters are filtered: padding and the bits left
/// over at the end do not matter.
pub(crate) const NODE_LENIENT: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::Indifferent)
        .with_decode_allow_trailing_bits(true),
);

#[cfg(test)]
mod tests {
    use super::*;
    use base64::engine::general_purpose::STANDARD;
    use serde_json::json;

    // Vectors produced by Node:
    // Buffer.from(JSON.stringify(x)).toString('base64url').
    const ID: &str = "20202020-0000-4000-8000-000000000001";
    const VECTOR_NO_LEAVES: &str = "eyJpZCI6IjIwMjAyMDIwLTAwMDAtNDAwMC04MDAwLTAwMDAwMDAwMDAwMSJ9";
    const VECTOR_CREATED_AT: &str = "eyJjcmVhdGVkQXQiOiIyMDI0LTA1LTAxIDEyOjAwOjAwLjEyMzQ1NiswMCIsImlkIjoiMjAyMDIwMjAtMDAwMC00MDAwLTgwMDAtMDAwMDAwMDAwMDAxIn0";
    const VECTOR_NAME: &str = "eyJuYW1lIjp7ImZpcnN0TmFtZSI6IkFubiIsImxhc3ROYW1lIjoiTGVlIn0sInBvc2l0aW9uIjoyLjUsImlkIjoiMjAyMDIwMjAtMDAwMC00MDAwLTgwMDAtMDAwMDAwMDAwMDAxIn0";
    const VECTOR_ID_LEAF: &str =
        "eyJpZCI6IjIwMjAyMDIwLTAwMDAtNDAwMC04MDAwLTAwMDAwMDAwMDAwMSIsInBvc2l0aW9uIjotMX0";

    fn path(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_owned()).collect()
    }

    fn leaf(parts: &[&str], value: Option<Value>) -> CursorLeaf {
        CursorLeaf {
            path: path(parts),
            value,
        }
    }

    fn encode_to_json_text(leaves: &[CursorLeaf], id: &str) -> String {
        let cursor = encode_cursor(leaves, id);
        let bytes = URL_SAFE_NO_PAD
            .decode(cursor.as_bytes())
            .expect("cursors are URL-safe base64 without padding");
        String::from_utf8(bytes).expect("cursor JSON is UTF-8")
    }

    #[test]
    fn serde_json_preserves_insertion_order() {
        let mut map = Map::new();
        map.insert("z".to_owned(), json!(1));
        map.insert("a".to_owned(), json!(2));
        map.insert("m".to_owned(), json!(3));
        // Overwriting keeps the key's original position.
        map.insert("a".to_owned(), json!(9));
        let text = serde_json::to_string(&Value::Object(map)).expect("serialises");
        assert_eq!(text, r#"{"z":1,"a":9,"m":3}"#);
    }

    #[test]
    fn encode_matches_upstream_vectors() {
        assert_eq!(encode_cursor(&[], ID), VECTOR_NO_LEAVES);

        let created_at = [leaf(
            &["createdAt"],
            Some(json!("2024-05-01 12:00:00.123456+00")),
        )];
        assert_eq!(encode_cursor(&created_at, ID), VECTOR_CREATED_AT);

        let name = [
            leaf(&["name", "firstName"], Some(json!("Ann"))),
            leaf(&["name", "lastName"], Some(json!("Lee"))),
            leaf(&["position"], Some(json!(2.5))),
        ];
        assert_eq!(encode_cursor(&name, ID), VECTOR_NAME);

        let id_first = [
            leaf(&["id"], Some(json!("ignored"))),
            leaf(&["position"], Some(json!(-1))),
        ];
        assert_eq!(encode_cursor(&id_first, ID), VECTOR_ID_LEAF);
    }

    #[test]
    fn decode_returns_each_vector_s_structure() {
        let cases = [
            (
                VECTOR_NO_LEAVES,
                r#"{"id":"20202020-0000-4000-8000-000000000001"}"#,
            ),
            (
                VECTOR_CREATED_AT,
                r#"{"createdAt":"2024-05-01 12:00:00.123456+00","id":"20202020-0000-4000-8000-000000000001"}"#,
            ),
            (
                VECTOR_NAME,
                r#"{"name":{"firstName":"Ann","lastName":"Lee"},"position":2.5,"id":"20202020-0000-4000-8000-000000000001"}"#,
            ),
            (
                VECTOR_ID_LEAF,
                r#"{"id":"20202020-0000-4000-8000-000000000001","position":-1}"#,
            ),
        ];
        for (cursor, expected) in cases {
            let expected: Value = serde_json::from_str(expected).expect("expected JSON parses");
            assert_eq!(
                Value::Object(decode_cursor(cursor).expect("vector decodes")),
                expected
            );
        }

        let decoded = decode_cursor(VECTOR_NAME).expect("vector decodes");
        assert_eq!(
            leaf_value(&decoded, &path(&["name", "firstName"])),
            Some(&json!("Ann"))
        );
    }

    #[test]
    fn encode_uses_upstream_string_escaping() {
        // The six-character value: é (U+00E9), U+2028, `"`, `/`,
        // line feed (U+000A), U+0001.
        let string = "\u{00E9}\u{2028}\"/\n\u{0001}".to_owned();
        let cursor = encode_cursor(&[leaf(&["a"], Some(Value::String(string)))], "x");
        let bytes = URL_SAFE_NO_PAD
            .decode(cursor.as_bytes())
            .expect("cursor is URL-safe base64 without padding");
        let text = String::from_utf8(bytes).expect("cursor JSON is UTF-8");
        assert_eq!(text, "{\"a\":\"é\u{2028}\\\"/\\n\\u0001\",\"id\":\"x\"}");
    }

    #[test]
    fn decode_accepts_padded_and_unpadded_cursors() {
        let expected = json!({"id": "1"});
        assert_eq!(
            Value::Object(decode_cursor("eyJpZCI6IjEifQ==").expect("padded cursor decodes")),
            expected
        );
        assert_eq!(
            Value::Object(decode_cursor("eyJpZCI6IjEifQ").expect("unpadded cursor decodes")),
            expected
        );
    }

    #[test]
    fn decode_accepts_the_standard_alphabet_where_it_differs() {
        // `?` and `>` make the standard-alphabet encoding of this JSON contain
        // `/` (or `+`), where the URL-safe encoding would differ.
        let json = r#"{"?":">"}"#;
        let standard = STANDARD.encode(json.as_bytes());
        assert!(
            standard.contains('+') || standard.contains('/'),
            "the vector must exercise the standard-only alphabet: {standard}"
        );
        let decoded = decode_cursor(&standard).expect("standard-alphabet cursor decodes");
        assert_eq!(decoded.get("?"), Some(&json!(">")));
    }

    #[test]
    fn decode_rejects_invalid_cursors() {
        assert_eq!(decode_cursor(""), Err(CursorError::Empty));
        assert_eq!(decode_cursor("@@@"), Err(CursorError::NotBase64));

        let not_json = STANDARD.encode("not json");
        assert_eq!(decode_cursor(&not_json), Err(CursorError::NotJson));

        let not_utf8 = STANDARD.encode([0xFF_u8]);
        assert_eq!(decode_cursor(&not_utf8), Err(CursorError::NotJson));

        let not_object = STANDARD.encode("[1,2]");
        assert_eq!(decode_cursor(&not_object), Err(CursorError::NotAnObject));

        let null = STANDARD.encode("null");
        assert_eq!(decode_cursor(&null), Err(CursorError::NotAnObject));
    }

    #[test]
    fn overwriting_and_undefined_follow_upstream_assignment() {
        let cases: &[(Vec<CursorLeaf>, &str)] = &[
            (
                vec![
                    leaf(&["a"], Some(json!(1))),
                    leaf(&["a", "b"], Some(json!(2))),
                ],
                r#"{"a":{"b":2},"id":"x"}"#,
            ),
            (
                vec![
                    leaf(&["a", "b"], Some(json!(2))),
                    leaf(&["a"], Some(json!(1))),
                ],
                r#"{"a":1,"id":"x"}"#,
            ),
            (
                vec![
                    leaf(&["z"], Some(json!(0))),
                    leaf(&["a"], Some(json!(1))),
                    leaf(&["z"], Some(json!(9))),
                ],
                r#"{"z":9,"a":1,"id":"x"}"#,
            ),
            (
                vec![leaf(&["name", "firstName"], None)],
                r#"{"name":{},"id":"x"}"#,
            ),
            (
                vec![leaf(&["a"], Some(json!(1))), leaf(&["a"], None)],
                r#"{"id":"x"}"#,
            ),
            (
                vec![
                    leaf(&["a"], None),
                    leaf(&["b"], Some(json!(1))),
                    leaf(&["a"], Some(json!(2))),
                ],
                r#"{"a":2,"b":1,"id":"x"}"#,
            ),
            (
                vec![leaf(&["id"], None), leaf(&["b"], Some(json!(1)))],
                r#"{"id":"x","b":1}"#,
            ),
            (
                vec![leaf(&["a", "b"], Some(json!(1))), leaf(&["a"], None)],
                r#"{"id":"x"}"#,
            ),
            (
                vec![leaf(&["a"], Some(Value::Null))],
                r#"{"a":null,"id":"x"}"#,
            ),
        ];
        for (index, (leaves, expected)) in cases.iter().enumerate() {
            assert_eq!(encode_to_json_text(leaves, "x"), *expected, "row {index}");
        }
    }

    #[test]
    fn a_leaf_with_an_empty_path_changes_nothing() {
        let leaves = [leaf(&[], None), leaf(&[], Some(json!(3)))];
        assert_eq!(encode_to_json_text(&leaves, "x"), r#"{"id":"x"}"#);
    }

    #[test]
    fn leaf_value_walks_nested_objects() {
        let decoded = decode_cursor(VECTOR_NAME).expect("vector decodes");
        assert_eq!(
            leaf_value(&decoded, &path(&["name", "firstName"])),
            Some(&json!("Ann"))
        );
        assert_eq!(leaf_value(&decoded, &path(&["id"])), Some(&json!(ID)));
        assert_eq!(
            leaf_value(&decoded, &path(&["name"])),
            Some(&json!({"firstName": "Ann", "lastName": "Lee"}))
        );
        // A missing segment.
        assert_eq!(leaf_value(&decoded, &path(&["name", "missing"])), None);
        // A non-object in the way.
        assert_eq!(leaf_value(&decoded, &path(&["position", "x"])), None);
        // An empty path names no leaf.
        assert_eq!(leaf_value(&decoded, &path(&[])), None);
    }
}
