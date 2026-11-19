//! Q-021 `validate_date_fields`: the DATE / DATE_TIME write-input validators, the
//! filter-side DATE_TIME check, and the two libraries under them.
//!
//! Ports:
//! - `packages/twenty-server/src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-date-field-or-throw.util.ts`
//!   -> [`validate_date_field_or_throw`]
//! - `.../data-arg-processor/validator-utils/validate-date-time-field-or-throw.util.ts`
//!   -> [`validate_date_time_field_or_throw`]
//! - `.../filter-arg-processor/validator-utils/validate-date-time-field-or-throw.util.ts`
//!   -> [`validate_date_time_field_for_filter_or_throw`] (same exported name upstream, different file)
//! - `packages/twenty-shared/src/utils/date/dateInputFormats.ts` -> [`NON_ISO_DATE_FORMATS`],
//!   [`ACCEPTED_DATE_FORMATS`], [`ACCEPTED_DATE_TIME_FORMATS`]
//! - `packages/twenty-shared/src/utils/date/parseToInstantOrThrow.ts` -> [`parse_to_instant_or_throw`]
//!   (with `turnJSDateToPlainDate.ts`, which is a plain local-date read)
//!
//! # The libraries are NOT behind a trait
//!
//! Upstream calls `date-fns` `parse(value, format, new Date())` and `temporal-polyfill`
//! (`Temporal.Instant.from`, `Temporal.PlainDateTime.from(..).toZonedDateTime('UTC').toInstant()`,
//! `Instant.toString`). Both are fully pinned here by golden rows run from the real libraries at the
//! versions the repo pins (date-fns 4.4.0, temporal-polyfill 0.3.0), so the behaviour is ported
//! natively instead of faked behind a trait:
//!
//! - [`date_fns_parse`] is a port of date-fns 4.4.0 `parse.js` restricted to the token letters
//!   `y M d H m s S X x` (every format of `dateInputFormats.ts` uses only these; any other token
//!   makes the function return `None` = "not supported", never a guess). Sources read:
//!   `parse.js`, `parse/_lib/{Parser,Setter,utils,constants}.js`, `parse/_lib/parsers/{Year,Month,Date,
//!   Hour0to23,Minute,Second,FractionOfSecond,ISOTimezone,ISOTimezoneWithZ}Parser.js`,
//!   `locale/en-US/_lib/match.js`, `locale/_lib/buildMatchFn.js`. Replayed: `date-fns-parse-formats.json`.
//! - [`temporal_instant_from`] / [`temporal_plain_date_time_to_instant`] port the string parser of
//!   temporal-polyfill 0.3.0 (`chunks/internal.cjs`: `dateTimeRegExp`, `parseDateTimeLike`,
//!   `organizeAnnotationParts`, `parseInstant`, `parsePlainDateTime`, `finalizeDateTime`,
//!   `checkIsoDateTimeFields`, `checkEpochNanoInBounds`, `resolveCalendarId`, `formatSubsecNano`). Replayed:
//!   `temporal-iso-parse.json`.
//!
//! # Input classes NOT covered by golden data (declared)
//!
//! - Time-zone and calendar annotations: a time-zone annotation (`[Europe/Paris]`) is never resolved by
//!   either `Instant.from` or `PlainDateTime.from` in this polyfill (only an offset-shaped one is
//!   inspected), so no zone database is needed. A calendar annotation (`[u-ca=..]`) is resolved through
//!   `Intl`: [`calendar_id_accepted`] holds the set measured on Node v24.13.0 (ICU) plus the rule the
//!   polyfill applies to ids ICU does not know (they fall back to `gregory`, so any syntactically valid
//!   `gregory-*` id is accepted). A calendar id of a different Node/ICU generation can differ.
//! - `date-fns` `parse` of a date that lies in a local-time gap or uses a zone with LMT oddities: only
//!   validity (not the value) is used here and the golden data was re-produced under three zones with
//!   identical output (TZ=Europe/Berlin, UTC, America/Sao_Paulo).
//! - Astral characters directly before a stray `Z` of an `X` / `x` token: date-fns slices one UTF-16
//!   unit, Rust one char; the string is rejected as left-over either way.
//!
//! JSON cannot hold a `Date`: [`DateValue::Date`] carries one as epoch milliseconds (`None` = Invalid
//! Date), which makes the two spec cases "should return the value when it is a Date object" /
//! "should normalize a Date object to its instant" portable.

use crate::js::{js_is_whitespace, JsValue};
use crate::port_errors::{CommonQueryRunnerException, CommonQueryRunnerExceptionCode};
use serde_json::Value;

// ---------------------------------------------------------------------------------------------
// dateInputFormats.ts
// ---------------------------------------------------------------------------------------------

/// `NON_ISO_DATE_FORMATS` (`packages/twenty-shared/src/utils/date/dateInputFormats.ts`).
pub const NON_ISO_DATE_FORMATS: &[&str] = &[
    "yyyy.MM.dd",
    "yyyy/MM/dd",
    "MM-dd-yyyy",
    "MM/dd/yyyy",
    "MM.dd.yyyy",
    "MMMM d, yyyy",
    "MMM d, yyyy",
    "d MMMM yyyy",
    "d MMM yyyy",
    "dd-MMM-yyyy",
    "yyyy-MMM-dd",
];

/// `ACCEPTED_DATE_FORMATS` (same file).
pub const ACCEPTED_DATE_FORMATS: &[&str] = &[
    "yyyy-MM-dd",
    "yyyyMMdd",
    "yyyy.MM.dd",
    "yyyy/MM/dd",
    "MM-dd-yyyy",
    "MM/dd/yyyy",
    "MM.dd.yyyy",
    "MMMM d, yyyy",
    "MMM d, yyyy",
    "d MMMM yyyy",
    "d MMM yyyy",
    "dd-MMM-yyyy",
    "yyyy-MMM-dd",
    "yyyy-MM-dd'T'HH:mm:ss.SSSX",
    "yyyy-MM-dd'T'HH:mm:ssX",
    "yyyy-MM-dd'T'HH:mm:ss.SSS",
    "yyyy-MM-dd'T'HH:mm:ss",
    "yyyy-MM-dd HH:mm:ss",
    "yyyy-MM-dd HH:mm:ss.SSS",
];

/// `ACCEPTED_DATE_TIME_FORMATS` (same file).
pub const ACCEPTED_DATE_TIME_FORMATS: &[&str] = &[
    "yyyy-MM-dd'T'HH:mm:ss.SSSX",
    "yyyy-MM-dd'T'HH:mm:ssX",
    "yyyy-MM-dd'T'HH:mm:ss.SSSxxx",
    "yyyy-MM-dd'T'HH:mm:ssxxx",
    "yyyy-MM-dd'T'HH:mm:ss.SSS",
    "yyyy-MM-dd'T'HH:mm:ss",
    "yyyy-MM-dd HH:mm:ss.SSS",
    "yyyy-MM-dd HH:mm:ss",
    "yyyy-MM-dd HH:mm",
    "yyyy-MM-dd",
    "yyyyMMdd",
    "MM-dd-yyyy",
    "MM/dd/yyyy",
    "MM.dd.yyyy",
    "yyyy.MM.dd",
    "yyyy/MM/dd",
    "MMMM d, yyyy",
    "MMM d, yyyy",
    "d MMMM yyyy",
    "d MMM yyyy",
    "dd-MMM-yyyy",
    "yyyy-MMM-dd",
];

// ---------------------------------------------------------------------------------------------
// date-fns 4.4.0 `parse` (restricted to the tokens y M d H m s S X x)
// ---------------------------------------------------------------------------------------------

