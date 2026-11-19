# WP-030  The record store: interface, standalone implementation, event log

Phase: 1    Depends on: WP-001    Executor: stronger worker

> Changed in part by WP-047 (2026-11-19): records moved from the one table
> `crm_record` to a table per object, after measurement. The interface, the
> event log and `apply`'s promises described here stand.

## Objective

Create `crm-store`: the one door through which CRM records are read and
written, with an implementation on an embedded SurrealDB in which every
change to a record appends its event in the same transaction.

## Read first

- `eck/docs/ARCHITECTURE.md` - decisions D2, D6, D10; section 8 (the record
  store); section 9, first two paragraphs (why a second implementation will
  send the same calls to the WMS).
- `eck/docs/WORKPLAN.md` - "SurrealQL is verified by running it" and "Rules
  that hold for every package".
- `eck/Cargo.toml`.
- The SurrealDB SDK, for its real API - do not write against it from memory.
  It is in the cargo registry after the first `cargo fetch`:
  `~/.cargo/registry/src/*/surrealdb-4.0.0/`, `surrealdb-core-4.0.0/`,
  `surrealdb-types-4.0.0/`.

Do **not** read or copy code from the WMS repository (`9eck.com`): this crate
is AGPL and that code is not.

## Deliverable

```
eck/Cargo.toml                             workspace dependencies: surrealdb, async-trait
eck/crates/crm-store/Cargo.toml
eck/crates/crm-store/src/lib.rs            the interface and its types
eck/crates/crm-store/src/key.rs            record keys and key ranges
eck/crates/crm-store/src/standalone.rs     the embedded implementation
eck/crates/crm-store/src/schema.rs         table definitions, applied at open
eck/crates/crm-store/tests/store.rs        executed tests
eck/docs/notes/surrealdb-4-observed.md     what the database was SEEN to do (see "Observations")
```

`surrealdb` is pinned to **`=4.0.0`** with features `kv-mem` and
`kv-surrealkv` - the version the WMS runs, so that a statement means the same
in both implementations. No other crate of the workspace may depend on
`surrealdb`; `crm-core` in particular stays free of it.

## Specification

### The interface

The interface is object-safe (`Arc<dyn Store>` is how the service holds it).
Reads and writes are **separate methods on purpose**: a read is a statement
written by the layer above; a write is never a statement, it is a list of
changes that the store itself turns into rows and events. That is what makes
"every change is also an event" a property of the store rather than a habit
of its callers, and it is what lets the second implementation hand writes to
the WMS's synchronised write path.

```rust
#[async_trait]
pub trait Store: Send + Sync {
    /// Run read statements. One JSON value per statement, in order.
    async fn read(&self, query: &str, bindings: Bindings) -> Result<Vec<serde_json::Value>, StoreError>;

    /// Apply every change, or none. One event per change, in the same transaction.
    async fn apply(&self, batch: WriteBatch) -> Result<Applied, StoreError>;

    /// Events of this store with `seq` greater than `after`, ascending, at most `limit`.
    async fn events_after(&self, after: u64, limit: usize) -> Result<Vec<Event>, StoreError>;

    /// This store's origin id (see "Events").
    fn origin(&self) -> &str;
}

pub type Bindings = serde_json::Map<String, serde_json::Value>;
pub type Data = serde_json::Map<String, serde_json::Value>;

pub struct RecordKey { pub workspace: Uuid, pub object: Uuid, pub id: Uuid }

pub struct WriteBatch {
    pub at: String,                 // the instant of the change, "2026-11-18T09:30:00.000000Z"
    pub actor: serde_json::Value,   // who did it; opaque to the store, copied into each event
    pub changes: Vec<Change>,
}

pub enum Change {
    /// A new row. Refused if the key exists.
    Create  { key: RecordKey, data: Data },
    /// The row's whole `data` is replaced. Refused unless the row is at revision `expect`.
    Replace { key: RecordKey, data: Data, expect: u64, kind: ReplaceKind },
    /// The row is removed. Refused unless the row is at revision `expect`.
    Remove  { key: RecordKey, expect: u64 },
}

pub enum ReplaceKind { Updated, Deleted, Restored }   // soft delete and restore are replacements

pub struct Applied {
    pub revisions: Vec<Option<u64>>,   // per change, in order: the row's new revision; None for Remove
    pub first_seq: u64,                // seq of the first event written; 0 if the batch was empty
    pub last_seq: u64,
}

pub enum EventKind { Created, Updated, Deleted, Restored, Destroyed }

pub struct Event {
    pub origin: String, pub seq: u64, pub batch: String,
    pub key: RecordKey, pub kind: EventKind,
    pub before: Option<Data>, pub after: Option<Data>,
    pub actor: serde_json::Value, pub at: String,
}

pub enum StoreError {
    Conflict(Vec<Conflict>),                       // apply refused; nothing was changed
    Invalid(String),                               // the batch itself is malformed
    Statement { index: usize, message: String },   // the database refused a read statement
    Timeout,
    Unavailable(String),
}
pub struct Conflict { pub index: usize, pub key: RecordKey, pub reason: ConflictReason }
pub enum ConflictReason { AlreadyExists, Missing, RevisionMismatch { expected: u64, found: u64 } }
```

