//! Summary and JSON report for the differential tester (WP-006).
//!
//! `Report` accumulates what a run found: the summary counts, the tally of
//! `eck_unsupported` reasons, and one `Pair` per replayed request that was
//! not `equal`. The summary and the printed differences truncate values to
//! 200 characters; `--report` writes the same information untruncated.

use crate::compare::{Difference, Side};
use crate::corpus::Entry;
use crate::ignore::{IgnoreRule, Normalizer};
use anyhow::{Context, Result};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

/// Values are truncated to this many characters when printed.
pub const PRINT_TRUNCATE: usize = 200;

/// The counts of the two summary lines.
#[derive(Debug, Default, Serialize)]
pub struct Summary {
    pub replayed: u64,
    pub equal: u64,
    pub key_order: u64,
    pub unsupported: u64,
    pub different: u64,
    pub errors: u64,
    /// Requests the reference never answered, after the retries: in `replayed`, never `equal`.
    pub unanswered: u64,
    pub skipped_mutation: u64,
    pub skipped_unparsable: u64,
    pub ignored: u64,
}

/// What happened to the requests of one operation name.
#[derive(Debug, Default, Clone, Serialize)]
pub struct OperationCounts {
    pub requests: u64,
    pub equal: u64,
    pub key_order: u64,
    pub unsupported: u64,
    pub different: u64,
    pub errors: u64,
    pub unanswered: u64,
}

/// The two status codes of a pair.
#[derive(Debug, Serialize)]
pub struct Status {
    pub a: u16,
    pub b: u16,
}

/// One difference of a pair, serialisable. A missing side is stored as
/// `null` plus a `*_missing` flag.
#[derive(Debug, Serialize)]
pub struct Diff {
    pub class: String,
    pub path: String,
    pub a: Value,
    pub b: Value,
    pub a_missing: bool,
    pub b_missing: bool,
    pub ignored: bool,
    /// The `reason` of the ignore rule that matched, when there is one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ignore_reason: Option<String>,
}

impl Diff {
    pub fn from_difference(difference: &Difference, ignore: Option<&IgnoreRule>) -> Diff {
        Diff {
            class: difference.class.as_str().to_owned(),
            path: difference.path.clone(),
            a: value_of(&difference.a),
            a_missing: difference.a == Side::Missing,
            b: value_of(&difference.b),
            b_missing: difference.b == Side::Missing,
            ignored: ignore.is_some(),
            ignore_reason: ignore.and_then(|rule| rule.reason.clone()),
        }
    }

    fn a_side(&self) -> Side {
        if self.a_missing {
            Side::Missing
        } else {
            Side::Present(self.a.clone())
        }
    }

    fn b_side(&self) -> Side {
        if self.b_missing {
            Side::Missing
        } else {
            Side::Present(self.b.clone())
        }
    }
}

fn value_of(side: &Side) -> Value {
    match side {
        Side::Present(value) => value.clone(),
        Side::Missing => Value::Null,
    }
}

/// One replayed pair that was not plainly `equal`.
#[derive(Debug, Serialize)]
pub struct Pair {
    pub file: String,
    pub seq: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
    /// `different`, `key_order`, `unsupported`, `error`, `unanswered`, or `equal` (only when
    /// it carries ignored differences).
    pub outcome: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unsupported_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub differences: Vec<Diff>,
}

impl Pair {
    fn base(entry: &Entry, outcome: &'static str) -> Pair {
        Pair {
            file: entry.file.display().to_string(),
            seq: entry.record.seq,
            operation: entry.record.request.operation_name().map(str::to_owned),
            outcome,
            status: None,
            error: None,
            unsupported_reason: None,
            differences: Vec::new(),
        }
    }

    pub fn error(entry: &Entry, error: String) -> Pair {
        Pair {
            error: Some(error),
            ..Self::base(entry, "error")
        }
    }

    pub fn unanswered(entry: &Entry, error: String) -> Pair {
        Pair {
            error: Some(error),
            ..Self::base(entry, "unanswered")
        }
    }

    pub fn unsupported(entry: &Entry, status_a: u16, status_b: u16, reason: String) -> Pair {
        Pair {
            status: Some(Status {
                a: status_a,
                b: status_b,
            }),
            unsupported_reason: Some(reason),
            ..Self::base(entry, "unsupported")
        }
    }

