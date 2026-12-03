use crate::compare::Report;

/// The short text of a report: per part and type the counts; with `only_differences` the types that are equal in
/// every row are counted, not listed.
pub fn summary(report: &Report, only_differences: bool) -> String {
    let mut out = String::new();
    out.push_str(&format!("A: {}\nB: {}\n", report.a, report.b));
    out.push_str(&format!(
        "id map: {} pairs ({}), {} conflicts\n",
        report.id_map.pairs,
        counts(&report.id_map.by_part),
        report.id_map.conflicts
    ));
    for (part, types) in &report.parts {
        let differing = types.values().filter(|t| t.differs()).count();
        out.push_str(&format!(
            "\n{part}: {} types, {differing} differ\n",
            types.len()
        ));
        for (ty, t) in types {
            if only_differences && !t.differs() {
                continue;
            }
            out.push_str(&format!(
                "  {ty}: A {} B {} | equal {} changed {} | re-identified {} (uid {}, content {}, mapped id {}; equal but for id {}, changed {}) | only A {} only B {}\n",
                t.rows_a,
                t.rows_b,
                t.equal,
                t.changed,
                t.reidentified.by_universal_identifier
                    + t.reidentified.by_content_key
                    + t.reidentified.by_mapped_id,
                t.reidentified.by_universal_identifier,
                t.reidentified.by_content_key,
                t.reidentified.by_mapped_id,
                t.reidentified.equal_but_for_id,
                t.reidentified.changed,
                t.only_in_a,
                t.only_in_b,
            ));
            if t.common_order_kept == Some(false) {
                out.push_str(
                    "    the rows both hold are NOT in the same order
",
                );
            }
            if t.changed > 0 {
                out.push_str(&format!("    changed keys: {}\n", counts(&t.changed_keys)));
            }
            if !t.reidentified.changed_keys.is_empty() {
                out.push_str(&format!(
                    "    re-identified, changed keys: {}\n",
                    counts(&t.reidentified.changed_keys)
                ));
            }
            if t.reidentified.ambiguous > 0 {
                out.push_str(&format!(
                    "    ambiguous keys: {}\n",
                    t.reidentified.ambiguous
                ));
            }
        }
    }
    if let Some(rev) = &report.rev_against_live {
        out.push_str(&format!(
            "\n`$rev` against the live store: checked {} equal {} different {} (only in A {}, only in live {}); revision above 1 in A: {}; differs from B's: {} of which not the live store's either: {}\n",
            rev.checked,
            rev.equal,
            rev.different,
            rev.only_in_migrated,
            rev.only_in_live,
            rev.above_one,
            rev.differs_from_expected,
            rev.differs_from_expected_and_live,
        ));
    }
    out.push_str("\nmarks:\n");
    for (name, mark) in &report.marks {
        let state = match (mark.in_a, mark.in_b, mark.equal) {
            (true, true, true) => "equal".to_string(),
            (true, true, false) => format!("{} keys differ", mark.changes.len()),
            (true, false, _) => "only in A".to_string(),
            (false, true, _) => "only in B".to_string(),
            (false, false, _) => "in neither".to_string(),
        };
        out.push_str(&format!("  {name}: {state}\n"));
    }
    out.push_str("\ntables (rows A / B), those that differ:\n");
    for (name, count) in &report.tables {
        if count.a != count.b {
            out.push_str(&format!("  {name}: {:?} / {:?}\n", count.a, count.b));
        }
    }
    out
}

fn counts(map: &std::collections::BTreeMap<String, usize>) -> String {
    let mut pairs: Vec<(&String, &usize)> = map.iter().collect();
    pairs.sort_by(|x, y| y.1.cmp(x.1).then(x.0.cmp(y.0)));
    pairs
        .iter()
        .take(12)
        .map(|(key, n)| format!("{key} {n}"))
        .collect::<Vec<_>>()
        .join(", ")
}
