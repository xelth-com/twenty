//! Q-006 `rest_filter_tokenizer`: the quote- and bracket-aware scanners for
//! the REST `filter` query string.
//!
//! Ports, file by file:
//!
//! - `packages/twenty-shared/src/utils/filter/get-open-quote-after-character.ts`
//!   -> [`FilterQuoteCharacter`], [`get_open_quote_after_character`]
//! - `packages/twenty-shared/src/utils/filter/split-filter-array-items.ts`
//!   -> [`split_filter_array_items`]
//! - `packages/twenty-server/src/engine/api/rest/input-request-parsers/filter-parser-utils/check-filter-query.util.ts`
//!   -> [`check_filter_query`]
//! - `.../filter-parser-utils/is-wrapped-in-single-root-conjunction.util.ts`
//!   -> [`is_wrapped_in_single_root_conjunction`]
//! - `.../filter-parser-utils/parse-filter-content.util.ts` ->
//!   [`parse_filter_content`]
//! - `.../filter-parser-utils/add-default-conjunction.util.ts` ->
//!   [`add_default_conjunction_if_missing`]
//!
//! [`Conjunction`] and [`ROOT_FILTER_CONJUNCTION_REGEX`] are declared here
//! (upstream keeps them in parse-filter.util.ts, which is Q-007's item) so
//! both modules share one definition, as the queue note requires. The
//! scanners walk `for (const c of str)` = code points = Rust `chars()`.

use crate::port_errors::{RestInputRequestParserException, RestInputRequestParserExceptionCode};
use regex::Regex;
use std::sync::OnceLock;

/// `FilterQuoteCharacter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FilterQuoteCharacter {
    DoubleQuote,
    SingleQuote,
}

impl FilterQuoteCharacter {
    /// The character itself.
    pub const fn as_char(self) -> char {
        match self {
            FilterQuoteCharacter::DoubleQuote => '"',
            FilterQuoteCharacter::SingleQuote => '\'',
        }
    }

    /// Recognises a quote character.
    pub const fn from_char(character: char) -> Option<Self> {
        match character {
            '"' => Some(FilterQuoteCharacter::DoubleQuote),
            '\'' => Some(FilterQuoteCharacter::SingleQuote),
            _ => None,
        }
    }
}

/// `VALUE_START_CHARACTERS`: a quote opens only right after one of these, so
/// the apostrophe in an unquoted `O'Brien` stays literal.
const VALUE_START_CHARACTERS: [char; 3] = [':', '[', ','];

/// `getOpenQuoteAfterCharacter`. `previous_character` of `None` is
/// upstream's `undefined` (before the first character).
pub fn get_open_quote_after_character(
    character: char,
    previous_character: Option<char>,
    open_quote: Option<FilterQuoteCharacter>,
) -> Option<FilterQuoteCharacter> {
    if let Some(open_quote) = open_quote {
        return if character == open_quote.as_char() {
            None
        } else {
            Some(open_quote)
        };
    }

    if let Some(quote) = FilterQuoteCharacter::from_char(character) {
        if let Some(previous) = previous_character {
            if VALUE_START_CHARACTERS.contains(&previous) {
                return Some(quote);
            }
        }
    }

    None
}

/// `splitFilterArrayItems`: splits an array literal's content on commas
/// outside quotes.
pub fn split_filter_array_items(array_content: &str) -> Vec<String> {
    let mut items: Vec<String> = Vec::new();
    let mut current_item = String::new();
    let mut open_quote: Option<FilterQuoteCharacter> = None;
    let mut previous_character = Some('[');

    for character in array_content.chars() {
        open_quote = get_open_quote_after_character(character, previous_character, open_quote);
        previous_character = Some(character);

        if character == ',' && open_quote.is_none() {
            items.push(std::mem::take(&mut current_item));
            continue;
        }

        current_item.push(character);
    }

    items.push(current_item);

    items
}

/// `Conjunctions` and the `Conjunction` type of parse-filter.util.ts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Conjunction {
    Or,
    And,
    Not,
}

impl Conjunction {
    /// Every conjunction, in parse-filter.util.ts declaration order.
    pub const ALL: &'static [Self] = &[Self::Or, Self::And, Self::Not];

