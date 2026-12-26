//! Integration tests of the transparent proxy (WP-002 acceptance table).
//!
//! Every test starts its own mock upstream on an ephemeral 127.0.0.1 port and
//! the gateway router pointed at it, also on an ephemeral port. Nothing reads
//! or writes process environment variables. Tests numbered 1-10 are the
//! package's acceptance table; the rest cover rules the table does not.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::Request;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Router;
use crm_gateway::{app, config::Config};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::task::JoinHandle;

/// Upper bound for any single test, so a regression hangs nothing.
const TEST_DEADLINE: Duration = Duration::from_secs(30);

// ---------------------------------------------------------------- helpers

fn config_for(upstream: String) -> Config {
    Config {
        listen: "127.0.0.1:0".parse().unwrap(),
        upstream,
        connect_timeout: Duration::from_millis(5000),
    }
}

/// Serves the gateway router (built from a config value) on an ephemeral port.
async fn spawn_gateway(upstream: String) -> SocketAddr {
    let router = app::router(&config_for(upstream)).expect("router");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            router.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    addr
}

/// Serves a mock upstream router on an ephemeral port.
async fn spawn_upstream(router: Router) -> (SocketAddr, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    (addr, handle)
}

/// A port on which nothing listens, and none of the tests beside this one while the socket is held.
fn closed_port() -> (SocketAddr, TcpSocket) {
    let held = TcpSocket::new_v4().unwrap();
    held.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    (held.local_addr().unwrap(), held)
}

/// The test's own HTTP client: no system proxy, no redirects, and (the crate
/// has no compression features) no decompression.
fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
}

/// What a mock upstream saw of one request.
#[derive(Debug, Clone)]
struct Seen {
    method: String,
    path_and_query: String,
    headers: HeaderMap,
    body: Vec<u8>,
}

type SeenLog = Arc<Mutex<Vec<Seen>>>;

/// A mock upstream that records every request and answers with `respond`.
fn recording_upstream(log: SeenLog, respond: fn() -> Response) -> Router {
    Router::new().fallback(move |req: Request| {
        let log = log.clone();
        async move {
            let (parts, body) = req.into_parts();
            let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
            log.lock().unwrap().push(Seen {
                method: parts.method.to_string(),
                path_and_query: parts
                    .uri
                    .path_and_query()
                    .map(|pq| pq.as_str().to_owned())
                    .unwrap_or_default(),
                headers: parts.headers,
                body: body.to_vec(),
            });
            respond()
        }
    })
}

fn only_seen(log: &SeenLog) -> Seen {
    let log = log.lock().unwrap();
    assert_eq!(log.len(), 1, "upstream saw {} requests", log.len());
    log[0].clone()
}

/// FNV-1a, 64 bit: enough to compare two byte strings by hash.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

/// A valid gzip member holding `data` in one stored (uncompressed) deflate
/// block - real gzip bytes without a compression crate.
fn gzip_stored(data: &[u8]) -> Vec<u8> {
    assert!(data.len() <= 0xffff);
    let len = data.len() as u16;
    let mut out = vec![0x1f, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0x00, 0xff];
    out.push(0x01); // BFINAL=1, BTYPE=00 (stored)
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&(!len).to_le_bytes());
    out.extend_from_slice(data);
    out.extend_from_slice(&crc32(data).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out
}

/// Reads from `stream` into `buf` until `buf` contains `needle`.
async fn read_until(stream: &mut TcpStream, buf: &mut Vec<u8>, needle: &[u8]) {
    let mut chunk = [0u8; 4096];
    while !buf.windows(needle.len()).any(|w| w == needle) {
        let n = stream.read(&mut chunk).await.unwrap();
        assert!(
            n > 0,
            "connection closed before {:?} arrived",
            String::from_utf8_lossy(needle)
        );
        buf.extend_from_slice(&chunk[..n]);
    }
}

fn chunk_frame(data: &[u8]) -> Vec<u8> {
    let mut frame = format!("{:x}\r\n", data.len()).into_bytes();
    frame.extend_from_slice(data);
    frame.extend_from_slice(b"\r\n");
    frame
}

async fn within_deadline<F: std::future::Future>(fut: F) -> F::Output {
    tokio::time::timeout(TEST_DEADLINE, fut)
        .await
        .expect("test exceeded its deadline")
}

