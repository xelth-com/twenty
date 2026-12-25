//! The live-update stream and its registry (WP-066, part C).
//!
//! The frontend opens the stream first thing, as `POST /metadata` with `Accept: text/event-stream` and
//! `subscription OnEventSubscription($eventStreamId: String!)` (a UUID it makes), marks it ready on the first `next`
//! frame, and registers what it watches with `AddQueryToEventStream` / `RemoveQueryFromEventStream`. **Observed on the
//! reference** (`corpus/tools/sse-observe.mjs`): `200 text/event-stream`, `Cache-Control: no-cache`, a comment (`:`) at
//! once, one `event: next` frame with the stream's id and three empty lists right after, then a comment about every 12
//! seconds; `AddQueryToEventStream` answers `true` for an open stream and `false` for an id no open stream has.
//!
//! Ours is that, and **the frames of a committed view write** (WP-064): every stream has a bounded channel, `publish` puts
//! the frames of a write into the channel of every stream of the workspace, and a stream whose channel is full is closed
//! (the client reconnects and resyncs by the collection hashes). Besides the comment every 12 seconds the reference sends
//! an empty `next` every 30 seconds; so do we. It is for a signed-in caller only (the gate runs before anything here); a
//! stream belongs to the session that opened it and no other session can register on it or learn that it exists; the
//! number of open streams is capped per session and in total, and over the cap is a named refusal; a stream ends when its
//! session ends (checked at every tick) and when the client goes away (its guard is dropped with the response body).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::header::{self, HeaderValue};
use axum::response::Response;
use bytes::Bytes;
use crm_views::navigation::frame_for;
use crm_views::Event;
use futures_util::stream;
use serde_json::{json, Map, Value};
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::locale::SOURCE;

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
/// The reference's empty `next` frame, besides the comment: every 30 seconds.
pub const NEXT_EVERY: Duration = Duration::from_secs(30);
/// Frames waiting in one stream's channel; one more and the stream is closed.
pub const MAX_QUEUED_FRAMES: usize = 64;

/// The caps; tests use smaller ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caps {
    pub per_session: usize,
    pub total: usize,
    pub queries: usize,
    /// Frames queued per stream before it is closed.
    pub queued: usize,
}

impl Default for Caps {
    fn default() -> Caps {
        Caps {
            per_session: MAX_STREAMS_PER_SESSION,
            total: MAX_STREAMS_TOTAL,
            queries: MAX_QUERIES_PER_STREAM,
            queued: MAX_QUEUED_FRAMES,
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
    /// This registration's own identity: a stream id can be registered again once an earlier registration of it was taken
    /// out (a full channel), and the guard of the earlier one must not remove the newer (WP-064 stage 3, part H).
    serial: u64,
    session: String,
    /// The workspace of the session: the frames of a write go to every stream of it.
    workspace: String,
    /// The user workspace of the session: an event of somebody's own navigation menu item goes to nobody else.
    user: String,
    queries: HashSet<String>,
    /// Whether the subscription selected `__typename` (the reference's frames follow the selection).
    typename: bool,
    /// The language of the session when it opened the stream: the reference takes it once, at the subscription.
    locale: String,
    tx: mpsc::Sender<String>,
    /// Set when the stream is closed by the server (its session ended, the workspace's state became unknown): what it has
    /// queued is NOT sent (WP-064 stage 3, part G).
    cut: Arc<AtomicBool>,
}

/// An event as it is sent.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Owned {
    /// The user it goes to; `None`: to everybody.
    pub owner: Option<String>,
    pub shown: Value,
}

/// What `publish` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Published {
    /// Streams of the workspace that were handed every frame.
    pub delivered: usize,
    /// Streams closed: their channel was full, or the frames could not be told in their language.
    pub closed: usize,
}

#[derive(Default)]
struct Inner {
    streams: HashMap<String, Entry>,
    /// The serial of the last registration.
    serial: u64,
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

    /// Opens a stream of `session` (of no workspace: it receives no published frame).
    pub fn open(self: &Arc<Self>, stream_id: &str, session: &str) -> Result<Guard, Refused> {
        self.open_in(stream_id, session, "", false, SOURCE)
    }

    /// Opens a stream of `session`, of `workspace`: the frames published for the workspace are queued on it.
    /// `typename` is whether the subscription selected `__typename`.
    pub fn open_in(
        self: &Arc<Self>,
        stream_id: &str,
        session: &str,
        workspace: &str,
        typename: bool,
        locale: &str,
    ) -> Result<Guard, Refused> {
        self.open_as(stream_id, session, workspace, "", typename, locale)
    }

