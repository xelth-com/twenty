//! The golden data of `contract/v2.74.0/search/golden/`, which the reference's own Postgres answered
//! (`corpus/round/search-golden.sh`): vectors, queries, matches and both ranks, each compared as printed.

use std::path::PathBuf;

use crm_search::{
    document_text, rank_number, ts_rank, ts_rank_cd, unaccent, QueryError, SearchFieldType,
    TsQuery, TsVector,
};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn rows(name: &str) -> Vec<Value> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contract/v2.74.0/search/golden")
        .join(name);
    std::fs::read_to_string(path)
        .expect("the golden file")
        .lines()
        .map(|line| serde_json::from_str(line).expect("a line of JSON"))
        .collect()
}

fn sha256(text: &str) -> String {
    Sha256::digest(text)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn document(value: &Value) -> String {
    match value.as_str() {
        Some(text) => text.to_owned(),
        None => value["text"]
            .as_str()
            .expect("a text")
            .repeat(value["times"].as_u64().expect("a count") as usize),
    }
}

fn report(what: &str, asked: usize, different: Vec<String>) {
    println!("{what}: {asked} asked, {} different", different.len());
    assert!(
        different.is_empty(),
        "{what}: {} of {asked} different\n{}",
        different.len(),
        different[..different.len().min(12)].join("\n")
    );
}

#[test]
fn vectors_are_the_ones_of_postgres() {
    let rows = rows("vectors.jsonl");
    assert!(rows.len() > 3_000);
    let mut different = Vec::new();
    for row in &rows {
        let text = document(&row[0]);
        let vector = TsVector::new(&text).to_string();
        let same = match row[1].as_str() {
            Some(expected) => vector == expected,
            None => sha256(&vector) == row[1]["sha256"].as_str().expect("a hash"),
        };
        if !same {
            different.push(format!(
                "{}\n  ours     {vector:.300}\n  postgres {}",
                row[0], row[1]
            ));
        }
    }
    report("vectors", rows.len(), different);
}

#[test]
fn queries_are_the_ones_of_postgres() {
    let rows = rows("queries.jsonl");
    assert!(rows.len() > 9_000);
    let mut different = Vec::new();
    for row in &rows {
        let text = row[0].as_str().expect("a text");
        let ours = TsQuery::new(&unaccent(text)).map(|query| query.to_string());
        let same = match (&ours, row[1].as_str(), row[2].as_str()) {
            (Ok(query), Some(expected), _) => query == expected,
            (Err(QueryError::Postgres(message)), None, Some(error)) => error.starts_with(message),
            _ => false,
        };
        if !same {
            different.push(format!(
                "{text:.200}\n  ours     {ours:?}\n  postgres {} {}",
                row[1], row[2]
            ));
        }
    }
    report("queries", rows.len(), different);
}

#[test]
fn matches_and_ranks_are_the_ones_of_postgres() {
    let vectors: Vec<TsVector> = rows("vectors.jsonl")
        .iter()
        .map(|row| TsVector::new(&document(&row[0])))
        .collect();
    let queries: Vec<Option<TsQuery>> = rows("queries.jsonl")
        .iter()
        .map(|row| TsQuery::new(&unaccent(row[0].as_str().expect("a text"))).ok())
        .collect();
    let rows = rows("pairs.jsonl");
    assert!(rows.len() > 20_000);
    let mut different = Vec::new();
    let mut matching = 0;
    for row in &rows {
        let index = |at: usize| row[at].as_u64().expect("an index") as usize;
        let vector = &vectors[index(0)];
        let query = queries[index(1)].as_ref().expect("a query");
        let ours = (
            vector.matches(query),
            rank_number(ts_rank_cd(vector, query)),
            rank_number(ts_rank(vector, query)),
        );
        let expected = (
            index(2) == 1,
            row[3].as_f64().expect("a rank"),
            row[4].as_f64().expect("a rank"),
        );
        matching += usize::from(expected.0);
        if ours != expected {
            different.push(format!(
                "{vector:.200} @@ {query}\n  ours     {ours:?}\n  postgres {expected:?}"
            ));
        }
    }
    assert!(matching > 5_000);
    report("pairs", rows.len(), different);
}

#[test]
fn composite_fields_give_the_text_of_the_generated_column() {
    let rows = rows("composites.jsonl");
    let mut different = Vec::new();
    for row in &rows {
        let kind = SearchFieldType::from_name(row[0].as_str().expect("a type")).expect("a type");
        let ours = document_text(&[(kind, Some(&row[1]))]);
        if ours.as_deref() != Ok(row[2].as_str().expect("a text")) {
            different.push(format!(
                "{}\n  ours     {ours:?}\n  postgres {}",
                row[1], row[2]
            ));
        }
    }
    report("composite values", rows.len(), different);
}

#[test]
fn every_character_is_read_as_postgres_reads_it() {
    let blocks: Vec<u32> = (0..0x110)
        .filter(|block| !(0xD..0xE).contains(block))
        .collect();
    let rows = rows("sweep.jsonl");
    assert_eq!(rows.len(), blocks.len());
    let mut different = Vec::new();
    for (block, row) in blocks.iter().zip(&rows) {
        let first = (block * 0x1000).max(1);
        let lines: Vec<String> = (first..=block * 0x1000 + 0xFFF)
            .filter_map(char::from_u32)
            .map(|c| {
                format!(
                    "{}\n{}",
                    TsVector::new(&format!("a{c}b 1{c}2 {c}x-{c}")),
                    TsVector::new(&unaccent(&format!("a{c}b {c}")))
                )
            })
            .collect();
        if sha256(&lines.join("\n")) != row.as_str().expect("a hash") {
            different.push(format!("the block from U+{first:04X}"));
        }
    }
    report("blocks of 4096 characters", rows.len(), different);
}
