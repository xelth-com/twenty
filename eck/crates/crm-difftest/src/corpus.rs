//! Reading recorded request files (WP-005, section "File format") for replay.
//!
//! One JSON object per line; blank lines are skipped. Only the format is
//! known here - which requests may be replayed is decided by the caller.

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One recorded line: the request as it passed the gateway, and its answer.
#[derive(Debug, Deserialize)]
pub struct Record {
    /// Counts from 1 per file.
    pub seq: u64,
    // Part of the recorded file format; read but deliberately not used by replay.
    #[serde(default)]
    #[allow(dead_code)]
    pub principal: String,
    pub request: RecordedRequest,
    /// Present in files written by the recorder; never used for comparison
    /// (A's live answer is the reference), so it is parsed but not read.
    #[serde(default)]
    #[allow(dead_code)]
    pub response: Option<RecordedResponse>,
}

#[derive(Debug, Deserialize)]
pub struct RecordedRequest {
    pub method: String,
    pub path: String,
    /// The URL query string, without the leading '?'.
    #[serde(default)]
    pub query: String,
    /// Lower-cased keys, from the recorder's whitelist.
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    /// The parsed JSON body, `null` when the request had none.
    #[serde(default)]
    pub body: Value,
}

#[derive(Debug, Deserialize)]
pub struct RecordedResponse {
    // Recorded-file-format fields; parsed so the format is checked, never compared.
    #[allow(dead_code)]
    pub status: u16,
    #[serde(default)]
    #[allow(dead_code)]
    pub body: Value,
}

/// A record together with the corpus file it came from.
#[derive(Debug)]
pub struct Entry {
    pub file: PathBuf,
    pub record: Record,
}

impl RecordedRequest {
    /// The GraphQL query text, when the body is an object with a string `query`.
    pub fn graphql_query(&self) -> Option<&str> {
        self.body.as_object()?.get("query")?.as_str()
    }

    /// The GraphQL operation name, when the body carries one.
    pub fn operation_name(&self) -> Option<&str> {
        self.body.as_object()?.get("operationName")?.as_str()
    }

    /// Path plus query string: the target to replay against a base URL.
    pub fn target(&self) -> String {
        if self.query.is_empty() {
            self.path.clone()
        } else {
            format!("{}?{}", self.path, self.query)
        }
    }

    /// The body serialised for replay; empty when the record has none.
    pub fn body_bytes(&self) -> Vec<u8> {
        if self.body.is_null() {
            Vec::new()
        } else {
            serde_json::to_vec(&self.body).unwrap_or_default()
        }
    }
}

/// Load every record from every corpus file, in the order given.
pub fn load(paths: impl IntoIterator<Item = impl AsRef<Path>>) -> Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for path in paths {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading corpus file {}", path.display()))?;
        for (idx, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let record: Record = serde_json::from_str(line).with_context(|| {
                format!("{}:{}: not a valid record line", path.display(), idx + 1)
            })?;
            entries.push(Entry {
                file: path.to_path_buf(),
                record,
            });
        }
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = r#"{"seq":1,"principal":"demo-admin","request":{"method":"POST","path":"/graphql","query":"","headers":{"content-type":"application/json","x-locale":"en"},"body":{"query":"{ people { id } }","variables":{}}},"response":{"status":200,"body":{"data":{}}}}"#;

    fn parse_one(line: &str) -> Record {
        serde_json::from_str(line).expect("valid record")
    }

    #[test]
    fn parses_the_wp005_example_line() {
        let r = parse_one(EXAMPLE);
        assert_eq!(r.seq, 1);
        assert_eq!(r.principal, "demo-admin");
        assert_eq!(r.request.method, "POST");
        assert_eq!(r.request.path, "/graphql");
        assert_eq!(r.request.headers["content-type"], "application/json");
        assert_eq!(r.request.graphql_query(), Some("{ people { id } }"));
        assert_eq!(r.request.target(), "/graphql");
        let response = r.response.expect("response");
        assert_eq!(response.status, 200);
    }

    #[test]
    fn optional_fields_default() {
        let r = parse_one(r#"{"seq":7,"request":{"method":"GET","path":"/rest/health"}}"#);
        assert_eq!(r.principal, "");
        assert!(r.response.is_none());
        assert!(r.request.headers.is_empty());
        assert!(r.request.body.is_null());
        assert_eq!(r.request.body_bytes(), Vec::<u8>::new());
        assert_eq!(r.request.target(), "/rest/health");
        assert_eq!(r.request.graphql_query(), None);
        assert_eq!(r.request.operation_name(), None);
    }

    #[test]
    fn target_appends_query_string_and_body_serialises() {
        let r = parse_one(
            r#"{"seq":2,"request":{"method":"GET","path":"/objects","query":"filter=person&limit=1"}}"#,
        );
        assert_eq!(r.request.target(), "/objects?filter=person&limit=1");
        let r = parse_one(
            r#"{"seq":3,"request":{"method":"POST","path":"/graphql","body":{"query":"query Q { node { id } }","operationName":"Q"}}}"#,
        );
        assert_eq!(r.request.operation_name(), Some("Q"));
        let bytes = String::from_utf8(r.request.body_bytes()).expect("utf-8");
        assert!(bytes.contains(r#""operationName":"Q""#));
    }

    #[test]
    fn load_reads_files_and_skips_blank_lines() {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "crm-difftest-corpus-{}-load-blank.jsonl",
            std::process::id()
        ));
        std::fs::write(&path, format!("{EXAMPLE}\n\n{EXAMPLE}\n")).expect("write");
        let entries = load([&path]).expect("load");
        std::fs::remove_file(&path).ok();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].record.seq, 1);
        assert_eq!(entries[1].file, path);
    }

    #[test]
    fn invalid_line_is_an_error_naming_file_and_line() {
        let mut path = std::env::temp_dir();
        path.push(format!(
            "crm-difftest-corpus-{}-bad-line.jsonl",
            std::process::id()
        ));
        std::fs::write(&path, "{not json\n").expect("write");
        let err = load([&path]).unwrap_err().to_string();
        std::fs::remove_file(&path).ok();
        assert!(err.contains(":1:"), "error names file and line: {err}");
    }
}
