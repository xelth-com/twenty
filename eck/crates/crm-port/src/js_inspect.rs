//! Node's `util.inspect(value)` with the default options, for the JSON
//! domain plus `undefined`, `NaN`, `-0` and `Infinity`. Ported from Node
//! v24.13.0's `lib/internal/util/inspect.js` (a copy is in
//! `eck/contract/js-golden/tools/reference/`): `formatValue`,
//! `formatRaw` (the plain-object and array paths), `formatPrimitive`,
//! `formatNumber`, `strEscape`, `formatArray`, `formatProperty`,
//! `groupArrayElements`, `reduceToSingleString`, `isBelowBreakLength`.
//! Default options: depth 2, breakLength 80, compact 3, maxArrayLength 100,
//! maxStringLength 10000, no colours, no sorting.
//!
//! Not ported (outside the JSON domain): Map, Set, Date, RegExp, Error,
//! typed arrays, functions, getters, symbols, bigint, circular references,
//! custom inspect functions, prototype chains, sparse arrays. Declared
//! deviations: `getStringWidth` is ICU's per-code-point width measured by
//! `tools/gen_width_table.js` on Node v24.13.0 (`js_string_width_table.rs`);
//! Node first normalises the string to NFC, which this port does not (it only
//! matters for combining sequences that compose into a character of a
//! different width, e.g. decomposed Hangul).
//!
//! Golden file: `js-util-inspect.json`.

use crate::js::js_number_to_string;
use crate::js_string_width_table::NON_UNIT_WIDTH;
use serde_json::Value;

/// A JS value as `util.inspect` sees it. JSON values plus `undefined`,
/// `NaN`, `-0` and `Infinity` (numbers are plain `f64`).
#[derive(Debug, Clone, PartialEq)]
pub enum JsTree {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<JsTree>),
    /// Own enumerable string keys in the order `Object.keys` yields them.
    Object(Vec<(String, JsTree)>),
}

/// `true` for a canonical array index key ("0", "7", not "07", "-1" or
/// "4294967295"): the keys JS orders first, ascending.
pub(crate) fn array_index(key: &str) -> Option<u32> {
    if key.is_empty() || (key.len() > 1 && key.starts_with('0')) {
        return None;
    }
    if !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    key.parse::<u32>().ok().filter(|n| *n != u32::MAX)
}

impl From<&Value> for JsTree {
    /// A JSON value as a JS object graph: object keys come back in JS's
    /// own-key order (array-index keys ascending first, then insertion order).
    fn from(value: &Value) -> Self {
        match value {
            Value::Null => JsTree::Null,
            Value::Bool(b) => JsTree::Bool(*b),
            Value::Number(n) => JsTree::Number(n.as_f64().unwrap_or(f64::NAN)),
            Value::String(s) => JsTree::String(s.clone()),
            Value::Array(items) => JsTree::Array(items.iter().map(JsTree::from).collect()),
            Value::Object(map) => {
                let mut entries: Vec<(String, JsTree)> = map
                    .iter()
                    .map(|(k, v)| (k.clone(), JsTree::from(v)))
                    .collect();
                // stable: integer-like keys ascending, others keep their order
                entries.sort_by_key(|(k, _)| array_index(k).map_or((1u8, 0u32), |n| (0, n)));
                JsTree::Object(entries)
            }
        }
    }
}

impl JsTree {
    /// `util.inspect(value)` with Node's default options.
    pub fn inspect(&self) -> String {
        let mut ctx = Ctx {
            indentation_lvl: 0,
            current_depth: 0,
        };
        format_value(&mut ctx, self, 0)
    }
}

const DEPTH: i64 = 2;
const BREAK_LENGTH: i64 = 80;
const COMPACT: i64 = 3;
const MAX_ARRAY_LENGTH: usize = 100;
const MAX_STRING_LENGTH: usize = 10000;
const MIN_LINE_LENGTH: usize = 16;

struct Ctx {
    indentation_lvl: i64,
    current_depth: i64,
}

/// JS `String.prototype.length`.
fn len16(text: &str) -> usize {
    text.encode_utf16().count()
}

fn spaces(n: i64) -> String {
    " ".repeat(n.max(0) as usize)
}

/// The width `getStringWidth` gives to one code point.
fn code_point_width(code: u32) -> usize {
    let index = NON_UNIT_WIDTH.partition_point(|&(_, last, _)| last < code);
    match NON_UNIT_WIDTH.get(index) {
        Some(&(first, _, width)) if first <= code => usize::from(width),
        _ => 1,
    }
}

/// `getStringWidth(text, false)`.
fn string_width(text: &str) -> usize {
    text.chars().map(|c| code_point_width(c as u32)).sum()
}

