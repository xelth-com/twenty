//! Executed tests of the frontend's files and the client configuration (WP-066, part D): the gateway router with a
//! directory set, over HTTP, on the real file system. A directory with an `index.html` and a few files is made in a
//! temporary place, **a secret file is put beside it** (outside the directory), and every escape attempt must answer
//! the application's page or a 404 - never a byte of the secret.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use crm_gateway::app::{self, Extras};
use crm_gateway::clientconfig::ClientConfig;
use crm_gateway::config::Config;
use crm_gateway::files::Files;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const SECRET: &str = "TOP-SECRET-OUTSIDE-THE-DIRECTORY";
const INDEX: &str = "<html><head>\n<!-- BEGIN: Twenty Config -->\n<script id=\"twenty-env-config\">\nwindow._env_ = {\n  // This will be overwritten\n};\n</script>\n<!-- END: Twenty Config -->\n<title>t</title>\n</head><body>app</body></html>\n";

struct Rig {
    addr: SocketAddr,
    _dir: tempfile::TempDir,
}

fn config() -> Config {
    Config {
        listen: "127.0.0.1:0".parse().unwrap(),
        upstream: "http://127.0.0.1:9".into(),
        connect_timeout: Duration::from_millis(500),
    }
}

async fn rig(no_upstream: bool, with_files: bool) -> Rig {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("front");
    std::fs::create_dir_all(root.join("assets")).unwrap();
    std::fs::write(root.join("index.html"), INDEX).unwrap();
    std::fs::write(root.join("manifest.json"), r#"{"name":"t"}"#).unwrap();
    std::fs::write(
        root.join("assets").join("app-1.js"),
        "console.log(1);\n0123456789",
    )
    .unwrap();
    std::fs::write(root.join("assets").join("a b.css"), "body{}").unwrap();
    // outside the directory, beside it
    std::fs::write(parent.path().join("secret.txt"), SECRET).unwrap();
    std::fs::write(parent.path().join("secret.json"), SECRET).unwrap();
    // a link inside the directory that leads out (where the platform lets a test make one)
    let link = root.join("assets").join("out");
    let linked = {
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(parent.path(), &link).is_ok()
        }
        #[cfg(windows)]
        {
            std::os::windows::fs::symlink_dir(parent.path(), &link).is_ok()
        }
        #[cfg(not(any(unix, windows)))]
        {
            false
        }
    };
    let _ = linked;
    let client = ClientConfig::new("http://127.0.0.1:3480", false).unwrap();
    let files = if with_files {
        Some(Arc::new(Files::open(&root, &client.json()).await.unwrap()))
    } else {
        None
    };
    let extras = Extras {
        files,
        client_config: Some(Arc::new(client)),
        no_upstream,
        startup: None,
    };
    let router = app::router_full(&config(), None, None, extras).unwrap();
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
    Rig { addr, _dir: parent }
}

struct Got {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Got {
    fn header(&self, name: &str) -> Option<String> {
        self.head.lines().skip(1).find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case(name)
                .then(|| v.trim().to_owned())
        })
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// A raw HTTP/1.1 request: the path goes on the wire exactly as written (a client library would tidy it).
async fn raw(rig: &Rig, method: &str, path: &str, extra: &[(&str, &str)]) -> Got {
    let mut stream = TcpStream::connect(rig.addr).await.unwrap();
    let mut request = format!("{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n");
    for (k, v) in extra {
        request.push_str(&format!("{k}: {v}\r\n"));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).await.unwrap();
    let split = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or(buf.len());
    let head = String::from_utf8_lossy(&buf[..split]).into_owned();
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let mut body = buf.get(split + 4..).unwrap_or(&[]).to_vec();
    // a chunked body is decoded for the comparisons below
    if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        body = dechunk(&body);
    }
    Got { status, head, body }
}

fn dechunk(mut data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(eol) = data.windows(2).position(|w| {
        w == b"
"
    }) {
        let size =
            usize::from_str_radix(String::from_utf8_lossy(&data[..eol]).trim(), 16).unwrap_or(0);
        if size == 0 {
            break;
        }
        data = &data[eol + 2..];
        out.extend_from_slice(&data[..size.min(data.len())]);
        data = &data[(size + 2).min(data.len())..];
    }
    out
}

fn run<F: std::future::Future<Output = ()>>(f: F) {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            tokio::time::timeout(Duration::from_secs(60), f)
                .await
                .expect("the test finished in time")
        });
}