// ------------------------------------------------------- acceptance tests

/// 1. Method, path, raw query, a custom header and the body reach the
///    upstream unchanged; status, a custom header and body come back.
#[tokio::test]
async fn t01_echo() {
    within_deadline(async {
        let log = SeenLog::default();
        let (up, _h) = spawn_upstream(recording_upstream(log.clone(), || {
            (
                StatusCode::IM_A_TEAPOT,
                [("x-upstream-custom", "from-upstream")],
                "upstream body",
            )
                .into_response()
        }))
        .await;
        let gw = spawn_gateway(format!("http://{up}")).await;

        let raw_path = "/rest/people%2Fx/a+b%20c";
        let raw_query = "q=1&b=%2Fx&flag&d=a+b&e=%7E&f=%E2%9C%93";
        let resp = client()
            .patch(format!("http://{gw}{raw_path}?{raw_query}"))
            .header("x-custom-test", "value-1")
            .body("request body bytes")
            .send()
            .await
            .unwrap();

        assert_eq!(resp.status(), StatusCode::IM_A_TEAPOT);
        assert_eq!(resp.headers()["x-upstream-custom"], "from-upstream");
        assert_eq!(resp.text().await.unwrap(), "upstream body");

        let seen = only_seen(&log);
        assert_eq!(seen.method, "PATCH");
        assert_eq!(seen.path_and_query, format!("{raw_path}?{raw_query}"));
        assert_eq!(seen.headers["x-custom-test"], "value-1");
        assert_eq!(seen.body, b"request body bytes");
    })
    .await;
}

/// 2. The `Host` the upstream sees is the one the client sent.
#[tokio::test]
async fn t02_host() {
    within_deadline(async {
        let log = SeenLog::default();
        let (up, _h) =
            spawn_upstream(recording_upstream(log.clone(), || "ok".into_response())).await;
        let gw = spawn_gateway(format!("http://{up}")).await;

        let resp = client()
            .get(format!("http://{gw}/graphql"))
            .header("host", "acme.crm.example.test:3001")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let seen = only_seen(&log);
        assert_eq!(seen.headers["host"], "acme.crm.example.test:3001");
        assert_eq!(seen.headers.get_all("host").iter().count(), 1);
    })
    .await;
}

/// 3. `Connection: x-foo` together with `X-Foo: 1` - neither reaches the
///    upstream; the same removal applies to the response.
#[tokio::test]
async fn t03_hop_by_hop() {
    within_deadline(async {
        let log = SeenLog::default();
        let (up, _h) = spawn_upstream(recording_upstream(log.clone(), || {
            (
                [
                    ("connection", "x-resp-hop"),
                    ("x-resp-hop", "1"),
                    ("keep-alive", "timeout=5"),
                    ("x-resp-keep", "2"),
                ],
                "ok",
            )
                .into_response()
        }))
        .await;
        let gw = spawn_gateway(format!("http://{up}")).await;

        let resp = client()
            .get(format!("http://{gw}/x"))
            .header("connection", "x-foo")
            .header("x-foo", "1")
            .header("keep-alive", "timeout=5")
            .header("proxy-authorization", "Basic abc")
            .header("x-bar", "2")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert!(resp.headers().get("x-resp-hop").is_none());
        assert!(resp.headers().get("keep-alive").is_none());
        assert_eq!(resp.headers()["x-resp-keep"], "2");

        let seen = only_seen(&log);
        assert!(seen.headers.get("x-foo").is_none(), "X-Foo was forwarded");
        let connection: Vec<_> = seen.headers.get_all("connection").iter().collect();
        assert!(
            connection.is_empty(),
            "Connection was forwarded: {connection:?}"
        );
        assert!(seen.headers.get("keep-alive").is_none());
        assert!(seen.headers.get("proxy-authorization").is_none());
        assert_eq!(seen.headers["x-bar"], "2");
    })
    .await;
}

