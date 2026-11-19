//! `lodash.camelcase` 4.3.0 (`C:/Users/Dmytro/twenty-crm/node_modules/
//! lodash.camelcase/index.js`), ported from its source: `deburr`
//! (Latin-1 Supplement and Latin Extended-A letters -> basic Latin, combining
//! marks removed; the table is generated from the library's own object by
//! `eck/contract/js-golden/tools/gen_deburr_table.js`), the apostrophe
//! removal, `words` (`hasUnicodeWord`, `asciiWords`, `unicodeWords`) and the
//! `createCompounder` / `camelCase` callback. JS regexes (no `u` flag) work on
//! UTF-16 code units, and so does everything here; the Rust `regex` crate has
//! no look-around, so the `reUnicodeWord` alternation (with its lookaheads
//! and backtracking) is written out by hand.
//!
//! `reUnicodeWord`'s optional contraction groups (`'d`, `'ll`, `'s` ...) are
//! omitted: `createCompounder` removes every `'` and U+2019 before calling
//! `words`, so those groups can never match. Golden files:
//! `lodash-camelcase.json` (638 rows), `lodash-camelcase-extra.json`.

use crate::lodash_deburr_table::DEBURRED_LETTERS;

fn is_upper(u: u16) -> bool {
    matches!(u, 0x41..=0x5A | 0xC0..=0xD6 | 0xD8..=0xDE)
}

fn is_lower(u: u16) -> bool {
    matches!(u, 0x61..=0x7A | 0xDF..=0xF6 | 0xF8..=0xFF)
}

fn is_digit(u: u16) -> bool {
    matches!(u, 0x30..=0x39)
}

fn is_surrogate(u: u16) -> bool {
    matches!(u, 0xD800..=0xDFFF)
}

fn is_dingbat(u: u16) -> bool {
    matches!(u, 0x2700..=0x27BF)
}

/// `rsBreak`: math operators, non-word ASCII / Latin-1, general punctuation
/// and the spaces of `rsSpaceRange`.
fn is_break(u: u16) -> bool {
    matches!(
        u,
        0x00..=0x2F
            | 0x3A..=0x40
            | 0x5B..=0x60
            | 0x7B..=0xBF
            | 0xD7
            | 0xF7
            | 0x2000..=0x206F
            | 0x1680
            | 0x180E
            | 0x3000
            | 0xFEFF
    )
}

/// `rsMisc`: anything that is not an astral half, a break, a digit, a
/// dingbat, a lower or an upper letter.
fn is_misc(u: u16) -> bool {
    !(is_surrogate(u) || is_break(u) || is_digit(u) || is_dingbat(u) || is_lower(u) || is_upper(u))
}

fn is_lower_misc(u: u16) -> bool {
    is_lower(u) || is_misc(u)
}

fn is_upper_misc(u: u16) -> bool {
    is_upper(u) || is_misc(u)
}

/// `rsCombo`: `[\u0300-\u036f\ufe20-\ufe23\u20d0-\u20f0]`.
fn is_combo(u: u16) -> bool {
    matches!(u, 0x0300..=0x036F | 0xFE20..=0xFE23 | 0x20D0..=0x20F0)
}

/// `rsFitz` at `i`: `\ud83c[\udffb-\udfff]`.
fn fitz_at(u: &[u16], i: usize) -> bool {
    u.get(i) == Some(&0xD83C) && u.get(i + 1).is_some_and(|x| (0xDFFB..=0xDFFF).contains(x))
}

/// `rsRegional` at `i`: `(?:\ud83c[\udde6-\uddff]){2}`.
fn regional_at(u: &[u16], i: usize) -> bool {
    let flag = |at: usize| {
        u.get(at) == Some(&0xD83C) && u.get(at + 1).is_some_and(|x| (0xDDE6..=0xDDFF).contains(x))
    };
    flag(i) && flag(i + 2)
}

/// `rsSurrPair` at `i`: `[\ud800-\udbff][\udc00-\udfff]`.
fn surr_pair_at(u: &[u16], i: usize) -> bool {
    u.get(i).is_some_and(|x| (0xD800..=0xDBFF).contains(x))
        && u.get(i + 1).is_some_and(|x| (0xDC00..=0xDFFF).contains(x))
}

/// `rsOptVar reOptMod`: the end after an optional variation selector and an
/// optional modifier (`rsCombo | rsFitz`) starting at `e`.
fn var_and_modifier(u: &[u16], mut e: usize) -> usize {
    if matches!(u.get(e), Some(0xFE0E | 0xFE0F)) {
        e += 1;
    }
    if u.get(e).is_some_and(|x| is_combo(*x)) {
        e += 1;
    } else if fitz_at(u, e) {
        e += 2;
    }
    e
}

