# SurrealDB 4.0.0: what it was SEEN to do

Every line below is something a test showed, run against the embedded engine
(`kv-mem`, and `kv-surrealkv` where noted) of `surrealdb = "=4.0.0"`, with every
`surrealdb-*` crate of the lock file at 4.0.0, in a debug build on Windows.
Tests are in `eck/crates/crm-store/tests/store.rs`; run them with
`cargo test -p crm-store`. Where a line says "probe", it was seen in a
throw-away experiment during WP-030 and is not kept as a test - it was used to
choose a form, and the form's own test is named instead.

This file describes the database, not the store: the store does not correct
any of it. Layers above `crm-store` are written from it.

## The package's eight questions

1. **null and absent.** A `null` inside `data` comes back as `null`, key kept
   (`observed_null_and_absent`). In a projection, an absent path and a null one
   BOTH arrive as JSON `null`, and the absent one is present in the result
   object as a key with `null` - JSON cannot tell them apart. Inside the
   database they differ: `type::of` is `"none"` vs `"null"`; `= NULL` is true
   only for the null one, `= NONE` only for the absent one. A JSON `null`
   binding is `NULL`: `WHERE data.x = $x` with `$x = null` matches the stored
   null and NOT the absent field.
2. **Key order.** Objects come back with their keys sorted (byte order), at
   every nesting level, not in the order written: `{"z":1,"a":2}` returns as
   `{"a":2,"z":1}` (`observed_key_order`).
