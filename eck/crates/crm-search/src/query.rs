//! `to_tsquery('simple', text)` of PostgreSQL 16 (`src/backend/utils/adt/tsquery.c`, `tsvector_parser.c`,
//! `tsquery_cleanup.c`, `src/backend/tsearch/to_tsany.c`). Licence of the original: `data/POSTGRESQL-LICENSE`.
//!
//! Portions Copyright (c) 1996-2023, PostgreSQL Global Development Group
//! Portions Copyright (c) 1994, The Regents of the University of California

use crate::letters::is_space;
use crate::vector::{quoted, words, POSITION_LIMIT};

/// The most items (words and operators) of a query this crate takes. The reference's own bound is the depth of its stack,
/// which no recording measures; above this the query is refused by name.
pub const QUERY_ITEMS_MAX: usize = 2_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operator {
    Not,
    And,
    Or,
    Phrase(i16),
}

impl Operator {
    fn priority(self) -> u8 {
        match self {
            Operator::Or => 1,
            Operator::And => 2,
            Operator::Phrase(_) => 3,
            Operator::Not => 4,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Word {
        lexeme: String,
        /// Bits of the weights A (8) to D (1) the word is restricted to; 0 is any.
        weight: u8,
        prefix: bool,
    },
    /// Its right argument is the next item, its left one is `left` items on (a `Not` has the right one only).
    Operator { operator: Operator, left: usize },
    /// A word with nothing to look for; no query keeps one.
    Stop,
}

/// Why there is no query.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryError {
    /// The reference's Postgres raises an error over the text, with this message (without the text it repeats).
    Postgres(&'static str),
    /// More items than [`QUERY_ITEMS_MAX`], or brackets as deep.
    TooLong,
}

const SYNTAX: QueryError = QueryError::Postgres("syntax error in tsquery");

/// A query in the original's form: a tree written operator first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TsQuery {
    pub(crate) items: Vec<Item>,
}

/// The original's stack of operators in one bracket.
const OPERATOR_STACK: usize = 32;
const BRACKETS_MAX: usize = 500;

enum Lexed {
    End,
    Word {
        text: String,
        weight: u8,
        prefix: bool,
    },
    Operator(Operator),
    Open,
    Close,
}

#[derive(PartialEq)]
enum Waiting {
    FirstOperand,
    Operand,
    Operator,
}

struct Reader {
    text: Vec<char>,
    at: usize,
    brackets: usize,
    waiting: Waiting,
    /// The items in the order they are finished; the query is this list backwards.
    pushed: Vec<Item>,
}

fn is_operator(c: char) -> bool {
    matches!(c, '!' | '&' | '|' | '(' | ')' | '<')
}

impl Reader {
    fn peek(&self) -> Option<char> {
        self.text.get(self.at).copied()
    }

    /// One operand's text (`gettoken_tsvector`): a run up to a space, an operator or a colon, or a text in quotes.
    fn operand(&mut self) -> Result<Option<String>, QueryError> {
        #[derive(Clone, Copy)]
        enum Within {
            Start,
            Word,
            Quotes,
            /// Just after a quote inside quotes: another one is a quote of the text, anything else the end.
            Quote,
        }
        const UNESCAPED: QueryError = QueryError::Postgres("there is no escaped character");
        let mut word = String::new();
        let mut within = Within::Start;
        loop {
            let c = self.peek();
            let mut escaped = |reader: &mut Self| {
                reader.at += 1;
                reader.peek().map(|c| word.push(c)).ok_or(UNESCAPED)
            };
            match (within, c) {
                (Within::Start, None) => return Ok(None),
                (Within::Start, Some('\'')) => within = Within::Quotes,
                (Within::Start, Some('\\')) => {
                    escaped(self)?;
                    within = Within::Word;
                }
                (Within::Start, Some(c)) if is_operator(c) => return Err(SYNTAX),
                (Within::Start, Some(c)) if is_space(c) => {}
                (Within::Start, Some(c)) => {
                    word.push(c);
                    within = Within::Word;
                }
                (Within::Word, Some('\\')) => escaped(self)?,
                (Within::Word, Some(c)) if c != ':' && !is_space(c) && !is_operator(c) => {
                    word.push(c)
                }
                (Within::Word, _) => return Ok(Some(word)),
                (Within::Quotes, None) => return Err(SYNTAX),
                (Within::Quotes, Some('\'')) => within = Within::Quote,
                (Within::Quotes, Some('\\')) => escaped(self)?,
                (Within::Quotes, Some(c)) => word.push(c),
                (Within::Quote, Some('\'')) => {
                    word.push('\'');
                    within = Within::Quotes;
                }
                (Within::Quote, _) if word.is_empty() => return Err(SYNTAX),
                (Within::Quote, _) => return Ok(Some(word)),
            }
            self.at += 1;
        }
    }

