//! Generator side: reads the three locale source files (`en_US`, `iso14651_t1`,
//! `iso14651_t1_common`) and compiles them into a [`crate::table::Table`].
//!
//! The sources are read as POSIX locale-definition text: `copy`, `ifdef`/`else`/`endif`,
//! `collating-symbol`, `collating-element`, symbolic weight assignments (a bare `<SYM>`
//! line fixes the symbol's place in the order), and `order_start`/`order_end` sections
//! whose item lines give a character or collating element its four weights.
//!
//! A weight is a *rank*: the number of the place at which its symbol is defined, counted
//! in file order over bare-symbol lines and item lines alike. Ranks are only ever
//! compared with ranks of the same level, so one counter serves all levels.

use crate::table::{Entry as OutEntry, Table as OutTable};
use std::collections::{BTreeSet, HashMap};

/// How one level of a section is compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
struct Rule {
    backward: bool,
    position: bool,
}

type Rules = [Rule; 4];

/// The weights (ranks) of one character or collating element; empty is IGNORE.
#[derive(Clone, Debug)]
struct Entry {
    section: u16,
    weights: [Vec<u32>; 4],
}

#[derive(Clone, Debug, Default)]
struct Table {
    sections: Vec<(String, Rules)>,
    entries: Vec<Entry>,
    chars: Vec<(u32, u32)>,
    contractions: Vec<(Vec<u32>, u32)>,
}

/// The text of the three source files.
pub struct Sources<'a> {
    pub en_us: &'a str,
    pub iso14651_t1: &'a str,
    pub iso14651_t1_common: &'a str,
}

/// Preprocessor names that count as defined while reading (`ifdef NAME`).
/// glibc's `localedef` defines none of them for this table.
pub const DEFINES: &[&str] = &[];

fn lc_collate_body(text: &str) -> Result<Vec<&str>, String> {
    let mut out = Vec::new();
    let mut inside = false;
    let mut seen = false;
    for line in text.lines() {
        let t = line.trim();
        if t == "LC_COLLATE" {
            inside = true;
            seen = true;
        } else if t == "END LC_COLLATE" {
            inside = false;
        } else if inside {
            out.push(line);
        }
    }
    if !seen {
        return Err("no LC_COLLATE section".into());
    }
    Ok(out)
}

fn strip_comment(line: &str) -> &str {
    match line.find('%') {
        Some(i) => &line[..i],
        None => line,
    }
}

/// Follows `copy "name"` lines until only definitions are left, applying `ifdef`.
fn expand<'a>(src: &Sources<'a>, defines: &[&str]) -> Result<Vec<String>, String> {
    fn files<'a>(src: &Sources<'a>, name: &str) -> Result<&'a str, String> {
        match name {
            "en_US" => Ok(src.en_us),
            "iso14651_t1" => Ok(src.iso14651_t1),
            "iso14651_t1_common" => Ok(src.iso14651_t1_common),
            _ => Err(format!("copy of unknown file {name}")),
        }
    }
    fn go<'a>(
        src: &Sources<'a>,
        name: &str,
        defines: &[&str],
        out: &mut Vec<String>,
        depth: usize,
    ) -> Result<(), String> {
        if depth > 8 {
            return Err("copy nesting too deep".into());
        }
        let body = lc_collate_body(files(src, name)?)?;
        // ifdef stack: (this branch is live, parent is live)
        let mut stack: Vec<(bool, bool)> = Vec::new();
        let live = |s: &Vec<(bool, bool)>| s.last().map(|&(a, b)| a && b).unwrap_or(true);
        for raw in body {
            let line = strip_comment(raw).trim();
            if line.is_empty() {
                continue;
            }
            if let Some(rest) = line.strip_prefix("ifdef ") {
                let parent = live(&stack);
                stack.push((defines.contains(&rest.trim()), parent));
                continue;
            }
            if let Some(rest) = line.strip_prefix("ifndef ") {
                let parent = live(&stack);
                stack.push((!defines.contains(&rest.trim()), parent));
                continue;
            }
            if line == "else" {
                let top = stack.last_mut().ok_or("else without ifdef")?;
                top.0 = !top.0;
                continue;
            }
            if line == "endif" {
                stack.pop().ok_or("endif without ifdef")?;
                continue;
            }
            if !live(&stack) {
                continue;
            }
            if let Some(rest) = line.strip_prefix("copy ") {
                let n = rest.trim().trim_matches('"');
                go(src, n, defines, out, depth + 1)?;
                continue;
            }
            out.push(line.to_string());
        }
        if !stack.is_empty() {
            return Err("unterminated ifdef".into());
        }
        Ok(())
    }
    let mut out = Vec::new();
    go(src, "en_US", defines, &mut out, 0)?;
    Ok(out)
}

