//! Router construction. Builds the whole gateway from a [`Config`] value, so
//! tests can serve it on their own listener without touching the environment.

use std::sync::Arc;

use axum::routing::{any, get};
use axum::Router;

use crate::clientconfig::ClientConfig;
use crate::config::Config;
use crate::files::Files;
use crate::native::Native;
use crate::proxy;
use crate::record::Recorder;
use crate::startup::Startup;

/// State shared by every handler.
#[derive(Clone)]
pub struct AppState {
    /// One pooled client for every request to the Node server.
    pub client: reqwest::Client,
    /// Base URL of the Node server, without a trailing slash.
    pub upstream: Arc<str>,
    /// The request recorder; `None` (the default) means recording is off and
    /// the handler takes its plain path.
    pub recorder: Option<Recorder>,
    /// Native serving of record requests (WP-036); `None` (the default)
    /// means the gateway is the plain proxy it was.
    pub native: Option<Arc<Native>>,
    /// What WP-066 adds (the caller's start-up, the frontend's files, no reference).
    pub extras: Extras,
}

/// The optional layers of WP-066: all off by default, and a gateway built without them is the gateway it was.
#[derive(Clone, Default)]
pub struct Extras {
    /// The caller's start-up operations and the live-update stream; needs native identity and native state.
    pub startup: Option<Arc<Startup>>,
    /// The frontend's directory (`ECK_CRM_FRONT_DIR`); with none the gateway serves no files.
    pub files: Option<Arc<Files>>,
    /// `GET /client-config`, answered without a caller; with none the request goes the way it went.
    pub client_config: Option<Arc<ClientConfig>>,
    /// No reference server is configured (`ECK_CRM_UPSTREAM` was not set): whatever would be forwarded is refused by
    /// name instead of sent to the default address, where some other service may be listening.
    pub no_upstream: bool,
}

/// Builds the HTTP client used to talk to the Node server: connection
/// pooling, a connect timeout and nothing else. No total timeout (an
/// event-stream response lasts for hours), no redirects, no proxy taken from
/// environment variables. The crate is built without reqwest's gzip, brotli
/// and deflate features, so bodies are never decompressed.
pub fn build_client(config: &Config) -> anyhow::Result<reqwest::Client> {
    let client = reqwest::Client::builder()
        .connect_timeout(config.connect_timeout)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .build()?;
    Ok(client)
}

/// Builds the gateway router. `GET /eck/healthz` is answered by the gateway;
/// every other request, any method and any path, is forwarded.
///
/// Serve it with `into_make_service_with_connect_info::<SocketAddr>()` so the
/// client's address can be appended to `X-Forwarded-For`.
pub fn router(config: &Config) -> anyhow::Result<Router> {
    router_with_recorder(config, None)
}

/// Like [`router`], with the request recorder switched on when one is given.
pub fn router_with_recorder(config: &Config, recorder: Option<Recorder>) -> anyhow::Result<Router> {
    router_with(config, recorder, None)
}

/// Like [`router_with_recorder`], with native serving switched on when a
/// [`Native`] is given: `POST /graphql` is then classified and the record
/// requests it can serve are answered from the store.
pub fn router_with(
    config: &Config,
    recorder: Option<Recorder>,
    native: Option<Arc<Native>>,
) -> anyhow::Result<Router> {
    router_full(config, recorder, native, Extras::default())
}

/// Like [`router_with`], with the layers of [`Extras`].
pub fn router_full(
    config: &Config,
    recorder: Option<Recorder>,
    native: Option<Arc<Native>>,
    extras: Extras,
) -> anyhow::Result<Router> {
    let state = AppState {
        client: build_client(config)?,
        upstream: Arc::from(config.upstream.as_str()),
        recorder,
        native,
        extras,
    };
    let mut router =
        Router::new().route("/eck/healthz", get(proxy::healthz).fallback(proxy::forward));
    if state.native.is_some() {
        router = router.route("/graphql", any(proxy::graphql));
    }
    if state
        .native
        .as_ref()
        .is_some_and(|n| n.state().is_some() || n.identity().is_some())
    {
        router = router.route("/metadata", any(proxy::metadata));
    }
    // with an upstream configured `/rest` still goes there: what is refused here by name the reference can answer
    if state.extras.no_upstream
        && state
            .native
            .as_ref()
            .is_some_and(|n| n.identity().is_some())
    {
        router = router
            .route("/rest", any(proxy::rest))
            .route("/rest/", any(proxy::rest))
            .route("/rest/{*path}", any(proxy::rest));
    }
    if state.extras.client_config.is_some() {
        router = router.route("/client-config", get(proxy::client_config));
    }
    Ok(router.fallback(proxy::fallback).with_state(state))
}
