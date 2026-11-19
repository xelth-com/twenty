//! What the benchmark needs of a layout beyond `Store::read`: definitions,
//! creating rows, replacing a row - the one table (`OneTableStore`, the
//! frozen writer of that layout, through `Store::apply` and its `define` door)
//! and layout D (`PerStore`, through its own `apply_on`). And the write measurements, written once for both.

use std::time::Instant;

use async_trait::async_trait;
use crm_store::{Change, Data, RecordKey, ReplaceKind, Store, WriteBatch};
use serde_json::{json, Value};

use crate::generate::{table_of, NOW};
use crate::onetable::{OneTableStore, ToId};
use crate::perobject::PerStore;
use crate::queries::bind_one;
use crate::run::stats;

#[async_trait]
pub trait Bench: Store {
    /// Definition statements on the writing session.
    async fn ddl(&self, statements: &str) -> Result<(), String>;
    /// Creates rows (all of one object) in one batch. `events`: with each
    /// change's event; the one table always writes them.
    async fn create(&self, rows: Vec<(RecordKey, Data)>, events: bool) -> Result<(), String>;
    /// Reads a row, changes `status`, `jobTitle` and `updatedAt`, replaces it
    /// at its revision. Returns the milliseconds of the replace alone.
    async fn replace(&self, key: RecordKey, n: usize, events: bool) -> Result<f64, String>;
}

fn batch(changes: Vec<Change>) -> WriteBatch {
    WriteBatch {
        at: NOW.to_string(),
        actor: json!({"source": "crm-bench"}),
        changes,
    }
}

const STATUSES: [&str; 3] = ["NEW", "CONTACTED", "QUALIFIED"];

/// The replacement of a row read as JSON: the revision and the new data.
fn changed(out: &[Value], n: usize) -> Result<(u64, Data), String> {
    let row = out
        .first()
        .and_then(|r| r.as_array())
        .and_then(|a| a.first())
        .ok_or("the row to replace is missing")?;
    let rev = row["rev"].as_u64().ok_or("no rev")?;
    let mut data: Data = row["data"].as_object().cloned().ok_or("no data")?;
    data.insert("status".into(), json!(STATUSES[(n + 1) % 3]));
    data.insert("jobTitle".into(), json!(format!("Replaced {n}")));
    data.insert("updatedAt".into(), json!(NOW));
    Ok((rev, data))
}

#[async_trait]
impl Bench for OneTableStore {
    async fn ddl(&self, statements: &str) -> Result<(), String> {
        self.define(statements)
            .await
            .map_err(|e| format!("`{statements}` failed: {e}"))
    }

    async fn create(&self, rows: Vec<(RecordKey, Data)>, _events: bool) -> Result<(), String> {
        let changes = rows
            .into_iter()
            .map(|(key, data)| Change::Create { key, data })
            .collect();
        self.apply(batch(changes))
            .await
            .map(|_| ())
            .map_err(|e| format!("create failed: {e}"))
    }

    async fn replace(&self, key: RecordKey, n: usize, _events: bool) -> Result<f64, String> {
        let out = self
            .read(
                "SELECT rev, data FROM type::record('crm_record', $k)",
                bind_one("k", json!(key.to_id())),
            )
            .await
            .map_err(|e| format!("read before replace failed: {e}"))?;
        let (rev, data) = changed(&out, n)?;
        let started = Instant::now();
        self.apply(batch(vec![Change::Replace {
            key,
            data,
            expect: rev,
            kind: ReplaceKind::Updated,
        }]))
        .await
        .map_err(|e| format!("replace failed: {e}"))?;
        Ok(started.elapsed().as_secs_f64() * 1000.0)
    }
}

#[async_trait]
impl Bench for PerStore {
    async fn ddl(&self, statements: &str) -> Result<(), String> {
        PerStore::ddl(self, statements)
            .await
            .map_err(|e| format!("`{statements}` failed: {e}"))
    }

    async fn create(&self, rows: Vec<(RecordKey, Data)>, events: bool) -> Result<(), String> {
        let changes = rows
            .into_iter()
            .map(|(key, data)| Change::Create { key, data })
            .collect();
        self.apply_on(batch(changes), events)
            .await
            .map(|_| ())
            .map_err(|e| format!("create failed: {e}"))
    }

    async fn replace(&self, key: RecordKey, n: usize, events: bool) -> Result<f64, String> {
        let table = table_of(key.object);
        let out = self
            .read(
                &format!("SELECT rev, data FROM type::record('{table}', $k)"),
                bind_one("k", json!(key.id.to_string())),
            )
            .await
            .map_err(|e| format!("read before replace failed: {e}"))?;
        let (rev, data) = changed(&out, n)?;
        let started = Instant::now();
        self.apply_on(
            batch(vec![Change::Replace {
                key,
                data,
                expect: rev,
                kind: ReplaceKind::Updated,
            }]),
            events,
        )
        .await
        .map_err(|e| format!("replace failed: {e}"))?;
        Ok(started.elapsed().as_secs_f64() * 1000.0)
    }
}

/// The row factory of a write benchmark: the next id, a status name.
pub type Maker = fn(u64, &str) -> (RecordKey, Data);

/// Query 13: `runs` creates of one record (5 untimed first), `runs` replaces
/// of the records just created (a read, then the replace; both timings), and
/// `runs` batches of 60 creates (3 untimed first).
pub async fn measure_writes(
    store: &dyn Bench,
    next_write: &mut u64,
    runs: usize,
    make: Maker,
    events: bool,
) -> Result<Value, String> {
    let mut keys = Vec::with_capacity(runs);
    let mut create = Vec::with_capacity(runs);
    for i in 0..runs + 5 {
        let (key, data) = make(*next_write, STATUSES[i % 3]);
        *next_write += 1;
        let started = Instant::now();
        store.create(vec![(key, data)], events).await?;
        if i >= 5 {
            create.push(started.elapsed().as_secs_f64() * 1000.0);
            keys.push(key);
        }
    }
    let mut replace = Vec::with_capacity(runs);
    let mut read_replace = Vec::with_capacity(runs);
    for (i, key) in keys.iter().enumerate() {
        let started = Instant::now();
        let apply_ms = store.replace(*key, i, events).await?;
        replace.push(apply_ms);
        read_replace.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    let mut sixty = Vec::with_capacity(runs);
    for i in 0..runs + 3 {
        let rows: Vec<(RecordKey, Data)> = (0..60)
            .map(|j| {
                let row = make(*next_write, STATUSES[j % 3]);
                *next_write += 1;
                row
            })
            .collect();
        let started = Instant::now();
        store.create(rows, events).await?;
        if i >= 3 {
            sixty.push(started.elapsed().as_secs_f64() * 1000.0);
        }
    }
    Ok(json!({
        "events": events,
        "create_one": stats(&mut create),
        "replace_one": stats(&mut replace),
        "read_and_replace": stats(&mut read_replace),
        "create_60": stats(&mut sixty),
        "next_write": *next_write,
    }))
}

/// The cost of a create on a small other object (`runs` creates, 5 untimed
/// first), while the indexes of `person` exist.
pub async fn measure_small_create(
    store: &dyn Bench,
    next_write: &mut u64,
    runs: usize,
    events: bool,
) -> Result<Value, String> {
    let mut times = Vec::with_capacity(runs);
    for i in 0..runs + 5 {
        let row = crate::generate::small_other_row(*next_write);
        *next_write += 1;
        let started = Instant::now();
        store.create(vec![row], events).await?;
        if i >= 5 {
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
    }
    Ok(stats(&mut times))
}
