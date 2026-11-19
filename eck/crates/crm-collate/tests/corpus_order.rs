//! The corpus check: for every recorded request that orders by a text field (or by a
//! composite whose first parts are text), the rows of the recorded answer must be in order
//! under `compare`, for the direction asked, nulls aside. It is the proof that Twenty
//! orders a text column by the plain column collation and nothing else.
//!
//! A composite `orderBy` is compared as a tuple over its text keys: a later key decides
//! only between rows whose earlier keys are equal. Keys after the first non-text key
//! (a position, a date) are not looked at.

use crm_collate::compare;
use serde_json::Value;
use std::cmp::Ordering;
use std::path::PathBuf;

fn corpus_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../corpus/v2.59.3")
}

/// `[{"name":{"firstName":"AscNullsLast"}}, ...]` -> [(["name","firstName"], ascending)]
fn order_keys(order_by: &Value) -> Vec<(Vec<String>, bool)> {
    let items: Vec<&Value> = match order_by {
        Value::Array(a) => a.iter().collect(),
        Value::Object(_) => vec![order_by],
        _ => return Vec::new(),
    };
    let mut keys = Vec::new();
    for item in items {
        let mut path = Vec::new();
        let mut cur = item;
        loop {
            match cur {
                Value::Object(m) if m.len() == 1 => {
                    let (k, v) = m.iter().next().unwrap();
                    path.push(k.clone());
                    cur = v;
                }
                Value::String(dir) => {
                    keys.push((path, dir.starts_with("Asc")));
                    break;
                }
                _ => break,
            }
        }
    }
    keys
}

/// The rows (the `node` of every edge) of the first connection in the answer.
fn rows(response: &Value) -> Vec<&Value> {
    let Some(data) = response.get("data").and_then(Value::as_object) else {
        return Vec::new();
    };
    for v in data.values() {
        if let Some(edges) = v.get("edges").and_then(Value::as_array) {
            return edges.iter().filter_map(|e| e.get("node")).collect();
        }
    }
    Vec::new()
}

fn at<'a>(row: &'a Value, path: &[String]) -> Option<&'a Value> {
    let mut cur = row;
    for p in path {
        cur = cur.get(p)?;
    }
    Some(cur)
}

fn looks_like_a_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 19 && b[4] == b'-' && b[7] == b'-' && b[10] == b'T'
}

#[derive(Default, Debug)]
struct Outcome {
    /// requests that carry an orderBy variable
    requests_with_order_by: usize,
    /// of those, ordered by a text field and answered with rows
    checked: usize,
    /// pairs of consecutive rows compared
    pairs: usize,
    /// ordered by a text field (the same field was text in an answer with rows) but answered without rows
    empty_answers: usize,
    out_of_order: Vec<String>,
}

fn check() -> Outcome {
    let mut out = Outcome::default();
    let mut files: Vec<_> = std::fs::read_dir(corpus_dir())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .collect();
    files.sort();
    let mut text_paths: Vec<Vec<String>> = Vec::new();
    let mut empty_candidates: Vec<Vec<String>> = Vec::new();
    for file in files {
        let name = file.file_name().unwrap().to_string_lossy().to_string();
        for line in std::fs::read_to_string(&file)
            .unwrap()
            .lines()
            .filter(|l| !l.trim().is_empty())
        {
            let rec: Value = serde_json::from_str(line).unwrap();
            let Some(order_by) = rec["request"]["body"]["variables"].get("orderBy") else {
                continue;
            };
            out.requests_with_order_by += 1;
            let rows = rows(&rec["response"]["body"]);
            let keys = order_keys(order_by);
            if rows.is_empty() {
                if let Some((p, _)) = keys.first() {
                    empty_candidates.push(p.clone());
                }
                continue;
            }
            // the maximal prefix of text keys
            let mut text_keys: Vec<(Vec<String>, bool)> = Vec::new();
            for (path, asc) in keys {
                let vals: Vec<&Value> = rows
                    .iter()
                    .filter_map(|r| at(r, &path))
                    .filter(|v| !v.is_null())
                    .collect();
                let is_text = !vals.is_empty()
                    && vals
                        .iter()
                        .all(|v| v.as_str().is_some_and(|s| !looks_like_a_timestamp(s)));
                if !is_text {
                    break;
                }
                text_keys.push((path, asc));
            }
            if text_keys.is_empty() {
                continue;
            }
            out.checked += 1;
            text_paths.push(text_keys[0].0.clone());
            let first = &text_keys[0].0;
            // nulls aside: rows whose first key is null are left out
            let table: Vec<Vec<Option<&str>>> = rows
                .iter()
                .filter(|r| at(r, first).is_some_and(|v| !v.is_null()))
                .map(|r| {
                    text_keys
                        .iter()
                        .map(|(p, _)| at(r, p).and_then(Value::as_str))
                        .collect()
                })
                .collect();
            for w in table.windows(2) {
                out.pairs += 1;
                for (k, (_, asc)) in text_keys.iter().enumerate() {
                    let (Some(a), Some(b)) = (w[0][k], w[1][k]) else {
                        break;
                    };
                    let mut o = compare(a, b).unwrap();
                    if !asc {
                        o = o.reverse();
                    }
                    match o {
                        Ordering::Less => break,
                        Ordering::Greater => {
                            out.out_of_order.push(format!(
                                "{name} seq {}: key {:?} {}: {a:?} before {b:?}",
                                rec["seq"],
                                text_keys[k].0,
                                if *asc { "asc" } else { "desc" }
                            ));
                            break;
                        }
                        Ordering::Equal => {}
                    }
                }
            }
        }
    }
    out.empty_answers = empty_candidates
        .iter()
        .filter(|p| text_paths.contains(p))
        .count();
    out
}

#[test]
fn recorded_answers_are_in_order_under_compare() {
    let r = check();
    eprintln!("{r:#?}");
    assert_eq!(
        r.requests_with_order_by, 147,
        "requests with an orderBy variable"
    );
    // the 18 requests of the corpus that order by a text field: 17 with rows, 1 answered empty
    assert_eq!(r.checked, 17, "text-ordered requests answered with rows");
    assert_eq!(
        r.empty_answers, 1,
        "text-ordered requests answered without rows"
    );
    assert_eq!(r.pairs, 499, "pairs of consecutive rows compared");
    assert!(
        r.out_of_order.is_empty(),
        "pairs out of order: {:#?}",
        r.out_of_order
    );
}
