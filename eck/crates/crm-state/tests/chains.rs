//! WP-064 stage 2a, the chains: the recorded writes of each run of the observation (`view-writes`: gestures, mutations, effects,
//! events) applied, one after the other, to a `State` - the rule of `crm-views`, then `State::apply_effects` - and after each
//! write that has a checkpoint recording (`<id>.after.json`) the state is asked what the recording says the reference answered:
//!
//! * `hashesChanged`: the collections whose token moved since the previous checkpoint;
//! * `minimalViewsOfThisTool`: the views of the run that `FindMinimalMetadata.views` lists;
//! * for a full checkpoint, `changedReads`: how `FindAllViews` and `FindMinimalMetadata` differ from the last full read of the
//!   run (the recordings keep that difference, not the answers themselves) - the same difference of the same two reads of the
//!   state, by the tool's own diff (`diffPaths`/`collapsePaths` of view-writes-lib.mjs, ported).
//!
//! Server-made ids are bound by position (a recorded id stands for the id the rule made, learned from the answer of the write that
//! made it, and is put into the requests that follow); times and tokens are the test's source. A window of writes with one the
//! rule answers differently from the reference (a refusal by name for an accepted write: UNLISTED views, calendar views, ...)
//! is **not covered** and says why; among the covered ones nothing may differ. Nothing is weakened: a check that does not hold
//! is a finding, listed.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::views::{caller, lower_first, table, Made, StartReads, Table, FIND_ALL_VIEWS, MADE};
use crm_state::config::Config;
use crm_state::norm::State;
use crm_state::schema::Schema;
use crm_state::viewstate::Written;
use crm_views::rows::Row;
use crm_views::Rules;
use serde_json::Value;

const REC: &str = "contract/v2.59.3/view-writes";

fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, c)| {
            if [8, 13, 18, 23].contains(&i) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

fn is_time(s: &str) -> bool {
    s.len() >= 20 && s.as_bytes().get(4) == Some(&b'-') && s.contains('T')
}

/// A recorded value and one the rule made, equal where the server made the value (an id, a time).
fn shape_eq(rec: &Value, mine: &Value) -> bool {
    match (rec, mine) {
        (Value::Object(a), Value::Object(b)) => a
            .iter()
            .filter(|(k, _)| k.as_str() != "__typename")
            .all(|(k, x)| b.get(k).is_some_and(|y| shape_eq(x, y))),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| shape_eq(x, y))
        }
        (Value::String(a), Value::String(b)) => {
            a == b || (is_uuid(a) && b.starts_with(MADE)) || (is_time(a) && b.starts_with("2099-"))
        }
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (a, b) => a == b,
    }
}

/// Which recorded id stands for which id the rule made, by position in the two answers.
fn bind(rec: &Value, mine: &Value, map: &mut BTreeMap<String, String>) {
    match (rec, mine) {
        (Value::String(a), Value::String(b)) => {
            if is_uuid(a) && a != b && b.starts_with(MADE) {
                map.entry(a.clone()).or_insert_with(|| b.clone());
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            for (k, x) in a {
                if let Some(y) = b.get(k) {
                    bind(x, y, map);
                }
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.iter().all(Value::is_object) && b.iter().all(Value::is_object) {
                let mut free: Vec<&Value> = b.iter().collect();
                for x in a {
                    if let Some(pos) = free.iter().position(|y| shape_eq(x, y)) {
                        let y = free.remove(pos);
                        bind(x, y, map);
                    }
                }
            } else {
                for (x, y) in a.iter().zip(b) {
                    bind(x, y, map);
                }
            }
        }
        _ => {}
    }
}

fn translate(v: &Value, map: &BTreeMap<String, String>) -> Value {
    match v {
        Value::String(s) => Value::String(map.get(s).cloned().unwrap_or_else(|| s.clone())),
        Value::Array(a) => Value::Array(a.iter().map(|x| translate(x, map)).collect()),
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, x)| (k.clone(), translate(x, map)))
                .collect(),
        ),
        other => other.clone(),
    }
}

