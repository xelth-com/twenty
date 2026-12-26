//! Identity of our own in the gateway (WP-065b): `ECK_CRM_NATIVE_IDENTITY=on`.
//!
//! **What it does.** The sign-in exchange of the stock frontend is answered here, from our own store, as
//! the reference answers it (`docs/upstream/12-sign-in-observed.md`, case by case): `getPublicWorkspaceDataByDomain`,
//! `checkUserExists`, `getLoginTokenFromCredentials`, `getAuthTokensFromLoginToken`, `signOut` and
//! `currentUserSessions` (`ops.rs`); `renewToken` is refused by name (decision 3 of the review). **Every
//! other request to `/graphql` and `/metadata` first passes `crm_auth::check_request`** - records, workspace
//! state, everything - and is answered, refused or forwarded only for a caller; with no caller there is no
//! answer, and the refusal is the reference's for that case (`reply.rs`). The caller's member is what
//! `createdBy` and `updatedBy` are made from ([`Authenticated`], `Native::caller_for`).
//!
//! **What it does not do yet: permissions.** A role says who a member is; it is not enforced (WP-067). Until
//! then every signed-in caller of the workspace is served alike.
//!
//! **Where the pieces are.** `reply.rs`: the bodies, cookies and origin rule. `project.rs`: a selection set
//! over a value. `ops.rs`: the six operations. `bridge.rs` (a module of its own, development mode only):
//! the reference's session kept beside ours so that forwarded requests reach the reference as the same
//! person. Here: the configuration, [`Identity`], the credential check and its mapping to refusals, and the
//! forwarding rules.
//!
//! **The rules this module holds, whatever an operation does** (WP-065 review, stage 2):
//!
//! 1. no mutation runs on a GET (`gate_get`); a mutation over GET is refused as the reference refuses it;
//! 2. the request's own origin is configuration (`ECK_CRM_PUBLIC_ORIGINS`), never the `Host` header: a
//!    cookie-authenticated unsafe request must carry an `Origin` equal to one of them, and no other origin
//!    is ever told it may send credentials;
//! 3. a secret is never logged, never in an error, never in a `Debug` output; the store holds hashes;
//! 4. our cookie, our tokens and our keys are never sent to the reference, and the reference's session
//!    cookie never reaches a client.

pub mod ops;
pub mod project;
pub mod reply;

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use anyhow::{bail, Context};
use axum::http::header::{self, HeaderMap, HeaderName, HeaderValue};
use crm_auth::{
    check_api_key, decide_request, peek_kind, presented_credential, ApiKeyRefusal, Argon2Hasher,
    CredentialVia, Policy, RequestParts, RequestRefusal, SecretHash, SecretKind, StoredApiKey,
    StoredSession, ThrottleLimits, Timestamp, WorkspaceId,
};
use crm_state::query::{FragDef, Operation, Sel};
use crm_state::schema::Schema;
use crm_store::{AuthStore, SessionBy};
use graphql_parser::query::Selection;
use serde_json::{Map, Value};
use tracing::warn;

use crate::bridge::{self, Bridge};
use reply::{Cors, Reply, HOST_SESSION_COOKIE, SESSION_COOKIE};

/// Reads the configuration of native identity.
pub const ENV_NATIVE_IDENTITY: &str = "ECK_CRM_NATIVE_IDENTITY";
/// The workspace's public origins, comma-separated (`http://127.0.0.1:3460`): the only origins whose
/// cookie-authenticated unsafe requests are accepted, and the only ones told they may send credentials.
pub const ENV_PUBLIC_ORIGINS: &str = "ECK_CRM_PUBLIC_ORIGINS";
/// Failures per account in a window (default 10).
pub const ENV_THROTTLE_ACCOUNT: &str = "ECK_CRM_THROTTLE_PER_ACCOUNT";
/// Failures per address in a window (default 50).
pub const ENV_THROTTLE_ADDRESS: &str = "ECK_CRM_THROTTLE_PER_ADDRESS";
/// The window, in seconds (default 900).
pub const ENV_THROTTLE_WINDOW: &str = "ECK_CRM_THROTTLE_WINDOW_SECONDS";
/// The upstream is read here only to tell whether one was *configured*: with native identity on and an
/// upstream set, the development-mode bridge is on.
const ENV_UPSTREAM: &str = crate::config::ENV_UPSTREAM;

