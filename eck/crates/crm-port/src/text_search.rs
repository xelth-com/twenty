//! `to_tsvector('simple', ...)` of Postgres 16 and what Twenty builds its `searchVector` column from
//! (`engine/workspace-manager/utils/get-ts-vector-column-expression.util.ts`). The store holds no such column; its text is computed
//! from the record when it is asked for. The parser is a port of `src/backend/tsearch/wparser_def.c`, its tables are generated.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::text_search_states::{items, State};
use crate::text_search_tables::{ALPHA, LOWER, SPACE, SPECIAL, UNACCENT};

#[derive(Debug, Clone, Copy)]
pub(crate) enum Test {
    Always,
    Eof,
    Is(u8),
    Alnum,
    NotAlnum,
    Alpha,
    AsciiLetter,
    Digit,
    HexDigit,
    Space,
    Special,
    UrlChar,
    Ignore,
    StopHost,
    Host,
    UrlPath,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Special {
    None,
    FullUrl,
    Hyphen,
    Tags,
    VerVersion,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Item {
    pub test: Test,
    pub flags: u8,
    pub to: State,
    pub kind: u8,
    pub special: Special,
}

const BINGO: u8 = 1;
const POP: u8 = 2;
const PUSH: u8 = 4;
const RERUN: u8 = 8;
const CLEAR: u8 = 16;
const MERGE: u8 = 32;
const CLEAR_ALL: u8 = 64;

const HOST: u8 = 6;
const URL_PATH: u8 = 18;
/// The token kinds the `simple` configuration has no dictionary for: blanks, tags, protocol heads, entities.
const UNMAPPED: [u8; 4] = [12, 13, 14, 23];

/// `MAXSTRLEN`, `MAXENTRYPOS`, `MAXNUMPOS` of `ts_type.h`.
const MAX_LEXEME_BYTES: usize = 2048;
const MAX_POSITION: usize = 16384;
const MAX_POSITIONS: usize = 256;

/// A host inside a host starts another parser; Postgres stops at its stack depth, we stop here and say so.
const MAX_NESTING: usize = 100;

fn in_ranges(table: &[(u32, u32)], c: char) -> bool {
    let c = c as u32;
    table
        .binary_search_by(|&(first, last)| {
            if last < c {
                std::cmp::Ordering::Less
            } else if first > c {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

fn is_alpha(c: char) -> bool {
    c.is_ascii_alphabetic() || (!c.is_ascii() && in_ranges(&ALPHA, c))
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t'..='\r') || (!c.is_ascii() && in_ranges(&SPACE, c))
}

fn lower(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let n = c as u32;
    let at = LOWER.partition_point(|&(first, ..)| first <= n);
    LOWER[..at]
        .last()
        .filter(|&&(first, last, _, step)| n <= last && (n - first).is_multiple_of(step))
        .and_then(|&(_, _, add, _)| char::from_u32(n.wrapping_add_signed(add)))
        .unwrap_or(c)
}

/// `unaccent(text)` with the rules the extension comes with.
pub fn unaccent(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match UNACCENT.binary_search_by_key(&c, |&(from, _)| from) {
            Ok(at) => out.push_str(UNACCENT[at].1),
            Err(_) => out.push(c),
        }
    }
    out
}

#[derive(Debug, Clone, Copy)]
struct Position {
    at: usize,
    at_end: bool,
    token: usize,
    state: State,
    /// The row a position was pushed at, in the table of the state it had then: after a pop the search goes on below it.
    resume: Option<(State, usize)>,
}

struct Parser<'a> {
    text: &'a [char],
    stack: Vec<Position>,
    ignore: bool,
    want_host: bool,
    nesting: usize,
    start: usize,
    token: usize,
    kind: u8,
}

/// More nested than this port follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooNested;

impl<'a> Parser<'a> {
    fn new(text: &'a [char], state: State, want_host: bool, nesting: usize) -> Self {
        let first = Position {
            at: 0,
            at_end: false,
            token: 0,
            state,
            resume: None,
        };
        Parser {
            text,
            stack: vec![first],
            ignore: false,
            want_host,
            nesting,
            start: 0,
            token: 0,
            kind: 0,
        }
    }

    fn top(&mut self) -> &mut Position {
        self.stack.last_mut().expect("the parser has a position")
    }

    fn holds(&mut self, test: Test) -> Result<bool, TooNested> {
        let here = *self.top();
        let c = (!here.at_end)
            .then(|| self.text.get(here.at).copied())
            .flatten();
        let is = |f: fn(char) -> bool| c.is_some_and(f);
        Ok(match test {
            Test::Always => true,
            Test::Eof => c.is_none(),
            Test::Is(b) => c == Some(b as char),
            Test::Alnum => is(|c| is_alpha(c) || c.is_ascii_digit()),
            Test::NotAlnum => !is(|c| is_alpha(c) || c.is_ascii_digit()),
            Test::Alpha => is(is_alpha),
            Test::AsciiLetter => is(|c| c.is_ascii_alphabetic()),
            Test::Digit => is(|c| c.is_ascii_digit()),
            Test::HexDigit => is(|c| c.is_ascii_hexdigit()),
            Test::Space => is(is_space),
            // The end of the text counts as a character without width.
            Test::Special => c.is_none_or(|c| !c.is_ascii() && in_ranges(&SPECIAL, c)),
            Test::UrlChar => is(|c| {
                c.is_ascii_graphic()
                    && !matches!(c, '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}')
            }),
            Test::Ignore => self.ignore,
            Test::StopHost => std::mem::take(&mut self.want_host),
            Test::Host => self.nested(State::Base, true, HOST)?,
            Test::UrlPath => self.nested(State::InURLPathFirst, false, URL_PATH)?,
        })
    }

    /// `p_ishost`, `p_isURLPath`: another parser from here on; what it finds joins the token.
    fn nested(&mut self, state: State, want_host: bool, kind: u8) -> Result<bool, TooNested> {
        if self.nesting >= MAX_NESTING {
            return Err(TooNested);
        }
        let at = self.top().at;
        let text = self.text;
        let mut inner = Parser::new(&text[at..], state, want_host, self.nesting + 1);
        if state != State::Base {
            let first = inner.stack[0];
            inner.stack.insert(
                0,
                Position {
                    state: State::Base,
                    ..first
                },
            );
        }
        if !inner.next()? || inner.kind != kind {
            return Ok(false);
        }
        let (token, at_end) = (inner.token, inner.top().at_end);
        let top = self.top();
        top.at += token;
        top.token += token;
        top.at_end = at_end;
        Ok(true)
    }

    fn special(&mut self, special: Special) {
        let start = self.start;
        let text = self.text;
        let top = self.top();
        match special {
            Special::None => {}
            Special::FullUrl => {
                top.at -= top.token;
                self.want_host = true;
            }
            Special::Hyphen => top.at -= top.token,
            Special::VerVersion => {
                top.at -= top.token;
                top.token = 0;
            }
            Special::Tags => {
                let tag: String = text[start..(start + top.token).min(text.len())]
                    .iter()
                    .collect::<String>()
                    .to_ascii_lowercase();
                match tag.as_str() {
                    "</script" | "</style" => self.ignore = false,
                    "<script" | "<style" => self.ignore = true,
                    _ => {}
                }
            }
        }
    }

    /// `TParserGet`: the next token, of `self.kind` and `self.token` characters from `self.start`.
    fn next(&mut self) -> Result<bool, TooNested> {
        let end = self.text.len();
        if self.top().at >= end {
            return Ok(false);
        }
        self.start = self.top().at;
        self.top().resume = None;
        let mut found = false;
        while self.top().at <= end {
            let top = self.top();
            top.at_end = top.at == end;
            let (table, mut at) = top
                .resume
                .take()
                .map_or((top.state, 0), |(s, at)| (s, at + 1));
            let rows = items(table);
            while !self.holds(rows[at].test)? {
                at += 1;
            }
            let item = rows[at];
            self.special(item.special);
            found = item.flags & BINGO != 0;
            if found {
                self.token = self.top().token;
                self.top().token = 0;
                self.kind = item.kind;
            }
            if item.flags & POP != 0 {
                self.stack.pop();
            } else if item.flags & PUSH != 0 {
                self.top().resume = Some((table, at));
                let copy = Position {
                    resume: None,
                    ..*self.top()
                };
                self.stack.push(copy);
            } else if item.flags & CLEAR != 0 {
                self.stack.remove(self.stack.len() - 2);
            } else if item.flags & CLEAR_ALL != 0 {
                self.stack.drain(..self.stack.len() - 1);
            } else if item.flags & MERGE != 0 {
                let merged = self.stack.pop().expect("a pushed position");
                let top = self.top();
                (top.at, top.at_end, top.token) = (merged.at, merged.at_end, merged.token);
            }
            if item.to != State::Null {
                self.top().state = item.to;
            }
            if found || (self.top().at >= end && item.flags & RERUN == 0) {
                break;
            }
            if item.flags & (RERUN | POP) != 0 {
                continue;
            }
            let top = self.top();
            if !top.at_end {
                top.at += 1;
                top.token += 1;
            }
        }
        Ok(found)
    }
}

/// `to_tsvector('simple', text)::text`.
pub fn to_tsvector_simple(text: &str) -> Result<String, TooNested> {
    let text: Vec<char> = text.chars().collect();
    let mut parser = Parser::new(&text, State::Base, false, 0);
    let mut words: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut position = 0usize;
    while parser.next()? {
        if UNMAPPED.contains(&parser.kind) {
            continue;
        }
        let token = &text[parser.start..(parser.start + parser.token).min(text.len())];
        if token.iter().map(|c| c.len_utf8()).sum::<usize>() >= MAX_LEXEME_BYTES {
            continue;
        }
        position += 1;
        let at = position.min(MAX_POSITION - 1);
        let seen = words
            .entry(token.iter().copied().map(lower).collect())
            .or_default();
        if seen.last() != Some(&at) && seen.len() < MAX_POSITIONS - 1 {
            seen.push(at);
        }
    }
    let shown: Vec<String> = words
        .iter()
        .map(|(word, positions)| {
            let positions: Vec<String> = positions.iter().map(usize::to_string).collect();
            let word = word.replace('\\', "\\\\").replace('\'', "''");
            format!("'{word}':{}", positions.join(","))
        })
        .collect();
    Ok(shown.join(" "))
}

/// `jsonb::text`: the keys by length and then by bytes, a space after `,` and `:`.
fn jsonb_text(value: &Value, out: &mut String) {
    match value {
        Value::Array(list) => {
            out.push('[');
            for (i, item) in list.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                jsonb_text(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
            out.push('{');
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&Value::String(key.clone()).to_string());
                out.push_str(": ");
                jsonb_text(&map[key], out);
            }
            out.push('}');
        }
        other => out.push_str(&other.to_string()),
    }
}

/// `regexp_replace(text, '"(a|b)"\s*:\s*', '', 'g')`.
fn without_keys(text: &str, keys: &[&str]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    'scan: while let Some(at) = rest.find('"') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        for key in keys {
            let after = rest[1..]
                .strip_prefix(key)
                .and_then(|r| r.strip_prefix('"'))
                .and_then(|r| r.trim_start_matches(is_space).strip_prefix(':'));
            if let Some(after) = after {
                rest = after.trim_start_matches(is_space);
                continue 'scan;
            }
        }
        out.push('"');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

fn blanked(text: &str, characters: &str) -> String {
    text.chars()
        .map(|c| if characters.contains(c) { ' ' } else { c })
        .collect()
}

/// A field the search vector of an object is built from: its name and its metadata type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchField {
    pub name: String,
    pub kind: String,
}

/// Why a search vector could not be computed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SearchVectorError {
    /// A type whose expression this port does not have.
    FieldType(String),
    TooNested,
}

/// The parts of a composite type its base expressions take, in the order of the type's definition (`isSearchableSubfield`).
fn searchable_parts(kind: &str) -> Option<&'static [&'static str]> {
    Some(match kind {
        "FULL_NAME" => &["firstName", "lastName"],
        "EMAILS" => &["primaryEmail"],
        "PHONES" => &["primaryPhoneNumber", "primaryPhoneCallingCode"],
        "LINKS" => &["primaryLinkLabel", "primaryLinkUrl"],
        "RICH_TEXT" => &["markdown"],
        "ADDRESS" => &[
            "addressStreet1",
            "addressStreet2",
            "addressCity",
            "addressPostcode",
            "addressState",
            "addressCountry",
        ],
        _ => return None,
    })
}