// ---- the tool's own diff of two reads (view-writes-lib.mjs: diffPaths, collapsePaths) -------------------------------------------------------
fn is_obj(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Object(_) | Value::Array(_)))
}

fn keyed_by_id(a: &[Value]) -> bool {
    a.iter()
        .all(|e| e.get("id").is_some_and(Value::is_string) && e.is_object())
}

fn walk(x: Option<&Value>, y: Option<&Value>, p: &str, out: &mut Vec<String>, n: &mut usize) {
    if x.is_some() && x == y {
        return;
    }
    if !is_obj(x) || !is_obj(y) {
        note(out, n, p);
        return;
    }
    let (Some(x), Some(y)) = (x, y) else { return };
    match (x, y) {
        (Value::Array(a), Value::Array(b)) => {
            if !a.is_empty() && !b.is_empty() && keyed_by_id(a) && keyed_by_id(b) {
                let id = |e: &Value| e["id"].as_str().unwrap_or_default().to_string();
                let mx: BTreeMap<String, &Value> = a.iter().map(|e| (id(e), e)).collect();
                let my: BTreeMap<String, &Value> = b.iter().map(|e| (id(e), e)).collect();
                for e in a {
                    let i = id(e);
                    match my.get(&i) {
                        None => note(out, n, &format!("{p}[{i}]")),
                        Some(o) => walk(Some(e), Some(o), &format!("{p}[{i}]"), out, n),
                    }
                }
                for e in b {
                    let i = id(e);
                    if !mx.contains_key(&i) {
                        note(out, n, &format!("{p}[{i}]"));
                    }
                }
                return;
            }
            for i in 0..a.len().max(b.len()) {
                walk(a.get(i), b.get(i), &format!("{p}[{i}]"), out, n);
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            for k in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
                walk(a.get(k), b.get(k), &format!("{p}/{k}"), out, n);
            }
        }
        _ => note(out, n, p),
    }
}

fn note(out: &mut Vec<String>, n: &mut usize, p: &str) {
    *n += 1;
    if out.len() < 600 {
        out.push(if p.is_empty() {
            "/".into()
        } else {
            p.to_string()
        });
    }
}

/// (number of differences, the collapsed paths as the tool writes them).
fn diff(a: &Value, b: &Value) -> (usize, BTreeSet<String>) {
    let (mut out, mut n) = (Vec::new(), 0);
    walk(Some(a), Some(b), "", &mut out, &mut n);
    let mut counts: Vec<(String, usize)> = Vec::new();
    for path in &out {
        let mut s = String::new();
        let mut chars = path.chars().peekable();
        while let Some(c) = chars.next() {
            if c != '[' {
                s.push(c);
                continue;
            }
            let mut inner = String::new();
            for d in chars.by_ref() {
                if d == ']' {
                    break;
                }
                inner.push(d);
            }
            if is_uuid(&inner) {
                s.push_str("[id]");
            } else if inner.chars().all(|d| d.is_ascii_digit()) {
                s.push_str("[i]");
            } else {
                s.push_str(&format!("[{inner}]"));
            }
        }
        match counts.iter_mut().find(|(k, _)| *k == s) {
            Some(c) => c.1 += 1,
            None => counts.push((s, 1)),
        }
    }
    (
        n,
        counts
            .into_iter()
            .take(24)
            .map(|(k, c)| format!("{k} x{c}"))
            .collect(),
    )
}

// ---- the chains --------------------------------------------------------------------------------------------------------------------------
struct Env<'a> {
    schema: &'a Schema,
    cfg: &'a Config,
    table: &'a Table,
    rules: &'a Rules,
    reads: &'a StartReads,
}

