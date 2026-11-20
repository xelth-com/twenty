//! API keys (decision 8). Issued by us with the rule of decision 3: 32 random bytes behind the
//! `key_` prefix, shown once, held only as a hash. A key belongs to a workspace and has a role; it
//! can be revoked and can expire. Every key the reference issued is a JWT and is refused as unknown:
//! the reference's keys are not ours (document 12 has what the reference answers for its own).

use serde::{Deserialize, Serialize};

use crate::error::ApiKeyRefusal;
use crate::id::{ApiKeyId, RoleId, WorkspaceId};
use crate::model::StoredApiKey;
use crate::random::SecureRandom;
use crate::secret::{issue_secret, SecretHash, SecretKind, ShownSecret};
use crate::time::Timestamp;

/// A new key: the secret to show once and what the store keeps.
pub struct IssuedApiKey {
    /// The secret, shown once.
    pub shown: ShownSecret,
    /// The record.
    pub stored: StoredApiKey,
}

/// Issues a key. `name` is 1 to 128 bytes without control characters; `expires_at`, if given, is
/// after `now`.
pub fn issue_api_key<R: SecureRandom + ?Sized>(
    rng: &mut R,
    workspace_id: WorkspaceId,
    role_id: RoleId,
    name: &str,
    expires_at: Option<Timestamp>,
    now: Timestamp,
) -> Result<IssuedApiKey, ApiKeyRefusal> {
    if name.is_empty() || name.len() > 128 || name.bytes().any(|b| b.is_ascii_control()) {
        return Err(ApiKeyRefusal::InvalidRequest);
    }
    if expires_at.is_some_and(|e| e <= now) {
        return Err(ApiKeyRefusal::InvalidRequest);
    }
    let (shown, secret_hash) = issue_secret(SecretKind::ApiKey, rng)?;
    let stored = StoredApiKey {
        id: ApiKeyId::generate(rng)?,
        secret_hash,
        workspace_id,
        role_id,
        name: name.to_owned(),
        created_at: now,
        expires_at,
        revoked_at: None,
    };
    Ok(IssuedApiKey { shown, stored })
}

/// Who a valid key is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiKeyCaller {
    /// The key.
    pub key_id: ApiKeyId,
    /// Its workspace.
    pub workspace_id: WorkspaceId,
    /// Its role.
    pub role_id: RoleId,
}

/// Checks a presented key against the record the caller found by its hash
/// ([`SecretHash::from_presented`] with [`SecretKind::ApiKey`] is the lookup key). Refusals: not a
/// key of ours or no record ([`ApiKeyRefusal::Unknown`]), revoked, expired - checked in that order.
pub fn check_api_key(
    presented: &str,
    key: Option<&StoredApiKey>,
    now: Timestamp,
) -> Result<ApiKeyCaller, ApiKeyRefusal> {
    let hash = SecretHash::from_presented(SecretKind::ApiKey, presented)
        .map_err(|_| ApiKeyRefusal::Unknown)?;
    let key = key
        .filter(|k| k.secret_hash.matches(&hash))
        .ok_or(ApiKeyRefusal::Unknown)?;
    if key.revoked_at.is_some() {
        return Err(ApiKeyRefusal::Revoked);
    }
    if key.expires_at.is_some_and(|e| now >= e) {
        return Err(ApiKeyRefusal::Expired);
    }
    Ok(ApiKeyCaller {
        key_id: key.id.clone(),
        workspace_id: key.workspace_id.clone(),
        role_id: key.role_id.clone(),
    })
}

/// The write of a revocation: set `revoked_at` on the key (only where unset).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApiKeyRevocation {
    /// The key.
    pub key_id: ApiKeyId,
    /// When.
    pub revoked_at: Timestamp,
}

impl ApiKeyRevocation {
    /// Applies it: true if the key was live and is now revoked.
    pub fn apply_to(&self, key: &mut StoredApiKey) -> bool {
        if key.id != self.key_id || key.revoked_at.is_some() {
            return false;
        }
        key.revoked_at = Some(self.revoked_at);
        true
    }
}

/// Revokes a key. Idempotent: for a key already revoked it returns the earlier time.
#[must_use]
pub fn revoke_api_key(key: &StoredApiKey, now: Timestamp) -> ApiKeyRevocation {
    ApiKeyRevocation {
        key_id: key.id.clone(),
        revoked_at: key.revoked_at.unwrap_or(now),
    }
}
