//! DEVELOPMENT MODE ONLY: who is calling, asked of the reference.
//!
//! The gateway has no sessions of its own yet (WP-045 confines sessions to the reference's own sign-in), so a native
//! write cannot know whose `createdBy` / `updatedBy` it writes. This module asks the reference, with the caller's own
//! credential, who that is: for an API key, the key's name (`apiKey(input: { id })` of `/metadata`, the id being the
//! token's `jti` claim); for a workspace member's session, the member's id and name (`currentUser` of `/metadata`).
//! The answer is kept for [`CACHE_FOR`] per credential, under a hash of the credential: the credential itself is never
//! stored, logged or put into an error message.
//!
//! Native writes need this module and therefore a reachable reference: `Native::enable_writes` refuses to start
//! without one. It goes away with the reference.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine;
use crm_exec::Caller;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// How long an answer is kept per credential.
pub const CACHE_FOR: Duration = Duration::from_secs(60);
/// The most credentials kept at once.
const CACHE_MAX: usize = 256;

/// Why a caller could not be resolved. The message never holds the credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallerError {
    NoCredential,
    NotAToken,
    UnknownKind(String),
    Reference(String),
}

impl std::error::Error for CallerError {}

impl std::fmt::Display for CallerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CallerError::NoCredential => f.write_str("the request carries no bearer credential"),
            CallerError::NotAToken => {
                f.write_str("the bearer credential is not a token this gateway can read")
            }
            CallerError::UnknownKind(kind) => write!(
                f,
                "the credential is of a kind ({kind}) this gateway does not resolve"
            ),
            CallerError::Reference(why) => {
                write!(f, "the reference could not say who is calling: {why}")
            }
        }
    }
}

pub struct CallerResolver {
    client: reqwest::Client,
    upstream: String,
    cache: Mutex<HashMap<CacheKey, (Instant, Caller)>>,
}

/// What the cache is keyed by: the SHA-256 of the credential. The cache decides who the caller is, so the key must
/// not be a short or non-cryptographic hash (two credentials sharing a key would share a caller); and the credential
/// itself is not kept.
type CacheKey = [u8; 32];

fn key_of(token: &str) -> CacheKey {
    Sha256::digest(token.as_bytes()).into()
}

/// The claims of a JWT, read without verifying it: the reference verifies the same token when it is asked.
pub(crate) fn claims_of(token: &str) -> Option<Value> {
    let payload = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload)
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

