//! Ignore rules and normalisers (WP-006).
//!
//! Pure: parsing the TOML rule file, matching difference paths, and applying
//! normalisers to JSON values before comparison. No I/O.

use anyhow::{bail, Context, Result};
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Deserialize)]
struct RawFile {
    #[serde(default)]
    ignore: Vec<RawIgnore>,
    #[serde(default)]
    normalize: Vec<RawNormalize>,
}

#[derive(Debug, Deserialize)]
struct RawIgnore {
    path: String,
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawNormalize {
    pattern: String,
    replace: String,
    reason: Option<String>,
}

/// An `[[ignore]]` rule; `path` may contain `*`, matching exactly one
/// path segment, and `**`, matching one or more.
#[derive(Debug)]
pub struct IgnoreRule {
    segments: Vec<String>,
    pub reason: Option<String>,
}

impl IgnoreRule {
    /// `*` matches exactly one (non-empty) path segment, never more; `**`
    /// matches one or more (non-empty) segments (a value at any depth: the
    /// cursors of connections nested in records, WP-049).
    pub fn matches(&self, path: &str) -> bool {
        let segments: Vec<&str> = path.split('/').collect();
        match_segments(&self.segments, &segments)
    }
}

fn match_segments(pattern: &[String], path: &[&str]) -> bool {
    match pattern.split_first() {
        None => path.is_empty(),
        Some((p, rest)) if p == "**" => (1..=path.len()).any(|n| {
            path[..n].iter().all(|segment| !segment.is_empty()) && match_segments(rest, &path[n..])
        }),
        Some((p, rest)) => match path.split_first() {
            Some((s, tail)) if p == s || (p == "*" && !s.is_empty()) => match_segments(rest, tail),
            _ => false,
        },
    }
}

/// A `[[normalize]]` rule, compiled.
#[derive(Debug)]
pub struct Normalizer {
    regex: Regex,
    replace: String,
    pub reason: String,
}

impl Normalizer {
    /// The regular expression as written in the rule file.
    pub fn pattern(&self) -> &str {
        self.regex.as_str()
    }
}

/// A parsed ignore file.
#[derive(Debug, Default)]
pub struct Rules {
    ignores: Vec<IgnoreRule>,
    normalizers: Vec<Normalizer>,
    warnings: Vec<String>,
}

impl Rules {
    pub fn empty() -> Rules {
        Rules::default()
    }

    /// Parse the TOML text of an ignore file.
    ///
    /// An ignore rule without a reason is accepted with a warning; a
    /// normaliser without a reason is a usage error.
    pub fn parse(text: &str) -> Result<Rules> {
        let raw: RawFile = toml::from_str(text).context("invalid ignore file")?;
        let mut rules = Rules::default();
        for rule in raw.ignore {
            if rule.reason.as_deref().unwrap_or("").trim().is_empty() {
                rules
                    .warnings
                    .push(format!("ignore rule `{}` has no reason", rule.path));
            }
            rules.ignores.push(IgnoreRule {
                segments: rule.path.split('/').map(str::to_owned).collect(),
                reason: rule.reason,
            });
        }
        for norm in raw.normalize {
            let reason = match norm.reason {
                Some(r) if !r.trim().is_empty() => r,
                _ => bail!(
                    "normaliser `{}` has no reason: a normaliser without a reason is a usage error",
                    norm.pattern
                ),
            };
            let regex = Regex::new(&norm.pattern)
                .with_context(|| format!("invalid normaliser pattern `{}`", norm.pattern))?;
            rules.normalizers.push(Normalizer {
                regex,
                replace: norm.replace,
                reason,
            });
        }
        Ok(rules)
    }

    /// The first ignore rule matching a difference path, if any.
    pub fn match_ignore(&self, path: &str) -> Option<&IgnoreRule> {
        self.ignores.iter().find(|rule| rule.matches(path))
    }

    /// Apply every normaliser, in file order, to every string value of
    /// `value`, recursively. Other types pass through untouched.
    pub fn normalize(&self, value: &Value) -> Value {
        match value {
            Value::String(s) => Value::String(self.normalize_str(s)),
            Value::Array(items) => Value::Array(items.iter().map(|v| self.normalize(v)).collect()),
            Value::Object(map) => Value::Object(
                map.iter()
                    .map(|(k, v)| (k.clone(), self.normalize(v)))
                    .collect(),
            ),
            other => other.clone(),
        }
    }

