//! JS semantics that leak into ported behaviour (queue conventions, point
//! 2). One helper per JavaScript built-in, written once and reused by every
//! module; do not re-derive them per module.
//!
//! Every helper here is checked against Node v24.13.0's own output by a
//! golden file of `eck/contract/js-golden/` (the `golden_js_*` tests).
//!
//! # JSON.parse differences (declared)
//!
//! The crate does not ship a JSON parser: callers that need `JSON.parse`
//! use `serde_json`, which differs from it in these classes (the rows of
//! `js-JSON-parse.json`, an informational file): `1e999` / `-1e999`
//! (JS: `Infinity` / `-Infinity`; serde_json: error), lone surrogate
//! escapes such as `"\ud800"` (JS keeps them; serde_json: error), nesting
//! deeper than 128 (serde_json's recursion limit; JS has none short of the
//! stack), `-0` (JS: negative zero; serde_json: the integer 0) and integers
//! beyond 2^64 (JS: the nearest double; serde_json: its own number model).

use crate::js_inspect::JsTree;
use serde_json::{Map, Number, Value};

/// ECMAScript `WhiteSpace` plus `LineTerminator` (the set `String.prototype
/// .trim`, `parseInt`, `parseFloat` and `Number` skip): U+0009..U+000D,
/// U+0020, U+00A0, U+1680, U+2000..U+200A, U+2028, U+2029, U+202F, U+205F,
/// U+3000, U+FEFF - and nothing else. Rust's `char::is_whitespace` differs
/// (it has U+0085 and lacks U+FEFF); `js-string-trim.json` is the check.
pub fn js_is_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{0009}'..='\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '\u{FEFF}'
    )
}

/// `String.prototype.trimStart` (JS whitespace set).
pub fn js_trim_start(text: &str) -> &str {
    text.trim_start_matches(js_is_whitespace)
}

/// `String.prototype.trimEnd` (JS whitespace set).
pub fn js_trim_end(text: &str) -> &str {
    text.trim_end_matches(js_is_whitespace)
}

/// `String.prototype.trim` (JS whitespace set).
pub fn js_trim(text: &str) -> &str {
    js_trim_end(js_trim_start(text))
}

/// The value of a digit string in a power-of-two radix (`bits` per digit:
/// 1, 3 or 4), correctly rounded to the nearest double (ties to even) at
/// any length. `digits` are ASCII digits of that radix.
fn pow2_radix_to_f64(digits: &str, bits: u32) -> f64 {
    let digits = digits.trim_start_matches('0');
    let digit_value = |c: char| u128::from(c.to_digit(16).unwrap_or(0));
    let mut value: u128 = 0;
    let mut taken: u32 = 0;
    let mut sticky = false;
    let mut dropped_bits: u64 = 0;
    // Keep the leading digits that fit 128 bits; fold everything below them
    // into one sticky bit. 128 > 53 + 2, so the rounding stays exact.
    for c in digits.chars() {
        let digit = digit_value(c);
        if taken + bits <= 128 {
            value = (value << bits) | digit;
            taken += bits;
        } else {
            sticky |= digit != 0;
            dropped_bits += u64::from(bits);
        }
    }
    if sticky {
        value |= 1;
    }
    scale_by_pow2(value as f64, dropped_bits)
}

/// `value * 2^exponent`, saturating to Infinity.
fn scale_by_pow2(mut value: f64, mut exponent: u64) -> f64 {
    while exponent > 0 && value != 0.0 {
        let step = exponent.min(1000);
        value *= 2f64.powi(step as i32);
        if value.is_infinite() {
            return value;
        }
        exponent -= step;
    }
    value
}

