//! Q-055, part 1: the value schemas a saved view filter's `value` string goes through, the JS built-ins they lean
//! on, and the error type of the whole item.
//!
//! Ports (under `packages/twenty-shared/src/utils/`):
//!
//! - `filter/utils/validation-schemas/arrayOfStringsOrVariablesSchema.ts` -> [`array_of_strings_or_variables`]
//! - `filter/utils/validation-schemas/arrayOfUuidsOrVariablesSchema.ts` (`arrayOfUuidOrVariableSchema`, which is
//!   the strict schema with `.catch([])`) -> [`array_of_uuid_or_variable`]
//! - `filter/utils/validation-schemas/jsonRelationFilterValueSchema.ts` -> [`json_relation_filter_value`]
//! - `filter/utils/validation-schemas/filterValueScalarSchemas.ts` -> [`numeric_filter_value`],
//!   [`boolean_filter_value`], [`actor_source_filter_value`], [`instant_filter_value`], [`plain_date_filter_value`],
//!   [`plain_date_or_instant_filter_value`]
//! - `validation/isValidUuid.ts` -> [`is_valid_uuid`], `validation/isValidVariable.ts` -> [`is_valid_variable`]
//! - `filter/utils/fieldRatingConvertors.ts` -> [`convert_rating_to_rating_value`],
//!   [`convert_greater_than_or_equal_rating_to_array_of_rating_values`],
//!   [`convert_less_than_or_equal_rating_to_array_of_rating_values`]
//! - `currency/convertCurrencyAmountToCurrencyMicros.ts` -> [`convert_currency_amount_to_currency_micros`]
//!
//! # zod
//!
//! zod is not rewritten: each schema is the one function its callers use (`safeParse` / `parse`), returning the
//! parsed value or a [`ZodFailure`] whose issues carry zod's issue `code`. The golden rows were produced with zod
//! 4.1.11 (upstream locks 4.6.7, which is not installed): the replay compares success / failure, the parsed values,
//! the issue codes and count, and the issue message only where the text is upstream's own (`'Expected an array of
//! strings'`, `'Expected a number'`, ...). zod's built-in messages and the texts of `JSON.parse` errors (V8's) are
//! not reproduced (`ZodIssue::comparable == false`).
//!
//! # JS built-ins (each pinned by the golden files named in its doc)
//!
//! `String.prototype.trim` and the `\s` class ([`js_trim`]), `parseFloat` ([`js_parse_float`]), `Number.prototype
//! .toString()` ([`js_number_to_string`]), `Math.round` ([`js_math_round`]) and `JSON.parse` ([`json_parse`]) are
//! written here because the shared `js.rs` of the first part of the queue uses Rust's `str::trim` (Unicode
//! `White_Space`: it strips U+0085 and keeps U+FEFF, JS does the opposite) and formats numbers of 1e21 and above
//! and small fractions differently from JS.

use crate::tail_instant::{Instant, PlainDate};
use crate::tail_zoned::TemporalError;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::fmt;
use std::sync::OnceLock;

// ---------------------------------------------------------------------------------------------------------------
// errors of the item
// ---------------------------------------------------------------------------------------------------------------

/// One issue of a `ZodError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZodIssue {
    /// zod's issue code (`custom`, `invalid_type`, `invalid_value`).
    pub code: String,
    pub message: String,
    /// `true` when `message` is upstream's own text (a refine / addIssue message of twenty-shared); `false` for a
    /// zod built-in message or a `JSON.parse` error text, which this port does not reproduce word for word.
    pub comparable: bool,
}

/// The issues of a failed `safeParse` / the `ZodError` a `parse` throws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZodFailure {
    pub issues: Vec<ZodIssue>,
}

impl ZodFailure {
    fn custom(message: impl Into<String>) -> ZodFailure {
        ZodFailure {
            issues: vec![ZodIssue {
                code: "custom".into(),
                message: message.into(),
                comparable: true,
            }],
        }
    }

    fn json(error: &str) -> ZodFailure {
        ZodFailure {
            issues: vec![ZodIssue {
                code: "custom".into(),
                message: error.to_string(),
                comparable: false,
            }],
        }
    }

    fn builtin(code: &str, message: String) -> ZodFailure {
        ZodFailure {
            issues: vec![builtin_issue(code, message)],
        }
    }
}

