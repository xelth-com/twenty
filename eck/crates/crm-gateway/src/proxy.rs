//! The forwarding handler and the gateway's own health endpoint.
//!
//! Bodies are streamed in both directions: the incoming request body is
//! handed to the upstream request as a stream, and the upstream response body
//! is handed to the client as a stream. Nothing is collected in memory, there
//! is no size limit and no total-duration timeout.

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use axum::body::{Body, HttpBody};
use axum::extract::{ConnectInfo, Request, State};
use axum::http::header::{self, HeaderMap, HeaderName, HeaderValue};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use tracing::debug;

use crm_state::navigation::Viewer;

use crate::app::AppState;
use crate::identity::reply::Reply;
use crate::identity::{Authenticated, Endpoint, Gate, Identity, RequestCtx};
use crate::locale;
use crate::native::{Native, Verdict, SERVED_HEADER};
use crate::startup::Handled;
use crate::state::{Current, StateVerdict};

/// Timeout of the gateway's own `GET /healthz` probe to the Node server.
const HEALTH_PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// Hop-by-hop headers, removed in both directions (in addition to any header
/// named in the message's own `Connection` header).
static HOP_BY_HOP: [HeaderName; 8] = [
    header::CONNECTION,
    HeaderName::from_static("keep-alive"),
    header::PROXY_AUTHENTICATE,
    header::PROXY_AUTHORIZATION,
    header::TE,
    header::TRAILER,
    header::TRANSFER_ENCODING,
    header::UPGRADE,
];

const X_FORWARDED_FOR: HeaderName = HeaderName::from_static("x-forwarded-for");
const X_FORWARDED_PROTO: HeaderName = HeaderName::from_static("x-forwarded-proto");
const X_FORWARDED_HOST: HeaderName = HeaderName::from_static("x-forwarded-host");

/// `GET /eck/healthz`: answered by the gateway, never forwarded.
pub async fn healthz(State(state): State<AppState>) -> Response {
    let url = format!("{}/healthz", state.upstream);
    let reachable = state
        .client
        .get(url)
        .timeout(HEALTH_PROBE_TIMEOUT)
        .send()
        .await
        .is_ok();
    let upstream = if reachable {
        "reachable"
    } else {
        "unreachable"
    };
    Json(json!({ "status": "ok", "upstream": upstream })).into_response()
}

/// Largest `POST /graphql` body read into memory to be classified.
const MAX_GRAPHQL_BODY: usize = 8 * 1024 * 1024;
/// How long a refusal waits for the body whose root fields it explains.
const EXPLAIN_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// `/graphql` with native serving on (WP-036): a POST is read, classified, and
/// either answered from the store, refused, or forwarded with its body
/// unchanged. Every other method goes straight to the proxy.
pub async fn graphql(State(state): State<AppState>, req: Request) -> Response {
    let Some(native) = state.native.clone() else {
        return forward(State(state), req).await;
    };
    let identity = native.identity().cloned();
    if req.method() != axum::http::Method::POST {
        // no mutation ever runs on a GET (WP-065 review, decision 1)
        if let Some(identity) = &identity {
            if let Some(reply) = identity.gate_get(req.uri().query(), req.headers()) {
                let cors = identity.cors_for(req.headers());
                return reply.into_response(&cors);
            }
        }
        return forward(State(state), req).await;
    }
    let peer = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| *addr);
    let (parts, body) = req.into_parts();
    let bytes = match axum::body::to_bytes(body, MAX_GRAPHQL_BODY).await {
        Ok(bytes) => bytes,
        Err(_) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
    };
    // native identity: no caller, no answer (and an identity operation is answered here)
    let mut authenticated = None;
    if let Some(identity) = &identity {
        match gate(&native, identity, &parts, peer, &bytes, Endpoint::Graphql).await {
            Gated::Respond(response) => return response,
            Gated::Pass(auth) => authenticated = Some(auth),
        }
    }
    let verdict = native
        .handle_request(&bytes, authenticated.as_ref(), &parts.headers)
        .await;
    let (body, answered) = match verdict {
        Verdict::Forward => {
            let req = Request::from_parts(parts, Body::from(bytes));
            return forward(State(state), req).await;
        }
        Verdict::Answer(body) => (body, true),
        Verdict::Refused(body) => (body, false),
    };
    let body = if locale::holds_friendly(&body) {
        let spoken = match &authenticated {
            Some(auth) => native.locale_of(auth, &parts.headers).await,
            None => locale::of_unauthenticated(&parts.headers),
        };
        match spoken {
            Ok(spoken) => locale::localise(body, spoken),
            Err(why) => {
                tracing::info!(%why, "a refusal is answered in English");
                body
            }
        }
    } else {
        body
    };
    let mut response = json_response(&body, answered);
    if let Some(identity) = &identity {
        crate::identity::reply::apply_cors(
            response.headers_mut(),
            &identity.cors_for(&parts.headers),
        );
    }
    response
}