/// JavaScript `parseInt(string)` without a radix (upstream passes none:
/// format-field-values.util.ts:30): skip JS whitespace, optional sign, a
/// `0x`/`0X` prefix selects hex, else the longest prefix of ASCII decimal
/// digits (`1e2` is 1); `NaN` when no digit follows. Decimal strings of any
/// length round correctly (`str::parse::<f64>`); `-0` stays `-0`. Golden
/// file: `js-parseInt.json`.
pub fn js_parse_int(input: &str) -> f64 {
    let text = js_trim_start(input);
    let (negative, rest) = split_sign(text);
    let rest_bytes = rest.as_bytes();
    let is_hex_prefix =
        rest_bytes.len() >= 2 && rest_bytes[0] == b'0' && (rest_bytes[1] | 0x20) == b'x';
    let value = if is_hex_prefix {
        let digits: String = rest[2..]
            .chars()
            .take_while(|c| c.is_ascii_hexdigit())
            .collect();
        if digits.is_empty() {
            return f64::NAN;
        }
        pow2_radix_to_f64(&digits, 4)
    } else {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            return f64::NAN;
        }
        digits.parse::<f64>().unwrap_or(f64::NAN)
    };
    signed(negative, value)
}

/// The length in bytes of the longest prefix of `text` that is a decimal
/// literal `digits [. digits] [e|E [+|-] digits]` or `. digits [exponent]`
/// (an exponent without digits is not consumed); `0` when no mantissa
/// digit is present. `text` carries no sign.
fn decimal_prefix_len(text: &str) -> usize {
    let bytes = text.as_bytes();
    let digits_end = |from: usize| {
        let mut end = from;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        end
    };
    let int_end = digits_end(0);
    let mut end = int_end;
    let mut mantissa_digits = int_end;
    if end < bytes.len() && bytes[end] == b'.' {
        let frac_end = digits_end(end + 1);
        mantissa_digits += frac_end - (end + 1);
        // `5.` and `.5` are numbers, `.` alone is not.
        if mantissa_digits > 0 {
            end = frac_end;
        }
    }
    if mantissa_digits == 0 {
        return 0;
    }
    if end < bytes.len() && (bytes[end] | 0x20) == b'e' {
        let mut exponent = end + 1;
        if exponent < bytes.len() && (bytes[exponent] == b'+' || bytes[exponent] == b'-') {
            exponent += 1;
        }
        let exponent_end = digits_end(exponent);
        if exponent_end > exponent {
            end = exponent_end;
        }
    }
    end
}

/// JavaScript `parseFloat(string)` (format-field-values.util.ts:33,
/// parse-number-value.util.ts:19): skip JS whitespace, optional sign; a
/// rest that STARTS WITH `Infinity` is +-Infinity whatever follows
/// (`InfinityX` too); otherwise the longest decimal-literal prefix; no hex;
/// `NaN` when none. `1e1000` is Infinity, `-0` stays `-0`. Golden file:
/// `js-parseFloat.json`.
pub fn js_parse_float(input: &str) -> f64 {
    let text = js_trim_start(input);
    let (negative, rest) = split_sign(text);
    if rest.starts_with("Infinity") {
        return signed(negative, f64::INFINITY);
    }
    let end = decimal_prefix_len(rest);
    if end == 0 {
        return f64::NAN;
    }
    signed(negative, rest[..end].parse::<f64>().unwrap_or(f64::NAN))
}

/// `String.prototype.substring(start, end)` over UTF-16 code units: each
/// argument goes through ToIntegerOrInfinity (NaN is 0, fractions truncate)
/// and is clamped to `0..=length`; when `start > end` the two swap (so
/// `'"'.substring(1, 0)` is `'"'`, not an empty string and not a panic).
/// A cut inside a surrogate pair cannot be held by a Rust `String`: the
/// lone half becomes U+FFFD. Golden check: the lone-quote rows of
/// `rest-filter-parser.json` (`formatFieldValue`).
pub fn js_substring(text: &str, start: f64, end: f64) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let length = units.len() as f64;
    let clamp = |argument: f64| -> usize {
        if argument.is_nan() {
            0
        } else {
            argument.trunc().clamp(0.0, length) as usize
        }
    };
    let (from, to) = (clamp(start), clamp(end));
    let (from, to) = if from > to { (to, from) } else { (from, to) };
    String::from_utf16_lossy(&units[from..to])
}

/// The own enumerable string keys of a JS object whose properties were
/// assigned in `entries` order: canonical array-index keys come first in
/// ascending numeric order, every other key keeps its insertion order (what
/// `Object.keys` returns). Duplicate keys must already be merged.
pub fn js_order_own_keys(mut entries: Vec<(String, Value)>) -> Map<String, Value> {
    entries.sort_by_key(|(key, _)| {
        crate::js_inspect::array_index(key).map_or((1u8, 0u32), |n| (0, n))
    });
    entries.into_iter().collect()
}

