//! What the gateway answers where the reference answers - the bodies, status codes, headers and cookies of
//! `docs/upstream/12-sign-in-observed.md`, each tied to its recorded case - and the one place that
//! decides which origins may be told they may send credentials.
//!
//! The reference answers a refusal in one of two forms, and so does this module:
//!
//! - **a resolver error** (`ResolverError`): the operation was reached and refused it; content type
//!   `application/graphql-response+json` (when the request accepts it), `data: null`, and the
//!   extension keys in the order the reference writes them (cases 24, 25, 26, 77, 82, 83, 22, 20, 10);
//! - **a guard error** (`guard`): the credential was refused before any operation ran; content type
//!   `application/json`, no `data`, a `userFriendlyMessage` that is an object (cases 18, 21, 43, 46,
//!   60, 78, and the answers to a public operation with a dead credential, probed in the twin run);
//! - the cross-site refusal, a plain 403 (cases 12, 13, 15).
//!
//! **Cookies.** The session cookie is `twenty-session`, `Path=/`, `Expires` 180 days after the exchange,
//! `HttpOnly`, `SameSite=Lax`, and `Secure` exactly when the public origin it is set for is https (case
//! 05); it is cleared by setting both `__Host-twenty-session` and `twenty-session` empty with
//! `Expires=Thu, 01 Jan 1970 00:00:00 GMT` (cases 21, 42, 43, 46), again with `Secure` on https.
//!
//! **Cross-origin.** The reference answers `Access-Control-Allow-Origin: *` together with
//! `Access-Control-Allow-Credentials: true` on some of its refusals (cases 18, 21, 43, 46, 60, 78). This
//! gateway never does: only an origin that is on the configured list of public origins is echoed, with
//! credentials allowed; any other origin gets no `Access-Control-*` header at all (decision 2).

use axum::body::Body;
use axum::http::header::{HeaderName, HeaderValue, CONTENT_TYPE};
use axum::response::Response;
use crm_auth::Timestamp;
use serde_json::{json, Map, Value};

/// The session cookie's name on a plain-HTTP deployment (the one this gateway sets).
pub const SESSION_COOKIE: &str = "twenty-session";
/// The same cookie under the `__Host-` prefix, which the reference also reads and clears.
pub const HOST_SESSION_COOKIE: &str = "__Host-twenty-session";

const FRIENDLY_AUTH: &str = "You must be authenticated to perform this action.";
const MEDIA_GRAPHQL: &str = "application/graphql-response+json; charset=utf-8";
const MEDIA_JSON: &str = "application/json; charset=utf-8";

/// A reply of the identity layer, before the origin rules are applied to it.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub status: u16,
    pub content_type: String,
    pub body: String,
    pub set_cookies: Vec<String>,
    /// Further headers (`Allow`, `Retry-After`).
    pub headers: Vec<(&'static str, String)>,
}

impl Reply {
    fn new(status: u16, content_type: &str, body: &Value) -> Reply {
        Reply {
            status,
            content_type: content_type.to_owned(),
            body: body.to_string(),
            set_cookies: Vec::new(),
            headers: Vec::new(),
        }
    }

    /// With these cookies set.
    #[must_use]
    pub fn with_cookies(mut self, cookies: Vec<String>) -> Reply {
        self.set_cookies = cookies;
        self
    }

    /// Whether the reply carries a text for the user, which depends on the caller's language.
    pub fn has_friendly(&self) -> bool {
        self.body.contains("userFriendlyMessage")
    }

    /// The same reply in the caller's language ([`crate::locale`]).
    #[must_use]
    pub fn in_locale(mut self, locale: &str) -> Reply {
        if locale != crate::locale::SOURCE && self.has_friendly() {
            self.body = crate::locale::localise(self.json(), locale).to_string();
        }
        self
    }

    /// The parsed body (for tests and for the log).
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

/// The content type a GraphQL answer has: the reference negotiates it by the request's `Accept`.
fn graphql_media(accepts_graphql_response: bool) -> &'static str {
    if accepts_graphql_response {
        MEDIA_GRAPHQL
    } else {
        MEDIA_JSON
    }
}

/// `{"data": ...}`.
pub fn data(accepts_graphql_response: bool, data: Value) -> Reply {
    Reply::new(
        200,
        graphql_media(accepts_graphql_response),
        &json!({ "data": data }),
    )
}

