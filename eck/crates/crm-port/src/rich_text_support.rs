//! Shared ground of the rich text items Q-040 / Q-041 / Q-042 (`rich_text_blocknote`, `rich_text_markdown_import`,
//! `rich_text_field`): the TipTap constants, the URL check behind a trait, `convertTextToTipTapNodes`, and the few
//! JS built-ins these converters lean on (`JSON.parse` / `JSON.stringify` number forms, `String.prototype.trim`,
//! UTF-16 `length`).
//!
//! Ports:
//!
//! - `packages/twenty-shared/src/utils/tiptap/tiptap-node-types.ts`, `tiptap-mark-types.ts`,
//!   `tiptap-document-schema-version.ts` -> the `NODE_*` / `MARK_*` constants and
//!   [`TIPTAP_DOCUMENT_SCHEMA_VERSION`]. These three files belong to Q-039 (`rich_text_tiptap_markdown`, ported by
//!   another worker in another branch); only the members the rich text items use are defined here, with upstream's
//!   strings, so that Q-039 can later replace them.
//! - `rich-text-colors.constant.ts`, `rich-text-text-alignments.constant.ts`,
//!   `rich-text-indentable-node-types.constant.ts`, `rich-text-max-heading-level.constant.ts`,
//!   `rich-text-max-indent-level.constant.ts`, `rich-text-url-max-length.constant.ts` -> the `RICH_TEXT_*` constants.
//! - `is-storable-rich-text-url.ts` -> [`is_storable_rich_text_url`]; `isSafeUrl`
//!   (`packages/twenty-shared/src/utils/url/isSafeUrl.ts`) parses with the WHATWG `URL` class, a library: it is the
//!   trait [`SafeUrl`] (no implementation in this crate; the tests use the answers of the real function recorded in
//!   the golden rows).
//! - `convert-text-to-tiptap-nodes.ts` -> [`convert_text_to_tiptap_nodes`].
//! - `packages/twenty-shared/src/utils/parseJson.ts` -> [`parse_json`].

use serde_json::{Map, Number, Value};

// ---------------------------------------------------------------------------------------------------------------
// constants
// ---------------------------------------------------------------------------------------------------------------

/// `TIPTAP_DOCUMENT_SCHEMA_VERSION` (`tiptap-document-schema-version.ts`: `= 1`).
pub const TIPTAP_DOCUMENT_SCHEMA_VERSION: u64 = 1;

/// `TIPTAP_NODE_TYPES` members used by the rich text items (`tiptap-node-types.ts`).
pub const NODE_DOCUMENT: &str = "doc";
pub const NODE_PARAGRAPH: &str = "paragraph";
pub const NODE_TEXT: &str = "text";
pub const NODE_HEADING: &str = "heading";
pub const NODE_MENTION_TAG: &str = "mentionTag";
pub const NODE_IMAGE: &str = "image";
pub const NODE_BULLET_LIST: &str = "bulletList";
pub const NODE_ORDERED_LIST: &str = "orderedList";
pub const NODE_LIST_ITEM: &str = "listItem";
pub const NODE_BLOCKQUOTE: &str = "blockquote";
pub const NODE_TASK_LIST: &str = "taskList";
pub const NODE_TASK_ITEM: &str = "taskItem";
pub const NODE_HARD_BREAK: &str = "hardBreak";
pub const NODE_DIVIDER: &str = "divider";
pub const NODE_CODE_BLOCK: &str = "codeBlock";
pub const NODE_TABLE: &str = "table";
pub const NODE_TABLE_ROW: &str = "tableRow";
pub const NODE_TABLE_HEADER: &str = "tableHeader";
pub const NODE_TABLE_CELL: &str = "tableCell";
pub const NODE_FILE: &str = "file";
pub const NODE_TOGGLE: &str = "toggle";

/// `TIPTAP_MARK_TYPES` (`tiptap-mark-types.ts`), every member.
pub const MARK_BOLD: &str = "bold";
pub const MARK_ITALIC: &str = "italic";
pub const MARK_UNDERLINE: &str = "underline";
pub const MARK_STRIKE: &str = "strike";
pub const MARK_LINK: &str = "link";
pub const MARK_CODE: &str = "code";
pub const MARK_TEXT_STYLE: &str = "textStyle";