#[derive(Default, Debug)]
struct Tally {
    writes: usize,
    accepted: usize,
    applied: usize,
    refused_agree: usize,
    /// a write the reference accepted and the rule refuses by name or in words: where it parts
    diverged: Vec<String>,
    /// a write the reference refused and the rule makes effects of
    different_writes: Vec<String>,
    checkpoints: usize,
    /// writes on a view that an earlier divergence touched (not compared)
    tainted_writes: usize,
    /// applied writes that lie in a window whose hashes were compared (covered), and in one whose reads were compared
    writes_hash_covered: usize,
    writes_reads_covered: usize,
    /// (check, covered, equal)
    checks: BTreeMap<&'static str, (usize, usize)>,
    findings: Vec<String>,
    uncovered: BTreeMap<String, usize>,
    other_slots: BTreeSet<String>,
}

fn tokens(s: &State) -> BTreeMap<String, String> {
    s.hashes.iter().cloned().collect()
}

fn run_part(
    env: &Env,
    part: &str,
    steps: &[Value],
    base: &State,
    skip: Option<&str>,
    tally: &mut Tally,
) {
    let mut state = base.clone();
    let mut src = Made::default();
    let mut ids: BTreeMap<String, String> = BTreeMap::new();
    let mut made_views: BTreeSet<String> = BTreeSet::new();
    let mut last_tokens = tokens(&state);
    let mut last_full: (Value, Value) = (
        env.reads
            .answer(env.schema, env.cfg, &state, FIND_ALL_VIEWS),
        env.reads
            .answer(env.schema, env.cfg, &state, "FindMinimalMetadata"),
    );
    let mut since_cp: Vec<String> = Vec::new();
    let mut since_full: Vec<String> = Vec::new();
    let mut existence: Vec<String> = Vec::new();
    // views that a write the rule answers differently from the reference touched: what happens to them afterwards cannot be
    // compared (the state of the reference moved where ours did not)
    let mut tainted: BTreeSet<String> = BTreeSet::new();
    let (mut win_cp, mut win_full) = (0usize, 0usize);

    for step in steps {
        if let Some(name) = step["write"].as_str() {
            if skip == Some(name) {
                continue;
            }
            let case = env
                .table
                .cases
                .iter()
                .find(|c| c["case"] == name)
                .unwrap_or_else(|| panic!("{name}: not in the table"));
            let rec = common::read_json(&format!(
                "{REC}/{}",
                case["file"].as_str().unwrap_or_default()
            ));
            let op = case["op"].as_str().unwrap_or_default();
            let vars = translate(&rec["request"]["variables"], &ids);
            let who = caller(env.table, case["caller"].as_str().unwrap_or_default());
            let accepted = rec["response"]["status"] == 200
                && rec["response"]["body"].get("errors").is_none()
                && rec["response"]["body"]["data"].is_object();
            tally.writes += 1;
            tally.accepted += usize::from(accepted);
            let name_lower = lower_first(op);
            let named: BTreeSet<String> = state
                .stored_for(&vars)
                .views
                .iter()
                .map(|v| v.id.clone())
                .collect();
            let touches_taint = named.iter().any(|v| tainted.contains(v));
            let changes_existence = matches!(op, "CreateView" | "DestroyView" | "DeleteView");
            let written = state
                .write(
                    env.rules,
                    &who,
                    &env.table.context,
                    &|_| true,
                    crm_views::Mutation {
                        name: &name_lower,
                        variables: &vars,
                    },
                    &mut src,
                )
                .unwrap_or_else(|e| {
                    panic!("{name}: the state refused the rule's own effects: {e}")
                });
            if std::env::var_os("CHAINS_TRACE").is_some() {
                let what = match &written {
                    Written::Applied { effects, .. } => format!(
                        "effects: {} puts, {} removes, {} hashes",
                        effects.puts.len(),
                        effects.removes.len(),
                        effects.hash_moves.len()
                    ),
                    Written::Refused(r) => format!("refused {}", r.key),
                    Written::Unsupported(u) => format!("unsupported {}", u.code),
                };
                println!(
                    "  trace {part}/{name} [{op}] recorded {} -> {what}",
                    if accepted { "accepted" } else { "refused" }
                );
            }
            match written {
                Written::Applied {
                    state: next,
                    effects,
                } => {
                    if accepted {
                        tally.applied += 1;
                        win_cp += 1;
                        win_full += 1;
                        if let Some(root) = rec["response"]["body"]["data"]
                            .as_object()
                            .and_then(|m| m.values().next())
                        {
                            bind(root, &effects.answer, &mut ids);
                        }
                        for r in &effects.puts {
                            if let Row::View(v) = r {
                                made_views.insert(v.id.clone());
                            }
                        }
                        let no_effect = effects.puts.is_empty() && effects.removes.is_empty();
                        state = *next;
                        if touches_taint {
                            let why = format!(
                                "{part}/{name}: touches a view an earlier divergence touched"
                            );
                            // which tokens move does not depend on the state of the view, except that a write that changes
                            // nothing moves none: only that can make the hashes of the window differ
                            if no_effect {
                                since_cp.push(why.clone());
                            }
                            since_full.push(why.clone());
                            if changes_existence {
                                existence.push(why);
                            }
                            tally.tainted_writes += 1;
                        }
                    } else if touches_taint {
                        tally.tainted_writes += 1;
                    } else {
                        tally.different_writes.push(format!(
                            "{part}/{name}: the reference refused, the rule makes effects"
                        ));
                    }
                }
                Written::Refused(_) | Written::Unsupported(_) if !accepted => {
                    tally.refused_agree += 1;
                    if touches_taint {
                        tally.tainted_writes += 1;
                    }
                }
                other => {
                    let why = match other {
                        Written::Refused(r) => format!("{part}/{name}: refused ({})", r.key),
                        Written::Unsupported(u) => format!("{part}/{name}: {}", u.code),
                        Written::Applied { .. } => String::new(),
                    };
                    since_cp.push(why.clone());
                    since_full.push(why.clone());
                    if changes_existence {
                        existence.push(why.clone());
                    }
                    tainted.extend(named);
                    tally.diverged.push(why);
                }
            }
        } else if let Some(id) = step["checkpoint"].as_str() {
            tally.checkpoints += 1;
            let rec = common::read_json(&format!(
                "{REC}/{}",
                step["file"].as_str().unwrap_or_default()
            ));
            let mut check = |name: &'static str, covered: bool, equal: bool, why: String| {
                let slot = tally.checks.entry(name).or_default();
                if covered {
                    slot.0 += 1;
                    if equal {
                        slot.1 += 1;
                    } else {
                        tally.findings.push(format!("{part}/{id}: {name}: {why}"));
                    }
                } else {
                    *tally.uncovered.entry(name.to_string()).or_default() += 1;
                }
            };

            // 1. the collections whose token moved since the previous checkpoint
            let now = tokens(&state);
            let moved: BTreeSet<String> = now
                .iter()
                .filter(|(k, v)| last_tokens.get(*k) != Some(*v))
                .map(|(k, _)| k.clone())
                .collect();
            let want: BTreeSet<String> = rec["hashesChanged"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect();
            check(
                "hashes moved",
                since_cp.is_empty(),
                moved == want,
                format!("the rule moves {moved:?}, the reference moved {want:?}"),
            );
            last_tokens = now;
            if since_cp.is_empty() {
                tally.writes_hash_covered += win_cp;
            }
            win_cp = 0;
            since_cp.clear();

            // 2. the views of the run that FindMinimalMetadata lists
            let minimal = env
                .reads
                .answer(env.schema, env.cfg, &state, "FindMinimalMetadata");
            let back: BTreeMap<&String, &String> = ids.iter().map(|(a, b)| (b, a)).collect();
            let mine: BTreeSet<String> = minimal["data"]["minimalMetadata"]["views"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v["id"].as_str())
                .filter(|id| made_views.contains(*id))
                .map(|id| {
                    back.get(&id.to_string())
                        .map_or(id.to_string(), |s| (*s).clone())
                })
                .collect();
            let want: BTreeSet<String> = rec["minimalViewsOfThisTool"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect();
            check(
                "views of the run in FindMinimalMetadata",
                existence.is_empty(),
                mine == want,
                format!(
                    "{} views of the run held, the reference lists {}",
                    mine.len(),
                    want.len()
                ),
            );

            // 3. the difference of the two start-up reads against the last full read
            if let Some(changed) = rec.get("changedReads").filter(|c| c.is_array()) {
                let all = env
                    .reads
                    .answer(env.schema, env.cfg, &state, FIND_ALL_VIEWS);
                let recorded = |slot: &str| -> Option<(usize, BTreeSet<String>)> {
                    changed
                        .as_array()?
                        .iter()
                        .find(|c| c["slot"] == slot)
                        .map(|c| {
                            (
                                c["differences"].as_u64().unwrap_or(0) as usize,
                                c["collapsed"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .filter_map(|x| x.as_str().map(str::to_string))
                                    .collect(),
                            )
                        })
                };
                for c in changed.as_array().into_iter().flatten() {
                    let slot = c["slot"].as_str().unwrap_or_default();
                    if slot != "01.FindMinimalMetadata" && slot != "03.FindAllViews.c2fbc5" {
                        tally.other_slots.insert(slot.to_string());
                    }
                }
                for (name, slot, a, b) in [
                    (
                        "FindAllViews against the last full read",
                        "03.FindAllViews.c2fbc5",
                        &last_full.0,
                        &all,
                    ),
                    (
                        "FindMinimalMetadata against the last full read",
                        "01.FindMinimalMetadata",
                        &last_full.1,
                        &minimal,
                    ),
                ] {
                    let ours = diff(a, b);
                    let theirs = recorded(slot).unwrap_or((0, BTreeSet::new()));
                    let covered = since_full.is_empty() && existence.is_empty();
                    check(
                        name,
                        covered,
                        ours == theirs,
                        format!(
                            "the state's difference is {} {:?}, the recorded one {} {:?}",
                            ours.0, ours.1, theirs.0, theirs.1
                        ),
                    );
                }
                last_full = (all, minimal);
                if since_full.is_empty() && existence.is_empty() {
                    tally.writes_reads_covered += win_full;
                }
                win_full = 0;
                since_full.clear();
            }
        }
    }
}

fn run_all(skip: Option<&str>, say: bool) -> Tally {
    let schema = common::schema();
    let cfg = common::config();
    let runs = common::runs(&cfg);
    let (base, _) = common::normalise(&schema, &runs);
    let t = table();
    let rules = Rules::embedded();
    let reads = StartReads::new();
    let env = Env {
        schema: &schema,
        cfg: &cfg,
        table: &t,
        rules,
        reads: &reads,
    };
    let chains = common::read_json("crates/crm-state/tests/chains/chains.json");
    let mut total = Tally::default();
    for (part, steps) in chains["parts"].as_object().unwrap() {
        let mut tally = Tally::default();
        run_part(
            &env,
            part,
            steps.as_array().unwrap(),
            &base,
            skip,
            &mut tally,
        );
        if say {
            println!(
            "{part}: writes {} (reference accepted {}, applied {}, both refused {}, accepted by the reference and not by the rule {}, refused by the reference and made by the rule {}), checkpoints {}",
            tally.writes, tally.accepted, tally.applied, tally.refused_agree, tally.diverged.len(), tally.different_writes.len(), tally.checkpoints
        );
            for (c, (covered, equal)) in &tally.checks {
                println!(
                    "    {c}: covered {covered}, equal {equal}, different {}",
                    covered - equal
                );
            }
            for (c, n) in &tally.uncovered {
                println!("    {c}: not covered {n}");
            }
        }
        total.writes += tally.writes;
        total.accepted += tally.accepted;
        total.applied += tally.applied;
        total.refused_agree += tally.refused_agree;
        total.checkpoints += tally.checkpoints;
        total.tainted_writes += tally.tainted_writes;
        total.writes_hash_covered += tally.writes_hash_covered;
        total.writes_reads_covered += tally.writes_reads_covered;
        total.diverged.extend(tally.diverged);
        total.different_writes.extend(tally.different_writes);
        total.findings.extend(tally.findings);
        total.other_slots.extend(tally.other_slots);
        for (k, (a, b)) in tally.checks {
            let e = total.checks.entry(k).or_default();
            e.0 += a;
            e.1 += b;
        }
        for (k, n) in tally.uncovered {
            *total.uncovered.entry(k).or_default() += n;
        }
    }
    total
}

#[test]
#[ignore = "applies the view-write chains recorded on v2.59.3 to a state of v2.59.3 rows: the writes are recorded again on v2.65.1 in WP-071 stage 6"]
fn the_recorded_chains_applied_to_a_state_answer_the_recorded_reads() {
    let total = run_all(None, true);
    println!(
        "ALL: writes {}, accepted by the reference {}, applied {}, refused by both {}, not applied though accepted {}, made though refused {}; checkpoints {}, writes on a view an earlier divergence touched {}",
        total.writes, total.accepted, total.applied, total.refused_agree, total.diverged.len(), total.different_writes.len(), total.checkpoints, total.tainted_writes
    );
    let mut by_reason: BTreeMap<String, usize> = BTreeMap::new();
    for d in &total.diverged {
        let reason = d.rsplit(": ").next().unwrap_or_default().to_string();
        *by_reason.entry(reason).or_default() += 1;
    }
    println!("not applied though accepted, by reason: {by_reason:?}");
    for d in &total.diverged {
        println!("  DIVERGED {d}");
    }
    for (c, (covered, equal)) in &total.checks {
        println!(
            "{c}: covered {covered}, equal {equal}, different {}",
            covered - equal
        );
    }
    for (c, n) in &total.uncovered {
        println!("{c}: not covered {n}");
    }
    println!(
        "slots of the recorded reads that this test does not compare: {:?}",
        total.other_slots
    );
    for f in &total.findings {
        println!("  DIFFERENT {f}");
    }
    for f in &total.different_writes {
        println!("  DIFFERENT write {f}");
    }
    assert!(
        total.findings.is_empty(),
        "{} checks differ from the recordings",
        total.findings.len()
    );
    assert!(
        total.different_writes.is_empty(),
        "{} writes the reference refused were made",
        total.different_writes.len()
    );
    // the numbers of this run (the note says what they mean)
    assert_eq!(
        (
            total.writes,
            total.accepted,
            total.applied,
            total.diverged.len(),
            total.checkpoints
        ),
        (338, 201, 160, 41, 70)
    );
    println!(
        "applied writes in a window whose hashes were compared: {}, whose reads were compared: {}",
        total.writes_hash_covered, total.writes_reads_covered
    );
    assert_eq!(
        (total.writes_hash_covered, total.writes_reads_covered),
        (70, 36)
    );
    let n = |k: &str| total.checks.get(k).copied().unwrap_or_default();
    assert_eq!(n("hashes moved"), (62, 62));
    assert_eq!(n("views of the run in FindMinimalMetadata"), (64, 64));
    assert_eq!(n("FindAllViews against the last full read"), (12, 12));
    assert_eq!(
        n("FindMinimalMetadata against the last full read"),
        (12, 12)
    );
}

/// The control: with one write left out of a chain the checks do see it (a check that cannot fail proves nothing).
#[test]
fn a_chain_with_a_write_missing_is_seen() {
    let total = run_all(Some("G.field.hide"), false);
    assert!(
        total.findings.iter().any(|f| f.contains("G.field.hide")),
        "the missing write must show: {:?}",
        total.findings
    );
}