    /// [`Streams::open_in`] for a user workspace.
    pub fn open_as(
        self: &Arc<Self>,
        stream_id: &str,
        session: &str,
        workspace: &str,
        user: &str,
        typename: bool,
        locale: &str,
    ) -> Result<Guard, Refused> {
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
        let (tx, rx) = mpsc::channel(self.caps.queued.max(1));
        let cut = Arc::new(AtomicBool::new(false));
        inner.serial += 1;
        let serial = inner.serial;
        inner.streams.insert(
            stream_id.to_owned(),
            Entry {
                serial,
                session: session.to_owned(),
                workspace: workspace.to_owned(),
                user: user.to_owned(),
                queries: HashSet::new(),
                typename,
                locale: locale.to_owned(),
                tx,
                cut: cut.clone(),
            },
        );
        Ok(Guard {
            streams: self.clone(),
            id: stream_id.to_owned(),
            serial,
            typename,
            rx: Some(rx),
            cut,
        })
    }

    /// Closes every stream of `session` at once - signed out, revoked, expired: they are taken out of the registry and what
    /// they have queued is not sent. Returns how many were closed.
    pub fn close_session(&self, session: &str) -> usize {
        self.close_where(|e| e.session == session)
    }

    /// Closes every stream of `workspace`, what they have queued not sent: the clients read the state again (a write whose
    /// outcome is unknown, WP-064 stage 3, part C; an event a stream may not be fed, part F).
    pub fn close_workspace(&self, workspace: &str) -> usize {
        self.close_where(|e| e.workspace == workspace)
    }

    fn close_where(&self, which: impl Fn(&Entry) -> bool) -> usize {
        let mut inner = self.lock();
        let ids: Vec<String> = inner
            .streams
            .iter()
            .filter(|(_, e)| which(e))
            .map(|(id, _)| id.clone())
            .collect();
        for id in &ids {
            if let Some(e) = inner.streams.remove(id) {
                e.cut.store(true, Ordering::SeqCst);
            }
        }
        ids.len()
    }

    /// The frames of a committed write (each the `metadataEvents` list of one frame, in order) to every open stream of
    /// `workspace`, the writer's own included. A stream whose channel is full - a client that does not read - is cut at once
    /// (WP-064 stage 4, part B): it is taken out of the registry, its cut flag is set, its response ends at its next turn and
    /// nothing it had queued is sent; the client, which reconnects, reads the state again by the collection hashes. Nothing
    /// waits: a slow stream never holds a write back.
    pub fn publish(&self, workspace: &str, frames: &[Value]) -> Published {
        self.deliver(workspace, |entry| {
            (entry.locale == SOURCE).then(|| frames.to_vec())
        })
    }

    /// The languages besides English of the streams open for `workspace`.
    pub fn locales_of(&self, workspace: &str) -> HashSet<String> {
        self.lock()
            .streams
            .values()
            .filter(|e| e.workspace == workspace && e.locale != SOURCE)
            .map(|e| e.locale.clone())
            .collect()
    }

    /// [`Streams::publish`] for the events of a write, `spoken` the same frames in the other languages: each stream is sent those
    /// its user may see, a frame of none is not sent. A stream whose language is not among them is closed.
    pub fn publish_events(
        &self,
        workspace: &str,
        frames: &[Vec<Event>],
        spoken: &HashMap<String, Vec<Vec<Event>>>,
    ) -> Published {
        self.deliver(workspace, |entry| {
            let own = if entry.locale == SOURCE {
                Some(frames)
            } else {
                spoken.get(&entry.locale).map(Vec::as_slice)
            };
            own.map(|frames| {
                frames
                    .iter()
                    .map(|frame| frame_for(frame, Some(&entry.user)))
                    .filter(|frame| !frame.is_empty())
                    .map(|frame| frame.iter().map(Event::to_value).collect())
                    .collect()
            })
        })
    }

    /// [`Streams::publish`] for events that say whose they are: one with an owner goes to that user alone.
    pub(crate) fn publish_owned(&self, workspace: &str, frames: &[Vec<Owned>]) -> Published {
        self.deliver(workspace, |entry| {
            let is_theirs = |event: &&Owned| event.owner.as_ref().is_none_or(|o| *o == entry.user);
            let shown = |frame: &Vec<Owned>| {
                let theirs = frame.iter().filter(is_theirs);
                theirs.map(|event| event.shown.clone()).collect::<Vec<_>>()
            };
            let frames = || frames.iter().map(shown).filter(|frame| !frame.is_empty());
            (entry.locale == SOURCE).then(|| frames().map(Value::Array).collect())
        })
    }