/// The extension keys of a resolver error, in the order the reference writes them for that error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extensions {
    /// `userFriendlyMessage`, `subCode`, `code` (cases 24, 77, 82).
    FriendlyFirst,
    /// `subCode`, `userFriendlyMessage`, `code` (cases 25, 26, 83, 22, 20, 10).
    SubCodeFirst,
}

/// A resolver error: `{"errors": [{"message", "extensions": {...}}], "data": null}`.
pub fn resolver_error(
    accepts_graphql_response: bool,
    message: &str,
    code: &str,
    sub_code: &str,
    friendly: &str,
    order: Extensions,
) -> Reply {
    let mut ext = Map::new();
    match order {
        Extensions::FriendlyFirst => {
            ext.insert("userFriendlyMessage".into(), friendly.into());
            ext.insert("subCode".into(), sub_code.into());
        }
        Extensions::SubCodeFirst => {
            ext.insert("subCode".into(), sub_code.into());
            ext.insert("userFriendlyMessage".into(), friendly.into());
        }
    }
    ext.insert("code".into(), code.into());
    Reply::new(
        200,
        graphql_media(accepts_graphql_response),
        &json!({ "errors": [{ "message": message, "extensions": ext }], "data": null }),
    )
}

/// "Missing authentication token" (cases 10, 20, 22: no credential, on an operation that needs one).
pub fn missing_token(accepts_graphql_response: bool) -> Reply {
    resolver_error(
        accepts_graphql_response,
        "Missing authentication token",
        "UNAUTHENTICATED",
        "UNAUTHENTICATED",
        FRIENDLY_AUTH,
        Extensions::SubCodeFirst,
    )
}

/// A guard error: the credential was refused before any operation (cases 18, 21, 43, 46, 60, 78).
pub fn guard(message: &str) -> Reply {
    Reply::new(
        200,
        "application/json",
        &json!({ "errors": [{
            "message": message,
            "extensions": {
                "userFriendlyMessage": { "id": "z+7x/s", "message": FRIENDLY_AUTH },
                "subCode": "UNAUTHENTICATED",
                "code": "UNAUTHENTICATED",
            }
        }] }),
    )
}

/// "Authentication required": a request to `/graphql` with no credential (probed against the reference).
pub fn authentication_required() -> Reply {
    Reply::new(
        200,
        "application/json",
        &json!({ "errors": [{
            "message": "Authentication required",
            "extensions": {
                "subCode": "UNAUTHENTICATED",
                "userFriendlyMessage": { "id": "z+7x/s", "message": FRIENDLY_AUTH },
                "code": "UNAUTHENTICATED",
            }
        }] }),
    )
}

/// The refusal of an API key that was revoked (case 67): a guard error with `FORBIDDEN`.
pub fn key_revoked() -> Reply {
    Reply::new(
        200,
        "application/json",
        &json!({ "errors": [{
            "message": "This API Key is revoked",
            "extensions": {
                "subCode": "FORBIDDEN_EXCEPTION",
                "userFriendlyMessage": { "id": "q5OVn+", "message": "You do not have permission to perform this action." },
                "code": "FORBIDDEN",
            }
        }] }),
    )
}

/// The identity store failed: nothing was decided (ours; the reference has no such answer).
pub fn store_error(accepts_graphql_response: bool) -> Reply {
    Reply::new(
        200,
        graphql_media(accepts_graphql_response),
        &json!({ "errors": [{
            "message": "the identity store failed",
            "extensions": { "code": "eck_store_error" },
        }], "data": null }),
    )
}

/// The cross-site refusal: a cookie-authenticated unsafe request whose `Origin` is not ours (cases 12, 13, 15).
pub fn csrf() -> Reply {
    Reply::new(
        403,
        MEDIA_JSON,
        &json!({
            "statusCode": 403,
            "messages": ["Request origin is not allowed for cookie-authenticated requests"],
            "error": "CSRF_ORIGIN_MISMATCH",
        }),
    )
}

/// A GraphQL mutation sent by GET: never run (decision 1). The reference answers the same.
pub fn mutation_by_get() -> Reply {
    let mut reply = Reply::new(
        405,
        MEDIA_GRAPHQL,
        &json!({ "errors": [{
            "message": "Can only perform a mutation operation from a POST request.",
            "extensions": { "code": "BAD_REQUEST" },
        }] }),
    );
    reply.headers.push(("allow", "POST".into()));
    reply
}