Derive `Debug, Clone, PartialEq` on every type above (`Eq` where the fields
allow it), and `thiserror::Error` on `StoreError`.

### Rows

Two tables hold everything. Both are defined explicitly at open
(`DEFINE ... IF NOT EXISTS`), with typed top-level fields; `data`, `before`,
`after` and `actor` accept any nested content.

**`crm_record`**

| Field | Type | Content |
|---|---|---|
| record id | string | `<workspace>/<object>/<id>` - three lower-case hyphenated UUIDs joined by `/`, 110 characters |
| `workspace`, `object`, `rid` | string | the three parts, repeated as fields |
| `data` | object | the record as Twenty sees it (its own `id` included) |
| `rev` | int | 1 at creation, +1 at every replacement |

The key holds all three parts because Twenty's ids are unique per object
table only, and a client may supply the id of a record it creates: two
objects, or two workspaces, can hold the same id. A string key - not an array
- because the WMS's synchronisation addresses a row by table name and string
id.

The key is ordered on purpose: **the records of one object in one workspace
are exactly the keys in `[ "<workspace>/<object>/", "<workspace>/<object>0" )`**
(`0` is the character after `/`). `key.rs` gives `RecordKey::to_id()`,
`RecordKey::parse(&str)`, and `object_range(workspace, object) -> (String, String)`.
It also gives the SurrealQL source fragment for "all rows of one object" that
the query compiler will put after `FROM` - a range over record ids - as a
function returning text and bindings. Find the form SurrealDB 4.0 accepts by
running it. If a record-id range cannot take bound parameters, the two key
strings may be written into the statement text: they are built from `Uuid`
values, which cannot carry anything but hex digits and hyphens. Nothing else
may ever be formatted into a statement.

**`crm_event`**

| Field | Type | Content |
|---|---|---|
| record id | string | `<origin>/<seq as 20 decimal digits, zero-padded>` |
| `origin` | string | the store's origin id |
| `seq` | int | strictly increasing within one origin, starting at 1 |
| `batch` | string | a UUID shared by all events of one `apply` |
| `workspace`, `object`, `rid` | string | the record's key parts |
| `kind` | string | `created`, `updated`, `deleted`, `restored`, `destroyed` |
| `before`, `after` | object or null | the row's `data` before and after |
| `actor` | any | from the batch |
| `at` | string | from the batch |

**`crm_meta`** - one row, `crm_meta:store`: `origin` (a UUID generated when
the store is first opened), `schema` (the integer `1`), `seq` (the last event
sequence number given out). Opening a store whose `schema` is greater than
the code knows is `StoreError::Unavailable`.

### `apply`

1. Validate before touching the database, `StoreError::Invalid` otherwise:
   `at` is exactly 27 characters of the form `YYYY-MM-DDTHH:MM:SS.ffffffZ`
   (UTC, six fractional digits - Postgres keeps microseconds, and so do we); no
   key occurs twice in the batch; `expect` is at least 1.
2. An empty batch succeeds, writes nothing, and returns `first_seq` and
   `last_seq` of 0.
3. In **one transaction**: check every change against the current rows; if
   any check fails, change nothing and return `Conflict` listing **every**
   failing change (not only the first). Otherwise write all rows, write one
   event per change in the order of `changes` with consecutive `seq`, and
   advance `crm_meta:store.seq`.
   - `Create` -> event `created`, `before` null, `after` = data, `rev` 1.
   - `Replace` -> event named by `kind`, `before` = the row's data as read in
     this transaction, `after` = data, `rev` + 1. The store does not look
     inside `data` and does not check that `kind` matches it.
   - `Remove` -> event `destroyed`, `before` = the row's data, `after` null;
     the row is gone.
4. The event's `before` comes from the transaction's own read, never from the
   caller.
5. `seq` order is commit order. A reader that has seen `seq` N must never
   later find a new event with `seq` below N. One process owns a standalone
   store, so serialising `apply` calls inside the implementation is
   acceptable; say in the report how the guarantee is kept.
6. A failure of the database in mid-batch leaves neither rows nor events.

How the transaction is expressed - one multi-statement query, or the SDK's
own transaction calls if 4.0.0 has them - is yours to choose after reading
the SDK. A batch of 1,000 changes must work.

### `read`

Runs the statements as given, with the bindings, and returns each statement's
result converted to JSON. A statement the database refuses is
`StoreError::Statement` with the statement's index. `read` gives no snapshot
across statements.

`read` must not be relied on for writing, and callers will only pass
`SELECT`s. **Do not try to enforce that by inspecting the statement text** -
a text check is not a boundary. Whether a session of the embedded engine can
be made read-only by the database itself is the subject of a separate
experiment (WP-045); leave a clearly marked place for its result.