    /// `frames`: what a stream is sent; `None` closes it.
    fn deliver(&self, workspace: &str, frames: impl Fn(&Entry) -> Option<Vec<Value>>) -> Published {
        let mut inner = self.lock();
        let mut out = Published::default();
        let mut closing: Vec<String> = Vec::new();
        for (id, entry) in inner.streams.iter() {
            if entry.workspace != workspace {
                continue;
            }
            let own = frames(entry);
            let mut whole = own.is_some();
            for events in own.unwrap_or_default() {
                if entry
                    .tx
                    .try_send(frame_text(id, entry.typename, &events))
                    .is_err()
                {
                    whole = false;
                    break;
                }
            }
            if whole {
                out.delivered += 1;
            } else {
                closing.push(id.clone());
            }
        }
        // a stream that overflowed has lost frames: it is cut at once, and what it had queued is not sent (WP-064 stage 4,
        // part B) - its client reads the state again, and an invalidation of the workspace reaches it like every other stream
        for id in closing {
            if let Some(e) = inner.streams.remove(&id) {
                e.cut.store(true, Ordering::SeqCst);
            }
            out.closed += 1;
        }
        out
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
    /// The registration this guard holds; another registration of the same id is not its to remove.
    serial: u64,
    typename: bool,
    rx: Option<mpsc::Receiver<String>>,
    cut: Arc<AtomicBool>,
}

impl Guard {
    pub fn id(&self) -> &str {
        &self.id
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let mut inner = self.streams.lock();
        if inner
            .streams
            .get(&self.id)
            .is_some_and(|e| e.serial == self.serial)
        {
            inner.streams.remove(&self.id);
        }
    }
}

/// The first `next` frame: the stream's id and nothing in it.
pub fn first_frame(stream_id: &str) -> String {
    frame_text(stream_id, false, &json!([]))
}

/// A `next` frame: the stream's id and these `metadataEvents`. `typename` adds the `__typename` the reference sends when
/// the subscription selects it.
pub fn frame_text(stream_id: &str, typename: bool, metadata_events: &Value) -> String {
    let mut inner = Map::new();
    inner.insert("eventStreamId".into(), json!(stream_id));
    inner.insert("objectRecordEventsWithQueryIds".into(), json!([]));
    inner.insert("metadataEvents".into(), metadata_events.clone());
    inner.insert("queueJobEvents".into(), json!([]));
    if typename {
        inner.insert("__typename".into(), json!("EventSubscription"));
    }
    let body = json!({ "data": { "onEventSubscription": Value::Object(inner) } });
    format!("event: next\ndata: {body}\n\n")
}

/// Whether a subscription's selection under `onEventSubscription` asks `__typename`.
pub fn selects_typename(selections: &[&crm_state::query::Sel]) -> bool {
    selections.iter().any(|set| {
        set.items.iter().any(
            |i| matches!(i, graphql_parser::query::Selection::Field(f) if f.name == "__typename"),
        )
    })
}

/// Asks, at every tick, whether the stream's session is still alive.
pub type Alive = Arc<
    dyn Fn() -> std::pin::Pin<Box<dyn std::future::Future<Output = bool> + Send>> + Send + Sync,
>;

enum Step {
    Comment,
    Next,
    Live,
}

/// The response of an opened stream: the comment, the empty `next`, then the frames of the writes as they are published,
/// a comment every `interval` and an empty `next` every [`NEXT_EVERY`], for as long as `alive` says yes and the client is
/// there. The stream also ends when its channel is closed (a full channel closed it).
pub fn response(guard: Guard, interval: Duration, alive: Alive) -> Response {
    response_with(guard, interval, NEXT_EVERY, alive)
}

/// [`response_with`], ending when the session expires (`expires_in` from now).
pub fn response_until(
    guard: Guard,
    interval: Duration,
    next_every: Duration,
    alive: Alive,
    expires_in: Duration,
) -> Response {
    respond(
        guard,
        interval,
        next_every,
        alive,
        Some(Instant::now() + expires_in),
    )
}

struct Live {
    guard: Guard,
    rx: mpsc::Receiver<String>,
    /// When the session expires, if known: the stream ends then.
    until: Option<Instant>,
    step: Step,
    interval: Duration,
    next_every: Duration,
    next_comment: Instant,
    next_empty: Instant,
    alive: Alive,
}

/// [`response`] with the empty `next` every `next_every` (tests use short ones).
pub fn response_with(
    guard: Guard,
    interval: Duration,
    next_every: Duration,
    alive: Alive,
) -> Response {
    respond(guard, interval, next_every, alive, None)
}

fn respond(
    mut guard: Guard,
    interval: Duration,
    next_every: Duration,
    alive: Alive,
    until: Option<Instant>,
) -> Response {
    // a guard whose channel was taken before has nothing to receive: the keep-alives only
    let rx = guard.rx.take().unwrap_or_else(|| mpsc::channel(1).1);
    let now = Instant::now();
    let state = Live {
        guard,
        rx,
        until,
        step: Step::Comment,
        interval,
        next_every,
        next_comment: now + interval,
        next_empty: now + next_every,
        alive,
    };
    let body = stream::unfold(state, |mut s| async move {
        // every chunk - the opening comment and the first empty `next` included (WP-064 stage 6, part B) - only while the
        // stream is not cut and its deadline has not passed
        if s.guard.cut.load(Ordering::SeqCst) || s.until.is_some_and(|at| Instant::now() >= at) {
            return None;
        }
        let frame = match s.step {
            Step::Comment => {
                s.step = Step::Next;
                ":\n\n".to_owned()
            }
            Step::Next => {
                s.step = Step::Live;
                frame_text(s.guard.id(), s.guard.typename, &json!([]))
            }
            Step::Live => {
                if s.guard.cut.load(Ordering::SeqCst) {
                    return None;
                }
                let due = s.next_comment.min(s.next_empty);
                let until = s.until;
                tokio::select! {
                    biased;
                    () = async {
                        match until {
                            Some(at) => tokio::time::sleep_until(at).await,
                            None => std::future::pending().await,
                        }
                    } => return None,
                    frame = s.rx.recv() => match frame {
                        // a frame of a write goes out only while the stream is not cut and its session lives: a session
                        // that ended (signed out, revoked, expired) gets nothing more, queued or not
                        Some(f) => {
                            if s.guard.cut.load(Ordering::SeqCst) || !(s.alive)().await {
                                return None;
                            }
                            // the end may have come while the session was being asked (WP-064 stage 4, part B): the cut and the
                            // deadline are looked at again before the frame is handed over
                            if s.guard.cut.load(Ordering::SeqCst)
                                || s.until.is_some_and(|at| Instant::now() >= at)
                            {
                                return None;
                            }
                            f
                        }
                        // the registry let go of this stream: it was full, the client resyncs
                        None => return None,
                    },
                    () = tokio::time::sleep_until(due) => {
                        if !(s.alive)().await {
                            return None;
                        }
                        // the same second look as for a frame (WP-064 stage 5, part B): not even an empty keepalive leaves
                        // after the end that came while the session was being asked
                        if s.guard.cut.load(Ordering::SeqCst)
                            || s.until.is_some_and(|at| Instant::now() >= at)
                        {
                            return None;
                        }
                        // when both are due the comment goes now and the empty next at the very next turn
                        let now = Instant::now();
                        if now >= s.next_comment {
                            s.next_comment = now + s.interval;
                            ":

".to_owned()
                        } else {
                            s.next_empty = now + s.next_every;
                            frame_text(s.guard.id(), s.guard.typename, &json!([]))
                        }
                    }
                }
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
            queued: 2,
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

    // ---- the frames of a write (WP-064) -----------------------------------------------------------------------------------

    fn always_alive() -> Alive {
        Arc::new(|| Box::pin(async { true }))
    }

    /// The next chunk of a response body, or `None` when it has ended or nothing comes within `wait`.
    async fn chunk(
        body: &mut (impl futures_util::Stream<Item = Result<Bytes, axum::Error>> + Unpin),
        wait: Duration,
    ) -> Option<String> {
        use futures_util::StreamExt;
        match tokio::time::timeout(wait, body.next()).await {
            Ok(Some(Ok(b))) => Some(String::from_utf8(b.to_vec()).unwrap()),
            _ => None,
        }
    }

    fn opened(
        streams: &Arc<Streams>,
        id: &str,
        workspace: &str,
    ) -> impl futures_util::Stream<Item = Result<Bytes, axum::Error>> + Unpin {
        let guard = streams
            .open_in(id, "alice", workspace, false, "en")
            .unwrap();
        let response = response_with(
            guard,
            Duration::from_secs(3600),
            Duration::from_secs(3600),
            always_alive(),
        );
        Box::pin(response.into_body().into_data_stream())
    }

    #[tokio::test]
    async fn two_streams_of_a_workspace_receive_the_frames_of_a_write_in_order() {
        let streams = Streams::new(Caps {
            per_session: 8,
            total: 8,
            queued: 8,
            ..caps()
        });
        let mut a = opened(&streams, "s-a", "w");
        let mut b = opened(&streams, "s-b", "w");
        let mut other = opened(&streams, "s-c", "another-workspace");
        let wait = Duration::from_secs(5);
        for body in [&mut a, &mut b, &mut other] {
            assert_eq!(chunk(body, wait).await.as_deref(), Some(":\n\n"));
            assert!(chunk(body, wait).await.unwrap().starts_with("event: next"));
        }
        let frames = vec![
            json!([{"type": "UPDATED", "metadataName": "view", "recordId": "v1"}]),
            json!([{"type": "DELETED", "metadataName": "viewGroup", "recordId": "g1"}, {"type": "CREATED", "metadataName": "viewGroup", "recordId": "g2"}]),
        ];
        let sent = streams.publish("w", &frames);
        assert_eq!((sent.delivered, sent.closed), (2, 0));
        for (body, id) in [(&mut a, "s-a"), (&mut b, "s-b")] {
            for events in &frames {
                assert_eq!(
                    chunk(body, wait).await.unwrap(),
                    frame_text(id, false, events),
                    "each stream gets every frame, with its own id, in the order of the write"
                );
            }
        }
        assert_eq!(
            chunk(&mut other, Duration::from_millis(100)).await,
            None,
            "a stream of another workspace is sent nothing"
        );
        let sent = streams.publish("a workspace with no stream", &frames);
        assert_eq!((sent.delivered, sent.closed), (0, 0));
    }

    #[tokio::test]
    async fn a_stream_whose_channel_is_full_is_closed_and_the_others_go_on() {
        let streams = Streams::new(Caps {
            queued: 2,
            ..caps()
        });
        let mut slow = opened(&streams, "s-slow", "w");
        let mut quick = opened(&streams, "s-quick", "w");
        let wait = Duration::from_secs(5);
        for body in [&mut slow, &mut quick] {
            chunk(body, wait).await.unwrap();
            chunk(body, wait).await.unwrap();
        }
        // the quick one reads after every frame, the slow one never reads
        let frame = json!([{"type": "UPDATED", "metadataName": "view", "recordId": "v1"}]);
        let mut closed = 0;
        for _ in 0..3 {
            let sent = streams.publish("w", std::slice::from_ref(&frame));
            closed += sent.closed;
            assert!(
                chunk(&mut quick, wait).await.is_some(),
                "the quick stream still gets it"
            );
        }
        assert_eq!(
            closed, 1,
            "the third frame did not fit in two places: closed, once"
        );
        assert_eq!(
            streams.open_count(),
            1,
            "the closed stream left the registry"
        );
        // the slow stream is cut at once (WP-064 stage 4, part B, a decision: it was drained before): what it had queued is
        // not sent - its client has lost frames and reads again anyway - and its body ends
        use futures_util::StreamExt;
        assert!(
            matches!(tokio::time::timeout(wait, slow.next()).await, Ok(None)),
            "the overflowed stream ends with nothing more"
        );
        let sent = streams.publish("w", std::slice::from_ref(&frame));
        assert_eq!((sent.delivered, sent.closed), (1, 0));
    }

    #[tokio::test]
    async fn the_empty_next_comes_besides_the_comment() {
        let streams = Streams::new(caps());
        let guard = streams.open_in("s-1", "alice", "w", true, "en").unwrap();
        let response = response_with(
            guard,
            Duration::from_millis(40),
            Duration::from_millis(100),
            always_alive(),
        );
        let mut body = Box::pin(response.into_body().into_data_stream());
        let mut seen = Vec::new();
        while seen.len() < 12 {
            match chunk(&mut body, Duration::from_secs(5)).await {
                Some(c) => seen.push(c),
                None => break,
            }
        }
        let empty = frame_text("s-1", true, &json!([]));
        assert_eq!(
            seen[1], empty,
            "the first next follows the subscription's __typename"
        );
        assert!(seen[0] == ":\n\n");
        assert!(
            seen[2..].iter().filter(|c| **c == empty).count() >= 1,
            "an empty next after the first one: {seen:?}"
        );
        assert!(
            seen[2..].iter().filter(|c| **c == ":\n\n").count() >= 2,
            "{seen:?}"
        );
    }

    /// WP-064 stage 3, part G: a session that ended gets nothing more. A frame queued for a stream whose session has ended
    /// (signed out, revoked, expired: `alive` says no) is not sent; the stream ends instead.
    #[tokio::test]
    async fn a_queued_frame_is_not_sent_after_the_session_ended() {
        let streams = Streams::new(caps());
        let guard = streams.open_in("s-1", "alice", "w", false, "en").unwrap();
        let live = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let flag = live.clone();
        let alive: Alive = Arc::new(move || {
            let flag = flag.clone();
            Box::pin(async move { flag.load(std::sync::atomic::Ordering::SeqCst) })
        });
        let response = response_with(
            guard,
            Duration::from_secs(3600),
            Duration::from_secs(3600),
            alive,
        );
        let mut body = Box::pin(response.into_body().into_data_stream());
        let wait = Duration::from_secs(5);
        chunk(&mut body, wait).await.unwrap();
        chunk(&mut body, wait).await.unwrap();
        // the session ends; a write's frame is queued before anything noticed
        live.store(false, std::sync::atomic::Ordering::SeqCst);
        let frame = json!([{"type": "UPDATED", "metadataName": "view", "recordId": "v1"}]);
        assert_eq!(
            streams.publish("w", std::slice::from_ref(&frame)).delivered,
            1
        );
        use futures_util::StreamExt;
        let next = tokio::time::timeout(wait, body.next()).await;
        assert!(
            matches!(next, Ok(None)),
            "the stream ends and the frame is not sent: {next:?}"
        );
    }
    /// WP-064 stage 3, part G: closing a session's streams (sign-out) takes them out at once, and what they had queued is not
    /// sent; the streams of other sessions go on.
    #[tokio::test]
    async fn closing_a_session_ends_its_streams_and_drops_what_they_queued() {
        let streams = Streams::new(caps());
        let mut mine = opened(&streams, "s-1", "w");
        let guard = streams.open_in("s-2", "bob", "w", false, "en").unwrap();
        let mut theirs = Box::pin(
            response_with(
                guard,
                Duration::from_secs(3600),
                Duration::from_secs(3600),
                always_alive(),
            )
            .into_body()
            .into_data_stream(),
        );
        let wait = Duration::from_secs(5);
        chunk(&mut mine, wait).await.unwrap();
        chunk(&mut mine, wait).await.unwrap();
        chunk(&mut theirs, wait).await.unwrap();
        chunk(&mut theirs, wait).await.unwrap();
        let frame = json!([{"type": "UPDATED", "metadataName": "view", "recordId": "v1"}]);
        streams.publish("w", std::slice::from_ref(&frame));
        assert_eq!(streams.close_session("alice"), 1);
        use futures_util::StreamExt;
        assert!(matches!(
            tokio::time::timeout(wait, mine.next()).await,
            Ok(None)
        ));
        assert_eq!(
            chunk(&mut theirs, wait).await.unwrap(),
            frame_text("s-2", false, &frame),
            "another session's stream still gets its frame"
        );
    }

    /// WP-064 stage 3, part G: a stream ends when its session expires, with nothing published.
    #[tokio::test]
    async fn a_stream_ends_when_its_session_expires() {
        let streams = Streams::new(caps());
        let guard = streams.open_in("s-1", "alice", "w", false, "en").unwrap();
        let response = response_until(
            guard,
            Duration::from_secs(3600),
            Duration::from_secs(3600),
            always_alive(),
            Duration::from_millis(200),
        );
        let mut body = Box::pin(response.into_body().into_data_stream());
        let wait = Duration::from_secs(5);
        chunk(&mut body, wait).await.unwrap();
        chunk(&mut body, wait).await.unwrap();
        use futures_util::StreamExt;
        assert!(matches!(
            tokio::time::timeout(wait, body.next()).await,
            Ok(None)
        ));
    }

    /// WP-064 stage 3, part H: the guard of a stream that was taken out (its channel was full) does not remove a newer
    /// registration of the same id when it is dropped; the newer one still receives the next frame.
    #[tokio::test]
    async fn the_guard_of_an_evicted_stream_does_not_remove_a_newer_registration_of_its_id() {
        let streams = Streams::new(Caps {
            queued: 1,
            ..caps()
        });
        let frame = json!([{"type": "UPDATED", "metadataName": "view", "recordId": "v1"}]);
        let old = streams.open_in("s-1", "alice", "w", false, "en").unwrap();
        let sent = streams.publish("w", &[frame.clone(), frame.clone()]);
        assert_eq!(
            (sent.delivered, sent.closed),
            (0, 1),
            "the full stream is taken out"
        );
        // the client reconnects with the same id while the old response body still exists
        let mut new = opened(&streams, "s-1", "w");
        let wait = Duration::from_secs(5);
        chunk(&mut new, wait).await.unwrap();
        chunk(&mut new, wait).await.unwrap();
        drop(old);
        assert_eq!(
            streams.open_count(),
            1,
            "the newer registration is still there"
        );
        let sent = streams.publish("w", std::slice::from_ref(&frame));
        assert_eq!((sent.delivered, sent.closed), (1, 0));
        assert_eq!(
            chunk(&mut new, wait).await.unwrap(),
            frame_text("s-1", false, &frame)
        );
    }

    /// A liveness check that stops until it is released, and says when it has been asked.
    fn paused_alive() -> (Alive, Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>) {
        let asked = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let (a, r) = (asked.clone(), release.clone());
        let alive: Alive = Arc::new(move || {
            let (a, r) = (a.clone(), r.clone());
            Box::pin(async move {
                a.notify_one();
                r.notified().await;
                true
            })
        });
        (alive, asked, release)
    }

    /// WP-064 stage 4, part B: a frame taken from the queue while its session is being asked is not sent when the stream is
    /// cut in the meantime - even though the liveness check, released afterwards, says "alive".
    #[tokio::test]
    async fn a_cut_during_the_liveness_check_ends_the_stream_without_the_frame() {
        use futures_util::StreamExt;
        let streams = Streams::new(caps());
        let guard = streams.open_in("s-1", "alice", "w", false, "en").unwrap();
        let (alive, asked, release) = paused_alive();
        let response = response_with(
            guard,
            Duration::from_secs(3600),
            Duration::from_secs(3600),
            alive,
        );
        let mut body = Box::pin(response.into_body().into_data_stream());
        let wait = Duration::from_secs(5);
        chunk(&mut body, wait).await.unwrap();
        chunk(&mut body, wait).await.unwrap();
        let frame = json!([{"type": "UPDATED", "metadataName": "view", "recordId": "v1"}]);
        streams.publish("w", std::slice::from_ref(&frame));
        let next = tokio::spawn(async move { body.next().await.map(|r| r.is_ok()) });
        tokio::time::timeout(wait, asked.notified()).await.unwrap();
        assert_eq!(streams.close_session("alice"), 1);
        release.notify_one();
        assert_eq!(
            tokio::time::timeout(wait, next).await.unwrap().unwrap(),
            None,
            "the body ends, and the frame is not sent"
        );
    }

    /// WP-064 stage 4, part B: the same with the session's deadline passing while it is being asked.
    #[tokio::test]
    async fn a_deadline_passed_during_the_liveness_check_ends_the_stream_without_the_frame() {
        use futures_util::StreamExt;
        let streams = Streams::new(caps());
        let guard = streams.open_in("s-1", "alice", "w", false, "en").unwrap();
        let (alive, asked, release) = paused_alive();
        let response = response_until(
            guard,
            Duration::from_secs(3600),
            Duration::from_secs(3600),
            alive,
            Duration::from_millis(600),
        );
        let mut body = Box::pin(response.into_body().into_data_stream());
        let wait = Duration::from_secs(5);
        chunk(&mut body, wait).await.unwrap();
        chunk(&mut body, wait).await.unwrap();
        let frame = json!([{"type": "UPDATED", "metadataName": "view", "recordId": "v1"}]);
        streams.publish("w", std::slice::from_ref(&frame));
        let next = tokio::spawn(async move { body.next().await.map(|r| r.is_ok()) });
        tokio::time::timeout(wait, asked.notified()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(900)).await;
        release.notify_one();
        assert_eq!(
            tokio::time::timeout(wait, next).await.unwrap().unwrap(),
            None,
            "the body ends, and the frame is not sent"
        );
    }

    /// WP-064 stage 5, part B: the keepalive follows the same rule as a frame - a cut while the session is asked at the tick
    /// ends the stream; not even an empty comment leaves.
    #[tokio::test]
    async fn a_cut_during_the_keepalive_check_ends_the_stream_without_the_comment() {
        use futures_util::StreamExt;
        let streams = Streams::new(caps());
        let guard = streams.open_in("s-1", "alice", "w", false, "en").unwrap();
        let (alive, asked, release) = paused_alive();
        let response = response_with(
            guard,
            Duration::from_millis(50),
            Duration::from_secs(3600),
            alive,
        );
        let mut body = Box::pin(response.into_body().into_data_stream());
        let wait = Duration::from_secs(5);
        chunk(&mut body, wait).await.unwrap();
        chunk(&mut body, wait).await.unwrap();
        let next = tokio::spawn(async move { body.next().await.map(|r| r.is_ok()) });
        tokio::time::timeout(wait, asked.notified()).await.unwrap();
        assert_eq!(streams.close_session("alice"), 1);
        release.notify_one();
        assert_eq!(
            tokio::time::timeout(wait, next).await.unwrap().unwrap(),
            None,
            "the body ends, and no keepalive is sent"
        );
    }

    /// WP-064 stage 5, part B: the same with the session's deadline passing while it is asked at the tick.
    #[tokio::test]
    async fn a_deadline_passed_during_the_keepalive_check_ends_the_stream_without_the_comment() {
        use futures_util::StreamExt;
        let streams = Streams::new(caps());
        let guard = streams.open_in("s-1", "alice", "w", false, "en").unwrap();
        let (alive, asked, release) = paused_alive();
        let response = response_until(
            guard,
            Duration::from_millis(100),
            Duration::from_secs(3600),
            alive,
            Duration::from_millis(600),
        );
        let mut body = Box::pin(response.into_body().into_data_stream());
        let wait = Duration::from_secs(5);
        chunk(&mut body, wait).await.unwrap();
        chunk(&mut body, wait).await.unwrap();
        let next = tokio::spawn(async move { body.next().await.map(|r| r.is_ok()) });
        tokio::time::timeout(wait, asked.notified()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(900)).await;
        release.notify_one();
        assert_eq!(
            tokio::time::timeout(wait, next).await.unwrap().unwrap(),
            None,
            "the body ends, and no keepalive is sent"
        );
    }

    /// WP-064 stage 6, part B: the first two chunks follow the rule too - a stream cut before its first poll, or between the
    /// opening comment and the first empty `next`, sends nothing more.
    #[tokio::test]
    async fn a_stream_cut_before_its_first_chunks_sends_nothing() {
        use futures_util::StreamExt;
        let wait = Duration::from_secs(5);
        // cut before the first poll
        let streams = Streams::new(caps());
        let mut body = opened(&streams, "s-1", "w");
        assert_eq!(streams.close_session("alice"), 1);
        assert!(
            matches!(tokio::time::timeout(wait, body.next()).await, Ok(None)),
            "no opening comment after the cut"
        );
        // cut between the comment and the first empty next
        let streams = Streams::new(caps());
        let mut body = opened(&streams, "s-2", "w");
        assert_eq!(chunk(&mut body, wait).await.as_deref(), Some(":\n\n"));
        assert_eq!(streams.close_session("alice"), 1);
        assert!(
            matches!(tokio::time::timeout(wait, body.next()).await, Ok(None)),
            "no first next after the cut"
        );
    }

    /// WP-064 stage 6, part B: the same with the session's deadline passed before the first chunk, and between the two.
    #[tokio::test]
    async fn a_stream_past_its_deadline_before_its_first_chunks_sends_nothing() {
        use futures_util::StreamExt;
        let wait = Duration::from_secs(5);
        let streams = Streams::new(caps());
        let guard = streams.open_in("s-1", "alice", "w", false, "en").unwrap();
        let response = response_until(
            guard,
            Duration::from_secs(3600),
            Duration::from_secs(3600),
            always_alive(),
            Duration::ZERO,
        );
        let mut body = Box::pin(response.into_body().into_data_stream());
        assert!(
            matches!(tokio::time::timeout(wait, body.next()).await, Ok(None)),
            "no opening comment after the deadline"
        );
        let guard = streams.open_in("s-2", "alice", "w", false, "en").unwrap();
        let response = response_until(
            guard,
            Duration::from_secs(3600),
            Duration::from_secs(3600),
            always_alive(),
            Duration::from_millis(300),
        );
        let mut body = Box::pin(response.into_body().into_data_stream());
        assert_eq!(chunk(&mut body, wait).await.as_deref(), Some(":\n\n"));
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(
            matches!(tokio::time::timeout(wait, body.next()).await, Ok(None)),
            "no first next after the deadline"
        );
    }
}