/// 4. Three `Set-Cookie` headers arrive as three, in order.
#[tokio::test]
async fn t04_cookies() {
    within_deadline(async {
        let log = SeenLog::default();
        let (up, _h) = spawn_upstream(recording_upstream(log.clone(), || {
            let mut resp = "ok".into_response();
            let headers = resp.headers_mut();
            for cookie in [
                "tokenPair=abc; Path=/; HttpOnly",
                "workspace=w1; Path=/",
                "third=3; Max-Age=60",
            ] {
                headers.append("set-cookie", cookie.parse().unwrap());
            }
            resp
        }))
        .await;
        let gw = spawn_gateway(format!("http://{up}")).await;

        let resp = client()
            .get(format!("http://{gw}/auth"))
            .send()
            .await
            .unwrap();
        let cookies: Vec<&str> = resp
            .headers()
            .get_all("set-cookie")
            .iter()
            .map(|v| v.to_str().unwrap())
            .collect();
        assert_eq!(
            cookies,
            [
                "tokenPair=abc; Path=/; HttpOnly",
                "workspace=w1; Path=/",
                "third=3; Max-Age=60",
            ]
        );
    })
    .await;
}

/// 5. The upstream sends three chunks 300 ms apart; the client holds the
///    first chunk before the upstream has sent the third.
#[tokio::test]
async fn t05_streaming_response() {
    within_deadline(async {
        let third_sent = Arc::new(AtomicBool::new(false));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let up = listener.local_addr().unwrap();
        let flag = third_sent.clone();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            read_until(&mut sock, &mut buf, b"\r\n\r\n").await;
            sock.write_all(
                b"HTTP/1.1 200 OK\r\n\
                  Content-Type: text/event-stream\r\n\
                  Transfer-Encoding: chunked\r\n\r\n",
            )
            .await
            .unwrap();
            sock.write_all(&chunk_frame(b"data: one\n\n"))
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(300)).await;
            sock.write_all(&chunk_frame(b"data: two\n\n"))
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(300)).await;
            flag.store(true, Ordering::SeqCst);
            sock.write_all(&chunk_frame(b"data: three\n\n"))
                .await
                .unwrap();
            sock.write_all(b"0\r\n\r\n").await.unwrap();
            // Hold the socket until the peer closes it.
            let _ = sock.read(&mut [0u8; 1]).await;
        });
        let gw = spawn_gateway(format!("http://{up}")).await;

        let mut resp = client()
            .get(format!("http://{gw}/metadata"))
            .header("accept", "text/event-stream")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(resp.headers()["content-type"], "text/event-stream");

        let first = resp.chunk().await.unwrap().expect("a first chunk");
        assert!(
            !third_sent.load(Ordering::SeqCst),
            "the first chunk reached the client only after the upstream sent the third"
        );
        assert_eq!(&first[..], b"data: one\n\n");

        let mut all = first.to_vec();
        while let Some(chunk) = resp.chunk().await.unwrap() {
            all.extend_from_slice(&chunk);
        }
        assert_eq!(all, b"data: one\n\ndata: two\n\ndata: three\n\n");
    })
    .await;
}

/// 6. A 20 MB request body arrives complete and identical.
#[tokio::test]
async fn t06_streaming_request() {
    within_deadline(async {
        let log = SeenLog::default();
        let (up, _h) =
            spawn_upstream(recording_upstream(log.clone(), || "ok".into_response())).await;
        let gw = spawn_gateway(format!("http://{up}")).await;

        let body: Vec<u8> = (0..20 * 1024 * 1024u32)
            .map(|i| (i.wrapping_mul(31) % 251) as u8)
            .collect();
        let (len, hash) = (body.len(), fnv1a(&body));

        let resp = client()
            .post(format!("http://{gw}/files"))
            .header("content-type", "application/octet-stream")
            .body(body)
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);

        let seen = only_seen(&log);
        assert_eq!(seen.body.len(), len);
        assert_eq!(fnv1a(&seen.body), hash);
    })
    .await;
}

/// 7. A gzip response arrives byte-identical, `Content-Encoding` intact.
#[tokio::test]
async fn t07_encoding() {
    within_deadline(async {
        fn gzip_payload() -> Vec<u8> {
            gzip_stored(b"{\"data\":\"compressed by the upstream\"}")
        }
        let log = SeenLog::default();
        let (up, _h) = spawn_upstream(recording_upstream(log.clone(), || {
            (
                [
                    ("content-encoding", "gzip"),
                    ("content-type", "application/json"),
                ],
                gzip_payload(),
            )
                .into_response()
        }))
        .await;
        let gw = spawn_gateway(format!("http://{up}")).await;

        let resp = client()
            .get(format!("http://{gw}/graphql"))
            .header("accept-encoding", "gzip")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.headers()["content-encoding"], "gzip");
        let bytes = resp.bytes().await.unwrap();
        assert_eq!(&bytes[..], &gzip_payload()[..]);

        let seen = only_seen(&log);
        assert_eq!(seen.headers["accept-encoding"], "gzip");
    })
    .await;
}