Results are JSON. Record ids inside results must arrive as plain strings (the
key string), never as a database-specific structure - decide once how
(`record::id(id)` in the projection is the known way) and expose the
projection fragment from `key.rs` beside the range fragment.

### Opening

```rust
impl StandaloneStore {
    pub async fn open(path: &Path, options: Options) -> Result<Self, StoreError>;   // a file on disk
    pub async fn in_memory(options: Options) -> Result<Self, StoreError>;           // tests
}
pub struct Options { pub query_timeout: Duration }   // default 30 s
```

Namespace `eck`, database `crm`. Opening applies the definitions and creates
`crm_meta:store` if absent; opening an existing store changes nothing and
keeps its `origin` and `seq`. A read that exceeds `query_timeout` is
`StoreError::Timeout`.

## Observations

`eck/docs/notes/surrealdb-4-observed.md` records what the tests **showed**,
one line each, each naming the test that shows it. The layers above will be
written from this file, so write down what happened even where it is
inconvenient, and do not "fix" it in the store. At least:

1. JSON `null` inside `data` - is it still `null` after a round trip, or gone?
   And a key that was never written - how does a `SELECT` of it differ from a
   key holding `null`?
2. Key order of a nested object after a round trip.
3. Numbers: `0`, `1`, `-1`, `1.0`, `2.5`, `1e21`, `9007199254740993`,
   `0.1` - what comes back, as JSON text.
4. Strings that look like something else come back as the same strings:
   `"2026-11-18T09:30:00.000Z"`, `"person:abc"`,
   `"20202020-0000-4000-8000-000000000001"`, `"1"`, `""`, a string with a
   backtick, with `⟩`, with a NUL-free control character, and a 1 MB string.
5. An empty array and an empty object inside `data`.
6. `ORDER BY` on a field of `data` that is `null` in some rows and a string in
   others: where the nulls sort, ascending and descending.
7. Comparing a string field with `<` / `>` against a string binding: is the
   order byte order? (`"B" < "a"`, `"é"` against `"z"`.)
8. A range over record ids returns exactly one object's rows, in key order,
   with rows of a neighbouring object and of another workspace present.

## Acceptance

From `eck/`, with `CARGO_BUILD_JOBS=2` (the database crate is large; expect a
first build of many minutes):

```
cargo test -p crm-store
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
bash scripts/check-fork-diff.sh
cargo tree -p crm-core | grep -c surrealdb      # must print 0
```

Tests run against `in_memory()` unless they say otherwise, and cover at least:

| # | Test | Asserts |
|---|---|---|
| 1 | create and read back | row fields, `rev` 1, one `created` event with `before` null and `after` equal to the data |
| 2 | replace | `rev` 2; event `updated` whose `before` is the first data and `after` the second; `Deleted` and `Restored` produce those kinds |
| 3 | remove | row gone; event `destroyed` with `before` and null `after` |
| 4 | create twice | second is `Conflict` / `AlreadyExists`; still one row, one event |
| 5 | stale revision | `Replace` with `expect` 1 on a row at revision 2 is `RevisionMismatch { expected: 1, found: 2 }`; row and event count unchanged |
| 6 | missing | `Replace` and `Remove` of an absent key are `Missing` |
| 7 | all or nothing | a batch of three changes whose third conflicts changes nothing: no row, no event, `seq` not advanced |
| 8 | every conflict is reported | a batch with two failing changes returns both, with their indexes |
| 9 | same id elsewhere | one record id under two objects and under two workspaces: three rows, independent |
| 10 | sequence | three batches of 1, 3 and 2 changes give `seq` 1..=6 in change order; events of one batch share `batch`, different batches differ; `events_after(2, 3)` returns 3, 4, 5 |
| 11 | concurrency | 50 `apply` calls of one change each, run concurrently, all succeed; `seq` is 1..=50 with no gap and no duplicate |
| 12 | large batch | 1,000 creates in one batch succeed; 1,000 events |
| 13 | invalid batches | duplicate key, bad `at`, `expect` 0 are `Invalid`, and nothing is written |
| 14 | reopen | with `open()` on a temporary directory: write, drop the store, open again - rows, events, `origin` and `seq` are kept, and the next event continues the sequence |
| 15 | range | observation 8 |
| 16 | refused statement | `read` of two statements whose second is malformed gives `Statement { index: 1, .. }` |
| 17 | timeout | with `query_timeout` of 100 ms, a statement that sleeps 500 ms is `Timeout` |
| 18 | observations 1-7 | one test each; they assert what was observed, so that a new database version that behaves differently fails them |

If something in this package cannot be done as written - the SDK lacks a
call, the database behaves otherwise - do not work around it silently: do
what can be done, mark the test `#[ignore]` with the reason, and put it first
in the report.

## Out of scope

The implementation that talks to the WMS. Indexes of any kind (WP-043
measures first). Anything that looks inside `data`: field types, validation,
`updatedAt`, soft-delete rules. Permissions. Retention or compaction of the
event log. Full-text or vector search. Live queries.
