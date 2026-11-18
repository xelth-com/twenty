//! Router construction. Builds the whole gateway from a [`Config`] value, so
//! tests can serve it on their own listener without touching the environment.

use std::sync::Arc;

use axum::routing::get;
use axum::Router;

use crate::config::Config;
use crate::proxy;

/// State shared by every handler.
#[derive(Clone)]
pub struct AppState {
    /// One pooled client for every request to the Node server.
    pub client: reqwest::Client,
    /// Base URL of the Node server, without a trailing slash.
    pub upstream: Arc<str>,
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
    let state = AppState {
        client: build_client(config)?,
        upstream: Arc::from(config.upstream.as_str()),
    };
    Ok(Router::new()
        .route("/eck/healthz", get(proxy::healthz).fallback(proxy::forward))
        .fallback(proxy::forward)
        .with_state(state))
}
