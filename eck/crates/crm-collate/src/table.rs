//! The compiled collation table: what the key builder reads at run time, and its binary
//! form (`data/glibc-2.41-en_US.bin`).
//!
//! A table maps every code point the source tables give a weight to, and every
//! collating element (a short sequence of code points), to an [`Entry`]: four lists of
//! weights, one per level, plus whether the entry's section is compared backward at
//! level 2. Weights are dense numbers `1..`: at each level a smaller number sorts first.
//! An empty list is `IGNORE`.
//!
//! Binary form (all integers are LEB128 varints unless noted):
//! ```text
//! magic      8 bytes  "CRMCOL\x01\n"
//! unlisted   the level-4 weight an unlisted byte carries
//! n_chars    number of code points that have an entry
//! n_records  number of character records, then the records:
//!   0, delta, entry                 one code point, `delta` after the previous one
//!   1, delta, count, entry          `count` consecutive code points; the entry given is
//!                                   the first, each next one has the level-1 weight + 1
//! n_contractions, then each: len, code points, entry
//! entry:  flags(1 byte: bit 0 = backward at level 2), lens(2 bytes: four nibbles),
//!         then the weights of levels 1..4 one after the other
//! ```

use std::fmt;

/// One character or collating element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The section of the element is compared backward at level 2.
    pub backward: bool,
    /// Weights per level (dense numbers, `1..`); empty is `IGNORE`.
    pub weights: [Vec<u32>; 4],
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Table {
    /// The level-4 weight carried by each UTF-8 byte of a code point the table does not list.
    pub unlisted: u32,
    /// (code point, index into `entries`), sorted by code point.
    pub chars: Vec<(u32, u32)>,
    /// Collating elements: (code points, index into `entries`), sorted by code points.
    pub contractions: Vec<(Vec<u32>, u32)>,
    pub entries: Vec<Entry>,
}

/// The bytes are not a table of this format.
#[derive(Debug)]
pub struct BadTable(pub &'static str);

impl fmt::Display for BadTable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "bad collation table: {}", self.0)
    }
}

impl std::error::Error for BadTable {}

const MAGIC: &[u8; 8] = b"CRMCOL\x01\n";

