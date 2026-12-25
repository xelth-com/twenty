//! The frontend's own files (WP-066, part D): the gateway serves the directory `ECK_CRM_FRONT_DIR` the way the
//! reference serves its frontend - the files with their content types and cache headers, and the application's page for
//! every other GET or HEAD path - with the page carrying the settings the reference injects when it starts
//! (`docs/notes/current-user.md` section 6).
//!
//! **Path handling is strict, and stricter than the reference's** (which resolves `/assets/..%2findex.html` to the
//! unrendered page): a request path is cut into segments, each segment is percent-decoded exactly once, and a segment that
//! is empty, begins with a dot (`.`, `..`, `.env`), holds a separator (either), a NUL or another control character, a colon (a drive letter, an
//! alternate data stream), a `~` (a short name), ends in a dot or a space, or names a Windows device (`CON`, `NUL`,
//! `COM1`, `CON.txt`...) makes the whole path *not a file*. What survives is looked up on the file system and **must come
//! back, after the file system has resolved links and case, as exactly the segments that were asked for, under the
//! directory's own resolved path**: a link or junction that leads out, a case variant, a short name, a trailing dot
//! that Windows drops - none of them is served. A path that is not a file gets the application's page (when the client
//! accepts HTML) or a 404, never a byte of anything else.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::Context;
use axum::body::Body;
use axum::http::header::{self, HeaderMap, HeaderName, HeaderValue};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use crm_auth::Timestamp;
use serde_json::Value;

use crate::identity::reply::http_date;

/// The longest request path looked at.
const MAX_PATH_BYTES: usize = 4096;
/// The largest file served (the frontend's biggest is 1.2 MB).
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// Paths the reference's server handles itself: never the application's page (the first segment).
const SERVER_PATHS: [&str; 12] = [
    "graphql",
    "metadata",
    "admin-panel",
    "rest",
    "healthz",
    "client-config",
    "file",
    "files",
    "mcp",
    "auth",
    "webhooks",
    "eck",
];

/// The block of `index.html` that the reference rewrites when it starts, and what it becomes.
const CONFIG_BEGIN: &str = "<!-- BEGIN: Twenty Config -->";
const CONFIG_END: &str = "<!-- END: Twenty Config -->";
const ENV_SCRIPT: &str = r#"<script id="twenty-env-config">window._env_ = {};</script>"#;

/// The directory of the frontend and its application's page, rendered once.
pub struct Files {
    root: PathBuf,
    page: Vec<u8>,
}

impl std::fmt::Debug for Files {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Files").field("root", &self.root).finish()
    }
}

impl Files {
    /// Opens the directory: it must exist and hold an `index.html`, whose page is rendered with `client_config`
    /// (the body of `GET /client-config`). Nothing is created.
    pub async fn open(dir: &Path, client_config: &Value) -> anyhow::Result<Files> {
        let root = tokio::fs::canonicalize(dir)
            .await
            .with_context(|| format!("the frontend directory {} does not exist", dir.display()))?;
        let meta = tokio::fs::metadata(&root).await?;
        anyhow::ensure!(meta.is_dir(), "{} is not a directory", root.display());
        let index = root.join("index.html");
        let text = tokio::fs::read_to_string(&index).await.with_context(|| {
            format!(
                "the frontend directory {} has no readable index.html",
                root.display()
            )
        })?;
        let page = render_page(&text, client_config)
            .map_err(|e| anyhow::anyhow!("{}: {e}", index.display()))?;
        Ok(Files {
            root,
            page: page.into_bytes(),
        })
    }

    /// Answers one request that is not an API path's: a file, the application's page, or a 404.
    pub async fn serve(&self, method: &Method, raw_path: &str, headers: &HeaderMap) -> Response {
        let head = method == Method::HEAD;
        if !head && method != Method::GET {
            return not_found(method, raw_path);
        }
        if let Some(segments) = segments(raw_path) {
            if segments
                .first()
                .is_some_and(|s| SERVER_PATHS.contains(&s.as_str()))
            {
                return not_found(method, raw_path);
            }
            if !segments.is_empty() {
                if let Some(response) = self.file(&segments, head, headers).await {
                    return response;
                }
            }
        }
        if accepts_html(headers) {
            self.page_response(head)
        } else {
            not_found(method, raw_path)
        }
    }

    /// Whether a path is the server's (an API path): the page is never its answer.
    pub fn is_server_path(raw_path: &str) -> bool {
        raw_path
            .trim_start_matches('/')
            .split('/')
            .next()
            .is_some_and(|first| SERVER_PATHS.contains(&first))
    }

