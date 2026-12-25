//! `to_tsvector('simple', text)` of PostgreSQL 16 (`src/backend/tsearch/to_tsany.c`, `ts_parse.c`). Licence of the
//! original: `data/POSTGRESQL-LICENSE`.
//!
//! Portions Copyright (c) 1996-2023, PostgreSQL Global Development Group
//! Portions Copyright (c) 1994, The Regents of the University of California

use crate::letters::lower;
use crate::parser::Parser;

/// The longest lexeme, in bytes; a longer word is left out.
pub const LEXEME_BYTES_MAX: usize = (1 << 11) - 1;
/// One more than the last position a lexeme can have; a later one is written as the last.
pub const POSITION_LIMIT: usize = 1 << 14;
const POSITIONS_PER_LEXEME: usize = 255;

/// The lexemes of a text with their positions (from 1), in the text's order.
pub(crate) fn words(text: &str) -> Vec<(String, usize)> {
    let characters: Vec<char> = text.chars().collect();
    let mut parser = Parser::new(&characters);
    let mut out = Vec::new();
    let mut position = 0;
    while let Some((token, start, length)) = parser.next_token() {
        let word: String = characters[start..start + length].iter().collect();
        if word.len() > LEXEME_BYTES_MAX || !token.is_indexed() {
            continue;
        }
        let lexeme = lower(&word);
        if lexeme.is_empty() {
            continue;
        }
        position += 1;
        // a word whose lower case is too long keeps its place
        if lexeme.len() <= LEXEME_BYTES_MAX {
            out.push((lexeme, position));
        }
    }
    out
}

/// A text-search vector: the lexemes in byte order, each with its positions. Every position has the weight D, as
/// `to_tsvector` gives it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TsVector {
    pub(crate) entries: Vec<(String, Vec<u16>)>,
}

impl TsVector {
    pub fn new(text: &str) -> Self {
        let mut words = words(text);
        words.sort();
        let mut entries: Vec<(String, Vec<u16>)> = Vec::new();
        for (lexeme, position) in words {
            let position = position.min(POSITION_LIMIT - 1) as u16;
            match entries.last_mut() {
                Some((last, positions)) if *last == lexeme => {
                    if positions.len() < POSITIONS_PER_LEXEME
                        && positions.last().is_some_and(|&p| p != position)
                    {
                        positions.push(position);
                    }
                }
                _ => entries.push((lexeme, vec![position])),
            }
        }
        TsVector { entries }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The entries `lexeme` finds: itself, or with `prefix` every one that starts with it.
    pub(crate) fn find(&self, lexeme: &str, prefix: bool) -> std::ops::Range<usize> {
        let start = self.entries.partition_point(|(e, _)| e.as_str() < lexeme);
        let mut end = start;
        while let Some((entry, _)) = self.entries.get(end) {
            if entry != lexeme && !(prefix && entry.starts_with(lexeme)) {
                break;
            }
            end += 1;
        }
        start..end
    }
}

pub(crate) fn quoted(lexeme: &str, out: &mut String) {
    out.push('\'');
    for c in lexeme.chars() {
        if matches!(c, '\'' | '\\') {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
}

/// As Postgres prints it: `'jane':1 'smith':2,5`.
impl std::fmt::Display for TsVector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut out = String::new();
        for (index, (lexeme, positions)) in self.entries.iter().enumerate() {
            if index > 0 {
                out.push(' ');
            }
            quoted(lexeme, &mut out);
            for (index, position) in positions.iter().enumerate() {
                out.push(if index == 0 { ':' } else { ',' });
                out.push_str(&position.to_string());
            }
        }
        f.write_str(&out)
    }
}
