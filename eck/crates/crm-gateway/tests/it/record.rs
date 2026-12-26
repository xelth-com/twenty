//! Integration tests of the request recorder (WP-005 acceptance table).
//!
//! Every test starts its own mock upstream and gateway on ephemeral
//! 127.0.0.1 ports and records into its own fresh directory under the system
//! temp directory. The writer runs in the background, so tests poll the file
//! instead of sleeping, and "no line" assertions use a barrier: a normal
//! request sent afterwards, whose line must be the only one in the file.
//! Nothing reads or writes process environment variables.

use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::extract::Request;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::Router;
use crm_gateway::app;
use crm_gateway::config::{Config, RecordConfig};
use crm_gateway::record::{Recorder, RecorderHandle};
use serde_json::{json, Value};
use tokio::net::TcpListener;

const TEST_DEADLINE: Duration = Duration::from_secs(30);
const POLL_EVERY: Duration = Duration::from_millis(20);
const POLL_FOR: Duration = Duration::from_secs(5);

const COOKIE_VALUE: &str = "session=SECRET-COOKIE-VALUE-4f1c";
const AUTH_VALUE: &str = "Bearer SECRET-AUTH-VALUE-9a77";
const SET_COOKIE_VALUE: &str = "token=SECRET-SET-COOKIE-VALUE-c0de; Path=/";

const BIG: usize = 2 * 1024 * 1024;

// ---------------------------------------------------------------- helpers

async fn with_deadline<F: Future>(f: F) -> F::Output {
    tokio::time::timeout(TEST_DEADLINE, f)
        .await
        .expect("test deadline")
}

/// The body the mock upstream returns for `/big`: valid JSON, exactly 2 MiB.
fn big_body() -> String {
    format!("[\"{}\"]", "x".repeat(BIG - 4))
}

/// The mock upstream. It reads the request body, then answers by path.
async fn mock(req: Request) -> Response {
    let (parts, body) = req.into_parts();
    let _ = axum::body::to_bytes(body, usize::MAX).await.unwrap();
    let json_type = (header::CONTENT_TYPE, "application/json");
    match parts.uri.path() {
        "/html" => ([(header::CONTENT_TYPE, "text/html")], "<html></html>").into_response(),
        "/sse" => ([(header::CONTENT_TYPE, "text/event-stream")], "data: 1\n\n").into_response(),
        "/big" => ([json_type], big_body()).into_response(),
        "/badjson" => ([json_type], "{bad").into_response(),
        "/gqlresp" => (
            [(
                header::CONTENT_TYPE,
                "application/graphql-response+json; charset=utf-8",
            )],
            r#"{"data":{"viaPlusJson":true}}"#,
        )
            .into_response(),
        "/graphql" => (
            [json_type, (header::SET_COOKIE, SET_COOKIE_VALUE)],
            r#"{"data":{"ok":true}}"#,
        )
            .into_response(),
        _ => ([json_type], r#"{"echo":true}"#).into_response(),
    }
}

fn config_for(upstream: String) -> Config {
    Config {
        listen: "127.0.0.1:0".parse().unwrap(),
        upstream,
        connect_timeout: Duration::from_millis(5000),
    }
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
}

async fn serve(router: Router, connect_info: bool) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        if connect_info {
            axum::serve(
                listener,
                router.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .await
            .unwrap();
        } else {
            axum::serve(listener, router).await.unwrap();
        }
    });
    addr
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A unique, not yet existing directory under the system temp directory.
fn fresh_dir() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "eck-record-test-{}-{}-{nanos}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ))
}

/// A running gateway that records into `dir`; the directory is removed when
/// the rig is dropped.
struct Rig {
    gateway: SocketAddr,
    dir: PathBuf,
    _handle: RecorderHandle,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    async fn start() -> Rig {
        let upstream = serve(Router::new().fallback(mock), false).await;
        let dir = fresh_dir();
        let record = RecordConfig {
            dir: dir.clone(),
            principal: "demo-admin".to_owned(),
        };
        let (recorder, handle) = Recorder::start(&record).await.unwrap();
        let router =
            app::router_with_recorder(&config_for(format!("http://{upstream}")), Some(recorder))
                .unwrap();
        Rig {
            gateway: serve(router, true).await,
            dir,
            _handle: handle,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.gateway)
    }

