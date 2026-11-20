//! Copying one object's records into the store.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use uuid::Uuid;

use crm_core::document::{canonicalize, Data};
use crm_core::metadata::{FieldType, ObjectMetadata};
use crm_store::{Bindings, Change, RecordKey, ReplaceKind, Store, StoreError, WriteBatch};

use crate::api::TwentyApi;
use crate::empty_text::find_empties;
use crate::fetch::{Pager, ReadFailure};
use crate::selection::{records_query, selection_of, Selection};

/// What happened to one object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// The server says the key may not read the object.
    NotReadable(String),
    /// The object could not be copied; the reason.
    Failed(String),
}

/// The summary line of one object.
#[derive(Debug, Clone)]
pub struct ObjectReport {
    pub object: String,
    pub outcome: Outcome,
    pub read: u64,
    pub created: u64,
    pub unchanged: u64,
    pub replaced: u64,
    pub rejected: u64,
    pub pages: u64,
    pub seconds: f64,
    /// `totalCount` of the server at the first page.
    pub api_total: Option<u64>,
    /// Fields the record API cannot show.
    pub left_out: Vec<(String, &'static str)>,
    /// Per text field that holds an empty text (`''`, not null) in the reference: how many records do (WP-052).
    pub empty_text: Vec<(String, u64)>,
    /// Text fields the API refused the question "which records hold `''`" for; they stay null.
    pub empty_text_unasked: Vec<(String, String)>,
}

impl ObjectReport {
    fn new(object: &ObjectMetadata) -> Self {
        ObjectReport {
            object: object.name_plural.clone(),
            outcome: Outcome::Done,
            read: 0,
            created: 0,
            unchanged: 0,
            replaced: 0,
            rejected: 0,
            pages: 0,
            seconds: 0.0,
            api_total: None,
            left_out: Vec::new(),
            empty_text: Vec::new(),
            empty_text_unasked: Vec::new(),
        }
    }
}

/// `rejected.jsonl`: one line per record that did not canonicalize.
pub struct Rejects {
    writer: Option<BufWriter<File>>,
}

impl Rejects {
    pub fn create(path: &Path) -> std::io::Result<Self> {
        Ok(Rejects {
            writer: Some(BufWriter::new(File::create(path)?)),
        })
    }

    /// Writes nowhere (tests, `--verify`).
    pub fn discard() -> Self {
        Rejects { writer: None }
    }

    fn push(&mut self, object: &str, id: Option<&str>, error: &str) {
        if let Some(writer) = &mut self.writer {
            let line = json!({ "object": object, "id": id, "error": error });
            // A failed write of the rejects file must not pass silently, but
            // it is not a reason to stop the copy either.
            if writeln!(writer, "{line}").is_err() {
                eprintln!("warning: cannot write to rejected.jsonl");
            }
        }
    }

    pub fn flush(&mut self) {
        if let Some(writer) = &mut self.writer {
            let _ = writer.flush();
        }
    }
}

pub struct ImportContext<'a> {
    pub api: &'a dyn TwentyApi,
    pub store: &'a dyn Store,
    pub workspace: Uuid,
    pub page: usize,
    /// The instant of the run, `YYYY-MM-DDTHH:MM:SS.ffffffZ`.
    pub at: String,
}

/// Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// An instant as the store takes it: `2026-11-18T09:30:00.000000Z`.
pub fn timestamp(at: SystemTime) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = since.as_secs() as i64;
    let (year, month, day) = civil_from_days(secs.div_euclid(86_400));
    let in_day = secs.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:06}Z",
        in_day / 3_600,
        in_day % 3_600 / 60,
        in_day % 60,
        since.subsec_micros()
    )
}

pub fn now() -> String {
    timestamp(SystemTime::now())
}

