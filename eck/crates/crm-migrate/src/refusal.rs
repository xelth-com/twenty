//! The refusals of the migration: each has a name, and each is raised before anything is written to the output.

use std::path::PathBuf;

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
pub const NAMES: [&str; 39] = [
    "output-exists",
    "unfinished-output",
    "not-a-store",
    "live-store-held",
    "seed-held",
    "upgraded-seed-held",
    "no-recorded-seed",
    "no-import-mark",
    "seed-differs",
    "format-not-expected",
    "stale-state-mark",
    "native-model-change",
    "workspace-differs",
    "coverage-lost",
    "locale-lost",
    "identity-differs",
    "native-identity",
    "unknown-object-table",
    "native-record-on-touched-type",
    "native-record-on-upgrade-input",
    "native-record-on-reshaped-type",
    "rows-hidden",
    "native-record-names-deleted-row",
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

/// What to say of the directories a run made and could not remove; nothing if there is none.
pub fn left_behind_note(directories: &[PathBuf]) -> Option<String> {
    if directories.is_empty() {
        return None;
    }
    let names: Vec<String> = directories
        .iter()
        .map(|directory| directory.display().to_string())
        .collect();
    Some(format!(
        "could not remove {}: it holds copies of the stores, password hashes included; delete it",
        names.join(" and ")
    ))
}

impl MigrateError {
    /// The same error, naming the directories that are left behind too.
    pub fn with_left_behind(self, directories: &[PathBuf]) -> MigrateError {
        let Some(note) = left_behind_note(directories) else {
            return self;
        };
        match self {
            MigrateError::Refused(refusal) => {
                Refusal::new(refusal.name, format!("{}; {note}", refusal.message)).into()
            }
            MigrateError::Failed(error) => {
                MigrateError::Failed(anyhow::anyhow!("{error:#}; {note}"))
            }
        }
    }

    /// The name of the refusal, if it is one.
    pub fn refusal(&self) -> Option<&Refusal> {
        match self {
            MigrateError::Refused(refusal) => Some(refusal),
            MigrateError::Failed(_) => None,
        }
    }
}