    fn page_response(&self, head: bool) -> Response {
        let mut response = Response::new(if head {
            Body::empty()
        } else {
            Body::from(self.page.clone())
        });
        let h = response.headers_mut();
        set(h, header::CONTENT_TYPE, "text/html; charset=utf-8");
        set(h, header::CACHE_CONTROL, "no-store");
        set(h, HeaderName::from_static("cdn-cache-control"), "no-store");
        set(
            h,
            HeaderName::from_static("cloudflare-cdn-cache-control"),
            "no-store",
        );
        set(h, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
        set(h, header::X_FRAME_OPTIONS, "SAMEORIGIN");
        set(
            h,
            HeaderName::from_static("permissions-policy"),
            "microphone=(self), camera=(self)",
        );
        set(
            h,
            header::CONTENT_SECURITY_POLICY,
            "frame-ancestors 'self'; object-src 'none'; base-uri 'self'; manifest-src 'self'",
        );
        set(h, header::CONTENT_LENGTH, &self.page.len().to_string());
        response
    }

    /// The file the segments name, if the file system agrees to exactly that name under the directory.
    async fn file(&self, segments: &[String], head: bool, headers: &HeaderMap) -> Option<Response> {
        let mut candidate = self.root.clone();
        for s in segments {
            candidate.push(s);
        }
        let resolved = tokio::fs::canonicalize(&candidate).await.ok()?;
        let relative = resolved.strip_prefix(&self.root).ok()?;
        let names: Vec<&str> = relative
            .components()
            .map(|c| match c {
                std::path::Component::Normal(n) => n.to_str(),
                _ => None,
            })
            .collect::<Option<_>>()?;
        if names.len() != segments.len()
            || names.iter().zip(segments).any(|(a, b)| *a != b.as_str())
        {
            return None;
        }
        let meta = tokio::fs::metadata(&resolved).await.ok()?;
        if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
            return None;
        }
        let modified_ms = meta
            .modified()
            .ok()
            .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
            .and_then(|d| i64::try_from(d.as_millis()).ok())
            .unwrap_or(0);
        let etag = format!("W/\"{:x}-{:x}\"", meta.len(), modified_ms);
        let mut response = Response::new(Body::empty());
        let h = response.headers_mut();
        set(h, header::CACHE_CONTROL, "public, max-age=0");
        set(h, header::ACCEPT_RANGES, "bytes");
        set(h, header::LAST_MODIFIED, &http_date(Timestamp(modified_ms)));
        set(h, header::ETAG, &etag);
        set(
            h,
            header::CONTENT_TYPE,
            content_type(names.last().copied().unwrap_or("")),
        );
        if if_none_match(headers, &etag) {
            *response.status_mut() = StatusCode::NOT_MODIFIED;
            return Some(response);
        }
        let bytes = tokio::fs::read(&resolved).await.ok()?;
        let total = bytes.len() as u64;
        let (status, body, content_range) = match byte_range(headers, total) {
            RangeAsked::Whole => (StatusCode::OK, bytes, None),
            RangeAsked::Part(from, to) => {
                let slice = bytes.get(from as usize..=to as usize)?.to_vec();
                (
                    StatusCode::PARTIAL_CONTENT,
                    slice,
                    Some(format!("bytes {from}-{to}/{total}")),
                )
            }
            RangeAsked::Unsatisfiable => {
                let mut r = Response::new(Body::empty());
                *r.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
                set(
                    r.headers_mut(),
                    header::CONTENT_RANGE,
                    &format!("bytes */{total}"),
                );
                return Some(r);
            }
        };
        let h = response.headers_mut();
        set(h, header::CONTENT_LENGTH, &body.len().to_string());
        if let Some(range) = content_range {
            set(h, header::CONTENT_RANGE, &range);
        }
        *response.status_mut() = status;
        if !head {
            *response.body_mut() = Body::from(body);
        }
        Some(response)
    }
}

fn set<K: axum::http::header::IntoHeaderName>(h: &mut HeaderMap, name: K, value: &str) {
    if let Ok(v) = HeaderValue::from_str(value) {
        h.insert(name, v);
    }
}

/// The reference's 404 for a path that is not served: `{"message":"Cannot GET /x","error":"Not Found","statusCode":404}`.
fn not_found(method: &Method, raw_path: &str) -> Response {
    let shown: String = raw_path
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect();
    let body = serde_json::json!({
        "message": format!("Cannot {method} {shown}"),
        "error": "Not Found",
        "statusCode": 404,
    });
    let mut response = Response::new(Body::from(body.to_string()));
    *response.status_mut() = StatusCode::NOT_FOUND;
    set(
        response.headers_mut(),
        header::CONTENT_TYPE,
        "application/json; charset=utf-8",
    );
    response
}

