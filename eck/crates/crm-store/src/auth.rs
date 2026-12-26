//! The store of identity (WP-065b): users, memberships, sessions, login tokens, API keys and the
//! attempt counters of sign-in, written only through [`AuthStore`] - one interface beside [`crate::Store`],
//! implemented by [`crate::StandaloneStore`] in tables of its own (`crm_auth_*`, see `schema.rs`).
//!
//! What the tables hold is what `crm-auth` says a store holds ([`crm_auth::StoredUser`] and its
//! siblings): **hashes only**. A secret that was shown to its owner is never in a table, a log line
//! or an error of this module; a lookup is by the SHA-256 of the presented secret
//! ([`crm_auth::SecretHash`]). The password hash of a user is the one thing that is a hash of a
//! password; nothing here ever sees a password.
//!
//! Every write is one transaction with what it accompanies, and the three compare-and-set writes of
//! `crm-auth` ([`LoginTokenConsumption`], [`SessionRotation`], [`SessionRevocation`], and the key's
//! revocation) are applied with the crate's own `apply_to` on the row read **inside** that
//! transaction, with every auth write serialised by one lock held from the start of the transaction to
//! its commit: two exchanges of one login token cannot both win (`tests/it/auth.rs` races them on the
//! real store). Names of tables are fixed text; every value, ids and e-mails included, is a bound
//! value.

use async_trait::async_trait;
use crm_auth::{
    ApiKeyId, ApiKeyRevocation, LoginTokenConsumption, MembershipId, PasswordChange, PasswordHash,
    PasswordRehash, RoleId, SecretHash, SessionRevocation, SessionRotation, SessionTouch,
    StoredApiKey, StoredLoginToken, StoredMembership, StoredSession, StoredUser, ThrottleLimits,
    ThrottleOutcome, Timestamp, UserId, WorkspaceId,
};
use serde_json::{json, Value};

use crate::{Data, StoreError};

/// The e-mail as the user table keys it: lower-cased (Unicode simple lower-casing), nothing else.
#[must_use]
pub fn normalise_email(email: &str) -> String {
    email.to_lowercase()
}

/// A membership with what the reference's user-workspace, workspace member and role say about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MembershipRecord {
    /// `crm-auth`'s view: the id, the user, the workspace, whether it was removed.
    pub membership: StoredMembership,
    /// The reference's user-workspace id, **when the importing key could read it**. The key cannot
    /// (`userWorkspaceId` is null in every `getRoles` member; `currentUser.userWorkspaces` is refused to a
    /// key), so the importer leaves it `None`.
    pub user_workspace_id: Option<String>,
    /// The id of the user's `workspaceMember` record.
    pub member_id: String,
    /// The user's role (the reference's `getRoles` lists its members), if it has one.
    pub role_id: Option<RoleId>,
}

/// A user the import found: an id and an e-mail, never a password.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedUser {
    pub id: UserId,
    pub email: String,
}

/// What the identity import hands to [`AuthStore::replace_identity`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityImport {
    pub workspace: WorkspaceId,
    pub users: Vec<ImportedUser>,
    pub memberships: Vec<MembershipRecord>,
    /// How many roles the reference lists (for the mark only).
    pub roles: u64,
    /// What `getPublicWorkspaceDataByDomain` answers for the workspace (its id, display name, logo,
    /// the sign-in providers): public data, kept in the mark so that the gateway answers the login
    /// page without the reference. Without `workspaceUrls`: those are the gateway's own addresses.
    pub public_workspace: Data,
    /// The reference the identity was read from, e.g. `Twenty v2.59.3`.
    pub reference: String,
    /// The origin (scheme, host, port) of the source's URL, never its path.
    pub source: String,
    /// The instant of the import, `2026-11-20T10:00:00.000000Z`.
    pub at: String,
    /// The same instant, in milliseconds since the epoch.
    pub at_ms: Timestamp,
}

/// What a replacement changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IdentityWritten {
    pub users_created: usize,
    pub users_updated: usize,
    pub users_removed: usize,
    pub users_unchanged: usize,
    pub memberships_created: usize,
    pub memberships_updated: usize,
    pub memberships_removed: usize,
    pub memberships_unchanged: usize,
    /// Sessions revoked because their user left.
    pub sessions_revoked: u64,
}

/// The identity mark: that this store holds an import of the workspace's identity, which one and
/// when. A gateway with native identity on refuses to start without it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityMark {
    pub workspace: WorkspaceId,
    pub reference: String,
    pub source: String,
    pub at: String,
    pub users: u64,
    pub memberships: u64,
    pub roles: u64,
    /// See [`IdentityImport::public_workspace`].
    pub public_workspace: Data,
}