/// The fields date-fns' setters put into the parsed local date (date tokens only matter here).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedDate {
    /// `getFullYear()` (set by `yyyy`: the digits as written, 1 or more).
    pub year: i64,
    /// `getMonth()`, 0 to 11.
    pub month0: u32,
    /// `getDate()`.
    pub day: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum FormatToken {
    /// A run of one letter, `(\w)\1*`.
    Letters(char, usize),
    /// Text that must be at the start of the rest (an escaped string or a single character).
    Literal(String),
    /// `[yYQqMLwIdDecihHKkms]o`: an ordinal token (not supported here).
    Ordinal,
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// `formatStr.match(formattingTokensRegExp)` of date-fns `parse.js`:
/// `/[yYQqMLwIdDecihHKkms]o|(\w)\1*|''|'(''|[^'])+('|$)|./g`. A character that no alternative takes
/// (a line feed: `.` does not match it) is dropped like `String.prototype.match` drops it.
fn tokenize_format(format: &str) -> Vec<FormatToken> {
    let chars: Vec<char> = format.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if "yYQqMLwIdDecihHKkms".contains(c) && chars.get(i + 1) == Some(&'o') {
            tokens.push(FormatToken::Ordinal);
            i += 2;
        } else if is_word_char(c) {
            let mut n = 1;
            while chars.get(i + n) == Some(&c) {
                n += 1;
            }
            tokens.push(FormatToken::Letters(c, n));
            i += n;
        } else if c == '\'' && chars.get(i + 1) == Some(&'\'') {
            tokens.push(FormatToken::Literal("'".to_string()));
            i += 2;
        } else if c == '\'' {
            // '(''|[^'])+('|$)
            let mut j = i + 1;
            let mut items = 0;
            let mut inner = String::new();
            loop {
                if chars.get(j) == Some(&'\'') && chars.get(j + 1) == Some(&'\'') {
                    inner.push('\'');
                    j += 2;
                    items += 1;
                } else if matches!(chars.get(j), Some(&x) if x != '\'') {
                    inner.push(chars[j]);
                    j += 1;
                    items += 1;
                } else {
                    break;
                }
            }
            if items >= 1 && (chars.get(j) == Some(&'\'') || j >= chars.len()) {
                // cleanEscapedString: the inside, '' read as one quote
                tokens.push(FormatToken::Literal(inner));
                i = if chars.get(j) == Some(&'\'') {
                    j + 1
                } else {
                    j
                };
            } else {
                tokens.push(FormatToken::Literal("'".to_string()));
                i += 1;
            }
        } else if c == '\n' || c == '\r' || c == '\u{2028}' || c == '\u{2029}' {
            i += 1; // `.` does not match a line terminator: match() skips it
        } else {
            tokens.push(FormatToken::Literal(c.to_string()));
            i += 1;
        }
    }
    tokens
}

/// `parseNumericPattern` result: the digits' value and the rest.
type Parsed<'a, T> = Option<(T, &'a str)>;

fn leading_ascii_digits(text: &str, max: usize) -> usize {
    text.bytes()
        .take(max)
        .take_while(|b| b.is_ascii_digit())
        .count()
}

fn int_of(digits: &str) -> i64 {
    digits.parse::<i64>().unwrap_or(0)
}

/// `parseNDigits(n, s)`: `^\d{1,n}` (ASCII digits).
fn parse_n_digits(n: usize, text: &str) -> Parsed<'_, i64> {
    let len = leading_ascii_digits(text, n);
    (len > 0).then(|| (int_of(&text[..len]), &text[len..]))
}

/// `/^(1[0-2]|0?\d)/`
#[allow(clippy::if_same_then_else)] // one branch per regex alternative, kept apart to read like the pattern
fn parse_month_pattern(text: &str) -> Parsed<'_, i64> {
    let b = text.as_bytes();
    let len = if b.first() == Some(&b'1') && matches!(b.get(1), Some(b'0'..=b'2')) {
        2
    } else if b.first() == Some(&b'0') && b.get(1).is_some_and(u8::is_ascii_digit) {
        2
    } else if b.first().is_some_and(u8::is_ascii_digit) {
        1
    } else {
        0
    };
    (len > 0).then(|| (int_of(&text[..len]), &text[len..]))
}

/// `/^(3[0-1]|[0-2]?\d)/`
#[allow(clippy::if_same_then_else)] // one branch per regex alternative, kept apart to read like the pattern
fn parse_date_pattern(text: &str) -> Parsed<'_, i64> {
    let b = text.as_bytes();
    let len = if b.first() == Some(&b'3') && matches!(b.get(1), Some(b'0' | b'1')) {
        2
    } else if matches!(b.first(), Some(b'0'..=b'2')) && b.get(1).is_some_and(u8::is_ascii_digit) {
        2
    } else if b.first().is_some_and(u8::is_ascii_digit) {
        1
    } else {
        0
    };
    (len > 0).then(|| (int_of(&text[..len]), &text[len..]))
}

/// `/^(2[0-3]|[0-1]?\d)/`
#[allow(clippy::if_same_then_else)] // one branch per regex alternative, kept apart to read like the pattern
fn parse_hour23_pattern(text: &str) -> Parsed<'_, i64> {
    let b = text.as_bytes();
    let len = if b.first() == Some(&b'2') && matches!(b.get(1), Some(b'0'..=b'3')) {
        2
    } else if matches!(b.first(), Some(b'0' | b'1')) && b.get(1).is_some_and(u8::is_ascii_digit) {
        2
    } else if b.first().is_some_and(u8::is_ascii_digit) {
        1
    } else {
        0
    };
    (len > 0).then(|| (int_of(&text[..len]), &text[len..]))
}

/// `/^[0-5]?\d/` (minute and second)
#[allow(clippy::if_same_then_else)] // one branch per regex alternative, kept apart to read like the pattern
fn parse_minute_pattern(text: &str) -> Parsed<'_, i64> {
    let b = text.as_bytes();
    let len = if matches!(b.first(), Some(b'0'..=b'5')) && b.get(1).is_some_and(u8::is_ascii_digit)
    {
        2
    } else if b.first().is_some_and(u8::is_ascii_digit) {
        1
    } else {
        0
    };
    (len > 0).then(|| (int_of(&text[..len]), &text[len..]))
}

