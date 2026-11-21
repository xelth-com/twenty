//! The live-update stream and its registry (WP-066, part C).
//!
//! The frontend opens the stream first thing, as `POST /metadata` with `Accept: text/event-stream` and
//! `subscription OnEventSubscription($eventStreamId: String!)` (a UUID it makes), marks it ready on the first `next`
//! frame, and registers what it watches with `AddQueryToEventStream` / `RemoveQueryFromEventStream`. **Observed on the
//! reference** (`corpus/tools/sse-observe.mjs`): `200 text/event-stream`, `Cache-Control: no-cache`, a comment (`:`) at
//! once, one `event: next` frame with the stream's id and three empty lists right after, then a comment about every 12
//! seconds; `AddQueryToEventStream` answers `true` for an open stream and `false` for an id no open stream has.
//!
//! Ours is that and no more - **no event is ever delivered** (live updates are a later package). It is for a
//! signed-in caller only (the gate runs before anything here); a stream belongs to the session that opened it and no
//! other session can register on it or learn that it exists; the number of open streams is capped per session and in
//! total, and over the cap is a named refusal; a stream ends when its session ends (checked at every keep-alive tick) and
//! when the client goes away (its guard is dropped with the response body).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::header::{self, HeaderValue};
use axum::response::Response;
use bytes::Bytes;
use futures_util::stream;

/// Open streams per session.
pub const MAX_STREAMS_PER_SESSION: usize = 8;
/// Open streams in all.
pub const MAX_STREAMS_TOTAL: usize = 256;
/// Registered queries per stream (the reference's own sessions register at most 70 over a whole session).
pub const MAX_QUERIES_PER_STREAM: usize = 512;
/// The longest stream id or query id taken.
const MAX_ID_BYTES: usize = 128;
/// The reference's keep-alive interval, observed: 12 seconds.
pub const KEEPALIVE: Duration = Duration::from_secs(12);

/// The caps; tests use smaller ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caps {
    pub per_session: usize,
    pub total: usize,
    pub queries: usize,
}

impl Default for Caps {
    fn default() -> Caps {
        Caps {
            per_session: MAX_STREAMS_PER_SESSION,
            total: MAX_STREAMS_TOTAL,
            queries: MAX_QUERIES_PER_STREAM,
        }
    }
}

/// Why a stream or a registration is refused (a named refusal for the caller, never a silent drop).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    BadId,
    SessionCap(usize),
    TotalCap(usize),
    QueryCap(usize),
    AlreadyOpen,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::BadId => write!(f, "the stream id or the query id is not a plain identifier of at most {MAX_ID_BYTES} characters"),
            Refused::SessionCap(n) => write!(f, "this session already has {n} open event streams, the most this server allows"),
            Refused::TotalCap(n) => write!(f, "this server already has {n} open event streams, the most it allows"),
            Refused::QueryCap(n) => write!(f, "this event stream already has {n} registered queries, the most this server allows"),
            Refused::AlreadyOpen => write!(f, "an event stream with this id is already open"),
        }
    }
}

struct Entry {
    session: String,
    queries: HashSet<String>,
}

#[derive(Default)]
struct Inner {
    streams: HashMap<String, Entry>,
}

/// The open streams.
pub struct Streams {
    caps: Caps,
    inner: Mutex<Inner>,
}

fn plain_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_BYTES
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
}

