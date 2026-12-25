//! The window of a find-many: `first`, `last`, `before`, `after`, `offset` ->
//! which records of the ordered list a page holds, and the condition that
//! says "after this cursor". Pure.
//!
//! What the reference does (asked of v2.74.0,
//! `eck/contract/v2.74.0/cursor-pages/`, notes in
//! `eck/docs/notes/record-reads-cursors-and-order.md`):
//!
//! - a request with `before` (an empty one too) is read backward: the scan
//!   runs the ordering reversed, null placement included, and the page is
//!   turned round again; `last` alone pages forward from the start;
//! - a cursor is a position, not a record: the page holds what lies strictly
//!   after its values in the scan, whether or not its record still exists;
//! - `offset` skips within what the cursor leaves; `totalCount` ignores both;
//! - a cursor that holds a falsy JSON value is no cursor, but still counts as
//!   one for `hasPreviousPage` / `hasNextPage`.

use base64::Engine as _;
use serde_json::{Map, Value};

use crate::cursor::{leaf_value, NODE_LENIENT};
use crate::document::datetime_to_stored;
use crate::leaf::LeafKind;
use crate::order::{term_expr, Direction, Term};
use crate::{Binds, Rejection, Unsupported};

/// Upstream's `QUERY_MAX_RECORDS`.
pub const PAGE_MAX: u64 = 200;

/// Which part of the ordered list is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub size: u64,
    pub offset: u64,
    /// The scan runs against the ordering, and the page is turned round.
    pub backward: bool,
    /// The cursor's text, when one was given (`after` before `before`).
    pub cursor: Option<String>,
    pub has_after: bool,
    pub has_before: bool,
}

fn rejected(message: impl Into<String>, sub_code: &str) -> Unsupported {
    let message = message.into();
    Unsupported::rejected(
        message.clone(),
        Rejection {
            message,
            sub_code: sub_code.into(),
            user_friendly_message: "An error occurred.".into(),
            code: "BAD_USER_INPUT".into(),
        },
    )
}

fn number_argument(arguments: &Map<String, Value>, name: &str) -> Result<Option<f64>, Unsupported> {
    match arguments.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => Ok(n.as_f64()),
        Some(_) => Err(rejected(
            format!("Invalid argument: \"{name}\" must be a number"),
            "INVALID_QUERY_INPUT",
        )),
    }
}

fn text_argument<'a>(
    arguments: &'a Map<String, Value>,
    name: &str,
) -> Result<Option<&'a str>, Unsupported> {
    match arguments.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(rejected(
            format!("Invalid argument: \"{name}\" must be a string"),
            "INVALID_QUERY_INPUT",
        )),
    }
}

/// A count the database takes: a fraction is its error, which is not made here.
fn whole(value: f64, name: &str) -> Result<u64, Unsupported> {
    if value >= 0.0 && value.fract() == 0.0 && value <= 9_007_199_254_740_991.0 {
        Ok(value as u64)
    } else {
        Err(Unsupported::new(format!(
            "`{name}: {value}` (only a whole number of 0 or more is served)"
        )))
    }
}

