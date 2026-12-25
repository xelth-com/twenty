//! The seed record (WP-071 stage 2b-2a): what a store says about the import it started from, so that a later
//! migration of the store can tell the rows an import wrote from the rows a workspace wrote after it.
//!
//! One row of its own, `crm_seed:current`, written by every import step ([`Store::set_seed_record`]) and read with
//! [`read_seed_record`]. It holds the seed's label and the dump's digest (both given by the operator, absent =
//! unknown), the source, the release, the digest of the contract files the importer used, the time, per part a
//! count and digests over the sorted ids (records per object, state entities and roots, view rows, identity), the
//! coverage (objects the key could not read, fields withheld from it, viewer-scoped objects), and the **watermark**:
//! the last event sequence of each journal at the end of the step, so an event with a later sequence is native.
//!
//! The record is a function of the store's rows and of what the operator said; it carries no secret, no hash of a
//! credential and no row.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{object_source, Bindings, Store, StoreError};

/// The version of the record's JSON form.
pub const SEED_VERSION: u64 = 1;

/// The import steps a record is updated by, in the order of the base procedure.
pub const STEP_RECORDS: &str = "records";
pub const STEP_STATE: &str = "state";
pub const STEP_IDENTITY: &str = "identity";
pub const STEP_SET_PASSWORD: &str = "set-password";

/// A migration is written into the output first as `in_progress` and marked `complete` as the very last write before the
/// output is given its name; a gateway refuses at start a store whose last migration is not complete. A record with no
/// state (made before there was one) is complete.
pub const MIGRATION_IN_PROGRESS: &str = "in_progress";
pub const MIGRATION_COMPLETE: &str = "complete";

fn complete_by_default() -> String {
    MIGRATION_COMPLETE.to_owned()
}

/// Rows read per statement when a table is scanned.
const SCAN_PAGE: u64 = 1000;

/// A count and two digests: of the sorted ids, and of the sorted ids with the stored content (absent where the
/// content is not comparable between two imports, as a password hash is not).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PartDigest {
    pub count: u64,
    pub ids: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SeedParts {
    /// Per object, by its singular name.
    pub records: BTreeMap<String, PartDigest>,
    /// The entities and the roots of the workspace state (not the view rows).
    pub state: Option<PartDigest>,
    pub view_rows: Option<PartDigest>,
    /// The users and the memberships (ids only).
    pub identity: Option<PartDigest>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SeedCoverage {
    /// Active objects the importing key could not read (no table of rows was imported), sorted.
    pub unreadable: Vec<String>,
    /// Per object, the keys the key was not allowed to see, sorted.
    pub withheld: BTreeMap<String, Vec<String>>,
    /// Objects whose rows depend on who asks, sorted.
    pub viewer_scoped: Vec<String>,
}

/// The last event sequence of each journal: `records` is `crm_event`, `state` is `crm_state_event`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Watermark {
    pub records: u64,
    pub state: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeedStep {
    pub name: String,
    pub at: String,
    pub watermark: Watermark,
    /// The digest of the contract files the step read, absent where it read none.
    #[serde(default)]
    pub contract_digest: Option<String>,
}

/// How a record that no import wrote was made: after the fact, from what the store holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recorded {
    pub how: String,
    pub at: String,
    /// What the proof read and what it found: counts and names only.
    pub proof: BTreeMap<String, Value>,
}

/// One migration of the store (`crm-migrate`): the journals' batches it wrote are named here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Migration {
    pub at: String,
    pub from_release: String,
    pub to_release: String,
    /// The seed the store started from (its label, `unknown` where it had none).
    pub from_seed: String,
    /// The state events of the migration's batch, `first` to `last` (0, 0 when it wrote none).
    pub state_events: (u64, u64),
    /// The record events the migration wrote: none, by decision (the migration changes the stored shape of the
    /// rows of the types the release touches, not the workspace's data).
    pub record_events: u64,
    /// `in_progress` while the output is being built, `complete` once everything else is written.
    #[serde(default = "complete_by_default")]
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeedRecord {
    pub version: u64,
    pub label: Option<String>,
    pub dump_sha256: Option<String>,
    /// The origin (scheme, host, port) of the source's URL.
    pub source: String,
    pub release: String,
    /// The instant of the last step.
    pub at: String,
    pub parts: SeedParts,
    pub coverage: SeedCoverage,
    /// The watermark at the end of the last step.
    pub watermark: Watermark,
    pub steps: Vec<SeedStep>,
    #[serde(default)]
    pub recorded: Option<Recorded>,
    #[serde(default)]
    pub migrations: Vec<Migration>,
}