/// The content type of a file name, as the reference sends it (observed for each extension the frontend has).
pub fn content_type(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("html") => "text/html; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("txt") => "text/plain; charset=utf-8",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("map") => "application/json; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Windows names that are devices whatever follows the first dot.
fn is_device_name(segment: &str) -> bool {
    let stem = segment
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || (stem.chars().count() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem
            .chars()
            .nth(3)
            // Windows reserves the superscript digits too (`COM¹`, `LPT²`)
            .is_some_and(|c: char| c.is_ascii_digit() || matches!(c, '¹' | '²' | '³')))
}

/// Percent-decodes one segment, once. `None` for an invalid escape or a result that is not UTF-8.
fn decode_once(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'%' {
            let hi = bytes.get(i + 1).copied().and_then(hex_value)?;
            let lo = bytes.get(i + 2).copied().and_then(hex_value)?;
            out.push(hi * 16 + lo);
            i += 3;
        } else {
            out.push(b);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_value(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// The segments of a request path that could name a file under a directory, or `None` when the path cannot be one.
/// `/` is the empty list (the page). The query and fragment are not part of a path and are cut off first.
pub fn segments(raw_path: &str) -> Option<Vec<String>> {
    let path = raw_path.split(['?', '#']).next().unwrap_or("");
    if path.len() > MAX_PATH_BYTES || !path.starts_with('/') || path.contains('\\') {
        return None;
    }
    let rest = &path[1..];
    if rest.is_empty() {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for raw in rest.split('/') {
        let s = decode_once(raw)?;
        // a name that begins with a dot is never a file of the frontend (it has none): `.env`, `.git` and the like
        // are not served even when the configured directory holds them (the reference's static handler ignores
        // dot-files as well); this covers `.` and `..`
        let bad = s.is_empty()
            || s.starts_with('.')
            || s.chars().any(|c| {
                c.is_control()
                    || matches!(
                        c,
                        '/' | '\\' | ':' | '~' | '*' | '?' | '"' | '<' | '>' | '|'
                    )
            })
            || s.ends_with('.')
            || s.ends_with(' ')
            || is_device_name(&s);
        if bad {
            return None;
        }
        out.push(s);
    }
    Some(out)
}

/// Whether the client accepts HTML: no `Accept` does; otherwise a media range that covers `text/html` with a quality
/// above zero.
pub fn accepts_html(headers: &HeaderMap) -> bool {
    let Some(value) = headers.get(header::ACCEPT) else {
        return true;
    };
    let Ok(text) = value.to_str() else {
        return false;
    };
    text.split(',').any(|item| {
        let mut parts = item.split(';');
        let range = parts.next().unwrap_or("").trim().to_ascii_lowercase();
        let q = parts
            .filter_map(|p| p.trim().strip_prefix("q="))
            .filter_map(|q| q.trim().parse::<f32>().ok())
            .next()
            .unwrap_or(1.0);
        q > 0.0 && matches!(range.as_str(), "text/html" | "text/*" | "*/*" | "*/html")
    })
}

fn if_none_match(headers: &HeaderMap, etag: &str) -> bool {
    let Some(value) = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    let weak = |t: &str| t.trim().trim_start_matches("W/").to_owned();
    value.trim() == "*" || value.split(',').any(|t| weak(t) == weak(etag))
}

enum RangeAsked {
    Whole,
    Part(u64, u64),
    Unsatisfiable,
}

/// A single `bytes=` range (`a-b`, `a-`, `-n`); anything else (several ranges, another unit, text that is not a
/// range) is the whole file, as the reference answers it.
fn byte_range(headers: &HeaderMap, total: u64) -> RangeAsked {
    let Some(value) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) else {
        return RangeAsked::Whole;
    };
    let Some(spec) = value.trim().strip_prefix("bytes=") else {
        return RangeAsked::Whole;
    };
    if spec.contains(',') {
        return RangeAsked::Whole;
    }
    let Some((a, b)) = spec.split_once('-') else {
        return RangeAsked::Whole;
    };
    let (a, b) = (a.trim(), b.trim());
    let (from, to) = match (a.parse::<u64>().ok(), b.parse::<u64>().ok()) {
        (Some(from), Some(to)) => (from, to.min(total.saturating_sub(1))),
        (Some(from), None) if b.is_empty() => (from, total.saturating_sub(1)),
        (None, Some(n)) if a.is_empty() && n > 0 => {
            (total.saturating_sub(n), total.saturating_sub(1))
        }
        _ => return RangeAsked::Whole,
    };
    if total == 0 || from > to || from >= total {
        RangeAsked::Unsatisfiable
    } else {
        RangeAsked::Part(from, to)
    }
}

/// `index.html` as the reference serves it: the configuration block replaced by an empty `_env_`, and the client
/// configuration and the iframe media permissions put before `</head>`.
pub fn render_page(index: &str, client_config: &Value) -> Result<String, String> {
    let begin = index
        .find(CONFIG_BEGIN)
        .ok_or("index.html has no `BEGIN: Twenty Config` marker")?;
    let end = index
        .find(CONFIG_END)
        .filter(|e| *e > begin)
        .ok_or("index.html has no `END: Twenty Config` marker after the begin marker")?;
    let head = index
        .find("</head>")
        .filter(|h| *h > end)
        .ok_or("index.html has no `</head>` after the configuration block")?;
    let json = script_safe(&client_config.to_string());
    let mut out = String::with_capacity(index.len() + json.len() + 256);
    out.push_str(&index[..begin]);
    out.push_str(ENV_SCRIPT);
    out.push_str(&index[end + CONFIG_END.len()..head]);
    out.push_str(&format!(
        "<script id=\"twenty-client-config\" type=\"application/json\">{json}</script>\n\
         <script id=\"twenty-iframe-media-permissions\" type=\"application/json\">[]</script>\n"
    ));
    out.push_str(&index[head..]);
    Ok(out)
}

/// JSON that may sit inside a `<script>`: no `<`, so no `</script>` and no comment opener can be written in it.
fn script_safe(json: &str) -> String {
    json.replace('<', "\\u003c")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_paths_are_segments() {
        assert_eq!(segments("/"), Some(vec![]));
        assert_eq!(
            segments("/assets/index-Hh4R1AsF.js"),
            Some(vec!["assets".into(), "index-Hh4R1AsF.js".into()])
        );
        assert_eq!(
            segments("/manifest.json?x=1#y"),
            Some(vec!["manifest.json".into()])
        );
        assert_eq!(segments("/a%20b.txt"), Some(vec!["a b.txt".into()]));
    }

    #[test]
    fn every_escape_attempt_is_not_a_path() {
        let attempts = [
            "/..",
            "/../x",
            "/assets/../../secret",
            "/assets/..",
            "/./x",
            "/%2e%2e/x",
            "/%2E%2E/x",
            "/assets/%2e%2e%2f%2e%2e%2fsecret",
            "/assets/..%2fsecret",
            "/assets/..%5csecret",
            "/%5c..%5csecret",
            "/assets/%252e%252e%252fsecret", // decoded once: `%2e%2e%2fsecret` is a name with a `%`? no: `%252e` -> `%2e`
            "/x%00.css",
            "/x\u{0}",
            "//secret",
            "/assets//secret",
            "/etc/passwd/",
            "assets/x",
            "",
            "/C:/Windows/win.ini",
            "/c:/x",
            "/C:\\x",
            "/%43%3a/x",
            "//host/share",
            "/\\\\host\\share",
            "/assets\\index.js",
            "/index.html::$DATA",
            "/index.html:stream",
            "/CON",
            "/con",
            "/NUL",
            "/COM1",
            "/lpt9",
            "/CON.txt",
            "/con.tar.gz",
            "/assets/CON",
            "/PRN ",
            "/AUX.",
            "/CONIN$",
            "/INDEX~1.HTM",
            "/index.html.",
            "/index.html ",
            "/x%0a",
            "/x%7f",
            "/x%",
            "/x%zz",
            "/x%c3", // not UTF-8
            "/a*b",
            "/.env",
            "/.git/config",
            "/assets/.hidden.js",
            "/%2eenv",
            "/COM¹",
            "/lpt²",
            "/COM³.txt",
            "/a?b/..",
        ];
        for a in attempts {
            // the query tail may legitimately cut `/a?b/..` to `/a`; every other attempt must not be a path
            if a == "/a?b/.." {
                assert_eq!(segments(a), Some(vec!["a".into()]));
                continue;
            }
            // `%252e%252e%252f` decodes once to `%2e%2e%2f` - a harmless name that no file has
            if a.contains("%252e") {
                assert!(
                    segments(a).is_some_and(|s| s.iter().all(|x| x != ".." && !x.contains('/'))),
                    "{a}"
                );
                continue;
            }
            assert_eq!(segments(a), None, "{a:?} must not be a path");
        }
        let long = format!("/{}", "a".repeat(MAX_PATH_BYTES));
        assert_eq!(segments(&long), None);
    }

    #[test]
    fn the_page_is_the_index_with_three_changes() {
        let index = "<html><head>\n<!-- BEGIN: Twenty Config -->\n<script id=\"twenty-env-config\">\nwindow._env_ = {\n};\n</script>\n<!-- END: Twenty Config -->\n<title>x</title></head><body></body></html>";
        let page = render_page(
            index,
            &serde_json::json!({"serverUrl": "http://h:1", "x": "</script>"}),
        )
        .unwrap();
        assert!(page.contains(r#"<script id="twenty-env-config">window._env_ = {};</script>"#));
        assert!(page.contains(r#"<script id="twenty-client-config" type="application/json">{"serverUrl":"http://h:1","x":"\u003c/script>"}</script>"#));
        assert!(page.contains(
            r#"<script id="twenty-iframe-media-permissions" type="application/json">[]</script>"#
        ));
        assert!(!page.contains("BEGIN: Twenty Config") && !page.contains("This will be"));
        assert!(page.find("twenty-client-config").unwrap() < page.find("</head>").unwrap());
        assert!(page.contains("<title>x</title>"));
        assert!(render_page("<html><head></head></html>", &serde_json::json!({})).is_err());
    }

    #[test]
    fn the_accept_rule_is_the_references() {
        let h = |v: Option<&str>| {
            let mut m = HeaderMap::new();
            if let Some(v) = v {
                m.insert(header::ACCEPT, HeaderValue::from_str(v).unwrap());
            }
            m
        };
        for yes in [
            None,
            Some("text/html"),
            Some("TEXT/HTML"),
            Some("*/*"),
            Some("text/*"),
            Some("*/*;q=0.1"),
            Some("application/json, text/plain, */*"),
        ] {
            assert!(accepts_html(&h(yes)), "{yes:?}");
        }
        for no in [
            Some("application/json"),
            Some("text/plain"),
            Some("application/*"),
            Some("application/json;q=1, text/html;q=0"),
            Some("image/png"),
        ] {
            assert!(!accepts_html(&h(no)), "{no:?}");
        }
    }

    #[test]
    fn ranges_are_single_and_bounded() {
        let range = |v: &str| {
            let mut m = HeaderMap::new();
            m.insert(header::RANGE, HeaderValue::from_str(v).unwrap());
            byte_range(&m, 1000)
        };
        assert!(matches!(range("bytes=0-99"), RangeAsked::Part(0, 99)));
        assert!(matches!(range("bytes=990-"), RangeAsked::Part(990, 999)));
        assert!(matches!(range("bytes=-10"), RangeAsked::Part(990, 999)));
        assert!(matches!(range("bytes=0-5000"), RangeAsked::Part(0, 999)));
        assert!(matches!(range("bytes=2000-"), RangeAsked::Unsatisfiable));
        assert!(matches!(range("bytes=5-1"), RangeAsked::Unsatisfiable));
        assert!(matches!(range("bytes=0-1,5-6"), RangeAsked::Whole));
        assert!(matches!(range("items=0-1"), RangeAsked::Whole));
        assert!(matches!(range("bytes=a-b"), RangeAsked::Whole));
    }

    #[test]
    fn content_types_are_the_observed_ones() {
        assert_eq!(
            content_type("index-Hh4R1AsF.js"),
            "text/javascript; charset=utf-8"
        );
        assert_eq!(content_type("a.css"), "text/css; charset=utf-8");
        assert_eq!(
            content_type("manifest.json"),
            "application/json; charset=utf-8"
        );
        assert_eq!(content_type("g.svg"), "image/svg+xml");
        assert_eq!(content_type("f.woff2"), "font/woff2");
        assert_eq!(content_type("f.ttf"), "font/ttf");
        assert_eq!(content_type("noext"), "application/octet-stream");
    }

    #[test]
    fn server_paths_are_never_the_page() {
        for p in [
            "/graphql",
            "/metadata",
            "/admin-panel",
            "/rest/people",
            "/healthz",
            "/client-config",
            "/file/x",
            "/eck/healthz",
        ] {
            assert!(Files::is_server_path(p), "{p}");
        }
        for p in [
            "/",
            "/objects/people",
            "/assets/x.js",
            "/settings/restore",
            "/settings/admin-panel",
        ] {
            assert!(!Files::is_server_path(p), "{p}");
        }
    }
}
