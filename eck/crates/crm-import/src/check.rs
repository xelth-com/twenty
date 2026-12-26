//! `--check-definitions`: is the `definitions.json` beside a store what its state holds? (WP-087, section 5.)
//!
//! The document built from the state ([`State::definitions_document`]) against the file
//! ([`crm_core::metadata::compare`]), and the state against itself ([`State::flaws`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::Path;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;

pub use crm_core::metadata::compare::{check_exit_code, check_report, DefinitionsCheck};
use crm_state::config::Config as StateConfig;
use crm_state::copies::Flaw;
use crm_state::norm::State;
use crm_store::{read_model_row, read_state_rows, Options, StandaloneStore};

use crate::beside;

/// The `definitions.json` beside the store at `to`.
pub fn read_definitions(to: &Path) -> Result<Value> {
    let path = beside(to).join("definitions.json");
    let text = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_slice(&text).with_context(|| format!("{} is not JSON", path.display()))
}

/// A model changed in the store is not the reference's any more: the file beside it is the old one, and an import would bring the old
/// model over records of the new shape.
pub async fn refuse_changed_model(store: &StandaloneStore) -> Result<()> {
    if read_model_row(store).await?.is_some() {
        bail!(
            "the data model was changed in this store since it was imported: definitions.json is not its model any more. Nothing is done. \
             To go back to the reference, import into a new directory"
        );
    }
    Ok(())
}

/// Opens the store at `to` (which writes to it: the engine does so on opening) and compares.
pub async fn check_definitions(to: &Path) -> Result<(DefinitionsCheck, BTreeSet<Flaw>)> {
    let file = read_definitions(to)?;
    let store = StandaloneStore::open_existing(
        to,
        Options {
            query_timeout: Duration::from_secs(120),
        },
    )
    .await
    .with_context(|| format!("opening the store at {}", to.display()))?;
    refuse_changed_model(&store).await?;
    let rows = read_state_rows(&store)
        .await
        .map_err(|e| anyhow!("reading the stored state: {e}"))?;
    let state = State::from_stored(rows).map_err(|e| anyhow!("{e}"))?;
    let built = state.definitions_document().map_err(|e| anyhow!("{e}"))?;
    let config = StateConfig::parse(include_str!("../../../compat/workspace-state.json"))
        .map_err(|e| anyhow!("{e}"))?;
    Ok((compare_definitions(&file, &built)?, state.flaws(&config)))
}

/// The places where a state does not agree with itself, one of each kind with how many there are.
pub fn flaws_report(flaws: &BTreeSet<Flaw>) -> String {
    let mut kinds: BTreeMap<(&str, &str, &str), (usize, &Flaw)> = BTreeMap::new();
    for flaw in flaws {
        let entity = flaw.entity.split(' ').next().unwrap_or_default();
        let place = flaw.place.split('(').next().unwrap_or_default();
        let place = place.rsplit('.').next().unwrap_or_default();
        let kind = (entity, place, flaw.why.as_str());
        kinds.entry(kind).or_insert((0, flaw)).0 += 1;
    }
    let mut out = format!("{} flaws of the state in itself\n", flaws.len());
    for (count, first) in kinds.values() {
        let _ = writeln!(out, "  {count}: {first}");
    }
    out
}

/// `file` against `built`, both `{workspaceId, objects, fields, applications}`.
pub fn compare_definitions(file: &Value, built: &Value) -> Result<DefinitionsCheck> {
    crm_core::metadata::compare::compare_definitions(file, built).map_err(anyhow::Error::msg)
}
