# WP-036  The first native reads: Twenty's People and Companies lists from our store

Phase: 2    Depends on: WP-002, WP-020, WP-031, WP-041, WP-047, WP-007    Executor: Sonnet worker; the supervisor reviews the diff

## Objective

Make the gateway answer the stock frontend's list, count and single-record
queries for `person` and `company` from our own store, so that Twenty's
People and Companies tables are served by Rust and SurrealDB - and prove
each answer equal to the reference's by replaying the recorded corpus.

## What exists

- The reference's workspace, imported and verified: a store and its
  `definitions.json` (the supervisor gives the path).
- `eck/corpus/v2.59.3/*.jsonl`: 1,078 recorded requests of the stock
  frontend, and `eck/docs/notes/first-corpus-observed.md`, which says what
  the frontend sends - section 1b has the full query texts. Read it first.
- `crm-core`: metadata (and its loader from the metadata API's JSON), the
  operation classifier, the cursor codec, the stored document and `present`.
- `crm-store`: `read` (text and bindings, read-only), a table per object.
- `crm-gateway`: the proxy and the recorder. `eck/corpus/tools/replay.mjs`
  and `crm-difftest`: the comparison.
- `eck/docs/notes/surrealdb-4-observed.md`: what the database does with
  null, absent, ordering and comparisons. Every query you emit is written
  from it.

## The oracle

Replay the corpus against the reference and against the gateway with native
serving on. For the operations of this package every request is either
**answered equal to the reference** or **refused as unsupported**. A wrong
answer is the only failure; an honest refusal is acceptable and is counted.
The differences that are ours by design go into `eck/corpus/ignore.toml`,
each with its reason: cursor values, the signed part of file URLs.

## Specification

### Where requests go (development mode)

New configuration of the gateway, all optional; without it the gateway is
the plain proxy it was:

| Variable | Meaning |
|---|---|
| `ECK_CRM_NATIVE_STORE` | directory of the store; setting it turns native serving on |
| `ECK_CRM_NATIVE_DEFINITIONS` | the `definitions.json` beside it |
| `ECK_CRM_NATIVE_OBJECTS` | comma-separated object names served natively (default `person,company`) |
| `ECK_CRM_UNSERVED` | `refuse` (default) or `forward` - what happens to a record request we do not serve |

- Native serving starts only if the gateway listens on a loopback address;
  otherwise start-up fails with that reason. In development mode the
  gateway does not check who is asking - that is why.
- `POST /graphql` with a JSON body: parse and classify (WP-020). A request
  whose every root field is a record operation this package serves, on an
  object in the list, is answered natively. Any other record request gets
  `eck_unsupported` (ARCHITECTURE D4) - or, with `ECK_CRM_UNSERVED=forward`,
  goes to the reference; that setting exists for comparison against a
  reference holding the same data and for demonstrations, and must say so in
  the log at start-up. Everything that is not a record request is forwarded
  as before.
- A native answer carries the header `x-eck-served: native`; a forwarded one
  is untouched.
- A refusal is HTTP 200 with a GraphQL error whose `extensions.code` is
  `eck_unsupported` and whose message names what was not supported (the
  operator, the argument, the selected field). Never a guess.

### What is served

For `person` and `company`: find-many (`people`, `companies`), find-one
(`person`, `company`), and the aggregate the frontend uses for counts (a
connection selecting only `totalCount`). Concretely, everything the corpus
contains for these six operation names: `FindManyPeople`,
`FindManyCompanies`, `FindOnePerson`, `FindOneCompany`, `AggregatePeople`,
`AggregateCompanies`.

- **Arguments.** `filter`, `orderBy`, `first` (the frontend's `$limit`),
  `offset`. `after` / `before` / `last` that are null or absent are fine; a
  non-null one is refused in this package.
- **Filters**, as far as the corpus uses them, each with its null behaviour
  taken from the reference, not assumed: `eq`, `neq`, `in`, `gt`, `gte`,
  `lt`, `lte`, `is` (`NULL` / `NOT_NULL`), `ilike` / `like`, on plain fields,
  on parts of composites (`name.firstName`), on relation ids, on `id`;
  `and`, `or`, `not`. A date-time compares at the millisecond
  (`eck/docs/upstream/08`, section 6a). An operator or a pattern form you do
  not implement is refused by name.
- **Soft-deleted records** are left out unless the filter names `deletedAt`
  (observed, `eck/docs/upstream/08` section 7).
- **Ordering.** The four placements (`AscNullsFirst`, `AscNullsLast`,
  `DescNullsFirst`, `DescNullsLast`) on plain fields and on parts of
  composites, several keys, with the tie-break the reference applies.
  **Text order is a known risk**: Postgres orders text by its collation, our
  database by code points. Do not disguise a difference: if a sorted page of
  the corpus comes out in another order, report the first pair that differs
  and what Postgres evidently does, and leave that ordering refused.
- **Selection and shape.** `edges { node { ... } cursor }`, `pageInfo`,
  `totalCount`, `__typename` wherever asked; plain fields and composites
  through `present`, restricted to what is selected, in the order selected;
  a many-to-one relation selected as an object (`company { id name ... }`)
  loaded with one further query for the page; one-to-many relations and
  anything else the corpus's six operations select are either served equal
  or refused by name. `cursor` values come from our codec (the comparison
  ignores them).
- **Limits.** The page size defaults and maxima are the reference's (read
  them in upstream's constants; the corpus shows a silent cap). Every query
  sent to the store carries a limit.

### Shape of the code

So that later packages can replace one part at a time:

- `crm-core` (pure, no I/O): `filter` (a filter argument -> a condition as
  text and bindings, or `Unsupported`), `order` (-> an ordering, with the
  null placement made explicit), `select` (a selection set -> the keys and
  relations to load, and the shaping of a stored document into the answer).
  Field names never go into statement text unchecked: a path segment is
  written only if it is a key of the object's stored layout.
- a new crate `crm-exec`: takes a classified operation, the metadata and a
  `Store`, runs the queries, returns the JSON answer.
- `crm-gateway`: configuration, routing, the header.
- The store is opened by the gateway once, with worker threads of 10 MiB
  stack; `ensure_object` for every object at start-up.

## Deliverable

The code above; `eck/compat/capabilities.toml` listing each served operation
kind per object with `on` or `off` and the corpus result that justifies it;
`eck/docs/notes/first-native-reads.md`:

1. the replay result per operation name: requests, answered equal, refused
   (grouped by reason), different (must be none);
2. what had to be learnt from the reference that no document said (default
   order, tie-breaks, what `totalCount` counts, how `ilike` treats null and
   special characters, the shape of an empty relation);
3. the text-order finding, whichever way it went;
4. timings: the median time of a native `FindManyPeople` page and of
   `AggregatePeople`, beside the reference's for the same request.

## Acceptance

- `cargo test` on every crate touched, with unit tests for each pure module
  and executed tests (a small store built in the test) for the executor;
  `fmt`; `clippy -D warnings`; `check-fork-diff.sh`.
- The replay, twice, with `different 0` for the six operations. The seeded
  default views - the most frequent text of `FindManyPeople` and of
  `FindManyCompanies`, first page and scrolled windows - and both aggregates
  are **answered natively**, not refused.
- With `ECK_CRM_UNSERVED=forward`, the stock frontend in a headless browser
  opens the People table through the gateway and shows the same rows as
  through the reference (a screenshot of each; the gateway's log shows the
  list was served natively).

## Out of scope

Writes. Other objects. Group-by, search, the record page's tabs. Cursor
pagination. Permissions and sessions. Indexes. The implementation that
talks to the WMS.
