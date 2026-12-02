//! The refusals of the migration: each has a name, and each is raised before anything is written to the output.

/// A store the migration will not carry, by name.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{name}: {message}")]
pub struct Refusal {
    pub name: &'static str,
    pub message: String,
}

impl Refusal {
    pub fn new(name: &'static str, message: impl Into<String>) -> Refusal {
        Refusal {
            name,
            message: message.into(),
        }
    }
}

/// Every name a refusal has, in the order the migration checks.
pub const NAMES: [&str; 30] = [
    "output-exists",
    "unfinished-output",
    "not-a-store",
    "no-recorded-seed",
    "no-import-mark",
    "seed-differs",
    "format-not-expected",
    "stale-state-mark",
    "workspace-differs",
    "coverage-lost",
    "identity-differs",
    "native-identity",
    "unknown-object-table",
    "native-record-on-touched-type",
    "native-state-change",
    "custom-application-differs",
    "view-row-soft-deleted",
    "view-visibility-unknown",
    "view-application-unknown",
    "view-native-list-view",
    "view-row-id-collision",
    "view-key-both-changed",
    "view-row-deleted-by-upgrade-and-edited",
    "view-row-deleted-natively-and-changed-by-upgrade",
    "view-row-on-removed-object-or-field",
    "view-child-of-removed-view",
    "view-field-groups-changed",
    "view-row-not-a-row",
    "no-collection-token",
    "result-invalid",
];

/// Why a run did not produce a store: a refusal, or a failure that is not the store's (a file, the engine).
#[derive(Debug, thiserror::Error)]
pub enum MigrateError {
    #[error("refused: {0}")]
    Refused(#[from] Refusal),
    #[error("{0:#}")]
    Failed(#[from] anyhow::Error),
}

impl From<crm_store::StoreError> for MigrateError {
    fn from(error: crm_store::StoreError) -> Self {
        MigrateError::Failed(anyhow::anyhow!(error))
    }
}

impl MigrateError {
    /// The name of the refusal, if it is one.
    pub fn refusal(&self) -> Option<&Refusal> {
        match self {
            MigrateError::Refused(refusal) => Some(refusal),
            MigrateError::Failed(_) => None,
        }
    }
}