/// The window the arguments ask for, or the reference's own error (upstream's
/// `assertFindManyArgs`, then `validate`, in their order).
pub fn window(arguments: &Map<String, Value>) -> Result<Window, Unsupported> {
    let first = number_argument(arguments, "first")?;
    let last = number_argument(arguments, "last")?;
    let before = text_argument(arguments, "before")?;
    let after = text_argument(arguments, "after")?;
    let offset = number_argument(arguments, "offset")?;
    let some = |n: Option<f64>| n.is_some_and(|n| n != 0.0);
    let given = |text: Option<&str>| text.is_some_and(|text| !text.is_empty());
    for (conflict, one, other) in [
        (some(first) && some(last), "first", "last"),
        (given(before) && given(after), "before", "after"),
        (given(before) && some(first), "before", "first"),
        (given(after) && some(last), "after", "last"),
    ] {
        if conflict {
            return Err(rejected(
                format!("Cannot provide both {one} and {other}"),
                "ARGS_CONFLICT",
            ));
        }
    }
    if first.is_some_and(|n| n < 0.0) {
        return Err(rejected(
            "First argument must be non-negative",
            "INVALID_ARGS_FIRST",
        ));
    }
    if last.is_some_and(|n| n < 0.0) {
        return Err(rejected(
            "Last argument must be non-negative",
            "INVALID_ARGS_LAST",
        ));
    }
    let size = match (first, last) {
        (Some(n), _) => whole(n, "first")?,
        (None, Some(n)) => whole(n, "last")?,
        (None, None) => PAGE_MAX,
    };
    Ok(Window {
        size: size.min(PAGE_MAX),
        offset: offset.map_or(Ok(0), |n| whole(n, "offset"))?,
        backward: before.is_some(),
        cursor: [after, before]
            .into_iter()
            .flatten()
            .find(|text| !text.is_empty())
            .map(str::to_owned),
        has_after: given(after),
        has_before: given(before),
    })
}

impl Window {
    /// `hasNextPage` and `hasPreviousPage`, from whether the scan found more.
    pub fn flags(&self, more: bool) -> (bool, bool) {
        if self.backward {
            (self.has_before, more)
        } else {
            (more, self.has_after)
        }
    }
}

/// The values of a cursor for the terms of an ordering, in their order;
/// `None` for a cursor that holds a falsy value (no cursor at all).
pub fn cursor_values(cursor: &str, terms: &[Term]) -> Result<Option<Vec<Value>>, Unsupported> {
    let Some(decoded) = decode_as_node(cursor)? else {
        return Ok(None);
    };
    let nothing = Map::new();
    let object = decoded.as_object().unwrap_or(&nothing);
    let mut values = Vec::with_capacity(terms.len());
    for term in terms {
        let path = term.cursor_path();
        // legacy cursors hold a part under its dotted name
        let value = leaf_value(object, &path).or_else(|| object.get(&path.join(".")));
        let Some(value) = value else {
            return Err(rejected(
                format!(
                    "Cursor is missing the value for orderBy field \"{}\": it was encoded for a different orderBy. Restart pagination without a cursor.",
                    path.join(".")
                ),
                "INVALID_CURSOR",
            ));
        };
        values.push(value);
    }
    terms
        .iter()
        .zip(values)
        .map(|(term, value)| typed(term, value))
        .collect::<Result<Vec<Value>, Unsupported>>()
        .map(Some)
}

/// `JSON.parse(Buffer.from(cursor, 'base64').toString())`, `None` when falsy.
fn decode_as_node(cursor: &str) -> Result<Option<Value>, Unsupported> {
    let invalid = || rejected(format!("Invalid cursor: {cursor}"), "INVALID_CURSOR");
    let unsure = |what: &str| Unsupported::new(format!("a cursor that holds {what}"));
    let body = cursor.trim_end_matches('=');
    if body.contains('=') {
        return Err(unsure("base64 padding before its end"));
    }
    let mut letters: Vec<u8> = body
        .bytes()
        .filter_map(|b| match b {
            b'-' => Some(b'+'),
            b'_' => Some(b'/'),
            b if b.is_ascii_alphanumeric() || b == b'+' || b == b'/' => Some(b),
            _ => None,
        })
        .collect();
    if letters.len() % 4 == 1 {
        letters.pop();
    }
    let bytes = NODE_LENIENT.decode(&letters).map_err(|_| invalid())?;
    let text = String::from_utf8_lossy(&bytes);
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Null | Value::Bool(false)) => Ok(None),
        Ok(Value::String(text)) if text.is_empty() => Ok(None),
        Ok(Value::Number(n)) if n.as_f64() == Some(0.0) => Ok(None),
        Ok(value) => Ok(Some(value)),
        // where JSON.parse is wider than serde_json: a half of a surrogate pair, a number past a double, deep nesting
        Err(why) => {
            let why = why.to_string();
            if ["surrogate", "hex escape", "out of range", "recursion"]
                .iter()
                .any(|part| why.contains(part))
            {
                Err(unsure("JSON this server does not read"))
            } else {
                Err(invalid())
            }
        }
    }
}