/// The index range `Array.prototype.slice(start, end)` selects from a list
/// of `length` items: each argument goes through ToIntegerOrInfinity (NaN is
/// 0, fractions truncate), a negative one counts from the end, and both are
/// clamped to `0..=length`; `end` of `None` is `undefined` (the length). It
/// never panics: `items.slice(0, 61)` of a 2-item list is the whole list,
/// where the Rust range `items[0..61]` panics (the metadata pagination bug of
/// review 02). Same rules as `String.prototype.slice`.
pub fn js_slice_range(length: usize, start: f64, end: Option<f64>) -> std::ops::Range<usize> {
    let len = length as f64;
    let resolve = |argument: f64| -> usize {
        if argument.is_nan() {
            return 0;
        }
        let integer = argument.trunc();
        let absolute = if integer < 0.0 {
            (len + integer).max(0.0)
        } else {
            integer.min(len)
        };
        absolute as usize
    };
    let from = resolve(start);
    let to = end.map_or(length, resolve);
    from..to.max(from)
}

/// A digit predicate for one radix.
type DigitCheck = fn(char) -> bool;

/// `Number(string)` (validate-numeric-field-or-throw.util.ts,
/// parse-limit-rest-request.util.ts:19 `+query.limit`): trim both ends with
/// the JS whitespace set; empty is 0; `0x`/`0o`/`0b` (either case) with at
/// least one valid digit and nothing after them, UNSIGNED only (`-0x10`,
/// `+0x10` are NaN); `Infinity` with an optional sign and nothing after;
/// otherwise the WHOLE string must be one decimal literal (`5.`, `.5`,
/// `1e3` ok; `.`, `1_000`, `12abc`, `InfinityX` NaN). Golden file:
/// `js-Number.json`.
pub fn js_string_to_number(text: &str) -> f64 {
    let trimmed = js_trim(text);
    if trimmed.is_empty() {
        return 0.0;
    }
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0] == b'0' {
        let radix: Option<(u32, DigitCheck)> = match bytes[1] | 0x20 {
            b'x' => Some((4, |c| c.is_ascii_hexdigit())),
            b'o' => Some((3, |c| ('0'..='7').contains(&c))),
            b'b' => Some((1, |c| c == '0' || c == '1')),
            _ => None,
        };
        if let Some((bits, valid)) = radix {
            let digits = &trimmed[2..];
            if !digits.is_empty() && digits.chars().all(valid) {
                return pow2_radix_to_f64(digits, bits);
            }
            return f64::NAN;
        }
    }
    let (negative, rest) = split_sign(trimmed);
    if rest == "Infinity" {
        return signed(negative, f64::INFINITY);
    }
    let end = decimal_prefix_len(rest);
    if end == 0 || end != rest.len() {
        return f64::NAN;
    }
    signed(negative, rest.parse::<f64>().unwrap_or(f64::NAN))
}

/// JavaScript `Number(x)` for a JSON value: strings through
/// [`js_string_to_number`], numbers as themselves, `true`/`false` as 1/0,
/// arrays through their string form (`[]` is `''` is 0), objects as NaN.
pub fn js_number(value: &Value) -> f64 {
    match value {
        Value::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        Value::String(text) => js_string_to_number(text),
        Value::Bool(true) => 1.0,
        Value::Bool(false) => 0.0,
        Value::Null => 0.0,
        Value::Array(_) => js_string_to_number(&js_to_string(value)),
        Value::Object(_) => f64::NAN,
    }
}

/// JavaScript truthiness of a JSON value: everything except `undefined`
/// (absent), `null`, `false`, `0` and `''` is truthy (including `[]`,
/// `{}` and `'0'`).
pub fn js_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(boolean)) => *boolean,
        Some(Value::Number(number)) => number.as_f64().unwrap_or(f64::NAN) != 0.0,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(_)) | Some(Value::Object(_)) => true,
    }
}