/// `/rest` with native identity on and no reference configured (WP-081): the credential first, then `rest.rs`.
pub async fn rest(State(state): State<AppState>, req: Request) -> Response {
    let native = state.native.clone();
    let Some((native, identity)) = native.and_then(|n| n.identity().cloned().map(|i| (n, i)))
    else {
        return forward(State(state), req).await;
    };
    let cors = identity.cors_for(req.headers());
    let method = req.method().as_str();
    let path = req.uri().path();
    let mut response = if matches!(path, "/rest" | "/rest/") {
        // the sentence shows the request's target as it came, query included
        let target = req.uri().path_and_query().map_or(path, |p| p.as_str());
        crate::rest::root_not_found(method, target)
    } else {
        let ctx = RequestCtx {
            method,
            headers: req.headers(),
            peer: None,
            endpoint: Endpoint::Rest,
        };
        match identity.authenticate(&ctx).await {
            Err(reply) => crate::rest::credential_refused(reply),
            Ok(None) => crate::rest::no_credential(),
            Ok(Some(caller)) => {
                let request = crate::rest::RestRequest {
                    method,
                    path,
                    query: req.uri().query(),
                };
                crate::rest::answer(&native, &caller, &request).await
            }
        }
    };
    crate::identity::reply::apply_cors(response.headers_mut(), &cors);
    response
}

/// What the gate of native identity decided, with a reply already turned into the HTTP response.
enum Gated {
    Respond(Response),
    Pass(Authenticated),
}

/// A reply of the gate in the language of who sent the request. A sign-in can be refused while a session is live: the reference then speaks
/// the member's own language, as in every answer to a session.
async fn in_callers_language(
    native: &Native,
    identity: &Identity,
    ctx: &RequestCtx<'_>,
    reply: Reply,
) -> Reply {
    if !reply.has_friendly() {
        return reply;
    }
    let spoken = match identity.authenticate(ctx).await {
        Ok(Some(auth)) => native.locale_of(&auth, ctx.headers).await,
        Ok(None) | Err(_) => Ok(locale::of_header(ctx.headers)),
    };
    match spoken {
        Ok(spoken) => reply.in_locale(spoken),
        Err(why) => {
            tracing::info!(%why, "a refusal is answered in English");
            reply
        }
    }
}

/// Runs the gate of native identity on a POST.
async fn gate(
    native: &Native,
    identity: &Identity,
    parts: &axum::http::request::Parts,
    peer: Option<SocketAddr>,
    body: &[u8],
    endpoint: Endpoint,
) -> Gated {
    let ctx = RequestCtx {
        method: parts.method.as_str(),
        headers: &parts.headers,
        peer,
        endpoint,
    };
    let reply = match identity.gate(&ctx, body).await {
        Gate::Pass(auth) => return Gated::Pass(auth),
        Gate::Reply(reply) => reply,
        Gate::Nobody(reply) if endpoint == Endpoint::Metadata && native.serves_state() => {
            native.state().to_nobody(body, reply)
        }
        Gate::Nobody(reply) => reply,
    };
    let cors = identity.cors_for(&parts.headers);
    let reply = in_callers_language(native, identity, &ctx, reply).await;
    Gated::Respond(reply.into_response(&cors))
}

