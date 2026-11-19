# WP-041  Importer: a Twenty workspace into our store, over Twenty's API

Phase: 1    Depends on: WP-031, WP-047    Executor: Sonnet worker

## Objective

Copy one workspace of a running Twenty - its object and field definitions
and every record - into a `crm-store` on disk, using nothing but Twenty's
public API and an API key.

## Why over the API

It needs no access to Twenty's database, so it is also how a user of
Twenty's own cloud would move to our engine. What it costs: the API shows
date-times cut to the millisecond (`eck/docs/upstream/08`, section 6a), so
the microseconds a Postgres row holds are not copied. A second importer that
reads Postgres can come later for exact copies; this one comes first because
it gives the read path real data to be compared on.

## Read first

- `eck/docs/ARCHITECTURE.md` - D2, sections 7 and 8.
- `eck/crates/crm-core/src/metadata/` and `src/document.rs` (+ `document/`):
  the model, `canonicalize`, `present`.
- `eck/crates/crm-core/tests/document_fixtures.rs` - how an `ObjectMetadata`
  was built from the metadata API's JSON in a test.
- `eck/crates/crm-store/src/lib.rs` - the `Store` trait.
- `eck/docs/upstream/08-field-types-observed.md` - sections 2 to 4 and 6a.
- `eck/contract/v2.59.3/field-types/probe.mjs` - a working client of both
  endpoints (pacing, the requests' shapes).

## Deliverable

```
eck/crates/crm-core/src/metadata/api_json.rs    definitions from the metadata API's JSON
eck/crates/crm-import/                          the binary `crm-import`
eck/docs/notes/import-observed.md               what the first import showed
```

## Specification

### Definitions from JSON (`crm-core`, pure)

`pub fn workspace_from_api_json(value: &serde_json::Value) -> Result<WorkspaceMetadata, MetadataJsonError>`
takes the answer of the metadata API's object listing (objects with their
fields: id, names, type, nullability, default, options, settings, relation
with its target and join column, the active and system flags) and builds the
model. A field type the model does not know is kept as the model's "unknown"
type, not an error. The exact query that produces the JSON is a constant in
the same module, so that the function and the request cannot drift apart.
The model lacks options, defaults and settings today: add them to
`FieldMetadata` as plain data (`serde_json::Value` where the shape varies by
type), with every existing test still passing.

### `crm-import`

```
crm-import --from <base url> --key-file <path> --to <store directory> [--objects a,b,c] [--page 60] [--rate 60]
```

1. Reads the key from the file. Never prints it, never writes it.
2. Fetches the definitions, writes them as `definitions.json` beside the
   store (the raw answer) and builds the model.
3. For every active object (or the ones named): `ensure_object`, then pages
   through **all** its records with GraphQL find-many, selecting every stored
   key of the object (every part of every composite; relation ids, not
   related objects), **soft-deleted records included**, in a stable order,
   following the cursor until there is no next page.
4. Each record: drop what is not stored (`searchVector`, and for files the
   signed `url`), `canonicalize`, and write with `Change::Create` - a batch
   per page, `actor` = `{"source":"IMPORT"}`, `at` = the time of the run.
5. A record that does not canonicalize is **not skipped silently and not
   repaired**: it is written to `rejected.jsonl` with the object, the id and
   the error, and counted.
6. Keeps to `--rate` requests a minute, retries a dropped connection, and can
   be run again on the same directory: a record that already exists with the
   same data is left alone, one that differs is replaced (at its current
   revision), and the summary says how many of each.
7. Ends with a summary per object: records read, created, unchanged,
   replaced, rejected; pages; seconds. Exit code non-zero if anything was
   rejected.

An object the key may not read (the answer says so) is listed as "not
readable" in the summary and the import goes on.

### After the import: a check built into the tool

`crm-import --verify --from ... --key-file ... --to ...` reads every record
again from Twenty and from the store, and compares `present(stored)` with
what the API shows, key for key (the same exclusions as in step 4). It
prints the number compared and every difference (object, id, key, both
values), up to a limit, and exits non-zero on any.

## Acceptance

- `cargo test -p crm-core -p crm-import`, `fmt`, `clippy -D warnings` on both
  crates, `check-fork-diff.sh`. Unit tests cover the JSON loader against
  `eck/contract/v2.59.3/field-types/030-metadata-fields-eckProbe-after.json`
  and the paging / idempotence logic against a mock server.
- **Against the reference stack** (`http://127.0.0.1:3410`, the key file the
  supervisor names): a full import of the seeded workspace into a fresh
  directory, then `--verify` with no difference, then a second import that
  reports everything unchanged. `eck/docs/notes/import-observed.md` records
  the numbers (objects, records per object, time, size on disk), every
  rejected record with its reason, and anything the API did that the package
  did not foresee - an object that cannot be listed, a field that cannot be
  selected, a page size the server refuses.
- The key's first eight characters occur nowhere under `eck/`.

## Out of scope

Reading Postgres. Files' contents (only the references are copied). Users,
members' credentials, roles, views, favourites as anything but ordinary
records where the record API shows them. Writing back to Twenty. Indexes.
