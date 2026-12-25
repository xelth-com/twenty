//! What the reference's Postgres takes a character for: the classes of glibc 2.41's `en_US.utf8`, as its answers to SQL
//! say them (`data/letters.txt`), and the lower case of its `towlower`.

use std::collections::HashMap;
use std::sync::OnceLock;

const DATA: &str = include_str!("../data/letters.txt");

struct Letters {
    alpha: Vec<(u32, u32)>,
    special: Vec<(u32, u32)>,
    lower: HashMap<char, char>,
}

fn letters() -> &'static Letters {
    static LETTERS: OnceLock<Letters> = OnceLock::new();
    LETTERS.get_or_init(|| {
        let mut out = Letters {
            alpha: Vec::new(),
            special: Vec::new(),
            lower: HashMap::new(),
        };
        let hex = |text: &str| u32::from_str_radix(text, 16).expect("a code point");
        for line in DATA.lines().filter(|line| !line.starts_with('#')) {
            let parts: Vec<&str> = line.split(' ').collect();
            let (first, last) = (hex(parts[1]), hex(parts[2]));
            match parts[0] {
                "alpha" => out.alpha.push((first, last)),
                "special" => out.special.push((first, last)),
                _ => {
                    let difference: i64 = parts[4].parse().expect("a difference");
                    for code in (first..=last).step_by(hex(parts[3]) as usize) {
                        let to = u32::try_from(i64::from(code) + difference).ok();
                        out.lower.insert(
                            char::from_u32(code).expect("a character"),
                            to.and_then(char::from_u32).expect("a character"),
                        );
                    }
                }
            }
        }
        out
    })
}

fn within(ranges: &[(u32, u32)], c: char) -> bool {
    let code = c as u32;
    let after = ranges.partition_point(|&(first, _)| first <= code);
    after > 0 && code <= ranges[after - 1].1
}

pub fn is_alpha(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphabetic();
    }
    within(&letters().alpha, c)
}

/// Only the ASCII digits are digits there.
pub fn is_digit(c: char) -> bool {
    c.is_ascii_digit()
}

pub fn is_alnum(c: char) -> bool {
    is_digit(c) || is_alpha(c)
}

/// U+0085 and the no-break spaces are not space there.
pub fn is_space(c: char) -> bool {
    matches!(c, '\t'..='\r' | ' ' | '\u{1680}' | '\u{2000}'..='\u{2006}' | '\u{2008}'..='\u{200A}'
        | '\u{2028}' | '\u{2029}' | '\u{205F}' | '\u{3000}')
}

/// A character of no width, or a combining sign that does not break a word although it is no letter. Holds the characters
/// that are not letters or digits only: every rule of the parser asks for those first.
pub fn is_special(c: char) -> bool {
    !c.is_ascii() && within(&letters().special, c)
}

pub fn lower(text: &str) -> String {
    let table = &letters().lower;
    text.chars()
        .map(|c| {
            if c.is_ascii() {
                c.to_ascii_lowercase()
            } else {
                table.get(&c).copied().unwrap_or(c)
            }
        })
        .collect()
}
