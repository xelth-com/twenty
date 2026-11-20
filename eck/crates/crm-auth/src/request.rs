//! The request check (decision 7): from (method, `Origin` header, the request's own origin, marker
//! header, cookie value or Bearer value, now) and the result of a lookup to "this caller" or one
//! named refusal. The rules are the ones `docs/upstream/12-sign-in-observed.md` records, each with
//! its case:
//!
//! 1. A Bearer wins and the cookie is then not read (case `09-bearer-and-cookie`). A Bearer is an
//!    access token; a session secret as a Bearer is refused by name (`18`); anything that is not a
//!    secret of ours, a token the reference issued included, is refused (`60`).
//! 2. The cookie is read only when the marker header is present (any value) or `Sec-Fetch-Mode` is
//!    `navigate` (`10`, `11`); otherwise there is no credential. A cookie value that does not start
//!    with the session prefix is no credential either (`20`).
//! 3. A cookie-authenticated request whose method is not `GET`, `HEAD` or `OPTIONS` needs an
//!    `Origin` header equal to the request's own origin, compared as origins and case-insensitively
//!    (`14`); a missing one, `null` and any other are refused (`12`, `13`, `15`); `GET` is not
//!    checked (`17`); a Bearer is not checked (`16`). This check comes before the session is looked
//!    up.
//! 4. A session that is unknown, revoked, expired or idle too long is one refusal (`21`, `43`); an
//!    access token past its own expiry while its session lives is another (`78`).
//!
//! The function is pure; the store's part is the `lookup` it is given.

use crate::error::RequestRefusal;
use crate::id::{MembershipId, SessionId, UserId, WorkspaceId};
use crate::model::StoredSession;
use crate::policy::Policy;
use crate::secret::{peek_kind, SecretHash, SecretKind};
use crate::time::Timestamp;

/// What the gateway extracted from one request. Strings are borrowed from the request; nothing is
/// trusted.
#[derive(Debug, Clone, Copy)]
pub struct RequestParts<'a> {
    /// The HTTP method.
    pub method: &'a str,
    /// The `Origin` header, if sent.
    pub origin_header: Option<&'a str>,
    /// The request's own origin (scheme, host, port) as the gateway knows it.
    pub request_origin: &'a str,
    /// The session-cookie marker header (`x-twenty-session-cookie`), if sent, with any value.
    pub marker_header: Option<&'a str>,
    /// `Sec-Fetch-Mode`, if sent.
    pub sec_fetch_mode: Option<&'a str>,
    /// The value of the session cookie, if one was sent (the cookie's name is the gateway's).
    pub cookie_value: Option<&'a str>,
    /// The Bearer value of the `Authorization` header (without `Bearer `), if sent.
    pub bearer_value: Option<&'a str>,
}

/// Where the credential came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialVia {
    /// The session cookie.
    Cookie,
    /// The `Authorization: Bearer` header.
    Bearer,
}

/// A credential that passed the rules that need no store: what to look up.
#[derive(Debug, Clone)]
pub struct Presented {
    /// Where it came from.
    pub via: CredentialVia,
    /// [`SecretKind::Session`] for the cookie, [`SecretKind::AccessToken`] for a Bearer.
    pub kind: SecretKind,
    /// The key to look the session up by (by `token_hash` for a session, by `access_hash` for an
    /// access token).
    pub hash: SecretHash,
}

/// The write a request may owe the store: move `last_active_at`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionTouch {
    /// The session.
    pub session_id: SessionId,
    /// The new `last_active_at` (now).
    pub last_active_at: Timestamp,
}

/// This caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    /// The session.
    pub session_id: SessionId,
    /// The user.
    pub user_id: UserId,
    /// The workspace.
    pub workspace_id: WorkspaceId,
    /// The user's membership in it.
    pub membership_id: MembershipId,
    /// How the user signed in.
    pub auth_provider: String,
    /// Whether the session is an impersonation.
    pub is_impersonating: bool,
    /// Cookie or Bearer.
    pub via: CredentialVia,
    /// Set when `last_active_at` is due to move (see [`Policy`]).
    pub touch: Option<SessionTouch>,
}

fn is_safe_method(method: &str) -> bool {
    ["GET", "HEAD", "OPTIONS"]
        .iter()
        .any(|m| method.eq_ignore_ascii_case(m))
}

/// A parsed origin: lower-case scheme and host, and the port with the scheme's default dropped.
fn parse_origin(text: &str) -> Option<(String, String, Option<u16>)> {
    if text.len() > 256 {
        return None;
    }
    let text = text.strip_suffix('/').unwrap_or(text);
    let (scheme, rest) = text.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    if rest.is_empty() || rest.contains(['/', '?', '#', '@', ' ']) {
        return None;
    }
    let (host, port) = if let Some(stripped) = rest.strip_prefix('[') {
        let (h, after) = stripped.split_once(']')?;
        let port = match after.strip_prefix(':') {
            Some(p) => Some(p.parse::<u16>().ok()?),
            None if after.is_empty() => None,
            None => return None,
        };
        (format!("[{}]", h.to_ascii_lowercase()), port)
    } else {
        match rest.rsplit_once(':') {
            Some((h, p)) => (h.to_ascii_lowercase(), Some(p.parse::<u16>().ok()?)),
            None => (rest.to_ascii_lowercase(), None),
        }
    };
    if host.is_empty() || host == "[]" {
        return None;
    }
    let port = port.filter(|p| *p != default_port);
    Some((scheme, host, port))
}

