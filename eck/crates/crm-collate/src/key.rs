//! The key builder: a text becomes four sequences of weights (one per level) and the
//! text's own bytes, written one after the other so that a plain byte comparison of two
//! keys is the order Postgres gives the two texts.
//!
//! How the four sequences are formed is the content of `docs/notes/text-collation.md`;
//! in short:
//!
//! * the text is cut into elements: the longest collating element that matches, else one
//!   code point; a code point the table does not list is one element *per UTF-8 byte*,
//!   each ignorable at levels 1 to 3 and carrying the level-4 weight of U+0001;
//! * level 1 and level 3 are the weights of the elements, in order, `IGNORE` skipped;
//! * level 4 is `forward,position`: each weight is preceded in the comparison by the
//!   number of ignored elements before it (plus one), a smaller number sorting first;
//! * level 2 is read in "backward runs", see [`level2`].

use crate::table::{Entry, Table};
use crate::NotCovered;
use std::collections::HashMap;

/// A table plus the indexes the key builder needs.
pub struct Loaded {
    pub table: Table,
    /// The level-4 weight list of an unlisted byte.
    unlisted: [u32; 1],
    /// Code points below 128 -> entry index, `u32::MAX` if none.
    ascii: [u32; 128],
    /// First code point of a collating element -> its contractions, longest first.
    contractions: HashMap<u32, Vec<(Vec<u32>, u32)>>,
}

impl Loaded {
    pub fn new(table: Table) -> Loaded {
        let mut ascii = [u32::MAX; 128];
        for &(cp, e) in table.chars.iter().take_while(|&&(cp, _)| cp < 128) {
            ascii[cp as usize] = e;
        }
        let mut contractions: HashMap<u32, Vec<(Vec<u32>, u32)>> = HashMap::new();
        for (seq, e) in &table.contractions {
            contractions
                .entry(seq[0])
                .or_default()
                .push((seq.clone(), *e));
        }
        for v in contractions.values_mut() {
            v.sort_by_key(|c| std::cmp::Reverse(c.0.len()));
        }
        let unlisted = [table.unlisted];
        Loaded {
            table,
            unlisted,
            ascii,
            contractions,
        }
    }
}

/// One element of a text: its four weight lists and whether it is read backward at level 2.
#[derive(Clone, Copy)]
struct El<'a> {
    w: [&'a [u32]; 4],
    backward: bool,
}

impl<'a> El<'a> {
    fn of(e: &'a Entry) -> El<'a> {
        El {
            w: [&e.weights[0], &e.weights[1], &e.weights[2], &e.weights[3]],
            backward: e.backward,
        }
    }
}

const NONE: &[u32] = &[];

fn elements<'a>(l: &'a Loaded, text: &str, out: &mut Vec<El<'a>>) -> Result<(), NotCovered> {
    let cps: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < cps.len() {
        let c = cps[i];
        if c == '\0' {
            return Err(NotCovered {
                reason: "U+0000 cannot be in a Postgres text",
                at: c,
            });
        }
        let cp = c as u32;
        if let Some(list) = l.contractions.get(&cp) {
            if let Some((seq, e)) = list.iter().find(|(seq, _)| {
                seq.len() <= cps.len() - i
                    && seq.iter().zip(&cps[i..]).all(|(&a, &b)| a == b as u32)
            }) {
                out.push(El::of(&l.table.entries[*e as usize]));
                i += seq.len();
                continue;
            }
        }
        let entry = if cp < 128 {
            let e = l.ascii[cp as usize];
            (e != u32::MAX).then_some(e)
        } else {
            l.table
                .chars
                .binary_search_by_key(&cp, |&(x, _)| x)
                .ok()
                .map(|k| l.table.chars[k].1)
        };
        match entry {
            Some(e) => out.push(El::of(&l.table.entries[e as usize])),
            None => {
                // not listed: every UTF-8 byte is an element of its own
                for _ in 0..c.len_utf8() {
                    out.push(El {
                        w: [NONE, NONE, NONE, &l.unlisted],
                        backward: true,
                    });
                }
            }
        }
        i += 1;
    }
    Ok(())
}

/// Order-preserving encoding of an integer `n >= 1`: no encoding is a prefix of another,
/// the first byte is never 0, and a larger number is a larger byte string.
fn put_ordered(out: &mut Vec<u8>, n: u64) {
    debug_assert!(n >= 1);
    const B1: u64 = 0x80; // 1 byte covers 1..0x7F
    const B2: u64 = B1 + 0x4000; // 2 bytes: first byte 0x80..=0xBF
    const B3: u64 = B2 + 0x20_0000; // 3 bytes: first byte 0xC0..=0xDF
    const B4: u64 = B3 + 0x1000_0000; // 4 bytes: first byte 0xE0..=0xEF
    if n < B1 {
        out.push(n as u8);
    } else if n < B2 {
        let m = n - B1;
        out.extend_from_slice(&[0x80 | (m >> 8) as u8, m as u8]);
    } else if n < B3 {
        let m = n - B2;
        out.extend_from_slice(&[0xC0 | (m >> 16) as u8, (m >> 8) as u8, m as u8]);
    } else if n < B4 {
        let m = n - B3;
        out.extend_from_slice(&[
            0xE0 | (m >> 24) as u8,
            (m >> 16) as u8,
            (m >> 8) as u8,
            m as u8,
        ]);
    } else {
        out.push(0xF0);
        out.extend_from_slice(&(n - B4).to_be_bytes());
    }
}