    /// The text of the recording file, cut after its last complete line.
    fn text(&self) -> String {
        let Some(path) = std::fs::read_dir(&self.dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("rec-") && name.ends_with(".jsonl"))
            })
        else {
            return String::new();
        };
        let text = std::fs::read_to_string(path).unwrap_or_default();
        match text.rfind('\n') {
            Some(end) => text[..=end].to_owned(),
            None => String::new(),
        }
    }

    fn lines(&self) -> Vec<Value> {
        self.text()
            .lines()
            .map(|line| serde_json::from_str(line).expect("each line is JSON"))
            .collect()
    }

    /// Polls until the file holds at least `n` complete lines.
    async fn wait_for_lines(&self, n: usize) -> Vec<Value> {
        let start = Instant::now();
        loop {
            let lines = self.lines();
            if lines.len() >= n {
                return lines;
            }
            assert!(
                start.elapsed() < POLL_FOR,
                "waited for {n} lines, the file has {}",
                lines.len()
            );
            tokio::time::sleep(POLL_EVERY).await;
        }
    }

    /// Sends a normal JSON request to `/barrier`, waits for its line and
    /// returns the whole file: everything recorded before it is in there.
    async fn barrier(&self) -> Vec<Value> {
        let resp = client()
            .post(self.url("/barrier"))
            .header("content-type", "application/json")
            .body("{}")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let _ = resp.bytes().await.unwrap();
        let start = Instant::now();
        loop {
            let lines = self.lines();
            if lines
                .iter()
                .any(|line| line["request"]["path"] == "/barrier")
            {
                return lines;
            }
            assert!(start.elapsed() < POLL_FOR, "the barrier was not recorded");
            tokio::time::sleep(POLL_EVERY).await;
        }
    }

    async fn assert_nothing_but_the_barrier(&self) {
        let lines = self.barrier().await;
        assert_eq!(lines.len(), 1, "an extra line was recorded: {lines:?}");
    }
}

async fn post_json(rig: &Rig, path: &str, body: &str) -> reqwest::Response {
    client()
        .post(rig.url(path))
        .header("content-type", "application/json")
        .body(body.to_owned())
        .send()
        .await
        .unwrap()
}

// ------------------------------------------------------------------ tests

