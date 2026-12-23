//! `crm-migrate`: a store of state format 2 (the engine on v2.59.3) becomes a store of format 4 (v2.74.0), by **substituting
//! the reference-owned part and carrying the native part** (WP-071 stage 2b-2; the record of the decision is
//! `eck/collab/wp-071/state.md`, "Framing round 2").
//!
//! Inputs, all three directories as `crm-import` leaves them (`store/` and `definitions.json`), copied before they are
//! opened: the **live** store (format 2), the **seed** import it started from (format 2) and the **upgraded seed**'s import
//! (format 4: the same dump upgraded by the release's own image and imported). The output is a new directory, built beside
//! the requested name and renamed to it when complete and validated; the live directory is never opened.
//!
//! In this order, each refusal named and raised before anything is written to the output: the seed records
//! ([`checks::check_seeds`]), the workspace, the coverage, the identity, what the engine does not author in the state, the
//! gate on records ([`gate::plan_records`]) and the merge of the view rows ([`viewmerge::merge`]).

pub mod checks;
pub mod gate;
pub mod hop_v2_59_to_v2_74;
pub mod input;
pub mod refusal;
pub mod viewmerge;

mod build;
mod state;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, Context};
use crm_store::seed::{Migration, MIGRATION_COMPLETE, MIGRATION_IN_PROGRESS};
use crm_store::{read_seed_record, Bindings, ImportMark, MarkedObject, Store};
use serde_json::{json, Value};

use crate::build::{copy_store, sibling, validate, write_records, Expected};
use crate::checks::{
    check_coverage, check_identity, check_seeds, check_state_authorship, check_workspace,
};
use crate::gate::plan_records;
use crate::input::{
    check_is_a_store, definitions_of, events_digest, identity_digest, identity_rows, open_input,
    open_store,
};
pub use crate::refusal::{MigrateError, Refusal, NAMES};

/// The three stores a migration reads.
#[derive(Debug, Clone)]
pub struct Inputs {
    pub live: PathBuf,
    pub seed: PathBuf,
    pub upgraded_seed: PathBuf,
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// For the tests: stop with a failure after the result is built and validated and before it takes the requested name.
    pub stop_before_activation: bool,
    /// For the failure runs (`--stop-at`, `--crash-at`): end the run at a point.
    pub stop: Option<Stop>,
}

/// Where a run is cut short: while the inputs are read, while the output is built, just before it is given its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopPoint {
    Reading,
    Building,
    Activation,
}

impl StopPoint {
    pub fn parse(text: &str) -> Option<StopPoint> {
        match text {
            "reading" => Some(StopPoint::Reading),
            "building" => Some(StopPoint::Building),
            "activation" => Some(StopPoint::Activation),
            _ => None,
        }
    }
}

/// A failure at `point`: with `abrupt` the process ends there at once, as a kill would (nothing is cleaned up), otherwise the
/// run fails and cleans up as it does for any failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stop {
    pub point: StopPoint,
    pub abrupt: bool,
}

/// The exit code of an abrupt stop.
pub const CRASH_EXIT_CODE: i32 = 86;

fn stop_if_asked(options: &Options, point: StopPoint) -> Result<(), MigrateError> {
    match options.stop {
        Some(stop) if stop.point == point => {
            if stop.abrupt {
                std::process::exit(CRASH_EXIT_CODE);
            }
            Err(MigrateError::Failed(anyhow!(
                "stopped at {point:?} (asked for)"
            )))
        }
        _ => Ok(()),
    }
}

/// What a run did, in numbers and names; no row, no hash.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub out: PathBuf,
    pub touched_types: Vec<String>,
    pub filled_types: Vec<String>,
    pub removed_types: Vec<String>,
    pub removed_tables: Vec<String>,
    pub rows_written: u64,
    pub rows_deleted: u64,
    pub untouched_rows_carried: u64,
    pub view_rows: viewmerge::MergeStats,
    pub changed_view_row_kinds: Vec<String>,
    pub state_entities: usize,
    pub state_roots: usize,
    pub state_view_rows: usize,
    pub state_events: (u64, u64),
    pub record_events_kept: u64,
    pub record_events_last_sequence: u64,
    /// The tables of the result: one per object of the new release, and the engine's own.
    pub record_tables: usize,
    pub other_tables: Vec<String>,
}

