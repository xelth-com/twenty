//! The request recorder (WP-005): writes the JSON requests that pass through
//! the proxy, with their responses, to a `.jsonl` file - the raw material of
//! the differential corpus.
//!
//! Recording never touches what the client receives. Both bodies keep
//! streaming; a [`Tee`] wrapper copies the chunks that pass into a buffer
//! capped at [`MAX_BODY`], and when the response stream ends the finished
//! copy is handed to one writer task through a bounded channel. Parsing and
//! serialising happen in that task, never on the request path. With
//! recording off no [`Recorder`] exists and the handler takes its plain path.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Context as _;
use axum::http::header::{self, HeaderMap};
use bytes::Bytes;
use futures_util::Stream;
use serde_json::{json, Map, Value};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use tracing::{debug, warn};

use crate::config::RecordConfig;

/// Largest request or response body that is recorded, in bytes.
pub const MAX_BODY: usize = 1024 * 1024;

/// Capacity of the channel to the writer task. A full channel drops records.
const CHANNEL_CAPACITY: usize = 256;

/// How long [`RecorderHandle::finish`] waits for the writer to drain.
const FINISH_TIMEOUT: Duration = Duration::from_secs(5);

/// The request headers that are recorded; every other header is dropped.
const ALLOWED_HEADERS: [&str; 5] = [
    "content-type",
    "accept",
    "x-locale",
    "x-app-version",
    "x-twenty-session-cookie",
];

/// One finished request/response pair, as handed to the writer task.
#[derive(Debug)]
struct RecordItem {
    method: String,
    path: String,
    query: String,
    headers: Map<String, Value>,
    request_body: Vec<u8>,
    status: u16,
    response_body: Vec<u8>,
}

/// Cheap handle held by the gateway's shared state.
#[derive(Clone)]
pub struct Recorder {
    tx: mpsc::Sender<RecordItem>,
}

/// Handle to the writer task, used to wait for it on shutdown.
pub struct RecorderHandle {
    task: tokio::task::JoinHandle<()>,
    path: PathBuf,
}

impl Recorder {
    /// Creates the recording directory and this process's file, and spawns
    /// the writer task. The file is `rec-<yyyymmddThhmmssZ>.jsonl` and is
    /// created exclusively, so two processes never share one.
    pub async fn start(config: &RecordConfig) -> anyhow::Result<(Recorder, RecorderHandle)> {
        tokio::fs::create_dir_all(&config.dir)
            .await
            .with_context(|| format!("cannot create {}", config.dir.display()))?;
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let path = config
            .dir
            .join(format!("rec-{}.jsonl", format_utc_stamp(secs)));
        let file = tokio::fs::OpenOptions::new()
            .append(true)
            .create_new(true)
            .open(&path)
            .await
            .with_context(|| format!("cannot create {}", path.display()))?;
        let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
        let principal: Arc<str> = Arc::from(config.principal.as_str());
        let task = tokio::spawn(write_loop(file, rx, principal));
        Ok((Recorder { tx }, RecorderHandle { task, path }))
    }

    /// Starts recording one request, or returns `None` when it must be
    /// skipped (no buffering is set up in that case): a path under `/eck/`,
    /// a request body that is not JSON, or one declared larger than
    /// [`MAX_BODY`]. Only the allow-listed headers are copied.
    pub fn begin(
        &self,
        method: &str,
        path: &str,
        query: &str,
        request_headers: &HeaderMap,
        has_request_body: bool,
    ) -> Option<Session> {
        if path.starts_with("/eck/") {
            return None;
        }
        if has_request_body && !is_json(request_headers) {
            return None;
        }
        let request_len = declared_length(request_headers);
        if request_len.is_some_and(|len| len > MAX_BODY) {
            return None;
        }
        let mut headers = Map::new();
        for name in ALLOWED_HEADERS {
            let values: Vec<&str> = request_headers
                .get_all(name)
                .iter()
                .filter_map(|value| value.to_str().ok())
                .collect();
            if !values.is_empty() {
                headers.insert(name.to_owned(), Value::String(values.join(", ")));
            }
        }
        Some(Session {
            tx: self.tx.clone(),
            method: method.to_owned(),
            path: path.to_owned(),
            query: query.to_owned(),
            headers,
            has_request_body,
            request_len,
            request: Arc::new(Mutex::new(Capped::default())),
        })
    }
}