/// The sign-in throttle's refusal (ours: the reference was never seen to throttle).
pub fn throttled(retry_after_secs: u64, accepts_graphql_response: bool) -> Reply {
    let mut reply = Reply::new(
        200,
        graphql_media(accepts_graphql_response),
        &json!({ "errors": [{
            "message": "Too many attempts. Try again later.",
            "extensions": { "code": "eck_throttled" },
        }], "data": null }),
    );
    reply
        .headers
        .push(("retry-after", retry_after_secs.to_string()));
    reply
}

/// The cookies that clear the session (cases 21, 42, 43, 46).
pub fn clearing_cookies(secure: bool) -> Vec<String> {
    let secure = if secure { "; Secure" } else { "" };
    [HOST_SESSION_COOKIE, SESSION_COOKIE]
        .iter()
        .map(|name| {
            format!(
                "{name}=; Path=/; Expires=Thu, 01 Jan 1970 00:00:00 GMT; HttpOnly; SameSite=Lax{secure}"
            )
        })
        .collect()
}

/// The cookie that sets the session (case 05).
pub fn session_cookie(value: &str, expires: Timestamp, secure: bool) -> String {
    format!(
        "{SESSION_COOKIE}={value}; Path=/; Expires={}; HttpOnly; SameSite=Lax{}",
        http_date(expires),
        if secure { "; Secure" } else { "" }
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// `2026-11-20T06:43:35.098Z`: how the reference shows an instant.
pub fn iso_ms(t: Timestamp) -> String {
    let secs = t.0.div_euclid(1000);
    let ms = t.0.rem_euclid(1000);
    let (year, month, day) = civil_from_days(secs.div_euclid(86_400));
    let in_day = secs.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{ms:03}Z",
        in_day / 3_600,
        in_day % 3_600 / 60,
        in_day % 60
    )
}

/// `Wed, 19 May 2027 06:28:41 GMT`: the form of a cookie's `Expires`.
pub fn http_date(t: Timestamp) -> String {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let secs = t.0.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let in_day = secs.rem_euclid(86_400);
    // 1970-01-01 was a Thursday
    let weekday = usize::try_from((days + 4).rem_euclid(7)).unwrap_or(0);
    format!(
        "{}, {day:02} {} {year:04} {:02}:{:02}:{:02} GMT",
        DAYS.get(weekday).copied().unwrap_or("Sun"),
        MONTHS
            .get(usize::try_from(month.saturating_sub(1)).unwrap_or(0))
            .copied()
            .unwrap_or("Jan"),
        in_day / 3_600,
        in_day % 3_600 / 60,
        in_day % 60
    )
}

/// The origin rule of the answers: which `Origin` may be told that it may send credentials.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cors {
    /// The `Origin` header exactly as sent, when (and only when) it is one of the configured origins.
    pub allowed_origin: Option<String>,
}

impl Reply {
    /// The HTTP response: the reply with the origin rule applied (`Vary: Origin` always; an allowed
    /// origin is echoed with credentials allowed, any other gets no `Access-Control-*` header).
    pub fn into_response(self, cors: &Cors) -> Response {
        let mut response = Response::new(Body::from(self.body));
        *response.status_mut() =
            axum::http::StatusCode::from_u16(self.status).unwrap_or(axum::http::StatusCode::OK);
        let headers = response.headers_mut();
        if let Ok(v) = HeaderValue::from_str(&self.content_type) {
            headers.insert(CONTENT_TYPE, v);
        }
        for (name, value) in self.headers {
            if let Ok(v) = HeaderValue::from_str(&value) {
                headers.insert(HeaderName::from_static(name), v);
            }
        }
        for cookie in self.set_cookies {
            if let Ok(v) = HeaderValue::from_str(&cookie) {
                headers.append(HeaderName::from_static("set-cookie"), v);
            }
        }
        apply_cors(headers, cors);
        response
    }
}