/// `RICH_TEXT_COLORS` (`rich-text-colors.constant.ts`), in upstream order.
pub const RICH_TEXT_COLORS: [&str; 9] = [
    "gray", "brown", "red", "orange", "yellow", "green", "blue", "purple", "pink",
];

/// `RICH_TEXT_TEXT_ALIGNMENTS` (`rich-text-text-alignments.constant.ts`).
pub const RICH_TEXT_TEXT_ALIGNMENTS: [&str; 4] = ["left", "center", "right", "justify"];

/// `RICH_TEXT_INDENTABLE_NODE_TYPES` (`rich-text-indentable-node-types.constant.ts`).
pub const RICH_TEXT_INDENTABLE_NODE_TYPES: [&str; 8] = [
    NODE_PARAGRAPH,
    NODE_HEADING,
    NODE_BLOCKQUOTE,
    NODE_CODE_BLOCK,
    NODE_BULLET_LIST,
    NODE_ORDERED_LIST,
    NODE_TASK_LIST,
    NODE_TOGGLE,
];

/// `RICH_TEXT_MAX_HEADING_LEVEL` (`= 6`).
pub const RICH_TEXT_MAX_HEADING_LEVEL: f64 = 6.0;
/// `RICH_TEXT_MAX_INDENT_LEVEL` (`= 8`).
pub const RICH_TEXT_MAX_INDENT_LEVEL: f64 = 8.0;
/// `RICH_TEXT_URL_MAX_LENGTH` (`= 4_000`, compared with the JS `length`, i.e. UTF-16 code units).
pub const RICH_TEXT_URL_MAX_LENGTH: usize = 4_000;

// ---------------------------------------------------------------------------------------------------------------
// URL check (library behind a trait)
// ---------------------------------------------------------------------------------------------------------------

/// `isSafeUrl(url)` of `packages/twenty-shared/src/utils/url/isSafeUrl.ts`: true for a same-origin path (`/...`)
/// or an absolute URL whose protocol is `http:`, `https:`, `mailto:` or `tel:` - as decided by the WHATWG `URL`
/// parser, which this crate does not have. Implementations must answer exactly as that function does.
pub trait SafeUrl {
    fn is_safe_url(&self, url: &str) -> bool;
}

/// `isStorableRichTextUrl` (`is-storable-rich-text-url.ts`): a string, at most [`RICH_TEXT_URL_MAX_LENGTH`] UTF-16
/// code units long, and safe. The length check comes first, so an over-long string never reaches the trait.
pub fn is_storable_rich_text_url(url: Option<&Value>, urls: &dyn SafeUrl) -> bool {
    match url {
        Some(Value::String(text)) => {
            js_length(text) <= RICH_TEXT_URL_MAX_LENGTH && urls.is_safe_url(text)
        }
        _ => false,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// convertTextToTipTapNodes
// ---------------------------------------------------------------------------------------------------------------

/// `convertTextToTipTapNodes(text, marks)` (`convert-text-to-tiptap-nodes.ts`): split on `/\r\n?|\n/` (no other
/// line terminator: U+2028 stays in the text), a `hardBreak` before every line but the first, a text node for each
/// non-empty line, carrying `marks` when there are any.
pub fn convert_text_to_tiptap_nodes(text: &str, marks: &[Value]) -> Vec<Value> {
    let mut nodes = Vec::new();
    for (line_index, line) in split_lines(text).into_iter().enumerate() {
        if line_index > 0 {
            nodes.push(node_of_type(NODE_HARD_BREAK));
        }
        if !line.is_empty() {
            let mut node = Map::new();
            node.insert("type".to_string(), Value::String(NODE_TEXT.to_string()));
            node.insert("text".to_string(), Value::String(line.to_string()));
            if !marks.is_empty() {
                node.insert("marks".to_string(), Value::Array(marks.to_vec()));
            }
            nodes.push(Value::Object(node));
        }
    }
    nodes
}

/// `text.split(/\r\n?|\n/)`: the regex has no `.`/`\s`, so the Rust form is the same alternation, written as a
/// scanner (`\r\n` first, then a lone `\r`, then `\n`).
fn split_lines(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\r' => {
                lines.push(&text[start..index]);
                index += if bytes.get(index + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                start = index;
            }
            b'\n' => {
                lines.push(&text[start..index]);
                index += 1;
                start = index;
            }
            _ => index += 1,
        }
    }
    lines.push(&text[start..]);
    lines
}