/// A cursor's value as the store compares it. A value of another kind is
/// answered by the reference's database, in words not made here.
fn typed(term: &Term, value: &Value) -> Result<Value, Unsupported> {
    let stored = match (&term.leaf.kind, value) {
        (_, Value::Null)
        | (LeafKind::Number, Value::Number(_))
        | (LeafKind::Boolean, Value::Bool(_))
        | (LeafKind::Text, Value::String(_)) => Some(value.clone()),
        // the reference writes a currency amount as digits in a string
        (LeafKind::Number, Value::String(text)) => decimal(text),
        (LeafKind::Uuid, Value::String(text)) if text.len() == 36 => uuid::Uuid::parse_str(text)
            .ok()
            .map(|id| Value::String(id.to_string())),
        (LeafKind::DateTime, Value::String(text)) => datetime_to_stored(text).map(Value::String),
        _ => None,
    };
    stored.map_or_else(|| refuse(term), Ok)
}

fn decimal(text: &str) -> Option<Value> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let plain = !digits.starts_with('.')
        && !digits.ends_with('.')
        && digits.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    match serde_json::from_str(text) {
        Ok(number @ Value::Number(_)) if plain => Some(number),
        _ => None,
    }
}

fn refuse(term: &Term) -> Result<Value, Unsupported> {
    Err(Unsupported::new(format!(
        "a cursor whose value for `{}` is not one this server writes",
        term.leaf.display
    )))
}

/// The condition "strictly after the cursor in the scan" over `terms` (the
/// scan's directions), as statement text: for each term, equal to the cursor
/// in every earlier one and past it in this one. `start` numbers the
/// bindings of related tables as [`crate::order::to_sql_from`] does.
pub fn keyset_sql(
    terms: &[Term],
    start: usize,
    values: &[Value],
    binds: &mut Binds,
    tables: &mut Vec<(String, uuid::Uuid)>,
) -> String {
    let mut branches: Vec<String> = Vec::new();
    let mut equal: Vec<String> = Vec::new();
    for (position, (term, value)) in terms.iter().zip(values).enumerate() {
        let p = term_expr(term, start + position, tables);
        let null = format!("({p} = NONE OR {p} = NULL)");
        let there = format!("({p} != NONE AND {p} != NULL)");
        let last = !term.direction.nulls_first();
        let (same, past) = if value.is_null() {
            (null, (!last).then_some(there))
        } else {
            let bound = binds.bind(value.clone());
            let sign = if term.direction.ascending() { ">" } else { "<" };
            // the store holds null below every value: `<` would let it through
            let beyond = format!("({there} AND {p} {sign} {bound})");
            (
                format!("{p} = {bound}"),
                Some(if last {
                    format!("({beyond} OR {null})")
                } else {
                    beyond
                }),
            )
        };
        if let Some(past) = past {
            let mut all = equal.clone();
            all.push(past);
            branches.push(format!("({})", all.join(" AND ")));
        }
        equal.push(same);
    }
    if branches.is_empty() {
        "false".into()
    } else {
        format!("({})", branches.join(" OR "))
    }
}