    /// `:AB*` after an operand: the weights and the mark of a prefix.
    fn modifiers(&mut self) -> (u8, bool) {
        let (mut weight, mut prefix) = (0, false);
        if self.peek() == Some(':') {
            self.at += 1;
            while let Some(c) = self.peek() {
                match c {
                    'a' | 'A' => weight |= 8,
                    'b' | 'B' => weight |= 4,
                    'c' | 'C' => weight |= 2,
                    'd' | 'D' => weight |= 1,
                    '*' => prefix = true,
                    _ => break,
                }
                self.at += 1;
            }
        }
        (weight, prefix)
    }

    /// `<->` or `<N>`, which only counts when something follows it.
    fn phrase_operator(&mut self) -> Result<Option<Operator>, QueryError> {
        let mut at = self.at;
        if self.text.get(at) != Some(&'<') {
            return Ok(None);
        }
        at += 1;
        let mut distance: i64 = 1;
        if self.text.get(at) == Some(&'-') {
            at += 1;
        } else {
            let digits: String = self.text[at..]
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if digits.is_empty() {
                return Ok(None);
            }
            at += digits.len();
            distance = match digits.parse::<i64>() {
                Ok(n) if n <= POSITION_LIMIT as i64 => n,
                _ => return Err(QueryError::Postgres(
                    "distance in phrase operator must be an integer value between zero and 16384 inclusive",
                )),
            };
        }
        if self.text.get(at) != Some(&'>') || at + 1 >= self.text.len() {
            return Ok(None);
        }
        self.at = at + 1;
        Ok(Some(Operator::Phrase(distance as i16)))
    }

    fn next(&mut self) -> Result<Lexed, QueryError> {
        loop {
            let c = self.peek();
            if self.waiting != Waiting::Operator {
                match c {
                    Some('!') => {
                        self.at += 1;
                        self.waiting = Waiting::Operand;
                        return Ok(Lexed::Operator(Operator::Not));
                    }
                    Some('(') => {
                        self.at += 1;
                        self.waiting = Waiting::Operand;
                        self.brackets += 1;
                        return Ok(Lexed::Open);
                    }
                    Some(':') => return Err(SYNTAX),
                    Some(c) if is_space(c) => {}
                    _ => {
                        return match self.operand()? {
                            Some(text) => {
                                let (weight, prefix) = self.modifiers();
                                self.waiting = Waiting::Operator;
                                Ok(Lexed::Word {
                                    text,
                                    weight,
                                    prefix,
                                })
                            }
                            None if self.waiting == Waiting::FirstOperand => Ok(Lexed::End),
                            None => Err(QueryError::Postgres("no operand in tsquery")),
                        };
                    }
                }
            } else {
                let simple = match c {
                    Some('&') => Some(Operator::And),
                    Some('|') => Some(Operator::Or),
                    _ => None,
                };
                if simple.is_some() {
                    self.at += 1;
                }
                let operator = match simple {
                    Some(operator) => Some(operator),
                    None => self.phrase_operator()?,
                };
                if let Some(operator) = operator {
                    self.waiting = Waiting::Operand;
                    return Ok(Lexed::Operator(operator));
                }
                match c {
                    Some(')') => {
                        self.at += 1;
                        if self.brackets == 0 {
                            return Err(SYNTAX);
                        }
                        self.brackets -= 1;
                        return Ok(Lexed::Close);
                    }
                    None if self.brackets == 0 => return Ok(Lexed::End),
                    Some(c) if is_space(c) => {}
                    _ => return Err(SYNTAX),
                }
            }
            self.at += 1;
        }
    }