impl RecorderHandle {
    /// The file this process records to.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Waits for the writer to drain and flush. The writer ends once every
    /// [`Recorder`] clone is dropped; drop the router first.
    pub async fn finish(self) {
        match tokio::time::timeout(FINISH_TIMEOUT, self.task).await {
            Ok(Ok(())) => {}
            Ok(Err(err)) => warn!(error = %err, "recorder writer task failed"),
            Err(_) => warn!("recorder writer did not finish in time"),
        }
    }
}

/// A body copy bounded by [`MAX_BODY`]. Past the cap (or after a stream
/// error) the copy is dropped for good and only the flag remains.
#[derive(Default)]
struct Capped {
    data: Vec<u8>,
    overflow: bool,
    complete: bool,
}

impl Capped {
    fn push(&mut self, chunk: &[u8]) {
        if self.overflow {
            return;
        }
        if self.data.len() + chunk.len() > MAX_BODY {
            self.data = Vec::new();
            self.overflow = true;
            return;
        }
        self.data.extend_from_slice(chunk);
    }

    fn poison(&mut self) {
        self.data = Vec::new();
        self.overflow = true;
    }
}

fn lock(buf: &Mutex<Capped>) -> MutexGuard<'_, Capped> {
    buf.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The recording of one request, from its start to the end of its response.
pub struct Session {
    tx: mpsc::Sender<RecordItem>,
    method: String,
    path: String,
    query: String,
    headers: Map<String, Value>,
    has_request_body: bool,
    /// The request's declared `Content-Length`, if any.
    request_len: Option<usize>,
    request: Arc<Mutex<Capped>>,
}

impl Session {
    /// Wraps the request body stream so a capped copy accumulates while it
    /// is forwarded. Items pass through untouched.
    pub fn tee_request<S, E>(&self, stream: S) -> Tee<S>
    where
        S: Stream<Item = Result<Bytes, E>>,
    {
        Tee::new(stream, self.request.clone(), None, self.request_len)
    }

    /// Whether the response qualifies for recording: JSON, not compressed,
    /// and not declared larger than [`MAX_BODY`].
    pub fn wants_response(&self, response_headers: &HeaderMap) -> bool {
        is_json(response_headers)
            && declared_length(response_headers).is_none_or(|len| len <= MAX_BODY)
            && response_headers
                .get(header::CONTENT_ENCODING)
                .is_none_or(|value| {
                    value
                        .to_str()
                        .is_ok_and(|v| v.trim().eq_ignore_ascii_case("identity"))
                })
    }

    /// Wraps the response body stream. When it ends normally and both copies
    /// are whole, the pair is queued for the writer.
    pub fn tee_response<S, E>(self, status: u16, response_headers: &HeaderMap, stream: S) -> Tee<S>
    where
        S: Stream<Item = Result<Bytes, E>>,
    {
        let expected = declared_length(response_headers);
        let finish = Finish {
            session: self,
            status,
        };
        Tee::new(
            stream,
            Arc::new(Mutex::new(Capped::default())),
            Some(finish),
            expected,
        )
    }
}

/// What the response side does when its stream ends.
struct Finish {
    session: Session,
    status: u16,
}

impl Finish {
    /// Queues the pair, unless either copy is missing or incomplete. Never
    /// blocks: a full channel drops the record.
    fn send(self, response: &Mutex<Capped>) {
        let Finish { session, status } = self;
        let response_body = {
            let mut response = lock(response);
            if response.overflow {
                return;
            }
            std::mem::take(&mut response.data)
        };
        let request_body = if session.has_request_body {
            let mut request = lock(&session.request);
            if request.overflow || !request.complete {
                return;
            }
            std::mem::take(&mut request.data)
        } else {
            Vec::new()
        };
        let item = RecordItem {
            method: session.method,
            path: session.path,
            query: session.query,
            headers: session.headers,
            request_body,
            status,
            response_body,
        };
        if session.tx.try_send(item).is_err() {
            warn!("recorder channel full or closed; record dropped");
        }
    }
}