impl SeedRecord {
    /// The last migration of the store when it did not finish: the store is not to be served.
    pub fn unfinished_migration(&self) -> Option<&Migration> {
        self.migrations
            .last()
            .filter(|migration| migration.state != MIGRATION_COMPLETE)
    }

    /// The JSON form stored.
    pub fn to_data(&self) -> crate::Data {
        match serde_json::to_value(self) {
            Ok(Value::Object(map)) => map,
            // a struct of plain fields always serialises to an object
            _ => crate::Data::new(),
        }
    }

    /// The inverse of [`SeedRecord::to_data`]; a form of another version is an error that says so.
    pub fn from_data(data: &crate::Data) -> Result<SeedRecord, String> {
        let version = data.get("version").and_then(Value::as_u64);
        if version != Some(SEED_VERSION) {
            return Err(format!(
                "the seed record has version {version:?}; this code reads version {SEED_VERSION}"
            ));
        }
        serde_json::from_value(Value::Object(data.clone()))
            .map_err(|e| format!("the seed record is not readable: {e}"))
    }

    /// The import's own steps, its instant and its watermark. A password set later moves the last two, and is no import.
    fn imported(&self) -> (Vec<&SeedStep>, &str, &Watermark) {
        let steps: Vec<&SeedStep> = self
            .steps
            .iter()
            .filter(|step| step.name != STEP_SET_PASSWORD)
            .collect();
        let last = steps
            .iter()
            .max_by_key(|step| &step.at)
            .filter(|_| steps.len() < self.steps.len());
        let (at, watermark) = match last {
            Some(step) => (step.at.as_str(), &step.watermark),
            None => (self.at.as_str(), &self.watermark),
        };
        (steps, at, watermark)
    }

    /// Whether `other` records the same seed: everything an import wrote, nothing a recording, a migration or
    /// `set-password` added. The error names the first part that differs.
    pub fn same_seed(&self, other: &SeedRecord) -> Result<(), String> {
        let (steps, at, watermark) = self.imported();
        let (other_steps, other_at, other_watermark) = other.imported();
        let checks: [(&str, bool); 9] = [
            ("label", self.label == other.label),
            ("dump digest", self.dump_sha256 == other.dump_sha256),
            ("source", self.source == other.source),
            ("release", self.release == other.release),
            ("time", at == other_at),
            ("parts", self.parts == other.parts),
            ("coverage", self.coverage == other.coverage),
            ("watermark", watermark == other_watermark),
            ("steps", steps == other_steps),
        ];
        match checks.iter().find(|(_, same)| !same) {
            None => Ok(()),
            Some((what, _)) => Err(format!("the seed's {what} differs")),
        }
    }

    /// The step of this name, if the record has one.
    pub fn step(&self, name: &str) -> Option<&SeedStep> {
        self.steps.iter().find(|step| step.name == name)
    }
}

/// The record of a store, or `None` when it has none (it was never imported into by a version that writes one).
pub async fn read_seed_record(store: &dyn Store) -> Result<Option<SeedRecord>, StoreError> {
    let results = store
        .read("SELECT data FROM crm_seed:current", Bindings::new())
        .await?;
    let Some(row) = results
        .first()
        .and_then(Value::as_array)
        .and_then(|rows| rows.first())
    else {
        return Ok(None);
    };
    let Some(Value::Object(data)) = row.get("data") else {
        return Err(StoreError::Unavailable(
            "the seed record row has no `data` object".into(),
        ));
    };
    SeedRecord::from_data(data)
        .map(Some)
        .map_err(StoreError::Unavailable)
}

