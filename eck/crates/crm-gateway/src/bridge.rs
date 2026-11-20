//! DEVELOPMENT MODE ONLY: the bridge from our sessions to the reference's.
//!
//! While some operations are still forwarded to the stock Node server (until WP-066 and after), a
//! forwarded request has to reach the reference **as the same person**. Our sessions mean nothing to it,
//! so when native identity is on and an upstream is configured:
//!
//! - at our `getLoginTokenFromCredentials`, once our own sign-in has succeeded, the gateway signs the same
//!   credentials in at the reference and keeps the reference's login token **in memory**, under the hash
//!   of ours;
//! - at our `getAuthTokensFromLoginToken`, once our exchange has succeeded, it does the reference's
//!   exchange with that token and keeps the reference's session cookie **in memory**, under our session's
//!   id;
//! - a forwarded request carries that cookie in place of ours; **our cookie, our tokens and our keys are
//!   never sent to the reference** (the gateway removes them from every forwarded request), and the
//!   reference's session cookie is never handed to the client (the gateway removes it from every answer);
//! - at our sign-out the reference's session is signed out too.
//!
//! Nothing here is written to disk, a log line, an error or a `Debug` output: the bridge holds the
//! cookie in a zeroed-on-drop buffer, and after a restart it is empty - a forwarded request then carries
//! a session the reference does not know and gets the reference's own "session invalid" answer, and the
//! user signs in again.
//!
//! The bridge refuses to be built unless the gateway listens on a loopback address: it exists to carry
//! a person's credentials to a server that is not ours, and does so only on a development machine. It
//! goes away with the reference.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::bail;
use serde_json::{json, Value};
use tracing::warn;
use zeroize::Zeroizing;

use crate::identity::reply::{HOST_SESSION_COOKIE, SESSION_COOKIE};

/// A reference session that does not exist (43 characters after the prefix, as a session token is): the
/// cookie of a forwarded request whose session the bridge does not hold. The reference answers it with
/// its own "Session is invalid or has expired." and clears the cookie, which signs the user out in the
/// browser (the answer's clearing cookies are passed on).
pub const UNKNOWN_REFERENCE_SESSION: &str = "sess_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

/// A login token of the reference waits this long for the exchange (ours lives 15 minutes).
const PENDING_FOR: Duration = Duration::from_secs(15 * 60);
/// The most entries of either map; reaching it empties the map (a development tool, not a cache).
const MAX_ENTRIES: usize = 1024;
const TIMEOUT: Duration = Duration::from_secs(10);

struct Pending {
    reference_login_token: Zeroizing<String>,
    origin: String,
    until: Instant,
}

/// The bridge. Built by [`Bridge::new`] only.
pub struct Bridge {
    client: reqwest::Client,
    upstream: String,
    /// Our login token's hash (hex) to the reference's login token.
    pending: Mutex<HashMap<String, Pending>>,
    /// Our session's id to the reference's session cookie value.
    sessions: Mutex<HashMap<String, Zeroizing<String>>>,
}

impl std::fmt::Debug for Bridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bridge")
            .field("upstream", &self.upstream)
            .finish_non_exhaustive()
    }
}

impl Bridge {
    /// Refused unless `listen` is a loopback address.
    pub fn new(listen: SocketAddr, upstream: &str) -> anyhow::Result<Bridge> {
        if !listen.ip().is_loopback() {
            bail!(
                "the development-mode bridge to the reference needs a loopback listen address (127.0.0.1 \
                 or ::1), not {listen}: it carries a person's credentials to a server that is not ours"
            );
        }
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .build()?;
        Ok(Bridge {
            client,
            upstream: upstream.trim_end_matches('/').to_owned(),
            pending: Mutex::new(HashMap::new()),
            sessions: Mutex::new(HashMap::new()),
        })
    }

    async fn ask(
        &self,
        host: Option<&str>,
        cookie: Option<&str>,
        origin: Option<&str>,
        body: Value,
    ) -> Option<reqwest::Response> {
        let mut request = self
            .client
            .post(format!("{}/metadata", self.upstream))
            .json(&body)
            .timeout(TIMEOUT)
            .header("x-twenty-session-cookie", "1");
        if let Some(host) = host {
            request = request.header(reqwest::header::HOST, host);
        }
        if let Some(origin) = origin {
            request = request.header(reqwest::header::ORIGIN, origin);
        }
        if let Some(cookie) = cookie {
            request = request.header(
                reqwest::header::COOKIE,
                format!("{SESSION_COOKIE}={cookie}"),
            );
        }
        match request.send().await {
            Ok(response) => Some(response),
            Err(e) => {
                warn!(error = %e.without_url(), "the reference did not answer the bridge");
                None
            }
        }
    }