/// A stream that passes every item through unchanged while copying the
/// chunks into a capped buffer. Nothing is awaited and nothing is delayed.
///
/// A body counts as ended when the inner stream returns `None`, or when as
/// many bytes have passed as the message declared in `Content-Length`: hyper
/// stops reading a body of declared length at that point and never polls for
/// the `None`. A body that is dropped short of both (a client that went away)
/// never ends, so its record is never written.
pub struct Tee<S> {
    inner: Pin<Box<S>>,
    buf: Arc<Mutex<Capped>>,
    /// Response side only: what to do when the body ends.
    finish: Option<Finish>,
    /// The declared `Content-Length`, if any.
    expected: Option<usize>,
    /// Bytes that have passed so far (not capped).
    received: usize,
    ended: bool,
}

impl<S> Tee<S> {
    fn new(
        stream: S,
        buf: Arc<Mutex<Capped>>,
        finish: Option<Finish>,
        expected: Option<usize>,
    ) -> Self {
        Tee {
            inner: Box::pin(stream),
            buf,
            finish,
            expected,
            received: 0,
            ended: false,
        }
    }

    /// Marks the body complete and, on the response side, queues the pair.
    fn end(&mut self) {
        if self.ended {
            return;
        }
        self.ended = true;
        lock(&self.buf).complete = true;
        if let Some(finish) = self.finish.take() {
            finish.send(&self.buf);
        }
    }
}

impl<S> Drop for Tee<S> {
    fn drop(&mut self) {
        // A body of declared length may be dropped right after its last byte.
        if !self.ended && self.expected == Some(self.received) {
            self.end();
        }
    }
}

impl<S, E> Stream for Tee<S>
where
    S: Stream<Item = Result<Bytes, E>>,
{
    type Item = Result<Bytes, E>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        // `Tee` is `Unpin`: its only pinned field sits in a `Pin<Box<_>>`.
        let this = self.get_mut();
        let polled = this.inner.as_mut().poll_next(cx);
        match &polled {
            Poll::Ready(Some(Ok(chunk))) => {
                this.received += chunk.len();
                lock(&this.buf).push(chunk);
                if this.expected == Some(this.received) {
                    this.end();
                }
            }
            Poll::Ready(Some(Err(_))) => {
                lock(&this.buf).poison();
                this.finish = None;
                this.ended = true;
            }
            Poll::Ready(None) => this.end(),
            Poll::Pending => {}
        }
        polled
    }
}

/// Whether `Content-Type` is `application/json` or a structured-syntax
/// `application/<name>+json` type such as `application/graphql-response+json`
/// (parameters such as a charset are allowed, the media type is compared
/// case-insensitively). Twenty answers a browser that sends
/// `Accept: application/graphql-response+json` with that type.
fn is_json(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            let media_type = value.split(';').next().unwrap_or("").trim();
            let lower = media_type.to_ascii_lowercase();
            lower == "application/json"
                || (lower.starts_with("application/")
                    && lower.ends_with("+json")
                    && lower.len() > "application/+json".len())
        })
}

/// The `Content-Length` header as a number, if present and valid.
fn declared_length(headers: &HeaderMap) -> Option<usize> {
    headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse().ok())
}