/// Level 4 is `forward,position`: an element's weight is compared after the number of
/// ignored elements in front of it. That pair is one number, `(ignored) * STRIDE + weight`.
const STRIDE: u64 = 1 << 20;

/// Level 2.
///
/// Elements of a section that is read `backward` at level 2 (digits, symbols, marks,
/// punctuation, spaces: the `<SPECIAL>` section) form *runs*; any other element ends the
/// run before it. A run is written out in reverse. Two quirks of how the reference reads
/// it, each found by asking Postgres (see the notes):
///
/// * the first element of a run that has no level-2 weight takes no part in it;
/// * when the run is ended by another element, the second element read from the end
///   of the run is lost, and so many more as there are *forward elements without a
///   level-2 weight* (CJK ideographs) counted since the last forward element with one;
///   a run that is ended by the end of the text loses only those extra elements.
fn level2(els: &[El<'_>], out: &mut Vec<u8>) {
    fn flush(run: &[El<'_>], ended_by_element: bool, extra: usize, out: &mut Vec<u8>) {
        let start = run
            .iter()
            .position(|e| !e.w[1].is_empty())
            .unwrap_or(run.len());
        let lost = extra + usize::from(ended_by_element);
        for (k, e) in run[start..].iter().rev().enumerate() {
            if !(k >= 1 && k <= lost) {
                for &w in e.w[1] {
                    put_ordered(out, u64::from(w));
                }
            }
        }
    }
    let mut run_start: Option<usize> = None;
    let mut extra = 0usize;
    for (i, e) in els.iter().enumerate() {
        if e.backward {
            run_start.get_or_insert(i);
        } else if e.w[1].is_empty() {
            match run_start.take() {
                Some(s) => {
                    flush(&els[s..i], true, extra, out);
                    extra = 0;
                }
                None => extra += 1,
            }
        } else {
            if let Some(s) = run_start.take() {
                flush(&els[s..i], true, extra, out);
            }
            for &w in e.w[1] {
                put_ordered(out, u64::from(w));
            }
            extra = 0;
        }
    }
    if let Some(s) = run_start {
        flush(&els[s..], false, extra, out);
    }
}

/// Appends the key of `text` to `out`.
pub fn build(l: &Loaded, text: &str, out: &mut Vec<u8>) -> Result<(), NotCovered> {
    // The elements borrow the table, so the vector is local; it is small.
    let mut els: Vec<El<'_>> = Vec::with_capacity(text.len() + 1);
    elements(l, text, &mut els)?;
    // level 1
    for e in &els {
        for &w in e.w[0] {
            put_ordered(out, u64::from(w));
        }
    }
    out.push(0);
    // level 2
    level2(&els, out);
    out.push(0);
    // level 3
    for e in &els {
        for &w in e.w[2] {
            put_ordered(out, u64::from(w));
        }
    }
    out.push(0);
    // level 4
    let mut ignored = 0u64;
    for e in &els {
        if e.w[3].is_empty() {
            ignored += 1;
        } else {
            for (k, &w) in e.w[3].iter().enumerate() {
                let n = if k == 0 {
                    ignored * STRIDE + u64::from(w)
                } else {
                    u64::from(w)
                };
                put_ordered(out, n);
            }
            ignored = 0;
        }
    }
    out.push(0);
    // the tie: the text's own bytes
    out.extend_from_slice(text.as_bytes());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::put_ordered;

    fn enc(n: u64) -> Vec<u8> {
        let mut v = Vec::new();
        put_ordered(&mut v, n);
        v
    }

    #[test]
    fn put_ordered_keeps_the_order_and_is_prefix_free() {
        let mut numbers: Vec<u64> = (1..300).collect();
        for shift in 8..60 {
            for d in [-2i64, -1, 0, 1, 2] {
                let n = (1i64 << shift) + d;
                if n >= 1 {
                    numbers.push(n as u64);
                }
            }
        }
        numbers.push(0x80 + 0x4000 - 1);
        numbers.push(0x80 + 0x4000);
        numbers.push(0x80 + 0x4000 + 0x20_0000);
        numbers.push(0x80 + 0x4000 + 0x20_0000 + 0x1000_0000);
        numbers.push(u64::MAX);
        numbers.sort_unstable();
        numbers.dedup();
        for w in numbers.windows(2) {
            let (a, b) = (enc(w[0]), enc(w[1]));
            assert!(a < b, "{} {:?} vs {} {:?}", w[0], a, w[1], b);
            assert!(!b.starts_with(&a), "{} is a prefix of {}", w[0], w[1]);
            assert!(a[0] != 0);
        }
    }
}