fn builtin_issue(code: &str, message: String) -> ZodIssue {
    ZodIssue {
        code: code.into(),
        message,
        comparable: false,
    }
}

/// What the ported functions throw, by JS class. Messages are upstream's texts.
#[derive(Debug, Clone, PartialEq)]
pub enum ViewFilterError {
    /// `throw new Error(message)`.
    Error(String),
    /// `throw new CustomError(message, code)` (`packages/twenty-shared/src/utils/errors/CustomError.ts`).
    Custom { message: String, code: String },
    /// A `RangeError` of `temporal-polyfill` (invalid time zone, out-of-bounds date, ...).
    Range(String),
    /// A `TypeError` of the JS runtime (`undefined.trim()`), V8's wording.
    Type(String),
    /// A `SyntaxError` of `JSON.parse`; the message is serde_json's, not V8's.
    Syntax(String),
    /// A `ZodError` thrown by `schema.parse`.
    Zod(ZodFailure),
}

impl ViewFilterError {
    pub fn class(&self) -> &'static str {
        match self {
            ViewFilterError::Error(_) => "Error",
            ViewFilterError::Custom { .. } => "CustomError",
            ViewFilterError::Range(_) => "RangeError",
            ViewFilterError::Type(_) => "TypeError",
            ViewFilterError::Syntax(_) => "SyntaxError",
            ViewFilterError::Zod(_) => "ZodError",
        }
    }

    pub fn message(&self) -> String {
        match self {
            ViewFilterError::Error(m)
            | ViewFilterError::Range(m)
            | ViewFilterError::Type(m)
            | ViewFilterError::Syntax(m) => m.clone(),
            ViewFilterError::Custom { message, .. } => message.clone(),
            ViewFilterError::Zod(f) => f
                .issues
                .iter()
                .map(|i| i.message.as_str())
                .collect::<Vec<_>>()
                .join("; "),
        }
    }

    pub fn code(&self) -> Option<&str> {
        match self {
            ViewFilterError::Custom { code, .. } => Some(code),
            _ => None,
        }
    }

    pub(crate) fn custom(message: impl Into<String>, code: &str) -> ViewFilterError {
        ViewFilterError::Custom {
            message: message.into(),
            code: code.into(),
        }
    }
}

impl fmt::Display for ViewFilterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.class(), self.message())
    }
}

impl std::error::Error for ViewFilterError {}

impl From<TemporalError> for ViewFilterError {
    fn from(e: TemporalError) -> Self {
        ViewFilterError::Range(e.message().to_string())
    }
}

// ---------------------------------------------------------------------------------------------------------------
// JS built-ins
// ---------------------------------------------------------------------------------------------------------------

/// ECMA-262 `WhiteSpace` and `LineTerminator` (the set `String.prototype.trim` strips and the regex class `\s`
/// matches): TAB, VT, FF, SPACE, NBSP, ZWNBSP (U+FEFF), the `Zs` category (U+1680, U+2000-U+200A, U+202F,
/// U+205F, U+3000), LF, CR, LS, PS. U+0085, U+180E and U+200B are NOT in it (replayed: tail-view-filter-helpers.json
/// `generateILikeFiltersForCompositeFields` rows, tail-view-filter-schemas.json `numericFilterValueSchema` rows).
pub fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{0009}'
            | '\u{000A}'
            | '\u{000B}'
            | '\u{000C}'
            | '\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// `String.prototype.trim()`.