/// The writer task: owns the file and the `seq` counter.
async fn write_loop(
    mut file: tokio::fs::File,
    mut rx: mpsc::Receiver<RecordItem>,
    principal: Arc<str>,
) {
    let mut seq: u64 = 0;
    while let Some(item) = rx.recv().await {
        let Some(mut line) = render_line(item, &principal, seq + 1) else {
            debug!("recorded body is not valid JSON; pair skipped");
            continue;
        };
        line.push('\n');
        let written = async {
            file.write_all(line.as_bytes()).await?;
            file.flush().await
        }
        .await;
        match written {
            Ok(()) => seq += 1,
            Err(err) => warn!(error = %err, "cannot write record; dropped"),
        }
    }
    if let Err(err) = file.flush().await {
        warn!(error = %err, "cannot flush recording");
    }
}

/// Parses a body: empty or whitespace-only is `null`, invalid JSON is `None`.
fn parse_body(bytes: &[u8]) -> Option<Value> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Some(Value::Null);
    }
    serde_json::from_slice(bytes).ok()
}

/// What replaces a token or a password in a recorded body, path or query.
const REDACTED: &str = "[redacted]";

/// Replaces every JWT-shaped substring (`eyJ...` followed by two more
/// base64url segments, as in `eyJhbGciOi.eyJzdWIiOi.c2lnbmF0dXJl`) with
/// [`REDACTED`]. The bodies of Twenty's sign-in operations carry such tokens
/// (login token, access token, refresh token), and so do signed file URLs.
fn redact_jwts(text: &str) -> std::borrow::Cow<'_, str> {
    fn run_end(bytes: &[u8], from: usize) -> usize {
        let mut end = from;
        while end < bytes.len()
            && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'_' | b'-'))
        {
            end += 1;
        }
        end
    }
    let bytes = text.as_bytes();
    let mut out = String::new();
    let (mut copied, mut at) = (0, 0);
    while let Some(found) = text[at..].find("eyJ") {
        let start = at + found;
        let first = run_end(bytes, start);
        let mut end = first;
        // a real header segment (`eyJhbGciOi...`) is far longer than 8
        if first - start < 8 {
            at = first;
            continue;
        }
        let mut segments = 1;
        while segments < 3 && bytes.get(end) == Some(&b'.') {
            let next = run_end(bytes, end + 1);
            if next == end + 1 {
                break;
            }
            end = next;
            segments += 1;
        }
        if segments == 3 {
            out.push_str(&text[copied..start]);
            out.push_str(REDACTED);
            copied = end;
            at = end;
        } else {
            at = first;
        }
    }
    if copied == 0 {
        return std::borrow::Cow::Borrowed(text);
    }
    out.push_str(&text[copied..]);
    std::borrow::Cow::Owned(out)
}

/// Removes secrets from a parsed body in place: JWT-shaped substrings of any
/// string, and the value of any object key named `password`.
fn redact_value(value: &mut Value) {
    match value {
        Value::String(text) => {
            if let std::borrow::Cow::Owned(clean) = redact_jwts(text) {
                *text = clean;
            }
        }
        Value::Array(items) => items.iter_mut().for_each(redact_value),
        Value::Object(map) => {
            for (key, inner) in map.iter_mut() {
                if key.eq_ignore_ascii_case("password") && !inner.is_null() {
                    *inner = Value::String(REDACTED.to_owned());
                } else {
                    redact_value(inner);
                }
            }
        }
        _ => {}
    }
}

/// Builds one line of the file, or `None` if a body does not parse. Tokens
/// and passwords are redacted (see [`redact_value`]); the differential tester
/// never replays the requests that carry them (sign-in is a mutation).
fn render_line(item: RecordItem, principal: &str, seq: u64) -> Option<String> {
    let mut request_body = parse_body(&item.request_body)?;
    let mut response_body = parse_body(&item.response_body)?;
    redact_value(&mut request_body);
    redact_value(&mut response_body);
    let item = RecordItem {
        path: redact_jwts(&item.path).into_owned(),
        query: redact_jwts(&item.query).into_owned(),
        ..item
    };
    let value = json!({
        "seq": seq,
        "principal": principal,
        "request": {
            "method": item.method,
            "path": item.path,
            "query": item.query,
            "headers": Value::Object(item.headers),
            "body": request_body,
        },
        "response": {
            "status": item.status,
            "body": response_body,
        },
    });
    serde_json::to_string(&value).ok()
}