/// The root fields this layer answers (or refuses by name): a request with one of them is never
/// forwarded, whatever else it says.
pub const IDENTITY_FIELDS: [&str; 8] = [
    "getPublicWorkspaceDataByDomain",
    "checkUserExists",
    "getLoginTokenFromCredentials",
    "getAuthTokensFromLoginToken",
    "signOut",
    "currentUserSessions",
    "renewToken",
    // the sign-in page sends it before anybody is signed in (WP-066 review, decision 1): answered, nothing kept
    "trackAnalytics",
];

/// The reason one of [`IDENTITY_FIELDS`] is refused by name, whoever asks.
pub fn not_served(field: &str) -> Option<&'static str> {
    match field {
        "renewToken" => Some(
            "renewToken is not served: the stock frontend never calls it, and the reference's behaviour \
             (a new session on every call, a refresh token that still works after sign-out) is not reproduced",
        ),
        _ => None,
    }
}

/// The configuration of native identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityConfig {
    /// Normalised (`scheme://host[:port]`, lower case, default port dropped); the first is the primary.
    pub public_origins: Vec<String>,
    pub limits: ThrottleLimits,
    pub policy: Policy,
    /// The upstream the bridge talks to, when one was configured.
    pub bridge_upstream: Option<String>,
}

/// `scheme://host[:port]` of an origin, lower case, the scheme's default port dropped; `None` for text that
/// is not an origin (a path, a query, credentials, `null`, a scheme that is not http or https).
pub fn normalise_origin(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() || text.len() > 256 || text.contains(char::is_whitespace) {
        return None;
    }
    let url = reqwest::Url::parse(text).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "" | "/")
    {
        return None;
    }
    let host = url.host_str()?;
    Some(match url.port() {
        Some(port) => format!("{}://{host}:{port}", url.scheme()),
        None => format!("{}://{host}", url.scheme()),
    })
}

impl IdentityConfig {
    /// `None` unless `ECK_CRM_NATIVE_IDENTITY=on`; with it on, `ECK_CRM_PUBLIC_ORIGINS` is required.
    pub fn from_lookup(
        mut lookup: impl FnMut(&str) -> Option<String>,
    ) -> anyhow::Result<Option<IdentityConfig>> {
        let non_empty =
            |v: Option<String>| v.map(|r| r.trim().to_owned()).filter(|r| !r.is_empty());
        match non_empty(lookup(ENV_NATIVE_IDENTITY)).as_deref() {
            None | Some("off") => return Ok(None),
            Some("on") => {}
            Some(other) => bail!("{ENV_NATIVE_IDENTITY}: must be `off` or `on`, not {other:?}"),
        }
        let Some(raw) = non_empty(lookup(ENV_PUBLIC_ORIGINS)) else {
            bail!(
                "{ENV_PUBLIC_ORIGINS}: required when {ENV_NATIVE_IDENTITY}=on - the workspace's public origins, \
                 comma-separated (for example http://127.0.0.1:3460). The request's own origin is never taken \
                 from the Host header"
            );
        };
        let mut public_origins = Vec::new();
        for part in raw.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            let origin = normalise_origin(part).with_context(|| {
                format!("{ENV_PUBLIC_ORIGINS}: {part:?} is not an origin (scheme://host[:port], http or https)")
            })?;
            if !public_origins.contains(&origin) {
                public_origins.push(origin);
            }
        }
        if public_origins.is_empty() {
            bail!("{ENV_PUBLIC_ORIGINS}: names no origin");
        }
        let number = |name: &str, default: u64, lookup: &mut dyn FnMut(&str) -> Option<String>| {
            match non_empty(lookup(name)) {
                None => Ok(default),
                Some(raw) => raw.parse::<u64>().ok().filter(|n| *n > 0).with_context(|| {
                    format!("{name}: must be a whole number above zero, not {raw:?}")
                }),
            }
        };
        let per_account = number(ENV_THROTTLE_ACCOUNT, 10, &mut lookup)?;
        let per_address = number(ENV_THROTTLE_ADDRESS, 50, &mut lookup)?;
        let window = number(ENV_THROTTLE_WINDOW, 900, &mut lookup)?;
        Ok(Some(IdentityConfig {
            public_origins,
            limits: ThrottleLimits {
                window_ms: i64::try_from(window.saturating_mul(1000)).unwrap_or(i64::MAX),
                max_per_account: u32::try_from(per_account).unwrap_or(u32::MAX),
                max_per_address: u32::try_from(per_address).unwrap_or(u32::MAX),
            },
            policy: Policy::OBSERVED,
            bridge_upstream: non_empty(lookup(ENV_UPSTREAM)),
        }))
    }
}