/// A JSON value as text with every object's keys sorted, so that two stores that hold the same value digest the same.
pub fn canonical_text(value: &Value) -> String {
    fn sorted(value: &Value) -> Value {
        match value {
            Value::Object(map) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                Value::Object(
                    keys.into_iter()
                        .filter_map(|key| map.get(key).map(|inner| (key.clone(), sorted(inner))))
                        .collect(),
                )
            }
            Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
            other => other.clone(),
        }
    }
    sorted(value).to_string()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Collects (id, content) pairs and digests them in the order of the ids.
#[derive(Default)]
pub struct Digester {
    rows: Vec<(String, String)>,
}

impl Digester {
    pub fn push(&mut self, id: impl Into<String>, content: impl Into<String>) {
        self.rows.push((id.into(), content.into()));
    }

    /// The count and the digests; with `content` false the content digest is absent.
    pub fn finish(mut self, content: bool) -> PartDigest {
        self.rows.sort();
        let mut ids = Sha256::new();
        let mut contents = Sha256::new();
        for (id, text) in &self.rows {
            ids.update(id.as_bytes());
            ids.update(b"\n");
            contents.update(id.as_bytes());
            contents.update(b"\t");
            contents.update(text.as_bytes());
            contents.update(b"\n");
        }
        PartDigest {
            count: self.rows.len() as u64,
            ids: hex(&ids.finalize()),
            content: content.then(|| hex(&contents.finalize())),
        }
    }
}

