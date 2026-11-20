//! Signing in: credentials to a login token ([`sign_in`]), then the login token to a session
//! ([`exchange_login_token`]) - the reference's `getLoginTokenFromCredentials` and
//! `getAuthTokensFromLoginToken` (cases `04-login-token`, `05-exchange`).

use serde::{Deserialize, Serialize};

use crate::error::{ExchangeError, SecretError, SignInError};
use crate::id::{SessionId, UserId, WorkspaceId};
use crate::model::{ClientInfo, StoredLoginToken, StoredMembership, StoredSession, StoredUser};
use crate::password::{Password, PasswordHash, PasswordHasher, Verification, DUMMY_ARGON2_HASH};
use crate::policy::Policy;
use crate::random::{fill_array, SecureRandom};
use crate::request::origins_equal;
use crate::secret::{issue_secret, SecretHash, SecretKind, ShownSecret};
use crate::time::Timestamp;

fn valid_origin(origin: &str) -> bool {
    !origin.is_empty() && origin.len() <= 256 && !origin.bytes().any(|b| b.is_ascii_control())
}

/// A new hash to store in place of a legacy one (bcrypt, or other Argon2 parameters).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PasswordRehash {
    /// The user.
    pub user_id: UserId,
    /// The new Argon2id hash.
    pub new_hash: PasswordHash,
}

/// What a successful [`sign_in`] gives.
pub struct IssuedLoginToken {
    /// The login token, to show once.
    pub shown: ShownSecret,
    /// What the store writes for it.
    pub stored: StoredLoginToken,
    /// Present when the password verified against a legacy hash: the store writes the new one.
    pub rehash: Option<PasswordRehash>,
}

/// Credentials to a login token (decisions 1, 2 and 4).
///
/// The caller has looked the user up by e-mail and the membership by (user, workspace of the
/// origin); `None` is "not found". **Exactly one verification runs on every path** (the real hash,
/// or [`DUMMY_ARGON2_HASH`] when there is no live user or no password), so the work done does not
/// depend on whether the user exists. The refusals are [`SignInError::UserNotFound`] (the reference
/// answers that way, case `26-unknown-email`) and [`SignInError::WrongPassword`] (case
/// `25-wrong-password`); a missing password is the second.
#[allow(clippy::too_many_arguments)]
pub fn sign_in<H: PasswordHasher + ?Sized, R: SecureRandom + ?Sized>(
    hasher: &H,
    rng: &mut R,
    user: Option<&StoredUser>,
    membership: Option<&StoredMembership>,
    password: &Password,
    origin: &str,
    now: Timestamp,
    policy: &Policy,
) -> Result<IssuedLoginToken, SignInError> {
    if !valid_origin(origin) {
        return Err(SignInError::InvalidOrigin);
    }
    let live_user = user.filter(|u| u.deleted_at.is_none());
    let stored_hash = live_user.and_then(|u| u.password_hash.as_ref());
    let dummy;
    let target = match stored_hash {
        Some(h) => h,
        None => {
            dummy = PasswordHash::new(DUMMY_ARGON2_HASH).map_err(|_| SignInError::WrongPassword)?;
            &dummy
        }
    };
    let verdict = hasher.verify(password, target);

    let Some(user) = live_user else {
        return Err(SignInError::UserNotFound);
    };
    let rehash_wanted = match (stored_hash, verdict) {
        (Some(_), Verification::Verified { rehash_wanted }) => rehash_wanted,
        _ => return Err(SignInError::WrongPassword),
    };
    let member = membership
        .filter(|m| m.user_id == user.id && m.deleted_at.is_none())
        .ok_or(SignInError::NoMembership)?;

    let rehash = if rehash_wanted {
        let salt: [u8; 16] = fill_array(rng)?;
        hasher
            .hash(password, &salt)
            .ok()
            .map(|new_hash| PasswordRehash {
                user_id: user.id.clone(),
                new_hash,
            })
    } else {
        None
    };

    let (shown, token_hash) = issue_secret(SecretKind::LoginToken, rng)?;
    let stored = StoredLoginToken {
        token_hash,
        user_id: user.id.clone(),
        workspace_id: member.workspace_id.clone(),
        membership_id: member.id.clone(),
        origin: origin.to_owned(),
        issued_at: now,
        expires_at: now.plus_ms(policy.login_token_ttl_ms),
        consumed_at: None,
    };
    Ok(IssuedLoginToken {
        shown,
        stored,
        rehash,
    })
}

/// The consumption of a login token, for the store to apply in the transaction that creates the
/// session: set `consumed_at` only where it is still unset (a compare-and-set); if it was set in
/// the meantime the whole exchange is void.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginTokenConsumption {
    /// Which token.
    pub token_hash: SecretHash,
    /// When.
    pub consumed_at: Timestamp,
}