    /// The exact upstream string of this conjunction.
    pub const fn as_str(self) -> &'static str {
        match self {
            Conjunction::Or => "or",
            Conjunction::And => "and",
            Conjunction::Not => "not",
        }
    }
}

/// `ROOT_FILTER_CONJUNCTION_REGEX` of parse-filter.util.ts (lines 20-22):
/// `/^(or|and|not)\((.+)\)$/`. JS `.` does not match a line terminator (LF,
/// CR, U+2028, U+2029) while Rust's `.` matches everything but LF, so the
/// Rust form is `^(or|and|not)\(([^\n\r\u{2028}\u{2029}]+)\)$`
/// (`rest-filter-tokenizer.json` rows with CR / U+2028 / U+2029 are the
/// check). The regex also matches sibling groups such as `or(...),not(...)`,
/// which is why [`is_wrapped_in_single_root_conjunction`] re-checks with a
/// scan.
pub fn root_filter_conjunction_regex() -> &'static Regex {
    static REGEX: OnceLock<Regex> = OnceLock::new();
    REGEX.get_or_init(|| {
        Regex::new(r"^(or|and|not)\(([^\n\r\u{2028}\u{2029}]+)\)$").expect("valid regex")
    })
}

/// `DEFAULT_CONJUNCTION`: `Conjunctions.and`.
pub const DEFAULT_CONJUNCTION: Conjunction = Conjunction::And;

/// `checkFilterQuery`: every parenthesis outside quotes must be balanced,
/// else `RestInputRequestParserException` INVALID_FILTER_QUERY_PARAM with
/// `'filter' invalid. <n> close/open bracket(s)/brackets are/is missing in
/// the query`.
pub fn check_filter_query(filter_query: &str) -> Result<(), RestInputRequestParserException> {
    let mut diff: i32 = 0;
    let mut open_quote: Option<FilterQuoteCharacter> = None;
    let mut previous_character: Option<char> = None;

    for character in filter_query.chars() {
        open_quote = get_open_quote_after_character(character, previous_character, open_quote);
        previous_character = Some(character);

        if open_quote.is_some() {
            continue;
        }

        if character == '(' {
            diff += 1;
        }

        if character == ')' {
            diff -= 1;
        }
    }

    if diff != 0 {
        let hint = if diff > 0 {
            format!(
                "{diff} close bracket{}",
                if diff > 1 { "s are" } else { " is" }
            )
        } else {
            let count = diff.unsigned_abs();
            format!(
                "{count} open bracket{}",
                if count > 1 { "s are" } else { " is" }
            )
        };
        return Err(RestInputRequestParserException::new(
            format!("'filter' invalid. {hint} missing in the query"),
            RestInputRequestParserExceptionCode::InvalidFilterQueryParam,
        ));
    }

    Ok(())
}

/// `isWrappedInSingleRootConjunction`: the string matches the root regex and
/// the FIRST parenthesis that closes at depth 0 is the last character.
pub fn is_wrapped_in_single_root_conjunction(filter_query: &str) -> bool {
    if !root_filter_conjunction_regex().is_match(filter_query) {
        return false;
    }

    let mut parenthesis_counter: i32 = 0;
    let mut open_quote: Option<FilterQuoteCharacter> = None;
    let mut previous_character: Option<char> = None;

    for (index, character) in filter_query.chars().enumerate() {
        open_quote = get_open_quote_after_character(character, previous_character, open_quote);
        previous_character = Some(character);

        if open_quote.is_some() {
            continue;
        }

        if character == '(' {
            parenthesis_counter += 1;
        }

        if character == ')' {
            parenthesis_counter -= 1;

            if parenthesis_counter == 0 {
                // The index of the last character of the string.
                return index == filter_query.chars().count() - 1;
            }
        }
    }

    false
}

