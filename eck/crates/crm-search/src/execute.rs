//! Whether a query matches (`TS_execute` of PostgreSQL 16, `src/backend/utils/adt/tsvector_op.c`). A vector here always
//! has positions, so the original's third answer, "maybe", never comes up. Licence of the original:
//! `data/POSTGRESQL-LICENSE`.
//!
//! Portions Copyright (c) 1996-2023, PostgreSQL Global Development Group
//! Portions Copyright (c) 1994, The Regents of the University of California

use crate::query::{Item, Operator, TsQuery};
use crate::vector::TsVector;

/// Every position of a vector of `to_tsvector` has the weight D.
pub(crate) const WEIGHT_D: u8 = 1;

/// Where the words of a query are: asked by the index of the item in the query.
pub(crate) trait Operands {
    fn found(&self, item: usize) -> bool;
    /// Ascending, without repetition; empty when not found.
    fn positions(&self, item: usize) -> Vec<u16>;
}

/// The positions at which a part of a phrase ends, or with `negated` the ones at which it does not.
#[derive(Default)]
struct Places {
    positions: Vec<i32>,
    negated: bool,
    width: i32,
}

#[derive(Clone, Copy)]
struct Keep {
    left_only: bool,
    right_only: bool,
    both: bool,
}

fn merge(left: &Places, right: &Places, keep: Keep, left_by: i32, right_by: i32) -> Vec<i32> {
    let (mut l, mut r) = (0, 0);
    let mut out = Vec::new();
    loop {
        let left_position = left.positions.get(l).map(|p| p + left_by);
        let right_position = right.positions.get(r).map(|p| p + right_by);
        let (position, kept) = match (left_position, right_position) {
            (None, None) => return out,
            (Some(a), Some(b)) if a == b => {
                l += 1;
                r += 1;
                (b, keep.both)
            }
            (Some(a), b) if b.is_none_or(|b| a < b) => {
                l += 1;
                (a, keep.left_only)
            }
            (_, Some(b)) => {
                r += 1;
                (b, keep.right_only)
            }
            (Some(a), None) => {
                l += 1;
                (a, keep.left_only)
            }
        };
        if kept && position > 0 {
            out.push(position);
        }
    }
}

/// `None` is no match.
fn phrase(items: &[Item], at: usize, operands: &dyn Operands) -> Option<Places> {
    let (operator, left) = match &items[at] {
        Item::Operator { operator, left } => (*operator, *left),
        _ => {
            let positions = operands.positions(at);
            return (!positions.is_empty()).then(|| Places {
                positions: positions.into_iter().map(i32::from).collect(),
                ..Places::default()
            });
        }
    };
    if operator == Operator::Not {
        return match phrase(items, at + 1, operands) {
            None => Some(Places {
                negated: true,
                ..Places::default()
            }),
            Some(places) if places.positions.is_empty() => None,
            Some(places) => Some(Places {
                negated: !places.negated,
                ..places
            }),
        };
    }
    let left = phrase(items, at + left, operands);
    if operator != Operator::Or && left.is_none() {
        return None;
    }
    let right = phrase(items, at + 1, operands);
    if left.is_none() && right.is_none() || operator != Operator::Or && right.is_none() {
        return None;
    }
    let left = left.unwrap_or_default();
    let right = right.unwrap_or_default();
    let (left_by, right_by, width) = match operator {
        Operator::Phrase(distance) => {
            let distance = i32::from(distance);
            (
                distance + right.width,
                0,
                distance + left.width + right.width,
            )
        }
        _ => {
            let width = left.width.max(right.width);
            (width - left.width, width - right.width, width)
        }
    };
    let keep = |left_only, right_only, both| Keep {
        left_only,
        right_only,
        both,
    };
    // a negated side holds the positions it is *not* at, so each case is one of the set operations
    let (kept, negated) = match (operator == Operator::Or, left.negated, right.negated) {
        (false, true, true) => (keep(true, true, true), true),
        (false, true, false) => (keep(false, true, false), false),
        (false, false, true) => (keep(true, false, false), false),
        (false, false, false) => (keep(false, false, true), false),
        (true, true, true) => (keep(false, false, true), true),
        (true, true, false) => (keep(true, false, false), true),
        (true, false, true) => (keep(false, true, false), true),
        (true, false, false) => (keep(true, true, true), false),
    };
    let positions = merge(&left, &right, kept, left_by, right_by);
    (negated || !positions.is_empty()).then_some(Places {
        positions,
        negated,
        width,
    })
}

pub(crate) fn matches(items: &[Item], at: usize, operands: &dyn Operands) -> bool {
    match &items[at] {
        Item::Operator { operator, left } => match operator {
            Operator::Not => !matches(items, at + 1, operands),
            Operator::And => {
                matches(items, at + left, operands) && matches(items, at + 1, operands)
            }
            Operator::Or => matches(items, at + left, operands) || matches(items, at + 1, operands),
            Operator::Phrase(_) => phrase(items, at, operands).is_some(),
        },
        _ => operands.found(at),
    }
}

struct InVector<'a> {
    vector: &'a TsVector,
    query: &'a TsQuery,
}

impl Operands for InVector<'_> {
    fn found(&self, item: usize) -> bool {
        match &self.query.items[item] {
            Item::Word {
                lexeme,
                weight,
                prefix,
            } => {
                (*weight == 0 || weight & WEIGHT_D != 0)
                    && !self.vector.find(lexeme, *prefix).is_empty()
            }
            _ => false,
        }
    }
    fn positions(&self, item: usize) -> Vec<u16> {
        let Item::Word { lexeme, prefix, .. } = &self.query.items[item] else {
            return Vec::new();
        };
        if !self.found(item) {
            return Vec::new();
        }
        let mut out: Vec<u16> = self.vector.entries[self.vector.find(lexeme, *prefix)]
            .iter()
            .flat_map(|(_, positions)| positions.iter().copied())
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

impl TsVector {
    /// `vector @@ query`
    pub fn matches(&self, query: &TsQuery) -> bool {
        !query.is_empty()
            && matches(
                &query.items,
                0,
                &InVector {
                    vector: self,
                    query,
                },
            )
    }
}