impl LoginTokenConsumption {
    /// Applies it to a stored token the way a store must: returns false (and changes nothing) if
    /// the token is another one or was already consumed.
    pub fn apply_to(&self, token: &mut StoredLoginToken) -> bool {
        if !token.token_hash.matches(&self.token_hash) || token.consumed_at.is_some() {
            return false;
        }
        token.consumed_at = Some(self.consumed_at);
        true
    }
}

/// A token to show once with the time it stops being valid.
pub struct IssuedToken {
    /// The secret.
    pub secret: ShownSecret,
    /// Its expiry.
    pub expires_at: Timestamp,
}

/// The three secrets of a new session, to show once.
pub struct IssuedSession {
    /// The session secret: the cookie's value.
    pub session_secret: ShownSecret,
    /// The access token.
    pub access: IssuedToken,
    /// The refresh token.
    pub refresh: IssuedToken,
}

/// The result of an exchange: the consumption and the new session, for the store to apply
/// atomically, and the secrets to show.
pub struct Exchange {
    /// Consume the login token.
    pub consumption: LoginTokenConsumption,
    /// Insert this session.
    pub session: StoredSession,
    /// Show these.
    pub issued: IssuedSession,
}

/// A login token to a session (decision 4 and 5). `stored` and `membership` are what the caller
/// found by the hash of `presented` ([`SecretHash::from_presented`] with
/// [`SecretKind::LoginToken`] is the lookup key); `workspace` is the workspace the request's origin
/// resolves to. Refusals, in the order checked: unknown (also a secret of another kind), already
/// used, expired, issued for another workspace, issued for another origin, no live membership.
/// The session is created for the user and workspace the token is bound to.
#[allow(clippy::too_many_arguments)]
pub fn exchange_login_token<R: SecureRandom + ?Sized>(
    rng: &mut R,
    presented: &str,
    origin: &str,
    workspace: &WorkspaceId,
    stored: Option<&StoredLoginToken>,
    membership: Option<&StoredMembership>,
    client: ClientInfo,
    now: Timestamp,
    policy: &Policy,
) -> Result<Exchange, ExchangeError> {
    if !valid_origin(origin) {
        return Err(ExchangeError::InvalidOrigin);
    }
    let presented_hash = SecretHash::from_presented(SecretKind::LoginToken, presented)
        .map_err(|_: SecretError| ExchangeError::Unknown)?;
    let token = stored
        .filter(|t| t.token_hash.matches(&presented_hash))
        .ok_or(ExchangeError::Unknown)?;
    if token.consumed_at.is_some() {
        return Err(ExchangeError::AlreadyUsed);
    }
    if now >= token.expires_at {
        return Err(ExchangeError::Expired);
    }
    if token.workspace_id != *workspace {
        return Err(ExchangeError::WorkspaceMismatch);
    }
    if !origins_equal(&token.origin, origin) {
        return Err(ExchangeError::OriginMismatch);
    }
    let member = membership
        .filter(|m| {
            m.id == token.membership_id
                && m.user_id == token.user_id
                && m.workspace_id == token.workspace_id
                && m.deleted_at.is_none()
        })
        .ok_or(ExchangeError::NoMembership)?;

    let session_expires = now.plus_ms(policy.session_absolute_ttl_ms);
    let access_expires = now.plus_ms(policy.access_token_ttl_ms).min(session_expires);
    let refresh_expires = now
        .plus_ms(policy.refresh_token_ttl_ms)
        .min(session_expires);
    let (session_secret, token_hash) = issue_secret(SecretKind::Session, rng)?;
    let (access, access_hash) = issue_secret(SecretKind::AccessToken, rng)?;
    let (refresh, refresh_hash) = issue_secret(SecretKind::RefreshToken, rng)?;
    let session = StoredSession {
        id: SessionId::generate(rng)?,
        token_hash,
        access_hash,
        access_expires_at: access_expires,
        refresh_hash,
        refresh_expires_at: refresh_expires,
        user_id: member.user_id.clone(),
        workspace_id: member.workspace_id.clone(),
        membership_id: member.id.clone(),
        auth_provider: "password".to_owned(),
        is_impersonating: false,
        client: client.shortened(),
        created_at: now,
        last_active_at: now,
        expires_at: session_expires,
        revoked_at: None,
    };
    Ok(Exchange {
        consumption: LoginTokenConsumption {
            token_hash: token.token_hash.clone(),
            consumed_at: now,
        },
        session,
        issued: IssuedSession {
            session_secret,
            access: IssuedToken {
                secret: access,
                expires_at: access_expires,
            },
            refresh: IssuedToken {
                secret: refresh,
                expires_at: refresh_expires,
            },
        },
    })
}