/// `parseFilterContent`: splits the content of a root conjunction on the
/// commas at depth 1 outside `[]` and quotes. Ported statement by statement
/// from the loop, including the order the `shouldPersistCharacter` flag is
/// read and re-read within one iteration.
pub fn parse_filter_content(filter_query: &str) -> Vec<String> {
    let mut is_within_brackets = false;
    let mut open_quote: Option<FilterQuoteCharacter> = None;
    let mut previous_character: Option<char> = None;
    let mut parenthesis_counter: i32 = 0;
    let mut predicates: Vec<String> = Vec::new();
    let mut current_predicates = String::new();

    for c in filter_query.chars() {
        let mut should_persist_character = parenthesis_counter >= 1;

        open_quote = get_open_quote_after_character(c, previous_character, open_quote);
        previous_character = Some(c);

        if open_quote.is_some() {
            if should_persist_character {
                current_predicates.push(c);
            }
            continue;
        }

        if c == '(' {
            parenthesis_counter += 1;
        }

        if c == ')' {
            parenthesis_counter -= 1;
            should_persist_character = parenthesis_counter >= 1;
        }

        if c == '[' || c == ']' {
            is_within_brackets = !is_within_brackets;
        }

        if c == ',' && parenthesis_counter == 1 && !is_within_brackets {
            predicates.push(std::mem::take(&mut current_predicates));
            should_persist_character = false;
        }

        if should_persist_character {
            current_predicates.push(c);
        }
    }

    predicates.push(current_predicates);

    predicates
}