#[test]
fn a_file_is_served_with_the_references_headers_and_the_page_for_every_other_path() {
    run(async {
        let r = rig(true, true).await;
        // a file
        let m = raw(&r, "GET", "/manifest.json", &[]).await;
        assert_eq!(m.status, 200);
        assert_eq!(
            m.header("content-type").as_deref(),
            Some("application/json; charset=utf-8")
        );
        assert_eq!(
            m.header("cache-control").as_deref(),
            Some("public, max-age=0")
        );
        assert_eq!(m.header("accept-ranges").as_deref(), Some("bytes"));
        assert!(m.header("etag").unwrap().starts_with("W/\""));
        assert!(m.header("last-modified").unwrap().ends_with("GMT"));
        assert_eq!(m.text(), r#"{"name":"t"}"#);
        // the conditional request, the range, HEAD
        let etag = m.header("etag").unwrap();
        assert_eq!(
            raw(&r, "GET", "/manifest.json", &[("If-None-Match", &etag)])
                .await
                .status,
            304
        );
        let part = raw(&r, "GET", "/assets/app-1.js", &[("Range", "bytes=0-6")]).await;
        assert_eq!((part.status, part.text().as_str()), (206, "console"));
        assert_eq!(
            part.header("content-range").as_deref(),
            Some("bytes 0-6/26")
        );
        assert_eq!(
            raw(&r, "GET", "/assets/app-1.js", &[("Range", "bytes=900-")])
                .await
                .status,
            416
        );
        let head = raw(&r, "HEAD", "/manifest.json", &[]).await;
        assert_eq!((head.status, head.body.len()), (200, 0));
        assert_eq!(head.header("content-length").as_deref(), Some("12"));
        assert_eq!(
            raw(&r, "GET", "/assets/app-1.js", &[])
                .await
                .header("content-type")
                .as_deref(),
            Some("text/javascript; charset=utf-8")
        );
        assert_eq!(
            raw(&r, "GET", "/assets/a%20b.css", &[]).await.text(),
            "body{}"
        );
        // the page: the same bytes for `/`, a deep link, a missing asset, a directory, a case variant
        let page = raw(&r, "GET", "/", &[]).await;
        assert_eq!(page.status, 200);
        assert_eq!(
            page.header("content-type").as_deref(),
            Some("text/html; charset=utf-8")
        );
        assert_eq!(page.header("cache-control").as_deref(), Some("no-store"));
        assert!(page
            .header("content-security-policy")
            .unwrap()
            .contains("frame-ancestors 'self'"));
        let text = page.text();
        assert!(text.contains(r#"<script id="twenty-env-config">window._env_ = {};</script>"#));
        assert!(text.contains(r#"<script id="twenty-client-config" type="application/json">"#));
        assert!(text.contains(r#""serverUrl":"http://127.0.0.1:3480""#));
        assert!(!text.contains("This will be overwritten"));
        for path in [
            "/objects/people",
            "/assets/missing.js",
            "/assets/",
            "/assets",
            "/MANIFEST.JSON",
            "/manifest.json/",
            "/robots.txt",
        ] {
            let g = raw(&r, "GET", path, &[]).await;
            assert_eq!(
                (g.status, g.body.as_slice()),
                (200, page.body.as_slice()),
                "{path}"
            );
        }
        assert_eq!(raw(&r, "HEAD", "/objects/people", &[]).await.body.len(), 0);
        // not HTML: a 404 in the reference's words
        let json = raw(
            &r,
            "GET",
            "/some/deep/link",
            &[("Accept", "application/json")],
        )
        .await;
        assert_eq!(json.status, 404);
        assert_eq!(
            json.text(),
            r#"{"message":"Cannot GET /some/deep/link","error":"Not Found","statusCode":404}"#
        );
        // another method
        let post = raw(&r, "POST", "/objects/people", &[("Content-Length", "0")]).await;
        assert_eq!(post.status, 404);
        assert!(post.text().contains("Cannot POST /objects/people"));
    });
}

#[test]
fn no_escape_attempt_reaches_a_byte_outside_the_directory() {
    run(async {
        let r = rig(true, true).await;
        let attempts = [
            "/../secret.txt",
            "/assets/../../secret.txt",
            "/assets/../../secret.json",
            "/%2e%2e/secret.txt",
            "/%2E%2E/secret.txt",
            "/assets/%2e%2e/%2e%2e/secret.txt",
            "/..%2fsecret.txt",
            "/assets/..%2f..%2fsecret.txt",
            "/assets/%2e%2e%2f%2e%2e%2fsecret.txt",
            "/..%5csecret.txt",
            "/assets/..%5c..%5csecret.txt",
            "/assets\\..\\..\\secret.txt",
            "/%252e%252e%252fsecret.txt",
            "//secret.txt",
            "/secret.txt%00.css",
            "/assets/app-1.js%00../../secret.txt",
            "/C:/secret.txt",
            "/c%3a/secret.txt",
            "/assets/app-1.js::$DATA",
            "/assets/app-1.js:stream",
            "/index.html::$DATA",
            "/CON",
            "/nul.txt",
            "/COM1",
            "/assets/LPT1.css",
            "/INDEX~1.HTM",
            "/index.html.",
            "/index.html%20",
            "/ASSETS/APP-1.JS",
            "/assets/out/secret.txt",
            "/assets/out/../secret.txt",
            "/assets/out%2fsecret.txt",
            "/assets/out",
        ];
        for method in ["GET", "HEAD"] {
            for path in attempts {
                let g = raw(&r, method, path, &[("Range", "bytes=0-100")]).await;
                assert!(
                    !g.text().contains(SECRET),
                    "{method} {path}: the secret came back"
                );
                assert!(
                    g.status == 200 && (method == "HEAD" || g.text().contains("<title>t</title>"))
                        || g.status == 404,
                    "{method} {path}: {} is neither the page nor a 404",
                    g.status
                );
                assert_ne!(g.status, 206, "{method} {path}: a range of something");
            }
        }
        // a path that is far too long, and a request path that is not a path
        let long = format!("/{}", "a".repeat(5000));
        let g = raw(&r, "GET", &long, &[]).await;
        assert!(
            g.status == 200 || g.status == 404 || g.status == 414,
            "{}",
            g.status
        );
        // the control: the same lookups for the files that ARE there do work (the check can fail)
        assert_eq!(raw(&r, "GET", "/assets/app-1.js", &[]).await.status, 200);
        assert_eq!(
            raw(&r, "GET", "/assets/out/../app-1.js", &[])
                .await
                .header("content-type")
                .as_deref()
                .map(|t| t.starts_with("text/javascript")),
            Some(false)
        );
    });
}

#[test]
fn the_client_configuration_is_ours_needs_no_caller_and_is_not_the_pages_only() {
    run(async {
        let r = rig(true, true).await;
        let g = raw(&r, "GET", "/client-config?v=v1", &[]).await;
        assert_eq!(g.status, 200);
        assert_eq!(
            g.header("content-type").as_deref(),
            Some("application/json; charset=utf-8")
        );
        let body: serde_json::Value = serde_json::from_slice(&g.body).unwrap();
        assert_eq!(body["serverUrl"], "http://127.0.0.1:3480");
        assert_eq!(body["signInPrefilled"], false);
        assert_eq!(body["isMultiWorkspaceEnabled"], false);
        // the page carries the same configuration
        let page = raw(&r, "GET", "/", &[]).await.text();
        let start = page
            .find(r#"<script id="twenty-client-config" type="application/json">"#)
            .unwrap();
        let json_start = page[start..].find('>').unwrap() + start + 1;
        let json_end = page[json_start..].find("</script>").unwrap() + json_start;
        let injected: serde_json::Value =
            serde_json::from_str(&page[json_start..json_end]).unwrap();
        assert_eq!(injected, body);
    });
}

#[test]
fn with_no_directory_the_gateway_serves_no_files_and_with_no_reference_it_refuses_by_name() {
    run(async {
        // no directory: the fallback is the proxy, and with no reference configured the proxy refuses by name
        let r = rig(true, false).await;
        for path in ["/", "/manifest.json", "/assets/app-1.js", "/rest/people"] {
            let g = raw(&r, "GET", path, &[]).await;
            assert_eq!(g.status, 404, "{path}");
            let body = g.text();
            assert!(
                body.contains("eck_unsupported")
                    && body.contains("no reference server is configured"),
                "{path}: {body}"
            );
            assert!(!body.contains("<html"), "{path}");
        }
        // the API doors with no reference: a refusal by name, HTTP 200 as every refusal of this engine
        let g = raw(
            &r,
            "POST",
            "/metadata",
            &[
                ("Content-Type", "application/json"),
                ("Content-Length", "2"),
            ],
        )
        .await;
        assert!(g.status == 200 || g.status == 404, "{}", g.status);
    });
}

#[test]
fn a_directory_that_is_not_one_or_has_no_page_is_refused_at_start_up() {
    run(async {
        let parent = tempfile::tempdir().unwrap();
        let client = ClientConfig::new("http://127.0.0.1:3480", false)
            .unwrap()
            .json();
        assert!(Files::open(&parent.path().join("missing"), &client)
            .await
            .is_err());
        assert!(
            Files::open(parent.path(), &client).await.is_err(),
            "no index.html"
        );
        std::fs::write(
            parent.path().join("index.html"),
            "<html><head></head></html>",
        )
        .unwrap();
        assert!(
            Files::open(parent.path(), &client).await.is_err(),
            "no configuration block to replace"
        );
        let file = parent.path().join("f");
        std::fs::write(&file, "x").unwrap();
        assert!(
            Files::open(&file, &client).await.is_err(),
            "a file is not a directory"
        );
    });
}