/// The terms of the scan: the ordering, or its reverse.
pub fn scan_terms(terms: &[Term], backward: bool) -> Vec<Term> {
    let mut scan = terms.to_vec();
    if backward {
        for term in &mut scan {
            term.direction = match term.direction {
                Direction::AscNullsFirst => Direction::DescNullsLast,
                Direction::AscNullsLast => Direction::DescNullsFirst,
                Direction::DescNullsFirst => Direction::AscNullsLast,
                Direction::DescNullsLast => Direction::AscNullsFirst,
            };
        }
    }
    scan
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use uuid::Uuid;

    use super::*;
    use crate::cursor::decode_cursor;
    use crate::order::{compile, OrderOptions, TextOrder};
    use crate::test_support::person;

    fn recorded(group: &str) -> Vec<Value> {
        let file = format!(
            "{}/../../contract/v2.74.0/cursor-pages/{group}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(&file).unwrap_or_else(|why| panic!("{file}: {why}"));
        serde_json::from_str(&text).unwrap()
    }

    fn error_of(row: &Value) -> Option<(&str, &str)> {
        let error = row["body"]["errors"].get(0)?;
        Some((
            error["message"].as_str()?,
            error["extensions"]["subCode"].as_str().unwrap_or(""),
        ))
    }

    fn rejection(result: Result<impl std::fmt::Debug, Unsupported>) -> Rejection {
        match result {
            Err(Unsupported(_, Some(rejection))) => rejection,
            other => panic!("no rejection: {other:?}"),
        }
    }

    #[test]
    fn the_recorded_arguments_make_the_recorded_window_or_error() {
        let (mut windows, mut errors, mut refused) = (0, 0, 0);
        for row in recorded("arguments") {
            let Some(variables) = row["variables"].as_object() else {
                continue;
            };
            let name = row["case"].as_str().unwrap();
            match error_of(&row) {
                // the database's errors
                Some((_, "")) => {
                    let why = window(variables).unwrap_err();
                    assert!(why.1.is_none(), "{name}: {why:?}");
                    refused += 1;
                }
                Some((message, sub_code)) => {
                    let ours = rejection(window(variables));
                    assert_eq!(
                        (&*ours.message, &*ours.sub_code),
                        (message, sub_code),
                        "{name}"
                    );
                    errors += 1;
                }
                None => {
                    let ours = window(variables).unwrap_or_else(|why| panic!("{name}: {why:?}"));
                    let list = &row["body"]["data"]["companies"];
                    let info = &list["pageInfo"];
                    let far = if ours.backward {
                        "hasPreviousPage"
                    } else {
                        "hasNextPage"
                    };
                    let (next, previous) = ours.flags(info[far].as_bool().unwrap());
                    assert_eq!(info["hasNextPage"], json!(next), "{name}");
                    assert_eq!(info["hasPreviousPage"], json!(previous), "{name}");
                    let shown = list["edges"].as_array().unwrap().len() as u64;
                    assert!(shown <= ours.size, "{name}");
                    assert!(info[far] == json!(false) || shown == ours.size, "{name}");
                    windows += 1;
                }
            }
        }
        assert_eq!((windows, errors, refused), (27, 11, 4));
    }

    fn position() -> Vec<Term> {
        let order = json!([{"position": "AscNullsFirst"}]);
        let options = OrderOptions {
            text: TextOrder::Collate,
        };
        compile(&person(), Some(&order), &options).unwrap()
    }

    #[test]
    fn the_recorded_malformed_cursors_have_the_recorded_error() {
        let (mut served, mut errors, mut refused) = (0, 0, 0);
        for row in recorded("malformed") {
            let variables = &row["variables"];
            if variables["orderBy"] != json!([{"position": "AscNullsFirst"}]) {
                continue;
            }
            let cursor = [&variables["after"], &variables["before"]]
                .into_iter()
                .find_map(Value::as_str);
            let Some(cursor) = cursor else { continue };
            let name = row["case"].as_str().unwrap();
            let ours = cursor_values(cursor, &position());
            match error_of(&row) {
                Some((_, "")) => {
                    let why = ours.unwrap_err();
                    assert!(why.1.is_none(), "{name}: {why:?}");
                    refused += 1;
                }
                Some((message, sub_code)) => {
                    let ours = rejection(ours);
                    assert_eq!(
                        (&*ours.message, &*ours.sub_code),
                        (message, sub_code),
                        "{name}"
                    );
                    errors += 1;
                }
                None => {
                    let ours = ours.unwrap_or_else(|why| panic!("{name}: {why:?}"));
                    assert_eq!(ours.is_none(), name.starts_with("after: json "), "{name}");
                    served += 1;
                }
            }
        }
        assert_eq!((served, errors, refused), (11, 16, 7));
    }

    #[test]
    fn the_references_own_cursors_are_read() {
        for (text, order, value) in [
            (
                "2026-11-18 17:06:26.453582+00",
                "createdAt",
                json!("2026-11-18T17:06:26.453582Z"),
            ),
            (
                "2026-11-20 17:05:34.24+00",
                "createdAt",
                json!("2026-11-20T17:05:34.240000Z"),
            ),
            ("45000000000", "position", json!(45_000_000_000_u64)),
        ] {
            let order_by = json!([{ order: "DescNullsLast" }]);
            let options = OrderOptions {
                text: TextOrder::Collate,
            };
            let terms = compile(&person(), Some(&order_by), &options).unwrap();
            let id = Uuid::from_u128(7).to_string();
            let cursor = base64::engine::general_purpose::URL_SAFE_NO_PAD
                .encode(json!({ order: text, "id": id }).to_string());
            assert_eq!(
                cursor_values(&cursor, &terms).unwrap(),
                Some(vec![value, json!(id)])
            );
        }
        // and a cursor of theirs is one of ours for the codec
        for row in recorded("contents") {
            if let Some(data) = row["body"]["data"].as_object().filter(|d| !d.is_empty()) {
                let list = data.values().next().unwrap();
                let Some(end) = list["pageInfo"]["endCursor"].as_str() else {
                    continue;
                };
                assert_eq!(
                    Value::Object(decode_cursor(end).unwrap()),
                    row["cursor"]["end"]
                );
            }
        }
    }

    #[test]
    fn numbers_in_strings() {
        assert_eq!(decimal("-1.5"), Some(json!(-1.5)));
        for text in ["", "-", "1.", ".5", "1e3", "abc", " 1", "1 ", "1.2.3", "{}"] {
            assert_eq!(decimal(text), None, "{text:?}");
        }
    }

    #[test]
    fn past_the_cursor_in_each_placement() {
        let sql = |direction: &str, value: Value| {
            let order = json!([{ "position": direction }]);
            let options = OrderOptions {
                text: TextOrder::Collate,
            };
            let terms = compile(&person(), Some(&order), &options).unwrap();
            keyset_sql(
                &terms,
                0,
                &[value, json!("i")],
                &mut Binds::new(),
                &mut Vec::new(),
            )
        };
        let null = "(data.position = NONE OR data.position = NULL)";
        let there = "(data.position != NONE AND data.position != NULL)";
        let id =
            |n: usize| format!("((data.id != NONE AND data.id != NULL) AND data.id > $crm_f{n})");
        let id_past = |n: usize| format!("({} OR (data.id = NONE OR data.id = NULL))", id(n));
        assert_eq!(
            sql("AscNullsFirst", json!(2)),
            format!(
                "((({there} AND data.position > $crm_f0)) OR (data.position = $crm_f0 AND {}))",
                id_past(1)
            )
        );
        assert_eq!(
            sql("DescNullsLast", json!(2)),
            format!("(((({there} AND data.position < $crm_f0) OR {null})) OR (data.position = $crm_f0 AND {}))", id_past(1))
        );
        // after a null: the values, or what is left of the nulls
        assert_eq!(
            sql("AscNullsFirst", Value::Null),
            format!("(({there}) OR ({null} AND {}))", id_past(0))
        );
        assert_eq!(
            sql("AscNullsLast", Value::Null),
            format!("(({null} AND {}))", id_past(0))
        );
    }

    #[test]
    fn a_scan_backward_is_the_ordering_reversed_nulls_included() {
        let scan = scan_terms(&position(), true);
        assert_eq!(
            scan.iter().map(|term| term.direction).collect::<Vec<_>>(),
            [Direction::DescNullsLast, Direction::DescNullsFirst]
        );
        assert_eq!(scan_terms(&scan, true), position());
    }
}