/// `meta[point]` of Node: the escape of a control character, the single
/// quote or the backslash.
fn meta(point: u16) -> String {
    match point {
        8 => "\\b".to_string(),
        9 => "\\t".to_string(),
        10 => "\\n".to_string(),
        12 => "\\f".to_string(),
        13 => "\\r".to_string(),
        39 => "\\'".to_string(),
        92 => "\\\\".to_string(),
        p => format!("\\x{p:02X}"),
    }
}

/// Node's `strEscape` over UTF-16 code units: quote choice (single quotes,
/// double quotes when only `'` occurs, backticks when both quote kinds
/// occur and no backtick or `${`), escapes for control characters,
/// backslash, 0x7F-0x9F and lone surrogates.
fn str_escape_units(units: &[u16]) -> String {
    let has = |c: u16| units.contains(&c);
    // 39 = single quote; -1 = double quotes; -2 = backticks
    let mut quote: i32 = 39;
    if has(0x27) {
        if !has(0x22) {
            quote = -1;
        } else if !has(0x60) && !units.windows(2).any(|w| w == [0x24, 0x7B]) {
            quote = -2;
        }
    }
    let mut out: Vec<u16> = Vec::with_capacity(units.len() + 2);
    let push_str = |out: &mut Vec<u16>, s: &str| out.extend(s.encode_utf16());
    let open = match quote {
        -1 => 0x22,
        -2 => 0x60,
        _ => 0x27,
    };
    out.push(open);
    let mut i = 0;
    while i < units.len() {
        let point = units[i];
        if i32::from(point) == quote || point == 92 || point < 32 || (point > 126 && point < 160) {
            push_str(&mut out, &meta(point));
        } else if (0xD800..=0xDFFF).contains(&point) {
            if point <= 0xDBFF && i + 1 < units.len() && (0xDC00..=0xDFFF).contains(&units[i + 1]) {
                out.push(point);
                out.push(units[i + 1]);
                i += 2;
                continue;
            }
            push_str(&mut out, &format!("\\u{point:x}"));
        } else {
            out.push(point);
        }
        i += 1;
    }
    out.push(open);
    String::from_utf16_lossy(&out)
}

fn str_escape(text: &str) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    str_escape_units(&units)
}

fn format_number(number: f64) -> String {
    if number == 0.0 && number.is_sign_negative() {
        "-0".to_string()
    } else {
        js_number_to_string(number)
    }
}

fn format_primitive(ctx: &Ctx, value: &JsTree) -> String {
    match value {
        JsTree::String(text) => {
            let mut units: Vec<u16> = text.encode_utf16().collect();
            let mut trailer = String::new();
            if units.len() > MAX_STRING_LENGTH {
                let remaining = units.len() - MAX_STRING_LENGTH;
                units.truncate(MAX_STRING_LENGTH);
                trailer = format!(
                    "... {remaining} more character{}",
                    if remaining > 1 { "s" } else { "" }
                );
            }
            if units.len() > MIN_LINE_LENGTH
                && units.len() as i64 > BREAK_LENGTH - ctx.indentation_lvl - 4
            {
                // split after every "\n" (a split at the very end yields nothing)
                let mut lines: Vec<&[u16]> = Vec::new();
                let mut start = 0;
                for (index, unit) in units.iter().enumerate() {
                    if *unit == 10 && index + 1 < units.len() {
                        lines.push(&units[start..=index]);
                        start = index + 1;
                    }
                }
                lines.push(&units[start..]);
                let joiner = format!(" +\n{}", spaces(ctx.indentation_lvl + 2));
                return lines
                    .into_iter()
                    .map(str_escape_units)
                    .collect::<Vec<_>>()
                    .join(&joiner)
                    + &trailer;
            }
            str_escape_units(&units) + &trailer
        }
        JsTree::Number(number) => format_number(*number),
        JsTree::Bool(boolean) => boolean.to_string(),
        JsTree::Undefined => "undefined".to_string(),
        JsTree::Null => "null".to_string(),
        JsTree::Array(_) | JsTree::Object(_) => unreachable!("not a primitive"),
    }
}

fn format_value(ctx: &mut Ctx, value: &JsTree, recurse_times: i64) -> String {
    match value {
        JsTree::Array(_) | JsTree::Object(_) => format_raw(ctx, value, recurse_times),
        primitive => format_primitive(ctx, primitive),
    }
}

