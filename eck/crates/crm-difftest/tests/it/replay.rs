//! End-to-end tests for `crm-difftest` (WP-006): two mock servers on
//! ephemeral 127.0.0.1 ports, a corpus file on disk, and the compiled
//! binary through `CARGO_BIN_EXE_crm-difftest`.

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use axum::Router;
use serde_json::{json, Value};
use std::process::Output;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// The cookie value passed with `--cookie-file`; it must reach both servers
/// but appear nowhere in the output or the report.
const COOKIE: &str = "twenty-session=e2e-secret-cookie-884211";

#[derive(Clone)]
struct Mock {
    /// One (status, JSON body) per expected request, answered in order.
    queue: Arc<Mutex<Vec<(u16, String)>>>,
    /// Every request body received, in order.
    received: Arc<Mutex<Vec<String>>>,
    /// The Cookie header of the first request that carried one.
    cookie: Arc<Mutex<Option<String>>>,
}

async fn handle(State(mock): State<Mock>, headers: HeaderMap, body: String) -> Response {
    {
        let mut cookie = mock.cookie.lock().expect("cookie lock");
        if cookie.is_none() {
            *cookie = headers
                .get(header::COOKIE)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
        }
    }
    mock.received.lock().expect("received lock").push(body);
    let (status, body) = {
        let mut queue = mock.queue.lock().expect("queue lock");
        if queue.is_empty() {
            (500, "{\"error\":\"mock exhausted\"}".to_owned())
        } else {
            queue.remove(0)
        }
    };
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = StatusCode::from_u16(status).expect("valid status");
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response
}

