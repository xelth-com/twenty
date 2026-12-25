//! The default text-search parser of PostgreSQL 16 (`src/backend/tsearch/wparser_def.c`, `TParserGet`), over characters
//! instead of bytes. The rules of its states are `states.rs`. Licence of the original: `data/POSTGRESQL-LICENSE`.
//!
//! Portions Copyright (c) 1996-2023, PostgreSQL Global Development Group
//! Portions Copyright (c) 1994, The Regents of the University of California

use crate::letters::{is_alnum, is_alpha, is_digit, is_space, is_special};
use crate::states::{rules, State};

/// The kinds of token, in the original's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    AsciiWord,
    Word,
    NumWord,
    Email,
    Url,
    Host,
    Scientific,
    VersionNumber,
    NumPartHword,
    PartHword,
    AsciiPartHword,
    Space,
    Tag,
    Protocol,
    NumHword,
    AsciiHword,
    Hword,
    UrlPath,
    FilePath,
    Decimal,
    SignedInt,
    UnsignedInt,
    XmlEntity,
}

impl Token {
    /// Whether the configuration `simple` gives the token to its dictionary (it leaves these four out).
    pub fn is_indexed(self) -> bool {
        !matches!(
            self,
            Token::Space | Token::Tag | Token::Protocol | Token::XmlEntity
        )
    }
}

/// What the current character is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Any,
    Eof,
    Is(char),
    Alnum,
    NotAlnum,
    Alpha,
    Digit,
    Xdigit,
    Space,
    AsciiLetter,
    UrlChar,
    Special,
    StopHost,
    Ignore,
    Host,
    UrlPath,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flags(u8);

impl Flags {
    pub const NEXT: Flags = Flags(0);
    pub const BINGO: Flags = Flags(1);
    pub const POP: Flags = Flags(2);
    pub const PUSH: Flags = Flags(4);
    pub const RERUN: Flags = Flags(8);
    pub const CLEAR: Flags = Flags(16);
    pub const MERGE: Flags = Flags(32);
    pub const CLRALL: Flags = Flags(64);

    pub const fn and(self, other: Flags) -> Flags {
        Flags(self.0 | other.0)
    }
    fn has(self, other: Flags) -> bool {
        self.0 & other.0 != 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Special {
    None,
    Tags,
    FileUrl,
    Hyphen,
    VerVersion,
}

pub struct Rule {
    pub class: Class,
    pub flags: Flags,
    pub to: Option<State>,
    pub token: Option<Token>,
    pub special: Special,
}

#[derive(Clone, Copy)]
struct Position {
    /// Index into the parser's text.
    at: usize,
    /// Length of the token so far.
    length: usize,
    state: State,
    /// The rule that pushed: after a pop, the next rule is tried.
    pushed_at: Option<usize>,
}

pub struct Parser<'t> {
    text: &'t [char],
    /// The last one is the current position.
    stack: Vec<Position>,
    ignore: bool,
    want_host: bool,
}

impl<'t> Parser<'t> {
    pub fn new(text: &'t [char]) -> Self {
        Parser {
            text,
            stack: vec![Position {
                at: 0,
                length: 0,
                state: State::Base,
                pushed_at: None,
            }],
            ignore: false,
            want_host: false,
        }
    }

    fn top(&mut self) -> &mut Position {
        self.stack.last_mut().expect("a position")
    }

    fn is_url_char(c: char) -> bool {
        c > ' '
            && c < '\u{7F}'
            && !matches!(c, '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}')
    }

    /// Takes in what a parser started at the current position finds, when it is a token of `wanted`.
    fn absorbs(&mut self, wanted: Token) -> bool {
        let at = self.top().at;
        let mut inner = Parser::new(&self.text[at..]);
        if wanted == Token::Host {
            inner.want_host = true;
        } else {
            let first = inner.stack[0];
            inner.stack.push(Position {
                state: State::InURLPathFirst,
                ..first
            });
        }
        match inner.next_token() {
            Some((token, _, length)) if token == wanted => {
                let top = self.top();
                top.at += length;
                top.length += length;
                true
            }
            _ => false,
        }
    }