impl CallerResolver {
    pub fn new(client: reqwest::Client, upstream: &str) -> CallerResolver {
        CallerResolver {
            client,
            upstream: upstream.trim_end_matches('/').to_string(),
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// Whether the reference answers at all (start-up check).
    pub async fn reference_reachable(&self) -> bool {
        self.client
            .get(format!("{}/healthz", self.upstream))
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .is_ok()
    }

    /// The caller of a request, from its `Authorization` header (and the `Host` the reference expects).
    pub async fn resolve(
        &self,
        authorization: Option<&str>,
        host: Option<&str>,
    ) -> Result<Caller, CallerError> {
        let token = authorization
            .and_then(|value| {
                value
                    .strip_prefix("Bearer ")
                    .or_else(|| value.strip_prefix("bearer "))
            })
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or(CallerError::NoCredential)?;
        let key = key_of(token);
        if let Ok(cache) = self.cache.lock() {
            if let Some((at, caller)) = cache.get(&key) {
                if at.elapsed() < CACHE_FOR {
                    return Ok(caller.clone());
                }
            }
        }
        let claims = claims_of(token).ok_or(CallerError::NotAToken)?;
        let kind = claims
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let caller = match kind.as_str() {
            "API_KEY" => {
                let id = claims
                    .get("jti")
                    .and_then(Value::as_str)
                    .ok_or(CallerError::NotAToken)?;
                let answer = self
                    .ask(
                        token,
                        host,
                        json!({
                            "query": "query($i: UUID!) { apiKey(input: { id: $i }) { id name } }",
                            "variables": { "i": id }
                        }),
                    )
                    .await?;
                let name = answer
                    .pointer("/data/apiKey/name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        CallerError::Reference("the key's name was not answered".into())
                    })?;
                Caller::api_key(id, name)
            }
            "ACCESS" => {
                let answer = self
                    .ask(
                        token,
                        host,
                        json!({ "query": "{ currentUser { workspaceMember { id name { firstName lastName } } } }" }),
                    )
                    .await?;
                let member = answer
                    .pointer("/data/currentUser/workspaceMember")
                    .filter(|m| !m.is_null())
                    .ok_or_else(|| CallerError::Reference("the member was not answered".into()))?;
                let id = member.get("id").and_then(Value::as_str);
                let first = member.pointer("/name/firstName").and_then(Value::as_str);
                let last = member.pointer("/name/lastName").and_then(Value::as_str);
                match (id, first, last) {
                    (Some(id), Some(first), Some(last)) => Caller::member(id, first, last),
                    _ => {
                        return Err(CallerError::Reference(
                            "the member's name was not answered".into(),
                        ))
                    }
                }
            }
            other => return Err(CallerError::UnknownKind(other.to_string())),
        };
        if let Ok(mut cache) = self.cache.lock() {
            if cache.len() >= CACHE_MAX {
                cache.retain(|_, (at, _)| at.elapsed() < CACHE_FOR);
                if cache.len() >= CACHE_MAX {
                    cache.clear();
                }
            }
            cache.insert(key, (Instant::now(), caller.clone()));
        }
        Ok(caller)
    }

    async fn ask(
        &self,
        token: &str,
        host: Option<&str>,
        body: Value,
    ) -> Result<Value, CallerError> {
        let mut request = self
            .client
            .post(format!("{}/metadata", self.upstream))
            .bearer_auth(token)
            .json(&body)
            .timeout(Duration::from_secs(10));
        if let Some(host) = host {
            request = request.header(reqwest::header::HOST, host);
        }
        let response = request
            .send()
            .await
            .map_err(|e| CallerError::Reference(e.without_url().to_string()))?;
        let answer: Value = response
            .json()
            .await
            .map_err(|_| CallerError::Reference("the answer was not JSON".into()))?;
        if let Some(message) = answer.pointer("/errors/0/message").and_then(Value::as_str) {
            return Err(CallerError::Reference(message.to_string()));
        }
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claims_are_read_from_the_middle_part_and_a_credential_is_hashed_not_kept() {
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(br#"{"type":"API_KEY","jti":"11111111-2222-4333-8444-555555555555"}"#);
        let token = format!("header.{payload}.signature");
        let claims = claims_of(&token).unwrap();
        assert_eq!(claims["type"], "API_KEY");
        assert!(claims_of("not-a-token").is_none());
        assert_ne!(key_of(&token), key_of("another"));
        // the key is the SHA-256 of the credential (the digest of "abc" is the standard test vector), the same for the
        // same credential, and it does not hold the credential
        assert_eq!(
            key_of("abc")
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(key_of(&token), key_of(&token));
        assert!(!key_of(&token)
            .windows(8)
            .any(|window| token.as_bytes().windows(8).any(|part| part == window)));
    }

    #[tokio::test]
    async fn a_request_without_a_bearer_credential_has_no_caller() {
        let resolver = CallerResolver::new(reqwest::Client::new(), "http://127.0.0.1:1");
        assert_eq!(
            resolver.resolve(None, None).await.unwrap_err(),
            CallerError::NoCredential
        );
        assert_eq!(
            resolver.resolve(Some("Basic abc"), None).await.unwrap_err(),
            CallerError::NoCredential
        );
        assert_eq!(
            resolver.resolve(Some("Bearer x"), None).await.unwrap_err(),
            CallerError::NotAToken
        );
    }
}