const MONTH_WIDE: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
const MONTH_ABBREVIATED: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
/// `parseMonthPatterns.any` of `locale/en-US/_lib/match.js`, as prefixes (all `/^../i`).
const MONTH_PARSE_ANY: [&str; 12] = [
    "ja", "f", "mar", "ap", "may", "jun", "jul", "au", "s", "o", "n", "d",
];
/// `parseMonthPatterns.narrow`.
const MONTH_PARSE_NARROW: [&str; 12] = ["j", "f", "m", "a", "m", "j", "j", "a", "s", "o", "n", "d"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum MonthWidth {
    Wide,
    Abbreviated,
    Narrow,
}

/// `match.month(s, { width, context: 'formatting' })` of date-fns' en-US locale:
/// `buildMatchFn` with `matchMonthPatterns` (case-insensitive ASCII: JS `/i` without the `u` flag
/// does not fold non-ASCII characters onto ASCII ones) and `parseMonthPatterns` (`narrow` for the
/// narrow width, `any` for the others).
fn match_month(text: &str, width: MonthWidth) -> Parsed<'_, i64> {
    let matched_len = match width {
        MonthWidth::Narrow => {
            let first = text.chars().next()?;
            (first.is_ascii() && "jfmasond".contains(first.to_ascii_lowercase())).then_some(1)?
        }
        MonthWidth::Abbreviated | MonthWidth::Wide => {
            let names: &[&str; 12] = if width == MonthWidth::Wide {
                &MONTH_WIDE
            } else {
                &MONTH_ABBREVIATED
            };
            names.iter().find_map(|name| {
                let head = text.get(..name.len())?;
                head.eq_ignore_ascii_case(name).then_some(name.len())
            })?
        }
    };
    let matched = text[..matched_len].to_ascii_lowercase();
    let patterns = if width == MonthWidth::Narrow {
        &MONTH_PARSE_NARROW
    } else {
        &MONTH_PARSE_ANY
    };
    // `findIndex` may give `undefined`, which fails MonthParser.validate (0..=11): unreachable for
    // these patterns, kept as a rejection
    let index = patterns
        .iter()
        .position(|prefix| matched.starts_with(prefix))?;
    Some((index as i64, &text[matched_len..]))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TimezonePattern {
    BasicOptionalMinutes,
    Extended,
}

/// `parseTimezonePattern(pattern, s)`. The patterns are `^([+-])(\d{2})(\d{2})?|Z` and
/// `^([+-])(\d{2}):(\d{2})|Z`; the `Z` alternative is NOT anchored, so `String.match` finds a `Z`
/// anywhere in the text, and the function then returns `dateString.slice(1)` (the first character
/// is dropped, not the `Z`). Quoted from `parse/_lib/utils.js` and `constants.js`.
fn parse_timezone_pattern(pattern: TimezonePattern, text: &str) -> Option<&str> {
    let b = text.as_bytes();
    let anchored = if matches!(b.first(), Some(b'+' | b'-')) {
        let two = |at: usize| leading_ascii_digits(&text[at..], 2) == 2;
        match pattern {
            TimezonePattern::BasicOptionalMinutes => {
                if two(1) {
                    Some(if two(3) { 5 } else { 3 })
                } else {
                    None
                }
            }
            TimezonePattern::Extended => {
                if two(1) && b.get(3) == Some(&b':') && two(4) {
                    Some(6)
                } else {
                    None
                }
            }
        }
    } else {
        None
    };
    match anchored {
        Some(len) => Some(&text[len..]),
        None if text.contains('Z') => {
            let first = text.chars().next()?;
            Some(&text[first.len_utf8()..])
        }
        None => None,
    }
}

fn is_leap_year_index(year: i64) -> bool {
    year % 400 == 0 || (year % 4 == 0 && year % 100 != 0)
}

fn days_in_month(year: i64, month0: i64) -> i64 {
    const COMMON: [i64; 12] = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    const LEAP: [i64; 12] = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let table = if is_leap_year_index(year) {
        &LEAP
    } else {
        &COMMON
    };
    usize::try_from(month0)
        .ok()
        .and_then(|m| table.get(m))
        .copied()
        .unwrap_or(0)
}

/// date-fns 4.4.0 `parse(value, format, new Date())` for the formats that use only the tokens
/// `y M d H m s S X x`.
///
/// - `None`: the format uses something this port does not model (another token letter, an ordinal
///   token, a repeated or incompatible token, a day without year and month: those would throw a
///   `RangeError` or read the clock upstream).
/// - `Some(None)`: `parse` returns an Invalid Date.
/// - `Some(Some(date))`: a valid date.
///
/// Validation order follows `parse.js`: every token is parsed first (a failure or a literal that
/// is not at the start of the rest is Invalid); a non-whitespace remainder is Invalid; then the
/// setters run in descending priority (year 130, month 110, date 90, hour 70, minute 60,
/// second 50, fraction 30, time zone 10) and each one's `validate` can make the date Invalid.
pub fn date_fns_parse(value: &str, format: &str) -> Option<Option<ParsedDate>> {
    let tokens = tokenize_format(format);
    let mut rest = value;
    let mut used: Vec<char> = Vec::new();
    let mut year: Option<i64> = None;
    let mut month: Option<i64> = None;
    let mut day: Option<i64> = None;
    let mut hour: Option<i64> = None;
    let mut minute: Option<i64> = None;
    let mut second: Option<i64> = None;

    for token in &tokens {
        match token {
            FormatToken::Ordinal => return None,
            FormatToken::Letters(letter, count) => {
                let (letter, count) = (*letter, *count);
                if !"yMdHmsSXx".contains(letter) {
                    return None;
                }
                // incompatibleTokens: the same letter twice, or X with x
                if used.contains(&letter)
                    || (letter == 'X' && used.contains(&'x'))
                    || (letter == 'x' && used.contains(&'X'))
                {
                    return None;
                }
                used.push(letter);
                match letter {
                    'y' => {
                        // YearParser: 'yy' (two-digit year) and 'yo' are not modelled
                        if count == 2 {
                            return None;
                        }
                        let n = if count == 1 { 4 } else { count };
                        match parse_n_digits(n, rest) {
                            Some((v, r)) => {
                                year = Some(v);
                                rest = r;
                            }
                            None => return Some(None),
                        }
                    }
                    'M' => {
                        let parsed = match count {
                            1 => parse_month_pattern(rest).map(|(v, r)| (v - 1, r)),
                            2 => parse_n_digits(2, rest).map(|(v, r)| (v - 1, r)),
                            3 => match_month(rest, MonthWidth::Abbreviated)
                                .or_else(|| match_month(rest, MonthWidth::Narrow)),
                            5 => match_month(rest, MonthWidth::Narrow),
                            4 => match_month(rest, MonthWidth::Wide)
                                .or_else(|| match_month(rest, MonthWidth::Abbreviated))
                                .or_else(|| match_month(rest, MonthWidth::Narrow)),
                            _ => return None,
                        };
                        match parsed {
                            Some((v, r)) => {
                                month = Some(v);
                                rest = r;
                            }
                            None => return Some(None),
                        }
                    }
                    'd' => {
                        let parsed = if count == 1 {
                            parse_date_pattern(rest)
                        } else {
                            parse_n_digits(count, rest)
                        };
                        match parsed {
                            Some((v, r)) => {
                                day = Some(v);
                                rest = r;
                            }
                            None => return Some(None),
                        }
                    }
                    'H' | 'm' | 's' => {
                        let parsed = if count == 1 {
                            if letter == 'H' {
                                parse_hour23_pattern(rest)
                            } else {
                                parse_minute_pattern(rest)
                            }
                        } else {
                            parse_n_digits(count, rest)
                        };
                        match parsed {
                            Some((v, r)) => {
                                match letter {
                                    'H' => hour = Some(v),
                                    'm' => minute = Some(v),
                                    _ => second = Some(v),
                                }
                                rest = r;
                            }
                            None => return Some(None),
                        }
                    }
                    'S' => match parse_n_digits(count, rest) {
                        Some((_, r)) => rest = r,
                        None => return Some(None),
                    },
                    _ => {
                        // X (ISOTimezoneWithZParser) and x (ISOTimezoneParser)
                        let pattern = match (letter, count) {
                            ('X', 1) | ('x', 1) => TimezonePattern::BasicOptionalMinutes,
                            ('X', 3) | ('x', 3) => TimezonePattern::Extended,
                            _ => return None,
                        };
                        match parse_timezone_pattern(pattern, rest) {
                            Some(r) => rest = r,
                            None => return Some(None),
                        }
                    }
                }
            }
            FormatToken::Literal(text) => match rest.strip_prefix(text.as_str()) {
                Some(r) => rest = r,
                None => return Some(None),
            },
        }
    }

    if rest.chars().any(|c| !js_is_whitespace(c)) {
        return Some(None);
    }
    // a day, hour... without the year and month that the setters build on would read the clock
    if day.is_some() && (year.is_none() || month.is_none()) {
        return None;
    }
    if (month.is_some() || hour.is_some() || minute.is_some() || second.is_some()) && year.is_none()
    {
        return None;
    }

    // setters by descending priority, each validated against the date built so far
    if let Some(y) = year {
        if y <= 0 {
            return Some(None); // YearParser.validate: isTwoDigitYear || year > 0
        }
    }
    if let Some(m) = month {
        if !(0..=11).contains(&m) {
            return Some(None);
        }
    }
    if let Some(d) = day {
        let (y, m) = (year?, month?);
        if d < 1 || d > days_in_month(y, m) {
            return Some(None);
        }
    }
    if hour.is_some_and(|h| !(0..=23).contains(&h))
        || minute.is_some_and(|m| !(0..=59).contains(&m))
        || second.is_some_and(|s| !(0..=59).contains(&s))
    {
        return Some(None);
    }
    Some(Some(ParsedDate {
        year: year?,
        month0: month? as u32,
        day: day.unwrap_or(1) as u32,
    }))
}

/// `isValid(parse(value, format, new Date()))` (`None`: format not modelled, see [`date_fns_parse`]).
pub fn date_fns_parse_is_valid(value: &str, format: &str) -> Option<bool> {
    date_fns_parse(value, format).map(|parsed| parsed.is_some())
}

/// `isValidDateFormat` / `isValidDateTimeFormat`: any format of the list parses the value. Every
/// format of the two upstream lists is modelled, so an unmodelled one counts as no match.
fn matches_any_format(value: &str, formats: &[&str]) -> bool {
    formats
        .iter()
        .any(|format| date_fns_parse_is_valid(value, format) == Some(true))
}

// ---------------------------------------------------------------------------------------------
// temporal-polyfill 0.3.0: string parsing of Instant / PlainDateTime
// ---------------------------------------------------------------------------------------------

const NANOS_PER_DAY: i128 = 86_400_000_000_000;
/// `epochNanoMax` / `epochNanoMin`: plus / minus 1e8 days, both ends inclusive.
const EPOCH_NANO_LIMIT: i128 = 100_000_000 * NANOS_PER_DAY;

#[derive(Debug, Clone, Default)]
struct TimeParts {
    hour: i64,
    minute: i64,
    second: i64,
    /// `parseSubsecNano(fraction)`: the fraction padded to nine digits.
    nano: i64,
    /// `parts[4] || parts[5]` of `parseOffsetNanoMaybe`: a seconds part or a fraction was written.
    has_sub_minute: bool,
}

struct Scanner<'a> {
    chars: &'a [char],
    at: usize,
}