fn text_of(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str)
}

fn json_text_of(value: Option<&Value>) -> Option<String> {
    let value = value.filter(|v| !v.is_null())?;
    let mut out = String::new();
    jsonb_text(value, &mut out);
    Some(out)
}

/// The text the vector is made of: one expression after the other with a space between, or nothing for an object without search fields.
pub fn search_vector_source(
    fields: &[SearchField],
    record: &serde_json::Map<String, Value>,
) -> Result<Option<String>, SearchVectorError> {
    let mut parts: Vec<String> = Vec::new();
    for field in fields {
        let value = record.get(&field.name);
        let part = |name: &str| value.and_then(|v| v.get(name));
        match field.kind.as_str() {
            "TEXT" | "UUID" => parts.push(match field.kind.as_str() {
                "UUID" => text_of(value).unwrap_or_default().to_string(),
                _ => unaccent(text_of(value).unwrap_or_default()),
            }),
            kind => {
                let names = searchable_parts(kind)
                    .ok_or_else(|| SearchVectorError::FieldType(kind.to_string()))?;
                for name in names {
                    let text = text_of(part(name)).unwrap_or_default();
                    match kind {
                        "PHONES" => parts.push(text.to_string()),
                        "EMAILS" => {
                            parts.push(unaccent(text));
                            parts.push(unaccent(text.split('@').nth(1).unwrap_or_default()));
                        }
                        _ => parts.push(unaccent(text)),
                    }
                }
                match kind {
                    "PHONES" => {
                        let number = text_of(part("primaryPhoneNumber"));
                        let code = text_of(part("primaryPhoneCallingCode"));
                        let both = code.zip(number);
                        parts.push(both.map(|(c, n)| format!("{c}{n}")).unwrap_or_default());
                        parts.push(
                            both.map(|(c, n)| format!("{}{n}", c.replace('+', "")))
                                .unwrap_or_default(),
                        );
                        parts.push(number.map(|n| format!("0{n}")).unwrap_or_default());
                        let more = json_text_of(part("additionalPhones")).unwrap_or_default();
                        let more = without_keys(&more, &["number", "countryCode", "callingCode"]);
                        parts.push(blanked(&more, "[]{}\",:"));
                    }
                    "LINKS" => {
                        let more = json_text_of(part("secondaryLinks")).unwrap_or_default();
                        let more = without_keys(&more, &["label", "url"]);
                        parts.push(unaccent(&blanked(&more, "[]{}\",:")));
                    }
                    "EMAILS" => {
                        let more = json_text_of(part("additionalEmails")).unwrap_or_default();
                        parts.push(unaccent(&blanked(&more, "[]\",")));
                        parts.push(unaccent(&blanked(&more, "[]\",@")));
                    }
                    _ => {}
                }
            }
        }
    }
    Ok((!fields.is_empty()).then(|| parts.join(" ")))
}

