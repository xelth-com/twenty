//! What Twenty's search service makes of an input: the text of the two queries, and the substring search it falls back to
//! for Chinese, Japanese and Korean (`core-modules/search/utils/`, `search.service.ts`).

use crm_port::js::{js_is_whitespace, js_trim};

use crate::cjk::CJK;
use crate::letters::lower;
use crate::unaccent::unaccent;
use crate::vector::TsVector;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    And,
    Or,
}

fn input_words(input: &str) -> Vec<&str> {
    js_trim(input)
        .split(js_is_whitespace)
        .filter(|word| !word.is_empty())
        .collect()
}

/// `formatSearchTerms`: the text for `to_tsquery`, before the accents are taken off. Empty for an input of spaces.
pub fn format_search_terms(input: &str, join: Join) -> String {
    let words: Vec<String> = input_words(input)
        .iter()
        .map(|word| {
            let mut out = String::with_capacity(word.len() + 2);
            for c in word.chars() {
                if matches!(
                    c,
                    '\\' | ':' | '\'' | '&' | '|' | '!' | '(' | ')' | '@' | '<' | '>'
                ) {
                    out.push('\\');
                }
                out.push(c);
            }
            out + ":*"
        })
        .collect();
    words.join(match join {
        Join::And => " & ",
        Join::Or => " | ",
    })
}

/// `hasCjkCharacters`
pub fn has_cjk_characters(input: &str) -> bool {
    input.chars().any(|c| {
        let code = c as u32;
        let after = CJK.partition_point(|&(first, _)| first <= code);
        after > 0 && code <= CJK[after - 1].1
    })
}

/// One part of a LIKE pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Like {
    One(char),
    AnyOne,
    AnyMany,
}

/// The patterns of the fallback, one for a word: `unaccent('%word%')`, in lower case as ILIKE compares.
#[derive(Clone, Debug)]
pub struct Substrings(Vec<Vec<Like>>);

impl Substrings {
    pub fn new(input: &str) -> Self {
        let pattern = |word: &str| {
            let mut escaped = String::from("%");
            for c in word.chars() {
                if matches!(c, '\\' | '%' | '_') {
                    escaped.push('\\');
                }
                escaped.push(c);
            }
            escaped.push('%');
            let mut out = Vec::new();
            let text = lower(&unaccent(&escaped));
            let mut characters = text.chars();
            while let Some(c) = characters.next() {
                out.push(match c {
                    '%' => Like::AnyMany,
                    '_' => Like::AnyOne,
                    '\\' => Like::One(characters.next().unwrap_or('\\')),
                    c => Like::One(c),
                });
            }
            out
        };
        Substrings(input_words(input).into_iter().map(pattern).collect())
    }

    /// Whether the printed vector holds every word.
    pub fn are_in(&self, vector: &TsVector) -> bool {
        let text: Vec<char> = lower(&unaccent(&vector.to_string())).chars().collect();
        self.0.iter().all(|pattern| like(&text, pattern))
    }
}

fn like(text: &[char], pattern: &[Like]) -> bool {
    let (mut t, mut p) = (0, 0);
    let mut retry: Option<(usize, usize)> = None;
    while t < text.len() {
        match pattern.get(p) {
            Some(Like::AnyMany) => {
                p += 1;
                retry = Some((t, p));
                continue;
            }
            Some(Like::AnyOne) => {
                t += 1;
                p += 1;
                continue;
            }
            Some(Like::One(c)) if *c == text[t] => {
                t += 1;
                p += 1;
                continue;
            }
            _ => {}
        }
        let Some((from, after)) = retry else {
            return false;
        };
        t = from + 1;
        p = after;
        retry = Some((t, after));
    }
    pattern[p..].iter().all(|part| *part == Like::AnyMany)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_input_is_prefixes_joined() {
        assert_eq!(
            format_search_terms(" jane \u{a0} o'neil ", Join::And),
            r"jane:* & o\'neil:*"
        );
        assert_eq!(
            format_search_terms("a@b (c)", Join::Or),
            r"a\@b:* | \(c\):*"
        );
        assert_eq!(format_search_terms("\u{feff} \n", Join::And), "");
    }

    #[test]
    fn the_fallback_looks_for_every_word_in_the_printed_vector() {
        let vector = TsVector::new("株式会社東京 Ünicode 100%");
        assert!(Substrings::new("東京").are_in(&vector));
        assert!(Substrings::new("東京 UNICODE").are_in(&vector));
        assert!(!Substrings::new("東京 大阪").are_in(&vector));
        assert!(!Substrings::new("東_京").are_in(&vector));
        assert!(Substrings::new("京':1").are_in(&vector));
    }

    #[test]
    fn the_middle_dot_counts_as_cjk() {
        assert!(has_cjk_characters("a·b"));
        assert!(has_cjk_characters("東"));
        assert!(has_cjk_characters("한"));
        assert!(!has_cjk_characters("Zürich Привет"));
    }
}
