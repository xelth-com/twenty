//! Table definitions: the store's own tables, applied every time a store is
//! opened, and the table of an object, applied when the object is first used.
//!
//! Every statement is `IF NOT EXISTS`, so applying them to an existing store
//! changes nothing (two exceptions: the allowed `what` of a state event grew with state format 2 and the
//! allowed `kind` of an event with WP-087, and their definitions are `OVERWRITE`, which is the same text every time). Top-level fields are typed; `data`, `before`, `after` and
//! `actor` accept any nested content (`FLEXIBLE`, or `any`).
//!
//! Schema 1 was one shared `crm_record` table (rows with `object` and `rid`);
//! schema 2 is a table per object (`key.rs`). There is no migration.

/// The schema version this code writes and understands (`crm_meta:store.schema`).
pub(crate) const SCHEMA_VERSION: i64 = 2;

/// Namespace and database of every store.
pub(crate) const NAMESPACE: &str = "eck";
pub(crate) const DATABASE: &str = "crm";

/// Applied first, so that the stored schema version can be read before
/// anything else is defined.
pub(crate) const META_DEFINITIONS: &str = "
DEFINE TABLE IF NOT EXISTS crm_meta SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS origin ON crm_meta TYPE string;
DEFINE FIELD IF NOT EXISTS schema ON crm_meta TYPE int;
DEFINE FIELD IF NOT EXISTS seq ON crm_meta TYPE int;
";

/// Applied once the stored schema version is known to be one this code
/// understands.
pub(crate) const DEFINITIONS: &str = "
DEFINE TABLE IF NOT EXISTS crm_event SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS origin ON crm_event TYPE string;
DEFINE FIELD IF NOT EXISTS seq ON crm_event TYPE int;
DEFINE FIELD IF NOT EXISTS batch ON crm_event TYPE string;
DEFINE FIELD IF NOT EXISTS workspace ON crm_event TYPE string;
DEFINE FIELD IF NOT EXISTS object ON crm_event TYPE string;
DEFINE FIELD IF NOT EXISTS rid ON crm_event TYPE string;
DEFINE FIELD OVERWRITE kind ON crm_event TYPE string
    ASSERT $value IN ['created', 'updated', 'deleted', 'restored', 'destroyed', 'model'];
DEFINE FIELD IF NOT EXISTS model ON crm_event TYPE option<object> FLEXIBLE;
DEFINE FIELD IF NOT EXISTS before ON crm_event TYPE null | object FLEXIBLE;
DEFINE FIELD IF NOT EXISTS after ON crm_event TYPE null | object FLEXIBLE;
DEFINE FIELD IF NOT EXISTS actor ON crm_event TYPE any;
DEFINE FIELD IF NOT EXISTS at ON crm_event TYPE string;
DEFINE TABLE IF NOT EXISTS crm_import_mark SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS data ON crm_import_mark TYPE object FLEXIBLE;
DEFINE TABLE IF NOT EXISTS crm_seed SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS data ON crm_seed TYPE object FLEXIBLE;
DEFINE TABLE IF NOT EXISTS crm_state_entity SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS type_name ON crm_state_entity TYPE string;
DEFINE FIELD IF NOT EXISTS entity_id ON crm_state_entity TYPE string;
DEFINE FIELD IF NOT EXISTS doc ON crm_state_entity TYPE string;
DEFINE TABLE IF NOT EXISTS crm_state_root SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS field ON crm_state_root TYPE string;
DEFINE FIELD IF NOT EXISTS args ON crm_state_root TYPE string;
DEFINE FIELD IF NOT EXISTS top ON crm_state_root TYPE string;
DEFINE TABLE IF NOT EXISTS crm_state_view_row SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS kind ON crm_state_view_row TYPE string;
DEFINE FIELD IF NOT EXISTS row_id ON crm_state_view_row TYPE string;
DEFINE FIELD IF NOT EXISTS ord ON crm_state_view_row TYPE int;
DEFINE FIELD IF NOT EXISTS text ON crm_state_view_row TYPE string;
DEFINE TABLE IF NOT EXISTS crm_state_control SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS text ON crm_state_control TYPE string;
DEFINE TABLE IF NOT EXISTS crm_state_locale SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS locale ON crm_state_locale TYPE string;
DEFINE FIELD IF NOT EXISTS text ON crm_state_locale TYPE string;
DEFINE TABLE IF NOT EXISTS crm_state_mark SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS data ON crm_state_mark TYPE object FLEXIBLE;
DEFINE TABLE IF NOT EXISTS crm_state_seq SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS seq ON crm_state_seq TYPE int;
DEFINE TABLE IF NOT EXISTS crm_state_event SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS seq ON crm_state_event TYPE int;
DEFINE FIELD IF NOT EXISTS batch ON crm_state_event TYPE string;
DEFINE FIELD IF NOT EXISTS kind ON crm_state_event TYPE string
    ASSERT $value IN ['created', 'updated', 'destroyed'];
