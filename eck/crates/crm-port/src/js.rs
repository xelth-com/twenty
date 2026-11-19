//! JS semantics that leak into ported behaviour (queue conventions, point
//! 2). One helper per JavaScript built-in, written once and reused by every
//! module; do not re-derive them per module.

use serde_json::{Map, Number, Value};

/// The length of the longest numeric prefix (digits with optional fraction
/// and exponent) of `chars`, which the caller has already stripped of a
/// sign. `0` when no mantissa digit is present. A trailing `e` without
/// digits is not consumed.
fn numeric_prefix_len(chars: &[char]) -> usize {
    let mut end = 0;
    let mut mantissa_digits = 0;

    while end < chars.len() && chars[end].is_ascii_digit() {
        end += 1;
        mantissa_digits += 1;
    }

    if end < chars.len() && chars[end] == '.' {
        let mut after_dot = end + 1;
        while after_dot < chars.len() && chars[after_dot].is_ascii_digit() {
            after_dot += 1;
            mantissa_digits += 1;
        }
        if mantissa_digits > 0 {
            end = after_dot;
        }
    }

    if mantissa_digits == 0 {
        return 0;
    }

    if end < chars.len() && (chars[end] == 'e' || chars[end] == 'E') {
        let mut exponent_end = end + 1;
        if exponent_end < chars.len() && (chars[exponent_end] == '+' || chars[exponent_end] == '-')
        {
            exponent_end += 1;
        }
        let exponent_digits_start = exponent_end;
        while exponent_end < chars.len() && chars[exponent_end].is_ascii_digit() {
            exponent_end += 1;
        }
        if exponent_end > exponent_digits_start {
            end = exponent_end;
        }
    }

    end
}

/// JavaScript `parseInt(string)` without a radix: leading and trailing
/// whitespace ignored, optional sign, `0x`/`0X` hex prefix, then the
/// longest prefix of decimal digits; `NaN` when nothing parses. ES5+ does
/// NOT treat a leading zero as octal.
pub fn js_parse_int(input: &str) -> f64 {
    let trimmed = input.trim();
    let bytes = trimmed.as_bytes();
    let mut index = 0;
    let mut negative = false;

    if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
        negative = bytes[index] == b'-';
        index += 1;
    }

    // Hex: `0x` must be followed by at least one hex digit.
    if index + 1 < bytes.len() && bytes[index] == b'0' && (bytes[index + 1] | 0x20) == b'x' {
        let digits: String = trimmed[index + 2..]
            .chars()
            .take_while(|c| c.is_ascii_hexdigit())
            .collect();
        if digits.is_empty() {
            return f64::NAN;
        }
        let value = u64::from_str_radix(&digits, 16)
            .map(|v| v as f64)
            .unwrap_or(f64::INFINITY);
        return signed(negative, value);
    }

    let digits: String = trimmed[index..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return f64::NAN;
    }
    signed(
        negative,
        digits.parse::<u64>().unwrap_or(u64::MAX >> 1) as f64,
    )
}

/// JavaScript `parseFloat(string)`: leading and trailing whitespace
/// ignored, optional sign, then the longest prefix that is a decimal number
/// (digits with optional fraction and exponent) or `Infinity`; `NaN` when
/// nothing parses.
pub fn js_parse_float(input: &str) -> f64 {
    let (negative, rest) = split_sign(input.trim());

    if let Some(number) = infinity_or_prefix(rest) {
        return signed(negative, number);
    }

    let chars: Vec<char> = rest.chars().collect();
    let end = numeric_prefix_len(&chars);
    if end == 0 {
        return f64::NAN;
    }
    let text: String = chars[..end].iter().collect();
    signed(negative, text.parse().unwrap_or(f64::NAN))
}

