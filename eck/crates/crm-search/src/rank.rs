//! `ts_rank` and `ts_rank_cd` of PostgreSQL 16 with their default weights and no normalization
//! (`src/backend/utils/adt/tsrank.c`). The types of the arithmetic are the original's: a rank is a sum of roundings.
//! Licence of the original: `data/POSTGRESQL-LICENSE`.
//!
//! Portions Copyright (c) 1996-2023, PostgreSQL Global Development Group
//! Portions Copyright (c) 1994, The Regents of the University of California

use crate::execute::{matches, Operands, WEIGHT_D};
use crate::query::{Item, Operator, TsQuery};
use crate::sort::sort;
use crate::vector::{TsVector, POSITION_LIMIT};

/// The weight of a lexeme of class D, the only one `to_tsvector` gives.
const D: f32 = 0.1;

fn word_distance(distance: i32) -> f32 {
    if distance > 100 {
        return 1e-30;
    }
    (1.0 / (1.005 + 0.05 * (f64::from(distance as f32) / 1.5 - 2.0).exp())) as f32
}

/// The query's words in byte order, each once: the word, and whether the one kept looks for a prefix.
fn unique_words(query: &TsQuery) -> Vec<(&str, bool)> {
    let mut words: Vec<(&str, bool)> = query
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Word { lexeme, prefix, .. } => Some((lexeme.as_str(), *prefix)),
            _ => None,
        })
        .collect();
    sort(&mut words, &|a, b| a.0.cmp(b.0));
    words.dedup_by(|a, b| a.0 == b.0);
    words
}

fn rank_or(vector: &TsVector, words: &[(&str, bool)]) -> f32 {
    let mut rank: f32 = 0.0;
    for (word, prefix) in words {
        for (_, positions) in &vector.entries[vector.find(word, *prefix)] {
            let mut sum: f32 = 0.0;
            for place in 1..=positions.len() as i32 {
                sum += D / (place * place) as f32;
            }
            // the heaviest place is the first: every weight is the same
            let heaviest = D;
            rank = (f64::from(rank)
                + f64::from(heaviest + sum - heaviest / 1.0_f32) / 1.644_934_066_85)
                as f32;
        }
    }
    if !words.is_empty() {
        rank /= words.len() as f32;
    }
    rank
}

fn rank_and(vector: &TsVector, words: &[(&str, bool)]) -> f32 {
    if words.len() < 2 {
        return rank_or(vector, words);
    }
    let mut rank: f32 = -1.0;
    // the positions of the last entry each word found: the original keeps only that one
    let mut kept: Vec<Option<&Vec<u16>>> = vec![None; words.len()];
    for (index, (word, prefix)) in words.iter().enumerate() {
        for (_, positions) in &vector.entries[vector.find(word, *prefix)] {
            kept[index] = Some(positions);
            for before in kept[..index].iter().flatten() {
                for position in positions {
                    for other in before.iter() {
                        let distance = (i32::from(*position) - i32::from(*other)).abs();
                        if distance == 0 {
                            continue;
                        }
                        let near = f64::from(D * D * word_distance(distance)).sqrt() as f32;
                        rank = if rank < 0.0 {
                            near
                        } else {
                            (1.0 - (1.0 - f64::from(rank)) * (1.0 - f64::from(near))) as f32
                        };
                    }
                }
            }
        }
    }
    rank
}

/// `ts_rank(vector, query)`
pub fn ts_rank(vector: &TsVector, query: &TsQuery) -> f32 {
    if vector.is_empty() || query.is_empty() {
        return 0.0;
    }
    let words = unique_words(query);
    let rank = match &query.items[0] {
        Item::Operator {
            operator: Operator::And | Operator::Phrase(_),
            ..
        } => rank_and(vector, &words),
        _ => rank_or(vector, &words),
    };
    if rank < 0.0 {
        1e-20
    } else {
        rank
    }
}

/// One place of the text that some words of the query are at.
struct Place {
    position: u16,
    entry: usize,
    items: Vec<usize>,
}

fn places(vector: &TsVector, query: &TsQuery) -> Vec<Place> {
    let mut found: Vec<(u16, usize, usize)> = Vec::new();
    for (index, item) in query.items.iter().enumerate() {
        let Item::Word {
            lexeme,
            weight,
            prefix,
        } = item
        else {
            continue;
        };
        if *weight != 0 && weight & WEIGHT_D == 0 {
            continue;
        }
        for entry in vector.find(lexeme, *prefix) {
            let positions = &vector.entries[entry].1;
            found.extend(positions.iter().map(|&position| (position, entry, index)));
        }
    }
    found.sort_unstable();
    let mut out: Vec<Place> = Vec::new();
    for (position, entry, item) in found {
        match out.last_mut() {
            Some(last) if last.position == position && last.entry == entry => last.items.push(item),
            _ => out.push(Place {
                position,
                entry,
                items: vec![item],
            }),
        }
    }
    out
}

/// The words seen so far, with where; filled upwards or downwards through the text.
struct Seen {
    positions: Vec<Vec<u16>>,
    downwards: bool,
}

impl Seen {
    fn new(items: usize, downwards: bool) -> Self {
        Seen {
            positions: vec![Vec::new(); items],
            downwards,
        }
    }
    fn add(&mut self, place: &Place) {
        for &item in &place.items {
            let positions = &mut self.positions[item];
            if positions.last() != Some(&place.position) {
                positions.push(place.position);
            }
        }
    }
}

impl Operands for Seen {
    fn found(&self, item: usize) -> bool {
        !self.positions[item].is_empty()
    }
    fn positions(&self, item: usize) -> Vec<u16> {
        let mut out = self.positions[item].clone();
        if self.downwards {
            out.reverse();
        }
        out
    }
}

/// The next stretch of places that matches the query, from `from` on: its first and last place, and where to go on.
fn cover(places: &[Place], query: &TsQuery, mut from: usize) -> Option<(usize, usize, usize)> {
    loop {
        let mut seen = Seen::new(query.items.len(), false);
        let last = (from..places.len()).find(|&at| {
            seen.add(&places[at]);
            matches(&query.items, 0, &seen)
        })?;
        let mut seen = Seen::new(query.items.len(), true);
        let first = (from..=last).rev().find(|&at| {
            seen.add(&places[at]);
            matches(&query.items, 0, &seen)
        });
        match first {
            Some(first) => return Some((first, last, first + 1)),
            None => from += 1,
        }
    }
}

/// `ts_rank_cd(vector, query)`
pub fn ts_rank_cd(vector: &TsVector, query: &TsQuery) -> f32 {
    if query.is_empty() {
        return 0.0;
    }
    let places = places(vector, query);
    let inverse = 1.0 / f64::from(D);
    let mut rank = 0.0_f64;
    let mut from = 0;
    while let Some((first, last, next)) = cover(&places, query, from) {
        let mut sum = 0.0_f64;
        for _ in first..=last {
            sum += inverse;
        }
        let density = (last - first + 1) as f64 / sum;
        let between = (last - first) as i32;
        let mut noise =
            i32::from(places[last].position) - i32::from(places[first].position) - between;
        if noise < 0 {
            noise = between / 2;
        }
        rank += density / f64::from(1 + noise);
        from = next;
    }
    rank as f32
}

const _: () = assert!(POSITION_LIMIT <= u16::MAX as usize);