    fn normalize_str(&self, s: &str) -> String {
        let mut out = s.to_owned();
        for norm in &self.normalizers {
            out = norm
                .regex
                .replace_all(&out, norm.replace.as_str())
                .into_owned();
        }
        out
    }

    /// The compiled normalisers, so a report can say what was normalised and why.
    pub fn normalizers(&self) -> &[Normalizer] {
        &self.normalizers
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rules(text: &str) -> Rules {
        Rules::parse(text).expect("parse")
    }

    #[test]
    fn exact_path_match() {
        let r = rules(
            r#"
[[ignore]]
path = "/extensions"
reason = "not native yet"
"#,
        );
        let hit = r.match_ignore("/extensions").expect("matched");
        assert_eq!(hit.reason.as_deref(), Some("not native yet"));
        assert!(r.match_ignore("/extensions/x").is_none());
        assert!(r.match_ignore("/extension").is_none());
    }

    #[test]
    fn star_matches_one_segment() {
        let r = rules(
            r#"
[[ignore]]
path = "/data/*/pageInfo/startCursor"
reason = "cursors are opaque"
"#,
        );
        assert!(r
            .match_ignore("/data/people/pageInfo/startCursor")
            .is_some());
        assert!(r
            .match_ignore("/data/companies/pageInfo/startCursor")
            .is_some());
        assert!(r
            .match_ignore("/data/people/edges/pageInfo/startCursor")
            .is_none());
    }

    #[test]
    fn star_does_not_span_segments() {
        let r = rules(
            r#"
[[ignore]]
path = "/a/*/d"
reason = "one segment only"
"#,
        );
        assert!(r.match_ignore("/a/b/c/d").is_none());
        assert!(r.match_ignore("/a/b/d").is_some());
    }

    #[test]
    fn double_star_matches_one_or_more_segments() {
        let r = rules(
            r#"
[[ignore]]
path = "/data/**/edges/*/cursor"
reason = "a cursor at any depth"
"#,
        );
        assert!(r.match_ignore("/data/people/edges/0/cursor").is_some());
        assert!(r
            .match_ignore("/data/company/people/edges/3/cursor")
            .is_some());
        assert!(r
            .match_ignore("/data/companies/edges/0/node/people/edges/1/cursor")
            .is_some());
        // at least one segment, and the rest of the path must follow
        assert!(r.match_ignore("/data/edges/0/cursor").is_none());
        assert!(r.match_ignore("/data/people/edges/0/id").is_none());
        assert!(r.match_ignore("/data/people/edges/0/cursor/x").is_none());
        assert!(r.match_ignore("/other/people/edges/0/cursor").is_none());
    }

    #[test]
    fn normaliser_hides_signing_tokens_only() {
        let r = rules(
            r#"
[[normalize]]
pattern = '(/file/[^?"]+)\?token=[A-Za-z0-9._-]+'
replace = '$1?token=T'
reason = "signed file URLs carry a token that expires"
"#,
        );
        let a = r.normalize(&json!("/file/abc123?token=Shh1.2-3"));
        let b = r.normalize(&json!("/file/abc123?token=Other9.8-7"));
        assert_eq!(a, b);
        let c = r.normalize(&json!("/file/other99?token=Shh1.2-3"));
        assert_ne!(a, c);
        // applies to strings nested in objects, leaves other types alone
        let nested = r.normalize(&json!({"url": "/file/x?token=A1", "n": 1}));
        assert_eq!(nested["url"], json!("/file/x?token=T"));
        assert_eq!(nested["n"], json!(1));
    }

    #[test]
    fn normaliser_without_reason_is_rejected() {
        let err = Rules::parse(
            r#"
[[normalize]]
pattern = 'x'
replace = 'y'
"#,
        )
        .unwrap_err();
        assert!(err.to_string().contains("no reason"));
    }

    #[test]
    fn ignore_without_reason_warns() {
        let r = rules("[[ignore]]\npath = \"/x\"\n");
        assert!(r.match_ignore("/x").unwrap().reason.is_none());
        assert_eq!(r.warnings().len(), 1);
    }

    #[test]
    fn empty_file_gives_no_rules() {
        let r = rules("");
        assert!(r.match_ignore("/anything").is_none());
        assert!(r.warnings().is_empty());
        assert_eq!(
            r.normalize(&json!("/file/a?token=Z")),
            json!("/file/a?token=Z")
        );
    }
}