/// Two origins are the same: equal as scheme, host and port, case-insensitively, a default port
/// being the same as none. Text that is not an origin (`null`, a path, an empty string) is never
/// the same as anything.
pub(crate) fn origins_equal(a: &str, b: &str) -> bool {
    match (parse_origin(a), parse_origin(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// Rules 1 to 3: the credential, or the refusal that needs no store.
pub fn presented_credential(parts: &RequestParts<'_>) -> Result<Presented, RequestRefusal> {
    if let Some(bearer) = parts.bearer_value.filter(|b| !b.is_empty()) {
        return match peek_kind(bearer) {
            Some(SecretKind::AccessToken) => {
                SecretHash::from_presented(SecretKind::AccessToken, bearer)
                    .map(|hash| Presented {
                        via: CredentialVia::Bearer,
                        kind: SecretKind::AccessToken,
                        hash,
                    })
                    .map_err(|_| RequestRefusal::UnknownCredential)
            }
            Some(SecretKind::Session) => Err(RequestRefusal::SessionTokenAsBearer),
            Some(_) => Err(RequestRefusal::WrongCredentialKind),
            None => Err(RequestRefusal::UnknownCredential),
        };
    }
    let navigates = parts
        .sec_fetch_mode
        .is_some_and(|m| m.eq_ignore_ascii_case("navigate"));
    if parts.marker_header.is_none() && !navigates {
        return Err(RequestRefusal::NoCredential);
    }
    let Some(cookie) = parts
        .cookie_value
        .filter(|c| peek_kind(c) == Some(SecretKind::Session))
    else {
        return Err(RequestRefusal::NoCredential);
    };
    if !is_safe_method(parts.method) {
        let allowed = parts
            .origin_header
            .is_some_and(|o| !o.is_empty() && origins_equal(o, parts.request_origin));
        if !allowed {
            return Err(RequestRefusal::CsrfOriginMismatch);
        }
    }
    SecretHash::from_presented(SecretKind::Session, cookie)
        .map(|hash| Presented {
            via: CredentialVia::Cookie,
            kind: SecretKind::Session,
            hash,
        })
        .map_err(|_| RequestRefusal::InvalidSession)
}

/// Rule 4: the session found by the lookup (or `None`), against what was presented. The stored
/// hash is compared with the presented one in constant time, so a store that hands back the wrong
/// row authenticates nobody.
pub fn decide_request(
    presented: &Presented,
    session: Option<&StoredSession>,
    now: Timestamp,
    policy: &Policy,
) -> Result<Caller, RequestRefusal> {
    let s = session.ok_or(RequestRefusal::InvalidSession)?;
    let expected = match presented.kind {
        SecretKind::AccessToken => &s.access_hash,
        _ => &s.token_hash,
    };
    if !expected.matches(&presented.hash)
        || s.revoked_at.is_some()
        || now >= s.expires_at
        || now.since_ms(s.last_active_at) >= policy.session_idle_timeout_ms
    {
        return Err(RequestRefusal::InvalidSession);
    }
    if presented.kind == SecretKind::AccessToken && now >= s.access_expires_at {
        return Err(RequestRefusal::AccessTokenExpired);
    }
    let touch =
        (now.since_ms(s.last_active_at) >= policy.touch_due_after_ms()).then(|| SessionTouch {
            session_id: s.id.clone(),
            last_active_at: now,
        });
    Ok(Caller {
        session_id: s.id.clone(),
        user_id: s.user_id.clone(),
        workspace_id: s.workspace_id.clone(),
        membership_id: s.membership_id.clone(),
        auth_provider: s.auth_provider.clone(),
        is_impersonating: s.is_impersonating,
        via: presented.via,
        touch,
    })
}

/// The whole check: rules 1 to 3, then `lookup` (called at most once, with what to look up), then
/// rule 4. `lookup` is the store's part and returns the session whose `token_hash` (for
/// [`SecretKind::Session`]) or `access_hash` (for [`SecretKind::AccessToken`]) equals the hash.
pub fn check_request<F>(
    parts: &RequestParts<'_>,
    now: Timestamp,
    policy: &Policy,
    lookup: F,
) -> Result<Caller, RequestRefusal>
where
    F: FnOnce(&Presented) -> Option<StoredSession>,
{
    let presented = presented_credential(parts)?;
    let session = lookup(&presented);
    decide_request(&presented, session.as_ref(), now, policy)
}