impl IdentityMark {
    /// The JSON form stored.
    pub fn to_data(&self) -> Data {
        let Value::Object(map) = json!({
            "version": 1,
            "workspace": self.workspace.as_str(),
            "reference": self.reference,
            "source": self.source,
            "at": self.at,
            "users": self.users,
            "memberships": self.memberships,
            "roles": self.roles,
            "public_workspace": self.public_workspace,
        }) else {
            unreachable!("a JSON object literal")
        };
        map
    }

    /// The inverse of [`IdentityMark::to_data`].
    pub fn from_data(data: &Data) -> Result<IdentityMark, String> {
        let text = |name: &str| -> Result<String, String> {
            data.get(name)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| format!("the identity mark's `{name}` is not text"))
        };
        let count = |name: &str| -> Result<u64, String> {
            data.get(name)
                .and_then(Value::as_u64)
                .ok_or_else(|| format!("the identity mark's `{name}` is not a whole number"))
        };
        if data.get("version").and_then(Value::as_u64) != Some(1) {
            return Err("the identity mark is not of version 1".into());
        }
        Ok(IdentityMark {
            workspace: WorkspaceId::new(text("workspace")?)
                .map_err(|_| "the identity mark's `workspace` is not an id".to_string())?,
            reference: text("reference")?,
            source: text("source")?,
            at: text("at")?,
            users: count("users")?,
            memberships: count("memberships")?,
            roles: count("roles")?,
            public_workspace: match data.get("public_workspace") {
                Some(Value::Object(public)) => public.clone(),
                _ => return Err("the identity mark has no `public_workspace` object".into()),
            },
        })
    }
}

/// Which of a session's three secrets a lookup is by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionBy {
    /// The session secret (the cookie's value).
    Token,
    /// The access token.
    Access,
    /// The refresh token.
    Refresh,
}

/// The throttle's counters of one attempt, for the caller to report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AttemptKeys<'a> {
    /// The account the attempt names: the lower-cased e-mail, hashed by the caller (any text of at most
    /// 128 bytes of `[A-Za-z0-9:._-]`).
    pub account: &'a str,
    /// The address the attempt came from, hashed by the caller (same alphabet).
    pub address: &'a str,
}

/// The storage interface of identity. Object-safe: the gateway holds an `Arc<dyn AuthStore>`.
#[async_trait]
pub trait AuthStore: Send + Sync {
    // ---- the import -------------------------------------------------------------------------------------

    /// Replace the users and memberships of `import.workspace` by the import, in one transaction: users
    /// and memberships that are new are created (a user **without a password**), changed ones updated (a
    /// password is kept), and those the import no longer lists are soft-deleted - their sessions revoked
    /// in the same transaction. Writes the identity mark. Refuses (`Invalid`, nothing written) an import
    /// in which two users share an e-mail, an id is in it twice, or a membership names a user that is not
    /// in it.
    async fn replace_identity(&self, import: IdentityImport)
        -> Result<IdentityWritten, StoreError>;

    /// The identity mark, or `None` when no identity was imported.
    async fn read_identity_mark(&self) -> Result<Option<IdentityMark>, StoreError>;

    // ---- users ------------------------------------------------------------------------------------------

    /// The user with this e-mail (compared lower-cased), deleted ones excluded.
    async fn user_by_email(&self, email: &str) -> Result<Option<StoredUser>, StoreError>;
    /// The user with this id, deleted ones included.
    async fn user_by_id(&self, id: &UserId) -> Result<Option<StoredUser>, StoreError>;
    /// Every user, ordered by e-mail.
    async fn list_users(&self) -> Result<Vec<StoredUser>, StoreError>;
    /// Set a user's password hash. `Ok(false)`: no such live user, nothing written.
    async fn set_password(&self, change: &PasswordChange) -> Result<bool, StoreError>;
    /// Store the new hash of a legacy one, **only if the user's hash is still `expect`** (the one that was
    /// verified): a password set in the meantime is never overwritten by the hash of the old one.
    /// `Ok(false)`: it was not.
    async fn rehash_password(
        &self,
        rehash: &PasswordRehash,
        expect: &PasswordHash,
    ) -> Result<bool, StoreError>;

    // ---- memberships ------------------------------------------------------------------------------------