/// `<U0061>` -> 0x61, `<U0001D41A>` -> 0x1D41A; None for any other symbol name.
fn code_point_of(sym: &str) -> Option<u32> {
    let h = sym.strip_prefix('U')?;
    if h.is_empty() || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(h, 16).ok()
}

/// The symbol names inside a string like `<A><B>`.
fn symbols(s: &str) -> Result<Vec<&str>, String> {
    let mut out = Vec::new();
    let mut rest = s.trim();
    while !rest.is_empty() {
        let r = rest
            .strip_prefix('<')
            .ok_or_else(|| format!("bad symbol list {s:?}"))?;
        let end = r
            .find('>')
            .ok_or_else(|| format!("bad symbol list {s:?}"))?;
        out.push(&r[..end]);
        rest = r[end + 1..].trim_start();
    }
    Ok(out)
}

fn parse_rules(spec: &str) -> Result<Rules, String> {
    let parts: Vec<&str> = spec.split(';').collect();
    if parts.len() != 5 {
        return Err(format!("order_start with {} fields: {spec}", parts.len()));
    }
    let mut rules = [Rule::default(); 4];
    for (i, p) in parts[1..].iter().enumerate() {
        for word in p.split(',') {
            match word.trim() {
                "forward" => rules[i].backward = false,
                "backward" => rules[i].backward = true,
                "position" => rules[i].position = true,
                other => return Err(format!("unknown rule word {other:?}")),
            }
        }
    }
    Ok(rules)
}

/// One item line before its weights are resolved.
struct Item {
    chars: Vec<u32>,
    sym: String,
    section: u16,
    /// IGNORE is `None`; a symbol list is `Some(names)`; `..` is `Some(vec![])`-like
    /// marker handled by `dots`.
    weights: [Option<Vec<String>>; 4],
}

