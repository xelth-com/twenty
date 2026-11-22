# WP-070 - group-by served natively: a board shows its cards

Status: **draft for the framing panel** (2026-11-22). Nothing is built. The supervisor's decisions below are proposals
until the panel has read them; what the panel changes is recorded at the end.

## Objective

`<plural>GroupBy` - the record query behind every board, the figures on top of its columns, the counts of a grouped
table and of group tabs, and the calendar - is answered by our engine as the reference answers it, and refused by name
where the recordings do not settle the answer.

## What exists

- **The observation** (WP-070a): `eck/docs/upstream/15-group-by-observed.md` - six sections, 36 rules (section 7),
  nine open points (section 9); 790 recordings under `eck/contract/v2.59.3/group-by/`, classified in
  `twin-cases.json`: 118 refusals compared word for word (A), 202 exact answers (B), 388 answers compared as sets of
  groups (C), 55 whose records are in no decided order (D), 27 REST or list-against-group comparisons (E).
- **The engine's record path** (`crm-core`, `crm-exec`, `crm-store`, `crm-perm`, `crm-gateway`):
  - a group-by root is classified (`ResolverMethod::GroupBy`) and refused in `crm-gateway/src/native.rs` (only
    `FindMany | FindOne` are served), with a backstop in `crm-exec` (`prepare_root`);
  - the filter compiles to SurrealQL text and bindings with the fields it reads (`crm_core::filter::compile`); an
    order compiles to terms and SQL (`crm_core::order`), text is ordered in Rust by the reference's collation
    (`crm-collate`), SELECT, RATING and DATE are not orderable in a list;
  - a node is planned and shaped by `crm_core::select` (`plan_node`, `shape_node`), relations loaded level by level
    (`Executor::load_around`); a cursor is `cursor_of`;
  - aggregates of a list are computed in SurrealQL; `sum`, `avg` and numeric `min` / `max` are refused by name today;
  - the store has one reading call, `Store::read(query, bindings)`; every statement carries a `LIMIT`;
  - permissions: `Executor::decide` over an `Access` (`OpKind::Aggregate` is "an aggregate or a group-by"; a grouped
    field is a named field); the store-call net (`crm-exec/tests/store_calls.rs`) proves that a refused request
    touches no table and that every touched table is in the audited `Access`;
  - ported from upstream's own (not Enterprise) sources and so far unused: `crm-port/src/group_by_args.rs` (the
    argument processor with its refusals), `graphql_format_result.rs` (the group-by connection), `tail_zoned.rs`
    (time zones 1970-2100 from data), `relative_date_filters.rs` (period starts, the first day of a week).
- **How a row is stored** (`crm_core::document`, `eck/docs/ARCHITECTURE.md` section 8): every key present; SELECT and
  RATING as text; MULTI_SELECT and ARRAY as arrays (empty is null); DATE_TIME as fixed 27-character UTC text; DATE as
  `YYYY-MM-DD`; CURRENCY as `{amountMicros: number, currencyCode}`; `''` and null of a text kept apart; a relation as
  its `<name>Id`.

## Decisions (proposed)

1. **Serve what the recordings settle, for every object.** The rules are per field type and argument, not per object;
   the 708 comparable recordings are the oracle, and a document outside the rules is refused by name. The frontend's
   three documents (board records, board aggregates, calendar) are the first acceptance; nothing is special-cased for
   them.