    fn push(&mut self, item: Item) -> Result<(), QueryError> {
        if self.pushed.len() >= QUERY_ITEMS_MAX {
            return Err(QueryError::TooLong);
        }
        self.pushed.push(item);
        Ok(())
    }

    fn push_operator(&mut self, operator: Operator) -> Result<(), QueryError> {
        self.push(Item::Operator { operator, left: 0 })
    }

    /// The words of one operand, one after the other (`pushval_morph`). A place without a word is a stop.
    fn push_words(&mut self, text: &str, weight: u8, prefix: bool) -> Result<(), QueryError> {
        let words = words(text);
        if words.is_empty() {
            return self.push(Item::Stop);
        }
        let mut place = 0;
        let mut count = 0;
        for (lexeme, position) in words {
            while place > 0 && place + 1 < position {
                self.push(Item::Stop)?;
                self.push_operator(Operator::Phrase(1))?;
                place += 1;
            }
            place = position;
            self.push(Item::Word {
                lexeme,
                weight,
                prefix,
            })?;
            if count > 0 {
                self.push_operator(Operator::Phrase(1))?;
            }
            count += 1;
        }
        Ok(())
    }

    fn unstack(&mut self, stack: &mut Vec<Operator>, before: Operator) -> Result<(), QueryError> {
        while let Some(&top) = stack.last() {
            let keeps = if before == Operator::Not {
                before.priority() >= top.priority()
            } else {
                before.priority() > top.priority()
            };
            if keeps {
                break;
            }
            stack.pop();
            self.push_operator(top)?;
        }
        Ok(())
    }