/// Reads the sources into ranks. `defines` are the preprocessor names counted as defined.
fn compile_raw(src: &Sources, defines: &[&str]) -> Result<(Table, HashMap<String, u32>), String> {
    let lines = expand(src, defines)?;

    // collating-element name -> code point sequence
    let mut elements: HashMap<String, Vec<u32>> = HashMap::new();
    let mut rank: HashMap<String, u32> = HashMap::new();
    let mut next_rank: u32 = 1;
    let mut define = |name: &str, rank: &mut HashMap<String, u32>| {
        if !rank.contains_key(name) {
            rank.insert(name.to_string(), next_rank);
            next_rank += 1;
        }
    };

    let mut sections: Vec<(String, Rules)> = Vec::new();
    let mut items: Vec<Item> = Vec::new();
    let mut in_section = false;
    // a pending `..` range: (from code point), weights to repeat
    let mut pending_range: Option<(u32, [Option<Vec<String>>; 4])> = None;
    let mut last_char: Option<u32> = None;

    for line in &lines {
        if let Some(rest) = line.strip_prefix("order_start") {
            let spec = rest.trim();
            let name = spec.split(';').next().unwrap_or("").trim().to_string();
            let rules = parse_rules(spec)?;
            sections.push((name, rules));
            in_section = true;
            continue;
        }
        if line == "order_end" {
            in_section = false;
            continue;
        }
        if line.starts_with("script ") {
            continue;
        }
        if let Some(rest) = line.strip_prefix("collating-symbol ") {
            // a range `<S0009>..<S327F>` or a single symbol; positions come later
            let _ = rest;
            continue;
        }
        if let Some(rest) = line.strip_prefix("collating-element ") {
            let (name, from) = rest
                .split_once(" from ")
                .ok_or_else(|| format!("bad collating-element: {line}"))?;
            let name = symbols(name)?[0].to_string();
            let seq: Vec<u32> = symbols(from.trim().trim_matches('"'))?
                .into_iter()
                .map(|s| code_point_of(s).ok_or_else(|| format!("element of non-char {s}")))
                .collect::<Result<_, _>>()?;
            elements.insert(name, seq);
            continue;
        }
        if !line.starts_with('<') && !line.starts_with("..") {
            return Err(format!("unknown directive: {line}"));
        }
        // A bare symbol line: a symbolic weight assignment (also seen inside a section).
        if let Some(r) = line.strip_prefix('<') {
            if let Some(end) = r.find('>') {
                if r[end + 1..].trim().is_empty() {
                    define(&r[..end], &mut rank);
                    continue;
                }
            }
        }
        if !in_section {
            return Err(format!("item outside a section: {line}"));
        }
        // An item line: item, then weights.
        let (item_s, w_s) = line
            .split_once(char::is_whitespace)
            .ok_or_else(|| format!("item without weights: {line}"))?;
        let w_s = w_s.trim();
        let mut weights: [Option<Vec<String>>; 4] = [None, None, None, None];
        let mut dots = [false; 4];
        let fields = split_weights(w_s)?;
        if fields.len() != 4 {
            return Err(format!("{} weight fields: {line}", fields.len()));
        }
        for (i, f) in fields.iter().enumerate() {
            let f = f.trim();
            if f == "IGNORE" {
                weights[i] = None;
            } else if f == ".." {
                dots[i] = true;
                weights[i] = Some(Vec::new());
            } else {
                let inner = f.trim_matches('"');
                weights[i] = Some(symbols(inner)?.into_iter().map(String::from).collect());
            }
        }
        let is_range = item_s == "..";
        if is_range {
            // remember the repetition and expand when the end is known
            let from = last_char.ok_or("range without a start")?;
            pending_range = Some((from, weights));
            continue;
        }
        let name = item_s
            .strip_prefix('<')
            .and_then(|s| s.strip_suffix('>'))
            .ok_or_else(|| format!("bad item {item_s}"))?;
        let chars: Vec<u32> = if let Some(seq) = elements.get(name) {
            seq.clone()
        } else {
            vec![code_point_of(name).ok_or_else(|| format!("item is not a character: {name}"))?]
        };
        let section = (sections.len() - 1) as u16;
        if let Some((from, wts)) = pending_range.take() {
            // the characters strictly between `from` and this one
            let to = chars[0];
            for cp in from + 1..to {
                let nm = format!("U{cp:04X}");
                define(&nm, &mut rank);
                let mut w: [Option<Vec<String>>; 4] = [None, None, None, None];
                for l in 0..4 {
                    w[l] = match &wts[l] {
                        None => None,
                        Some(v) if v.is_empty() => Some(vec![nm.clone()]),
                        Some(v) => Some(v.clone()),
                    };
                }
                items.push(Item {
                    chars: vec![cp],
                    sym: nm,
                    section,
                    weights: w,
                });
            }
        }
        // `..` in a non-range item line cannot occur; a single weight symbol is a name
        if dots.iter().any(|&d| d) {
            return Err(format!("`..` weight in a plain item: {line}"));
        }
        define(name, &mut rank);
        if chars.len() == 1 {
            last_char = Some(chars[0]);
        }
        items.push(Item {
            chars,
            sym: name.to_string(),
            section,
            weights,
        });
    }
    if pending_range.is_some() {
        return Err("range without an end".into());
    }

    // Resolve weights to ranks.
    let mut table = Table {
        sections,
        ..Table::default()
    };
    let mut seen_chars: HashMap<Vec<u32>, usize> = HashMap::new();
    for it in &items {
        let mut w: [Vec<u32>; 4] = Default::default();
        for (slot, names) in w.iter_mut().zip(&it.weights) {
            for n in names.iter().flatten() {
                let r = rank.get(n.as_str()).ok_or_else(|| {
                    format!("weight symbol <{n}> of <{}> is never placed", it.sym)
                })?;
                slot.push(*r);
            }
        }
        let idx = table.entries.len() as u32;
        table.entries.push(Entry {
            section: it.section,
            weights: w,
        });
        if seen_chars.insert(it.chars.clone(), idx as usize).is_some() {
            return Err(format!("character sequence defined twice: <{}>", it.sym));
        }
        if it.chars.len() == 1 {
            table.chars.push((it.chars[0], idx));
        } else {
            table.contractions.push((it.chars.clone(), idx));
        }
    }
    table.chars.sort_unstable();
    table.contractions.sort();
    Ok((table, rank))
}