/// The value of an object's `searchVector` for a record, from its search fields in the order of their positions.
pub fn search_vector(
    fields: &[SearchField],
    record: &serde_json::Map<String, Value>,
) -> Result<Option<String>, SearchVectorError> {
    search_vector_source(fields, record)?
        .map(|text| to_tsvector_simple(&text).map_err(|_| SearchVectorError::TooNested))
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn vector(text: &str) -> String {
        to_tsvector_simple(text).unwrap()
    }

    // The answers of `select to_tsvector('simple', ...)` on postgres:16. A larger file of text-search-golden.sh is read when
    // `ECK_TEXT_SEARCH_GOLDEN` names it.
    #[test]
    fn the_recorded_vectors_of_postgres() {
        let larger = std::env::var("ECK_TEXT_SEARCH_GOLDEN")
            .ok()
            .map(|path| std::fs::read_to_string(path).unwrap());
        let rows = larger
            .as_deref()
            .unwrap_or(include_str!("../data/text-search.jsonl"));
        let mut wrong = Vec::new();
        let mut count = 0;
        for line in rows.lines() {
            let row: Value = serde_json::from_str(line).unwrap();
            let text = row["text"].as_str().unwrap();
            count += 1;
            if vector(text) != row["vector"] {
                wrong.push(format!("{text:?}: {} not {}", vector(text), row["vector"]));
            }
            if unaccent(text) != row["unaccent"] {
                wrong.push(format!(
                    "{text:?}: {} not {}",
                    unaccent(text),
                    row["unaccent"]
                ));
            }
        }
        assert!(count > 100, "{count} rows");
        println!("{count} rows");
        assert!(
            wrong.is_empty(),
            "{} wrong\n{}",
            wrong.len(),
            wrong.join("\n")
        );
    }

    #[test]
    fn a_text_without_words_is_an_empty_vector() {
        assert_eq!(vector(""), "");
        assert_eq!(vector(" ,;"), "");
    }

    #[test]
    fn no_search_fields_is_no_vector() {
        assert_eq!(search_vector(&[], &serde_json::Map::new()), Ok(None));
    }

    #[test]
    fn a_type_without_an_expression_is_named() {
        let fields = [SearchField {
            name: "stage".into(),
            kind: "SELECT".into(),
        }];
        assert_eq!(
            search_vector(&fields, &serde_json::Map::new()),
            Err(SearchVectorError::FieldType("SELECT".into()))
        );
    }

    #[test]
    fn the_keys_of_the_links_are_taken_out_in_jsonb_order() {
        let links = json!([{"label": "Site", "url": "a.com"}]);
        let mut text = String::new();
        jsonb_text(&links, &mut text);
        assert_eq!(text, r#"[{"url": "a.com", "label": "Site"}]"#);
        assert_eq!(
            without_keys(&text, &["label", "url"]),
            r#"[{"a.com", "Site"}]"#
        );
    }
}