/// `rsSeq` at `e`: `rsOptVar reOptMod rsOptJoin`, the end of the match.
fn seq_end(u: &[u16], e: usize) -> usize {
    let mut e = var_and_modifier(u, e);
    // rsOptJoin: (?:\u200d (?:rsNonAstral | rsRegional | rsSurrPair) rsOptVar reOptMod)*
    while u.get(e) == Some(&0x200D) {
        let after = e + 1;
        let next = if u.get(after).is_some_and(|x| !is_surrogate(*x)) {
            after + 1
        } else if regional_at(u, after) {
            after + 4
        } else if surr_pair_at(u, after) {
            after + 2
        } else {
            break;
        };
        e = var_and_modifier(u, next);
    }
    e
}

/// Alternative 6 of `reUnicodeWord`: `rsEmoji`.
fn emoji_end(u: &[u16], i: usize) -> Option<usize> {
    let first = if u.get(i).is_some_and(|x| is_dingbat(*x)) {
        i + 1
    } else if regional_at(u, i) {
        i + 4
    } else if surr_pair_at(u, i) {
        i + 2
    } else {
        return None;
    };
    Some(seq_end(u, first))
}

/// Alternative 1: `rsUpper? rsLower+ (?= rsBreak | rsUpper | $)`.
fn word_1(u: &[u16], i: usize) -> Option<usize> {
    let lookahead = |q: usize| q >= u.len() || is_break(u[q]) || is_upper(u[q]);
    let from = |p: usize| -> Option<usize> {
        let mut end = p;
        while end < u.len() && is_lower(u[end]) {
            end += 1;
        }
        // greedy `+` with backtracking down to one character
        (p + 1..=end).rev().find(|q| lookahead(*q))
    };
    if u.get(i).is_some_and(|x| is_upper(*x)) {
        if let Some(end) = from(i + 1) {
            return Some(end);
        }
    }
    from(i)
}

/// Alternative 2: `rsUpperMisc+ (?= rsBreak | rsUpper rsLowerMisc | $)`.
fn word_2(u: &[u16], i: usize) -> Option<usize> {
    let lookahead = |q: usize| {
        q >= u.len()
            || is_break(u[q])
            || (is_upper(u[q]) && u.get(q + 1).is_some_and(|x| is_lower_misc(*x)))
    };
    let mut end = i;
    while end < u.len() && is_upper_misc(u[end]) {
        end += 1;
    }
    (i + 1..=end).rev().find(|q| lookahead(*q))
}

/// Alternative 3: `rsUpper? rsLowerMisc+`.
fn word_3(u: &[u16], i: usize) -> Option<usize> {
    let from = |p: usize| -> Option<usize> {
        let mut end = p;
        while end < u.len() && is_lower_misc(u[end]) {
            end += 1;
        }
        (end > p).then_some(end)
    };
    if u.get(i).is_some_and(|x| is_upper(*x)) {
        if let Some(end) = from(i + 1) {
            return Some(end);
        }
    }
    from(i)
}

/// Alternatives 4 and 5: `rsUpper+` and `\d+`.
fn run_of(u: &[u16], i: usize, class: fn(u16) -> bool) -> Option<usize> {
    let mut end = i;
    while end < u.len() && class(u[end]) {
        end += 1;
    }
    (end > i).then_some(end)
}

/// `string.match(reUnicodeWord)`: scan left to right, at each position the
/// first alternative that matches wins; no match advances one code unit.
fn unicode_words(u: &[u16]) -> Vec<(usize, usize)> {
    let mut words = Vec::new();
    let mut i = 0;
    while i < u.len() {
        let end = word_1(u, i)
            .or_else(|| word_2(u, i))
            .or_else(|| word_3(u, i))
            .or_else(|| run_of(u, i, is_upper))
            .or_else(|| run_of(u, i, is_digit))
            .or_else(|| emoji_end(u, i));
        match end {
            Some(end) => {
                words.push((i, end));
                i = end;
            }
            None => i += 1,
        }
    }
    words
}

/// `reAsciiWord`: runs of code units outside `\x00-\x2f \x3a-\x40
/// \x5b-\x60 \x7b-\x7f`.
fn ascii_words(u: &[u16]) -> Vec<(usize, usize)> {
    let is_word = |x: u16| {
        !matches!(
            x,
            0x00..=0x2F | 0x3A..=0x40 | 0x5B..=0x60 | 0x7B..=0x7F
        )
    };
    let mut words = Vec::new();
    let mut i = 0;
    while i < u.len() {
        match run_of(u, i, is_word) {
            Some(end) => {
                words.push((i, end));
                i = end;
            }
            None => i += 1,
        }
    }
    words
}

