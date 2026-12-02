//! The seed record of an import (WP-071 stage 2b-2a, `crm_store::seed`): written at the end of every import step, and,
//! for a store that was imported before there was one, recorded after the fact **only when the store proves that
//! nothing but an import ever wrote to it**.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crm_store::seed::{
    read_seed_record, read_watermark, scan_identity, scan_records, scan_state, PartDigest,
    Recorded, SeedCoverage, SeedParts, SeedRecord, SeedStep, SEED_VERSION, STEP_IDENTITY,
    STEP_RECORDS, STEP_STATE,
};
use crm_store::{
    read_import_mark, read_state_mark, AuthStore, Bindings, ImportMark, StandaloneStore, Store,
};

/// What the operator says about the seed: given with `--seed-label` and `--seed-dump-sha256`, absent = unknown.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SeedOptions {
    pub label: Option<String>,
    pub dump_sha256: Option<String>,
}

impl SeedOptions {
    /// A label is free text of one line; a digest is 64 hex digits (lower-cased).
    pub fn checked(
        label: Option<String>,
        dump_sha256: Option<String>,
    ) -> Result<SeedOptions, String> {
        if let Some(text) = &label {
            if text.trim().is_empty() || text.contains(['\n', '\r']) || text.len() > 200 {
                return Err("--seed-label is one line of at most 200 characters".into());
            }
        }
        let dump_sha256 = match dump_sha256 {
            None => None,
            Some(text) => {
                let lower = text.trim().to_ascii_lowercase();
                if lower.len() != 64 || !lower.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err("--seed-dump-sha256 is 64 hexadecimal digits".into());
                }
                Some(lower)
            }
        };
        Ok(SeedOptions { label, dump_sha256 })
    }
}

/// An object of `definitions.json`, as the record needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinitionObject {
    pub id: Uuid,
    pub name: String,
    pub active: bool,
}

/// The objects of the `definitions.json` in `dir`.
pub fn read_definition_objects(dir: &Path) -> Result<Vec<DefinitionObject>> {
    let path = dir.join("definitions.json");
    let text = std::fs::read(&path).with_context(|| format!("reading {}", path.display()))?;
    let document: Value =
        serde_json::from_slice(&text).with_context(|| format!("{} is not JSON", path.display()))?;
    let list = document
        .get("objects")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("{} has no `objects`", path.display()))?;
    list.iter()
        .map(|object| {
            let id = object
                .get("id")
                .and_then(Value::as_str)
                .and_then(|text| Uuid::parse_str(text).ok())
                .ok_or_else(|| anyhow!("{}: an object has no id", path.display()))?;
            let name = object
                .get("nameSingular")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow!("{}: object {id} has no nameSingular", path.display()))?
                .to_owned();
            let active = object
                .get("isActive")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            Ok(DefinitionObject { id, name, active })
        })
        .collect()
}

