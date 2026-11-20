//! What the store will hold. Hashes only: a [`SecretHash`] where a secret would be, a
//! [`PasswordHash`] where a password would be. Every type here is plain data, serialisable, with no
//! behaviour of its own; the operations of this crate take them and return new values for the
//! store to write.

use serde::{Deserialize, Serialize};

use crate::id::{ApiKeyId, MembershipId, RoleId, SessionId, UserId, WorkspaceId};
use crate::password::PasswordHash;
use crate::secret::SecretHash;
use crate::time::Timestamp;

/// A user: who signs in. The e-mail is the store's lookup key (it normalises it); the crate does
/// not read it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredUser {
    /// The id.
    pub id: UserId,
    /// The e-mail, as the store keeps it.
    pub email: String,
    /// The password hash; `None` for a user with no password (it never verifies).
    pub password_hash: Option<PasswordHash>,
    /// Set when the user was deleted (soft); a deleted user cannot sign in.
    pub deleted_at: Option<Timestamp>,
}

/// The user in a workspace (the reference's user-workspace). Roles are not defined here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredMembership {
    /// The id.
    pub id: MembershipId,
    /// The user.
    pub user_id: UserId,
    /// The workspace.
    pub workspace_id: WorkspaceId,
    /// Set when the membership was removed (soft).
    pub deleted_at: Option<Timestamp>,
}

/// A login token as the store holds it: single use, bound to the user, the workspace and the
/// origin it was issued for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredLoginToken {
    /// Hash of the shown token.
    pub token_hash: SecretHash,
    /// The user it was issued to.
    pub user_id: UserId,
    /// The workspace it opens.
    pub workspace_id: WorkspaceId,
    /// The user's membership in that workspace.
    pub membership_id: MembershipId,
    /// The origin it was issued for (compared case-insensitively).
    pub origin: String,
    /// When it was issued.
    pub issued_at: Timestamp,
    /// When it stops being valid.
    pub expires_at: Timestamp,
    /// Set when it was exchanged.
    pub consumed_at: Option<Timestamp>,
}

/// What the client behind a session looked like when it was opened (`CurrentUserSessions` shows
/// these; each is shortened to 512 bytes).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientInfo {
    /// `User-Agent`.
    pub user_agent: Option<String>,
    /// The client's address.
    pub ip_address: Option<String>,
    /// Country, if known.
    pub country: Option<String>,
    /// Region, if known.
    pub region: Option<String>,
    /// City, if known.
    pub city: Option<String>,
}

impl ClientInfo {
    /// Every field cut to at most 512 bytes (at a character boundary).
    #[must_use]
    pub fn shortened(self) -> ClientInfo {
        fn cut(s: Option<String>) -> Option<String> {
            s.map(|mut t| {
                if t.len() > 512 {
                    let mut end = 512;
                    while !t.is_char_boundary(end) {
                        end -= 1;
                    }
                    t.truncate(end);
                }
                t
            })
        }
        ClientInfo {
            user_agent: cut(self.user_agent),
            ip_address: cut(self.ip_address),
            country: cut(self.country),
            region: cut(self.region),
            city: cut(self.city),
        }
    }
}

/// A session as the store holds it: the fields of `CurrentUserSessions` (id, workspace, auth
/// provider, impersonation, client, created, last active, expires) plus the hashes of its three
/// secrets and its revocation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredSession {
    /// The id (`CurrentUserSessions.id`).
    pub id: SessionId,
    /// Hash of the session secret (the cookie's value).
    pub token_hash: SecretHash,
    /// Hash of the current access token.
    pub access_hash: SecretHash,
    /// When that access token stops being valid.
    pub access_expires_at: Timestamp,
    /// Hash of the current refresh token.
    pub refresh_hash: SecretHash,
    /// When that refresh token stops being valid.
    pub refresh_expires_at: Timestamp,
    /// The user.
    pub user_id: UserId,
    /// The workspace (our sessions always have one).
    pub workspace_id: WorkspaceId,
    /// The user's membership in it.
    pub membership_id: MembershipId,
    /// How the user proved who they are (`"password"`).
    pub auth_provider: String,
    /// Always false for what this crate writes (impersonation is out of scope).
    pub is_impersonating: bool,
    /// The client when the session was opened.
    pub client: ClientInfo,
    /// When the session was created.
    pub created_at: Timestamp,
    /// When a request last moved it (see [`crate::Policy`]).
    pub last_active_at: Timestamp,
    /// When it ends whatever happens; never moves.
    pub expires_at: Timestamp,
    /// Set at sign-out.
    pub revoked_at: Option<Timestamp>,
}

/// An API key as the store holds it: belongs to a workspace, has a role, can be revoked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredApiKey {
    /// The id.
    pub id: ApiKeyId,
    /// Hash of the shown secret.
    pub secret_hash: SecretHash,
    /// The workspace.
    pub workspace_id: WorkspaceId,
    /// The role its requests run under.
    pub role_id: RoleId,
    /// A name for people (1 to 128 bytes).
    pub name: String,
    /// When it was issued.
    pub created_at: Timestamp,
    /// When it stops being valid; `None` for no expiry.
    pub expires_at: Option<Timestamp>,
    /// Set when revoked.
    pub revoked_at: Option<Timestamp>,
}