/// 8. An upstream `302` arrives as `302` with the same `Location`.
#[tokio::test]
async fn t08_redirect() {
    within_deadline(async {
        let log = SeenLog::default();
        let (up, _h) = spawn_upstream(recording_upstream(log.clone(), || {
            (
                StatusCode::FOUND,
                [("location", "https://idp.example.test/authorize?state=x%20y")],
            )
                .into_response()
        }))
        .await;
        let gw = spawn_gateway(format!("http://{up}")).await;

        let resp = client()
            .get(format!("http://{gw}/auth/google"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::FOUND);
        assert_eq!(
            resp.headers()["location"],
            "https://idp.example.test/authorize?state=x%20y"
        );
        assert_eq!(log.lock().unwrap().len(), 1, "the redirect was followed");
    })
    .await;
}

/// 9. Gateway pointed at a closed port answers `502` with the JSON body.
#[tokio::test]
async fn t09_upstream_down() {
    within_deadline(async {
        let (up, _held) = closed_port();
        let gw = spawn_gateway(format!("http://{up}")).await;

        let resp = client()
            .post(format!("http://{gw}/graphql"))
            .body("{}")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_GATEWAY);
        assert_eq!(resp.headers()["content-type"], "application/json");
        assert_eq!(
            resp.text().await.unwrap(),
            r#"{"error":"upstream_unreachable"}"#
        );
    })
    .await;
}

/// 10. `/eck/healthz` reports `reachable` with the mock up, `unreachable`
///     with it down, and the mock never receives `/eck/healthz`.
#[tokio::test]
async fn t10_health() {
    within_deadline(async {
        let log = SeenLog::default();
        // `Connection: close` keeps the gateway from pooling a connection to
        // the mock, so stopping the mock's listener really takes it down.
        let (up, handle) = spawn_upstream(recording_upstream(log.clone(), || {
            ([("connection", "close")], "ok").into_response()
        }))
        .await;
        let gw = spawn_gateway(format!("http://{up}")).await;

        let health = |gw: SocketAddr| async move {
            let resp = client()
                .get(format!("http://{gw}/eck/healthz"))
                .send()
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::OK);
            resp.json::<serde_json::Value>().await.unwrap()
        };

        assert_eq!(
            health(gw).await,
            serde_json::json!({"status": "ok", "upstream": "reachable"})
        );

        handle.abort();
        let _ = handle.await;

        assert_eq!(
            health(gw).await,
            serde_json::json!({"status": "ok", "upstream": "unreachable"})
        );

        let paths: Vec<String> = log
            .lock()
            .unwrap()
            .iter()
            .map(|s| s.path_and_query.clone())
            .collect();
        assert_eq!(paths, ["/healthz"]);
    })
    .await;
}

// ----------------------------------------------- beyond the table

/// Rule 3: `X-Forwarded-For` gets the client address appended;
/// `X-Forwarded-Proto` / `-Host` are set only when absent.
#[tokio::test]
async fn t11_forwarded_headers() {
    within_deadline(async {
        let log = SeenLog::default();
        let (up, _h) =
            spawn_upstream(recording_upstream(log.clone(), || "ok".into_response())).await;
        let gw = spawn_gateway(format!("http://{up}")).await;

        client()
            .get(format!("http://{gw}/a"))
            .header("host", "acme.crm.example.test")
            .send()
            .await
            .unwrap();
        client()
            .get(format!("http://{gw}/b"))
            .header("host", "acme.crm.example.test")
            .header("x-forwarded-for", "203.0.113.7")
            .header("x-forwarded-proto", "https")
            .header("x-forwarded-host", "public.example.test")
            .send()
            .await
            .unwrap();

        let log = log.lock().unwrap();
        let a = log.iter().find(|s| s.path_and_query == "/a").unwrap();
        assert_eq!(a.headers["x-forwarded-for"], "127.0.0.1");
        assert_eq!(a.headers["x-forwarded-proto"], "http");
        assert_eq!(a.headers["x-forwarded-host"], "acme.crm.example.test");
        let b = log.iter().find(|s| s.path_and_query == "/b").unwrap();
        assert_eq!(b.headers["x-forwarded-for"], "203.0.113.7, 127.0.0.1");
        assert_eq!(b.headers["x-forwarded-proto"], "https");
        assert_eq!(b.headers["x-forwarded-host"], "public.example.test");
    })
    .await;
}

