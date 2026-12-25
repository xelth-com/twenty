//! Twenty's two GraphQL endpoints over HTTP: one request at a time, paced to
//! the key's rate limit, with the retries a flaky tunnel needs.

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::{json, Value};
use tokio::sync::Mutex;

/// Which of Twenty's GraphQL endpoints a request goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    /// `/metadata`: object and field definitions.
    Metadata,
    /// `/graphql`: the records.
    Graphql,
}

impl Endpoint {
    pub fn path(self) -> &'static str {
        match self {
            Endpoint::Metadata => "/metadata",
            Endpoint::Graphql => "/graphql",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("cannot reach the server: {0}")]
    Transport(String),
    #[error("the server answered HTTP {status}: {excerpt}")]
    Status { status: u16, excerpt: String },
    #[error("the answer is not JSON: {0}")]
    NotJson(String),
}

/// The one thing the importer needs of Twenty: send a GraphQL document, get
/// the JSON body back (`{"data": ..., "errors": ...}` as the server wrote it;
/// a GraphQL error is an answer, not an `Err`). A trait so that the importer
/// can be tested against a mock.
#[async_trait]
pub trait TwentyApi: Send + Sync {
    async fn post(
        &self,
        endpoint: Endpoint,
        query: &str,
        variables: Value,
    ) -> Result<Value, ApiError>;

    /// A query to `/metadata` in another locale than the import's own (`x-locale`). `None`: this API answers in one language only (the
    /// importer's mocks).
    async fn metadata_in(
        &self,
        _locale: &str,
        _query: &str,
        _variables: Value,
    ) -> Result<Option<Value>, ApiError> {
        Ok(None)
    }

    /// A `GET` of a REST route (`/rest/metadata/views?limit=60`: the path with its query string), the JSON body.
    /// `None`: this API has no REST routes (the importer's mocks): the caller then has no REST rows, which is not
    /// the same as a route that failed - that is an `Err`.
    async fn rest_get(&self, _path_and_query: &str) -> Result<Option<Value>, ApiError> {
        Ok(None)
    }
}

/// An API key. It is only ever put into a request header; it has no
/// `Display`, and its `Debug` prints nothing of it.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: impl Into<String>) -> Self {
        Secret(text.into())
    }

    /// The first line of a key file, trimmed.
    pub fn from_file(path: &std::path::Path) -> std::io::Result<Self> {
        let text = std::fs::read_to_string(path)?;
        Ok(Secret(text.lines().next().unwrap_or("").trim().to_string()))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

/// How hard to try again.
#[derive(Debug, Clone)]
pub struct RetryPolicy {
    /// Dropped connections and 502 / 503 / 504 answers: how many times, and
    /// how long to wait between them (the tunnel reconnects within seconds).
    pub connection_retries: u32,
    pub connection_delay: Duration,
    /// "Rate limit exceeded" answers.
    pub rate_retries: u32,
    pub rate_delay: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        RetryPolicy {
            connection_retries: 15,
            connection_delay: Duration::from_secs(4),
            rate_retries: 20,
            rate_delay: Duration::from_secs(10),
        }
    }
}

/// The HTTP client of one Twenty server.
pub struct HttpApi {
    client: reqwest::Client,
    base: String,
    key: Secret,
    rate: usize,
    window: Duration,
    retry: RetryPolicy,
    sent: Mutex<VecDeque<Instant>>,
    requests: AtomicU64,
    /// `x-locale` of the requests to `/metadata`, when set (the workspace state is imported in one).
    locale: Option<String>,
}

impl HttpApi {
    /// `rate` requests per `window` at most (the CLI says per minute).
    pub fn new(
        base: &str,
        key: Secret,
        rate: usize,
        window: Duration,
        retry: RetryPolicy,
    ) -> Result<Self, ApiError> {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(|e| ApiError::Transport(e.to_string()))?;
        Ok(HttpApi {
            client,
            base: base.trim_end_matches('/').to_string(),
            key,
            rate: rate.max(1),
            window,
            retry,
            sent: Mutex::new(VecDeque::new()),
            requests: AtomicU64::new(0),
            locale: None,
        })
    }

    /// Send `x-locale: <locale>` with every request to `/metadata`: the reference translates the
    /// labels and names of the workspace by it.
    pub fn with_locale(mut self, locale: &str) -> Self {
        self.locale = Some(locale.to_string());
        self
    }

    /// How many requests were sent, retries included.
    pub fn requests_sent(&self) -> u64 {
        self.requests.load(Ordering::Relaxed)
    }

    /// Waits until another request fits the window, and counts it.
    async fn throttle(&self) {
        loop {
            let wait = {
                let mut sent = self.sent.lock().await;
                let now = Instant::now();
                while sent
                    .front()
                    .is_some_and(|at| now.duration_since(*at) >= self.window)
                {
                    sent.pop_front();
                }
                if sent.len() < self.rate {
                    sent.push_back(now);
                    self.requests.fetch_add(1, Ordering::Relaxed);
                    return;
                }
                let oldest = *sent.front().expect("the window is full");
                self.window.saturating_sub(now.duration_since(oldest)) + Duration::from_millis(50)
            };
            tokio::time::sleep(wait).await;
        }
    }
}

fn excerpt(text: &str) -> String {
    let flat: String = text.chars().take(200).collect();
    flat.replace(['\n', '\r'], " ")
}