/// JavaScript `String(value)` — what a template literal interpolates:
/// strings as themselves, arrays as their elements joined by `,` (with
/// null holes as empty), objects as `[object Object]`.
pub fn js_to_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => js_number_to_string(number.as_f64().unwrap_or(f64::NAN)),
        Value::Bool(true) => "true".to_string(),
        Value::Bool(false) => "false".to_string(),
        Value::Null => "null".to_string(),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Null => String::new(),
                other => js_to_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".to_string(),
    }
}

/// ECMAScript `Number::toString(x)` (what `String(x)` and a template
/// literal print): `NaN`, `Infinity`, `-Infinity`, `0` for both zeros;
/// otherwise the shortest round-trip digits (`{:e}` of Rust, also shortest)
/// laid out by the spec's rules: with k digits and decimal exponent n (the
/// value is 0.d1d2... x 10^n), `k <= n <= 21` prints the digits and n-k
/// zeros, `0 < n <= 21` puts the point after n digits, `-6 < n <= 0` prints
/// `0.` then -n zeros then the digits, anything else exponent form
/// `d[.ddd]e+N` / `e-N`. Among equally short digit strings the one
/// nearest to the exact value wins (exact `{:.Ne}` rounding, ties to even). Golden file: `js-String-number.json`.
pub fn js_number_to_string(number: f64) -> String {
    if number.is_nan() {
        return "NaN".to_string();
    }
    if number.is_infinite() {
        return if number > 0.0 {
            "Infinity"
        } else {
            "-Infinity"
        }
        .to_string();
    }
    if number == 0.0 {
        return "0".to_string();
    }
    let magnitude = number.abs();
    let shortest = format!("{:e}", magnitude);
    let digit_count = shortest
        .split('e')
        .next()
        .map_or(1, |m| m.len() - m.contains('.') as usize);
    // The spec picks, among the shortest round-trip digit strings, the one
    // closest to the exact value (ties to the even digit); Rust's shortest
    // printer may pick the other of two equally short candidates. The exact
    // rounding to the same digit count does what the spec says.
    let exact = format!("{:.*e}", digit_count - 1, magnitude);
    let scientific = if exact.parse::<f64>() == Ok(magnitude) {
        exact
    } else {
        shortest
    };
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    let n = exponent.parse::<i32>().unwrap_or(0) + 1;
    let mut out = String::new();
    if number < 0.0 {
        out.push('-');
    }
    if k <= n && n <= 21 {
        out.push_str(&digits);
        out.push_str(&"0".repeat((n - k) as usize));
    } else if 0 < n && n <= 21 {
        out.push_str(&digits[..n as usize]);
        out.push('.');
        out.push_str(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        out.push_str(&"0".repeat((-n) as usize));
        out.push_str(&digits);
    } else {
        let e = n - 1;
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        out.push(if e < 0 { '-' } else { '+' });
        out.push_str(&e.abs().to_string());
    }
    out
}

fn split_sign(text: &str) -> (bool, &str) {
    match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    }
}

fn signed(negative: bool, value: f64) -> f64 {
    if negative {
        -value
    } else {
        value
    }
}