3. **Numbers**, written as JSON text, back as JSON text (`observed_numbers`):
   `0`, `1`, `-1` -> same (held as `int`); `1.0` -> `1.0` (`float`); `2.5` ->
   `2.5`; `1e21` -> `1e+21` (`float`); `9007199254740993` -> exact (`int`);
   `0.1` -> `0.1`; `-0.0` -> `-0.0`; `18446744073709551615` (above `i64`) is
   held as `decimal` and comes back as the STRING `"18446744073709551615"`.
   (`1e+21` is serde_json's spelling of the same `f64`.)
4. **Look-alike strings** come back unchanged and are strings inside the
   database: `"2026-11-18T09:30:00.000Z"`, `"person:abc"`, a UUID, `"1"`,
   `""`, a backtick, `⟩`, U+0007, `"true"`, `"null"`, `"NONE"`,
   `"d'2026-11-18'"`, and a 1 MiB string (`observed_strings`).
5. **Empty containers**: `[]` and `{}`, also nested, come back as `[]` and `{}`
   (`observed_empty_containers`).
6. **ORDER BY over null / absent / string** (`observed_order_by_null`):
   ascending = absent first, then nulls, then strings; descending = the exact
   reverse (strings, nulls, absent last). Strings in code-point order:
   `"" < "10" < "9" < "B" < "a" < "b" < "z" < "é"`. ORDER BY a path that is
   NOT in the projection (`ORDER BY data.f` with only `data.i` selected) is
   accepted and sorts the same - the 3.x rule "ORDER BY fields must be in the
   projection" did not hold here.
7. **`<` / `>` on strings** against a string binding is code-point (UTF-8 byte)
   order, no collation: `"B" < "a"`, `"é" > "z"`, `"10" < "9"`
   (`observed_string_comparison`). `null < "a"` is true, and
   `WHERE data.f < 'a'` ALSO returns the rows where `f` is null AND the rows
   where `f` is absent.
8. **Range over record ids** returns exactly one object's rows, in key order,
   with rows of smaller and larger neighbouring objects and of other
   workspaces present, inserted out of order (`range`). The form used:
   `type::record('crm_record', $crm_range_start..$crm_range_end)` with both
   keys as bound strings.

## Forms that worked, and forms that did not

- Record-id range (probe; used by the one shared table until WP-047, which moved
  the store to a table per object - see the last section; `range` now tests the
  object's table):
  `type::record('t', $lo..$hi)` with bound strings WORKS. Literal
  `t:⟨a/b/⟩..⟨a/b0⟩` and ``t:`a/b/`..`a/b0` `` work. `t:'a'..'b'` is a parse
  error; `t:$lo..$hi` and `t:($lo)..($hi)` are parse errors ("expected a
  record-id key"); `type::record('t',$lo)..type::record('t',$hi)` runs but
  yields no records. A native range `RecordId` passed as a binding from Rust
  also works (`FROM $range`; used by `events_after`, tested by `sequence`).
- Record id in a projection: plain `id` arrives as ``"t:`w0/o1/a`"`` (the SQL
  text of the record id); `record::id(id) AS id` arrives as the bare key
  string `"w0/o1/a"` (probe; kept as `KEY_PROJECTION`, tested by
  `create_and_read_back` and `range`).
- `SELECT ... FROM $ids` with `$ids` an array of record ids returns the
  existing ones and silently skips missing ones (probe; used by `apply`). The
  order seen matched the array, which was also key order; `apply` reads
  events back this way with ids in ascending key order, so it does not
  depend on which of the two it is.
- `SELECT * FROM $r` for a missing record id returns `[]`; with `ONLY` it
  returns `NONE` (JSON `null`), not an error (probe).
- `UPDATE $r SET ...` on a missing record returns `[]` and creates nothing
  (probe). `apply` checks rows before writing and reads them back after.
- `SELECT` from a table that was never defined is an error, "The table 'nope'
  does not exist" (probe). The store defines its tables at open.
- `DEFINE FIELD ... FLEXIBLE TYPE object` is a parse error ("FLEXIBLE must be
  specified after TYPE"); `TYPE object FLEXIBLE`, `TYPE null | object
  FLEXIBLE` and `TYPE option<object> FLEXIBLE` parse (probe; the schema uses
  the first two).
- In a SCHEMAFULL table a field typed `null | object` refuses a missing value:
  "Expected `null | object` but found `NONE`" (probe).
- `SELEC * FROM` is NOT a syntax error: it parses as a multiplication of
  identifiers and fails when run ("Cannot perform multiplication with 'none'
  and 'none'"); `SELECT * FROM WHERE` reads a table named `WHERE` (probe).

## Errors

- A statement that fails while running is an error at its own index in the
  response; the call itself returns `Ok` (`refused_statement_at_run_time`).
- A syntax error fails the WHOLE call before any statement runs, as a
  validation error with no structured details; the message holds a line and
  column (`--> [1:58]`), not a statement index (`refused_statement_parse_error`).
  The store reports it as `Statement { index: 0 }`; the package's test 16
  (`index: 1`) is `#[ignore]`d for this reason (`refused_statement`).

## Timeouts

- The engine's query timeout (`Config::query_timeout`) is one setting for the
  whole datastore (it ends up as the datastore's dynamic configuration, like
  `ALTER SYSTEM QUERY_TIMEOUT`) and bounds every request, not only reads:
  with 100 ms, opening a store failed: its schema statements (22 in one
  query) timed out at statement 17 (seen in WP-030 before the store moved to a client-side timeout).
- With the client-side timeout, `SLEEP 500ms` returns `Timeout` well under
  400 ms, and dropping the call also abandons the rest of it: a `CREATE` after
  `SLEEP 300ms` never became visible, a second later; the same text with no
  timeout does write (`timeout`, with its control).

## Transactions and cost

- The SDK has client-owned transactions: `Surreal::begin()` ->
  `Transaction::query` / `commit` / `cancel`, rolled back on drop. A statement
  that fails inside one does not stop later statements of the transaction,
  but the commit is then refused (the SDK's own test
  `transaction_failed_statement`; ours: `database_failure_mid_batch`, where a
  planted event id makes the batch's event `INSERT` fail and nothing of the
  batch remains). `Begin::read_only()` exists and, since WP-045, is what `StandaloneStore::read` runs in (see "Sessions and confinement").
- A statement has a large fixed cost in this (debug) build: 100 separate
  `CREATE $r CONTENT $c` statements in one query took 1.1-2.9 s, the same 100
  rows as one `INSERT INTO t $rows` took 30-50 ms, and one `FOR $x IN $rows {
  CREATE ... }` 60-90 ms (probe). `apply` therefore writes with one statement
  per kind of write; 1,000 creates in one batch: the whole test runs in under 2 s
  (`large_batch`).
- `INSERT INTO t $rows` takes the record id from each row's `id` field when it
  is a record-id value (probe; used by `apply`, verified by its read-back).

## Runtime

- On the default 2 MiB thread stack (`#[tokio::test]`), the debug build
  overflowed its stack on ordinary statements (schema definitions, `apply`).
  With 10 MiB worker threads, as the SDK documentation asks, nothing
  overflowed. Every test in `store.rs` runs on such a runtime.
- A SurrealKV store dropped and opened again from the same directory keeps
  rows, events, origin and sequence (`reopen`, `kv-surrealkv`). The store's
  path is a directory, not a single file.

## Sessions and confinement (WP-045)

All of it was run, in `eck/crates/crm-store/tests/confinement.rs`, against the
embedded engine (`kv-mem`; `kv-surrealkv` where noted), debug build. The
verdict of a write attempt is never "an error came back" but "the unconfined
session sees the same datastore as before": a fingerprint of every table of the
CRM database, the definitions of the database / its tables / the namespace /
the root, and a second database and a second namespace, compared after every
attempt. Every attempt also has a control (the unconfined session, fresh
datastore, changes the fingerprint with it:
`control_every_attempt_writes_for_the_unconfined_session`). The attempts:
`CREATE`, `UPDATE`, `UPSERT`, `DELETE`, `INSERT`, `INSERT RELATION`, `RELATE`,
`DEFINE` (table, field, index, event, function, param, user, access, database,
namespace), `ALTER`, `REMOVE` (table, function, user, database, namespace); a
write in a second statement, after a `SELECT`, in a subquery, behind a
function call in a `WHERE`, in a `LET`, in a `RETURN`, in an `IF`, in a
`FOR`, in a function body (called alone and per row), inside `BEGIN ...
COMMIT`, after `COMMIT` / `CANCEL`, after a `USE` of another database or
namespace; `LIVE SELECT`. (A write written literally in a `WHERE` is refused
by the parser itself, even for root: "a write is not allowed in a WHERE
clause".)

### 1. A session the database refuses every write from: YES - a read-only transaction

- **Set up**: `db.clone().begin().read_only().await` and run the statements on
  the transaction, then `cancel()`. Needs nothing else: not authentication, not
  a user. A clone is an independent session on the same datastore (it keeps
  the authentication of the session it was cloned from).
- **Test**: `read_only_transaction_refuses_every_write` (authentication off and
  on), `read_only_transaction_on_surrealkv` (the engine the service runs on),
  `viewer_inside_a_read_only_transaction`.
- **What it looks like**: EVERY attempt comes back as an error of its own
  statement and the datastore is unchanged: `Invalid statement: Cannot run
  CREATE on a read only transaction` (also UPDATE, UPSERT, DELETE, INSERT,
  RELATE), `Couldn't write to a read only transaction` (DEFINE, REMOVE, ALTER,
  LIVE SELECT - refused at the storage layer). A write hidden in a later
  statement, a subquery, a `LET`, an `IF`, a `FOR` or a function body is refused
  the same way; `BEGIN` inside a transaction is "Cannot BEGIN a transaction
  within a transaction", `COMMIT` / `CANCEL` "without starting a transaction".
  Statements before the refused one in the same call do run and return their
  rows (`SELECT ...; DELETE ...` returns the rows and then the error).
- **Still works**: reads, including a stored function that only reads. The
  unconfined session keeps writing, and a new read-only transaction sees what
  it wrote (it reads the current state).
- **Cost** (`cost_of_a_read_only_transaction`, debug build, `kv-mem`, median of
  200 reads of one row): plain session query 1.80 ms; clone + begin read-only +
  query + cancel + drop 2.18 ms (+0.38 ms).
- **Does not confine**: the database (the root session in a read-only
  transaction still crosses into another database with `USE` and reads it,
  `one_database_only`), what is read, how long or how much - see 4.
- **A computed field that writes** cannot be defined: "The COMPUTED clause
  must not have effects: it calls `fn::writes`, in whose body `CREATE` writes
  data" (`read_only_transaction_and_a_computed_field_that_writes`).
- **Tried and PARTLY**:
  - A database user with the viewer role, authentication ON
    (`viewer_role_session_leaves_the_datastore_unchanged`): nothing is changed,
    but DML is refused SILENTLY - `CREATE`, `UPDATE`, `UPSERT`, `DELETE`,
    `INSERT`, `RELATE` return `[]` with no error, a function that writes
    returns its value (`RETURN fn::writes()` is `1`) and writes nothing; only
    DDL is an error ("IAM error: Not enough permissions"). `LIVE SELECT` IS
    accepted (a live query is state in the datastore). A store could not
    report a write as `StoreError::Statement` from this alone. Both together
    (viewer inside a read-only transaction) give errors for everything.
  - A record-access session with `FOR select FULL, FOR create, update, delete
    NONE` on the tables (`record_session_with_select_only_permissions`): rows
    never change, refusal silent (`[]`) like the viewer, and ONE write gets
    through: a `CREATE` of a table that does not exist yet DEFINES that table
    (empty, permissions NONE) in the session's own database. Control: the same
    session with `FULL` permissions writes.
- **Tried and NO**: a capability (`no_capability_makes_a_session_read_only`):
  the SDK's `Capabilities` switch functions, network targets, scripting, guest
  access, live-query notifications, MCP tools and experimental features; none
  makes a session read-only - with every function denied, or `none()`, the
  unconfined session still `CREATE`s and `DEFINE`s.
- **Authentication OFF, a viewer signs in**
  (`without_authentication_a_viewer_role_is_not_enforced`): the signin works
  and the ROLE is ignored: on a table with `PERMISSIONS FULL` the "viewer"
  writes. Only table permissions are consulted (a table with default
  permissions: silent `[]`). Roles mean something only when the datastore was
  opened with a root user.
- **Trap**: a clone of the ROOT session whose `signin` as another user FAILS
  stays root (`failed_signin_on_a_clone_of_root`: the `CREATE` that follows
  writes). Confined sessions must be made from a session cloned BEFORE the
  root signed in (anonymous), never from the root's.

### 2. One database only: YES, for a database-level user of an authenticated datastore

- **Set up**: `Surreal::new::<Mem>(Config::new().user(Root{..}))`, root signs
  in, `DEFINE USER viewer ON DATABASE PASSWORD ... ROLES VIEWER`, a session
  cloned before the root signed in signs in with `opt::auth::Database`.
- **Test**: `one_database_only`. Refused (errors): the SDK's `use_db` /
  `use_ns` ("You don't have permission to change to the other database"), `USE
  NS .. DB ..` in a statement, `INFO FOR ROOT`, `INFO FOR NS` ("IAM error: Not
  enough permissions"). After a refused `USE` the next statement runs in the
  session's own database, so `SELECT * FROM secret` is "the table does not
  exist". SurrealQL has no fully qualified table reference: `SELECT * FROM
  eck.other.secret` and `... IN other` return nothing of the other database.
  The session still reports `["eck","crm"]`.
- **Tried and NO**: a NAMESPACE-level user (`opt::auth::Namespace`) is not
  confined to one database: it `use_db`s another one in its namespace and
  reads it (only `INFO FOR ROOT` and another namespace are refused). A
  read-only transaction on the root session does not confine the database.
- **Leaks to know**: `INFO FOR DB` is allowed to a viewer of that database
  and returns the database's users (with password hashes), access methods,
  tables, functions.

### 3. Does enabling authentication change the unconfined session: YES, in one way

- **Test**: `enabling_authentication`. With a root configured every query of
  an anonymous session is refused ("Anonymous access not allowed"); the
  writer must `signin(Root{..})` first. After that a representative workload
  (schema, set-based `INSERT`, `FOR .. UPDATE`, `DELETE`, a client
  transaction that commits, one whose commit is refused, ordered reads) gives
  exactly the same answers as without authentication.
- **Persistence**: the root user is written only when the datastore has none.
  A SurrealKV directory reopened with a different root password keeps the old
  one; the new one does not sign in (checked). An authenticated embedded store
  therefore has to keep its root secret with the data, or sign in with the
  secret that was written first.

### 4. Reads that are not harmless (from the confined sessions)

Tests: `reads_that_are_not_harmless`,
`switches_for_the_reads_that_are_not_harmless`,
`unbounded_select_over_a_large_table`.

- **`sleep()`** the function runs (viewer, and in a read-only transaction). The
  `SLEEP` statement is refused to the viewer ("Not enough permissions") but
  runs in a read-only transaction of the root. The database does not bound
  either: the store's client-side timeout is what does. Capabilities can deny
  the function (`with_function_denied("sleep")` -> "Function 'sleep' is not
  allowed to be executed") but NOT the `SLEEP` statement.
- **`http::*`**: in this build the functions do not exist at all - the
  workspace compiles `surrealdb` without the `http` feature, and the answer
  is "Remote HTTP request functions are not enabled" even with
  `Capabilities::all()`. Were the feature enabled, `with_function_denied
  ("http::*")` and the network-target capability are the switches (denial of
  functions verified for `sleep`; the network path itself was not run).
- **Environment / file system**: no function reads the host's environment
  (`sys::hostname()` does not parse; `$env` is `NONE`). `file::*` needs a
  bucket, and `DEFINE BUCKET` is DDL, refused to the viewer and in a read-only
  transaction; `file::exists(f'mem:/x')` is "The bucket 'mem' does not exist".
  A bucket defined by an owner beforehand was NOT tried.
- **Output size**: `string::repeat('a', 100000000)` and `array::range(0,
  100000000)` are refused ("Output must not exceed 1048576 bytes").
- **No `LIMIT` over a large table**: NOT bounded - `SELECT * FROM big` over
  10,000 rows returns all of them, also under the datastore option
  `query_memory_max=256KiB` (about six times the ceiling in returned rows,
  sorted or not). That option did refuse a single 5,000-row `INSERT` of bound
  values at 64KiB ("memory threshold being reached"), i.e. it bounds what a
  query holds when written, not what a read returns. The row bound has to come
  from the caller (a `LIMIT` the layer above adds - which is text) or from the
  client-side timeout and a size check on the answer.
- Capabilities are per datastore (the writer too): `Capabilities::none()`
  denies every built-in function, even `math::sqrt`.

### 5. Table-level confinement inside one database: YES, with a record-access session

- **Set up**: `DEFINE ACCESS crm ON DATABASE TYPE RECORD SIGNUP (CREATE
  principal SET name = $name) SIGNIN (...)`, `DEFINE TABLE crm_record /
  crm_event / crm_meta SCHEMALESS PERMISSIONS FULL`, every other table with
  the default permissions (NONE for record users); the session signs up with
  `opt::auth::Record`.
- **Test**: `table_level_confinement`. The three tables read and write (also
  through a stored function that writes `crm_record`). Every other table is
  invisible and untouchable but SILENTLY: `SELECT * FROM other_t` is `[]`,
  `CREATE/UPDATE/DELETE other_t...` are `[]` and change nothing (verified from
  the unconfined session), `SELECT link.v FROM crm_record:lnk` where the link
  points into `other_t` gives no value, a table that does not exist reads as
  `[]` too (so an unlisted table and a missing one cannot be told apart).
  `DEFINE`, `INFO FOR DB`, `INFO FOR TABLE`, `INFO FOR ROOT`, `USE` of
  another database are errors.
- **Not nothing**: a `CREATE` of a table that does not exist yet DEFINES it
  (empty, permissions NONE) - a schema change from a session that is otherwise
  refused. Seen in the same test and in
  `record_session_with_select_only_permissions`.
- **Tried and NO**: the database's own roles. A viewer of the database reads
  every table (`other_t` in the test); roles are owner / editor / viewer and
  carry no table list.

## A table per object (WP-047)

The store keeps a record in a table of its object, `crm_r_<object id, 32 hex
digits>`, under the record's UUID. What the tests showed about the engine
while it was built (tests in `crates/crm-store/tests/store.rs`):

- **A table name as a binding** (`observed_bound_table_names`). With a bound
  string `$t`: `DEFINE TABLE IF NOT EXISTS $t SCHEMAFULL`, `DEFINE FIELD ... ON
  $t`, `DEFINE INDEX ... ON $t FIELDS ...`, `INSERT INTO $t [...]`, `INFO FOR
  TABLE $t [STRUCTURE]` and `INFO FOR INDEX ... ON $t` all work. In `FROM` the
  form is `type::table($t)`: it returns the rows and the planner uses the
  table's indexes through it (`IndexScan` for `ORDER BY data.x LIMIT 1` and for
  `WHERE data.x = 1`; also `t6_index`). Not accepted: `INSERT INTO
  type::table($t)` (a parse error of the whole call) and `DEFINE TABLE
  type::table($t)` (the statement fails: "Expected `table name`"). A bare
  `FROM $t` is the string, not the table. The index's name and its comment
  can be bound too (`DEFINE INDEX IF NOT EXISTS $n ON $t FIELDS data.a COMMENT
  $c`, used by `ensure_index`); the columns after `FIELDS` cannot, which is why
  they are the one formatted text of the crate, behind the identifier check.
  So the table name is bound everywhere in `crm-store`.
- **A write to a table that was never defined defines it**, schemaless, with no
  fields and permissions NONE (`INSERT INTO crm_r_other [{id: 'a', anything: 1}]`
  succeeds; `INFO FOR DB` then shows `TYPE ANY SCHEMALESS PERMISSIONS NONE`;
  `observed_bound_table_names`). `apply` therefore defines a table with its
  fields before any write, and `ensure_index` refuses an object with no table
  rather than let `DEFINE INDEX` define one.
- **A read of a table that was never defined is an error**, also by record id
  (`type::record($t, 'x')`) and from a list of record ids (`SELECT ... FROM
  $ids`), "The table '...' does not exist" (`observed_undefined_table`, and
  `t2_ensure_object`). `INFO FOR TABLE $t STRUCTURE` of such a table is not an
  error: empty `fields` and `indexes` (`observed_undefined_table`).
- **A definition takes part in a client transaction**
  (`a_definition_takes_part_in_the_transaction`). `DEFINE TABLE` and `DEFINE
  FIELD`, also in a `FOR $t IN $tables { ... }` loop with the name bound, run
  inside `begin()`; the table can be written and read in the same transaction;
  `cancel()` leaves no table; `commit()` keeps it; a failed statement after the
  definition refuses the commit and the table is not there afterwards. So
  `apply` defines the tables it addresses inside its own transaction: a batch
  that fails leaves no table behind (`t4_a_batch_across_three_objects`).
- **So does `REMOVE TABLE`** (`removing_a_table_takes_part_in_the_transaction`,
  on Mem and on SurrealKV). Inside the transaction the table is gone at once;
  `cancel()`, or a commit refused for another statement, leaves it with its
  rows and indexes; `commit()` removes it, and the name can be defined again.
- **One `INSERT` per table in one statement**: `FOR $g IN $groups { LET $tb =
  $g.t; INSERT INTO $tb $g.rows RETURN NONE; }` writes each group into its
  table (`apply`; 1,000 creates over 10 objects in one batch took 2.9-3.9 s alone
  and 3.9 s beside the other tests, against 3.4 s for 1,000 into one object
  under the same load: `t10_large_batch_over_ten_objects`; the single-table
  version took 3.5, 4.2 and 5.7 s in three runs of its `large_batch`).
- **`record::tb(id)`** gives the table of a record id; `apply` needs it
  because two objects may hold the same record UUID (`t3_same_id_in_two_objects`).
- **Building an index** (`index_build_state_and_reading_meanwhile`, `t6_index`,
  `t8_reopen`). `DEFINE INDEX ... CONCURRENTLY` returns at once (about 10 ms
  over 100,000 rows in a probe; over 20,000 rows `ensure_index` returns
  `Building`, asserted); without `CONCURRENTLY` the statement waits for the
  build (the engine's own documentation, not tested here), so the store does not
  use that form. `INFO FOR INDEX name ON table` answers `building.status`:
  `started`, then `indexing` (with counters), then `ready`; `error` exists when
  a build failed (from the engine's sources and its own tests, not seen here).
  `INFO FOR TABLE ... STRUCTURE` lists the indexes as `{name, cols, comment}`
  with `cols` like `["data.name.lastName"]`.
- **Reading while an index builds**: the query is answered correctly - by a scan
  and a sort, `EXPLAIN` shows no `IndexScan` - and slowly: at 100,000 rows in
  a probe `ORDER BY data.a LIMIT 3` took 3.9 s while the index was being built
  and 8-25 ms after (debug build, `kv-mem`). The test asserts the plan and the
  answer at 20,000 rows. A write made meanwhile (`apply`, one create) goes
  through and is in the index when it is ready (the ordered query returns it
  first). The index is used by the planner from the moment its status is
  `ready`.
- **Reopening**: a SurrealKV store closed and opened again keeps the object
  tables, the rows, and the indexes, with state `ready`, read by a store that
  never defined them (`t8_reopen`).
- **Identifiers as `data` path segments**: every word tried parses after `data.`
  or `data.a.` in `FIELDS` (`select`, `none`, `in`, `id`, `true`, `null`,
  `order`, `limit`, `ONLY`, `WHERE`, `FROM`, `and`, `type`, `count`, `_`,
  `__x`; `t7_hostile_paths` defines indexes on keyword segments).