fn rows_of(result: Option<&Value>) -> Vec<&Value> {
    result
        .and_then(Value::as_array)
        .map(|rows| rows.iter().collect())
        .unwrap_or_default()
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Per object, the count and the digests of its table: ids and `rev` and `data` (the records the objects of the
/// import mark name). The tables must be defined.
pub async fn scan_records(
    store: &dyn Store,
    objects: &[(Uuid, String)],
) -> Result<BTreeMap<String, PartDigest>, StoreError> {
    let mut out = BTreeMap::new();
    for (id, name) in objects {
        let (source, source_bindings) = object_source(*id);
        let mut digester = Digester::default();
        let mut start = 0u64;
        loop {
            let mut bindings: Bindings = source_bindings.clone();
            bindings.insert("crm_n".into(), Value::from(SCAN_PAGE));
            bindings.insert("crm_s".into(), Value::from(start));
            let answers = store
                .read(
                    &format!(
                        "SELECT record::id(id) AS id, workspace, data FROM {source} \
                         LIMIT $crm_n START $crm_s"
                    ),
                    bindings,
                )
                .await?;
            let rows = rows_of(answers.first());
            if rows.is_empty() {
                break;
            }
            for row in &rows {
                let data = row.get("data").cloned().unwrap_or(Value::Null);
                digester.push(
                    text(row, "id"),
                    format!("{}\t{}", text(row, "workspace"), canonical_text(&data)),
                );
            }
            start += rows.len() as u64;
        }
        out.insert(name.clone(), digester.finish(true));
    }
    Ok(out)
}

/// The state entities and roots (and the texts of other locales, where there are any) as one part, and the view rows as another.
pub async fn scan_state(store: &dyn Store) -> Result<(PartDigest, PartDigest), StoreError> {
    let answers = store
        .read(
            "SELECT type_name, entity_id, doc FROM crm_state_entity; \
             SELECT field, args, top FROM crm_state_root; \
             SELECT kind, row_id, ord, text FROM crm_state_view_row; \
             SELECT locale, text FROM crm_state_locale",
            Bindings::new(),
        )
        .await?;
    let mut state = Digester::default();
    for row in rows_of(answers.first()) {
        state.push(
            format!(
                "entity/{}/{}",
                text(row, "type_name"),
                text(row, "entity_id")
            ),
            text(row, "doc"),
        );
    }
    for row in rows_of(answers.get(1)) {
        state.push(
            format!("root/{}({})", text(row, "field"), text(row, "args")),
            text(row, "top"),
        );
    }
    for row in rows_of(answers.get(3)) {
        state.push(format!("locale/{}", text(row, "locale")), text(row, "text"));
    }
    let mut view_rows = Digester::default();
    for row in rows_of(answers.get(2)) {
        let ord = row.get("ord").and_then(Value::as_u64).unwrap_or(0);
        view_rows.push(
            format!("{}/{}", text(row, "kind"), text(row, "row_id")),
            format!("{ord}\t{}", text(row, "text")),
        );
    }
    Ok((state.finish(true), view_rows.finish(true)))
}

/// The users and the memberships, by id only: a password hash differs between two imports of one dump.
pub async fn scan_identity(store: &dyn Store) -> Result<PartDigest, StoreError> {
    let answers = store
        .read(
            "SELECT record::id(id) AS id FROM crm_auth_user; \
             SELECT record::id(id) AS id FROM crm_auth_membership",
            Bindings::new(),
        )
        .await?;
    let mut digester = Digester::default();
    for row in rows_of(answers.first()) {
        digester.push(format!("user/{}", text(row, "id")), "");
    }
    for row in rows_of(answers.get(1)) {
        digester.push(format!("membership/{}", text(row, "id")), "");
    }
    Ok(digester.finish(false))
}

/// The last event sequence of each journal now.
pub async fn read_watermark(store: &dyn Store) -> Result<Watermark, StoreError> {
    let answers = store
        .read(
            "SELECT VALUE seq FROM crm_meta:store; SELECT VALUE seq FROM crm_state_seq:current",
            Bindings::new(),
        )
        .await?;
    let first = |index: usize| {
        rows_of(answers.get(index))
            .first()
            .and_then(|value| value.as_u64())
            .unwrap_or(0)
    };
    Ok(Watermark {
        records: first(0),
        state: first(1),
    })
}

/// A step that changes none of the parts (`eck-crm user set-password`) updates the record it finds: the step's name and
/// time and the watermark. A store with no record stays without one. Returns whether a record was updated.
pub async fn note_step(store: &dyn Store, name: &str, at: &str) -> Result<bool, StoreError> {
    let Some(mut record) = read_seed_record(store).await? else {
        return Ok(false);
    };
    let watermark = read_watermark(store).await?;
    let step = SeedStep {
        name: name.to_owned(),
        at: at.to_owned(),
        watermark,
        contract_digest: None,
    };
    match record.steps.iter_mut().find(|old| old.name == name) {
        Some(old) => *old = step,
        None => record.steps.push(step),
    }
    record.watermark = watermark;
    record.at = at.to_owned();
    store.set_seed_record(&record).await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn record() -> SeedRecord {
        SeedRecord {
            version: SEED_VERSION,
            label: Some("dump of 2026-12-02".into()),
            dump_sha256: None,
            source: "http://127.0.0.1:3431".into(),
            release: "v2.59.3".into(),
            at: "2026-12-02T18:00:00.000000Z".into(),
            parts: SeedParts {
                records: BTreeMap::from([(
                    "person".into(),
                    PartDigest {
                        count: 2,
                        ids: "aa".into(),
                        content: Some("bb".into()),
                    },
                )]),
                state: None,
                view_rows: None,
                identity: None,
            },
            coverage: SeedCoverage::default(),
            watermark: Watermark {
                records: 2,
                state: 0,
            },
            steps: vec![SeedStep {
                name: STEP_RECORDS.into(),
                at: "2026-12-02T18:00:00.000000Z".into(),
                watermark: Watermark {
                    records: 2,
                    state: 0,
                },
                contract_digest: None,
            }],
            recorded: None,
            migrations: Vec::new(),
        }
    }

    #[test]
    fn a_record_round_trips_and_a_form_of_another_version_is_refused() {
        let record = record();
        assert_eq!(SeedRecord::from_data(&record.to_data()).unwrap(), record);
        let mut data = record.to_data();
        data.insert("version".into(), json!(2));
        assert!(SeedRecord::from_data(&data)
            .unwrap_err()
            .contains("version"));
    }

    #[test]
    fn only_a_last_migration_that_is_not_complete_is_unfinished_and_an_old_entry_is_complete() {
        let entry = |state: &str| Migration {
            at: "2026-12-03T10:00:00.000000Z".into(),
            from_release: "v2.59.3".into(),
            to_release: "v2.65.1".into(),
            from_seed: "dump".into(),
            state_events: (1, 2),
            record_events: 0,
            state: state.into(),
        };
        let mut seed = record();
        assert!(
            seed.unfinished_migration().is_none(),
            "a fresh import has no migration"
        );
        seed.migrations.push(entry(MIGRATION_IN_PROGRESS));
        assert_eq!(
            seed.unfinished_migration().map(|m| m.state.as_str()),
            Some(MIGRATION_IN_PROGRESS)
        );
        seed.migrations.last_mut().unwrap().state = MIGRATION_COMPLETE.into();
        assert!(seed.unfinished_migration().is_none());
        // only the last one counts: an earlier unfinished entry was followed by a complete migration
        seed.migrations.insert(0, entry(MIGRATION_IN_PROGRESS));
        assert!(seed.unfinished_migration().is_none());
        // an entry written before a migration had a state is complete
        let mut data = record().to_data();
        let mut old = serde_json::to_value(entry(MIGRATION_COMPLETE)).unwrap();
        old.as_object_mut().unwrap().remove("state");
        data.insert("migrations".into(), json!([old]));
        let read = SeedRecord::from_data(&data).unwrap();
        assert_eq!(read.migrations[0].state, MIGRATION_COMPLETE);
        assert!(read.unfinished_migration().is_none());
    }

    #[test]
    fn the_same_seed_ignores_the_recording_and_names_what_differs() {
        let one = record();
        let mut two = record();
        two.recorded = Some(Recorded {
            how: "post-hoc".into(),
            at: "2026-12-03T00:00:00.000000Z".into(),
            proof: BTreeMap::new(),
        });
        assert!(one.same_seed(&two).is_ok());
        two.watermark.records = 3;
        assert_eq!(
            one.same_seed(&two).unwrap_err(),
            "the seed's watermark differs"
        );
        let mut three = record();
        three.dump_sha256 = Some("ab".repeat(32));
        assert_eq!(
            one.same_seed(&three).unwrap_err(),
            "the seed's dump digest differs"
        );
    }

    #[test]
    fn a_password_set_after_the_import_leaves_the_seed_the_same() {
        let step = |name: &str, at: &str, records| SeedStep {
            name: name.into(),
            at: at.into(),
            watermark: Watermark { records, state: 0 },
            contract_digest: None,
        };
        let mut seed = record();
        seed.steps = vec![
            step(STEP_RECORDS, "2026-12-02T17:00:00.000000Z", 4),
            step(STEP_IDENTITY, "2026-12-02T18:00:00.000000Z", 4),
        ];
        seed.at = "2026-12-02T18:00:00.000000Z".into();
        seed.watermark.records = 4;
        let mut live = seed.clone();
        let later = "2026-12-09T09:00:00.000000Z";
        live.steps.push(step(STEP_SET_PASSWORD, later, 9));
        live.at = later.into();
        live.watermark.records = 9;
        assert_eq!(live.same_seed(&seed), Ok(()));
        assert_eq!(seed.same_seed(&live), Ok(()));
        // an import after it is another seed
        live.steps[0].at = "2026-12-08T09:00:00.000000Z".into();
        assert_eq!(
            live.same_seed(&seed).unwrap_err(),
            "the seed's time differs"
        );
    }

    #[test]
    fn a_digest_does_not_depend_on_the_order_the_rows_come_in_nor_on_the_key_order() {
        let mut a = Digester::default();
        a.push("2", canonical_text(&json!({"b": 1, "a": 2})));
        a.push("1", canonical_text(&json!({"x": [1, {"d": 1, "c": 2}]})));
        let mut b = Digester::default();
        b.push("1", canonical_text(&json!({"x": [1, {"c": 2, "d": 1}]})));
        b.push("2", canonical_text(&json!({"a": 2, "b": 1})));
        assert_eq!(a.finish(true), b.finish(true));
        let mut c = Digester::default();
        c.push("1", "x");
        let digest = c.finish(false);
        assert_eq!(digest.count, 1);
        assert!(digest.content.is_none());
    }
}