/// The digest of the contract files a step read: SHA-256 over the sorted relative names and the bytes of every file,
/// the directories walked.
pub fn contract_digest(base: &Path, paths: &[PathBuf]) -> Result<String> {
    fn walk(path: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
        if path.is_dir() {
            let mut children = Vec::new();
            for entry in std::fs::read_dir(path)? {
                children.push(entry?.path());
            }
            children.sort();
            for child in children {
                walk(&child, out)?;
            }
        } else {
            out.push(path.to_path_buf());
        }
        Ok(())
    }
    let mut files = Vec::new();
    for path in paths {
        walk(path, &mut files).with_context(|| format!("reading {}", path.display()))?;
    }
    let mut named: Vec<(String, PathBuf)> = files
        .into_iter()
        .map(|file| {
            let name = file
                .strip_prefix(base)
                .unwrap_or(&file)
                .to_string_lossy()
                .replace('\\', "/");
            (name, file)
        })
        .collect();
    named.sort();
    let mut digest = Sha256::new();
    for (name, file) in &named {
        let bytes = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
        digest.update(name.as_bytes());
        digest.update(b"\0");
        digest.update(bytes.len().to_string().as_bytes());
        digest.update(b"\0");
        digest.update(&bytes);
    }
    Ok(digest
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// The files the state import reads (`StateFiles::load`) and the viewer-scope file, as a digest.
pub fn state_contract_digest(eck: &Path, release: &str) -> Result<String> {
    let contract = eck.join("contract").join(release);
    contract_digest(
        eck,
        &[
            contract.join("schema/metadata.json"),
            contract.join("schema/full-selection"),
            eck.join("compat/workspace-state.json"),
            eck.join("corpus").join(release),
        ],
    )
}

/// What a step knows about itself.
pub struct StepInput<'a> {
    pub options: &'a SeedOptions,
    pub source_url: &'a str,
    pub release: &'a str,
    pub at: &'a str,
    pub objects: &'a [DefinitionObject],
    pub contract_digest: Option<String>,
}

fn coverage_of(mark: &ImportMark, objects: &[DefinitionObject]) -> SeedCoverage {
    let name_of = |id: Uuid| {
        mark.object(id)
            .map(|object| object.name.clone())
            .or_else(|| {
                objects
                    .iter()
                    .find(|object| object.id == id)
                    .map(|object| object.name.clone())
            })
            .unwrap_or_else(|| id.to_string())
    };
    let imported: BTreeSet<Uuid> = mark.objects.iter().map(|object| object.id).collect();
    let mut unreadable: Vec<String> = objects
        .iter()
        .filter(|object| object.active && !imported.contains(&object.id))
        .map(|object| object.name.clone())
        .collect();
    unreadable.sort();
    let withheld: BTreeMap<String, Vec<String>> = mark
        .objects
        .iter()
        .filter(|object| !object.withheld.is_empty())
        .map(|object| (object.name.clone(), object.withheld.clone()))
        .collect();
    let mut viewer_scoped: Vec<String> = mark.viewer_scoped.iter().map(|id| name_of(*id)).collect();
    viewer_scoped.sort();
    SeedCoverage {
        unreadable,
        withheld,
        viewer_scoped,
    }
}

async fn parts_of(store: &StandaloneStore, mark: Option<&ImportMark>) -> Result<SeedParts> {
    let objects: Vec<(Uuid, String)> = mark
        .map(|mark| {
            mark.objects
                .iter()
                .map(|object| (object.id, object.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    let records = scan_records(store, &objects).await?;
    let has_state = read_state_mark(store).await?.is_some();
    let (state, view_rows) = if has_state {
        let (state, view_rows) = scan_state(store).await?;
        (Some(state), Some(view_rows))
    } else {
        (None, None)
    };
    let identity = scan_identity(store).await?;
    Ok(SeedParts {
        records,
        state,
        view_rows,
        identity: (identity.count > 0).then_some(identity),
    })
}

/// The record at the end of an import step: the parts as the store holds them now, the coverage, the watermark, the
/// step with its time. What the operator said earlier stays unless said again.
pub async fn record_step(
    store: &StandaloneStore,
    step: &str,
    input: &StepInput<'_>,
) -> Result<SeedRecord> {
    let existing = read_seed_record(store).await?;
    let mark = read_import_mark(store).await?;
    let parts = parts_of(store, mark.as_ref()).await?;
    let coverage = mark
        .as_ref()
        .map(|mark| coverage_of(mark, input.objects))
        .unwrap_or_default();
    let watermark = read_watermark(store).await?;
    let mut steps = existing
        .as_ref()
        .map(|r| r.steps.clone())
        .unwrap_or_default();
    let entry = SeedStep {
        name: step.to_owned(),
        at: input.at.to_owned(),
        watermark,
        contract_digest: input.contract_digest.clone(),
    };
    match steps.iter_mut().find(|old| old.name == step) {
        Some(old) => *old = entry,
        None => steps.push(entry),
    }
    let record = SeedRecord {
        version: SEED_VERSION,
        label: input
            .options
            .label
            .clone()
            .or_else(|| existing.as_ref().and_then(|r| r.label.clone())),
        dump_sha256: input
            .options
            .dump_sha256
            .clone()
            .or_else(|| existing.as_ref().and_then(|r| r.dump_sha256.clone())),
        source: crate::mark::origin_of(input.source_url)?,
        release: input.release.to_owned(),
        at: input.at.to_owned(),
        parts,
        coverage,
        watermark,
        steps,
        recorded: None,
        migrations: existing.map(|r| r.migrations).unwrap_or_default(),
    };
    store.set_seed_record(&record).await?;
    Ok(record)
}

/// One line for the log.
pub fn describe_record(record: &SeedRecord) -> String {
    let records: u64 = record.parts.records.values().map(|part| part.count).sum();
    format!(
        "seed record written: {} from {} ({}), {} objects {records} records, state {}, view rows {}, identity {}; watermark records {} state {}; steps {}",
        record.label.as_deref().unwrap_or("no label"),
        record.source,
        record.release,
        record.parts.records.len(),
        count_of(&record.parts.state),
        count_of(&record.parts.view_rows),
        count_of(&record.parts.identity),
        record.watermark.records,
        record.watermark.state,
        record.steps.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")
    )
}

fn count_of(part: &Option<PartDigest>) -> String {
    part.as_ref()
        .map_or_else(|| "none".to_owned(), |part| part.count.to_string())
}

async fn one_number(store: &dyn Store, query: &str) -> Result<u64> {
    let answers = store.read(query, Bindings::new()).await?;
    Ok(answers
        .first()
        .and_then(Value::as_array)
        .and_then(|rows| rows.first())
        .and_then(|row| row.get("n"))
        .and_then(Value::as_u64)
        .unwrap_or(0))
}

/// What the store proves about its own history: that every row and every event it holds was written by an import.
/// Each check is a count read from the store; a store that fails one has been written to since (or imported twice) and
/// gets no record after the fact: it is imported again.
///
/// The record journal: as many events as rows in the marked objects' tables, every event `created` with the importer's
/// actor, one origin, sequence numbers 1 to N with N the store's own counter, every row at revision 1. The state
/// journal: only `created` events, as many as the state's entities, roots and view rows and its one control row, in
/// sequence 1 to N, the mark at revision 0 and not stale, no change recorded. The identity: no session, login token, key
/// or throttle row. A native write leaves one of these behind (an update bumps the revision, a destroy and a restore
/// leave their own events, a view write bumps the revision and leaves events of another kind, a sign-in leaves a
/// session).
pub async fn posthoc_proof(
    store: &StandaloneStore,
    mark: &ImportMark,
) -> Result<BTreeMap<String, Value>> {
    let mut proof = BTreeMap::new();
    let mut rows_total = 0u64;
    for object in &mark.objects {
        let table = crm_store::table_of(object.id);
        let rows = one_number(
            store,
            &format!("SELECT count() AS n FROM {table} GROUP ALL"),
        )
        .await?;
        if rows != object.records {
            bail!(
                "the table of {} holds {rows} rows and the import mark says {}: written to since the import",
                object.name,
                object.records
            );
        }
        let moved = one_number(
            store,
            &format!("SELECT count() AS n FROM {table} WHERE rev != 1 GROUP ALL"),
        )
        .await?;
        if moved != 0 {
            bail!(
                "{moved} rows of {} are above revision 1: updated since the import",
                object.name
            );
        }
        rows_total += rows;
    }
    let events = one_number(store, "SELECT count() AS n FROM crm_event GROUP ALL").await?;
    if events != rows_total {
        bail!("the record journal holds {events} events and the tables {rows_total} rows");
    }
    let not_created = one_number(
        store,
        "SELECT count() AS n FROM crm_event WHERE kind != 'created' OR actor.source != 'IMPORT' GROUP ALL",
    )
    .await?;
    if not_created != 0 {
        bail!("{not_created} record events are not an import's creation");
    }
    let answers = store
        .read(
            "SELECT math::min(seq) AS lo, math::max(seq) AS hi, count() AS n FROM crm_event GROUP ALL; \
             SELECT origin FROM crm_event GROUP BY origin; \
             SELECT VALUE seq FROM crm_meta:store; \
             SELECT VALUE origin FROM crm_meta:store",
            Bindings::new(),
        )
        .await?;
    let first = |index: usize| {
        answers
            .get(index)
            .and_then(Value::as_array)
            .and_then(|rows| rows.first())
    };
    let number = |value: Option<&Value>, key: &str| {
        value
            .and_then(|v| v.get(key))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    let (lo, hi, n) = (
        number(first(0), "lo"),
        number(first(0), "hi"),
        number(first(0), "n"),
    );
    let origins = answers.get(1).and_then(Value::as_array).map_or(0, Vec::len);
    let counter = first(2).and_then(Value::as_u64).unwrap_or(0);
    let store_origin = first(3).and_then(Value::as_str).unwrap_or("");
    let event_origin = first(1)
        .and_then(|row| row.get("origin"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if events > 0
        && (lo != 1 || hi != n || origins != 1 || counter != hi || event_origin != store_origin)
    {
        bail!(
            "the record journal is not one run of an importer's creations (sequence {lo}..{hi} of {n}, {origins} origins, counter {counter})"
        );
    }
    proof.insert(
        "records".into(),
        json!({"rows": rows_total, "events": events, "last_sequence": hi, "all_created_by_import": true, "revisions_all_1": true}),
    );

    if let Some(state) = read_state_mark(store).await? {
        if state.revision != 0 || state.stale.is_some() || state.change.is_some() {
            bail!(
                "the state mark is at revision {}{}: written to since the import",
                state.revision,
                if state.stale.is_some() { ", stale" } else { "" }
            );
        }
        let counted =
            one_number(store, "SELECT count() AS n FROM crm_state_event GROUP ALL").await?;
        let others = one_number(
            store,
            "SELECT count() AS n FROM crm_state_event WHERE kind != 'created' GROUP ALL",
        )
        .await?;
        let expected = state.entities + state.roots + state.view_rows + 1;
        let answers = store
            .read(
                "SELECT math::min(seq) AS lo, math::max(seq) AS hi FROM crm_state_event GROUP ALL; \
                 SELECT VALUE seq FROM crm_state_seq:current",
                Bindings::new(),
            )
            .await?;
        let row = answers
            .first()
            .and_then(Value::as_array)
            .and_then(|rows| rows.first());
        let counter = answers
            .get(1)
            .and_then(Value::as_array)
            .and_then(|rows| rows.first())
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let (lo, hi) = (number(row, "lo"), number(row, "hi"));
        if others != 0 || counted != expected || lo != 1 || hi != counted || counter != hi {
            bail!(
                "the state journal is not one import's creations ({counted} events, {others} not created, {expected} expected, sequence {lo}..{hi}, counter {counter})"
            );
        }
        proof.insert(
            "state".into(),
            json!({"events": counted, "last_sequence": hi, "revision": 0, "all_created": true,
                   "entities": state.entities, "roots": state.roots, "view_rows": state.view_rows}),
        );
    }

    for (table, what) in [
        ("crm_auth_session", "sessions"),
        ("crm_auth_login_token", "login tokens"),
        ("crm_auth_api_key", "api keys"),
        ("crm_auth_attempt", "throttle rows"),
    ] {
        let rows = one_number(
            store,
            &format!("SELECT count() AS n FROM {table} GROUP ALL"),
        )
        .await?;
        if rows != 0 {
            bail!(
                "the store holds {rows} {what}: a native sign-in or key was made after the import"
            );
        }
    }
    let users = one_number(store, "SELECT count() AS n FROM crm_auth_user GROUP ALL").await?;
    let with_password = one_number(
        store,
        "SELECT count() AS n FROM crm_auth_user WHERE data.password_hash != NULL AND data.password_hash != NONE GROUP ALL",
    )
    .await?;
    proof.insert(
        "identity".into(),
        json!({"users": users, "with_a_password": with_password, "sessions": 0, "login_tokens": 0, "api_keys": 0, "throttle_rows": 0}),
    );
    if let Some(identity) = store.read_identity_mark().await? {
        proof.insert("identity_mark_users".into(), json!(identity.users));
    }
    Ok(proof)
}

/// Records the seed of a store that has none, after the fact, when [`posthoc_proof`] holds. The record is a function of the
/// store's rows and marks and of what the operator said, so two copies of one store get one record. The steps are the
/// marks' own (`at`), each at the final watermark (every event of both journals is an import's); no contract digest (the
/// files an importer of the past read are not known).
pub async fn record_posthoc(
    store: &StandaloneStore,
    beside: &Path,
    release: Option<&str>,
    options: &SeedOptions,
    now: &str,
) -> Result<SeedRecord> {
    if read_seed_record(store).await?.is_some() {
        bail!("the store already holds a seed record: it is not recorded again");
    }
    let mark = read_import_mark(store)
        .await?
        .ok_or_else(|| anyhow!("the store has no import mark: nothing to record"))?;
    let proof = posthoc_proof(store, &mark).await?;
    let state_mark = read_state_mark(store).await?;
    let release = match (release, &state_mark) {
        (Some(release), _) => release.to_owned(),
        (None, Some(state)) => state
            .reference
            .strip_prefix("Twenty ")
            .unwrap_or(&state.reference)
            .to_owned(),
        (None, None) => bail!("--release is needed: the store holds no state mark to name it"),
    };
    let watermark = read_watermark(store).await?;
    let mut steps = vec![SeedStep {
        name: STEP_RECORDS.into(),
        at: mark.at.clone(),
        watermark,
        contract_digest: None,
    }];
    let mut at = mark.at.clone();
    if let Some(state) = &state_mark {
        steps.push(SeedStep {
            name: STEP_STATE.into(),
            at: state.at.clone(),
            watermark,
            contract_digest: None,
        });
        at = at.max(state.at.clone());
    }
    if let Some(identity) = store.read_identity_mark().await? {
        steps.push(SeedStep {
            name: STEP_IDENTITY.into(),
            at: identity.at.clone(),
            watermark,
            contract_digest: None,
        });
        at = at.max(identity.at.clone());
    }
    let objects = read_definition_objects(beside)?;
    let record = SeedRecord {
        version: SEED_VERSION,
        label: options.label.clone(),
        dump_sha256: options.dump_sha256.clone(),
        source: mark.source.clone(),
        release,
        at,
        parts: parts_of(store, Some(&mark)).await?,
        coverage: coverage_of(&mark, &objects),
        watermark,
        steps,
        recorded: Some(Recorded {
            how: "post-hoc".into(),
            at: now.to_owned(),
            proof,
        }),
        migrations: Vec::new(),
    };
    store.set_seed_record(&record).await?;
    Ok(record)
}
