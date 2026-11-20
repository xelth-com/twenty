//! Sessions after the exchange: renewal and sign-out.
//!
//! **Renewal.** The stock frontend never renews: it authenticates by the session cookie, and
//! `renewToken` is in the schema but no code of the frontend calls it (document 12, section
//! "Renewal"). The reference's `renewToken` opens a *new session* on every call and still accepts a
//! refresh token after sign-out (cases `33`, `34`, `45`); this crate does not copy either. Here a
//! refresh token belongs to one session, is used once, and a renewal replaces the access and the
//! refresh token of that same session ([`SessionRotation`]); a refresh token of a revoked, expired
//! or idle session, one already replaced, or one past its expiry is refused, all as the same
//! [`RenewError::InvalidRefreshToken`].
//!
//! **Sign-out** revokes the one session (the reference's sign-out is per session, cases `42`,
//! `47`); a revoked session is refused as an unknown one by every credential it had.

use serde::{Deserialize, Serialize};

use crate::error::RenewError;
use crate::id::SessionId;
use crate::login::IssuedToken;
use crate::model::StoredSession;
use crate::policy::Policy;
use crate::random::SecureRandom;
use crate::secret::{issue_secret, SecretHash, SecretKind};
use crate::time::Timestamp;

/// The write of a renewal: replace the session's access and refresh token, only if its refresh
/// token is still `expect_refresh_hash` (a compare-and-set, so a refresh token works once even
/// when two requests race).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRotation {
    /// The session.
    pub session_id: SessionId,
    /// The refresh hash the session must still have.
    pub expect_refresh_hash: SecretHash,
    /// The new access hash.
    pub access_hash: SecretHash,
    /// Its expiry.
    pub access_expires_at: Timestamp,
    /// The new refresh hash.
    pub refresh_hash: SecretHash,
    /// Its expiry (never past the session's).
    pub refresh_expires_at: Timestamp,
    /// The renewal counts as use: `last_active_at` becomes this.
    pub last_active_at: Timestamp,
}

impl SessionRotation {
    /// Applies it to a stored session the way a store must: false (and no change) if it is another
    /// session or its refresh hash is no longer the expected one.
    pub fn apply_to(&self, session: &mut StoredSession) -> bool {
        if session.id != self.session_id || !session.refresh_hash.matches(&self.expect_refresh_hash)
        {
            return false;
        }
        session.access_hash = self.access_hash.clone();
        session.access_expires_at = self.access_expires_at;
        session.refresh_hash = self.refresh_hash.clone();
        session.refresh_expires_at = self.refresh_expires_at;
        session.last_active_at = self.last_active_at;
        true
    }
}

/// A renewal: the write and the new tokens to show once.
pub struct Renewal {
    /// What the store writes.
    pub rotation: SessionRotation,
    /// The new access token.
    pub access: IssuedToken,
    /// The new refresh token.
    pub refresh: IssuedToken,
}

/// Renews a session by its refresh token. `session` is what the caller found by the refresh token's
/// hash ([`SecretHash::from_presented`] with [`SecretKind::RefreshToken`]).
pub fn renew<R: SecureRandom + ?Sized>(
    rng: &mut R,
    presented_refresh: &str,
    session: Option<&StoredSession>,
    now: Timestamp,
    policy: &Policy,
) -> Result<Renewal, RenewError> {
    let hash = SecretHash::from_presented(SecretKind::RefreshToken, presented_refresh)
        .map_err(|_| RenewError::InvalidRefreshToken)?;
    let s = session
        .filter(|s| s.refresh_hash.matches(&hash))
        .ok_or(RenewError::InvalidRefreshToken)?;
    if s.revoked_at.is_some()
        || now >= s.expires_at
        || now >= s.refresh_expires_at
        || now.since_ms(s.last_active_at) >= policy.session_idle_timeout_ms
    {
        return Err(RenewError::InvalidRefreshToken);
    }
    let access_expires = now.plus_ms(policy.access_token_ttl_ms).min(s.expires_at);
    let refresh_expires = now.plus_ms(policy.refresh_token_ttl_ms).min(s.expires_at);
    let (access, access_hash) = issue_secret(SecretKind::AccessToken, rng)?;
    let (refresh, refresh_hash) = issue_secret(SecretKind::RefreshToken, rng)?;
    Ok(Renewal {
        rotation: SessionRotation {
            session_id: s.id.clone(),
            expect_refresh_hash: hash,
            access_hash,
            access_expires_at: access_expires,
            refresh_hash,
            refresh_expires_at: refresh_expires,
            last_active_at: now,
        },
        access: IssuedToken {
            secret: access,
            expires_at: access_expires,
        },
        refresh: IssuedToken {
            secret: refresh,
            expires_at: refresh_expires,
        },
    })
}

/// The write of a sign-out: set `revoked_at` on the session (only where unset).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRevocation {
    /// The session.
    pub session_id: SessionId,
    /// When.
    pub revoked_at: Timestamp,
}

impl SessionRevocation {
    /// Applies it: true if the session was live and is now revoked, false if it is another session
    /// or was revoked before (its `revoked_at` is kept).
    pub fn apply_to(&self, session: &mut StoredSession) -> bool {
        if session.id != self.session_id || session.revoked_at.is_some() {
            return false;
        }
        session.revoked_at = Some(self.revoked_at);
        true
    }
}

/// Signs a session out. Idempotent: for a session already revoked it returns that earlier time.
#[must_use]
pub fn sign_out(session: &StoredSession, now: Timestamp) -> SessionRevocation {
    SessionRevocation {
        session_id: session.id.clone(),
        revoked_at: session.revoked_at.unwrap_or(now),
    }
}
