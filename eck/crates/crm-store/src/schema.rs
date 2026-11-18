//! Table definitions, applied every time a store is opened.
//!
//! Every statement is `IF NOT EXISTS`, so applying them to an existing store
//! changes nothing. Top-level fields are typed; `data`, `before`, `after` and
//! `actor` accept any nested content (`FLEXIBLE`, or `any`).

/// The schema version this code writes and understands (`crm_meta:store.schema`).
pub(crate) const SCHEMA_VERSION: i64 = 1;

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
DEFINE TABLE IF NOT EXISTS crm_record SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS workspace ON crm_record TYPE string;
DEFINE FIELD IF NOT EXISTS object ON crm_record TYPE string;
DEFINE FIELD IF NOT EXISTS rid ON crm_record TYPE string;
DEFINE FIELD IF NOT EXISTS data ON crm_record TYPE object FLEXIBLE;
DEFINE FIELD IF NOT EXISTS rev ON crm_record TYPE int;

DEFINE TABLE IF NOT EXISTS crm_event SCHEMAFULL;
DEFINE FIELD IF NOT EXISTS origin ON crm_event TYPE string;
DEFINE FIELD IF NOT EXISTS seq ON crm_event TYPE int;
DEFINE FIELD IF NOT EXISTS batch ON crm_event TYPE string;
DEFINE FIELD IF NOT EXISTS workspace ON crm_event TYPE string;
DEFINE FIELD IF NOT EXISTS object ON crm_event TYPE string;
DEFINE FIELD IF NOT EXISTS rid ON crm_event TYPE string;
DEFINE FIELD IF NOT EXISTS kind ON crm_event TYPE string
    ASSERT $value IN ['created', 'updated', 'deleted', 'restored', 'destroyed'];
DEFINE FIELD IF NOT EXISTS before ON crm_event TYPE null | object FLEXIBLE;
DEFINE FIELD IF NOT EXISTS after ON crm_event TYPE null | object FLEXIBLE;
DEFINE FIELD IF NOT EXISTS actor ON crm_event TYPE any;
DEFINE FIELD IF NOT EXISTS at ON crm_event TYPE string;
";