impl Scanner<'_> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }
    fn digits(&self, count: usize) -> Option<i64> {
        let slice = self.chars.get(self.at..self.at + count)?;
        if slice.iter().all(char::is_ascii_digit) {
            Some(slice.iter().fold(0i64, |acc, d| {
                acc * 10 + i64::from(d.to_digit(10).unwrap_or(0))
            }))
        } else {
            None
        }
    }
    fn take_digits(&mut self, count: usize) -> Option<i64> {
        let value = self.digits(count)?;
        self.at += count;
        Some(value)
    }
    /// `timeRegExpStr`: `(\d{2})(?::?(\d{2})(?::?(\d{2})(?:[.,](\d{1,9}))?)?)?`
    fn time(&mut self) -> Option<TimeParts> {
        let mut parts = TimeParts {
            hour: self.take_digits(2)?,
            ..TimeParts::default()
        };
        let save = self.at;
        if self.peek() == Some(':') {
            self.at += 1;
        }
        match self.take_digits(2) {
            None => {
                self.at = save;
                return Some(parts);
            }
            Some(minute) => parts.minute = minute,
        }
        let save = self.at;
        if self.peek() == Some(':') {
            self.at += 1;
        }
        match self.take_digits(2) {
            None => {
                self.at = save;
                return Some(parts);
            }
            Some(second) => {
                parts.second = second;
                parts.has_sub_minute = true;
            }
        }
        if matches!(self.peek(), Some('.' | ',')) {
            let mut len = 0;
            while len < 9
                && self
                    .chars
                    .get(self.at + 1 + len)
                    .is_some_and(char::is_ascii_digit)
            {
                len += 1;
            }
            if len >= 1 {
                let mut text: String = self.chars[self.at + 1..self.at + 1 + len].iter().collect();
                while text.len() < 9 {
                    text.push('0');
                }
                parts.nano = text.parse().unwrap_or(0);
                self.at += 1 + len;
            }
        }
        Some(parts)
    }
}

#[derive(Debug, Clone)]
struct Organized {
    year: i64,
    month: i64,
    day: i64,
    /// The time of day; all zero when the string has none (`hasTime` only selects the defaults).
    time: TimeParts,
    has_z: bool,
    /// The offset text (`parts[10]` unless it is the `Z`).
    offset: Option<String>,
    time_zone: Option<String>,
    calendar: String,
}

/// `organizeAnnotationParts`: the bracket annotations after the time. `None` = the polyfill throws.
fn organize_annotations(annotations: &[(bool, String)]) -> Option<(Option<String>, String)> {
    let mut time_zone: Option<String> = None;
    let mut calendar_ids: Vec<&str> = Vec::new();
    let mut calendar_is_critical = false;
    for (is_critical, main) in annotations {
        // `const [val, name] = mainStr.split("=").reverse()`
        let pieces: Vec<&str> = main.split('=').collect();
        let val = pieces[pieces.len() - 1];
        let name = if pieces.len() >= 2 {
            Some(pieces[pieces.len() - 2])
        } else {
            None
        };
        match name {
            Some(name) if !name.is_empty() => {
                if name == "u-ca" {
                    calendar_ids.push(val);
                    calendar_is_critical = calendar_is_critical || *is_critical;
                } else if *is_critical || name.chars().any(|c| c.is_ascii_uppercase()) {
                    return None;
                }
            }
            _ => {
                // `if (timeZoneId) throw`: an empty id is falsy and does not count
                if time_zone.as_deref().is_some_and(|z| !z.is_empty()) {
                    return None;
                }
                time_zone = Some(val.to_string());
            }
        }
    }
    if calendar_ids.len() > 1 && calendar_is_critical {
        return None;
    }
    let calendar = match calendar_ids.first() {
        Some(id) if !id.is_empty() => (*id).to_string(),
        _ => "iso8601".to_string(),
    };
    Some((time_zone.filter(|z| !z.is_empty()), calendar))
}

/// `parseDateTimeLike` over `dateTimeRegExp` (case-insensitive, anchored): `None` covers both "no
/// match" and "the polyfill throws while organizing" (a negative zero year, bad annotations): every
/// caller turns both into a failure.
fn parse_date_time_like(text: &str) -> Option<Organized> {
    let chars: Vec<char> = text.chars().collect();
    let mut s = Scanner {
        chars: &chars,
        at: 0,
    };
    // (?:(?:([+-])(\d{6}))|(\d{4}))
    let (sign_negative, year) = if matches!(s.peek(), Some('+' | '-')) {
        let negative = s.peek() == Some('-');
        s.at += 1;
        (negative, s.take_digits(6)?)
    } else {
        (false, s.take_digits(4)?)
    };
    if sign_negative && year == 0 {
        return None; // organizeIsoYearParts: invalidSubstring(-0)
    }
    let year = if sign_negative { -year } else { year };
    if s.peek() == Some('-') {
        s.at += 1;
    }
    let month = s.take_digits(2)?;
    if s.peek() == Some('-') {
        s.at += 1;
    }
    let day = s.take_digits(2)?;

    let mut time = TimeParts::default();
    let mut has_z = false;
    let mut offset: Option<String> = None;
    if matches!(s.peek(), Some('T' | 't' | ' ')) {
        s.at += 1;
        time = s.time()?;
        match s.peek() {
            Some('Z' | 'z') => {
                has_z = true;
                s.at += 1;
            }
            Some('+' | '-') => {
                let start = s.at;
                s.at += 1;
                s.time()?;
                offset = Some(chars[start..s.at].iter().collect());
            }
            _ => {}
        }
    }
    // ((?:\[(!?)([^\]]*)\]){0,9})$
    let mut annotations: Vec<(bool, String)> = Vec::new();
    while s.peek() == Some('[') {
        if annotations.len() == 9 {
            return None;
        }
        s.at += 1;
        let critical = s.peek() == Some('!');
        if critical {
            s.at += 1;
        }
        let start = s.at;
        while s.peek().is_some_and(|c| c != ']') {
            s.at += 1;
        }
        if s.peek() != Some(']') {
            return None;
        }
        annotations.push((critical, chars[start..s.at].iter().collect()));
        s.at += 1;
    }
    if s.at != chars.len() {
        return None;
    }
    let (time_zone, calendar) = organize_annotations(&annotations)?;
    // organizeTimeParts: a leap second 60 becomes 59
    if time.second == 60 {
        time.second = 59;
    }
    Some(Organized {
        year,
        month,
        day,
        time,
        has_z,
        offset,
        time_zone,
        calendar,
    })
}

/// `parseOffsetNanoMaybe(s, onlyHourMinute)` over `offsetRegExp` (`^([+-])time$`, case-insensitive):
/// `Ok(None)` the text is not offset-shaped, `Ok(Some(ns))` the offset, `Err(())` the polyfill throws
/// (a sub-minute part when `only_hour_minute`, or a magnitude of a day or more).
fn parse_offset_nano_maybe(text: &str, only_hour_minute: bool) -> Result<Option<i128>, ()> {
    let chars: Vec<char> = text.chars().collect();
    let mut s = Scanner {
        chars: &chars,
        at: 0,
    };
    let negative = match s.peek() {
        Some('+') => false,
        Some('-') => true,
        _ => return Ok(None),
    };
    s.at += 1;
    let Some(parts) = s.time() else {
        return Ok(None);
    };
    if s.at != chars.len() {
        return Ok(None);
    }
    if only_hour_minute && parts.has_sub_minute {
        return Err(());
    }
    let magnitude = i128::from(parts.hour) * 3_600_000_000_000
        + i128::from(parts.minute) * 60_000_000_000
        + i128::from(parts.second) * 1_000_000_000
        + i128::from(parts.nano);
    if magnitude >= NANOS_PER_DAY {
        return Err(());
    }
    Ok(Some(if negative { -magnitude } else { magnitude }))
}