/// Which of the two GraphQL endpoints a request is for: the reference's refusal of "no credential"
/// differs between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    Graphql,
    Metadata,
    /// `/rest`: its refusals are worded by `rest.rs`.
    Rest,
}

/// What the gateway knows of one request when it asks who is calling.
pub struct RequestCtx<'a> {
    pub method: &'a str,
    pub headers: &'a HeaderMap,
    /// The TCP peer. Never an `X-Forwarded-For` value: nothing in front of this gateway is trusted to
    /// say who the client is.
    pub peer: Option<SocketAddr>,
    pub endpoint: Endpoint,
}

/// Who is calling, as far as native serving needs it.
#[derive(Debug, Clone)]
pub enum Authenticated {
    /// A signed-in member: the session (its membership names the member).
    Session {
        session: Box<StoredSession>,
        via: CredentialVia,
    },
    /// An API key of ours.
    ApiKey { key: StoredApiKey },
}

/// What the gate decided for a request to `/graphql` or `/metadata`.
pub enum Gate {
    /// Answered here (an identity operation, or a refusal): nothing else is read or sent.
    Reply(Reply),
    /// No credential was presented, and the operation needs one: the refusal.
    Nobody(Reply),
    /// There is a caller: the request goes on to native serving or to the proxy.
    Pass(Authenticated),
}

/// Where the clock comes from: the system's, or a test's.
pub type Clock = Arc<dyn Fn() -> Timestamp + Send + Sync>;

/// The system clock.
pub fn system_clock() -> Clock {
    Arc::new(|| {
        let since = std::time::SystemTime::now()
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .unwrap_or_default();
        Timestamp(i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
    })
}

/// Native identity.
pub struct Identity {
    store: Arc<dyn AuthStore>,
    config: IdentityConfig,
    schema: Schema,
    workspace: WorkspaceId,
    /// `getPublicWorkspaceDataByDomain` as the identity mark holds it.
    public: Map<String, Value>,
    hasher: Argon2Hasher,
    clock: Clock,
    bridge: Option<Bridge>,
    /// `trackAnalytics` before sign-in: how many were answered to each address (hashed) in the current window. In memory only: it
    /// is the throttle, not a record of who sent what.
    analytics: Mutex<HashMap<[u8; 32], (i64, u32)>>,
    /// Told the id of a session that was signed out (WP-064 stage 3, part G): the start-up layer closes its event streams.
    session_ended: std::sync::OnceLock<SessionEnded>,
    touches: Touches,
}

/// Which sessions had their last activity moved in the current interval. The requests of one page come due together: the
/// first moves it and waits for the disk, as on the reference; the others would each write the same row, one after another.
#[derive(Default)]
struct Touches(Mutex<HashMap<String, Timestamp>>);

impl Touches {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Timestamp>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn take(&self, session: &str, now: Timestamp, due_after_ms: i64) -> bool {
        let mut moved = self.lock();
        moved.retain(|_, at| now.since_ms(*at) < due_after_ms);
        if moved.contains_key(session) {
            return false;
        }
        moved.insert(session.to_owned(), now);
        true
    }

    fn give_back(&self, session: &str) {
        self.lock().remove(session);
    }
}

/// What is done when a session ends: given the session's id.
pub type SessionEnded = Arc<dyn Fn(&str) + Send + Sync>;

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Identity")
            .field("workspace", &self.workspace)
            .field("origins", &self.config.public_origins)
            .field("bridge", &self.bridge.is_some())
            .finish_non_exhaustive()
    }
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