#[tokio::test]
async fn t1_basic() {
    with_deadline(async {
        let rig = Rig::start().await;
        let resp = post_json(&rig, "/graphql?x=1", r#"{"query":"{ a }","variables":{}}"#).await;
        assert_eq!(resp.status(), 200);
        assert_eq!(resp.text().await.unwrap(), r#"{"data":{"ok":true}}"#);
        let lines = rig.wait_for_lines(1).await;
        assert_eq!(lines.len(), 1);
        let line = &lines[0];
        assert_eq!(line["seq"], 1);
        assert_eq!(line["principal"], "demo-admin");
        assert_eq!(line["request"]["method"], "POST");
        assert_eq!(line["request"]["path"], "/graphql");
        assert_eq!(line["request"]["query"], "x=1");
        assert_eq!(
            line["request"]["body"],
            json!({"query": "{ a }", "variables": {}})
        );
        assert_eq!(
            line["request"]["headers"]["content-type"],
            "application/json"
        );
        assert_eq!(line["response"]["status"], 200);
        assert_eq!(line["response"]["body"], json!({"data": {"ok": true}}));
    })
    .await;
}

#[tokio::test]
async fn t2_secrets_are_never_written() {
    with_deadline(async {
        let rig = Rig::start().await;
        let resp = client()
            .post(rig.url("/graphql"))
            .header("content-type", "application/json")
            .header("cookie", COOKIE_VALUE)
            .header("authorization", AUTH_VALUE)
            .header("x-twenty-session-cookie", "kept-as-specified")
            .body("{}")
            .send()
            .await
            .unwrap();
        // The client still gets the Set-Cookie header: recording changes nothing.
        assert_eq!(resp.headers()[header::SET_COOKIE], SET_COOKIE_VALUE);
        let _ = resp.bytes().await.unwrap();
        rig.wait_for_lines(1).await;
        let file = rig.text();
        assert!(file.contains("/graphql"), "the pair was not recorded");
        assert!(file.contains("kept-as-specified"));
        for secret in [COOKIE_VALUE, AUTH_VALUE, SET_COOKIE_VALUE] {
            assert!(!file.contains(secret), "{secret} leaked into the file");
        }
        for fragment in [
            "SECRET-COOKIE-VALUE-4f1c",
            "SECRET-AUTH-VALUE-9a77",
            "SECRET-SET-COOKIE-VALUE-c0de",
        ] {
            assert!(!file.contains(fragment), "{fragment} leaked into the file");
        }
    })
    .await;
}

#[tokio::test]
async fn t3_non_json_responses_are_skipped() {
    with_deadline(async {
        let rig = Rig::start().await;
        for path in ["/html", "/sse"] {
            let resp = post_json(&rig, path, "{}").await;
            assert_eq!(resp.status(), 200);
            let _ = resp.bytes().await.unwrap();
        }
        rig.assert_nothing_but_the_barrier().await;
    })
    .await;
}

#[tokio::test]
async fn a_plus_json_response_type_is_recorded() {
    with_deadline(async {
        let rig = Rig::start().await;
        let resp = post_json(&rig, "/gqlresp", r#"{"query":"{ a }"}"#).await;
        assert_eq!(resp.status(), 200);
        let _ = resp.bytes().await.unwrap();
        let lines = rig.wait_for_lines(1).await;
        assert_eq!(
            lines[0]["response"]["body"],
            json!({"data": {"viaPlusJson": true}})
        );
    })
    .await;
}

#[tokio::test]
async fn t4_large_response_is_skipped_and_reaches_the_client_intact() {
    with_deadline(async {
        let rig = Rig::start().await;
        let resp = post_json(&rig, "/big", "{}").await;
        assert_eq!(resp.status(), 200);
        let received = resp.bytes().await.unwrap();
        let sent = big_body();
        assert_eq!(received.len(), BIG);
        assert!(
            received.as_ref() == sent.as_bytes(),
            "the 2 MiB body was altered"
        );
        rig.assert_nothing_but_the_barrier().await;
    })
    .await;
}

#[tokio::test]
async fn t5_off_by_default() {
    with_deadline(async {
        assert_eq!(RecordConfig::from_lookup(|_| None), None);

        let upstream = serve(Router::new().fallback(mock), false).await;
        let router = app::router(&config_for(format!("http://{upstream}"))).unwrap();
        let gateway = serve(router, true).await;
        // An empty directory that nothing is ever told about.
        let dir = fresh_dir();
        std::fs::create_dir_all(&dir).unwrap();
        let resp = client()
            .post(format!("http://{gateway}/graphql"))
            .header("content-type", "application/json")
            .body("{}")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        assert_eq!(resp.text().await.unwrap(), r#"{"data":{"ok":true}}"#);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    })
    .await;
}

#[tokio::test]
async fn t6_seq_runs_from_one_without_gaps() {
    with_deadline(async {
        let rig = Rig::start().await;
        for i in 0..5 {
            post_json(&rig, "/graphql", &format!(r#"{{"i":{i}}}"#))
                .await
                .bytes()
                .await
                .unwrap();
        }
        // A burst of concurrent requests, a skipped one in the middle.
        let burst = (0..10).map(|i| {
            let url = rig.url("/graphql");
            async move {
                client()
                    .post(url)
                    .header("content-type", "application/json")
                    .body(format!(r#"{{"burst":{i}}}"#))
                    .send()
                    .await
                    .unwrap()
                    .bytes()
                    .await
                    .unwrap();
            }
        });
        post_json(&rig, "/badjson", "{}")
            .await
            .bytes()
            .await
            .unwrap();
        futures_util::future::join_all(burst).await;
        let lines = rig.wait_for_lines(15).await;
        let barrier = rig.barrier().await;
        assert_eq!(lines.len(), 15);
        let seqs: Vec<u64> = barrier.iter().map(|l| l["seq"].as_u64().unwrap()).collect();
        let expected: Vec<u64> = (1..=16).collect();
        assert_eq!(seqs, expected);
    })
    .await;
}

#[tokio::test]
async fn get_without_a_body_is_recorded_with_allowed_headers_only() {
    with_deadline(async {
        let rig = Rig::start().await;
        let resp = client()
            .get(rig.url("/rest/ping"))
            .header("accept", "application/json")
            .header("x-locale", "en")
            .header("x-secret-extra", "zzz")
            .header("cookie", COOKIE_VALUE)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let _ = resp.bytes().await.unwrap();
        let lines = rig.wait_for_lines(1).await;
        let line = &lines[0];
        assert_eq!(line["request"]["method"], "GET");
        assert_eq!(line["request"]["body"], Value::Null);
        let headers = line["request"]["headers"].as_object().unwrap();
        let mut names: Vec<&str> = headers.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(names, ["accept", "x-locale"]);
        assert!(!rig.text().contains("zzz"));
    })
    .await;
}

#[tokio::test]
async fn non_json_requests_are_skipped() {
    with_deadline(async {
        let rig = Rig::start().await;
        let resp = client()
            .post(rig.url("/graphql"))
            .header("content-type", "text/plain")
            .body("hello")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let _ = resp.bytes().await.unwrap();
        rig.assert_nothing_but_the_barrier().await;
    })
    .await;
}

#[tokio::test]
async fn paths_under_eck_are_skipped() {
    with_deadline(async {
        let rig = Rig::start().await;
        let resp = post_json(&rig, "/eck/other", "{}").await;
        assert_eq!(resp.status(), 200);
        assert_eq!(resp.text().await.unwrap(), r#"{"echo":true}"#);
        rig.assert_nothing_but_the_barrier().await;
    })
    .await;
}

#[tokio::test]
async fn a_response_that_claims_json_and_does_not_parse_is_skipped() {
    with_deadline(async {
        let rig = Rig::start().await;
        let resp = post_json(&rig, "/badjson", "{}").await;
        assert_eq!(resp.text().await.unwrap(), "{bad");
        rig.assert_nothing_but_the_barrier().await;
    })
    .await;
}
