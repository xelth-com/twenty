//! `--check-definitions`: is the `definitions.json` beside a store what its state holds? (WP-087, section 5.)
//!
//! The document built from the state ([`State::definitions_document`]) against the file
//! ([`crm_core::metadata::compare`]).

use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use serde_json::Value;

pub use crm_core::metadata::compare::{check_exit_code, check_report, DefinitionsCheck};
use crm_state::norm::State;
use crm_store::{read_state_rows, Options, StandaloneStore};

use crate::beside;

/// The `definitions.json` beside the store at `to`.
pub fn read_definitions(to: &Path) -> Result<Value> {
    let path = beside(to).join("definitions.json");
    let text = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_slice(&text).with_context(|| format!("{} is not JSON", path.display()))
}

/// Opens the store at `to` (which writes to it: the engine does so on opening) and compares.
pub async fn check_definitions(to: &Path) -> Result<DefinitionsCheck> {
    let file = read_definitions(to)?;
    let store = StandaloneStore::open_existing(
        to,
        Options {
            query_timeout: Duration::from_secs(120),
        },
    )
    .await
    .with_context(|| format!("opening the store at {}", to.display()))?;
    let rows = read_state_rows(&store)
        .await
        .map_err(|e| anyhow!("reading the stored state: {e}"))?;
    let state = State::from_stored(rows).map_err(|e| anyhow!("{e}"))?;
    let built = state.definitions_document().map_err(|e| anyhow!("{e}"))?;
    compare_definitions(&file, &built)
}

/// `file` against `built`, both `{workspaceId, objects, fields, applications}`.
pub fn compare_definitions(file: &Value, built: &Value) -> Result<DefinitionsCheck> {
    crm_core::metadata::compare::compare_definitions(file, built).map_err(anyhow::Error::msg)
}