2. **Grouping is computed in Rust over one projection read**, not by SurrealQL `GROUP BY`. One statement reads, for
   the rows the filter matches, the record id and the stored values the grouping and the aggregates need
   (`SELECT data.id AS crm_id, <columns> FROM <table> WHERE <the list's condition> LIMIT $cap + 1`). Rust buckets the
   rows (dates by `tail_zoned`), forms the groups, counts, aggregates, orders the groups (text by `crm-collate`) and
   cuts to `limit`. Why: the dimension value is the reference's raw database value in forms SurrealQL does not make
   (a multi-select as `"{A,B}"`, a bigint as a string), a date bucket depends on an IANA zone and a week start, text
   order needs the collation, and two engines of bucketing would have to agree. **More than the cap of rows (50,000,
   the list's text-order cap) is refused by name.**
3. **The records of a group come from the list path, one statement per group in one read.** For each group kept after
   the cut: `SELECT data FROM <table> WHERE data.id IN $ids_of_the_group ORDER BY <the list's order SQL> LIMIT 10
   START $offsetForRecords`, all groups batched into one `Store::read`. The ids come from decision 2, so the same
   predicate serves every kind of dimension. Nodes are planned, loaded and shaped by the list's own functions
   (rule 26: a group's nodes are the list's nodes); the cursor is the list's; `hasNextPage` and `hasPreviousPage` are
   `false` (rule 25); `totalCount` is the group's size.
   - An `orderByForRecords` that the list path orders in Rust (a text key) is refused by name in this package.
   - With no `orderByForRecords` the reference's order is physical and not contract (class D): ours is the list's
     default order.
4. **Arguments and refusals follow the ported processor, proved against class A.** `crm-port`'s
   `group_by_args` decides what is groupable and how it is refused; every one of the 118 recorded refusals must come
   out word for word or be refused by name - never a different sentence. The order of checks is the recorded one
   (rule 19: the order refusals come before the permission check).
5. **The document is not validated against the schema beyond what the recordings show** (rule 2): an unknown selected
   field or aggregate is `null`, no sub-selection is `{}`. Only the recorded lenient cases are served that way; any
   other malformed document is refused by name.
6. **Aggregates per group are computed in Rust** from the projection: `totalCount`, the count and percentage family,
   `countUniqueValues`, `min`, `max`, `sum`, `avg`, with the value types of rule 28. `sum` and `avg` exist only here;
   the plain `Aggregate<Plural>` query keeps refusing them (a follow-up).
7. **The order of the groups without `orderBy` is ours** (ascending by the dimension's raw value, nulls first) and is
   not contract: the reference's is a hash order nobody can derive (rule 15), and those answers are compared as sets.
8. **`viewId`**: absent or `null` is served; a non-null `viewId` is refused by name (its effect with an ordinary
   filter is not observed, and the frontend never sends it). A non-UUID is the recorded refusal.
9. **`limit`** follows rule 20 (absent, null, 0, negative or non-integer is 50; a string is the recorded refusal). A
   `limit` above 200 with records selected is refused by name (one statement per group); without records any positive
   integer is honoured.
10. **Permissions as WP-067 enforces them**: the grouped fields, the aggregated fields and the fields of the nodes are
    named fields of the `Access`, the filter's and the order's fields are filtered fields; the decision is taken before
    the first store call. The 65 group-by recordings of WP-067a and the 170 `who` recordings of WP-070a are the proof.
    The store-call net takes the group-by operations of the corpus into its cases.
11. **REST** (`/rest/<plural>/groupBy`) is not served (nothing of `/rest` is native) and stays refused by name.
12. **The data the twin runs on.** An answer depends on the reference's records of 2026-11-22. The package starts
    with a fresh import of the RECORDS (reads only) into a new base copy, proves it against the recordings' own
    totals, and names every recording whose data has moved since - those are compared live, side by side with the
    reference, or not at all; never adjusted.

## Stages

1. **The pure part** (no store): arguments to a plan or a refusal; bucketing; group formation from projection rows;
   aggregates; group order and cut; the dimension value's form. Tests from the recordings where a recording carries
   everything a test needs (class A whole; dates: the 32 independently computed cases), unit tests elsewhere.
2. **The engine**: the projection read, the records' read, shaping, permissions, the gateway route behind the gate;
   the store-call net; the twin of the 708 recordings against our gateway (0 different; every case not served is
   refused by name and counted by reason); the frontend's 24 replays byte for byte.
3. **The browser**: a board shows its cards and its column figures, a column scrolls to its next window, a card is
   dragged to another column (the record write already exists) and both the board and a second session follow; a
   grouped table shows its counts. Then acceptance by the reviewer council.

## Acceptance (of the whole package)

- The twin: 708 comparable recordings, 0 different; A word for word, B exact, C as sets of groups, D as sets of
  records per group; the number refused by name stated by reason.
- The store-call net with the group-by cases: 0 wrong.
- Every earlier oracle unchanged (state replay, record replay, the view twins, first boot).
- In a browser with no Node: the Opportunities board "By Stage" and the Tasks board show their cards and figures.
- Tests, `fmt`, `clippy -D warnings`, the fork guard; no `unsafe`, no `unwrap` / `expect` / indexing on outside data.
- Acceptance by the council: not done on the supervisor's review alone.

## Out of scope

`sum` / `avg` in the plain aggregate query; REST; the charts of dashboards (they use `/metadata` chart queries, another
package); live refetch of a board on a record event (the live-updates phase); `viewId` with a filter; row-level
permissions.

## Questions for the framing panel

- Q1. Decision 2 against a SurrealQL `GROUP BY`: is one projection read with a cap the right first cut, or does it
  hide a wrong answer (a row changed between the projection read and the records' read; memory; the cap)?
- Q2. Decision 3: `id IN $ids` per group, batched - is there a group size or a statement count at which it fails or
  answers wrongly on SurrealDB 4.0.1, and is "one read call" enough to call the answer one snapshot?
- Q3. Decisions 4 and 5: the reference is lenient where GraphQL is strict. Where is the line between "the recorded
  lenient answer" and "a guess", and how should the refusal be drawn so that it is never a different sentence?
- Q4. Decisions 7 to 9: is any of these refusals or choices something the stock frontend will meet?
- Q5. Decision 12: how should the oracle be made robust against data that moves under it?
- Q6. What is missing: a case the stock frontend sends that no stage covers, an order of stages that would find a
  wrong decision earlier, a test that should exist before any code.