/// `GET /client-config`: this server's client configuration, for anyone (the sign-in page asks before there is a caller).
pub async fn client_config(State(state): State<AppState>) -> Response {
    let Some(config) = state.extras.client_config.as_ref() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut response = Response::new(Body::from(config.json().to_string()));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// Everything no route names: the frontend's files and its page when a directory is set (for a path that is not an
/// API path), otherwise the proxy.
pub async fn fallback(State(state): State<AppState>, req: Request) -> Response {
    if let Some(files) = state.extras.files.clone() {
        if !crate::files::Files::is_server_path(req.uri().path()) {
            return files
                .serve(req.method(), req.uri().path(), req.headers())
                .await;
        }
    }
    forward(State(state), req).await
}

/// `/metadata` with native state serving on (WP-062): a POST of a JSON document is read and either answered
/// from the stored state, refused, or forwarded with its body unchanged - and a mutation that is forwarded
/// marks the stored state stale first. Any other body (a file upload) is forwarded as a stream after the
/// state has been marked stale; every other method goes straight to the proxy.
pub async fn metadata(State(state): State<AppState>, req: Request) -> Response {
    let identity = state.native.as_ref().and_then(|n| n.identity()).cloned();
    let serving = state
        .native
        .as_ref()
        .filter(|n| n.serves_state())
        .map(|n| n.state().clone());
    if req.method() != axum::http::Method::POST {
        // no mutation ever runs on a GET (WP-065 review, decision 1)
        if let Some(identity) = &identity {
            if let Some(reply) = identity.gate_get(req.uri().query(), req.headers()) {
                let cors = identity.cors_for(req.headers());
                return reply.into_response(&cors);
            }
        }
        return forward(State(state), req).await;
    }
    if let (Some(native), Some(identity)) = (state.native.clone(), &identity) {
        // native identity: an identity operation is answered here, anything else needs a caller
        let peer = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(addr)| *addr);
        let is_json = req
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.to_ascii_lowercase().contains("json"));
        let (parts, body) = req.into_parts();
        let bytes = match axum::body::to_bytes(body, MAX_GRAPHQL_BODY).await {
            Ok(bytes) => bytes,
            Err(_) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
        };
        let caller;
        if !is_json {
            // a body that is not JSON (a file upload) cannot be an identity operation; it needs a caller
            let ctx = RequestCtx {
                method: parts.method.as_str(),
                headers: &parts.headers,
                peer,
                endpoint: Endpoint::Metadata,
            };
            match identity.gate(&ctx, &[]).await {
                Gate::Reply(reply) | Gate::Nobody(reply) => {
                    return in_callers_language(&native, identity, &ctx, reply)
                        .await
                        .into_response(&identity.cors_for(&parts.headers));
                }
                Gate::Pass(auth) => caller = auth,
            }
        } else {
            match gate(&native, identity, &parts, peer, &bytes, Endpoint::Metadata).await {
                Gated::Respond(response) => return response,
                Gated::Pass(auth) => caller = auth,
            }
        }
        let req = Request::from_parts(parts, Body::from(bytes));
        return metadata_authenticated(state, serving, req, Some(caller)).await;
    }
    metadata_authenticated(state, serving, req, None).await
}