DEFINE FIELD OVERWRITE what ON crm_state_event TYPE string ASSERT $value IN ['entity', 'root', 'view_row', 'control'];
DEFINE FIELD IF NOT EXISTS name ON crm_state_event TYPE string;
DEFINE FIELD IF NOT EXISTS before ON crm_state_event TYPE null | string;
DEFINE FIELD IF NOT EXISTS after ON crm_state_event TYPE null | string;
DEFINE FIELD IF NOT EXISTS at ON crm_state_event TYPE string;
DEFINE TABLE IF NOT EXISTS crm_auth_user SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS email ON crm_auth_user TYPE string;
DEFINE FIELD IF NOT EXISTS email_key ON crm_auth_user TYPE null | string;
DEFINE FIELD IF NOT EXISTS data ON crm_auth_user TYPE object FLEXIBLE;
DEFINE INDEX IF NOT EXISTS crm_auth_user_email ON crm_auth_user FIELDS email_key UNIQUE;
DEFINE TABLE IF NOT EXISTS crm_auth_membership SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS user_id ON crm_auth_membership TYPE string;
DEFINE FIELD IF NOT EXISTS workspace_id ON crm_auth_membership TYPE string;
DEFINE FIELD IF NOT EXISTS member_id ON crm_auth_membership TYPE string;
DEFINE FIELD IF NOT EXISTS live_key ON crm_auth_membership TYPE null | string;
DEFINE FIELD IF NOT EXISTS data ON crm_auth_membership TYPE object FLEXIBLE;
DEFINE INDEX IF NOT EXISTS crm_auth_membership_live ON crm_auth_membership FIELDS live_key UNIQUE;
DEFINE INDEX IF NOT EXISTS crm_auth_membership_user ON crm_auth_membership FIELDS user_id;
DEFINE INDEX IF NOT EXISTS crm_auth_membership_workspace ON crm_auth_membership FIELDS workspace_id;
DEFINE TABLE IF NOT EXISTS crm_auth_session SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS token_hash ON crm_auth_session TYPE string;
DEFINE FIELD IF NOT EXISTS access_hash ON crm_auth_session TYPE string;
DEFINE FIELD IF NOT EXISTS refresh_hash ON crm_auth_session TYPE string;
DEFINE FIELD IF NOT EXISTS user_id ON crm_auth_session TYPE string;
DEFINE FIELD IF NOT EXISTS workspace_id ON crm_auth_session TYPE string;
DEFINE FIELD IF NOT EXISTS created_at ON crm_auth_session TYPE int;
DEFINE FIELD IF NOT EXISTS revoked ON crm_auth_session TYPE bool;
DEFINE FIELD IF NOT EXISTS data ON crm_auth_session TYPE object FLEXIBLE;
DEFINE INDEX IF NOT EXISTS crm_auth_session_token ON crm_auth_session FIELDS token_hash UNIQUE;
DEFINE INDEX IF NOT EXISTS crm_auth_session_access ON crm_auth_session FIELDS access_hash UNIQUE;
DEFINE INDEX IF NOT EXISTS crm_auth_session_refresh ON crm_auth_session FIELDS refresh_hash UNIQUE;
DEFINE INDEX IF NOT EXISTS crm_auth_session_user ON crm_auth_session FIELDS user_id;
DEFINE TABLE IF NOT EXISTS crm_auth_login_token SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS user_id ON crm_auth_login_token TYPE string;
DEFINE FIELD IF NOT EXISTS data ON crm_auth_login_token TYPE object FLEXIBLE;
DEFINE TABLE IF NOT EXISTS crm_auth_api_key SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS secret_hash ON crm_auth_api_key TYPE string;
DEFINE FIELD IF NOT EXISTS created_at ON crm_auth_api_key TYPE int;
DEFINE FIELD IF NOT EXISTS data ON crm_auth_api_key TYPE object FLEXIBLE;
DEFINE INDEX IF NOT EXISTS crm_auth_api_key_secret ON crm_auth_api_key FIELDS secret_hash UNIQUE;
DEFINE TABLE IF NOT EXISTS crm_auth_attempt SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS window_start ON crm_auth_attempt TYPE int;
DEFINE FIELD IF NOT EXISTS count ON crm_auth_attempt TYPE int;
DEFINE FIELD IF NOT EXISTS refused ON crm_auth_attempt TYPE int;
DEFINE INDEX IF NOT EXISTS crm_auth_attempt_window ON crm_auth_attempt FIELDS window_start;
DEFINE TABLE IF NOT EXISTS crm_auth_mark SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS data ON crm_auth_mark TYPE object FLEXIBLE;
";

/// The tables of objects, for every name in the binding `$tables` (an array
/// of strings, each built from an object's `Uuid` by `key::table_of`): the
/// table name is a bound value in `DEFINE TABLE` and `DEFINE FIELD`, so the
/// text is fixed. Run inside `apply`'s transaction (a definition takes part in
/// a transaction: a batch that fails leaves no table behind) or alone by
/// `ensure_object`.
pub(crate) const OBJECT_TABLES: &str = "
FOR $t IN $tables {
    DEFINE TABLE IF NOT EXISTS $t SCHEMAFULL;
    DEFINE FIELD IF NOT EXISTS workspace ON $t TYPE string;
    DEFINE FIELD IF NOT EXISTS data ON $t TYPE object FLEXIBLE;
    DEFINE FIELD IF NOT EXISTS rev ON $t TYPE int;
}
";