/// Days from 1970-01-01 of a proleptic Gregorian date (`month` 1..=12).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date of a day count from 1970-01-01.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// `checkIsoDateTimeFields(organized)` (overflow = reject).
fn check_iso_date_time_fields(o: &Organized) -> bool {
    (1..=12).contains(&o.month)
        && o.day >= 1
        && o.day <= days_in_month(o.year, o.month - 1)
        && (0..=23).contains(&o.time.hour)
        && (0..=59).contains(&o.time.minute)
        && (0..=59).contains(&o.time.second)
}

fn epoch_nano_of(o: &Organized, offset_nano: i128) -> i128 {
    let seconds = i128::from(days_from_civil(o.year, o.month, o.day)) * 86_400
        + i128::from(o.time.hour) * 3600
        + i128::from(o.time.minute) * 60
        + i128::from(o.time.second);
    seconds * 1_000_000_000 + i128::from(o.time.nano) - offset_nano
}

fn check_epoch_nano_in_bounds(epoch_nano: i128) -> Option<i128> {
    (-EPOCH_NANO_LIMIT..=EPOCH_NANO_LIMIT)
        .contains(&epoch_nano)
        .then_some(epoch_nano)
}

/// `Temporal.Instant.from(s)` (`parseInstant`): the epoch nanoseconds, `None` = throws.
fn parse_instant(text: &str) -> Option<i128> {
    let organized = parse_date_time_like(text)?;
    let offset_nano = if organized.has_z {
        0
    } else {
        let offset = organized.offset.as_deref().filter(|o| !o.is_empty())?;
        parse_offset_nano_maybe(offset, false).ok()??
    };
    if let Some(zone) = organized.time_zone.as_deref() {
        // `organized.timeZone && parseOffsetNanoMaybe(organized.timeZone, 1)`: only an offset-shaped
        // annotation is looked at, a zone name is never resolved
        parse_offset_nano_maybe(zone, true).ok()?;
    }
    if !check_iso_date_time_fields(&organized) {
        return None;
    }
    check_epoch_nano_in_bounds(epoch_nano_of(&organized, offset_nano))
}

/// `Temporal.PlainDateTime.from(s).toZonedDateTime('UTC').toInstant()` (`parsePlainDateTime`,
/// `finalizeDateTime`): the offset of the string is ignored, a `Z` is rejected, the calendar must
/// resolve and the instant must be inside the epoch range.
fn parse_plain_date_time_to_instant(text: &str) -> Option<i128> {
    let organized = parse_date_time_like(text)?;
    if organized.has_z {
        return None;
    }
    if !check_iso_date_time_fields(&organized) || !calendar_id_accepted(&organized.calendar) {
        return None;
    }
    // checkIsoDateTimeInBounds is wider than the instant range: the instant check decides
    check_epoch_nano_in_bounds(epoch_nano_of(&organized, 0))
}

/// The calendar ids Node v24.13.0's ICU reports for `Intl.DateTimeFormat('en-US', {calendar: id})`
/// (`Intl.supportedValuesOf('calendar')`) and `iso8601`.
const KNOWN_CALENDARS: &[&str] = &[
    "buddhist",
    "chinese",
    "coptic",
    "dangi",
    "ethioaa",
    "ethiopic",
    "gregory",
    "hebrew",
    "indian",
    "islamic",
    "islamic-civil",
    "islamic-rgsa",
    "islamic-tbla",
    "islamic-umalqura",
    "iso8601",
    "japanese",
    "persian",
    "roc",
];

/// `resolveCalendarId(id)` accepts or throws: `id.toLowerCase()`; `iso8601` and `gregory` pass; any
/// other id goes to `Intl.DateTimeFormat('en-US', {calendar: id}).resolvedOptions().calendar`, which
/// throws a `RangeError` unless the id is Unicode type syntax (one or more `-`-separated groups of 3
/// to 8 ASCII letters or digits), and the polyfill requires `id.split('-')[0]` to equal the same
/// part of the resolved id (`islamicc` counts as `islamic`). ICU resolves a known id to itself
/// (`islamicc` to `islamic-civil`, `ethiopic-amete-alem` to `ethioaa`) and any unknown id to the
/// locale default `gregory`: so a known id is accepted, `islamicc` is accepted, an id whose first
/// part is `gregory` is accepted, everything else is rejected. Measured on Node v24.13.0; see the
/// module doc for the class this does not cover.
pub fn calendar_id_accepted(id: &str) -> bool {
    let lower = id.to_lowercase();
    if lower == "iso8601" || lower == "gregory" {
        return true;
    }
    let syntax_ok = !lower.is_empty()
        && lower.split('-').all(|group| {
            (3..=8).contains(&group.len()) && group.chars().all(|c| c.is_ascii_alphanumeric())
        });
    if !syntax_ok {
        return false;
    }
    if KNOWN_CALENDARS.contains(&lower.as_str()) || lower == "islamicc" {
        return true;
    }
    lower.split('-').next() == Some("gregory")
}

/// `Temporal.Instant.toString()` of an epoch in nanoseconds: `YYYY-MM-DDTHH:mm:ss[.fff]Z` with the
/// fraction trimmed of trailing zeros and a six-digit signed year outside 0..=9999.
fn instant_to_string(epoch_nano: i128) -> String {
    let days = epoch_nano.div_euclid(NANOS_PER_DAY);
    let nanos_of_day = epoch_nano.rem_euclid(NANOS_PER_DAY);
    let (year, month, day) = civil_from_days(days as i64);
    let seconds_of_day = nanos_of_day / 1_000_000_000;
    let nano = nanos_of_day % 1_000_000_000;
    let year_text = if !(0..=9999).contains(&year) {
        format!("{}{:06}", if year < 0 { '-' } else { '+' }, year.abs())
    } else {
        format!("{year:04}")
    };
    let mut fraction = format!("{nano:09}");
    while fraction.ends_with('0') {
        fraction.pop();
    }
    format!(
        "{year_text}-{month:02}-{day:02}T{:02}:{:02}:{:02}{}Z",
        seconds_of_day / 3600,
        seconds_of_day / 60 % 60,
        seconds_of_day % 60,
        if fraction.is_empty() {
            String::new()
        } else {
            format!(".{fraction}")
        }
    )
}

/// `Temporal.Instant.from(s).toString()`; `None` = the polyfill throws.
pub fn temporal_instant_from(text: &str) -> Option<String> {
    parse_instant(text).map(instant_to_string)
}

/// `Temporal.PlainDateTime.from(s).toZonedDateTime('UTC').toInstant().toString()`; `None` = throws.
pub fn temporal_plain_date_time_to_instant(text: &str) -> Option<String> {
    parse_plain_date_time_to_instant(text).map(instant_to_string)
}

/// `Temporal.Instant.fromEpochMilliseconds(ms).toString()` for a valid `Date`'s time value.
fn instant_from_epoch_milliseconds(ms: f64) -> String {
    instant_to_string(ms as i128 * 1_000_000)
}

// ---------------------------------------------------------------------------------------------
// parseToInstantOrThrow
// ---------------------------------------------------------------------------------------------

/// `getIsoInstant`: `Instant.from(s)`, else `PlainDateTime.from(s)` read as UTC, else `null`.
fn get_iso_instant(text: &str) -> Option<i128> {
    parse_instant(text).or_else(|| parse_plain_date_time_to_instant(text))
}

/// `isYearWrittenInFull`: the string contains the year padded to four digits.
fn is_year_written_in_full(text: &str, parsed: &ParsedDate) -> bool {
    text.contains(&format!("{:04}", parsed.year))
}

/// `parseToInstantOrThrow` (`packages/twenty-shared/src/utils/date/parseToInstantOrThrow.ts`): the
/// instant as `Temporal.Instant.toString()` text. The error is upstream's `Error` message.
pub fn parse_to_instant_or_throw(string_date_time: &str) -> Result<String, String> {
    if let Some(epoch_nano) = get_iso_instant(string_date_time) {
        return Ok(instant_to_string(epoch_nano));
    }
    for format in NON_ISO_DATE_FORMATS {
        if let Some(Some(parsed)) = date_fns_parse(string_date_time, format) {
            if is_year_written_in_full(string_date_time, &parsed) {
                // turnJSDateToPlainDate(parsedDate).toZonedDateTime('UTC').toInstant()
                let days = days_from_civil(
                    parsed.year,
                    i64::from(parsed.month0) + 1,
                    i64::from(parsed.day),
                );
                return Ok(instant_to_string(i128::from(days) * NANOS_PER_DAY));
            }
        }
    }
    Err(format!(
        "Cannot parse date-time string as Instant: \"{string_date_time}\""
    ))
}