fn accepts_graphql_response(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::ACCEPT)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .any(|v| v.contains("application/graphql-response+json"))
}

/// The value of the session cookie of a request: `__Host-twenty-session` first (a cookie of that prefix
/// cannot be set from a sibling domain), then `twenty-session`.
fn cookie_value(headers: &HeaderMap) -> Option<String> {
    let pairs: Vec<(&str, &str)> = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|line| line.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .collect();
    [HOST_SESSION_COOKIE, SESSION_COOKIE]
        .iter()
        .find_map(|wanted| pairs.iter().find(|(n, _)| n == wanted))
        .map(|(_, v)| (*v).to_owned())
}

/// The Bearer value of the `Authorization` header.
fn bearer_value(headers: &HeaderMap) -> Option<String> {
    let value = header_str(headers, "authorization")?;
    let (scheme, rest) = value.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| rest.trim().to_owned())
}

/// The names of the root fields of an operation, fragments entered, aliases and directives ignored: what a
/// request is *about*, whatever it is dressed in.
fn root_names(op: &Operation<'_>) -> Vec<String> {
    fn walk(
        set: &Sel,
        fragments: &HashMap<&str, &FragDef>,
        out: &mut Vec<String>,
        seen: &mut Vec<String>,
        depth: usize,
    ) {
        if depth > 16 {
            return;
        }
        for item in &set.items {
            match item {
                Selection::Field(f) => out.push(f.name.clone()),
                Selection::InlineFragment(f) => {
                    walk(&f.selection_set, fragments, out, seen, depth + 1)
                }
                Selection::FragmentSpread(s) => {
                    if seen.contains(&s.fragment_name) {
                        continue;
                    }
                    seen.push(s.fragment_name.clone());
                    if let Some(fragment) = fragments.get(s.fragment_name.as_str()) {
                        walk(&fragment.selection_set, fragments, out, seen, depth + 1);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(op.selection, &op.fragments, &mut out, &mut Vec::new(), 0);
    out
}

/// A request's body: a single JSON object with a `query`.
struct Parsed {
    query: String,
    operation_name: Option<String>,
    variables: Value,
}

fn parse_body(body: &[u8]) -> Option<Parsed> {
    let Ok(Value::Object(request)) = serde_json::from_slice::<Value>(body) else {
        return None;
    };
    Some(Parsed {
        query: request.get("query")?.as_str()?.to_owned(),
        operation_name: request
            .get("operationName")
            .and_then(Value::as_str)
            .map(str::to_owned),
        variables: request.get("variables").cloned().unwrap_or(Value::Null),
    })
}

impl Identity {
    /// Opens native identity on a store that holds the identity of `workspace`: refused (with what to do)
    /// when the store has no identity mark, when the mark is of another workspace, and - with a bridge -
    /// unless `listen` is a loopback address.
    pub async fn open(
        store: Arc<dyn AuthStore>,
        config: IdentityConfig,
        workspace: &str,
        listen: SocketAddr,
    ) -> anyhow::Result<Identity> {
        let mark = store
            .read_identity_mark()
            .await
            .context("reading the identity mark")?;
        let Some(mark) = mark else {
            bail!(
                "native identity: the store holds no identity. Run `crm-import --identity --from <the reference> \
                 --key-file <file> --to <store directory>` first"
            );
        };
        if mark.workspace.as_str() != workspace {
            bail!(
                "native identity: the store's identity is of workspace {}, the definitions are of {workspace}",
                mark.workspace.as_str()
            );
        }
        let bridge = match &config.bridge_upstream {
            Some(upstream) => Some(Bridge::new(listen, upstream)?),
            None => None,
        };
        Identity::from_parts(
            store,
            config,
            mark.workspace,
            mark.public_workspace,
            bridge,
            system_clock(),
        )
    }

    /// The pieces, assembled (tests give their own clock and bridge).
    pub fn from_parts(
        store: Arc<dyn AuthStore>,
        config: IdentityConfig,
        workspace: WorkspaceId,
        public: Map<String, Value>,
        bridge: Option<Bridge>,
        clock: Clock,
    ) -> anyhow::Result<Identity> {
        let schema = Schema::from_introspection(
            &serde_json::from_str::<Value>(crate::state::SCHEMA)
                .context("the schema snapshot is not JSON")?,
        )
        .map_err(|e| anyhow::anyhow!("{e}"))?;
        Ok(Identity {
            store,
            config,
            schema,
            workspace,
            public,
            hasher: Argon2Hasher::new(),
            clock,
            bridge,
            analytics: Mutex::new(HashMap::new()),
            session_ended: std::sync::OnceLock::new(),
            touches: Touches::default(),
        })
    }

    /// What to do when a session is signed out (set once; a second call changes nothing).
    pub fn on_session_end(&self, ended: SessionEnded) {
        let _ = self.session_ended.set(ended);
    }

    /// A session ended here (signed out): whoever asked to be told is told.
    pub(crate) fn session_ended(&self, session_id: &str) {
        if let Some(f) = self.session_ended.get() {
            f(session_id);
        }
    }

    /// How long until a session expires, from now (zero when it has).
    pub fn expires_in(&self, session: &StoredSession) -> std::time::Duration {
        let ms = session.expires_at.0.saturating_sub(self.now().0).max(0);
        std::time::Duration::from_millis(u64::try_from(ms).unwrap_or(0))
    }

    /// The first public origin: the address this gateway tells the frontend it has.
    pub fn primary_origin(&self) -> &str {
        self.config
            .public_origins
            .first()
            .map_or("", String::as_str)
    }

    /// Whether a session is still alive: not signed out, not expired (the check of an open stream at every tick and before
    /// every frame of a write). A store that cannot be read says **no** (WP-064 stage 3, part G): a session that may have
    /// ended gets nothing more; the client reconnects, and the gate asks again.
    pub async fn session_is_live(&self, session: &StoredSession) -> bool {
        let found = self
            .store
            .sessions_of_user(&session.user_id, &session.workspace_id)
            .await;
        // the time is taken after the lookup, not before it (WP-064 stage 4, part B): a session that expired while the store
        // was being read is not alive
        let now = self.now();
        match found {
            Ok(all) => all
                .iter()
                .any(|s| s.id == session.id && s.revoked_at.is_none() && now < s.expires_at),
            Err(e) => {
                warn!(error = %e, "the identity store failed while checking an event stream's session: the stream ends");
                false
            }
        }
    }

    /// The store of identity.
    pub fn store(&self) -> &Arc<dyn AuthStore> {
        &self.store
    }

    /// The workspace.
    pub fn workspace(&self) -> &WorkspaceId {
        &self.workspace
    }

    /// Whether the development-mode bridge is on.
    pub fn bridge(&self) -> Option<&Bridge> {
        self.bridge.as_ref()
    }

    fn now(&self) -> Timestamp {
        (self.clock)()
    }

    /// The configured public origin a request's `Origin` header is, if it is one.
    fn matching_origin(&self, origin_header: Option<&str>) -> Option<&String> {
        let normal = origin_header.and_then(normalise_origin)?;
        self.config.public_origins.iter().find(|o| **o == normal)
    }

    /// The request's own origin for `check_request`: the configured origin the `Origin` header names, or the
    /// primary one. Never derived from `Host`.
    fn request_origin(&self, origin_header: Option<&str>) -> String {
        self.matching_origin(origin_header)
            .or_else(|| self.config.public_origins.first())
            .cloned()
            .unwrap_or_default()
    }

    /// Whether a cookie set for this request is `Secure`: the public origin it is set for is https.
    fn secure_for(&self, origin_header: Option<&str>) -> bool {
        self.request_origin(origin_header).starts_with("https://")
    }

    /// The origin rule of the answers to this request.
    pub fn cors_for(&self, headers: &HeaderMap) -> Cors {
        let origin = header_str(headers, "origin");
        Cors {
            allowed_origin: self
                .matching_origin(origin)
                .and_then(|_| origin.map(str::to_owned)),
        }
    }

    /// The reply for a request with no credential: the reference's, by endpoint.
    fn no_credential(&self, endpoint: Endpoint, accepts: bool) -> Reply {
        match endpoint {
            Endpoint::Graphql => reply::authentication_required(),
            Endpoint::Metadata | Endpoint::Rest => reply::missing_token(accepts),
        }
    }

    fn refusal_reply(&self, refusal: RequestRefusal, ctx: &RequestCtx<'_>, accepts: bool) -> Reply {
        match refusal {
            RequestRefusal::NoCredential => self.no_credential(ctx.endpoint, accepts),
            RequestRefusal::CsrfOriginMismatch => reply::csrf(),
            RequestRefusal::SessionTokenAsBearer => {
                reply::guard("Session tokens are only accepted from the session cookie")
            }
            RequestRefusal::WrongCredentialKind | RequestRefusal::UnknownCredential => {
                reply::guard("Token invalid.")
            }
            RequestRefusal::InvalidSession => reply::guard("Session is invalid or has expired.")
                .with_cookies(reply::clearing_cookies(
                    self.secure_for(header_str(ctx.headers, "origin")),
                )),
            RequestRefusal::AccessTokenExpired => reply::guard("Token has expired."),
        }
    }

    /// Who is calling: `Ok(Some(..))` a caller, `Ok(None)` no credential was presented, `Err(reply)` one was
    /// and it is refused. The rules are `crm_auth::check_request`'s (document 12, section 4); an API key of
    /// ours is checked by `check_api_key`. A session that is due moves its `last_active_at`.
    pub async fn authenticate(&self, ctx: &RequestCtx<'_>) -> Result<Option<Authenticated>, Reply> {
        let now = self.now();
        let accepts = accepts_graphql_response(ctx.headers);
        let bearer = bearer_value(ctx.headers);
        if let Some(presented) = bearer.as_deref().filter(|b| !b.is_empty()) {
            if peek_kind(presented) == Some(SecretKind::ApiKey) {
                return self.authenticate_key(presented, now).await.map(Some);
            }
        }
        let origin = header_str(ctx.headers, "origin");
        let request_origin = self.request_origin(origin);
        let cookie = cookie_value(ctx.headers);
        let parts = RequestParts {
            method: ctx.method,
            origin_header: origin,
            request_origin: &request_origin,
            marker_header: header_str(ctx.headers, "x-twenty-session-cookie"),
            sec_fetch_mode: header_str(ctx.headers, "sec-fetch-mode"),
            cookie_value: cookie.as_deref(),
            bearer_value: bearer.as_deref(),
        };
        let presented = match presented_credential(&parts) {
            Ok(presented) => presented,
            Err(RequestRefusal::NoCredential) => return Ok(None),
            Err(refusal) => return Err(self.refusal_reply(refusal, ctx, accepts)),
        };
        let by = match presented.kind {
            SecretKind::AccessToken => SessionBy::Access,
            _ => SessionBy::Token,
        };
        let session = self
            .store
            .session_by(by, &presented.hash)
            .await
            .map_err(|e| {
                warn!(error = %e, "the identity store failed while checking a request");
                reply::store_error(accepts)
            })?;
        match decide_request(&presented, session.as_ref(), now, &self.config.policy) {
            Ok(caller) => {
                let due_after = self.config.policy.touch_due_after_ms();
                if let Some(touch) = caller.touch.as_ref().filter(|t| {
                    self.touches
                        .take(t.session_id.as_str(), t.last_active_at, due_after)
                }) {
                    if let Err(e) = self.store.touch_session(touch).await {
                        self.touches.give_back(touch.session_id.as_str());
                        warn!(error = %e, "a session's last activity could not be moved");
                    }
                }
                let session =
                    session.ok_or_else(|| reply::guard("Session is invalid or has expired."))?;
                Ok(Some(Authenticated::Session {
                    session: Box::new(session),
                    via: caller.via,
                }))
            }
            Err(refusal) => Err(self.refusal_reply(refusal, ctx, accepts)),
        }
    }

    async fn authenticate_key(
        &self,
        presented: &str,
        now: Timestamp,
    ) -> Result<Authenticated, Reply> {
        let accepts = false;
        let hash = SecretHash::from_presented(SecretKind::ApiKey, presented)
            .map_err(|_| reply::guard("Token invalid."))?;
        let key = self.store.api_key(&hash).await.map_err(|e| {
            warn!(error = %e, "the identity store failed while checking a key");
            reply::store_error(accepts)
        })?;
        match check_api_key(presented, key.as_ref(), now) {
            Ok(_) => key
                .map(|key| Authenticated::ApiKey { key })
                .ok_or_else(|| reply::guard("Token invalid.")),
            Err(ApiKeyRefusal::Revoked) => Err(reply::key_revoked()),
            Err(ApiKeyRefusal::Expired) => Err(reply::guard("Token has expired.")),
            Err(_) => Err(reply::guard("Token invalid.")),
        }
    }

    /// The gate of a `POST` to `/graphql` or `/metadata`: an identity operation is answered here; anything
    /// else needs a caller, and without one the request is refused as the reference refuses it.
    pub async fn gate(&self, ctx: &RequestCtx<'_>, body: &[u8]) -> Gate {
        let accepts = accepts_graphql_response(ctx.headers);
        if let Some(parsed) = parse_body(body) {
            if let Ok(doc) = crm_state::query::parse(&parsed.query) {
                if let Ok(op) =
                    crm_state::query::pick_operation(&doc, parsed.operation_name.as_deref())
                {
                    let names = root_names(&op);
                    if names.iter().any(|n| IDENTITY_FIELDS.contains(&n.as_str())) {
                        return Gate::Reply(
                            self.serve(ctx, &parsed, &doc, &op, &names, accepts).await,
                        );
                    }
                }
            }
        }
        match self.authenticate(ctx).await {
            Ok(Some(auth)) => Gate::Pass(auth),
            Ok(None) => Gate::Nobody(self.no_credential(ctx.endpoint, accepts)),
            Err(reply) => Gate::Reply(reply),
        }
    }

    /// A GET to `/graphql` or `/metadata`: a mutation is refused as the reference refuses it (it never runs);
    /// an identity operation is not served over GET (refused by name); anything else is for the proxy.
    pub fn gate_get(&self, uri_query: Option<&str>, headers: &HeaderMap) -> Option<Reply> {
        let _ = headers;
        let url = reqwest::Url::parse(&format!("http://gateway.invalid/?{}", uri_query?)).ok()?;
        let param = |name: &str| {
            url.query_pairs()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.into_owned())
        };
        let query = param("query")?;
        let operation = param("operationName");
        let doc = crm_state::query::parse(&query).ok()?;
        let op = crm_state::query::pick_operation(&doc, operation.as_deref()).ok()?;
        if op.kind == crm_state::query::OpKind::Mutation {
            return Some(reply::mutation_by_get());
        }
        if root_names(&op)
            .iter()
            .any(|n| IDENTITY_FIELDS.contains(&n.as_str()))
        {
            return Some(ops::refuse_by_name(
                "an identity operation is served over POST only",
            ));
        }
        None
    }

    /// Prepares a request that is about to be **forwarded** to the reference: our credentials are removed
    /// from it - always - and, when the caller is a signed-in member whose reference session the bridge
    /// holds, that session's cookie is put in their place (a session the bridge does not hold gets a cookie
    /// the reference does not know, and so its own "session invalid" answer).
    pub async fn forward_headers(
        &self,
        method: &str,
        headers: &mut HeaderMap,
        peer: Option<SocketAddr>,
    ) {
        let auth = {
            let ctx = RequestCtx {
                method,
                headers: &*headers,
                peer,
                endpoint: Endpoint::Graphql,
            };
            self.authenticate(&ctx).await.ok().flatten()
        };
        // ours never leave: the Authorization header, and our session cookie under both names
        headers.remove(header::AUTHORIZATION);
        let kept: Vec<String> = headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|line| line.split(';'))
            .map(str::trim)
            .filter(|pair| {
                pair.split_once('=')
                    .is_some_and(|(n, _)| n != SESSION_COOKIE && n != HOST_SESSION_COOKIE)
            })
            .map(str::to_owned)
            .collect();
        headers.remove(header::COOKIE);
        let mut cookies = kept;
        if let (Some(Authenticated::Session { session, .. }), Some(bridge)) = (auth, &self.bridge) {
            let value = bridge.cookie_for(session.id.as_str());
            let value = value
                .as_deref()
                .map_or(bridge::UNKNOWN_REFERENCE_SESSION, |v| v.as_str());
            cookies.push(format!("{SESSION_COOKIE}={value}"));
        }
        if !cookies.is_empty() {
            if let Ok(value) = HeaderValue::from_str(&cookies.join("; ")) {
                headers.insert(header::COOKIE, value);
            }
        }
    }

    /// Prepares the answer of a forwarded request for the client: the reference's own `Access-Control-*`
    /// headers are replaced by this gateway's rule, and a `Set-Cookie` that would hand the client the
    /// reference's session is removed (one that clears it is passed on).
    pub fn rewrite_response(&self, request_headers: &HeaderMap, response: &mut HeaderMap) {
        let kept: Vec<HeaderValue> = response
            .get_all(header::SET_COOKIE)
            .iter()
            .filter(|v| !v.to_str().is_ok_and(bridge::sets_reference_session))
            .cloned()
            .collect();
        response.remove(header::SET_COOKIE);
        for line in kept {
            response.append(HeaderName::from_static("set-cookie"), line);
        }
        reply::apply_cors(response, &self.cors_for(request_headers));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_request_of_a_page_moves_the_last_activity_and_the_next_interval_moves_it_again() {
        let touches = Touches::default();
        let (page, due) = (Timestamp(1_000_000), 300_000);
        assert!(touches.take("a", page, due));
        assert!(!touches.take("a", page.plus_ms(40), due));
        assert!(touches.take("b", page.plus_ms(40), due));
        assert!(!touches.take("a", page.plus_ms(due - 1), due));
        assert!(touches.take("a", page.plus_ms(due), due));
    }

    #[test]
    fn a_write_that_failed_is_left_to_the_next_request() {
        let touches = Touches::default();
        assert!(touches.take("a", Timestamp(0), 300_000));
        touches.give_back("a");
        assert!(touches.take("a", Timestamp(1), 300_000));
    }
}