/// `{ type }` as a JSON object.
pub fn node_of_type(node_type: &str) -> Value {
    let mut map = Map::new();
    map.insert("type".to_string(), Value::String(node_type.to_string()));
    Value::Object(map)
}

/// A mark `{ type }`.
pub fn mark_of_type(mark_type: &str) -> Value {
    node_of_type(mark_type)
}

// ---------------------------------------------------------------------------------------------------------------
// JS built-ins
// ---------------------------------------------------------------------------------------------------------------

/// `string.length`: UTF-16 code units.
pub fn js_length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The characters `String.prototype.trim` / `trimEnd` remove: ECMA-262 WhiteSpace (TAB, VT, FF, SPACE, NBSP,
/// ZWNBSP U+FEFF, and the Zs category: U+1680, U+2000-U+200A, U+202F, U+205F, U+3000) and LineTerminator (LF, CR,
/// U+2028, U+2029). Not U+0085 and not U+200B (both pinned by `js-string-trim.json`). Rust's `char::is_whitespace`
/// differs (it has U+0085 and lacks U+FEFF), hence the explicit list.
pub fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{9}' | '\u{a}' | '\u{b}' | '\u{c}' | '\u{d}' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

/// `String.prototype.trim` (golden: `eck/contract/js-golden/js-string-trim.json`).
pub fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_whitespace)
}

/// `String.prototype.trimEnd` (same character set as [`js_trim`]).
pub fn js_trim_end(text: &str) -> &str {
    text.trim_end_matches(is_js_whitespace)
}

/// `JSON.parse(text)`, `None` where it throws. A small ECMA-404 reader of its own rather than serde_json, for two
/// reasons: serde_json (built here without `float_roundtrip`) may round a decimal to a neighbouring double, and a
/// JS number must come out as the double JS reads (`str::parse::<f64>` is correctly rounded), stored as
/// [`js_number_value`] (so `512.0` reads back as `512`, `9007199254740993` as `9007199254740992`). A duplicate key
/// keeps its first position and its last value, as a JS object does. Declared differences (inputs JSON.parse
/// accepts and this reader rejects, because a `serde_json::Value` cannot hold the result): a lone surrogate escape
/// (`"\ud800"`), a number outside the double range (`1e999`, JS: Infinity), nesting deeper than 1000.
pub fn js_json_parse(text: &str) -> Option<Value> {
    let mut reader = JsonReader {
        bytes: text.as_bytes(),
        text,
        at: 0,
    };
    reader.skip_whitespace();
    let value = reader.value(0)?;
    reader.skip_whitespace();
    (reader.at == reader.bytes.len()).then_some(value)
}

struct JsonReader<'a> {
    bytes: &'a [u8],
    text: &'a str,
    at: usize,
}