impl Streams {
    pub fn new(caps: Caps) -> Arc<Streams> {
        Arc::new(Streams {
            caps,
            inner: Mutex::new(Inner::default()),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        // a panic while the lock was held leaves plain data behind; the registry keeps working
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Opens a stream of `session`.
    pub fn open(self: &Arc<Self>, stream_id: &str, session: &str) -> Result<Guard, Refused> {
        if !plain_id(stream_id) {
            return Err(Refused::BadId);
        }
        let mut inner = self.lock();
        if inner.streams.contains_key(stream_id) {
            return Err(Refused::AlreadyOpen);
        }
        if inner.streams.len() >= self.caps.total {
            return Err(Refused::TotalCap(self.caps.total));
        }
        let mine = inner
            .streams
            .values()
            .filter(|e| e.session == session)
            .count();
        if mine >= self.caps.per_session {
            return Err(Refused::SessionCap(self.caps.per_session));
        }
        inner.streams.insert(
            stream_id.to_owned(),
            Entry {
                session: session.to_owned(),
                queries: HashSet::new(),
            },
        );
        Ok(Guard {
            streams: self.clone(),
            id: stream_id.to_owned(),
        })
    }

    /// `AddQueryToEventStream`: `true` when the caller's own stream is open, `false` for any other id (another
    /// session's stream included: it is never told to exist).
    pub fn add_query(
        &self,
        stream_id: &str,
        session: &str,
        query_id: &str,
    ) -> Result<bool, Refused> {
        if !plain_id(query_id) {
            return Err(Refused::BadId);
        }
        let mut inner = self.lock();
        match inner.streams.get_mut(stream_id) {
            Some(e) if e.session == session => {
                if !e.queries.contains(query_id) && e.queries.len() >= self.caps.queries {
                    return Err(Refused::QueryCap(self.caps.queries));
                }
                e.queries.insert(query_id.to_owned());
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// `RemoveQueryFromEventStream`: `true` when the caller's own stream is open (whether or not the query was
    /// registered: the reference answers `true` for an open stream), `false` otherwise.
    pub fn remove_query(&self, stream_id: &str, session: &str, query_id: &str) -> bool {
        let mut inner = self.lock();
        match inner.streams.get_mut(stream_id) {
            Some(e) if e.session == session => {
                e.queries.remove(query_id);
                true
            }
            _ => false,
        }
    }

    /// Streams open now.
    pub fn open_count(&self) -> usize {
        self.lock().streams.len()
    }

    /// Queries registered on a stream (tests).
    pub fn query_count(&self, stream_id: &str) -> Option<usize> {
        self.lock().streams.get(stream_id).map(|e| e.queries.len())
    }
}

/// An open stream's place in the registry: dropped with the response body, it frees the place.
pub struct Guard {
    streams: Arc<Streams>,
    id: String,
}

impl Guard {
    pub fn id(&self) -> &str {
        &self.id
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.streams.lock().streams.remove(&self.id);
    }
}

/// The first `next` frame: the stream's id and nothing in it.
pub fn first_frame(stream_id: &str) -> String {
    let body = serde_json::json!({
        "data": {
            "onEventSubscription": {
                "eventStreamId": stream_id,
                "objectRecordEventsWithQueryIds": [],
                "metadataEvents": [],
                "queueJobEvents": []
            }
        }
    });
    format!("event: next\ndata: {body}\n\n")
}

/// Asks, at every tick, whether the stream's session is still alive.
pub type Alive = Arc<
    dyn Fn() -> std::pin::Pin<Box<dyn std::future::Future<Output = bool> + Send>> + Send + Sync,
>;

enum Step {
    Comment,
    Next,
    Tick,
}

/// The response of an opened stream: the comment, the empty `next`, then a comment every `interval` for as long as
/// `alive` says yes and the client is there.
pub fn response(guard: Guard, interval: Duration, alive: Alive) -> Response {
    struct State {
        guard: Guard,
        step: Step,
        interval: Duration,
        alive: Alive,
    }
    let state = State {
        guard,
        step: Step::Comment,
        interval,
        alive,
    };
    let body = stream::unfold(state, |mut s| async move {
        let frame = match s.step {
            Step::Comment => {
                s.step = Step::Next;
                ":\n\n".to_owned()
            }
            Step::Next => {
                s.step = Step::Tick;
                first_frame(s.guard.id())
            }
            Step::Tick => {
                tokio::time::sleep(s.interval).await;
                if !(s.alive)().await {
                    return None;
                }
                ":\n\n".to_owned()
            }
        };
        Some((Ok::<Bytes, std::convert::Infallible>(Bytes::from(frame)), s))
    });
    let mut response = Response::new(Body::from_stream(body));
    let h = response.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps() -> Caps {
        Caps {
            per_session: 2,
            total: 3,
            queries: 2,
        }
    }

    #[test]
    fn a_stream_belongs_to_its_session_and_frees_its_place_when_dropped() {
        let streams = Streams::new(caps());
        let g = streams.open("s-1", "alice").unwrap();
        assert_eq!(streams.open_count(), 1);
        assert_eq!(streams.add_query("s-1", "alice", "q"), Ok(true));
        assert_eq!(
            streams.add_query("s-1", "bob", "q"),
            Ok(false),
            "another session's stream is never told to exist"
        );
        assert_eq!(streams.add_query("nope", "alice", "q"), Ok(false));
        assert!(streams.remove_query("s-1", "alice", "q"));
        assert!(streams.remove_query("s-1", "alice", "never-added"));
        assert!(!streams.remove_query("s-1", "bob", "q"));
        assert!(!streams.remove_query("nope", "alice", "q"));
        drop(g);
        assert_eq!(streams.open_count(), 0);
        assert_eq!(streams.add_query("s-1", "alice", "q"), Ok(false));
    }

    #[test]
    fn the_caps_are_named_refusals() {
        let streams = Streams::new(caps());
        let _a = streams.open("a", "alice").unwrap();
        let _b = streams.open("b", "alice").unwrap();
        assert_eq!(
            streams.open("c", "alice").err(),
            Some(Refused::SessionCap(2))
        );
        let _c = streams.open("c", "bob").unwrap();
        assert_eq!(streams.open("d", "carol").err(), Some(Refused::TotalCap(3)));
        assert_eq!(streams.open("a", "bob").err(), Some(Refused::AlreadyOpen));
        assert_eq!(streams.add_query("a", "alice", "q1"), Ok(true));
        assert_eq!(streams.add_query("a", "alice", "q2"), Ok(true));
        assert_eq!(
            streams.add_query("a", "alice", "q1"),
            Ok(true),
            "the same query again is not a new one"
        );
        assert_eq!(
            streams.add_query("a", "alice", "q3"),
            Err(Refused::QueryCap(2))
        );
    }

    #[test]
    fn ids_are_plain() {
        let streams = Streams::new(caps());
        for bad in [
            "",
            "a b",
            "a/b",
            "a\u{0}",
            &"x".repeat(MAX_ID_BYTES + 1),
            "<s>",
        ] {
            assert_eq!(
                streams.open(bad, "alice").err(),
                Some(Refused::BadId),
                "{bad:?}"
            );
        }
        let _g = streams
            .open("261a2587-9859-4b78-87da-25ee116e506e", "alice")
            .unwrap();
        assert_eq!(
            streams.add_query(
                "261a2587-9859-4b78-87da-25ee116e506e",
                "alice",
                "front-component-updated-272590a1"
            ),
            Ok(true)
        );
        assert_eq!(
            streams.add_query("261a2587-9859-4b78-87da-25ee116e506e", "alice", "a b"),
            Err(Refused::BadId)
        );
    }

    #[tokio::test]
    async fn a_stream_sends_the_comment_then_the_empty_next_and_ends_when_its_session_ends() {
        let streams = Streams::new(caps());
        let guard = streams.open("s-1", "alice").unwrap();
        // the session is alive for two ticks, then it ends
        let ticks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = ticks.clone();
        let alive: Alive = Arc::new(move || {
            let counter = counter.clone();
            Box::pin(async move { counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < 2 })
        });
        let response = response(guard, Duration::from_millis(5), alive);
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/event-stream"
        );
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-cache");
        assert_eq!(streams.open_count(), 1);
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        assert_eq!(
            String::from_utf8(bytes.to_vec()).unwrap(),
            format!(
                ":

{}:

:

",
                first_frame("s-1")
            ),
            "the comment, the empty next, a comment per tick while the session lives"
        );
        assert_eq!(
            streams.open_count(),
            0,
            "the stream's place is free once its body is gone"
        );
    }

    #[test]
    fn the_first_frame_is_the_recorded_one() {
        assert_eq!(
            first_frame("da9661e4-3748-4071-9f7b-b79308bfeef3"),
            "event: next\ndata: {\"data\":{\"onEventSubscription\":{\"eventStreamId\":\"da9661e4-3748-4071-9f7b-b79308bfeef3\",\"objectRecordEventsWithQueryIds\":[],\"metadataEvents\":[],\"queueJobEvents\":[]}}}\n\n"
        );
    }
}