pub fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// `parseFloat(string)` (ECMA-262 `StrDecimalLiteral` prefix after leading `StrWhiteSpace`): optional sign, then
/// `Infinity` or the longest `digits[.digits][e[+-]digits]` / `.digits[...]` prefix; `NaN` when there is none.
/// Replayed through every NUMBER / RATING / CURRENCY row of tail-view-filter-main*.json and the
/// `numericFilterValueSchema` rows.
pub fn js_parse_float(text: &str) -> f64 {
    let rest = text.trim_start_matches(is_js_whitespace);
    let (negative, body) = match rest.as_bytes().first() {
        Some(b'-') => (true, &rest[1..]),
        Some(b'+') => (false, &rest[1..]),
        _ => (false, rest),
    };
    let sign = |x: f64| if negative { -x } else { x };
    if body.starts_with("Infinity") {
        return sign(f64::INFINITY);
    }
    let bytes = body.as_bytes();
    let mut end = 0;
    let mut digits = 0;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
        digits += 1;
    }
    if end < bytes.len() && bytes[end] == b'.' {
        let mut frac_end = end + 1;
        let mut frac_digits = 0;
        while frac_end < bytes.len() && bytes[frac_end].is_ascii_digit() {
            frac_end += 1;
            frac_digits += 1;
        }
        if digits > 0 || frac_digits > 0 {
            end = frac_end;
            digits += frac_digits;
        }
    }
    if digits == 0 {
        return f64::NAN;
    }
    if end < bytes.len() && (bytes[end] == b'e' || bytes[end] == b'E') {
        let mut exp_end = end + 1;
        if exp_end < bytes.len() && (bytes[exp_end] == b'+' || bytes[exp_end] == b'-') {
            exp_end += 1;
        }
        let exp_start = exp_end;
        while exp_end < bytes.len() && bytes[exp_end].is_ascii_digit() {
            exp_end += 1;
        }
        if exp_end > exp_start {
            end = exp_end;
        }
    }
    let literal = &body[..end];
    // Rust's parser accepts `5.` and `.5` and rounds correctly, as JS does
    sign(literal.parse::<f64>().unwrap_or(f64::NAN))
}

/// `Number.prototype.toString()` (ECMA-262 `Number::toString`, radix 10): the shortest round-trip digits (Rust's
/// `{:e}` gives them), laid out by the spec's `k` / `n` rules (`1e+21`, `1e-7`, `0.000001`, `123456789012345680000`).
/// Replayed by the `convertRatingToRatingValue` rows of tail-view-filter-helpers.json.
pub fn js_number_to_string(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x == 0.0 {
        return "0".into();
    }
    if x < 0.0 {
        return format!("-{}", js_number_to_string(-x));
    }
    if x.is_infinite() {
        return "Infinity".into();
    }
    let sci = format!("{:e}", x);
    let (mantissa, exponent) = sci.split_once('e').unwrap_or((&sci, "0"));
    let digits: String = mantissa.chars().filter(|c| c.is_ascii_digit()).collect();
    let exponent: i64 = exponent.parse().unwrap_or(0);
    let k = digits.len() as i64;
    let n = exponent + 1;
    if k <= n && n <= 21 {
        format!("{}{}", digits, "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{}", "0".repeat((-n) as usize), digits)
    } else {
        let e = n - 1;
        let sign = if e >= 0 { '+' } else { '-' };
        if k == 1 {
            format!("{}e{}{}", digits, sign, e.abs())
        } else {
            format!("{}.{}e{}{}", &digits[..1], &digits[1..], sign, e.abs())
        }
    }
}

/// `Math.round(x)`: the integer nearest to `x`, a tie towards +Infinity; `-0` for `x` in `[-0.5, -0]`; non-finite
/// values unchanged. Replayed by the `convertCurrencyAmountToCurrencyMicros` rows.
pub fn js_math_round(x: f64) -> f64 {
    if !x.is_finite() {
        return x;
    }
    let floor = x.floor();
    let rounded = if x - floor >= 0.5 { floor + 1.0 } else { floor };
    if rounded == 0.0 && x < 0.0 {
        -0.0
    } else {
        rounded
    }
}

/// A JS number as a JSON value of this port: integral values within the safe range as JSON integers, other finite
/// numbers as JSON floats, and `NaN`, `Infinity`, `-Infinity`, `-0` in the tagged form of
/// `eck/contract/js-golden/README.md` (`{"$js": "NaN"}`), which JSON cannot hold. A caller that serialises a
/// filter for the wire decides what to do with a tag (`JSON.stringify` would write `null`).
pub fn js_number_value(x: f64) -> Value {
    if x.is_nan() {
        json!({"$js": "NaN"})
    } else if x == f64::INFINITY {
        json!({"$js": "Infinity"})
    } else if x == f64::NEG_INFINITY {
        json!({"$js": "-Infinity"})
    } else if x == 0.0 && x.is_sign_negative() {
        json!({"$js": "-0"})
    } else if x.fract() == 0.0 && x.abs() <= 9_007_199_254_740_991.0 {
        json!(x as i64)
    } else {
        json!(x)
    }
}