    fn matches(&mut self, class: Class) -> bool {
        let at = self.top().at;
        let c = self.text.get(at).copied();
        let is = |test: fn(char) -> bool| c.is_some_and(test);
        match class {
            Class::Any => true,
            Class::Eof => c.is_none(),
            Class::Is(wanted) => c == Some(wanted),
            Class::Alnum => is(is_alnum),
            Class::NotAlnum => !is(is_alnum),
            Class::Alpha => is(is_alpha),
            Class::Digit => is(is_digit),
            Class::Xdigit => is(|c| c.is_ascii_hexdigit()),
            Class::Space => is(is_space),
            Class::AsciiLetter => is(|c| c.is_ascii_alphabetic()),
            Class::UrlChar => is(Self::is_url_char),
            Class::Special => c.is_none_or(is_special),
            Class::StopHost => std::mem::take(&mut self.want_host),
            Class::Ignore => self.ignore,
            Class::Host => self.absorbs(Token::Host),
            Class::UrlPath => self.absorbs(Token::UrlPath),
        }
    }

    fn run_special(&mut self, special: Special, start: usize) {
        let Position { length, .. } = *self.top();
        match special {
            Special::None => {}
            Special::Tags => {
                let name: String = self.text[start..start + length.min(9)]
                    .iter()
                    .collect::<String>()
                    .to_ascii_lowercase();
                match (length, name.as_str()) {
                    (8, "</script") | (7, "</style") => self.ignore = false,
                    (7, "<script") | (6, "<style") => self.ignore = true,
                    _ => {}
                }
            }
            Special::FileUrl => {
                self.want_host = true;
                self.top().at -= length;
            }
            Special::Hyphen => self.top().at -= length,
            Special::VerVersion => {
                let top = self.top();
                top.at -= length;
                top.length = 0;
            }
        }
    }

    /// The next token: its kind, where it starts and its length, in characters.
    pub fn next_token(&mut self) -> Option<(Token, usize, usize)> {
        let start = self.top().at;
        if start >= self.text.len() {
            return None;
        }
        self.top().pushed_at = None;
        loop {
            let position = *self.top();
            let rules = rules(position.state);
            let mut index = match self.top().pushed_at.take() {
                Some(pushed) => pushed + 1,
                None => 0,
            };
            while !self.matches(rules[index].class) {
                index += 1;
            }
            let rule = &rules[index];
            let has_character = self.top().at < self.text.len();
            self.run_special(rule.special, start);

            let mut found = None;
            if rule.flags.has(Flags::BINGO) {
                let length = std::mem::take(&mut self.top().length);
                found = rule.token.map(|token| (token, start, length));
            }
            if rule.flags.has(Flags::POP) {
                self.stack.pop();
            } else if rule.flags.has(Flags::PUSH) {
                self.top().pushed_at = Some(index);
                let copy = Position {
                    pushed_at: None,
                    ..*self.top()
                };
                self.stack.push(copy);
            } else if rule.flags.has(Flags::CLEAR) {
                let below = self.stack.len() - 2;
                self.stack.remove(below);
            } else if rule.flags.has(Flags::CLRALL) {
                let top = *self.top();
                self.stack.clear();
                self.stack.push(top);
            } else if rule.flags.has(Flags::MERGE) {
                let merged = self.stack.pop().expect("a position");
                let top = self.top();
                top.at = merged.at;
                top.length = merged.length;
            }
            if let Some(to) = rule.to {
                self.top().state = to;
            }
            if found.is_some() {
                return found;
            }
            if self.top().at >= self.text.len() && !rule.flags.has(Flags::RERUN) {
                return None;
            }
            if rule.flags.has(Flags::RERUN.and(Flags::POP)) {
                continue;
            }
            if has_character {
                let top = self.top();
                top.at += 1;
                top.length += 1;
            }
        }
    }
}
