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

- Record-id range (probe; the kept form is tested by `range`):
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
  batch remains). `Begin::read_only()` exists - relevant to WP-045, not used.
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