/// A tagged number of [`js_number_value`] (`NaN`, `Infinity`, `-Infinity`, `-0`): `typeof` says `number`.
pub fn is_number_tag(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.len() == 1
                && matches!(
                    map.get("$js").and_then(|t| t.as_str()),
                    Some("NaN" | "Infinity" | "-Infinity" | "-0")
                )
        }
        _ => false,
    }
}

/// The key a number token is wrapped in while serde_json reads the structure (see [`json_parse`]).
const NUMBER_TOKEN_KEY: &str = "\u{1}num\u{1}";

/// The JSON number grammar (RFC 8259 / ECMA-404), which `JSON.parse` applies.
fn json_number_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?$")
            .expect("json number pattern")
    })
}

/// `JSON.parse(text)`. serde_json reads the structure and the strings; number tokens are lifted out first and
/// converted with Rust's correctly rounded `str::parse::<f64>`, so they come out as V8's doubles: `1e400` is
/// `Infinity`, `-0` is `-0`, `12345678901234567890` is the nearest double (all as [`js_number_value`] encodes
/// them; serde_json alone rejects `1e400` and, without its `float_roundtrip` feature, misreads some decimals by
/// one ulp). Replayed by the `actorSourceFilterValueSchema` / `jsonRelationFilterValueSchema` rows. The error text
/// is serde_json's (V8's `SyntaxError` wording is not reproduced). Not covered: lone surrogate escapes
/// (`"\ud800"`, V8 accepts them, a Rust `String` cannot hold them) and nesting deeper than 128 levels.
pub fn json_parse(text: &str) -> Result<Value, String> {
    let mut wrapped = String::with_capacity(text.len() + 16);
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            wrapped.push(c);
            if c == '\\' {
                if let Some(n) = chars.next() {
                    wrapped.push(n);
                }
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
            wrapped.push(c);
        } else if c == '-' || c.is_ascii_digit() {
            let mut token = String::from(c);
            while let Some(&n) = chars.peek() {
                if n.is_ascii_digit() || matches!(n, '.' | 'e' | 'E' | '+' | '-') {
                    token.push(n);
                    chars.next();
                } else {
                    break;
                }
            }
            if !json_number_regex().is_match(&token) {
                return Err(format!("invalid number {}", token));
            }
            // the key written as JSON escapes (a raw control character is not allowed in a JSON string)
            wrapped.push_str(&format!("{{\"\\u0001num\\u0001\":\"{}\"}}", token));
        } else {
            wrapped.push(c);
        }
    }
    let value: Value = serde_json::from_str(&wrapped).map_err(|e| e.to_string())?;
    fn restore(value: Value) -> Value {
        match value {
            Value::Object(map) => {
                if map.len() == 1 {
                    if let Some(Value::String(token)) = map.get(NUMBER_TOKEN_KEY) {
                        return js_number_value(token.parse::<f64>().unwrap_or(f64::NAN));
                    }
                }
                Value::Object(map.into_iter().map(|(k, v)| (k, restore(v))).collect())
            }
            Value::Array(items) => Value::Array(items.into_iter().map(restore).collect()),
            other => other,
        }
    }
    Ok(restore(value))
}

/// zod 4's name of a value's type in `invalid_type` messages.
fn zod_type_name(value: Option<&Value>) -> &'static str {
    match value {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(v @ Value::Object(_)) if is_number_tag(v) => "number",
        Some(Value::Object(_)) => "object",
    }
}

fn expected_string(value: Option<Option<&str>>) -> ZodFailure {
    // value: None = undefined, Some(None) = null
    let received = match value {
        None => "undefined",
        Some(None) => "null",
        Some(Some(_)) => "string",
    };
    ZodFailure::builtin(
        "invalid_type",
        format!("Invalid input: expected string, received {}", received),
    )
}

/// The input of a schema: a JS `string | null | undefined` (`None` = undefined, `Some(None)` = null).
pub type SchemaInput<'a> = Option<Option<&'a str>>;