    pub fn compared(
        entry: &Entry,
        outcome: &'static str,
        status_a: u16,
        status_b: u16,
        differences: Vec<Diff>,
    ) -> Pair {
        Pair {
            status: Some(Status {
                a: status_a,
                b: status_b,
            }),
            differences,
            ..Self::base(entry, outcome)
        }
    }
}

/// A normaliser that was in force during the run, with its reason.
#[derive(Debug, Serialize)]
pub struct NormalizerInfo {
    pub pattern: String,
    pub reason: String,
}

impl NormalizerInfo {
    pub fn from_normalizer(normalizer: &Normalizer) -> NormalizerInfo {
        NormalizerInfo {
            pattern: normalizer.pattern().to_owned(),
            reason: normalizer.reason.clone(),
        }
    }
}

/// Everything a run found; this is what `--report` serialises.
#[derive(Debug, Serialize)]
pub struct Report {
    pub a: String,
    pub b: String,
    pub normalizers: Vec<NormalizerInfo>,
    pub summary: Summary,
    pub unsupported_reasons: BTreeMap<String, u64>,
    /// Per operation name (`(none)` for a request that carries none).
    pub operations: BTreeMap<String, OperationCounts>,
    pub pairs: Vec<Pair>,
}

impl Report {
    pub fn new(a: &str, b: &str) -> Report {
        Report {
            a: a.to_owned(),
            b: b.to_owned(),
            normalizers: Vec::new(),
            summary: Summary::default(),
            unsupported_reasons: BTreeMap::new(),
            operations: BTreeMap::new(),
            pairs: Vec::new(),
        }
    }

    pub fn write(&self, path: &Path) -> Result<()> {
        let json = serde_json::to_string_pretty(self).context("serialising report")?;
        std::fs::write(path, json).with_context(|| format!("writing report {}", path.display()))
    }
}

/// The summary on standard output, in the shape WP-006 specifies.
pub fn print_summary(report: &Report) {
    let s = &report.summary;
    println!(
        "replayed {}   equal {}   key_order {}   unsupported {}   different {}   errors {}   unanswered {}",
        s.replayed, s.equal, s.key_order, s.unsupported, s.different, s.errors, s.unanswered
    );
    println!(
        "skipped: mutation {}, unparsable {}   ignored differences: {}",
        s.skipped_mutation, s.skipped_unparsable, s.ignored
    );
    for (reason, count) in &report.unsupported_reasons {
        println!("unsupported ({count}) {reason}");
    }
}

/// The per-operation table, printed when `--operations` selected a few names.
pub fn print_operations(report: &Report) {
    if report.operations.is_empty() {
        return;
    }
    println!(
        "{:<28} {:>8} {:>7} {:>9} {:>11} {:>10} {:>7} {:>10}",
        "operation",
        "requests",
        "equal",
        "key_order",
        "unsupported",
        "different",
        "errors",
        "unanswered"
    );
    for (name, c) in &report.operations {
        println!(
            "{:<28} {:>8} {:>7} {:>9} {:>11} {:>10} {:>7} {:>10}",
            name,
            c.requests,
            c.equal,
            c.key_order,
            c.unsupported,
            c.different,
            c.errors,
            c.unanswered
        );
    }
}

/// Print the first `max` pairs that failed: outcome `different`, `error` or `unanswered`.
pub fn print_differing(report: &Report, max: usize) {
    let mut shown = 0;
    for pair in &report.pairs {
        if shown >= max {
            break;
        }
        if !matches!(pair.outcome, "different" | "error" | "unanswered") {
            continue;
        }
        shown += 1;
        print_pair(pair);
    }
}

fn print_pair(pair: &Pair) {
    let operation = pair
        .operation
        .as_deref()
        .map(|operation| format!(" {operation}"))
        .unwrap_or_default();
    println!("--- {}#{}{}", pair.file, pair.seq, operation);
    if let Some(status) = &pair.status {
        if status.a != status.b {
            println!("    status: a={} b={}", status.a, status.b);
        }
    }
    if let Some(error) = &pair.error {
        println!("    error: {error}");
    }
    for diff in &pair.differences {
        let ignored = match (diff.ignored, &diff.ignore_reason) {
            (true, Some(reason)) => format!("  (ignored: {reason})"),
            (true, None) => "  (ignored)".to_owned(),
            (false, _) => String::new(),
        };
        println!("    {} {}{}", diff.class, diff.path, ignored);
        println!("      a: {}", diff.a_side().render(PRINT_TRUNCATE));
        println!("      b: {}", diff.b_side().render(PRINT_TRUNCATE));
    }
}