/// Rule 2, request side: the upstream receives the first part of a chunked
/// request body while the client has not yet sent the rest. A gateway that
/// collected the body first would never deliver it, and the test would hit
/// its deadline.
#[tokio::test]
async fn t12_request_body_is_streamed_not_collected() {
    within_deadline(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let up = listener.local_addr().unwrap();
        let (first_arrived_tx, first_arrived_rx) = tokio::sync::oneshot::channel::<()>();
        let upstream = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            read_until(&mut sock, &mut buf, b"FIRSTPART").await;
            first_arrived_tx.send(()).unwrap();
            read_until(&mut sock, &mut buf, b"0\r\n\r\n").await;
            sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
                .await
                .unwrap();
            String::from_utf8_lossy(&buf).into_owned()
        });
        let gw = spawn_gateway(format!("http://{up}")).await;

        let mut client = TcpStream::connect(gw).await.unwrap();
        client
            .write_all(
                b"POST /upload HTTP/1.1\r\nHost: acme.test\r\n\
                  Content-Type: application/octet-stream\r\n\
                  Transfer-Encoding: chunked\r\n\r\n",
            )
            .await
            .unwrap();
        client.write_all(&chunk_frame(b"FIRSTPART")).await.unwrap();
        first_arrived_rx.await.unwrap();
        client.write_all(&chunk_frame(b"SECOND")).await.unwrap();
        client.write_all(b"0\r\n\r\n").await.unwrap();

        let mut resp = Vec::new();
        read_until(&mut client, &mut resp, b"\r\n\r\nok").await;
        assert!(resp.starts_with(b"HTTP/1.1 200 OK\r\n"));

        let seen = upstream.await.unwrap().to_ascii_lowercase();
        assert!(seen.contains("transfer-encoding: chunked"));
        assert!(seen.contains("firstpart") && seen.contains("second"));
    })
    .await;
}

/// Rule 6: when the client goes away mid-response, the upstream connection
/// of a never-ending event stream is closed.
#[tokio::test]
async fn t13_client_disconnect_cancels_upstream() {
    within_deadline(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let up = listener.local_addr().unwrap();
        let upstream = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            read_until(&mut sock, &mut buf, b"\r\n\r\n").await;
            sock.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                  Transfer-Encoding: chunked\r\n\r\n",
            )
            .await
            .unwrap();
            // An endless stream; returns once writing fails, i.e. once the
            // gateway has closed the connection.
            loop {
                if sock
                    .write_all(&chunk_frame(b"data: tick\n\n"))
                    .await
                    .is_err()
                {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        });
        let gw = spawn_gateway(format!("http://{up}")).await;

        let mut resp = client()
            .get(format!("http://{gw}/metadata"))
            .send()
            .await
            .unwrap();
        assert!(resp.chunk().await.unwrap().is_some());
        drop(resp);

        tokio::time::timeout(Duration::from_secs(10), upstream)
            .await
            .expect("upstream connection still open after the client left")
            .unwrap();
    })
    .await;
}

/// `/eck/healthz` with a method other than GET is not answered by the
/// gateway's health handler; it is forwarded like every other request.
#[tokio::test]
async fn t14_non_get_health_path_is_forwarded() {
    within_deadline(async {
        let log = SeenLog::default();
        let (up, _h) =
            spawn_upstream(recording_upstream(log.clone(), || "ok".into_response())).await;
        let gw = spawn_gateway(format!("http://{up}")).await;

        let resp = client()
            .post(format!("http://{gw}/eck/healthz"))
            .body("x")
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(only_seen(&log).method, "POST");
    })
    .await;
}