/// The rest of `/metadata` once there is a caller (or identity is off): the stored state answers what it
/// can, anything else goes to the proxy.
async fn metadata_authenticated(
    state: AppState,
    serving: Option<std::sync::Arc<crate::state::StateServing>>,
    req: Request,
    caller: Option<Authenticated>,
) -> Response {
    let identity = state.native.as_ref().and_then(|n| n.identity()).cloned();
    let Some(serving) = serving else {
        return forward(State(state), req).await;
    };
    // with no reference configured nothing is marked stale: what would be forwarded is refused by name before any write
    let upstream = if state.extras.no_upstream {
        crate::state::Upstream::None
    } else {
        crate::state::Upstream::Configured
    };
    let is_json = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().contains("json"));
    if !is_json {
        return match serving.note_unreadable("not JSON", upstream).await {
            StateVerdict::Refused(body) => json_response(&body, false),
            _ => forward(State(state), req).await,
        };
    }
    let (parts, body) = req.into_parts();
    let bytes = match axum::body::to_bytes(body, MAX_GRAPHQL_BODY).await {
        Ok(bytes) => bytes,
        Err(_) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
    };
    let spoken = match (state.native.as_ref(), caller.as_ref()) {
        (Some(native), Some(auth)) => native.locale_of(auth, &parts.headers).await,
        _ => locale::of_unauthenticated(&parts.headers),
    };
    // the caller's start-up (WP-066): decided before the stored state's reader, and never forwarded
    if let (Some(startup), Some(native), Some(caller)) = (
        state.extras.startup.as_ref(),
        state.native.as_ref(),
        caller.as_ref(),
    ) {
        let handled = startup.handle(native, caller, &spoken, &bytes).await;
        let mut response = match handled {
            Handled::NotMine => None,
            Handled::Reply { body, native: true } => Some(json_response(&body, true)),
            Handled::Reply { body, .. } => {
                let spoken = spoken.as_deref().unwrap_or(locale::SOURCE);
                Some(json_response(&locale::localise(body, spoken), false))
            }
            Handled::Stream(response) => Some(response),
        };
        if let Some(response) = response.as_mut() {
            if let Some(identity) = &identity {
                crate::identity::reply::apply_cors(
                    response.headers_mut(),
                    &identity.cors_for(&parts.headers),
                );
            }
        }
        if let Some(response) = response {
            return response;
        }
    }
    // who asks: for the writes of the state, and for the reads of the navigation menu
    let native_caller = match (state.native.as_ref(), caller.as_ref()) {
        (Some(native), Some(auth)) => Some(NativeCaller { native, auth }),
        _ => None,
    };
    let mut response = match serving
        .route(
            &bytes,
            &spoken,
            native_caller
                .as_ref()
                .map(|c| c as &dyn crate::state::Callers),
            upstream,
        )
        .await
    {
        StateVerdict::Forward => {
            let req = Request::from_parts(parts, Body::from(bytes));
            return forward(State(state), req).await;
        }
        StateVerdict::Answer(body) => json_response(&body, true),
        StateVerdict::Refused(body) => json_response(&body, false),
        StateVerdict::Reply { status, body } => {
            let mut response = json_response(&body, true);
            if let Ok(code) = StatusCode::from_u16(status) {
                *response.status_mut() = code;
            }
            response
        }
    };
    if let Some(identity) = &identity {
        crate::identity::reply::apply_cors(
            response.headers_mut(),
            &identity.cors_for(&parts.headers),
        );
    }
    response
}

/// The caller of a `/metadata` request (WP-064): the permissions are computed from the stored state the answer
/// is made from, as for the records.
struct NativeCaller<'a> {
    native: &'a crate::native::Native,
    auth: &'a Authenticated,
}