/// `addDefaultConjunctionIfMissing`: wraps the filter in `and(...)` unless
/// it is wrapped in a single root conjunction already.
pub fn add_default_conjunction_if_missing(filter_query: &str) -> String {
    if !is_wrapped_in_single_root_conjunction(filter_query) {
        return format!("{}({filter_query})", DEFAULT_CONJUNCTION.as_str());
    }

    filter_query.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    // add-default-conjunction.util.spec.ts: all 8 cases.
    #[test]
    fn spec_adds_default_conjunction_when_missing() {
        assert_eq!(
            add_default_conjunction_if_missing("field[eq]:1"),
            "and(field[eq]:1)"
        );
    }

    #[test]
    fn spec_keeps_an_existing_and_root() {
        assert_eq!(
            add_default_conjunction_if_missing("and(field[eq]:1)"),
            "and(field[eq]:1)"
        );
    }

    #[test]
    fn spec_wraps_a_bare_filter_mixed_with_a_nested_conjunction() {
        assert_eq!(
            add_default_conjunction_if_missing("status[eq]:'TODO',and(title[ilike]:'%test%')"),
            "and(status[eq]:'TODO',and(title[ilike]:'%test%'))"
        );
    }

    #[test]
    fn spec_keeps_a_root_or_conjunction() {
        assert_eq!(
            add_default_conjunction_if_missing("or(field[eq]:1)"),
            "or(field[eq]:1)"
        );
    }

    #[test]
    fn spec_keeps_a_root_not_conjunction() {
        assert_eq!(
            add_default_conjunction_if_missing("not(field[eq]:1)"),
            "not(field[eq]:1)"
        );
    }

    #[test]
    fn spec_wraps_several_root_conjunctions() {
        assert_eq!(
            add_default_conjunction_if_missing(
                r#"or(city[eq]:"Paris",city[eq]:"Lyon"),not(name[eq]:"Bob")"#
            ),
            r#"and(or(city[eq]:"Paris",city[eq]:"Lyon"),not(name[eq]:"Bob"))"#
        );
    }

    #[test]
    fn spec_keeps_a_root_conjunction_with_quoted_parentheses() {
        assert_eq!(
            add_default_conjunction_if_missing(r#"or(name[eq]:"Acme (EU)")"#),
            r#"or(name[eq]:"Acme (EU)")"#
        );
    }

    #[test]
    fn spec_wraps_when_quoted_parentheses_would_hide_sibling_groups() {
        assert_eq!(
            add_default_conjunction_if_missing(r#"or(a[eq]:"("),not(b[eq]:")")"#),
            r#"and(or(a[eq]:"("),not(b[eq]:")"))"#
        );
    }

    // check-filter-query.util.spec.ts: both cases (jest's toThrow(string)
    // asserts the message; here it is the whole message).
    #[test]
    fn spec_check_filter_query_reports_unbalanced_parentheses() {
        fn error_message(query: &str) -> String {
            check_filter_query(query)
                .expect_err("should throw")
                .message()
                .to_string()
        }

        assert_eq!(
            error_message("("),
            "'filter' invalid. 1 close bracket is missing in the query"
        );
        assert_eq!(
            error_message(")"),
            "'filter' invalid. 1 open bracket is missing in the query"
        );
        assert_eq!(
            error_message("(()"),
            "'filter' invalid. 1 close bracket is missing in the query"
        );
        assert_eq!(
            error_message("()))"),
            "'filter' invalid. 2 open brackets are missing in the query"
        );
        assert_eq!(
            error_message("and(or(fieldNumber[eq]:1,fieldNumber[eq]:2)),fieldNumber[eq]:3)"),
            "'filter' invalid. 1 open bracket is missing in the query"
        );

        assert!(check_filter_query(
            "and(or(fieldNumber[eq]:1,fieldNumber[eq]:2),fieldNumber[eq]:3)"
        )
        .is_ok());

        // The thrown exception's code and friendly message.
        let error = check_filter_query("(").expect_err("should throw");
        assert_eq!(
            error.code(),
            &RestInputRequestParserExceptionCode::InvalidFilterQueryParam
        );
        assert_eq!(error.user_friendly_message(), "Invalid filter parameter.");
    }

    #[test]
    fn spec_check_filter_query_ignores_parentheses_within_quotes() {
        assert!(check_filter_query(r#"name[eq]:"Smile :)""#).is_ok());
        assert!(check_filter_query(r#"or(name[eq]:"(EU",city[eq]:'Paris)')"#).is_ok());
        assert_eq!(
            check_filter_query(r#"or(name[eq]:"Acme""#)
                .expect_err("should throw")
                .message(),
            "'filter' invalid. 1 close bracket is missing in the query"
        );
    }

    // parse-filter-content.util.spec.ts: all 10 cases.
    #[test]
    fn spec_parse_filter_content_splits_top_level_predicates() {
        assert_eq!(
            parse_filter_content("and(fieldNumber[eq]:1)"),
            vec!["fieldNumber[eq]:1"]
        );
        assert_eq!(
            parse_filter_content("and(fieldNumber[eq]:1,fieldNumber[eq]:2)"),
            vec!["fieldNumber[eq]:1", "fieldNumber[eq]:2"]
        );
        assert_eq!(
            parse_filter_content("and(fieldNumber[eq]:1,or(fieldNumber[eq]:2,fieldNumber[eq]:3))"),
            vec![
                "fieldNumber[eq]:1",
                "or(fieldNumber[eq]:2,fieldNumber[eq]:3)"
            ]
        );
        assert_eq!(
            parse_filter_content(
                "and(fieldNumber[eq]:1,or(fieldNumber[eq]:2,not(fieldNumber[eq]:3)),fieldNumber[eq]:4,not(fieldNumber[eq]:5))"
            ),
            vec![
                "fieldNumber[eq]:1",
                "or(fieldNumber[eq]:2,not(fieldNumber[eq]:3))",
                "fieldNumber[eq]:4",
                "not(fieldNumber[eq]:5)",
            ]
        );
        assert_eq!(
            parse_filter_content("and(fieldNumber[in]:[1,2],fieldNumber[eq]:4)"),
            vec!["fieldNumber[in]:[1,2]", "fieldNumber[eq]:4"]
        );
    }

    #[test]
    fn spec_parse_filter_content_keeps_commas_inside_quoted_values() {
        assert_eq!(
            parse_filter_content(r#"and(fieldText[eq]:"val,ue")"#),
            vec![r#"fieldText[eq]:"val,ue""#]
        );
        assert_eq!(
            parse_filter_content("and(fieldText[eq]:'val,ue')"),
            vec!["fieldText[eq]:'val,ue'"]
        );
    }

    #[test]
    fn spec_parse_filter_content_splits_with_an_apostrophe_inside_double_quotes() {
        assert_eq!(
            parse_filter_content(r#"and(lastName[eq]:"O'Brien",city[eq]:"Paris")"#),
            vec![r#"lastName[eq]:"O'Brien""#, r#"city[eq]:"Paris""#]
        );
    }

    #[test]
    fn spec_parse_filter_content_splits_with_an_apostrophe_in_an_unquoted_value() {
        assert_eq!(
            parse_filter_content("and(lastName[eq]:O'Brien,city[eq]:Paris)"),
            vec!["lastName[eq]:O'Brien", "city[eq]:Paris"]
        );
    }

    #[test]
    fn spec_parse_filter_content_ignores_brackets_in_quotes() {
        assert_eq!(
            parse_filter_content(r#"and(name[eq]:"Acme [EU] (Paris)",city[eq]:"Paris")"#),
            vec![r#"name[eq]:"Acme [EU] (Paris)""#, r#"city[eq]:"Paris""#]
        );
    }

    // get-open-quote-after-character and split-filter-array-items have no
    // spec of their own: their contract, as exercised by the filters above.
    #[test]
    fn quotes_open_only_after_a_value_start_character() {
        assert_eq!(
            get_open_quote_after_character('"', Some(':'), None),
            Some(FilterQuoteCharacter::DoubleQuote)
        );
        assert_eq!(
            get_open_quote_after_character('"', Some('['), None),
            Some(FilterQuoteCharacter::DoubleQuote)
        );
        assert_eq!(
            get_open_quote_after_character('\'', Some(','), None),
            Some(FilterQuoteCharacter::SingleQuote)
        );
        // An apostrophe after a letter stays literal.
        assert_eq!(get_open_quote_after_character('\'', Some('B'), None), None);
        // No previous character: no quote opens.
        assert_eq!(get_open_quote_after_character('"', None, None), None);
        // Inside a quote, only the same character closes it.
        assert_eq!(
            get_open_quote_after_character('x', Some('B'), Some(FilterQuoteCharacter::SingleQuote)),
            Some(FilterQuoteCharacter::SingleQuote)
        );
        // The apostrophe of O'Brien closes the single quote that is open.
        assert_eq!(
            get_open_quote_after_character(
                '\'',
                Some('n'),
                Some(FilterQuoteCharacter::SingleQuote)
            ),
            None
        );
        // A double quote does not close a single-quoted value.
        assert_eq!(
            get_open_quote_after_character('"', Some('x'), Some(FilterQuoteCharacter::SingleQuote)),
            Some(FilterQuoteCharacter::SingleQuote)
        );
    }

    #[test]
    fn split_filter_array_items_splits_outside_quotes() {
        assert_eq!(split_filter_array_items("1,2"), vec!["1", "2"]);
        assert_eq!(split_filter_array_items("a"), vec!["a"]);
        assert_eq!(split_filter_array_items(""), vec![""]);
        assert_eq!(
            split_filter_array_items(r#""x,y",z"#),
            vec![r#""x,y""#, "z"]
        );
        assert_eq!(split_filter_array_items("'a,','b'"), vec!["'a,'", "'b'"]);
        // The apostrophe of O'Brien never opens a quote: previous is a letter.
        assert_eq!(
            split_filter_array_items("O'Brien,Paris"),
            vec!["O'Brien", "Paris"]
        );
    }

    #[test]
    fn conjunctions_have_upstreams_strings() {
        assert_eq!(
            Conjunction::ALL
                .iter()
                .map(|c| c.as_str())
                .collect::<Vec<_>>(),
            vec!["or", "and", "not"]
        );
    }

    // ---- golden replay (eck/contract/js-golden/rest-filter-tokenizer.json)

    #[test]
    fn golden_rest_filter_tokenizer() {
        use crate::golden::{self, undefined, Outcome};
        use serde_json::{json, Value};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/rest-filter-tokenizer.json"
        ));
        let stats = golden::replay("rest-filter-tokenizer", &golden, |row| {
            let Some(text) = row.input.as_str() else {
                return Outcome::Unsupported("input is not a string".into());
            };
            let output: Value = match row.function.as_deref() {
                Some("addDefaultConjunctionIfMissing") => {
                    json!(add_default_conjunction_if_missing(text))
                }
                Some("checkFilterQuery") => match check_filter_query(text) {
                    Ok(()) => undefined(),
                    Err(error) => {
                        return Outcome::Throws {
                            message: error.message().to_string(),
                            code: Some(error.code().as_str().to_string()),
                            user_friendly_message: Some(error.user_friendly_message().to_string()),
                        }
                    }
                },
                Some("parseFilterContent") => json!(parse_filter_content(text)),
                Some("splitFilterArrayItems") => json!(split_filter_array_items(text)),
                Some("isWrappedInSingleRootConjunction") => {
                    json!(is_wrapped_in_single_root_conjunction(text))
                }
                other => return Outcome::Unsupported(format!("function {other:?}")),
            };
            Outcome::Output(output)
        });
        assert_eq!(stats.replayed, 1658);
    }
}