fn put_varint(out: &mut Vec<u8>, mut n: u64) {
    while n >= 0x80 {
        out.push((n as u8 & 0x7f) | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8, BadTable> {
        let b = *self.bytes.get(self.pos).ok_or(BadTable("truncated"))?;
        self.pos += 1;
        Ok(b)
    }

    fn varint(&mut self) -> Result<u64, BadTable> {
        let mut n = 0u64;
        let mut shift = 0;
        loop {
            let b = self.byte()?;
            if shift > 56 {
                return Err(BadTable("varint too long"));
            }
            n |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Ok(n);
            }
            shift += 7;
        }
    }

    fn u32(&mut self) -> Result<u32, BadTable> {
        u32::try_from(self.varint()?).map_err(|_| BadTable("number out of range"))
    }

    fn entry(&mut self) -> Result<Entry, BadTable> {
        let flags = self.byte()?;
        let lens = [self.byte()?, self.byte()?];
        let counts = [lens[0] & 15, lens[0] >> 4, lens[1] & 15, lens[1] >> 4];
        let mut weights: [Vec<u32>; 4] = Default::default();
        for (l, &n) in counts.iter().enumerate() {
            for _ in 0..n {
                weights[l].push(self.u32()?);
            }
        }
        Ok(Entry {
            backward: flags & 1 != 0,
            weights,
        })
    }
}

fn put_entry(out: &mut Vec<u8>, e: &Entry) {
    out.push(u8::from(e.backward));
    let n: Vec<u8> = e.weights.iter().map(|w| w.len() as u8).collect();
    assert!(n.iter().all(|&x| x <= 15), "a weight list longer than 15");
    out.push(n[0] | (n[1] << 4));
    out.push(n[2] | (n[3] << 4));
    for w in &e.weights {
        for &x in w {
            put_varint(out, u64::from(x));
        }
    }
}

/// Is `b` what follows `a` in a run: the same, with the level-1 weight one more?
fn follows(a: &Entry, b: &Entry) -> bool {
    a.backward == b.backward
        && a.weights[0].len() == 1
        && b.weights[0].len() == 1
        && a.weights[0][0] + 1 == b.weights[0][0]
        && a.weights[1..] == b.weights[1..]
}

impl Table {
    pub fn entry_of(&self, cp: u32) -> Option<&Entry> {
        self.chars
            .binary_search_by_key(&cp, |&(c, _)| c)
            .ok()
            .map(|i| &self.entries[self.chars[i].1 as usize])
    }

    /// The binary form. Entries are written in place, one per code point or contraction,
    /// so `decode(encode(t))` has the entries in the order of the code points.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        put_varint(&mut out, u64::from(self.unlisted));
        put_varint(&mut out, self.chars.len() as u64);
        // group into records
        let mut records: Vec<(usize, usize)> = Vec::new(); // (first index into chars, count)
        let mut i = 0;
        while i < self.chars.len() {
            let mut j = i + 1;
            while j < self.chars.len()
                && self.chars[j].0 == self.chars[j - 1].0 + 1
                && follows(
                    &self.entries[self.chars[j - 1].1 as usize],
                    &self.entries[self.chars[j].1 as usize],
                )
            {
                j += 1;
            }
            records.push((i, j - i));
            i = j;
        }
        put_varint(&mut out, records.len() as u64);
        let mut prev = 0u32;
        for &(first, count) in &records {
            let (cp, e) = self.chars[first];
            if count == 1 {
                out.push(0);
                put_varint(&mut out, u64::from(cp - prev));
            } else {
                out.push(1);
                put_varint(&mut out, u64::from(cp - prev));
                put_varint(&mut out, count as u64);
            }
            put_entry(&mut out, &self.entries[e as usize]);
            prev = self.chars[first + count - 1].0;
        }
        put_varint(&mut out, self.contractions.len() as u64);
        for (seq, e) in &self.contractions {
            put_varint(&mut out, seq.len() as u64);
            for &c in seq {
                put_varint(&mut out, u64::from(c));
            }
            put_entry(&mut out, &self.entries[*e as usize]);
        }
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Table, BadTable> {
        if bytes.len() < MAGIC.len() || &bytes[..MAGIC.len()] != MAGIC {
            return Err(BadTable("wrong magic"));
        }
        let mut r = Reader {
            bytes,
            pos: MAGIC.len(),
        };
        let mut t = Table {
            unlisted: r.u32()?,
            ..Table::default()
        };
        let n_chars = r.u32()? as usize;
        let n_records = r.u32()? as usize;
        t.chars.reserve(n_chars);
        let mut prev = 0u32;
        for _ in 0..n_records {
            let kind = r.byte()?;
            let cp = prev
                .checked_add(r.u32()?)
                .ok_or(BadTable("code point overflow"))?;
            let count = match kind {
                0 => 1,
                1 => r.u32()?,
                _ => return Err(BadTable("unknown record")),
            };
            let mut e = r.entry()?;
            for k in 0..count {
                let idx = t.entries.len() as u32;
                t.entries.push(e.clone());
                t.chars.push((cp + k, idx));
                if k + 1 < count {
                    if e.weights[0].len() != 1 {
                        return Err(BadTable("run of a multi-weight entry"));
                    }
                    e.weights[0][0] += 1;
                }
            }
            prev = cp + count - 1;
        }
        if t.chars.len() != n_chars {
            return Err(BadTable("character count"));
        }
        let n_contr = r.u32()? as usize;
        for _ in 0..n_contr {
            let len = r.u32()? as usize;
            let mut seq = Vec::with_capacity(len);
            for _ in 0..len {
                seq.push(r.u32()?);
            }
            let e = r.entry()?;
            let idx = t.entries.len() as u32;
            t.entries.push(e);
            t.contractions.push((seq, idx));
        }
        if r.pos != bytes.len() {
            return Err(BadTable("trailing bytes"));
        }
        Ok(t)
    }
}