fn require_string(value: SchemaInput<'_>) -> Result<&str, ZodFailure> {
    match value {
        Some(Some(s)) => Ok(s),
        other => Err(expected_string(other)),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// small validators
// ---------------------------------------------------------------------------------------------------------------

/// `isValidVariable`: `/^{{[^{}]+}}$/` (`validation/isValidVariable.ts` line 2). Rust form `^\{\{[^{}]+\}\}$`:
/// a negated class matches line terminators in both engines, `$` is the end of input in both (no `m` flag).
pub fn is_valid_variable(text: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\{\{[^{}]+\}\}$").expect("variable pattern"))
        .is_match(text)
}

/// `isValidUuid`: `/^[0-9a-f]{8}-[0-9a-f]{4}-[1-5][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i`
/// (`validation/isValidUuid.ts` lines 2-3). Rust form with the case folded into the classes (JS `/i` without `u`
/// maps no non-ASCII character onto these ASCII letters).
pub fn is_valid_uuid(text: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[1-5][0-9a-fA-F]{3}-[89abAB][0-9a-fA-F]{3}-[0-9a-fA-F]{12}$",
        )
        .expect("uuid pattern")
    })
    .is_match(text)
}

// ---------------------------------------------------------------------------------------------------------------
// schemas
// ---------------------------------------------------------------------------------------------------------------

/// `arrayOfStringsOrVariablesSchema.safeParse(value)`.
pub fn array_of_strings_or_variables(value: SchemaInput<'_>) -> Result<Vec<String>, ZodFailure> {
    let text = require_string(value)?;
    let parsed = if text.is_empty() {
        return Ok(Vec::new());
    } else if is_valid_variable(text) {
        return Ok(vec![text.to_string()]);
    } else {
        json_parse(text).map_err(|e| ZodFailure::json(&e))?
    };
    match parsed {
        Value::Array(items) if items.iter().all(|i| i.is_string()) => Ok(items
            .into_iter()
            .map(|i| i.as_str().unwrap_or_default().to_string())
            .collect()),
        _ => Err(ZodFailure::custom("Expected an array of strings")),
    }
}

/// `arrayOfUuidOrVariableSchema.parse(value)` (never throws: `.catch([])`).
pub fn array_of_uuid_or_variable(value: SchemaInput<'_>) -> Vec<String> {
    let candidates: Vec<Value> = match value {
        Some(Some(text)) => {
            if is_valid_variable(text) {
                vec![Value::String(text.to_string())]
            } else {
                match json_parse(text) {
                    Ok(Value::Array(items)) => items,
                    Ok(other) => vec![other],
                    Err(_) => vec![Value::String(text.to_string())],
                }
            }
        }
        // a non-string is wrapped as [value] and fails the element check
        _ => return Vec::new(),
    };
    let mut out = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        match candidate {
            Value::String(s) if is_valid_uuid(&s) || is_valid_variable(&s) => out.push(s),
            _ => return Vec::new(),
        }
    }
    out
}

/// The parsed `jsonRelationFilterValueSchema` value (`relationFilterValueSchemaObject`; unknown keys stripped).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RelationFilterValue {
    pub is_current_workspace_member_selected: Option<bool>,
    pub is_current_record_selected: Option<bool>,
    pub selected_record_ids: Vec<String>,
}

impl RelationFilterValue {
    /// The object zod returns (absent optional keys stay absent).
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        if let Some(b) = self.is_current_workspace_member_selected {
            map.insert("isCurrentWorkspaceMemberSelected".into(), json!(b));
        }
        if let Some(b) = self.is_current_record_selected {
            map.insert("isCurrentRecordSelected".into(), json!(b));
        }
        map.insert("selectedRecordIds".into(), json!(self.selected_record_ids));
        Value::Object(map)
    }
}