#[async_trait::async_trait]
impl crate::state::Callers for NativeCaller<'_> {
    async fn view_caller(&self, current: &Current) -> Result<crate::state::ViewCaller, String> {
        self.native.view_caller(current, self.auth).await
    }

    fn writes(&self) -> bool {
        self.native.writes_enabled()
    }

    async fn actor(&self, current: &Current) -> Result<serde_json::Value, String> {
        self.native.actor(current, self.auth).await
    }

    async fn viewer(&self, _current: &Current) -> Result<Viewer, String> {
        Ok(match self.auth {
            Authenticated::ApiKey { .. } => Viewer::Key,
            Authenticated::Session { session, .. } => {
                Viewer::User(session.membership_id.as_str().to_owned())
            }
        })
    }

    async fn flags_held(&self, current: &Current) -> Result<BTreeSet<String>, String> {
        self.native.flags_of_caller(current, self.auth).await
    }

    async fn records(
        &self,
        current: &Current,
        body: &serde_json::Value,
        as_caller: bool,
    ) -> Result<serde_json::Value, String> {
        let bytes = body.to_string().into_bytes();
        let caller = as_caller.then_some(self.auth);
        let verdict = self.native.handle_by(current, &bytes, caller).await;
        match verdict {
            Verdict::Answer(body) => Ok(body),
            Verdict::Refused(body) => Err(crate::native::reason_of(&body)
                .unwrap_or("a read of records was refused")
                .to_owned()),
            Verdict::Forward => Err(
                "the records that navigation menu items point at are not served natively".into(),
            ),
        }
    }
}

fn json_response(body: &serde_json::Value, native: bool) -> Response {
    let mut response = Response::new(Body::from(body.to_string()));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    if native {
        response.headers_mut().insert(
            HeaderName::from_static(SERVED_HEADER),
            HeaderValue::from_static("native"),
        );
    }
    response
}

/// The refusal of a request that would be forwarded when no reference server is configured. Of a GraphQL request it also says what
/// is decided about its root fields (`surface`).
async fn no_upstream(
    method: &axum::http::Method,
    path: &str,
    spoken: &str,
    body: Body,
) -> Response {
    let general = "no reference server is configured to forward it to";
    let graphql = crate::surface::ENDPOINTS.contains(&path);
    let mut why = general.to_owned();
    if graphql {
        // a body that was announced and does not come delays the refusal no longer than this
        let read = axum::body::to_bytes(body, MAX_GRAPHQL_BODY);
        if let Ok(Ok(bytes)) = tokio::time::timeout(EXPLAIN_WAIT, read).await {
            why.push_str(&crate::surface::Decisions::embedded().explain_body(path, &bytes));
        }
    }
    let body = locale::localise(crate::native::refusal(&why), spoken).to_string();
    tracing::info!(%method, path = %path.chars().take(120).collect::<String>(), "refused, ECK_CRM_UPSTREAM is not set: {why}");
    let mut response = Response::new(Body::from(body));
    *response.status_mut() = if graphql {
        StatusCode::OK
    } else {
        StatusCode::NOT_FOUND
    };
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    response
}