async fn spawn_mock(queue: Vec<(u16, String)>) -> (String, Mock) {
    let mock = Mock {
        queue: Arc::new(Mutex::new(queue)),
        received: Arc::new(Mutex::new(Vec::new())),
        cookie: Arc::new(Mutex::new(None)),
    };
    let app = Router::new().fallback(handle).with_state(mock.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let address = listener.local_addr().expect("local address");
    tokio::spawn(async move {
        axum::serve(listener, app).await.expect("mock server");
    });
    (format!("http://{address}"), mock)
}

fn write_temp(name: &str, content: &str) -> std::path::PathBuf {
    let path = temp_path(name);
    std::fs::write(&path, content).expect("write temp file");
    path
}

fn temp_path(name: &str) -> std::path::PathBuf {
    let mut path = std::env::temp_dir();
    path.push(format!("crm-difftest-e2e-{}-{name}", std::process::id()));
    path
}

/// One corpus line in the WP-005 record format.
fn line(seq: u64, query: &str, operation: Option<&str>) -> String {
    let mut body = json!({"query": query, "variables": {}});
    if let Some(operation) = operation {
        body["operationName"] = json!(operation);
    }
    json!({
        "seq": seq,
        "principal": "e2e",
        "request": {
            "method": "POST",
            "path": "/graphql",
            "query": "",
            "headers": {"content-type": "application/json", "x-locale": "en"},
            "body": body,
        },
        "response": {"status": 200, "body": {}},
    })
    .to_string()
}

async fn run(args: &[&str]) -> Output {
    tokio::process::Command::new(env!("CARGO_BIN_EXE_crm-difftest"))
        .args(args)
        .output()
        .await
        .expect("run crm-difftest")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn replays_queries_reports_differences_and_keeps_the_cookie_out() {
    let shared = r#"{"data":{"people":{"edges":[{"node":{"name":"Alice"}}]}}}"#;
    let (a_url, mock_a) = spawn_mock(vec![
        (200, shared.to_owned()),
        (200, r#"{"data":{"node":{"name":"Alice"}}}"#.to_owned()),
    ])
    .await;
    let (b_url, mock_b) = spawn_mock(vec![
        (200, shared.to_owned()),
        (200, r#"{"data":{"node":{"name":"Alise"}}}"#.to_owned()),
    ])
    .await;

    let corpus = format!(
        "{}\n{}\n{}\n",
        line(
            1,
            "query FindPeople { people { edges { node { name } } } }",
            Some("FindPeople")
        ),
        line(2, "query FindOne { node { name } }", Some("FindOne")),
        line(
            3,
            "mutation UpdatePerson { updatePerson(id: \"1\", data: {}) { id } }",
            Some("UpdatePerson")
        ),
    );
    let corpus_path = write_temp("t1-corpus.jsonl", &corpus);
    let cookie_path = write_temp("t1-cookie.txt", COOKIE);
    let report_path = temp_path("t1-report.json");
    std::fs::remove_file(&report_path).ok();

    let output = run(&[
        "--corpus",
        corpus_path.to_str().expect("utf-8 path"),
        "--a",
        a_url.as_str(),
        "--b",
        b_url.as_str(),
        "--cookie-file",
        cookie_path.to_str().expect("utf-8 path"),
        "--report",
        report_path.to_str().expect("utf-8 path"),
    ])
    .await;

    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(
        output.status.code(),
        Some(1),
        "exit code 1\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains(
            "replayed 2   equal 1   key_order 0   unsupported 0   different 1   errors 0"
        ),
        "first summary line: {stdout}"
    );
    assert!(
        stdout.contains("skipped: mutation 1, unparsable 0   ignored differences: 0"),
        "second summary line: {stdout}"
    );
    assert!(
        stdout.contains("/data/node/name"),
        "prints the path: {stdout}"
    );
    assert!(stdout.contains("Alise"), "prints the value: {stdout}");

    // the mutation was sent to neither server, the two queries to both
    for mock in [&mock_a, &mock_b] {
        let received = mock.received.lock().expect("received lock").clone();
        assert_eq!(received.len(), 2, "exactly the two queries: {received:?}");
        assert!(
            received.iter().all(|body| !body.contains("updatePerson")),
            "the mutation reached a server: {received:?}"
        );
    }

    // the cookie was supplied to both servers but is printed nowhere
    for mock in [&mock_a, &mock_b] {
        assert_eq!(
            mock.cookie.lock().expect("cookie lock").as_deref(),
            Some(COOKIE)
        );
    }
    let report_text = std::fs::read_to_string(&report_path).expect("report written");
    assert!(!stdout.contains(COOKIE), "cookie leaked to stdout");
    assert!(!stderr.contains(COOKIE), "cookie leaked to stderr");
    assert!(!report_text.contains(COOKIE), "cookie leaked to the report");

    let report: Value = serde_json::from_str(&report_text).expect("report is JSON");
    assert_eq!(report["summary"]["replayed"], 2);
    assert_eq!(report["summary"]["different"], 1);
    assert_eq!(report["summary"]["skipped_mutation"], 1);
    assert_eq!(report["pairs"].as_array().expect("pairs").len(), 1);
    let pair = &report["pairs"][0];
    assert_eq!(pair["seq"], 2);
    assert_eq!(pair["operation"], "FindOne");
    assert_eq!(pair["outcome"], "different");
    assert_eq!(pair["differences"][0]["class"], "value");
    assert_eq!(pair["differences"][0]["path"], "/data/node/name");
    assert_eq!(pair["differences"][0]["a"], "Alice");
    assert_eq!(pair["differences"][0]["b"], "Alise");

    std::fs::remove_file(&corpus_path).ok();
    std::fs::remove_file(&cookie_path).ok();
    std::fs::remove_file(&report_path).ok();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_501_eck_unsupported_answer_is_classed_unsupported() {
    let (a_url, mock_a) = spawn_mock(vec![
        (200, r#"{"data":{"x":1}}"#.to_owned()),
        (200, r#"{"data":{"a":1,"b":2}}"#.to_owned()),
    ])
    .await;
    let (b_url, mock_b) = spawn_mock(vec![
        (
            501,
            r#"{"eck_unsupported":"person filter is not native yet"}"#.to_owned(),
        ),
        (200, r#"{"data":{"b":2,"a":1}}"#.to_owned()),
    ])
    .await;

    let corpus = format!(
        "{}\n{}\n",
        line(1, "query X { x }", None),
        line(2, "query AB { a b }", None),
    );
    let corpus_path = write_temp("t2-corpus.jsonl", &corpus);
    let report_path = temp_path("t2-report.json");
    std::fs::remove_file(&report_path).ok();

    let output = run(&[
        "--corpus",
        corpus_path.to_str().expect("utf-8 path"),
        "--a",
        a_url.as_str(),
        "--b",
        b_url.as_str(),
        "--report",
        report_path.to_str().expect("utf-8 path"),
    ])
    .await;

    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(
        output.status.code(),
        Some(0),
        "exit code 0\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(
        stdout.contains(
            "replayed 2   equal 0   key_order 1   unsupported 1   different 0   errors 0"
        ),
        "first summary line: {stdout}"
    );
    assert!(
        stdout.contains("person filter is not native yet"),
        "reason tallied: {stdout}"
    );

    for mock in [&mock_a, &mock_b] {
        assert_eq!(mock.received.lock().expect("received lock").len(), 2);
    }

    let report: Value =
        serde_json::from_str(&std::fs::read_to_string(&report_path).expect("report written"))
            .expect("report is JSON");
    assert_eq!(
        report["unsupported_reasons"]["person filter is not native yet"],
        1
    );
    let unsupported_pair = report["pairs"]
        .as_array()
        .expect("pairs")
        .iter()
        .find(|pair| pair["seq"] == 1)
        .expect("seq 1 in the report");
    assert_eq!(unsupported_pair["outcome"], "unsupported");
    assert_eq!(
        unsupported_pair["unsupported_reason"],
        "person filter is not native yet"
    );
    let key_order_pair = report["pairs"]
        .as_array()
        .expect("pairs")
        .iter()
        .find(|pair| pair["seq"] == 2)
        .expect("seq 2 in the report");
    assert_eq!(key_order_pair["outcome"], "key_order");
    assert_eq!(key_order_pair["differences"][0]["class"], "key_order");

    std::fs::remove_file(&corpus_path).ok();
    std::fs::remove_file(&report_path).ok();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ignore_and_normaliser_reasons_reach_the_report() {
    let (a_url, _mock_a) = spawn_mock(vec![(
        200,
        r#"{"data":{"x":1,"url":"/file/f1?token=AAA","cursor":"c1"}}"#.to_owned(),
    )])
    .await;
    let (b_url, _mock_b) = spawn_mock(vec![(
        200,
        r#"{"data":{"x":1,"url":"/file/f1?token=BBB","cursor":"c2"}}"#.to_owned(),
    )])
    .await;

    let corpus_path = write_temp(
        "t3-corpus.jsonl",
        &format!("{}\n", line(1, "query X { x }", None)),
    );
    let rules_path = write_temp(
        "t3-rules.toml",
        r#"
[[ignore]]
path = "/data/cursor"
reason = "cursors are opaque"

[[normalize]]
pattern = '(/file/[^?"]+)\?token=[A-Za-z0-9._-]+'
replace = '$1?token=T'
reason = "signed file URLs carry a token that expires"
"#,
    );
    let report_path = temp_path("t3-report.json");
    std::fs::remove_file(&report_path).ok();

    let output = run(&[
        "--corpus",
        corpus_path.to_str().expect("utf-8 path"),
        "--a",
        a_url.as_str(),
        "--b",
        b_url.as_str(),
        "--ignore-file",
        rules_path.to_str().expect("utf-8 path"),
        "--report",
        report_path.to_str().expect("utf-8 path"),
    ])
    .await;

    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_eq!(output.status.code(), Some(0), "stdout:\n{stdout}");
    assert!(
        stdout.contains(
            "replayed 1   equal 1   key_order 0   unsupported 0   different 0   errors 0"
        ),
        "summary: {stdout}"
    );
    assert!(
        stdout.contains("ignored differences: 1"),
        "ignored counted: {stdout}"
    );

    let report: Value =
        serde_json::from_str(&std::fs::read_to_string(&report_path).expect("report written"))
            .expect("report is JSON");
    assert_eq!(
        report["normalizers"][0]["reason"],
        "signed file URLs carry a token that expires"
    );
    assert_eq!(report["summary"]["ignored"], 1);
    let diff = &report["pairs"][0]["differences"][0];
    assert_eq!(diff["path"], "/data/cursor");
    assert_eq!(diff["ignored"], true);
    assert_eq!(diff["ignore_reason"], "cursors are opaque");

    std::fs::remove_file(&corpus_path).ok();
    std::fs::remove_file(&rules_path).ok();
    std::fs::remove_file(&report_path).ok();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_graphql_eck_unsupported_error_is_unsupported_and_operations_filter_the_replay() {
    // Three recorded requests, two of them named. Only the named `Wanted` ones are replayed.
    let (a_url, mock_a) = spawn_mock(vec![
        (200, r#"{"data":{"x":1}}"#.to_owned()),
        (200, r#"{"data":{"x":2}}"#.to_owned()),
    ])
    .await;
    let refused = r#"{"errors":[{"message":"filter operator `foo` on person.name","extensions":{"code":"eck_unsupported"}}],"data":null}"#;
    let (b_url, mock_b) = spawn_mock(vec![
        (200, refused.to_owned()),
        (200, r#"{"data":{"x":9}}"#.to_owned()),
    ])
    .await;
    let corpus = format!(
        "{}\n{}\n{}\n",
        line(1, "query Wanted { x }", Some("Wanted")),
        line(2, "query Other { x }", Some("Other")),
        line(3, "query Wanted { x }", Some("Wanted")),
    );
    let corpus_path = write_temp("t-ops-corpus.jsonl", &corpus);
    let output = run(&[
        "--corpus",
        corpus_path.to_str().expect("utf-8 path"),
        "--a",
        a_url.as_str(),
        "--b",
        b_url.as_str(),
        "--operations",
        "Wanted",
    ])
    .await;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        stdout.contains("replayed 2   equal 0   key_order 0   unsupported 1   different 1"),
        "summary: {stdout}"
    );
    assert!(
        stdout.contains("filter operator `foo` on person.name"),
        "reason tallied: {stdout}"
    );
    assert!(
        stdout.lines().any(|l| l.starts_with("Wanted")
            && l.split_whitespace().collect::<Vec<_>>()
                == ["Wanted", "2", "0", "0", "1", "1", "0", "0"]),
        "per-operation row: {stdout}"
    );
    assert!(
        !stdout.contains("\nOther "),
        "Other was not replayed: {stdout}"
    );
    for mock in [&mock_a, &mock_b] {
        assert_eq!(mock.received.lock().expect("received lock").len(), 2);
    }
    std::fs::remove_file(&corpus_path).ok();
}

/// A front for `target` that closes the first `drops` connections without a word, as an unreachable reference
/// does, and forwards the rest. Returns its address and the number of connections it has seen.
async fn spawn_flaky(target: &str, drops: usize) -> (String, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral port");
    let address = listener.local_addr().expect("local address");
    let target = target.trim_start_matches("http://").to_owned();
    let seen = Arc::new(AtomicUsize::new(0));
    let counter = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut client, _)) = listener.accept().await else {
                return;
            };
            if counter.fetch_add(1, Ordering::SeqCst) < drops {
                drop(client);
                continue;
            }
            let target = target.clone();
            tokio::spawn(async move {
                if let Ok(mut upstream) = tokio::net::TcpStream::connect(&target).await {
                    let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
                }
            });
        }
    });
    (format!("http://{address}"), seen)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_the_reference_does_not_answer_is_retried_and_then_answered() {
    let shared = r#"{"data":{"x":1}}"#;
    let (a_real, mock_a) = spawn_mock(vec![(200, shared.to_owned())]).await;
    let (a_url, connections) = spawn_flaky(&a_real, 2).await;
    let (b_url, _mock_b) = spawn_mock(vec![(200, shared.to_owned())]).await;
    let corpus_path = write_temp(
        "t-retry-corpus.jsonl",
        &format!("{}\n", line(1, "query X { x }", Some("X"))),
    );
    let output = run(&[
        "--corpus",
        corpus_path.to_str().expect("utf-8 path"),
        "--a",
        a_url.as_str(),
        "--b",
        b_url.as_str(),
        "--a-retry-pause-ms",
        "20",
    ])
    .await;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_eq!(output.status.code(), Some(0), "stdout:\n{stdout}");
    assert!(
        stdout.contains("replayed 1   equal 1   key_order 0   unsupported 0   different 0   errors 0   unanswered 0"),
        "summary: {stdout}"
    );
    assert_eq!(
        connections.load(Ordering::SeqCst),
        3,
        "two dropped, one answered"
    );
    assert_eq!(mock_a.received.lock().expect("received lock").len(), 1);
    std::fs::remove_file(&corpus_path).ok();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_request_still_unanswered_after_the_retries_is_counted_never_equal() {
    // Two requests; the reference answers neither (every connection is dropped). The first is
    // sent three times (one try, two retries), the second likewise; B is never asked.
    let (a_real, _mock_a) = spawn_mock(vec![]).await;
    let (a_url, connections) = spawn_flaky(&a_real, usize::MAX).await;
    let (b_url, mock_b) = spawn_mock(vec![]).await;
    let corpus_path = write_temp(
        "t-unanswered-corpus.jsonl",
        &format!(
            "{}\n{}\n",
            line(1, "query X { x }", Some("X")),
            line(2, "query Y { y }", Some("Y"))
        ),
    );
    let report_path = temp_path("t-unanswered-report.json");
    std::fs::remove_file(&report_path).ok();
    let output = run(&[
        "--corpus",
        corpus_path.to_str().expect("utf-8 path"),
        "--a",
        a_url.as_str(),
        "--b",
        b_url.as_str(),
        "--a-retry-pause-ms",
        "10",
        "--operations",
        "X,Y",
        "--report",
        report_path.to_str().expect("utf-8 path"),
    ])
    .await;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_eq!(output.status.code(), Some(1), "stdout:\n{stdout}");
    assert!(
        stdout.contains("replayed 2   equal 0   key_order 0   unsupported 0   different 0   errors 0   unanswered 2"),
        "summary: {stdout}"
    );
    assert_eq!(
        connections.load(Ordering::SeqCst),
        6,
        "three tries per request"
    );
    assert!(mock_b.received.lock().expect("received lock").is_empty());
    assert!(
        stdout.lines().any(|l| l.starts_with("X")
            && l.split_whitespace().collect::<Vec<_>>()
                == ["X", "1", "0", "0", "0", "0", "0", "1"]),
        "per-operation row: {stdout}"
    );
    let report: Value =
        serde_json::from_str(&std::fs::read_to_string(&report_path).expect("report written"))
            .expect("report is JSON");
    assert_eq!(report["summary"]["replayed"], 2);
    assert_eq!(report["summary"]["unanswered"], 2);
    assert_eq!(report["summary"]["equal"], 0);
    assert_eq!(report["pairs"][0]["outcome"], "unanswered");
    std::fs::remove_file(&corpus_path).ok();
    std::fs::remove_file(&report_path).ok();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unanswered_request_does_not_stop_the_ones_after_it() {
    // The first request is never answered (three dropped connections), the second is.
    let shared = r#"{"data":{"y":2}}"#;
    let (a_real, _mock_a) = spawn_mock(vec![(200, shared.to_owned())]).await;
    let (a_url, _connections) = spawn_flaky(&a_real, 3).await;
    let (b_url, mock_b) = spawn_mock(vec![(200, shared.to_owned())]).await;
    let corpus_path = write_temp(
        "t-mixed-corpus.jsonl",
        &format!(
            "{}\n{}\n",
            line(1, "query X { x }", Some("X")),
            line(2, "query Y { y }", Some("Y"))
        ),
    );
    let output = run(&[
        "--corpus",
        corpus_path.to_str().expect("utf-8 path"),
        "--a",
        a_url.as_str(),
        "--b",
        b_url.as_str(),
        "--a-retry-pause-ms",
        "10",
    ])
    .await;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_eq!(output.status.code(), Some(1), "stdout:\n{stdout}");
    assert!(
        stdout.contains("replayed 2   equal 1   key_order 0   unsupported 0   different 0   errors 0   unanswered 1"),
        "summary: {stdout}"
    );
    assert_eq!(mock_b.received.lock().expect("received lock").len(), 1);
    std::fs::remove_file(&corpus_path).ok();
}