/// A JavaScript value as the ported validators see it: JSON cannot express
/// `undefined` or `NaN`, which these branches need, so the validators take
/// this small enum instead of `serde_json::Value`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum JsValue<'a> {
    Undefined,
    Null,
    Bool(bool),
    /// May be NaN or infinite.
    Number(f64),
    String(&'a str),
    Array(&'a [Value]),
    Object(&'a Map<String, Value>),
}

impl<'a> JsValue<'a> {
    /// The JSON view: `Undefined` and non-finite numbers become null; `-0`
    /// stays a negative zero.
    pub fn to_json(&self) -> Value {
        match self {
            JsValue::Undefined | JsValue::Null => Value::Null,
            JsValue::Bool(boolean) => Value::Bool(*boolean),
            JsValue::Number(number) => {
                // `-0` stays a negative zero (a `Value` can hold it, an
                // integer cannot)
                let negative_zero = *number == 0.0 && number.is_sign_negative();
                if !negative_zero
                    && number.is_finite()
                    && number.fract() == 0.0
                    && number.abs() < 9.0e15
                {
                    Value::from(*number as i64)
                } else {
                    Number::from_f64(*number)
                        .map(Value::Number)
                        .unwrap_or(Value::Null)
                }
            }
            JsValue::String(text) => Value::String(text.to_string()),
            JsValue::Array(items) => Value::Array(items.to_vec()),
            JsValue::Object(map) => Value::Object((*map).clone()),
        }
    }

    /// JavaScript `typeof`.
    pub fn typeof_str(&self) -> &'static str {
        match self {
            JsValue::Undefined => "undefined",
            JsValue::Null | JsValue::Array(_) | JsValue::Object(_) => "object",
            JsValue::Bool(_) => "boolean",
            JsValue::Number(_) => "number",
            JsValue::String(_) => "string",
        }
    }

    /// The JS object graph of this value (for [`JsTree::inspect`]).
    pub fn to_tree(&self) -> JsTree {
        match self {
            JsValue::Undefined => JsTree::Undefined,
            JsValue::Null => JsTree::Null,
            JsValue::Bool(boolean) => JsTree::Bool(*boolean),
            JsValue::Number(number) => JsTree::Number(*number),
            JsValue::String(text) => JsTree::String(text.to_string()),
            JsValue::Array(items) => JsTree::from(&Value::Array(items.to_vec())),
            JsValue::Object(map) => JsTree::from(&Value::Object((*map).clone())),
        }
    }

    /// Node `util.inspect(value)` with the default options, as the
    /// validator error messages interpolate it (see [`crate::js_inspect`]).
    pub fn inspect(&self) -> String {
        self.to_tree().inspect()
    }
}

impl<'a> From<&'a Value> for JsValue<'a> {
    fn from(value: &'a Value) -> Self {
        JsValue::from(Some(value))
    }
}

impl<'a> From<Option<&'a Value>> for JsValue<'a> {
    fn from(value: Option<&'a Value>) -> Self {
        match value {
            None => JsValue::Undefined,
            Some(Value::Null) => JsValue::Null,
            Some(Value::Bool(boolean)) => JsValue::Bool(*boolean),
            Some(Value::Number(number)) => JsValue::Number(number.as_f64().unwrap_or(f64::NAN)),
            Some(Value::String(text)) => JsValue::String(text),
            Some(Value::Array(items)) => JsValue::Array(items),
            Some(Value::Object(map)) => JsValue::Object(map),
        }
    }
}