/// `Number(string)`: the WHOLE string must be a number (unlike
/// `parseFloat`); `''` is 0, surrounding whitespace is ignored, `0x` is
/// hex, anything else unparseable is NaN.
pub fn js_string_to_number(text: &str) -> f64 {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return 0.0;
    }

    let (negative, rest) = split_sign(trimmed);

    if let Some(hex) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
        if !hex.is_empty() && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return signed(
                negative,
                u64::from_str_radix(hex, 16)
                    .map(|v| v as f64)
                    .unwrap_or(f64::INFINITY),
            );
        }
        return f64::NAN;
    }

    if let Some(number) = infinity_or_prefix(rest) {
        return signed(negative, number);
    }

    let chars: Vec<char> = rest.chars().collect();
    let end = numeric_prefix_len(&chars);
    if end != chars.len() {
        return f64::NAN;
    }
    let text: String = chars[..end].iter().collect();
    signed(negative, text.parse().unwrap_or(f64::NAN))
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

/// A JS number in string form: integral values without a fraction, `-0` as
/// `"0"`.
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
    if number.fract() == 0.0 && number.abs() < 1e21 {
        return format!("{}", number as i64);
    }
    format!("{number}")
}

fn split_sign(text: &str) -> (bool, &str) {
    match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    }
}

/// `Some(+inf)` for an `Infinity` body (the sign is applied by the caller),
/// `Some(NaN)` for a body that cannot begin a number, `None` to fall back
/// to digit scanning.
fn infinity_or_prefix(rest: &str) -> Option<f64> {
    if let Some(tail) = rest.strip_prefix("Infinity") {
        // `InfinityX` is not a number; parseFloat would return NaN.
        return Some(if tail.is_empty() {
            f64::INFINITY
        } else {
            f64::NAN
        });
    }
    if rest.is_empty() || rest.starts_with(|c: char| c.is_ascii_digit()) || rest.starts_with('.') {
        None
    } else {
        Some(f64::NAN)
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
    /// The JSON view: `Undefined` and non-finite numbers become null.
    pub fn to_json(&self) -> Value {
        match self {
            JsValue::Undefined | JsValue::Null => Value::Null,
            JsValue::Bool(boolean) => Value::Bool(*boolean),
            JsValue::Number(number) => {
                if number.is_finite() && number.fract() == 0.0 && number.abs() < 1e21 {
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

    /// Node `util.inspect` formatting, as the validator error messages
    /// interpolate it.
    pub fn inspect(&self) -> String {
        match self {
            JsValue::Undefined => "undefined".to_string(),
            JsValue::Null => "null".to_string(),
            JsValue::Bool(boolean) => boolean.to_string(),
            JsValue::Number(number) => js_number_to_string(*number),
            JsValue::String(text) => js_inspect_string(text),
            JsValue::Array(items) => {
                let rendered: Vec<String> = items.iter().map(js_inspect).collect();
                if rendered.is_empty() {
                    "[]".to_string()
                } else {
                    format!("[ {} ]", rendered.join(", "))
                }
            }
            JsValue::Object(map) => {
                let rendered: Vec<String> = map
                    .iter()
                    .map(|(key, value)| format!("{}: {}", js_inspect_key(key), js_inspect(value)))
                    .collect();
                if rendered.is_empty() {
                    "{}".to_string()
                } else {
                    format!("{{ {} }}", rendered.join(", "))
                }
            }
        }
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

/// Node `util.inspect` of a JSON value (no undefined/NaN possible).
pub fn js_inspect(value: &Value) -> String {
    JsValue::from(Some(value)).inspect()
}

/// A single-quoted JS string with backslash and quote escaping.
fn js_inspect_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out.push('\'');
    out
}

/// Object keys print bare when they are valid identifiers.
fn js_inspect_key(key: &str) -> String {
    let valid = !key.is_empty()
        && key.chars().enumerate().all(|(index, c)| {
            c.is_ascii_alphanumeric() || c == '_' || c == '$' || (index > 0 && c.is_ascii_digit())
        })
        && !key.chars().next().is_some_and(|c| c.is_ascii_digit());
    if valid {
        key.to_string()
    } else {
        js_inspect_string(key)
    }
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
}