impl Report {
    pub fn to_json(&self) -> Value {
        json!({
            "out": self.out.display().to_string(),
            "touched_types": self.touched_types,
            "filled_types": self.filled_types,
            "removed_types": self.removed_types,
            "removed_tables": self.removed_tables,
            "rows_written": self.rows_written,
            "rows_deleted": self.rows_deleted,
            "untouched_rows_carried": self.untouched_rows_carried,
            "view_rows": {
                "rows": self.view_rows.rows, "edited": self.view_rows.edited, "native": self.view_rows.native,
                "dropped_by_upgrade": self.view_rows.dropped_by_upgrade,
                "destroyed_natively": self.view_rows.destroyed_natively,
                "created_by_upgrade": self.view_rows.created_by_upgrade,
            },
            "changed_view_row_kinds": self.changed_view_row_kinds,
            "state": {"entities": self.state_entities, "roots": self.state_roots, "view_rows": self.state_view_rows,
                      "events_first": self.state_events.0, "events_last": self.state_events.1},
            "record_events_kept": self.record_events_kept,
            "record_events_last_sequence": self.record_events_last_sequence,
            "record_tables": self.record_tables,
            "other_tables": self.other_tables,
        })
    }
}

fn preflight(inputs: &Inputs, out: &Path) -> Result<(), Refusal> {
    if out.exists() {
        return Err(Refusal::new(
            "output-exists",
            format!(
                "{} exists: the migration writes a new directory and replaces nothing",
                out.display()
            ),
        ));
    }
    for suffix in ["work", "migrating"] {
        let left = sibling(out, suffix);
        if left.exists() {
            return Err(Refusal::new(
                "unfinished-output",
                format!(
                    "{} is left by a run that did not end: delete it and run again",
                    left.display()
                ),
            ));
        }
    }
    check_is_a_store(&inputs.live, "live store")?;
    check_is_a_store(&inputs.seed, "seed import")?;
    check_is_a_store(&inputs.upgraded_seed, "upgraded seed's import")?;
    Ok(())
}

/// Migrates. A refusal or a failure leaves nothing at `out`; a run that returns `Ok` has left a validated store there.
pub async fn migrate(
    inputs: &Inputs,
    out: &Path,
    now: &str,
    options: &Options,
) -> Result<Report, MigrateError> {
    preflight(inputs, out)?;
    let work = sibling(out, "work");
    let building = sibling(out, "migrating");
    let result = run_migration(inputs, out, &work, &building, now, options).await;
    if result.is_err() {
        remove_all(&building).await;
    }
    remove_all(&work).await;
    result
}

/// Waits until the engine of a dropped store has finished: outside Windows a rename succeeds under a running engine, whose
/// last writes would then go to the old name.
async fn closed(dir: &Path) -> anyhow::Result<()> {
    crm_store::wait_until_closed(&input::store_dir(dir))
        .await
        .map_err(|e| anyhow!("{e}"))
}

/// A rename of a directory the engine may still hold for a moment after it was dropped.
async fn rename_when_free(from: &Path, to: &Path) -> anyhow::Result<()> {
    let mut last = None;
    for _ in 0..40 {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = Some(e);
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
    }
    Err(anyhow!(
        "renaming {} to {}: {}",
        from.display(),
        to.display(),
        last.map_or_else(String::new, |e| e.to_string())
    ))
}