    /// Our sign-in succeeded for these credentials: sign them in at the reference too. A failure (the
    /// reference does not know the password) is logged by name and leaves the bridge without an entry:
    /// forwarded requests of this session will be refused by the reference.
    pub async fn login(
        &self,
        our_login_hash: &str,
        email: &str,
        password: &str,
        origin: &str,
        host: Option<&str>,
    ) {
        let body = json!({
            "query": "mutation($e: String!, $p: String!, $o: String!) { getLoginTokenFromCredentials(email: $e, password: $p, origin: $o) { loginToken { token } } }",
            "variables": { "e": email, "p": password, "o": origin },
        });
        let Some(response) = self.ask(host, None, None, body).await else {
            return;
        };
        let Ok(answer) = response.json::<Value>().await else {
            warn!("the reference's sign-in answer was not JSON");
            return;
        };
        let token = answer
            .pointer("/data/getLoginTokenFromCredentials/loginToken/token")
            .and_then(Value::as_str);
        let Some(token) = token else {
            let code = answer
                .pointer("/errors/0/extensions/code")
                .and_then(Value::as_str)
                .unwrap_or("none");
            warn!(code, "the reference did not sign this user in: forwarded requests will not be authenticated");
            return;
        };
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        pending.retain(|_, p| p.until > Instant::now());
        if pending.len() >= MAX_ENTRIES {
            pending.clear();
        }
        pending.insert(
            our_login_hash.to_owned(),
            Pending {
                reference_login_token: Zeroizing::new(token.to_owned()),
                origin: origin.to_owned(),
                until: Instant::now() + PENDING_FOR,
            },
        );
    }

    /// Our exchange succeeded: do the reference's, with the login token kept for it, and keep the
    /// session cookie it sets.
    pub async fn exchange(&self, our_login_hash: &str, our_session_id: &str, host: Option<&str>) {
        let pending = self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(our_login_hash);
        let Some(pending) = pending.filter(|p| p.until > Instant::now()) else {
            return;
        };
        let body = json!({
            "query": "mutation($l: String!, $o: String!) { getAuthTokensFromLoginToken(loginToken: $l, origin: $o) { tokens { refreshToken { expiresAt } } } }",
            "variables": { "l": pending.reference_login_token.as_str(), "o": pending.origin },
        });
        let Some(response) = self.ask(host, None, None, body).await else {
            return;
        };
        let cookie = response
            .headers()
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .filter_map(|line| line.split(';').next())
            .filter_map(|pair| pair.split_once('='))
            .find(|(name, value)| *name == SESSION_COOKIE && !value.is_empty())
            .map(|(_, value)| Zeroizing::new(value.to_owned()));
        let Some(cookie) = cookie else {
            warn!("the reference's exchange set no session: forwarded requests will not be authenticated");
            return;
        };
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if sessions.len() >= MAX_ENTRIES {
            sessions.clear();
        }
        sessions.insert(our_session_id.to_owned(), cookie);
    }

    /// The reference's session cookie for one of our sessions, if the bridge holds one.
    pub fn cookie_for(&self, our_session_id: &str) -> Option<Zeroizing<String>> {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(our_session_id)
            .cloned()
    }

    /// Our session was signed out: sign the reference's out too and forget it.
    pub async fn sign_out(&self, our_session_id: &str, host: Option<&str>, origin: Option<&str>) {
        let cookie = self
            .sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(our_session_id);
        let Some(cookie) = cookie else {
            return;
        };
        let body = json!({ "query": "mutation { signOut }" });
        let _ = self.ask(host, Some(cookie.as_str()), origin, body).await;
    }

    /// How many sessions the bridge holds (for tests and the log).
    pub fn sessions(&self) -> usize {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }
}

/// Whether a `Set-Cookie` line of a forwarded answer **sets** the reference's session (a non-empty
/// value under either name): such a line is removed before the answer reaches the client.
pub fn sets_reference_session(line: &str) -> bool {
    let Some((name, value)) = line.split(';').next().and_then(|p| p.split_once('=')) else {
        return false;
    };
    let name = name.trim();
    (name == SESSION_COOKIE || name == HOST_SESSION_COOKIE) && !value.trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bridge_is_refused_on_an_address_that_is_not_loopback() {
        for ok in ["127.0.0.1:3460", "[::1]:3460"] {
            assert!(Bridge::new(ok.parse().unwrap(), "http://127.0.0.1:3411").is_ok());
        }
        for bad in ["0.0.0.0:3460", "192.168.1.5:3460", "[::]:3460"] {
            let err = Bridge::new(bad.parse().unwrap(), "http://127.0.0.1:3411").unwrap_err();
            assert!(err.to_string().contains("loopback"), "{bad}");
        }
    }

    #[test]
    fn a_line_that_sets_the_reference_session_is_told_from_one_that_clears_it() {
        assert!(sets_reference_session(
            "twenty-session=sess_x; Path=/; HttpOnly"
        ));
        assert!(sets_reference_session(
            "__Host-twenty-session=sess_x; Path=/"
        ));
        assert!(!sets_reference_session(
            "twenty-session=; Path=/; Expires=Thu, 01 Jan 1970 00:00:00 GMT"
        ));
        assert!(!sets_reference_session("theme=dark; Path=/"));
    }

    #[test]
    fn the_placeholder_is_shaped_like_a_session_and_is_no_secret() {
        assert_eq!(UNKNOWN_REFERENCE_SESSION.len(), 48);
        assert!(UNKNOWN_REFERENCE_SESSION.starts_with("sess_"));
    }
}