/// Node's `keyStrRegExp`: `^[a-zA-Z_][a-zA-Z_0-9]*$`.
fn is_plain_key(key: &str) -> bool {
    let mut bytes = key.bytes();
    match bytes.next() {
        Some(b) if b.is_ascii_alphabetic() || b == b'_' => {}
        _ => return false,
    }
    bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn format_raw(ctx: &mut Ctx, value: &JsTree, mut recurse_times: i64) -> String {
    let (is_array, braces) = match value {
        JsTree::Array(items) => {
            if items.is_empty() {
                return "[]".to_string();
            }
            (true, ("[", "]"))
        }
        JsTree::Object(entries) => {
            if entries.is_empty() {
                return "{}".to_string();
            }
            (false, ("{", "}"))
        }
        _ => unreachable!("format_raw takes arrays and objects"),
    };
    if recurse_times > DEPTH {
        return if is_array { "[Array]" } else { "[Object]" }.to_string();
    }
    recurse_times += 1;
    ctx.current_depth = recurse_times;

    let mut output: Vec<String> = Vec::new();
    match value {
        JsTree::Array(items) => {
            let len = items.len().min(MAX_ARRAY_LENGTH);
            for item in &items[..len] {
                ctx.indentation_lvl += 2;
                output.push(format_value(ctx, item, recurse_times));
                ctx.indentation_lvl -= 2;
            }
            let remaining = items.len() - len;
            if remaining > 0 {
                output.push(format!(
                    "... {remaining} more item{}",
                    if remaining > 1 { "s" } else { "" }
                ));
            }
        }
        JsTree::Object(entries) => {
            for (key, item) in entries {
                ctx.indentation_lvl += 2;
                let text = format_value(ctx, item, recurse_times);
                ctx.indentation_lvl -= 2;
                let name = if is_plain_key(key) {
                    if key == "__proto__" {
                        "['__proto__']".to_string()
                    } else {
                        key.clone()
                    }
                } else {
                    str_escape(key)
                };
                output.push(format!("{name}: {text}"));
            }
        }
        _ => unreachable!(),
    }
    reduce_to_single_string(ctx, output, braces, is_array, recurse_times, value)
}

fn is_below_break_length(output: &[String], start: i64) -> bool {
    let mut total = output.len() as i64 + start;
    if total + output.len() as i64 > BREAK_LENGTH {
        return false;
    }
    for entry in output {
        total += len16(entry) as i64;
        if total > BREAK_LENGTH {
            return false;
        }
    }
    true
}

fn reduce_to_single_string(
    ctx: &Ctx,
    mut output: Vec<String>,
    braces: (&str, &str),
    is_array: bool,
    recurse_times: i64,
    value: &JsTree,
) -> String {
    // compact is the number 3, so the `compact >= 1` branch is the live one
    let entries = output.len();
    if is_array && entries > 6 {
        output = group_array_elements(ctx, output, value);
    }
    if ctx.current_depth - recurse_times < COMPACT && entries == output.len() {
        let start = output.len() as i64 + ctx.indentation_lvl + len16(braces.0) as i64 + 10;
        if is_below_break_length(&output, start) {
            let joined = output.join(", ");
            if !joined.contains('\n') {
                return format!("{} {joined} {}", braces.0, braces.1);
            }
        }
    }
    let indentation = format!("\n{}", spaces(ctx.indentation_lvl));
    format!(
        "{}{indentation}  {}{indentation}{}",
        braces.0,
        output.join(&format!(",{indentation}  ")),
        braces.1
    )
}

/// JS `padStart` / `padEnd` to `target` UTF-16 units.
fn pad(text: &str, target: i64, start: bool) -> String {
    let missing = (target - len16(text) as i64).max(0) as usize;
    if start {
        format!("{}{text}", " ".repeat(missing))
    } else {
        format!("{text}{}", " ".repeat(missing))
    }
}

/// JS `Math.round` for non-negative numbers.
fn js_round(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

fn group_array_elements(ctx: &Ctx, output: Vec<String>, value: &JsTree) -> Vec<String> {
    let mut total_length: usize = 0;
    let mut max_length: usize = 0;
    let mut output_length = output.len();
    if MAX_ARRAY_LENGTH < output.len() {
        // the "... n more items" entry is not taken into account
        output_length -= 1;
    }
    let separator_space = 2usize;
    let mut data_len = Vec::with_capacity(output_length);
    for entry in &output[..output_length] {
        let len = string_width(entry);
        data_len.push(len);
        total_length += len + separator_space;
        max_length = max_length.max(len);
    }
    let actual_max = max_length + separator_space;
    if (actual_max * 3) as i64 + ctx.indentation_lvl < BREAK_LENGTH
        && (total_length as f64 / actual_max as f64 > 5.0 || max_length <= 6)
    {
        let approx_char_heights = 2.5;
        let average_bias = (actual_max as f64 - total_length as f64 / output.len() as f64).sqrt();
        let biased_max = (actual_max as f64 - 3.0 - average_bias).max(1.0);
        let columns =
            js_round((approx_char_heights * biased_max * output_length as f64).sqrt() / biased_max)
                .min(((BREAK_LENGTH - ctx.indentation_lvl) as f64 / actual_max as f64).floor())
                .min((COMPACT * 4) as f64)
                .min(15.0) as i64;
        if columns <= 1 {
            return output;
        }
        let columns = columns as usize;
        let mut max_line_length = Vec::with_capacity(columns);
        for i in 0..columns {
            let mut line_max = 0usize;
            let mut j = i;
            while j < output_length {
                line_max = line_max.max(data_len[j]);
                j += columns;
            }
            max_line_length.push(line_max + separator_space);
        }
        // padStart when every inspected element is a number
        let items: &[JsTree] = match value {
            JsTree::Array(items) => items,
            _ => &[],
        };
        let numbers_only =
            (0..output.len()).all(|i| matches!(items.get(i), Some(JsTree::Number(_))));
        let mut tmp: Vec<String> = Vec::new();
        let mut i = 0;
        while i < output_length {
            let max = (i + columns).min(output_length);
            let mut line = String::new();
            let mut j = i;
            while j + 1 < max {
                let padding =
                    max_line_length[j - i] as i64 + len16(&output[j]) as i64 - data_len[j] as i64;
                line += &pad(&format!("{}, ", output[j]), padding, numbers_only);
                j += 1;
            }
            if numbers_only {
                let padding = max_line_length[j - i] as i64 + len16(&output[j]) as i64
                    - data_len[j] as i64
                    - separator_space as i64;
                line += &pad(&output[j], padding, true);
            } else {
                line += &output[j];
            }
            tmp.push(line);
            i += columns;
        }
        if MAX_ARRAY_LENGTH < output.len() {
            tmp.push(output[output_length].clone());
        }
        return tmp;
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::golden::{self, as_f64_tagged, tag, Outcome};
    use serde_json::json;

    /// A tagged golden value as a JS object graph.
    fn decode(value: &Value) -> Result<JsTree, String> {
        match value {
            Value::Object(map) if map.contains_key("$js") => match tag(value) {
                Some("undefined") => Ok(JsTree::Undefined),
                Some(other) => as_f64_tagged(value)
                    .map(JsTree::Number)
                    .ok_or_else(|| format!("tagged {other}")),
                None => Err("bad tag".into()),
            },
            Value::Array(items) => Ok(JsTree::Array(
                items.iter().map(decode).collect::<Result<_, _>>()?,
            )),
            Value::Object(map) => {
                // golden objects list their keys in JS order already
                let mut entries = Vec::new();
                for (key, item) in map {
                    // an `undefined` property is a real property for inspect
                    entries.push((key.clone(), decode(item)?));
                }
                Ok(JsTree::Object(entries))
            }
            other => Ok(JsTree::from(other)),
        }
    }

    #[test]
    fn golden_js_util_inspect() {
        let golden = golden::load(include_str!(
            "../../../contract/js-golden/js-util-inspect.json"
        ));
        let stats = golden::replay("js-util-inspect", &golden, |row| match decode(&row.input) {
            Ok(tree) => Outcome::Output(Value::String(tree.inspect())),
            Err(why) => Outcome::Unsupported(why),
        });
        assert_eq!(stats.replayed, 731);
        // the 29 optional rows hold undefined / NaN / -0 inside an array or
        // object: `JsTree` can hold them, so they are replayed too
        assert_eq!(stats.optional_replayed, 29);
        assert_eq!(stats.optional_skipped, 0);
        assert_eq!(stats.optional_mismatched, 0);
    }

    #[test]
    fn golden_js_util_inspect_extra() {
        // classes the supervisor's first file lacks: long multi-line strings,
        // strings over 10000 units, arrays over 100 items, grouping with
        // wide/combining characters, key order, odd keys, deep random values
        let golden = golden::load(include_str!(
            "../../../contract/js-golden/js-util-inspect-extra.json"
        ));
        let stats = golden::replay("js-util-inspect-extra", &golden, |row| {
            match decode(&row.input) {
                Ok(tree) => Outcome::Output(Value::String(tree.inspect())),
                Err(why) => Outcome::Unsupported(why),
            }
        });
        assert_eq!(stats.replayed, 681);
    }

    #[test]
    fn inspect_basics() {
        assert_eq!(JsTree::from(&json!("it's")).inspect(), "\"it's\"");
        assert_eq!(JsTree::from(&json!("a\"b'c")).inspect(), "`a\"b'c`");
        assert_eq!(
            JsTree::from(&json!({"a": [1, 2], "$x": null})).inspect(),
            "{ a: [ 1, 2 ], '$x': null }"
        );
        assert_eq!(JsTree::from(&json!([])).inspect(), "[]");
        assert_eq!(JsTree::Number(-0.0).inspect(), "-0");
        assert_eq!(
            JsTree::from(&json!({"a": {"b": {"c": {"d": 1}}}})).inspect(),
            "{ a: { b: { c: [Object] } } }"
        );
    }
}