// ---------------------------------------------------------------------------------------------
// the three validators
// ---------------------------------------------------------------------------------------------

/// What a validator receives: any JS value that can be written as JSON (or `undefined` / `NaN`),
/// or a `Date` (epoch milliseconds; `None` is an Invalid Date).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DateValue<'a> {
    Js(JsValue<'a>),
    Date(Option<f64>),
}

impl DateValue<'_> {
    /// `util.inspect(value)`: an Invalid Date prints as `Invalid Date`; a valid Date is never
    /// inspected by these validators (it is accepted).
    fn inspect(&self) -> String {
        match self {
            DateValue::Js(value) => value.inspect(),
            DateValue::Date(None) => "Invalid Date".to_string(),
            DateValue::Date(Some(ms)) => instant_from_epoch_milliseconds(*ms),
        }
    }
}

/// What a validator returns: a JSON value (null, or the string) or the very `Date` it was given.
#[derive(Debug, Clone, PartialEq)]
pub enum DateFieldValue {
    Json(Value),
    /// A valid `Date`, as its epoch milliseconds.
    Date(f64),
}

fn exception(
    message: String,
    friendly: String,
    code: CommonQueryRunnerExceptionCode,
) -> CommonQueryRunnerException {
    CommonQueryRunnerException::new(message, code, friendly)
}

/// `validateDateFieldOrThrow` (data side): null, a valid `Date`, or a string that one of
/// [`ACCEPTED_DATE_FORMATS`] parses.
pub fn validate_date_field_or_throw(
    value: DateValue<'_>,
    field_name: &str,
) -> Result<DateFieldValue, CommonQueryRunnerException> {
    match value {
        DateValue::Js(JsValue::Null) => return Ok(DateFieldValue::Json(Value::Null)),
        DateValue::Date(Some(ms)) => return Ok(DateFieldValue::Date(ms)),
        DateValue::Js(JsValue::String(text)) if matches_any_format(text, ACCEPTED_DATE_FORMATS) => {
            return Ok(DateFieldValue::Json(Value::String(text.to_string())))
        }
        _ => {}
    }
    let inspected_value = value.inspect();
    Err(exception(
        format!(
            "Invalid value {inspected_value} for date field \"{field_name}\". Expected format: 'YYYY-MM-DD'"
        ),
        format!("Invalid value for date: \"{inspected_value}\". Expected format: 'YYYY-MM-DD'"),
        CommonQueryRunnerExceptionCode::InvalidArgsData,
    ))
}

fn invalid_date_time(
    value: &DateValue<'_>,
    field_name: &str,
    code: CommonQueryRunnerExceptionCode,
) -> CommonQueryRunnerException {
    let inspected_value = value.inspect();
    exception(
        format!(
            "Invalid value {inspected_value} for date-time field \"{field_name}\". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'"
        ),
        format!(
            "Invalid value for date-time: \"{inspected_value}\". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'"
        ),
        code,
    )
}

/// `validateDateTimeFieldOrThrow` (data side): null stays null; a valid `Date` becomes its
/// `Temporal.Instant` string; a string is parsed by [`parse_to_instant_or_throw`] and returned as
/// the instant string.
pub fn validate_date_time_field_or_throw(
    value: DateValue<'_>,
    field_name: &str,
) -> Result<DateFieldValue, CommonQueryRunnerException> {
    let code = CommonQueryRunnerExceptionCode::InvalidArgsData;
    match value {
        DateValue::Js(JsValue::Null) => Ok(DateFieldValue::Json(Value::Null)),
        DateValue::Date(Some(ms)) => Ok(DateFieldValue::Json(Value::String(
            instant_from_epoch_milliseconds(ms),
        ))),
        DateValue::Js(JsValue::String(text)) => match parse_to_instant_or_throw(text) {
            Ok(instant) => Ok(DateFieldValue::Json(Value::String(instant))),
            Err(_) => Err(invalid_date_time(&value, field_name, code)),
        },
        _ => Err(invalid_date_time(&value, field_name, code)),
    }
}

