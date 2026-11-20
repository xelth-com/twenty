//! Errors. Every variant names a refusal and carries nothing: no secret, no hash, no password, no
//! identifier of the thing refused. What the gateway tells the caller for each variant is its
//! decision; `docs/upstream/12-sign-in-observed.md` has the reference's answers.

use thiserror::Error;

/// An identifier was not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum IdError {
    /// Empty, longer than 128 bytes, or a character outside `A-Za-z0-9-_:.`.
    #[error("invalid identifier")]
    Invalid,
}

/// The random source failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the random source failed")]
pub struct RandomError;

/// A password was not accepted as input (before any hashing).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum PasswordError {
    /// No bytes.
    #[error("the password is empty")]
    Empty,
    /// More than [`crate::MAX_PASSWORD_BYTES`] bytes.
    #[error("the password is too long")]
    TooLong,
}

/// Hashing failed (a parameter set the hasher cannot use, or the random source failed). Not a
/// verdict about a password.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum HashError {
    /// The hasher could not produce a hash.
    #[error("hashing failed")]
    Failed,
    /// The random source failed.
    #[error("the random source failed")]
    Random,
}

impl From<RandomError> for HashError {
    fn from(_: RandomError) -> Self {
        HashError::Random
    }
}

/// A presented secret was not acceptable in shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SecretError {
    /// The prefix names another kind of secret.
    #[error("the secret is of another kind")]
    WrongKind,
    /// No known prefix, wrong length or alphabet, or too long to look at.
    #[error("the secret is malformed")]
    Malformed,
    /// The random source failed while issuing one.
    #[error("the random source failed")]
    Random,
}

impl From<RandomError> for SecretError {
    fn from(_: RandomError) -> Self {
        SecretError::Random
    }
}

/// Why [`crate::sign_in`] refused.
///
/// The reference tells an unknown user from a wrong password in its answer (case
/// `26-unknown-email` against `25-wrong-password`), so the two are two variants here, as decision 2
/// says to do in that case. A user with no password set, or a stored hash that cannot be used, is
/// [`SignInError::WrongPassword`] (not observed on the reference: no such member exists there). In
/// every case exactly one verification has been run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SignInError {
    /// No user, or a deleted one.
    #[error("user not found")]
    UserNotFound,
    /// The password does not match, or the user has none.
    #[error("wrong password")]
    WrongPassword,
    /// The password matched, but the user has no live membership in the workspace.
    #[error("no membership in this workspace")]
    NoMembership,
    /// The origin is empty, too long or has a control character. Refused before any hashing; it
    /// does not depend on the user.
    #[error("invalid origin")]
    InvalidOrigin,
    /// The random source failed.
    #[error("the random source failed")]
    Random,
}

impl From<RandomError> for SignInError {
    fn from(_: RandomError) -> Self {
        SignInError::Random
    }
}

/// Why [`crate::exchange_login_token`] refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ExchangeError {
    /// Not a login token in shape or kind, or none is stored under it.
    #[error("unknown login token")]
    Unknown,
    /// Already used (the reference: "Login token has already been used").
    #[error("login token already used")]
    AlreadyUsed,
    /// Past its expiry (the reference: "Token has expired.").
    #[error("login token expired")]
    Expired,
    /// Issued for another workspace than the one the request's origin resolves to.
    #[error("login token issued for another workspace")]
    WorkspaceMismatch,
    /// Issued for another origin. The reference does not refuse this; the specification does
    /// (decision 4).
    #[error("login token issued for another origin")]
    OriginMismatch,
    /// The user's membership in the token's workspace is gone, or is another one.
    #[error("no live membership")]
    NoMembership,
    /// The origin is empty, too long or has a control character.
    #[error("invalid origin")]
    InvalidOrigin,
    /// The random source failed.
    #[error("the random source failed")]
    Random,
}

impl From<RandomError> for ExchangeError {
    fn from(_: RandomError) -> Self {
        ExchangeError::Random
    }
}

/// Why [`crate::check_request`] refused. The first three need no store; the rest need the lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RequestRefusal {
    /// No credential was read: no cookie value (the cookie is read only with the marker header or
    /// `Sec-Fetch-Mode: navigate`), a cookie value that is not a session token, no Bearer
    /// (the reference: "Missing authentication token").
    #[error("no credential")]
    NoCredential,
    /// A cookie-authenticated unsafe request whose `Origin` is missing, `null` or not the request's
    /// own (the reference: status 403, `CSRF_ORIGIN_MISMATCH`).
    #[error("origin not allowed for a cookie-authenticated request")]
    CsrfOriginMismatch,
    /// A session secret presented as a Bearer (the reference: "Session tokens are only accepted
    /// from the session cookie").
    #[error("a session token is accepted only as the cookie")]
    SessionTokenAsBearer,
    /// A Bearer of another kind than an access token (a login token, a refresh token, an API key).
    #[error("a credential of the wrong kind")]
    WrongCredentialKind,
    /// A Bearer that is no secret of ours (including every token the reference issued; the
    /// reference: "Token invalid.").
    #[error("unknown credential")]
    UnknownCredential,
    /// The session is unknown, revoked, past its expiry or idle too long (the reference: "Session
    /// is invalid or has expired."). These are one refusal.
    #[error("invalid session")]
    InvalidSession,
    /// The access token is past its own expiry while its session is alive (the reference: "Token
    /// has expired."). The session cookie is not affected.
    #[error("access token expired")]
    AccessTokenExpired,
}

/// Why [`crate::renew`] refused. One refusal for every cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum RenewError {
    /// Not a refresh token of a live session.
    #[error("invalid refresh token")]
    InvalidRefreshToken,
    /// The random source failed.
    #[error("the random source failed")]
    Random,
}

impl From<RandomError> for RenewError {
    fn from(_: RandomError) -> Self {
        RenewError::Random
    }
}

/// Why an API key was refused (issuing or checking).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ApiKeyRefusal {
    /// Not a key of ours in shape or kind, or none is stored under it. Every key the reference
    /// issued is one of these.
    #[error("unknown API key")]
    Unknown,
    /// Revoked (the reference: "This API Key is revoked").
    #[error("API key revoked")]
    Revoked,
    /// Past its expiry (the reference: "Token has expired.").
    #[error("API key expired")]
    Expired,
    /// The name is empty or too long, or the expiry is not after now.
    #[error("invalid API key request")]
    InvalidRequest,
    /// The random source failed.
    #[error("the random source failed")]
    Random,
}

impl From<RandomError> for ApiKeyRefusal {
    fn from(_: RandomError) -> Self {
        ApiKeyRefusal::Random
    }
}