    fn read(&mut self, depth: usize) -> Result<(), QueryError> {
        if depth > BRACKETS_MAX {
            return Err(QueryError::TooLong);
        }
        let mut stack = Vec::new();
        loop {
            match self.next()? {
                Lexed::End | Lexed::Close => return self.unstack(&mut stack, Operator::Or),
                Lexed::Word {
                    text,
                    weight,
                    prefix,
                } => self.push_words(&text, weight, prefix)?,
                Lexed::Operator(operator) => {
                    self.unstack(&mut stack, operator)?;
                    if stack.len() >= OPERATOR_STACK {
                        return Err(QueryError::Postgres("tsquery is too complex"));
                    }
                    stack.push(operator);
                }
                Lexed::Open => self.read(depth + 1)?,
            }
        }
    }
}

/// Fills in where the left arguments are; returns the item after the tree at `at`.
fn link(items: &mut [Item], at: usize) -> usize {
    let Item::Operator { operator, .. } = items[at] else {
        return at + 1;
    };
    let after_right = link(items, at + 1);
    if operator == Operator::Not {
        return after_right;
    }
    if let Item::Operator { left, .. } = &mut items[at] {
        *left = after_right - at;
    }
    link(items, after_right)
}

/// The tree at `at` without its stops, and what their going adds to the distance of a phrase operator on its left and on
/// its right (`clean_stopword_intree`).
fn without_stops(items: &[Item], at: usize) -> (Option<Vec<Item>>, i32, i32) {
    let (operator, left) = match &items[at] {
        Item::Stop => return (None, 0, 0),
        word @ Item::Word { .. } => return (Some(vec![word.clone()]), 0, 0),
        Item::Operator { operator, left } => (*operator, *left),
    };
    let joined = |operator: Operator, right: Vec<Item>, left: Option<Vec<Item>>| {
        let mut out = vec![Item::Operator {
            operator,
            left: right.len() + 1,
        }];
        out.extend(right);
        out.extend(left.into_iter().flatten());
        out
    };
    if operator == Operator::Not {
        let (right, before, after) = without_stops(items, at + 1);
        return (
            right.map(|right| joined(operator, right, None)),
            before,
            after,
        );
    }
    let (left, left_before, left_after) = without_stops(items, at + left);
    let (right, right_before, right_after) = without_stops(items, at + 1);
    let distance = match operator {
        Operator::Phrase(distance) => Some(i32::from(distance)),
        _ => None,
    };
    match (left, right, distance) {
        (None, None, Some(distance)) => {
            let sum = left_before + distance + right_before;
            (None, sum, sum)
        }
        (None, None, None) => {
            let larger = left_before.max(right_before);
            (None, larger, larger)
        }
        (None, right, Some(distance)) => {
            (right, left_before + distance + right_before, right_after)
        }
        (None, right, None) => (right, right_before, right_after),
        (left, None, Some(distance)) => (left, left_before, left_after + distance + right_after),
        (left, None, None) => (left, left_before, left_after),
        (Some(left), Some(right), Some(distance)) => (
            Some(joined(
                Operator::Phrase((distance + left_after + right_before) as i16),
                right,
                Some(left),
            )),
            left_before,
            right_after,
        ),
        (Some(left), Some(right), None) => (Some(joined(operator, right, Some(left))), 0, 0),
    }
}

impl TsQuery {
    /// The query of a text in the query language (`smith:* & jane:*`).
    pub fn new(text: &str) -> Result<TsQuery, QueryError> {
        let mut reader = Reader {
            text: text.chars().collect(),
            at: 0,
            brackets: 0,
            waiting: Waiting::FirstOperand,
            pushed: Vec::new(),
        };
        reader.read(0)?;
        let mut items = reader.pushed;
        items.reverse();
        if items.is_empty() {
            return Ok(TsQuery { items });
        }
        if link(&mut items, 0) != items.len() {
            return Err(SYNTAX);
        }
        if items.contains(&Item::Stop) {
            items = without_stops(&items, 0).0.unwrap_or_default();
        }
        Ok(TsQuery { items })
    }

    /// True for a query with no word in it: it matches nothing.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn write(&self, at: usize, parent: u8, right_of_phrase: bool, out: &mut String) {
        match &self.items[at] {
            Item::Stop => {}
            Item::Word {
                lexeme,
                weight,
                prefix,
            } => {
                quoted(lexeme, out);
                if *weight != 0 || *prefix {
                    out.push(':');
                    if *prefix {
                        out.push('*');
                    }
                    for (bit, letter) in [(8, 'A'), (4, 'B'), (2, 'C'), (1, 'D')] {
                        if weight & bit != 0 {
                            out.push(letter);
                        }
                    }
                }
            }
            Item::Operator {
                operator: Operator::Not,
                ..
            } => {
                let priority = Operator::Not.priority();
                let brackets = priority < parent;
                if brackets {
                    out.push_str("( ");
                }
                out.push('!');
                self.write(at + 1, priority, false, out);
                if brackets {
                    out.push_str(" )");
                }
            }
            Item::Operator { operator, left } => {
                let priority = operator.priority();
                let phrase = matches!(operator, Operator::Phrase(_));
                let brackets = priority < parent || (phrase && right_of_phrase);
                if brackets {
                    out.push_str("( ");
                }
                self.write(at + left, priority, false, out);
                match operator {
                    Operator::Or => out.push_str(" | "),
                    Operator::And => out.push_str(" & "),
                    Operator::Phrase(1) => out.push_str(" <-> "),
                    Operator::Phrase(distance) => out.push_str(&format!(" <{distance}> ")),
                    Operator::Not => {}
                }
                self.write(at + 1, priority, phrase, out);
                if brackets {
                    out.push_str(" )");
                }
            }
        }
    }
}

/// As Postgres prints it: `'jane':* & 'smith':*`.
impl std::fmt::Display for TsQuery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut out = String::new();
        if !self.items.is_empty() {
            self.write(0, 0, false, &mut out);
        }
        f.write_str(&out)
    }
}