/// Splits `a;b;"<X><Y>";c` at the semicolons outside quotes.
fn split_weights(s: &str) -> Result<Vec<&str>, String> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut quoted = false;
    for (i, c) in s.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    Ok(out)
}

/// Compiles the three source files into the table the key builder reads.
///
/// Every `order_start` section must say `forward` at levels 1 and 3, `forward` or
/// `backward` at level 2 (no `position`), and `forward,position` at level 4: the key
/// builder implements exactly those rules, and the generator refuses sources that ask
/// for anything else rather than compile a table the builder would misread.
pub fn build_table(src: &Sources) -> Result<OutTable, String> {
    let (raw, _rank) = compile_raw(src, DEFINES)?;
    for (name, r) in &raw.sections {
        let supported = !r[0].backward
            && !r[0].position
            && !r[1].position
            && !r[2].backward
            && !r[2].position
            && !r[3].backward
            && r[3].position;
        if !supported {
            return Err(format!(
                "section {name} has rules the key builder does not implement"
            ));
        }
    }
    // Dense weight numbers per level, in the order of the ranks.
    let mut used: [BTreeSet<u32>; 4] = Default::default();
    for e in &raw.entries {
        for (set, weights) in used.iter_mut().zip(&e.weights) {
            set.extend(weights.iter().copied());
        }
    }
    let dense: Vec<HashMap<u32, u32>> = used
        .iter()
        .map(|s| {
            s.iter()
                .enumerate()
                .map(|(i, &r)| (r, i as u32 + 1))
                .collect()
        })
        .collect();
    let convert = |e: &Entry| OutEntry {
        backward: raw.sections[e.section as usize].1[1].backward,
        weights: [0, 1, 2, 3].map(|l| e.weights[l].iter().map(|r| dense[l][r]).collect()),
    };
    let mut out = OutTable::default();
    for &(cp, idx) in &raw.chars {
        out.chars.push((cp, out.entries.len() as u32));
        out.entries.push(convert(&raw.entries[idx as usize]));
    }
    for (seq, idx) in &raw.contractions {
        out.contractions
            .push((seq.clone(), out.entries.len() as u32));
        out.entries.push(convert(&raw.entries[*idx as usize]));
    }
    // An unlisted byte carries the level-4 weight of U+0001, and nothing else.
    let u1 = out.entry_of(1).ok_or("U+0001 is not in the table")?;
    out.unlisted = *u1.weights[3]
        .first()
        .ok_or("U+0001 has no level-4 weight")?;
    Ok(out)
}