/// Removes what is not stored: a search vector, a file's signed `url`. The
/// selection does not ask for them, so this only matters to an answer that
/// carries them anyway.
pub fn drop_unstored(object: &ObjectMetadata, record: &mut Data) {
    for field in &object.fields {
        match field.field_type {
            FieldType::TsVector => {
                record.remove(&field.name);
            }
            FieldType::Files => {
                if let Some(Value::Array(items)) = record.get_mut(&field.name) {
                    for item in items {
                        if let Value::Object(item) = item {
                            item.remove("url");
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// A row as the store holds it: its data and revision.
pub struct StoredRow {
    pub data: Data,
    pub rev: u64,
}

/// The rows of `ids` that exist in the object's table.
pub async fn stored_rows(
    store: &dyn Store,
    object: Uuid,
    ids: &[String],
) -> Result<HashMap<String, StoredRow>, StoreError> {
    let mut rows = HashMap::new();
    if ids.is_empty() {
        return Ok(rows);
    }
    let mut bindings = Bindings::new();
    bindings.insert("t".into(), Value::String(crm_store::table_of(object)));
    let mut query = String::new();
    for (index, id) in ids.iter().enumerate() {
        bindings.insert(format!("i{index}"), Value::String(id.clone()));
        query.push_str(&format!(
            "SELECT {}, data, rev FROM type::record($t, $i{index});",
            crm_store::KEY_PROJECTION
        ));
    }
    let answers = store.read(&query, bindings).await?;
    for answer in answers {
        for row in answer.as_array().into_iter().flatten() {
            let id = row.get("id").and_then(Value::as_str).unwrap_or_default();
            let data = match row.get("data") {
                Some(Value::Object(data)) => data.clone(),
                _ => continue,
            };
            let rev = row.get("rev").and_then(Value::as_u64).unwrap_or(0);
            rows.insert(id.to_string(), StoredRow { data, rev });
        }
    }
    Ok(rows)
}

/// A record node of an answer, canonicalized: its id and its document, or
/// the reason it is not acceptable.
pub fn canonical_record(
    object: &ObjectMetadata,
    node: &Value,
) -> Result<(Uuid, Data), (Option<String>, String)> {
    let Value::Object(map) = node else {
        return Err((None, "the record is not an object".into()));
    };
    let shown_id = map.get("id").and_then(Value::as_str).map(str::to_string);
    let mut record = map.clone();
    drop_unstored(object, &mut record);
    let document = canonicalize(object, &record).map_err(|e| (shown_id.clone(), e.to_string()))?;
    let id = match document.get("id") {
        Some(Value::String(text)) => Uuid::parse_str(text).map_err(|_| {
            (
                shown_id.clone(),
                "the record's id is not a UUID".to_string(),
            )
        })?,
        _ => return Err((shown_id, "the record has no id".into())),
    };
    Ok((id, document))
}

/// Copies every record of one object. Never fails as a whole: what went
/// wrong is in the report's outcome.
pub async fn import_object(
    ctx: &ImportContext<'_>,
    object: &ObjectMetadata,
    rejects: &mut Rejects,
) -> ObjectReport {
    let started = Instant::now();
    let mut report = ObjectReport::new(object);
    let selection: Selection = selection_of(object);
    report.left_out = selection.left_out.clone();

    if let Err(e) = ctx.store.ensure_object(ctx.workspace, object.id).await {
        report.outcome = Outcome::Failed(format!("the store refused the table: {e}"));
        return report;
    }

    // Which records hold `''` where: the API shows `""` for that and for a null (WP-052).
    let empties = find_empties(ctx.api, object).await;
    report.empty_text = empties.counts();
    report.empty_text_unasked = empties.unasked.clone();

    let query = records_query(object, &selection, ctx.page);
    let mut pager = Pager::new(ctx.api, object, query);
    let mut seen: HashSet<Uuid> = HashSet::new();

    loop {
        let nodes = match pager.next_page().await {
            Ok(Some(nodes)) => nodes,
            Ok(None) => break,
            Err(ReadFailure::NotReadable(why)) => {
                report.outcome = Outcome::NotReadable(why);
                break;
            }
            Err(ReadFailure::Failed(why)) => {
                report.outcome = Outcome::Failed(why);
                break;
            }
        };
        report.read += nodes.len() as u64;

        // Canonicalize the page.
        let mut accepted: Vec<(Uuid, Data)> = Vec::new();
        for node in &nodes {
            match canonical_record(object, node) {
                Ok((id, mut document)) => {
                    empties.localize(id, &mut document);
                    if seen.insert(id) {
                        accepted.push((id, document));
                    } else {
                        report.rejected += 1;
                        rejects.push(
                            &object.name_singular,
                            Some(&id.to_string()),
                            "the answer holds this id twice",
                        );
                    }
                }
                Err((id, error)) => {
                    report.rejected += 1;
                    rejects.push(&object.name_singular, id.as_deref(), &error);
                }
            }
        }

        // What is there already.
        let ids: Vec<String> = accepted.iter().map(|(id, _)| id.to_string()).collect();
        let existing = match stored_rows(ctx.store, object.id, &ids).await {
            Ok(rows) => rows,
            Err(e) => {
                report.outcome = Outcome::Failed(format!("reading the store: {e}"));
                break;
            }
        };

        let mut changes = Vec::new();
        let (mut created, mut replaced, mut unchanged) = (0u64, 0u64, 0u64);
        for (id, document) in accepted {
            let key = RecordKey {
                workspace: ctx.workspace,
                object: object.id,
                id,
            };
            match existing.get(&id.to_string()) {
                None => {
                    created += 1;
                    changes.push(Change::Create {
                        key,
                        data: document,
                    });
                }
                Some(row) if row.data == document => unchanged += 1,
                Some(row) => {
                    replaced += 1;
                    changes.push(Change::Replace {
                        key,
                        data: document,
                        expect: row.rev,
                        kind: ReplaceKind::Updated,
                    });
                }
            }
        }
        if !changes.is_empty() {
            let batch = WriteBatch {
                at: ctx.at.clone(),
                actor: json!({ "source": "IMPORT" }),
                changes,
            };
            if let Err(e) = ctx.store.apply(batch).await {
                report.outcome = Outcome::Failed(format!("the store refused a batch: {e}"));
                break;
            }
        }
        report.created += created;
        report.replaced += replaced;
        report.unchanged += unchanged;
    }

    report.pages = pager.pages;
    report.api_total = pager.total;
    report.seconds = started.elapsed().as_secs_f64();
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn timestamps_have_the_stores_form() {
        assert_eq!(timestamp(UNIX_EPOCH), "1970-01-01T00:00:00.000000Z");
        // 2024-02-29 12:34:56.789012 UTC
        let at = UNIX_EPOCH + Duration::new(1_709_210_096, 789_012_000);
        assert_eq!(timestamp(at), "2024-02-29T12:34:56.789012Z");
        // 2026-11-18T09:30:00Z
        let at = UNIX_EPOCH + Duration::from_secs(1_794_994_200);
        assert_eq!(timestamp(at), "2026-11-18T09:30:00.000000Z");
        assert_eq!(now().len(), 27);
    }
}