/// Forwards one request to the Node server and streams its response back.
pub async fn forward(State(state): State<AppState>, req: Request) -> Response {
    let started = Instant::now();
    let (parts, body) = req.into_parts();
    let method = parts.method;
    let path = parts.uri.path().to_owned();

    // No reference is configured: nothing is forwarded, and the refusal says so by name.
    if state.extras.no_upstream {
        // the sentence is ours: the locale the page asks in is near enough
        let spoken = locale::of_header(&parts.headers);
        return no_upstream(&method, &path, spoken, body).await;
    }

    // Native identity: the two GraphQL endpoints have one door each (`graphql`, `metadata`). Another spelling
    // of either - a trailing slash, other letters - would reach the reference without that door, so it is
    // not forwarded at all.
    if state
        .native
        .as_ref()
        .is_some_and(|n| n.identity().is_some())
    {
        let normal = path.trim_matches('/').to_ascii_lowercase();
        if (normal == "graphql" || normal == "metadata")
            && path != "/graphql"
            && path != "/metadata"
        {
            return (
                StatusCode::NOT_FOUND,
                [(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/json"),
                )],
                r#"{"error":"not_found"}"#,
            )
                .into_response();
        }
    }

    // Recording (WP-005): with no recorder nothing below is added to the
    // request. The session copies only allow-listed headers, and it is taken
    // before the request headers are consumed.
    let session = state.recorder.as_ref().and_then(|recorder| {
        recorder.begin(
            method.as_str(),
            &path,
            parts.uri.query().unwrap_or(""),
            &parts.headers,
            !body.is_end_stream(),
        )
    });

    // Rule 1: the upstream base plus the path and query exactly as received.
    let path_and_query = parts
        .uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/");
    let url = match reqwest::Url::parse(&format!("{}{}", state.upstream, path_and_query)) {
        Ok(url) => url,
        Err(_) => {
            debug!(%method, %path, status = 400u16, "request target cannot be forwarded");
            return StatusCode::BAD_REQUEST.into_response();
        }
    };

    // Rule 3: request headers.
    let client_addr = parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ConnectInfo(addr)| *addr);
    let mut headers = parts.headers;
    // Native identity (development mode bridge): our credentials never leave, the reference's session
    // cookie for this caller is put in their place, and the client's own headers are kept to shape the answer.
    let identity = state.native.as_ref().and_then(|n| n.identity()).cloned();
    let request_headers = identity.as_ref().map(|_| headers.clone());
    if let Some(identity) = &identity {
        identity
            .forward_headers(method.as_str(), &mut headers, client_addr)
            .await;
    }
    remove_hop_by_hop(&mut headers);
    add_forwarded_headers(&mut headers, client_addr, parts.uri.authority());

    // Rule 2: the body is streamed, not collected. A request that has no body
    // at all is sent without one, so no `Transfer-Encoding: chunked` appears
    // on a request that did not have a body.
    let upstream_body = if body.is_end_stream() {
        None
    } else {
        let stream = body.into_data_stream();
        Some(match &session {
            Some(session) => reqwest::Body::wrap_stream(session.tee_request(stream)),
            None => reqwest::Body::wrap_stream(stream),
        })
    };

    let mut upstream_req = reqwest::Request::new(method.clone(), url);
    *upstream_req.headers_mut() = headers;
    *upstream_req.body_mut() = upstream_body;

    let upstream_resp = match state.client.execute(upstream_req).await {
        Ok(resp) => resp,
        Err(err) => {
            let err = err.without_url();
            debug!(
                %method,
                %path,
                status = 502u16,
                ttfb_ms = started.elapsed().as_millis() as u64,
                error = %err,
                "upstream unreachable"
            );
            return upstream_unreachable();
        }
    };

    // Rule 4: status and headers unchanged apart from hop-by-hop removal.
    // `HeaderMap` keeps every value of a repeated header, in order.
    let status = upstream_resp.status();
    let mut resp_headers = upstream_resp.headers().clone();
    remove_hop_by_hop(&mut resp_headers);
    if let (Some(identity), Some(request_headers)) = (&identity, &request_headers) {
        identity.rewrite_response(request_headers, &mut resp_headers);
    }

    debug!(
        %method,
        %path,
        status = status.as_u16(),
        ttfb_ms = started.elapsed().as_millis() as u64,
        "forwarded"
    );

    // Rules 2 and 6: the response body is streamed. When the client goes
    // away, this body is dropped and with it the upstream response, which
    // closes that upstream connection. An upstream error mid-body ends the
    // client's response.
    let body = match session {
        Some(session) if session.wants_response(&resp_headers) => Body::from_stream(
            session.tee_response(status.as_u16(), &resp_headers, upstream_resp.bytes_stream()),
        ),
        _ => Body::from_stream(upstream_resp.bytes_stream()),
    };
    let mut response = Response::new(body);
    *response.status_mut() = status;
    *response.headers_mut() = resp_headers;
    response
}

/// Rule 7: the Node server could not be reached.
fn upstream_unreachable() -> Response {
    (
        StatusCode::BAD_GATEWAY,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        )],
        r#"{"error":"upstream_unreachable"}"#,
    )
        .into_response()
}