/// `jsonRelationFilterValueSchema.safeParse(value)`.
pub fn json_relation_filter_value(
    value: SchemaInput<'_>,
) -> Result<RelationFilterValue, ZodFailure> {
    let text = require_string(value)?;
    let parsed = json_parse(text).map_err(|e| ZodFailure::json(&e))?;
    let object = match &parsed {
        Value::Object(o) if !is_number_tag(&parsed) => o,
        other => {
            return Err(ZodFailure::builtin(
                "invalid_type",
                format!(
                    "Invalid input: expected object, received {}",
                    zod_type_name(Some(other))
                ),
            ))
        }
    };
    let mut issues = Vec::new();
    let mut optional_bool = |key: &str| match object.get(key) {
        None => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(other) => {
            issues.push(builtin_issue(
                "invalid_type",
                format!(
                    "Invalid input: expected boolean, received {}",
                    zod_type_name(Some(other))
                ),
            ));
            None
        }
    };
    let member = optional_bool("isCurrentWorkspaceMemberSelected");
    let record = optional_bool("isCurrentRecordSelected");
    let mut ids = Vec::new();
    match object.get("selectedRecordIds") {
        Some(Value::Array(items)) => {
            for item in items {
                match item {
                    Value::String(s) => ids.push(s.clone()),
                    other => issues.push(builtin_issue(
                        "invalid_type",
                        format!(
                            "Invalid input: expected string, received {}",
                            zod_type_name(Some(other))
                        ),
                    )),
                }
            }
        }
        other => issues.push(builtin_issue(
            "invalid_type",
            format!(
                "Invalid input: expected array, received {}",
                zod_type_name(other)
            ),
        )),
    }
    if !issues.is_empty() {
        return Err(ZodFailure { issues });
    }
    Ok(RelationFilterValue {
        is_current_workspace_member_selected: member,
        is_current_record_selected: record,
        selected_record_ids: ids,
    })
}

/// `NUMERIC_VALUE` of filterValueScalarSchemas.ts line 9: `/^[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?$/`; JS `\d`
/// is ASCII (no `u` flag), so the Rust form spells `[0-9]`.
fn numeric_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^[+-]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)(?:[eE][+-]?[0-9]+)?$")
            .expect("numeric pattern")
    })
}

/// `numericFilterValueSchema.safeParse(value)`.
pub fn numeric_filter_value(value: SchemaInput<'_>) -> Result<f64, ZodFailure> {
    let text = require_string(value)?;
    if !numeric_regex().is_match(js_trim(text)) {
        return Err(ZodFailure::custom("Expected a number"));
    }
    let number = js_parse_float(text);
    if !number.is_finite() {
        return Err(ZodFailure::custom("Expected a finite number"));
    }
    Ok(number)
}

/// `booleanFilterValueSchema.safeParse(value)` (`z.enum(['true', 'false']).transform(v => v === 'true')`).
pub fn boolean_filter_value(value: SchemaInput<'_>) -> Result<bool, ZodFailure> {
    match value {
        Some(Some("true")) => Ok(true),
        Some(Some("false")) => Ok(false),
        _ => Err(ZodFailure::builtin(
            "invalid_value",
            "Invalid option: expected one of \"true\"|\"false\"".into(),
        )),
    }
}

/// `FieldActorSource` (`packages/twenty-shared/src/types/composite-types/actor.composite-type.ts`), in
/// declaration order (`Object.values` order).
pub const FIELD_ACTOR_SOURCES: [&str; 10] = [
    "EMAIL",
    "CALENDAR",
    "WORKFLOW",
    "AGENT",
    "API",
    "IMPORT",
    "MANUAL",
    "SYSTEM",
    "WEBHOOK",
    "APPLICATION",
];

/// `actorSourceFilterValueSchema.safeParse(value)`.
pub fn actor_source_filter_value(value: SchemaInput<'_>) -> Result<Vec<String>, ZodFailure> {
    let text = require_string(value)?;
    let parsed = json_parse(text).map_err(|e| ZodFailure::json(&e))?;
    let items = match parsed {
        Value::Array(items) => items,
        other => {
            return Err(ZodFailure::builtin(
                "invalid_type",
                format!(
                    "Invalid input: expected array, received {}",
                    zod_type_name(Some(&other))
                ),
            ))
        }
    };
    let mut issues = Vec::new();
    let mut out = Vec::new();
    for item in items {
        match item.as_str() {
            Some(s) if FIELD_ACTOR_SOURCES.contains(&s) => out.push(s.to_string()),
            _ => issues.push(builtin_issue("invalid_value", "Invalid option".into())),
        }
    }
    if issues.is_empty() {
        Ok(out)
    } else {
        Err(ZodFailure { issues })
    }
}

/// `instantFilterValueSchema.safeParse(value)`.
pub fn instant_filter_value(value: SchemaInput<'_>) -> Result<Instant, ZodFailure> {
    let text = require_string(value)?;
    Instant::from_iso(text)
        .map_err(|_| ZodFailure::custom("Expected an ISO date time, e.g. \"2026-01-31T00:00:00Z\""))
}