    /// The live membership of a user in a workspace.
    async fn membership(
        &self,
        user: &UserId,
        workspace: &WorkspaceId,
    ) -> Result<Option<MembershipRecord>, StoreError>;
    /// A membership by its id (deleted ones included).
    async fn membership_by_id(
        &self,
        id: &MembershipId,
    ) -> Result<Option<MembershipRecord>, StoreError>;
    /// Every live membership of a user.
    async fn memberships_of_user(&self, user: &UserId)
        -> Result<Vec<MembershipRecord>, StoreError>;
    /// Every live membership of a workspace, ordered by id.
    async fn memberships_of_workspace(
        &self,
        workspace: &WorkspaceId,
    ) -> Result<Vec<MembershipRecord>, StoreError>;

    // ---- login tokens and sessions ----------------------------------------------------------------------

    /// Store a new login token and, with it, the rehash of the password that was verified for it (see
    /// [`AuthStore::rehash_password`]; a rehash that does not apply does not fail the token).
    async fn issue_login_token(
        &self,
        token: &StoredLoginToken,
        rehash: Option<(&PasswordRehash, &PasswordHash)>,
    ) -> Result<(), StoreError>;
    /// A login token by the hash of its secret.
    async fn login_token(&self, hash: &SecretHash) -> Result<Option<StoredLoginToken>, StoreError>;
    /// The exchange, in one transaction: consume the login token (a compare-and-set on its `consumed_at`)
    /// and insert the session. `Ok(false)`: the token was consumed or is gone - nothing was written. Of two
    /// racing exchanges of one token exactly one is `Ok(true)`.
    async fn apply_exchange(
        &self,
        consumption: &LoginTokenConsumption,
        session: &StoredSession,
    ) -> Result<bool, StoreError>;
    /// The session whose secret of this kind has this hash.
    async fn session_by(
        &self,
        by: SessionBy,
        hash: &SecretHash,
    ) -> Result<Option<StoredSession>, StoreError>;
    /// Every session of a user in a workspace, newest first, revoked and expired ones included.
    async fn sessions_of_user(
        &self,
        user: &UserId,
        workspace: &WorkspaceId,
    ) -> Result<Vec<StoredSession>, StoreError>;
    /// Move `last_active_at` of a session forward (never back). `Ok(false)`: no such session, or it is
    /// already at or past that time.
    async fn touch_session(&self, touch: &SessionTouch) -> Result<bool, StoreError>;
    /// Replace a session's access and refresh token (a compare-and-set on its refresh hash).
    /// `Ok(false)`: the refresh hash is no longer the expected one, or the session is gone.
    async fn rotate_session(&self, rotation: &SessionRotation) -> Result<bool, StoreError>;
    /// Revoke a session (a compare-and-set on `revoked_at`). `Ok(true)`: it was live and is now revoked.
    async fn revoke_session(&self, revocation: &SessionRevocation) -> Result<bool, StoreError>;
    /// Revoke every live session of a user; the number revoked.
    async fn revoke_user_sessions(&self, user: &UserId, at: Timestamp) -> Result<u64, StoreError>;

    // ---- API keys ---------------------------------------------------------------------------------------

    /// Store a new key.
    async fn insert_api_key(&self, key: &StoredApiKey) -> Result<(), StoreError>;
    /// A key by the hash of its secret.
    async fn api_key(&self, hash: &SecretHash) -> Result<Option<StoredApiKey>, StoreError>;
    /// A key by its id.
    async fn api_key_by_id(&self, id: &ApiKeyId) -> Result<Option<StoredApiKey>, StoreError>;
    /// Every key, oldest first.
    async fn list_api_keys(&self) -> Result<Vec<StoredApiKey>, StoreError>;
    /// Revoke a key (a compare-and-set on `revoked_at`). `Ok(true)`: it was live and is now revoked.
    async fn revoke_api_key(&self, revocation: &ApiKeyRevocation) -> Result<bool, StoreError>;

    // ---- the throttle -----------------------------------------------------------------------------------

    /// Count one sign-in attempt of `keys.account` from `keys.address` (`crm_auth::record_attempt`) and
    /// store the counters it says to. A refused attempt moves neither counter of the window but is itself
    /// counted in a `refused` counter of its own rows ([`AuthStore::throttle_refused`]).
    async fn throttle_attempt(
        &self,
        keys: AttemptKeys<'_>,
        now: Timestamp,
        limits: &ThrottleLimits,
    ) -> Result<ThrottleOutcome, StoreError>;
    /// A sign-in succeeded: take its attempt back (one off both counters, never below zero), so that the
    /// limits are limits on failures.
    async fn throttle_success(&self, keys: AttemptKeys<'_>) -> Result<(), StoreError>;
    /// How many attempts were refused by a counter, ever (account, address).
    async fn throttle_refused(&self, keys: AttemptKeys<'_>) -> Result<(u64, u64), StoreError>;
}