/// Removes the hop-by-hop headers, including every header named in the
/// `Connection` header(s).
pub fn remove_hop_by_hop(headers: &mut HeaderMap) {
    let named: Vec<HeaderName> = headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .filter_map(|token| HeaderName::from_bytes(token.trim().as_bytes()).ok())
        .collect();
    for name in named.iter().chain(HOP_BY_HOP.iter()) {
        headers.remove(name);
    }
}

/// Appends the client's address to `X-Forwarded-For` (creating it if
/// absent) and sets `X-Forwarded-Proto` / `X-Forwarded-Host` only if the
/// client did not send them.
fn add_forwarded_headers(
    headers: &mut HeaderMap,
    client_addr: Option<SocketAddr>,
    authority: Option<&axum::http::uri::Authority>,
) {
    if let Some(addr) = client_addr {
        let ip = addr.ip().to_string();
        let existing: Vec<&str> = headers
            .get_all(&X_FORWARDED_FOR)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .collect();
        let combined = if existing.is_empty() {
            ip
        } else {
            format!("{}, {}", existing.join(", "), ip)
        };
        if let Ok(value) = HeaderValue::from_str(&combined) {
            headers.insert(X_FORWARDED_FOR, value);
        }
    }

    if !headers.contains_key(&X_FORWARDED_PROTO) {
        headers.insert(X_FORWARDED_PROTO, HeaderValue::from_static("http"));
    }

    if !headers.contains_key(&X_FORWARDED_HOST) {
        let host = headers.get(header::HOST).cloned().or_else(|| {
            authority.and_then(|authority| HeaderValue::from_str(authority.as_str()).ok())
        });
        if let Some(host) = host {
            headers.insert(X_FORWARDED_HOST, host);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hop_by_hop_includes_headers_named_in_connection() {
        let mut headers = HeaderMap::new();
        headers.append(header::CONNECTION, HeaderValue::from_static("x-foo, X-Bar"));
        headers.append(header::CONNECTION, HeaderValue::from_static("x-baz"));
        headers.append("x-foo", HeaderValue::from_static("1"));
        headers.append("x-bar", HeaderValue::from_static("2"));
        headers.append("x-baz", HeaderValue::from_static("3"));
        headers.append("keep-alive", HeaderValue::from_static("timeout=5"));
        headers.append(
            header::TRANSFER_ENCODING,
            HeaderValue::from_static("chunked"),
        );
        headers.append("x-keep", HeaderValue::from_static("4"));
        remove_hop_by_hop(&mut headers);
        let names: Vec<&str> = headers.keys().map(HeaderName::as_str).collect();
        assert_eq!(names, ["x-keep"]);
    }

    #[test]
    fn forwarded_headers_append_and_respect_client_values() {
        let addr: SocketAddr = "10.0.0.9:5555".parse().unwrap();

        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("acme.crm.test"));
        add_forwarded_headers(&mut headers, Some(addr), None);
        assert_eq!(headers[&X_FORWARDED_FOR], "10.0.0.9");
        assert_eq!(headers[&X_FORWARDED_PROTO], "http");
        assert_eq!(headers[&X_FORWARDED_HOST], "acme.crm.test");

        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("acme.crm.test"));
        headers.append(&X_FORWARDED_FOR, HeaderValue::from_static("1.1.1.1"));
        headers.append(&X_FORWARDED_FOR, HeaderValue::from_static("2.2.2.2"));
        headers.insert(&X_FORWARDED_PROTO, HeaderValue::from_static("https"));
        headers.insert(&X_FORWARDED_HOST, HeaderValue::from_static("public.test"));
        add_forwarded_headers(&mut headers, Some(addr), None);
        assert_eq!(headers[&X_FORWARDED_FOR], "1.1.1.1, 2.2.2.2, 10.0.0.9");
        assert_eq!(headers.get_all(&X_FORWARDED_FOR).iter().count(), 1);
        assert_eq!(headers[&X_FORWARDED_PROTO], "https");
        assert_eq!(headers[&X_FORWARDED_HOST], "public.test");
    }
}