/// `plainDateFilterValueSchema.safeParse(value)`.
pub fn plain_date_filter_value(value: SchemaInput<'_>) -> Result<PlainDate, ZodFailure> {
    let text = require_string(value)?;
    PlainDate::from_iso(text)
        .map_err(|_| ZodFailure::custom("Expected an ISO date, e.g. \"2026-01-31\""))
}

/// The value of `plainDateOrInstantFilterValueSchema`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlainDateOrInstant {
    Instant(Instant),
    PlainDate(PlainDate),
}

/// `plainDateOrInstantFilterValueSchema.safeParse(value)`: `value.includes('T')` (upper-case only) picks
/// `Instant.from`, otherwise `PlainDate.from`.
pub fn plain_date_or_instant_filter_value(
    value: SchemaInput<'_>,
) -> Result<PlainDateOrInstant, ZodFailure> {
    let text = require_string(value)?;
    let parsed = if text.contains('T') {
        Instant::from_iso(text).map(PlainDateOrInstant::Instant)
    } else {
        PlainDate::from_iso(text).map(PlainDateOrInstant::PlainDate)
    };
    parsed.map_err(|_| ZodFailure::custom("Expected an ISO date or date time"))
}

// ---------------------------------------------------------------------------------------------------------------
// rating and currency converters
// ---------------------------------------------------------------------------------------------------------------

/// `RATING_VALUES` (`packages/twenty-shared/src/constants/RatingValues.ts`).
pub const RATING_VALUES: [&str; 5] = ["RATING_1", "RATING_2", "RATING_3", "RATING_4", "RATING_5"];

/// `convertRatingToRatingValue(rating)`: `` `RATING_${rating}` `` (JS number formatting).
pub fn convert_rating_to_rating_value(rating: f64) -> String {
    format!("RATING_{}", js_number_to_string(rating))
}

/// `Number(ratingValue.split('_')[1])` for the five constants: 1..=5.
fn rating_number(index: usize) -> f64 {
    (index + 1) as f64
}

/// `convertGreaterThanOrEqualRatingToArrayOfRatingValues(value)` (a NaN compares false).
pub fn convert_greater_than_or_equal_rating_to_array_of_rating_values(value: f64) -> Vec<String> {
    RATING_VALUES
        .iter()
        .enumerate()
        .filter(|(i, _)| rating_number(*i) >= value)
        .map(|(_, r)| r.to_string())
        .collect()
}

/// `convertLessThanOrEqualRatingToArrayOfRatingValues(value)`.
pub fn convert_less_than_or_equal_rating_to_array_of_rating_values(value: f64) -> Vec<String> {
    RATING_VALUES
        .iter()
        .enumerate()
        .filter(|(i, _)| rating_number(*i) <= value)
        .map(|(_, r)| r.to_string())
        .collect()
}

/// `convertCurrencyAmountToCurrencyMicros(amount)`: `Math.round(amount * 1000000)`.
pub fn convert_currency_amount_to_currency_micros(amount: f64) -> f64 {
    js_math_round(amount * 1_000_000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_formatting_and_rounding() {
        assert_eq!(js_number_to_string(1e21), "1e+21");
        assert_eq!(js_number_to_string(1e-7), "1e-7");
        assert_eq!(js_number_to_string(0.000001), "0.000001");
        assert_eq!(
            js_number_to_string(123456789012345680000.0),
            "123456789012345680000"
        );
        assert_eq!(js_number_to_string(-0.0), "0");
        assert_eq!(js_number_to_string(3.5), "3.5");
        assert_eq!(js_math_round(-0.4).to_string(), "-0");
        assert_eq!(js_math_round(2.5), 3.0);
        assert_eq!(js_math_round(-2.5), -2.0);
    }

    #[test]
    fn parse_float_prefixes() {
        assert_eq!(js_parse_float("12abc"), 12.0);
        assert_eq!(js_parse_float(" \u{FEFF}5"), 5.0);
        assert!(js_parse_float("\u{0085}5").is_nan());
        assert_eq!(js_parse_float("5."), 5.0);
        assert_eq!(js_parse_float("1e"), 1.0);
        assert!(js_parse_float(".").is_nan());
        assert_eq!(js_parse_float("-Infinityx"), f64::NEG_INFINITY);
    }
}