/// Sets the origin headers of `cors` on a header map (replacing any `Access-Control-*` already there).
pub fn apply_cors(headers: &mut axum::http::HeaderMap, cors: &Cors) {
    for name in [
        "access-control-allow-origin",
        "access-control-allow-credentials",
        "access-control-expose-headers",
    ] {
        headers.remove(name);
    }
    headers.append(
        HeaderName::from_static("vary"),
        HeaderValue::from_static("Origin"),
    );
    if let Some(origin) = cors
        .allowed_origin
        .as_deref()
        .and_then(|o| HeaderValue::from_str(o).ok())
    {
        headers.insert(
            HeaderName::from_static("access-control-allow-origin"),
            origin,
        );
        headers.insert(
            HeaderName::from_static("access-control-allow-credentials"),
            HeaderValue::from_static("true"),
        );
        headers.insert(
            HeaderName::from_static("access-control-expose-headers"),
            HeaderValue::from_static("WWW-Authenticate"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instants_have_the_reference_forms() {
        // 2026-11-20T06:43:35.098Z; the cookie of case 05 expired on Wed, 19 May 2027
        let t = Timestamp(1_795_157_015_098);
        assert_eq!(iso_ms(t), "2026-11-20T06:43:35.098Z");
        assert_eq!(iso_ms(Timestamp(0)), "1970-01-01T00:00:00.000Z");
        assert_eq!(http_date(Timestamp(0)), "Thu, 01 Jan 1970 00:00:00 GMT");
        // 180 days after 2026-11-20T06:28:41Z is Wed, 19 May 2027 06:28:41 GMT (case 05)
        let issued = Timestamp(1_795_156_121_000);
        assert_eq!(iso_ms(issued), "2026-11-20T06:28:41.000Z");
        assert_eq!(
            http_date(Timestamp(issued.0 + 180 * 86_400_000)),
            "Wed, 19 May 2027 06:28:41 GMT"
        );
    }

    #[test]
    fn cookies_have_the_recorded_attributes_and_secure_only_on_https() {
        let at = Timestamp(1_795_156_121_000 + 180 * 86_400_000);
        assert_eq!(
            session_cookie("sess_x", at, false),
            "twenty-session=sess_x; Path=/; Expires=Wed, 19 May 2027 06:28:41 GMT; HttpOnly; SameSite=Lax"
        );
        assert!(session_cookie("sess_x", at, true).ends_with("; HttpOnly; SameSite=Lax; Secure"));
        assert_eq!(
            clearing_cookies(false),
            [
                "__Host-twenty-session=; Path=/; Expires=Thu, 01 Jan 1970 00:00:00 GMT; HttpOnly; SameSite=Lax",
                "twenty-session=; Path=/; Expires=Thu, 01 Jan 1970 00:00:00 GMT; HttpOnly; SameSite=Lax",
            ]
        );
        assert!(clearing_cookies(true)
            .iter()
            .all(|c| c.ends_with("; Secure")));
    }

    #[test]
    fn the_refusals_are_the_recorded_bodies_in_the_recorded_key_order() {
        let r = resolver_error(
            true,
            "Wrong password",
            "FORBIDDEN",
            "FORBIDDEN_EXCEPTION",
            "Wrong password.",
            Extensions::SubCodeFirst,
        );
        assert_eq!(
            r.body,
            r#"{"errors":[{"message":"Wrong password","extensions":{"subCode":"FORBIDDEN_EXCEPTION","userFriendlyMessage":"Wrong password.","code":"FORBIDDEN"}}],"data":null}"#
        );
        assert_eq!(r.content_type, MEDIA_GRAPHQL);
        assert_eq!(
            guard("Token invalid.").body,
            r#"{"errors":[{"message":"Token invalid.","extensions":{"userFriendlyMessage":{"id":"z+7x/s","message":"You must be authenticated to perform this action."},"subCode":"UNAUTHENTICATED","code":"UNAUTHENTICATED"}}]}"#
        );
        assert_eq!(csrf().status, 403);
        assert_eq!(
            csrf().body,
            r#"{"statusCode":403,"messages":["Request origin is not allowed for cookie-authenticated requests"],"error":"CSRF_ORIGIN_MISMATCH"}"#
        );
        let r = throttled(30, false);
        assert_eq!(r.json()["errors"][0]["extensions"]["code"], "eck_throttled");
        assert_eq!(r.headers, [("retry-after", "30".to_string())]);
        assert_eq!(mutation_by_get().status, 405);
    }

    #[test]
    fn only_a_configured_origin_may_send_credentials() {
        let reply = || data(true, json!({}));
        let allowed = Cors {
            allowed_origin: Some("http://127.0.0.1:3460".into()),
        };
        let r = reply().into_response(&allowed);
        assert_eq!(
            r.headers()["access-control-allow-origin"],
            "http://127.0.0.1:3460"
        );
        assert_eq!(r.headers()["access-control-allow-credentials"], "true");
        let r = reply().into_response(&Cors::default());
        assert!(r.headers().get("access-control-allow-origin").is_none());
        assert!(r
            .headers()
            .get("access-control-allow-credentials")
            .is_none());
        assert_eq!(r.headers()["vary"], "Origin");
    }
}