/// Removes a directory the engine may still be shutting down in (it holds its files for a moment after it is dropped).
async fn remove_all(path: &Path) {
    for _ in 0..20 {
        if !path.exists() || std::fs::remove_dir_all(path).is_ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

async fn run_migration(
    inputs: &Inputs,
    out: &Path,
    work: &Path,
    building: &Path,
    now: &str,
    options: &Options,
) -> Result<Report, MigrateError> {
    std::fs::create_dir_all(work).with_context(|| format!("creating {}", work.display()))?;
    for (from, name) in [
        (&inputs.live, "live"),
        (&inputs.seed, "seed"),
        (&inputs.upgraded_seed, "upgraded"),
    ] {
        copy_store(from, &work.join(name))?;
    }
    let live = open_input(&work.join("live"), "live store").await?;
    let seed = open_input(&work.join("seed"), "seed import").await?;
    let upgraded = open_input(&work.join("upgraded"), "upgraded seed's import").await?;
    stop_if_asked(options, StopPoint::Reading)?;

    check_seeds(&live, &seed, &upgraded)?;
    let (live_definitions, seed_definitions, upgraded_definitions) = (
        definitions_of(&live.definitions)?,
        definitions_of(&seed.definitions)?,
        definitions_of(&upgraded.definitions)?,
    );
    check_workspace(&live_definitions, &seed_definitions, &upgraded_definitions)?;
    check_coverage(&seed, &upgraded, &seed_definitions, &upgraded_definitions)?;
    check_identity(&live, &seed, &upgraded).await?;
    check_state_authorship(&live, &seed, &upgraded)?;
    let records = plan_records(
        &live,
        &seed,
        &upgraded,
        &seed_definitions,
        &upgraded_definitions,
    )
    .await?;

    let removed_ids: BTreeSet<String> = seed_definitions
        .objects
        .keys()
        .chain(seed_definitions.fields.iter())
        .filter(|id| {
            !upgraded_definitions.objects.contains_key(*id)
                && !upgraded_definitions.fields.contains(*id)
        })
        .cloned()
        .collect();
    let planned = state::plan_state(&live, &seed, &upgraded, &removed_ids, now)?;

    let live_import_mark = live.import_mark.clone().ok_or_else(|| {
        Refusal::new(
            "no-import-mark",
            "the live store holds no import mark: it is not an import",
        )
    })?;
    let upgraded_import_mark = upgraded.import_mark.clone().ok_or_else(|| {
        Refusal::new(
            "no-import-mark",
            "the upgraded seed's import holds no import mark",
        )
    })?;
    let import_mark = ImportMark {
        workspace: upgraded_import_mark.workspace,
        source: upgraded_import_mark.source.clone(),
        at: now.to_owned(),
        objects: upgraded_import_mark
            .objects
            .iter()
            .map(|object| MarkedObject {
                id: object.id,
                name: object.name.clone(),
                records: records
                    .rows_after
                    .get(&object.id.to_string())
                    .copied()
                    .unwrap_or(object.records),
                withheld: object.withheld.clone(),
            })
            .collect(),
        viewer_scoped: upgraded_import_mark.viewer_scoped.clone(),
        format: upgraded_import_mark.format.min(live_import_mark.format),
    };
    let upgraded_record_before = upgraded
        .seed
        .clone()
        .ok_or_else(|| anyhow!("the upgraded seed's record vanished"))?;
    let mut seed_record = upgraded
        .seed
        .clone()
        .ok_or_else(|| anyhow!("the upgraded seed's record vanished"))?;
    let live_record = live
        .seed
        .clone()
        .ok_or_else(|| anyhow!("the live store's record vanished"))?;

    let events = events_digest(&live.store).await?;
    let identity = identity_digest(&live.store).await?;
    let users = identity_rows(&live.store, "crm_auth_user").await?.len();
    let memberships = identity_rows(&live.store, "crm_auth_membership")
        .await?
        .len();
    let auth_mark = {
        let answers = upgraded
            .store
            .read("SELECT data FROM crm_auth_mark:current", Bindings::new())
            .await?;
        match answers
            .first()
            .and_then(Value::as_array)
            .and_then(|rows| rows.first())
            .and_then(|row| row.get("data"))
        {
            Some(Value::Object(data)) => {
                let mut data = data.clone();
                data.insert("users".into(), json!(users));
                data.insert("memberships".into(), json!(memberships));
                Some(Value::Object(data))
            }
            _ => None,
        }
    };
    let object_ids: Vec<String> = upgraded_definitions.objects.keys().cloned().collect();
    let removed_tables = {
        let mut tables = records.removed_tables.clone();
        for id in seed_definitions.objects.keys() {
            if !upgraded_definitions.objects.contains_key(id) {
                tables.push(input::record_table(id)?);
            }
        }
        tables.sort();
        tables.dedup();
        tables
    };
    let upgraded_definitions_file = work.join("upgraded").join("definitions.json");
    drop((live.store, seed.store, upgraded.store));
    for name in ["live", "seed", "upgraded"] {
        closed(&work.join(name)).await?;
    }

    // From here on the output is being written, under a name nobody is given.
    rename_when_free(&work.join("live"), building).await?;
    let to_release = seed_record.release.clone();
    let migration_entry = |state: &str, state_events: (u64, u64)| Migration {
        at: now.to_owned(),
        from_release: live_record.release.clone(),
        to_release: to_release.clone(),
        from_seed: live_record
            .label
            .clone()
            .unwrap_or_else(|| "unknown".into()),
        state_events,
        record_events: 0,
        state: state.to_owned(),
    };
    {
        // the output says at once that a migration is in progress: a gateway refuses such a store, whatever its name
        let mut started = live_record.clone();
        started
            .migrations
            .push(migration_entry(MIGRATION_IN_PROGRESS, (0, 0)));
        let marked = open_store(building).await?;
        marked
            .set_seed_record(&started)
            .await
            .map_err(|e| anyhow!("writing the migration marker: {e}"))?;
        drop(marked);
        closed(building).await?;
    }
    write_records(building, &records, auth_mark).await?;
    stop_if_asked(options, StopPoint::Building)?;
    std::fs::copy(
        &upgraded_definitions_file,
        building.join("definitions.json"),
    )
    .context("writing definitions.json")?;
    let store = open_store(building).await?;
    let written = store
        .replace_state(planned.import.clone())
        .await
        .map_err(|e| anyhow!("writing the state: {e}"))?;
    store
        .set_import_mark(&import_mark)
        .await
        .map_err(|e| anyhow!("writing the import mark: {e}"))?;
    seed_record.migrations.push(migration_entry(
        MIGRATION_IN_PROGRESS,
        (written.first_seq, written.last_seq),
    ));
    store
        .set_seed_record(&seed_record)
        .await
        .map_err(|e| anyhow!("writing the seed record: {e}"))?;
    let validated = validate(
        &store,
        &Expected {
            state: planned.import.clone(),
            import_mark: import_mark.clone(),
            seed: seed_record.clone(),
            seed_before: upgraded_record_before,
            rows_after: records.rows_after.clone(),
            removed_tables: removed_tables.clone(),
            object_ids,
            events: events.clone(),
            identity,
        },
    )
    .await?;
    // the very last write: the migration is complete
    let mut complete = seed_record.clone();
    if let Some(last) = complete.migrations.last_mut() {
        last.state = MIGRATION_COMPLETE.to_owned();
    }
    store
        .set_seed_record(&complete)
        .await
        .map_err(|e| anyhow!("marking the migration complete: {e}"))?;
    let read_back = read_seed_record(&store)
        .await
        .map_err(|e| anyhow!("reading the completed seed record: {e}"))?;
    if read_back.as_ref() != Some(&complete) {
        return Err(MigrateError::Failed(anyhow!(
            "the completed seed record does not read back as written"
        )));
    }
    drop(store);
    closed(building).await?;
    if options.stop_before_activation {
        return Err(MigrateError::Failed(anyhow!(
            "stopped before activation (asked for)"
        )));
    }
    stop_if_asked(options, StopPoint::Activation)?;
    rename_when_free(building, out).await?;
    Ok(Report {
        out: out.to_path_buf(),
        touched_types: records.touched.clone(),
        filled_types: records.filled.clone(),
        removed_types: records.removed.clone(),
        removed_tables,
        rows_written: records.tables.iter().map(|t| t.write.len() as u64).sum(),
        rows_deleted: records.tables.iter().map(|t| t.delete.len() as u64).sum(),
        untouched_rows_carried: records.untouched_rows,
        view_rows: planned.merged.stats,
        changed_view_row_kinds: planned
            .merged
            .changed_kinds
            .iter()
            .map(|k| k.name().to_owned())
            .collect(),
        state_entities: planned.import.entities.len(),
        state_roots: planned.import.roots.len(),
        state_view_rows: planned.import.view_rows.len(),
        state_events: (written.first_seq, written.last_seq),
        record_events_kept: events.0,
        record_events_last_sequence: events.1,
        record_tables: validated.record_tables.len(),
        other_tables: validated.other_tables,
    })
}