/// `reHasUnicodeWord`: `/[a-z][A-Z]|[A-Z]{2,}[a-z]|[0-9][a-zA-Z]|
/// [a-zA-Z][0-9]|[^a-zA-Z0-9 ]/`.
fn has_unicode_word(u: &[u16]) -> bool {
    let ascii_lower = |x: u16| matches!(x, 0x61..=0x7A);
    let ascii_upper = |x: u16| matches!(x, 0x41..=0x5A);
    let letter = |x: u16| ascii_lower(x) || ascii_upper(x);
    if u.iter()
        .any(|x| !(letter(*x) || is_digit(*x) || *x == 0x20))
    {
        return true;
    }
    u.windows(2).any(|w| {
        (ascii_lower(w[0]) && ascii_upper(w[1]))
            || (is_digit(w[0]) && letter(w[1]))
            || (letter(w[0]) && is_digit(w[1]))
    }) || u
        .windows(3)
        .any(|w| ascii_upper(w[0]) && ascii_upper(w[1]) && ascii_lower(w[2]))
}

/// `_.words(string)` (no pattern): as ranges of code units.
fn words(u: &[u16]) -> Vec<(usize, usize)> {
    if has_unicode_word(u) {
        unicode_words(u)
    } else {
        ascii_words(u)
    }
}

/// `_.deburr`: `reLatin` letters through the table, then `reComboMark`
/// removed. Every letter in `reLatin`'s ranges has a table entry (checked by
/// the generator), so lodash's `undefined` replacement never occurs.
fn deburr(u: &[u16]) -> Vec<u16> {
    let mut out = Vec::with_capacity(u.len());
    for &unit in u {
        let in_latin = matches!(unit, 0xC0..=0xD6 | 0xD8..=0xF6 | 0xF8..=0xFF | 0x100..=0x17F);
        if in_latin {
            if let Ok(index) = DEBURRED_LETTERS.binary_search_by_key(&unit, |&(code, _)| code) {
                out.extend(DEBURRED_LETTERS[index].1.encode_utf16());
                continue;
            }
        }
        out.push(unit);
    }
    out.retain(|unit| !is_combo(*unit));
    out
}

/// `reHasUnicode`: `[\u200d \ud800-\udfff \u0300-\u036f\ufe20-\ufe23
/// \u20d0-\u20f0 \ufe0e\ufe0f]`.
fn has_unicode(u: &[u16]) -> bool {
    u.iter()
        .any(|x| *x == 0x200D || is_surrogate(*x) || is_combo(*x) || matches!(x, 0xFE0E | 0xFE0F))
}

/// The length of `string.match(reUnicode)[0]` (the first "symbol").
fn first_symbol_len(u: &[u16]) -> usize {
    // rsFitz(?=rsFitz)
    if fitz_at(u, 0) && fitz_at(u, 2) {
        return 2;
    }
    // rsSymbol: rsNonAstral rsCombo? | rsCombo | rsRegional | rsSurrPair | rsAstral
    let symbol = if u.first().is_some_and(|x| !is_surrogate(*x)) {
        1 + usize::from(u.get(1).is_some_and(|x| is_combo(*x)))
    } else if regional_at(u, 0) {
        4
    } else if surr_pair_at(u, 0) {
        2
    } else {
        1
    };
    seq_end(u, symbol)
}

/// lodash's `upperFirst`: the first character (a whole "symbol" when the
/// string has unicode) upper-cased.
fn upper_first(text: &str) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.is_empty() {
        return String::new();
    }
    let len = if has_unicode(&units) {
        first_symbol_len(&units).min(units.len())
    } else {
        1
    };
    let head = String::from_utf16_lossy(&units[..len]).to_uppercase();
    head + &String::from_utf16_lossy(&units[len..])
}

/// lodash's `capitalize`: `upperFirst(toString(string).toLowerCase())`.
fn lodash_capitalize(text: &str) -> String {
    upper_first(&text.to_lowercase())
}

/// `lodash.camelcase`: `createCompounder` with the camelCase callback:
/// `words(deburr(string).replace(reApos, ''))`, every word lower-cased, the
/// words after the first capitalized.
pub fn camel_case(input: &str) -> String {
    let units: Vec<u16> = input.encode_utf16().collect();
    let mut deburred = deburr(&units);
    // reApos = ['\u2019]
    deburred.retain(|unit| *unit != 0x27 && *unit != 0x2019);
    let mut result = String::new();
    for (index, (start, end)) in words(&deburred).into_iter().enumerate() {
        let word = String::from_utf16_lossy(&deburred[start..end]).to_lowercase();
        if index == 0 {
            result.push_str(&word);
        } else {
            result.push_str(&lodash_capitalize(&word));
        }
    }
    result
}