/// Node `util.inspect` of a JSON value (see [`crate::js_inspect`]).
pub fn js_inspect(value: &Value) -> String {
    JsTree::from(value).inspect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn js_parse_int_takes_the_decimal_or_hex_prefix() {
        assert_eq!(js_parse_int("12"), 12.0);
        assert_eq!(js_parse_int("12abc"), 12.0);
        assert_eq!(js_parse_int("-12abc"), -12.0);
        assert_eq!(js_parse_int("0x10"), 16.0);
        assert_eq!(js_parse_int("0X1f"), 31.0);
        assert_eq!(js_parse_int("-0x10"), -16.0);
        // parseInt stops before the exponent.
        assert_eq!(js_parse_int("1e2"), 1.0);
        assert!(js_parse_int("abc").is_nan());
        assert!(js_parse_int("").is_nan());
        assert!(js_parse_int("0x").is_nan());
        assert!(!js_parse_int(" 42 ").is_nan());
        assert_eq!(js_parse_int(" 42 "), 42.0);
    }

    #[test]
    fn js_parse_float_takes_the_longest_numeric_prefix() {
        assert_eq!(js_parse_float("1"), 1.0);
        assert_eq!(js_parse_float("12.5abc"), 12.5);
        assert_eq!(js_parse_float("1e2"), 100.0);
        assert_eq!(js_parse_float("1.5e-2"), 0.015);
        assert_eq!(js_parse_float(".5"), 0.5);
        assert_eq!(js_parse_float("5."), 5.0);
        assert_eq!(js_parse_float("-3.25x"), -3.25);
        assert_eq!(js_parse_float("Infinity"), f64::INFINITY);
        assert!(js_parse_float("abc").is_nan());
        assert!(js_parse_float("").is_nan());
        assert!(js_parse_float("e5").is_nan());
        // 1e without digits: mantissa only.
        assert_eq!(js_parse_float("1e"), 1.0);
    }

    #[test]
    fn js_string_to_number_requires_the_whole_string() {
        assert_eq!(js_string_to_number("2.5"), 2.5);
        assert_eq!(js_string_to_number(" 5 "), 5.0);
        assert_eq!(js_string_to_number("0x10"), 16.0);
        assert_eq!(js_string_to_number("1e2"), 100.0);
        assert_eq!(js_string_to_number(""), 0.0);
        assert_eq!(js_string_to_number("+42"), 42.0);
        assert!(js_string_to_number("12abc").is_nan());
        assert!(js_string_to_number("abc").is_nan());
        assert!(js_string_to_number("1,2").is_nan());
        assert_eq!(js_string_to_number("Infinity"), f64::INFINITY);
        assert_eq!(js_string_to_number("-Infinity"), f64::NEG_INFINITY);
    }

    #[test]
    fn js_number_coerces_like_javascript() {
        assert_eq!(js_number(&json!("2.5")), 2.5);
        assert_eq!(js_number(&json!(" 5 ")), 5.0);
        assert!(js_number(&json!("abc")).is_nan());
        assert_eq!(js_number(&json!(true)), 1.0);
        assert_eq!(js_number(&json!(false)), 0.0);
        assert_eq!(js_number(&json!(null)), 0.0);
        // [] stringifies to '' which is 0; [5] to '5'.
        assert_eq!(js_number(&json!([])), 0.0);
        assert_eq!(js_number(&json!([5])), 5.0);
        assert!(js_number(&json!([1, 2])).is_nan());
        assert!(js_number(&json!({})).is_nan());
    }

    #[test]
    fn js_truthy_matches_javascript_falsiness() {
        assert!(!js_truthy(None));
        assert!(!js_truthy(Some(&Value::Null)));
        assert!(!js_truthy(Some(&json!(""))));
        assert!(!js_truthy(Some(&json!(0))));
        assert!(!js_truthy(Some(&json!(false))));
        assert!(!js_truthy(Some(&json!(0.0))));
        assert!(js_truthy(Some(&json!("0"))));
        assert!(js_truthy(Some(&json!([]))));
        assert!(js_truthy(Some(&json!({}))));
        assert!(js_truthy(Some(&json!(1))));
        assert!(js_truthy(Some(&json!("a"))));
    }

    #[test]
    fn js_to_string_matches_template_interpolation() {
        assert_eq!(js_to_string(&json!("abc")), "abc");
        assert_eq!(js_to_string(&json!(-1)), "-1");
        assert_eq!(js_to_string(&json!(1.5)), "1.5");
        assert_eq!(js_to_string(&json!(true)), "true");
        assert_eq!(js_to_string(&Value::Null), "null");
        assert_eq!(js_to_string(&json!([])), "");
        assert_eq!(js_to_string(&json!([1, 2])), "1,2");
        assert_eq!(js_to_string(&json!({ "a": 1 })), "[object Object]");
    }

    // ---- golden replay (eck/contract/js-golden/*.json)

    use crate::golden::{self, as_f64_tagged, clean_required, num, tag, Outcome};

    fn string_golden(name: &str, text: &str, count: usize, f: fn(&str) -> Outcome) {
        let golden = golden::load(text);
        let stats = golden::replay(name, &golden, |row| match row.input.as_str() {
            Some(input) => f(input),
            None => Outcome::Unsupported("input is not a string".into()),
        });
        assert_eq!(stats.replayed, count, "{name}");
        assert_eq!(stats.rows, count, "{name}");
    }

    #[test]
    fn golden_js_parse_int() {
        string_golden(
            "js-parseInt",
            include_str!("../../../contract/js-golden/js-parseInt.json"),
            861,
            |s| Outcome::Output(num(js_parse_int(s))),
        );
    }

    #[test]
    fn golden_js_parse_float() {
        string_golden(
            "js-parseFloat",
            include_str!("../../../contract/js-golden/js-parseFloat.json"),
            883,
            |s| Outcome::Output(num(js_parse_float(s))),
        );
    }

    #[test]
    fn golden_js_string_trim() {
        string_golden(
            "js-string-trim",
            include_str!("../../../contract/js-golden/js-string-trim.json"),
            211,
            |s| Outcome::Output(Value::String(js_trim(s).to_string())),
        );
    }

    #[test]
    fn golden_js_number() {
        let golden = golden::load(include_str!("../../../contract/js-golden/js-Number.json"));
        let stats = golden::replay("js-Number", &golden, |row| {
            let input = &row.input;
            match tag(input) {
                // `Number(undefined)` is NaN.
                Some("undefined") => Outcome::Output(num(f64::NAN)),
                // NaN / Infinity / -Infinity / -0 are numbers: Number(x) is x.
                Some(_) => match as_f64_tagged(input) {
                    Some(number) => Outcome::Output(num(number)),
                    None => Outcome::Unsupported("tagged value".into()),
                },
                None => match clean_required(input) {
                    Ok(value) => Outcome::Output(num(js_number(&value))),
                    Err(why) => Outcome::Unsupported(why),
                },
            }
        });
        assert_eq!(stats.replayed, 899);
        assert_eq!(stats.optional_replayed + stats.optional_skipped, 1);
        assert_eq!(stats.optional_mismatched, 0);
    }

    #[test]
    fn golden_js_string_number() {
        let golden = golden::load(include_str!(
            "../../../contract/js-golden/js-String-number.json"
        ));
        let stats = golden::replay("js-String-number", &golden, |row| {
            match as_f64_tagged(&row.input) {
                Some(number) => Outcome::Output(Value::String(js_number_to_string(number))),
                None => Outcome::Unsupported("not a number".into()),
            }
        });
        assert_eq!(stats.replayed, 528);
    }

    #[test]
    fn js_substring_clamps_swaps_and_never_panics() {
        // every expectation below was printed by `node -e` (String.prototype.substring)
        assert_eq!(js_substring("abc", 1.0, 2.0), "b");
        assert_eq!(js_substring("abc", 2.0, 1.0), "b");
        assert_eq!(js_substring("abc", 1.0, 0.0), "a");
        assert_eq!(js_substring("abc", -5.0, 2.0), "ab");
        assert_eq!(js_substring("abc", f64::NAN, 2.0), "ab");
        assert_eq!(js_substring("abc", 1.0, f64::NAN), "a");
        assert_eq!(js_substring("abc", 1.0, 99.0), "bc");
        assert_eq!(js_substring("abc", 5.0, 9.0), "");
        assert_eq!(js_substring("", 1.0, 0.0), "");
        assert_eq!(js_substring("\"", 1.0, 0.0), "\"");
        assert_eq!(js_substring("a😀b", 1.0, 3.0), "😀");
        assert_eq!(js_substring("abc", 0.0, -1.0), "");
        assert_eq!(js_substring("abc", f64::INFINITY, 0.0), "abc");
        assert_eq!(js_substring("abc", 1.9, 2.9), "b");
    }

    #[test]
    fn js_slice_range_clamps_like_array_slice() {
        // each expectation was printed by `node -e` for `[0, 1, 2].slice(start, end)`
        let pick = |start: f64, end: Option<f64>| -> Vec<usize> {
            js_slice_range(3, start, end).collect()
        };
        assert_eq!(pick(0.0, Some(61.0)), [0, 1, 2]);
        assert_eq!(pick(-1.0, None), [2]);
        assert_eq!(pick(1.0, Some(-1.0)), [1]);
        assert_eq!(pick(5.0, Some(9.0)), Vec::<usize>::new());
        assert_eq!(pick(f64::NAN, Some(2.0)), [0, 1]);
        assert_eq!(pick(0.0, Some(f64::NAN)), Vec::<usize>::new());
        assert_eq!(pick(-9.0, Some(2.0)), [0, 1]);
        assert_eq!(pick(1.9, Some(2.9)), [1]);
        assert_eq!(pick(2.0, Some(1.0)), Vec::<usize>::new());
        assert_eq!(pick(-1.0, Some(-1.0)), Vec::<usize>::new());
        assert_eq!(pick(0.0, Some(f64::INFINITY)), [0, 1, 2]);
        assert_eq!(pick(f64::NEG_INFINITY, Some(2.0)), [0, 1]);
        assert_eq!(pick(1.0, Some(f64::NEG_INFINITY)), Vec::<usize>::new());
        assert_eq!(js_slice_range(0, 0.0, Some(61.0)), 0..0);
    }
}