impl<'a> JsonReader<'a> {
    fn skip_whitespace(&mut self) {
        while matches!(self.bytes.get(self.at), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    fn eat(&mut self, byte: u8) -> bool {
        if self.bytes.get(self.at) == Some(&byte) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    fn literal(&mut self, word: &str, value: Value) -> Option<Value> {
        if self.text[self.at..].starts_with(word) {
            self.at += word.len();
            Some(value)
        } else {
            None
        }
    }

    fn value(&mut self, depth: usize) -> Option<Value> {
        if depth > 1000 {
            return None;
        }
        match *self.bytes.get(self.at)? {
            b'{' => {
                self.at += 1;
                let mut map = Map::new();
                self.skip_whitespace();
                if self.eat(b'}') {
                    return Some(Value::Object(map));
                }
                loop {
                    self.skip_whitespace();
                    let key = self.string()?;
                    self.skip_whitespace();
                    if !self.eat(b':') {
                        return None;
                    }
                    self.skip_whitespace();
                    let item = self.value(depth + 1)?;
                    map.insert(key, item);
                    self.skip_whitespace();
                    if self.eat(b'}') {
                        return Some(Value::Object(map));
                    }
                    if !self.eat(b',') {
                        return None;
                    }
                }
            }
            b'[' => {
                self.at += 1;
                let mut items = Vec::new();
                self.skip_whitespace();
                if self.eat(b']') {
                    return Some(Value::Array(items));
                }
                loop {
                    self.skip_whitespace();
                    items.push(self.value(depth + 1)?);
                    self.skip_whitespace();
                    if self.eat(b']') {
                        return Some(Value::Array(items));
                    }
                    if !self.eat(b',') {
                        return None;
                    }
                }
            }
            b'"' => self.string().map(Value::String),
            b't' => self.literal("true", Value::Bool(true)),
            b'f' => self.literal("false", Value::Bool(false)),
            b'n' => self.literal("null", Value::Null),
            _ => self.number(),
        }
    }

    /// `-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?`
    fn number(&mut self) -> Option<Value> {
        let start = self.at;
        self.eat(b'-');
        let digits = |reader: &mut Self| {
            let from = reader.at;
            while matches!(reader.bytes.get(reader.at), Some(b'0'..=b'9')) {
                reader.at += 1;
            }
            reader.at - from
        };
        if self.eat(b'0') {
            // a leading zero stands alone
        } else if digits(self) == 0 {
            return None;
        }
        if self.eat(b'.') && digits(self) == 0 {
            return None;
        }
        if self.eat(b'e') || self.eat(b'E') {
            if !self.eat(b'+') {
                self.eat(b'-');
            }
            if digits(self) == 0 {
                return None;
            }
        }
        let number: f64 = self.text[start..self.at].parse().ok()?;
        number.is_finite().then(|| js_number_value(number))
    }

    fn hex4(&mut self) -> Option<u32> {
        let hex = self.text.get(self.at..self.at + 4)?;
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        self.at += 4;
        u32::from_str_radix(hex, 16).ok()
    }

    fn string(&mut self) -> Option<String> {
        if !self.eat(b'"') {
            return None;
        }
        let mut out = String::new();
        loop {
            let rest = &self.text[self.at..];
            let c = rest.chars().next()?;
            match c {
                '"' => {
                    self.at += 1;
                    return Some(out);
                }
                '\\' => {
                    self.at += 1;
                    let escape = *self.bytes.get(self.at)?;
                    self.at += 1;
                    match escape {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let unit = self.hex4()?;
                            if (0xd800..0xdc00).contains(&unit) {
                                // a high surrogate must be followed by an escaped low one (else: lone, declared)
                                if !self.text[self.at..].starts_with("\\u") {
                                    return None;
                                }
                                self.at += 2;
                                let low = self.hex4()?;
                                if !(0xdc00..0xe000).contains(&low) {
                                    return None;
                                }
                                out.push(char::from_u32(
                                    0x10000 + ((unit - 0xd800) << 10) + (low - 0xdc00),
                                )?);
                            } else {
                                out.push(char::from_u32(unit)?);
                            }
                        }
                        _ => return None,
                    }
                }
                c if (c as u32) < 0x20 => return None,
                c => {
                    out.push(c);
                    self.at += c.len_utf8();
                }
            }
        }
    }
}

/// `parseJson(rawJson)` of `packages/twenty-shared/src/utils/parseJson.ts` for a string argument: `null` for `''`,
/// else `JSON.parse('[' + rawJson + ']')[0]`, `null` when that throws. So `'[1],[2]'` gives `[1]`, `' '` gives
/// `undefined` (the array is empty). Returns `None` for both `null` and `undefined` (no caller tells them apart:
/// both fail `Array.isArray` and the schema's object check).
pub fn parse_json(raw_json: &str) -> Option<Value> {
    if raw_json.is_empty() {
        return None;
    }
    match js_json_parse(&format!("[{raw_json}]")) {
        Some(Value::Array(mut items)) if !items.is_empty() => match items.swap_remove(0) {
            Value::Null => None,
            first => Some(first),
        },
        _ => None,
    }
}

/// The JSON value serde_json reads from JS's text of the double `number` (`JSON.stringify` / `String(number)`):
/// an integer below 1e21 is written without exponent (serde_json reads it as an integer when it fits u64 / i64,
/// as a float otherwise); everything else carries a `.` or an exponent (a float). `-0` is written `0`.
/// Non-finite numbers do not occur (JSON.stringify writes `null`; returned as null).
pub fn js_number_value(number: f64) -> Value {
    if !number.is_finite() {
        return Value::Null;
    }
    let text = js_number_text(number);
    if !text.contains(['.', 'e']) {
        if let Ok(unsigned) = text.parse::<u64>() {
            return Value::from(unsigned);
        }
        if let Ok(signed) = text.parse::<i64>() {
            return Value::from(signed);
        }
    }
    Number::from_f64(number)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

/// Every number of `value` replaced by [`js_number_value`] of its double.
pub fn normalize_js_numbers(value: &Value) -> Value {
    match value {
        Value::Number(number) => js_number_value(number.as_f64().unwrap_or(f64::NAN)),
        Value::Array(items) => Value::Array(items.iter().map(normalize_js_numbers).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (key.clone(), normalize_js_numbers(item)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Split `{:e}` text into (digits without the point, decimal exponent).
fn scientific_parts(text: &str) -> (String, i64) {
    let (mantissa, exponent) = text.split_once('e').unwrap_or((text, "0"));
    (
        mantissa.chars().filter(|c| *c != '.').collect(),
        exponent.parse().unwrap_or(0),
    )
}

/// The digits `s` and exponent of Number::toString step 5 (ECMA-262): `k` as small as possible such that
/// `s x 10^(n-k)` is the double; among several such `s` the one closest to the double's exact value, the even one
/// on a tie. Rust's `{:e}` gives a shortest `s` but does not promise that choice (`2250374581199139.25` prints
/// `...9.3`, JS `...9.2`, row of `js-String-number.json`), so the neighbours `s - 1` and `s + 1` are tried against
/// the exact decimal expansion (`{:.800e}` is exact for every double).
fn shortest_digits(number: f64) -> (String, i64) {
    let (digits, exponent) = scientific_parts(&format!("{number:e}"));
    let k = digits.len();
    let Ok(base) = digits.parse::<u64>() else {
        return (digits, exponent);
    };
    let (exact, exact_exponent) = scientific_parts(&format!("{number:.800e}"));
    let mut best: Option<(String, String, u64)> = None; // (distance digits, candidate digits, candidate)
    for candidate in [base.saturating_sub(1), base, base + 1] {
        let text = candidate.to_string();
        if text.len() != k {
            continue;
        }
        let as_double: Option<f64> = format!("{}e{}", text, exponent + 1 - k as i64).parse().ok();
        if as_double != Some(number) {
            continue;
        }
        // candidate x 10^(exponent+1-k) and exact x 10^(exact_exponent-800), both as integers at scale
        // 10^(exact_exponent-800)
        let shift = (exponent + 1 - k as i64) - (exact_exponent - 800);
        if shift < 0 {
            continue;
        }
        let scaled = format!("{text}{}", "0".repeat(shift as usize));
        let distance = decimal_abs_difference(&scaled, &exact);
        let better = match &best {
            None => true,
            Some((best_distance, _, best_candidate)) => {
                match decimal_compare(&distance, best_distance) {
                    std::cmp::Ordering::Less => true,
                    std::cmp::Ordering::Equal => candidate % 2 == 0 && best_candidate % 2 == 1,
                    std::cmp::Ordering::Greater => false,
                }
            }
        };
        if better {
            best = Some((distance, text, candidate));
        }
    }
    match best {
        Some((_, text, _)) => (text, exponent),
        None => (digits, exponent),
    }
}

fn strip_leading_zeros(text: &str) -> &str {
    let stripped = text.trim_start_matches('0');
    if stripped.is_empty() {
        "0"
    } else {
        stripped
    }
}

fn decimal_compare(a: &str, b: &str) -> std::cmp::Ordering {
    let (a, b) = (strip_leading_zeros(a), strip_leading_zeros(b));
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// `|a - b|` of two non-negative decimal integers written as digit strings.
fn decimal_abs_difference(a: &str, b: &str) -> String {
    let (big, small) = if decimal_compare(a, b) == std::cmp::Ordering::Less {
        (strip_leading_zeros(b), strip_leading_zeros(a))
    } else {
        (strip_leading_zeros(a), strip_leading_zeros(b))
    };
    let big: Vec<u8> = big.bytes().rev().map(|d| d - b'0').collect();
    let small: Vec<u8> = small.bytes().rev().map(|d| d - b'0').collect();
    let mut out = Vec::with_capacity(big.len());
    let mut borrow = 0i16;
    for (index, digit) in big.iter().enumerate() {
        let mut value = *digit as i16 - borrow - *small.get(index).unwrap_or(&0) as i16;
        borrow = if value < 0 {
            value += 10;
            1
        } else {
            0
        };
        out.push(b'0' + value as u8);
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

/// `Number.prototype.toString()` of a finite double (ECMA-262 Number::toString, radix 10): the shortest digits
/// that round-trip (Rust's `{:e}` gives them), placed as JS places them: plain up to 21 integer digits, `0.000ddd`
/// down to 6 leading zeros, exponent form (`1e+21`, `1.5e-7`) beyond. Golden: `js-String-number.json`.
pub fn js_number_text(number: f64) -> String {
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
    let sign = if number < 0.0 { "-" } else { "" };
    let (digits, exponent) = shortest_digits(number.abs());
    let k = digits.len() as i64;
    let n = exponent + 1;
    let body = if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let exponent_sign = if n - 1 < 0 { "-" } else { "+" };
        let first = &digits[..1];
        let rest = &digits[1..];
        if rest.is_empty() {
            format!("{first}e{exponent_sign}{}", (n - 1).abs())
        } else {
            format!("{first}.{rest}e{exponent_sign}{}", (n - 1).abs())
        }
    };
    format!("{sign}{body}")
}

/// `JSON.stringify(value)` (no spacing, key order as stored): numbers in JS form ([`js_number_text`]), strings
/// escaped as serde_json escapes them, which for valid Unicode is JSON.stringify's set (`"`, `\`, `\b \f \n \r
/// \t`, other C0 controls as `\u00xx`; U+2028 / U+2029 and DEL left raw) - pinned by the golden rows of Q-042
/// whose expected strings were written by JSON.stringify.
pub fn js_json_stringify(value: &Value) -> String {
    let mut out = String::new();
    write_json(value, &mut out);
    out
}

fn write_json(value: &Value, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(boolean) => out.push_str(if *boolean { "true" } else { "false" }),
        Value::Number(number) => match (number.as_u64(), number.as_i64()) {
            (Some(unsigned), _) => out.push_str(&unsigned.to_string()),
            (None, Some(signed)) => out.push_str(&signed.to_string()),
            _ => out.push_str(&js_number_text(number.as_f64().unwrap_or(f64::NAN))),
        },
        Value::String(text) => {
            out.push_str(&serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string()))
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_json(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            for (index, (key, item)) in map.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap_or_else(|_| "\"\"".to_string()));
                out.push(':');
                write_json(item, out);
            }
            out.push('}');
        }
    }
}

/// `typeof value === 'number' && !Number.isNaN(value)` - `isNumber` of `@sniptt/guards` 0.2.0
/// (`node_modules/@sniptt/guards/build/guards/primitives.js` line 13); JSON has no NaN.
pub fn as_js_number(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64)
}

/// `isNonEmptyString` of `@sniptt/guards` (`convenience.js`: `isString(term) && term.length > 0`).
pub fn as_non_empty_string(value: Option<&Value>) -> Option<&str> {
    match value {
        Some(Value::String(text)) if !text.is_empty() => Some(text),
        _ => None,
    }
}

/// Test-only oracles built from golden rows.
#[cfg(test)]
pub mod oracle {
    use super::SafeUrl;
    use serde_json::Value;
    use std::collections::HashMap;

    /// The `rows` of a golden file, read with [`super::js_json_parse`] (exact doubles, as JS reads them) instead of
    /// serde_json (which may round a decimal to a neighbouring double).
    pub fn rows(text: &str) -> Vec<Value> {
        match super::js_json_parse(text) {
            Some(Value::Object(mut doc)) => match doc.remove("rows") {
                Some(Value::Array(rows)) => rows,
                _ => panic!("golden file without rows"),
            },
            _ => panic!("golden file is not JSON"),
        }
    }

    /// The answers of the real `isSafeUrl`, as recorded in the `safeUrl` pairs of golden rows. Panics on a URL the
    /// recording does not hold: the port asked something upstream never asked.
    #[derive(Default)]
    pub struct RecordedSafeUrl {
        answers: HashMap<String, bool>,
    }

    impl RecordedSafeUrl {
        pub fn add_pairs(&mut self, pairs: Option<&Value>) {
            for pair in pairs.and_then(Value::as_array).into_iter().flatten() {
                let url = pair[0].as_str().expect("url").to_string();
                let safe = pair[1].as_bool().expect("bool");
                self.answers.insert(url, safe);
            }
        }

        pub fn from_rows<'a>(rows: impl IntoIterator<Item = &'a Value>) -> Self {
            let mut oracle = RecordedSafeUrl::default();
            for row in rows {
                oracle.add_pairs(row.get("safeUrl"));
            }
            oracle
        }
    }

    impl SafeUrl for RecordedSafeUrl {
        fn is_safe_url(&self, url: &str) -> bool {
            *self
                .answers
                .get(url)
                .unwrap_or_else(|| panic!("isSafeUrl({url:?}) was not recorded by the golden rows"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tail_support::golden;

    #[test]
    fn golden_js_string_trim() {
        let rows = golden::rows(include_str!(
            "../../../contract/js-golden/js-string-trim.json"
        ));
        let mut replayed = 0;
        for row in &rows {
            let input = row["input"].as_str().expect("string input");
            assert_eq!(
                js_trim(input),
                row["output"].as_str().unwrap(),
                "trim {input:?}"
            );
            replayed += 1;
        }
        assert_eq!(replayed, 211);
    }

    #[test]
    fn golden_js_string_number() {
        let rows = super::oracle::rows(include_str!(
            "../../../contract/js-golden/js-String-number.json"
        ));
        let mut replayed = 0;
        for row in &rows {
            let number = golden::number(&row["input"]);
            assert_eq!(
                js_number_text(number),
                row["output"].as_str().unwrap(),
                "String({number})"
            );
            replayed += 1;
        }
        assert_eq!(replayed, 528);
    }

    #[test]
    fn trim_end_keeps_leading_whitespace() {
        assert_eq!(js_trim_end(" a \u{feff}\u{2028}"), " a");
        assert_eq!(js_trim_end("a\u{85}"), "a\u{85}");
        assert_eq!(js_trim_end(""), "");
    }

    #[test]
    fn parse_json_takes_the_first_value_of_a_list() {
        assert_eq!(parse_json(""), None);
        assert_eq!(parse_json(" "), None);
        assert_eq!(parse_json("null"), None);
        assert_eq!(parse_json("not json"), None);
        assert_eq!(parse_json("[1],[2]"), Some(serde_json::json!([1])));
        assert_eq!(parse_json("1.0"), Some(serde_json::json!(1)));
        assert_eq!(parse_json("]"), None);
    }

    #[test]
    fn split_lines_matches_the_upstream_regex() {
        assert_eq!(split_lines(""), vec![""]);
        assert_eq!(split_lines("a\r\nb\rc\nd"), vec!["a", "b", "c", "d"]);
        assert_eq!(split_lines("\r"), vec!["", ""]);
        assert_eq!(split_lines("a\u{2028}b"), vec!["a\u{2028}b"]);
        assert_eq!(split_lines("\n\r\n"), vec!["", "", ""]);
    }

    #[test]
    fn js_numbers_read_back_as_serde_reads_js_text() {
        assert_eq!(js_number_value(-0.0), serde_json::json!(0));
        assert_eq!(js_number_value(2.0), serde_json::json!(2));
        assert_eq!(js_number_value(-4.0), serde_json::json!(-4));
        assert_eq!(
            js_number_value(1e21),
            serde_json::from_str::<Value>("1e+21").unwrap()
        );
        assert_eq!(
            js_number_value(1e20),
            serde_json::from_str::<Value>("100000000000000000000").unwrap()
        );
        assert_eq!(
            js_json_stringify(&serde_json::json!({"a": [1.5, 1e21, "x\u{1}"]})),
            "{\"a\":[1.5,1e+21,\"x\\u0001\"]}"
        );
    }
}