/// Formats Unix seconds as `yyyymmddThhmmssZ` (UTC).
fn format_utc_stamp(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let (hour, minute, second) = (rem / 3600, rem % 3600 / 60, rem % 60);

    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}{month:02}{day:02}T{hour:02}{minute:02}{second:02}Z")
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use futures_util::StreamExt;

    #[test]
    fn utc_stamp() {
        assert_eq!(format_utc_stamp(0), "19700101T000000Z");
        assert_eq!(format_utc_stamp(1_700_000_000), "20231114T221320Z");
        assert_eq!(format_utc_stamp(951_782_400), "20000229T000000Z");
    }

    #[test]
    fn media_type_matcher() {
        let with = |value: &'static str| {
            let mut headers = HeaderMap::new();
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(value));
            headers
        };
        assert!(is_json(&with("application/json")));
        assert!(is_json(&with("Application/JSON; charset=utf-8")));
        assert!(is_json(&with(" application/json ;charset=utf-8")));
        assert!(is_json(&with(
            "application/graphql-response+json; charset=utf-8"
        )));
        assert!(is_json(&with("Application/Problem+JSON")));
        assert!(!is_json(&with("application/+json")));
        assert!(!is_json(&with("text/foo+json")));
        assert!(!is_json(&with("application/jsonl")));
        assert!(!is_json(&with("text/html")));
        assert!(!is_json(&with("text/event-stream")));
        assert!(!is_json(&HeaderMap::new()));
    }

    fn chunks(sizes: &[usize]) -> impl Stream<Item = Result<Bytes, ()>> {
        futures_util::stream::iter(
            sizes
                .iter()
                .map(|&n| Ok(Bytes::from(vec![b'a'; n])))
                .collect::<Vec<_>>(),
        )
    }

    #[tokio::test]
    async fn tee_copies_and_passes_through() {
        let buf = Arc::new(Mutex::new(Capped::default()));
        let tee = Tee::new(chunks(&[3, 4]), buf.clone(), None, None);
        let items: Vec<_> = tee.collect().await;
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].as_ref().unwrap().len(), 3);
        let buf = lock(&buf);
        assert_eq!(buf.data.len(), 7);
        assert!(buf.complete && !buf.overflow);
    }

    #[tokio::test]
    async fn tee_drops_the_copy_past_the_cap_but_keeps_streaming() {
        let buf = Arc::new(Mutex::new(Capped::default()));
        let tee = Tee::new(chunks(&[MAX_BODY - 1, 2, 5]), buf.clone(), None, None);
        let total: usize = tee
            .map(|item| item.unwrap().len())
            .fold(0, |a, n| async move { a + n })
            .await;
        assert_eq!(total, MAX_BODY + 6);
        let buf = lock(&buf);
        assert!(buf.overflow && buf.data.is_empty() && buf.data.capacity() == 0);
    }

    #[tokio::test]
    async fn a_body_that_is_exactly_the_cap_is_kept() {
        let buf = Arc::new(Mutex::new(Capped::default()));
        let tee = Tee::new(
            chunks(&[MAX_BODY / 2, MAX_BODY / 2]),
            buf.clone(),
            None,
            None,
        );
        let _: Vec<_> = tee.collect().await;
        let buf = lock(&buf);
        assert!(!buf.overflow);
        assert_eq!(buf.data.len(), MAX_BODY);
    }

    #[tokio::test]
    async fn a_body_of_declared_length_ends_without_the_final_none() {
        // hyper stops reading at Content-Length and never polls for `None`:
        // the tee must still mark the body complete, here as well when the
        // stream is dropped right after its last chunk.
        let buf = Arc::new(Mutex::new(Capped::default()));
        let mut tee = Tee::new(chunks(&[3, 4]), buf.clone(), None, Some(7));
        assert!(tee.next().await.is_some());
        assert!(!lock(&buf).complete);
        assert!(tee.next().await.is_some());
        assert!(lock(&buf).complete);
        drop(tee);

        let buf = Arc::new(Mutex::new(Capped::default()));
        let mut tee = Tee::new(chunks(&[3, 4]), buf.clone(), None, Some(7));
        let _ = tee.next().await;
        let _ = tee.next().await;
        assert!(lock(&buf).complete);

        // A body dropped short of its declared length never completes.
        let buf = Arc::new(Mutex::new(Capped::default()));
        let mut tee = Tee::new(chunks(&[3, 4]), buf.clone(), None, Some(7));
        let _ = tee.next().await;
        drop(tee);
        assert!(!lock(&buf).complete);
    }

    fn item(request_body: &str, response_body: &str) -> RecordItem {
        RecordItem {
            method: "POST".into(),
            path: "/graphql".into(),
            query: String::new(),
            headers: Map::new(),
            request_body: request_body.as_bytes().to_vec(),
            status: 200,
            response_body: response_body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn empty_bodies_are_null_and_bad_bodies_skip() {
        let line = render_line(item("", "  "), "p", 1).unwrap();
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["request"]["body"], Value::Null);
        assert_eq!(value["response"]["body"], Value::Null);
        assert_eq!(value["principal"], "p");
        assert!(render_line(item("{bad", "{}"), "p", 1).is_none());
        assert!(render_line(item("{}", "{bad"), "p", 1).is_none());
    }

    #[test]
    fn tokens_and_passwords_are_redacted() {
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjMifQ.c2ln-na_ture";
        let request = format!(
            r#"{{"variables":{{"password":"hunter2","loginToken":"{jwt}","email":"a@b.c"}}}}"#
        );
        let response = format!(
            r#"{{"url":"/file/x?token={jwt}&w=1","list":["{jwt}","eyJ.only.two","eyJhbGciOiJIUzI1NiJ9.onlytwo"],"n":1}}"#
        );
        let mut it = item(&request, &response);
        it.query = format!("token={jwt}");
        let line = render_line(it, "p", 1).unwrap();
        assert!(!line.contains("c2ln-na_ture"), "{line}");
        assert!(!line.contains("hunter2"), "{line}");
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(value["request"]["query"], "token=[redacted]");
        assert_eq!(
            value["request"]["body"]["variables"]["password"],
            "[redacted]"
        );
        assert_eq!(
            value["request"]["body"]["variables"]["loginToken"],
            "[redacted]"
        );
        assert_eq!(value["request"]["body"]["variables"]["email"], "a@b.c");
        assert_eq!(
            value["response"]["body"]["url"],
            "/file/x?token=[redacted]&w=1"
        );
        assert_eq!(value["response"]["body"]["list"][0], "[redacted]");
        // a short first segment, or two segments only: not a token, left alone
        assert_eq!(value["response"]["body"]["list"][1], "eyJ.only.two");
        assert_eq!(
            value["response"]["body"]["list"][2],
            "eyJhbGciOiJIUzI1NiJ9.onlytwo"
        );
    }

    #[tokio::test]
    async fn the_writer_skips_an_unparsable_pair_without_using_a_seq() {
        let dir = std::env::temp_dir().join(format!("eck-rec-unit-{}", std::process::id()));
        let config = RecordConfig {
            dir: dir.clone(),
            principal: "unit".into(),
        };
        let (recorder, handle) = Recorder::start(&config).await.unwrap();
        recorder.tx.send(item("{}", "{}")).await.unwrap();
        recorder.tx.send(item("{bad", "{}")).await.unwrap();
        recorder.tx.send(item("{}", "{\"a\":1}")).await.unwrap();
        let path = handle.path().to_owned();
        drop(recorder);
        handle.finish().await;
        let text = std::fs::read_to_string(&path).unwrap();
        let seqs: Vec<u64> = text
            .lines()
            .map(|l| {
                serde_json::from_str::<Value>(l).unwrap()["seq"]
                    .as_u64()
                    .unwrap()
            })
            .collect();
        assert_eq!(seqs, [1, 2]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