#[async_trait]
impl TwentyApi for HttpApi {
    async fn post(
        &self,
        endpoint: Endpoint,
        query: &str,
        variables: Value,
    ) -> Result<Value, ApiError> {
        let locale = self
            .locale
            .as_deref()
            .filter(|_| endpoint == Endpoint::Metadata);
        self.send(endpoint, query, variables, locale).await
    }

    async fn metadata_in(
        &self,
        locale: &str,
        query: &str,
        variables: Value,
    ) -> Result<Option<Value>, ApiError> {
        self.send(Endpoint::Metadata, query, variables, Some(locale))
            .await
            .map(Some)
    }

    async fn rest_get(&self, path_and_query: &str) -> Result<Option<Value>, ApiError> {
        let url = format!("{}{}", self.base, path_and_query);
        let (status, text) = self
            .exchange(|| self.client.get(&url).bearer_auth(&self.key.0))
            .await?;
        if status >= 400 {
            return Err(ApiError::Status {
                status,
                excerpt: excerpt(&text),
            });
        }
        serde_json::from_str::<Value>(&text)
            .map(Some)
            .map_err(|_| ApiError::NotJson(excerpt(&text)))
    }
}

impl HttpApi {
    async fn send(
        &self,
        endpoint: Endpoint,
        query: &str,
        variables: Value,
        locale: Option<&str>,
    ) -> Result<Value, ApiError> {
        let url = format!("{}{}", self.base, endpoint.path());
        let body = json!({ "query": query, "variables": variables });
        let (status, text) = self
            .exchange(|| {
                let mut request = self.client.post(&url).bearer_auth(&self.key.0).json(&body);
                if let Some(locale) = locale {
                    request = request.header("x-locale", locale);
                }
                request
            })
            .await?;
        match serde_json::from_str::<Value>(&text) {
            // GraphQL errors come as an answer with `errors`, whatever
            // the HTTP status (Twenty uses 200 and 400).
            Ok(value) if value.get("errors").is_some() || status < 400 => Ok(value),
            Ok(_) | Err(_) if status >= 400 => Err(ApiError::Status {
                status,
                excerpt: excerpt(&text),
            }),
            _ => Err(ApiError::NotJson(excerpt(&text))),
        }
    }

    /// One request with the key's pacing and the retries a flaky tunnel needs (a dropped connection, a 502 to 504,
    /// "rate limit exceeded"): the status and the text of the answer that is not one of those.
    async fn exchange(
        &self,
        make: impl Fn() -> reqwest::RequestBuilder,
    ) -> Result<(u16, String), ApiError> {
        let mut connection_tries = 0u32;
        let mut rate_tries = 0u32;
        loop {
            self.throttle().await;
            let sent = make().send().await;
            let (status, text) = match sent {
                Ok(response) => {
                    let status = response.status().as_u16();
                    match response.text().await {
                        Ok(text) => (status, text),
                        Err(e) => {
                            if connection_tries < self.retry.connection_retries {
                                connection_tries += 1;
                                tokio::time::sleep(self.retry.connection_delay).await;
                                continue;
                            }
                            return Err(ApiError::Transport(e.without_url().to_string()));
                        }
                    }
                }
                Err(e) => {
                    if connection_tries < self.retry.connection_retries {
                        connection_tries += 1;
                        tokio::time::sleep(self.retry.connection_delay).await;
                        continue;
                    }
                    return Err(ApiError::Transport(e.without_url().to_string()));
                }
            };
            if status == 429 || text.contains("Rate limit exceeded") {
                if rate_tries < self.retry.rate_retries {
                    rate_tries += 1;
                    tokio::time::sleep(self.retry.rate_delay).await;
                    continue;
                }
                return Err(ApiError::Status {
                    status,
                    excerpt: excerpt(&text),
                });
            }
            if matches!(status, 502..=504) {
                if connection_tries < self.retry.connection_retries {
                    connection_tries += 1;
                    tokio::time::sleep(self.retry.connection_delay).await;
                    continue;
                }
                return Err(ApiError::Status {
                    status,
                    excerpt: excerpt(&text),
                });
            }
            return Ok((status, text));
        }
    }
}

/// The errors of a GraphQL answer, if it has any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphqlErrors {
    pub messages: Vec<String>,
    pub codes: Vec<String>,
}

impl GraphqlErrors {
    pub fn of(body: &Value) -> Option<GraphqlErrors> {
        let errors = body.get("errors")?.as_array()?;
        if errors.is_empty() {
            return None;
        }
        Some(GraphqlErrors {
            messages: errors
                .iter()
                .map(|e| {
                    e.get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("(no message)")
                        .to_string()
                })
                .collect(),
            codes: errors
                .iter()
                .filter_map(|e| {
                    e.get("extensions")
                        .and_then(|x| x.get("code"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect(),
        })
    }

    /// True when the answer says the key may not read this: a permission
    /// code or a message that names permissions.
    pub fn is_permission_refusal(&self) -> bool {
        self.codes.iter().any(|c| {
            matches!(
                c.as_str(),
                "FORBIDDEN" | "UNAUTHENTICATED" | "PERMISSION_DENIED"
            )
        }) || self.messages.iter().any(|m| {
            let m = m.to_ascii_lowercase();
            m.contains("permission") || m.contains("forbidden") || m.contains("not allowed")
        })
    }

    pub fn text(&self) -> String {
        self.messages.join("; ")
    }
}
