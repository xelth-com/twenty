//! Identity of our own (WP-065a): who the caller is, decided by pure functions.
//!
//! No I/O, no store, no HTTP, no clock and no random source of its own: time is an argument
//! ([`Timestamp`]), randomness is an argument behind the [`SecureRandom`] trait, hashing sits behind
//! the [`PasswordHasher`] trait. Every operation takes what it needs and returns what the store must
//! write, as values. Together with the gateway's precondition logic this crate is the security
//! boundary of the whole system; the rules it implements are `eck/docs/wp/WP-065-identity.md` (the
//! nine decisions) and `eck/docs/upstream/12-sign-in-observed.md` (what the reference does).
//!
//! The pieces:
//!
//! - [`password`]: the [`Password`] type, Argon2id hashes (bcrypt accepted, with a rehash request),
//!   the [`PasswordHasher`] trait, [`set_password`].
//! - [`secret`]: the secrets we issue (session, login token, access token, refresh token, API key):
//!   32 random bytes behind a kind prefix; the store holds only [`SecretHash`].
//! - [`login`]: [`sign_in`] (credentials to a login token) and [`exchange_login_token`] (login token
//!   to a session, one atomic result).
//! - [`request`]: [`check_request`], the marker header, the origin rule, the session lookup.
//! - [`session`]: [`renew`] and [`sign_out`].
//! - [`apikey`]: [`issue_api_key`], [`check_api_key`], [`revoke_api_key`].
//! - [`throttle`]: a pure counter; the decision to throttle is the gateway's.
//!
//! A secret, a password and a hash never appear in an error, a `Debug` output or a log: the types
//! that hold them have no `Debug`, `Display`, `Clone` or `Serialize` (the stored hash types are
//! serialisable, because the store writes them, and their `Debug` is redacted).
//!
//! ```compile_fail,E0277
//! // A password cannot be formatted.
//! let p = crm_auth::Password::new("secret").unwrap();
//! println!("{p:?}");
//! ```
//!
//! ```compile_fail,E0277
//! // A password cannot be displayed.
//! let p = crm_auth::Password::new("secret").unwrap();
//! println!("{p}");
//! ```
//!
//! ```compile_fail,E0599
//! // A password cannot be cloned.
//! let p = crm_auth::Password::new("secret").unwrap();
//! let _q = p.clone();
//! ```
//!
//! ```compile_fail,E0277
//! // A password cannot be serialised.
//! let p = crm_auth::Password::new("secret").unwrap();
//! let _ = serde_json::to_string(&p);
//! ```
//!
//! ```compile_fail,E0277
//! // A shown secret cannot be formatted.
//! fn show(s: &crm_auth::ShownSecret) -> String { format!("{s:?}") }
//! ```
//!
//! ```compile_fail,E0277
//! // A shown secret cannot be displayed.
//! fn show(s: &crm_auth::ShownSecret) -> String { format!("{s}") }
//! ```
//!
//! ```compile_fail,E0599
//! // A shown secret cannot be cloned.
//! fn dup(s: &crm_auth::ShownSecret) -> crm_auth::ShownSecret { s.clone() }
//! ```
//!
//! ```compile_fail,E0277
//! // A shown secret cannot be serialised.
//! fn ser(s: &crm_auth::ShownSecret) -> String { serde_json::to_string(s).unwrap() }
//! ```

#![forbid(unsafe_code)]

pub mod apikey;
pub mod error;
pub mod id;
pub mod login;
pub mod model;
pub mod password;
pub mod policy;
pub mod random;
pub mod request;
pub mod secret;
pub mod session;
pub mod throttle;
pub mod time;

pub use apikey::{
    check_api_key, issue_api_key, revoke_api_key, ApiKeyCaller, ApiKeyRevocation, IssuedApiKey,
};
pub use error::{
    ApiKeyRefusal, ExchangeError, HashError, IdError, PasswordError, RandomError, RenewError,
    RequestRefusal, SecretError, SignInError,
};
pub use id::{ApiKeyId, MembershipId, RoleId, SessionId, UserId, WorkspaceId};
pub use login::{
    exchange_login_token, sign_in, Exchange, IssuedLoginToken, IssuedSession, IssuedToken,
    LoginTokenConsumption, PasswordRehash,
};
pub use model::{
    ClientInfo, StoredApiKey, StoredLoginToken, StoredMembership, StoredSession, StoredUser,
};
pub use password::{
    set_password, Argon2Hasher, Password, PasswordChange, PasswordHash, PasswordHasher,
    Verification, DUMMY_ARGON2_HASH, MAX_PASSWORD_BYTES,
};
pub use policy::Policy;
pub use random::{RngCoreAdapter, SecureRandom};
pub use request::{
    check_request, decide_request, presented_credential, Caller, CredentialVia, Presented,
    RequestParts, SessionTouch,
};
pub use secret::{issue_secret, peek_kind, SecretHash, SecretKind, ShownSecret};
pub use session::{renew, sign_out, Renewal, SessionRevocation, SessionRotation};
pub use throttle::{
    record_attempt, AttemptCounter, ThrottleDecision, ThrottleLimits, ThrottleOutcome,
};
pub use time::Timestamp;

#[cfg(test)]
mod tests;