/// `validateDateTimeFieldOrThrow` of the FILTER side
/// (`filter-arg-processor/validator-utils/validate-date-time-field-or-throw.util.ts`): the value is
/// only checked against [`ACCEPTED_DATE_TIME_FORMATS`] and returned unchanged; the error code is
/// INVALID_ARGS_FILTER.
pub fn validate_date_time_field_for_filter_or_throw(
    value: DateValue<'_>,
    field_name: &str,
) -> Result<DateFieldValue, CommonQueryRunnerException> {
    match value {
        DateValue::Js(JsValue::Null) => return Ok(DateFieldValue::Json(Value::Null)),
        DateValue::Date(Some(ms)) => return Ok(DateFieldValue::Date(ms)),
        DateValue::Js(JsValue::String(text))
            if matches_any_format(text, ACCEPTED_DATE_TIME_FORMATS) =>
        {
            return Ok(DateFieldValue::Json(Value::String(text.to_string())))
        }
        _ => {}
    }
    Err(invalid_date_time(
        &value,
        field_name,
        CommonQueryRunnerExceptionCode::InvalidArgsFilter,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn s(text: &str) -> DateValue<'_> {
        DateValue::Js(JsValue::String(text))
    }

    // ---- validate-date-field-or-throw.util.spec.ts: 28 cases -----------------------------------

    fn date_ok(text: &str) {
        assert_eq!(
            validate_date_field_or_throw(s(text), "testField").unwrap(),
            DateFieldValue::Json(json!(text))
        );
    }

    fn date_throws(value: DateValue<'_>) {
        let error = validate_date_field_or_throw(value, "testField").unwrap_err();
        assert_eq!(
            *error.code(),
            CommonQueryRunnerExceptionCode::InvalidArgsData
        );
    }

    #[test]
    fn date_should_return_null_when_value_is_null() {
        assert_eq!(
            validate_date_field_or_throw(DateValue::Js(JsValue::Null), "testField").unwrap(),
            DateFieldValue::Json(Value::Null)
        );
    }
    #[test]
    fn date_valid_iso_date_string() {
        date_ok("2024-01-15");
    }
    #[test]
    fn date_valid_iso_compact_date_string() {
        date_ok("20240115");
    }
    #[test]
    fn date_valid_date_with_dots() {
        date_ok("2024.01.15");
    }
    #[test]
    fn date_valid_date_with_slashes() {
        date_ok("2024/01/15");
    }
    #[test]
    fn date_valid_mm_dd_yyyy_dashes() {
        date_ok("01-15-2024");
    }
    #[test]
    fn date_valid_mm_dd_yyyy_slashes() {
        date_ok("01/15/2024");
    }
    #[test]
    fn date_valid_full_month_name() {
        date_ok("January 15, 2024");
    }
    #[test]
    fn date_valid_abbreviated_month_name() {
        date_ok("Jan 15, 2024");
    }
    #[test]
    fn date_valid_d_mmmm_yyyy() {
        date_ok("15 January 2024");
    }
    #[test]
    fn date_valid_d_mmm_yyyy() {
        date_ok("15 Jan 2024");
    }
    #[test]
    fn date_valid_iso_datetime_string() {
        date_ok("2024-01-15T10:30:00Z");
    }
    #[test]
    fn date_valid_datetime_with_milliseconds() {
        date_ok("2024-01-15T10:30:00.000Z");
    }
    #[test]
    fn date_valid_datetime_without_timezone() {
        date_ok("2024-01-15T10:30:00");
    }
    #[test]
    fn date_valid_datetime_with_space_separator() {
        date_ok("2024-01-15 10:30:00");
    }
    #[test]
    fn date_valid_date_object() {
        // new Date('2024-01-15') is 2024-01-15T00:00:00.000Z = 1705276800000 ms
        assert_eq!(
            validate_date_field_or_throw(DateValue::Date(Some(1_705_276_800_000.0)), "testField")
                .unwrap(),
            DateFieldValue::Date(1_705_276_800_000.0)
        );
    }
    #[test]
    fn date_throws_for_just_a_year() {
        date_throws(s("2024"));
    }
    #[test]
    fn date_throws_for_year_and_month_only() {
        date_throws(s("2024-01"));
    }
    #[test]
    fn date_throws_for_invalid_date_string() {
        date_throws(s("invalid-date"));
    }
    #[test]
    fn date_throws_for_empty_string() {
        date_throws(s(""));
    }
    #[test]
    fn date_throws_for_boolean() {
        date_throws(DateValue::Js(JsValue::Bool(true)));
    }
    #[test]
    fn date_throws_for_array() {
        date_throws(DateValue::Js(JsValue::Array(&[])));
    }
    #[test]
    fn date_throws_for_object() {
        let empty = serde_json::Map::new();
        date_throws(DateValue::Js(JsValue::Object(&empty)));
    }
    #[test]
    fn date_throws_for_undefined() {
        date_throws(DateValue::Js(JsValue::Undefined));
    }
    #[test]
    fn date_throws_for_number_timestamp() {
        date_throws(DateValue::Js(JsValue::Number(1_234_567_890.0)));
    }
    #[test]
    fn date_throws_for_random_string() {
        date_throws(s("hello world"));
    }
    #[test]
    fn date_throws_for_invalid_month() {
        date_throws(s("2024-13-01"));
    }
    #[test]
    fn date_throws_for_invalid_day() {
        date_throws(s("2024-02-31"));
    }

    // ---- validate-date-time-field-or-throw.util.spec.ts: 28 cases ------------------------------

    fn dt_ok(input: &str, expected: &str) {
        assert_eq!(
            validate_date_time_field_or_throw(s(input), "testField").unwrap(),
            DateFieldValue::Json(json!(expected))
        );
    }

    fn dt_throws(value: DateValue<'_>) {
        let error = validate_date_time_field_or_throw(value, "testField").unwrap_err();
        assert_eq!(
            *error.code(),
            CommonQueryRunnerExceptionCode::InvalidArgsData
        );
    }

    #[test]
    fn dt_should_return_null_when_value_is_null() {
        assert_eq!(
            validate_date_time_field_or_throw(DateValue::Js(JsValue::Null), "testField").unwrap(),
            DateFieldValue::Json(Value::Null)
        );
    }
    #[test]
    fn dt_keeps_the_instant_for_z() {
        dt_ok("2024-01-15T10:30:00Z", "2024-01-15T10:30:00Z");
    }
    #[test]
    fn dt_drops_a_zero_millisecond_fraction() {
        dt_ok("2024-01-15T10:30:00.000Z", "2024-01-15T10:30:00Z");
    }
    #[test]
    fn dt_converts_a_timezone_offset() {
        dt_ok("2024-01-15T10:30:00+02:00", "2024-01-15T08:30:00Z");
    }
    #[test]
    fn dt_converts_an_offset_with_milliseconds() {
        dt_ok("2024-01-15T10:30:00.000+02:00", "2024-01-15T08:30:00Z");
    }
    #[test]
    fn dt_zoneless_is_utc() {
        dt_ok("2024-01-15T10:30:00", "2024-01-15T10:30:00Z");
    }
    #[test]
    fn dt_zoneless_with_milliseconds_is_utc() {
        dt_ok("2024-01-15T10:30:00.000", "2024-01-15T10:30:00Z");
    }
    #[test]
    fn dt_space_separator() {
        dt_ok("2024-01-15 10:30:00", "2024-01-15T10:30:00Z");
    }
    #[test]
    fn dt_space_separator_with_milliseconds() {
        dt_ok("2024-01-15 10:30:00.000", "2024-01-15T10:30:00Z");
    }
    #[test]
    fn dt_space_separator_without_seconds() {
        dt_ok("2024-01-15 10:30", "2024-01-15T10:30:00Z");
    }
    #[test]
    fn dt_date_only_is_midnight_utc() {
        dt_ok("2024-01-15", "2024-01-15T00:00:00Z");
    }
    #[test]
    fn dt_compact_date_only_is_midnight_utc() {
        dt_ok("20240115", "2024-01-15T00:00:00Z");
    }
    #[test]
    fn dt_full_month_name_is_midnight_utc() {
        dt_ok("January 15, 2024", "2024-01-15T00:00:00Z");
    }
    #[test]
    fn dt_date_object_to_its_instant() {
        // new Date('2024-01-15T10:30:00Z') = 1705314600000 ms
        assert_eq!(
            validate_date_time_field_or_throw(
                DateValue::Date(Some(1_705_314_600_000.0)),
                "testField"
            )
            .unwrap(),
            DateFieldValue::Json(json!("2024-01-15T10:30:00Z"))
        );
    }
    #[test]
    fn dt_throws_for_just_a_year() {
        dt_throws(s("2024"));
    }
    #[test]
    fn dt_throws_for_year_and_month_only() {
        dt_throws(s("2024-01"));
    }
    #[test]
    fn dt_throws_for_invalid_datetime_string() {
        dt_throws(s("invalid-datetime"));
    }
    #[test]
    fn dt_throws_for_empty_string() {
        dt_throws(s(""));
    }
    #[test]
    fn dt_throws_for_boolean() {
        dt_throws(DateValue::Js(JsValue::Bool(true)));
    }
    #[test]
    fn dt_throws_for_array() {
        dt_throws(DateValue::Js(JsValue::Array(&[])));
    }
    #[test]
    fn dt_throws_for_object() {
        let empty = serde_json::Map::new();
        dt_throws(DateValue::Js(JsValue::Object(&empty)));
    }
    #[test]
    fn dt_throws_for_undefined() {
        dt_throws(DateValue::Js(JsValue::Undefined));
    }
    #[test]
    fn dt_throws_for_number_timestamp() {
        dt_throws(DateValue::Js(JsValue::Number(1_234_567_890.0)));
    }
    #[test]
    fn dt_throws_for_random_string() {
        dt_throws(s("hello world"));
    }
    #[test]
    fn dt_throws_for_invalid_month() {
        dt_throws(s("2024-13-01T10:30:00Z"));
    }
    #[test]
    fn dt_throws_for_invalid_day() {
        dt_throws(s("2024-02-31T10:30:00Z"));
    }
    #[test]
    fn dt_throws_for_invalid_hour() {
        dt_throws(s("2024-01-15T25:30:00Z"));
    }
    #[test]
    fn dt_throws_for_invalid_minute() {
        dt_throws(s("2024-01-15T10:60:00Z"));
    }

    // ---- parseToInstantOrThrow.test.ts: 12 + 9 table rows --------------------------------------

    #[test]
    fn parse_to_instant_table_valid() {
        let rows = [
            ("2024-01-15T10:30:00Z", "2024-01-15T10:30:00Z"),
            ("2024-01-15T10:30:00.000Z", "2024-01-15T10:30:00Z"),
            ("2024-01-15T10:30:00+02:00", "2024-01-15T08:30:00Z"),
            ("2024-01-15T10:30:00", "2024-01-15T10:30:00Z"),
            ("2024-01-15 10:30:00", "2024-01-15T10:30:00Z"),
            ("2024-01-15 10:30", "2024-01-15T10:30:00Z"),
            ("2024-01-15", "2024-01-15T00:00:00Z"),
            ("20240115", "2024-01-15T00:00:00Z"),
            ("01/15/2024", "2024-01-15T00:00:00Z"),
            ("01-15-2024", "2024-01-15T00:00:00Z"),
            ("January 15, 2024", "2024-01-15T00:00:00Z"),
            ("1/5/2024", "2024-01-05T00:00:00Z"),
        ];
        for (input, expected) in rows {
            assert_eq!(
                parse_to_instant_or_throw(input).as_deref(),
                Ok(expected),
                "{input}"
            );
        }
    }

    #[test]
    fn parse_to_instant_table_unparseable() {
        let rows = [
            "2024",
            "2024-01",
            "not-a-date",
            "",
            "01/15/24",
            "01-15-24",
            "Jan 15, 24",
            "15 January 24",
            "24/01/15",
        ];
        for input in rows {
            assert!(parse_to_instant_or_throw(input).is_err(), "{input}");
        }
    }

    // ---- own tests -----------------------------------------------------------------------------

    #[test]
    fn invalid_date_is_inspected_and_rejected() {
        let error = validate_date_field_or_throw(DateValue::Date(None), "d").unwrap_err();
        assert_eq!(
            error.message(),
            "Invalid value Invalid Date for date field \"d\". Expected format: 'YYYY-MM-DD'"
        );
        let error = validate_date_time_field_or_throw(DateValue::Date(None), "d").unwrap_err();
        assert_eq!(
            error.message(),
            "Invalid value Invalid Date for date-time field \"d\". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'"
        );
    }

    #[test]
    fn filter_side_uses_its_own_code_and_returns_the_value() {
        assert_eq!(
            validate_date_time_field_for_filter_or_throw(s("2024-01-15T10:30:00+02:00"), "f")
                .unwrap(),
            DateFieldValue::Json(json!("2024-01-15T10:30:00+02:00"))
        );
        let error = validate_date_time_field_for_filter_or_throw(s("nope"), "f").unwrap_err();
        assert_eq!(
            *error.code(),
            CommonQueryRunnerExceptionCode::InvalidArgsFilter
        );
    }

    #[test]
    fn short_inputs_never_panic() {
        for text in [
            "",
            "2",
            "20",
            "2024",
            "-",
            "+",
            "+0",
            "T",
            "[",
            "2024-01-15T",
            "2024-01-15T1",
            "2024-01-15[",
            "Z",
        ] {
            let _ = parse_to_instant_or_throw(text);
            let _ = validate_date_field_or_throw(s(text), "f");
            let _ = validate_date_time_field_for_filter_or_throw(s(text), "f");
            for format in ACCEPTED_DATE_TIME_FORMATS {
                let _ = date_fns_parse_is_valid(text, format);
            }
        }
    }

    #[test]
    fn every_listed_format_is_modelled() {
        for format in ACCEPTED_DATE_FORMATS
            .iter()
            .chain(ACCEPTED_DATE_TIME_FORMATS)
        {
            assert!(date_fns_parse_is_valid("x", format).is_some(), "{format}");
        }
        // date-fns' own order of the formats upstream: NON_ISO, then the ISO-with-time ones
        assert_eq!(NON_ISO_DATE_FORMATS.len(), 11);
        assert_eq!(ACCEPTED_DATE_FORMATS.len(), 2 + 11 + 6);
        assert_eq!(ACCEPTED_DATE_TIME_FORMATS.len(), 11 + 11);
    }

    // ---- golden replay -------------------------------------------------------------------------

    fn date_value_of<'a>(
        raw: &'a Value,
        holder: &'a Option<Value>,
    ) -> Result<DateValue<'a>, String> {
        use crate::golden::{js_value_of, tag};
        if tag(raw) == Some("Date") {
            return match raw.get("iso") {
                Some(Value::Null) => Ok(DateValue::Date(None)),
                Some(Value::String(iso)) => Ok(DateValue::Date(Some(iso_to_epoch_ms(iso)?))),
                _ => Err("Date tag without iso".into()),
            };
        }
        js_value_of(raw, holder).map(DateValue::Js)
    }

    /// `new Date(iso).getTime()` for the ISO strings `toISOString()` writes
    /// (`YYYY-MM-DDTHH:mm:ss.sssZ`, years outside 0..=9999 as `+/-YYYYYY`).
    fn iso_to_epoch_ms(iso: &str) -> Result<f64, String> {
        let epoch_nano = parse_instant(iso).ok_or_else(|| format!("bad iso {iso}"))?;
        Ok((epoch_nano / 1_000_000) as f64)
    }

    #[test]
    fn golden_validate_date_fields() {
        use crate::golden::{self, clean, tag, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/validate-date-fields.json"
        ));
        let stats = golden::replay("validate-date-fields", &golden, |row| {
            let raw = row
                .input
                .get("value")
                .cloned()
                .unwrap_or_else(golden::undefined);
            let holder = if tag(&raw).is_some() {
                None
            } else {
                match clean(&raw) {
                    Ok(cleaned) => cleaned,
                    Err(why) => return Outcome::Unsupported(why),
                }
            };
            let function = row.function.as_deref().unwrap_or_default();
            if function == "parseToInstantOrThrow" {
                let text = raw.as_str().unwrap_or_default();
                return match parse_to_instant_or_throw(text) {
                    Ok(instant) => Outcome::Output(json!(instant)),
                    Err(message) => Outcome::Throws {
                        message,
                        code: None,
                        user_friendly_message: None,
                    },
                };
            }
            let value = match date_value_of(&raw, &holder) {
                Ok(value) => value,
                Err(why) => return Outcome::Unsupported(why),
            };
            let name = row
                .input
                .get("fieldName")
                .and_then(|n| n.as_str())
                .unwrap_or("testField");
            let result = match function {
                "validateDateFieldOrThrow" => validate_date_field_or_throw(value, name),
                "validateDateTimeFieldOrThrow" => validate_date_time_field_or_throw(value, name),
                "validateDateTimeFieldOrThrowFilter" => {
                    validate_date_time_field_for_filter_or_throw(value, name)
                }
                other => return Outcome::Unsupported(format!("function {other:?}")),
            };
            match result {
                Ok(DateFieldValue::Json(value)) => Outcome::Output(value),
                Ok(DateFieldValue::Date(ms)) => {
                    // the tag of a returned Date: its toISOString
                    let iso = instant_to_string(ms as i128 * 1_000_000);
                    Outcome::Output(json!({"$js": "Date", "iso": iso_of_date(&iso)}))
                }
                Err(error) => Outcome::Throws {
                    message: error.message().to_string(),
                    code: Some(error.code().as_str().to_string()),
                    user_friendly_message: Some(error.user_friendly_message().to_string()),
                },
            }
        });
        assert_eq!(stats.replayed, 2162);
        assert_eq!(stats.not_expressible, 3);
    }

    /// `Date.prototype.toISOString()` from a `Temporal.Instant` string: always three fraction
    /// digits, same year rule.
    fn iso_of_date(instant: &str) -> String {
        let without_z = instant.trim_end_matches('Z');
        let (head, fraction) = match without_z.split_once('.') {
            Some((head, fraction)) => (head, fraction.to_string()),
            None => (without_z, String::new()),
        };
        let mut fraction = fraction;
        while fraction.len() < 3 {
            fraction.push('0');
        }
        format!("{head}.{}Z", &fraction[..3])
    }

    #[test]
    fn golden_date_fns_parse_formats() {
        use crate::golden::{self, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/date-fns-parse-formats.json"
        ));
        let stats = golden::replay("date-fns-parse-formats", &golden, |row| {
            let value = row.input["value"].as_str().unwrap_or_default();
            let format = row.input["format"].as_str().unwrap_or_default();
            match date_fns_parse_is_valid(value, format) {
                Some(valid) => Outcome::Output(json!(valid)),
                None => Outcome::Unsupported("format not modelled".into()),
            }
        });
        assert_eq!(stats.replayed, 7177);
    }

    #[test]
    fn golden_temporal_iso_parse() {
        use crate::golden::{self, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/temporal-iso-parse.json"
        ));
        let stats = golden::replay("temporal-iso-parse", &golden, |row| {
            let value = row.input["value"].as_str().unwrap_or_default();
            let function = row.function.as_deref().unwrap_or_default();
            let throws = |message: String| Outcome::Throws {
                message,
                code: None,
                user_friendly_message: None,
            };
            let failure = "Temporal parse failure".to_string();
            match function {
                "temporalInstantFrom" => match temporal_instant_from(value) {
                    Some(text) => Outcome::Output(json!(text)),
                    None => throws(failure),
                },
                "temporalPlainDateTimeToInstant" => {
                    match temporal_plain_date_time_to_instant(value) {
                        Some(text) => Outcome::Output(json!(text)),
                        None => throws(failure),
                    }
                }
                "parseToInstantOrThrowIso" => match parse_to_instant_or_throw(value) {
                    Ok(text) => Outcome::Output(json!(text)),
                    Err(message) => throws(message),
                },
                other => Outcome::Unsupported(format!("function {other:?}")),
            }
        });
        assert_eq!(stats.replayed, TEMPORAL_ROWS);
    }

    const TEMPORAL_ROWS: usize = 15800;
}
