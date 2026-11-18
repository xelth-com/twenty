# WP-008  Field types, observed on the reference

Phase: 0    Depends on: WP-003    Executor: driver

## Objective

Record, by running requests against the reference stack, how every field
type goes in and comes out of Twenty's record API - so that the stored
document shape (WP-031), result shaping (WP-034) and write normalisation
(WP-035) are written from observations and their test vectors are upstream's
own answers.

## Why a run

Three packages depend on details such as "what does an unset EMAILS field
look like", "does a partial update of a composite keep the other parts",
"is a date-time stored to the microsecond and shown to the millisecond".
Each can be argued from source and each has been got wrong that way in this
project. Here every statement in the result is a request that was sent and
an answer that came back, saved beside it.

## Read first

- `eck/docs/upstream/02-record-query-path.md` and
  `eck/docs/upstream/07-application-on-stock-production.md` (how the stack is
  reached and what an API key may do).
- `eck/stack/README.md`.
- Upstream source, for the *shape of requests only* (the metadata API's
  `createOneObject` / `createOneField` inputs, a field type's input type):
  `packages/twenty-server/src/engine/metadata-modules/`,
  `packages/twenty-shared/src/types/`. The full tree is in
  `C:\Users\Dmytro\twenty-crm`. **Never open a file whose first lines carry
  `/* @license Enterprise */`.**

The stack runs release v2.59.3 (the image of v2.60.0 is not published yet);
the source tree is v2.60.0. Where the two disagree, the stack is what counts,
and the disagreement is a finding.

## Access

- The stack answers on `http://127.0.0.1:3410` (a tunnel the supervisor keeps
  open). Records: `POST /graphql`. Definitions: `POST /metadata`. REST:
  `/rest/...`.
- The API key is the single line of the file whose path the supervisor gives
  you. Read it into a variable inside your script. **Never print it, never
  write it into a file of the repository, never put it on a command line that
  ends up in the report.**
- Send requests to `127.0.0.1:3410` and nowhere else.
- This is a sandbox with seeded demo data. Do not change or delete seeded
  records. Everything you create carries the name `eckProbe`.

## What to do

1. **Create a custom object** `eckProbe` / `eckProbes` through the metadata
   API, and on it one field of **every field type the API lets you create**.
   Try all of: `TEXT`, `NUMBER`, `NUMERIC`, `BOOLEAN`, `DATE`, `DATE_TIME`,
   `SELECT`, `MULTI_SELECT`, `RATING`, `CURRENCY`, `EMAILS`, `PHONES`,
   `LINKS`, `ADDRESS`, `FULL_NAME`, `ARRAY`, `RAW_JSON`, `RICH_TEXT`,
   `FILES`, `UUID`, `ACTOR`, `POSITION`, a `RELATION` many-to-one to
   `company` (which creates the one-to-many side on company), and a
   `MORPH_RELATION`. Name each field after its type (`fText`, `fNumber`,
   ...). A type the API refuses is recorded with the refusal; do not work
   around it. Record also the fields the object receives without being asked
   (`id`, `name`, `createdAt`, `position`, `createdBy`, ...).
2. **Create records** through GraphQL:
   - `unset` - `createEckProbe(data: {})`;
   - `typical` - every field given an ordinary value;
   - `nulls` - every field given an explicit `null` (one request per field if
     one refusal would hide the others);
   - `empties` - every field given its empty form: `""`, `[]`, `{}`, a
     composite with all parts `""` or `null`;
   - `edges` - date-times given as `2024-05-01T14:00:00.123456+02:00`,
     `2024-05-01T12:00:00Z`, `2024-05-01`; a `NUMBER` given `1`, `1.0`,
     `2.5`, `1e21`, `9007199254740993`, `"7"`; a `NUMERIC` likewise; a `TEXT`
     of 100,000 characters; a `SELECT` value that is not an option; a
     `CURRENCY` with a three-letter code that is not a currency; a `UUID`
     that is not one; a client-supplied `id`; a client-supplied `id` that
     already exists.
3. **Read each record back** with every field selected (every part of every
   composite), through GraphQL find-one, GraphQL find-many, and REST.
4. **Update**: on `typical`, send one part of each composite
   (`fFullName: { firstName: "X" }`) and see whether the other parts
   survive; send a new `RAW_JSON` object with different keys and see whether
   it replaces or merges; send a shorter array; send `null` to each field.
5. **Time precision**: for the record whose date-time was given with
   microseconds, run filters `eq`, `gt`, `gte`, `lt` with the value at
   millisecond precision and at microsecond precision, and record which
   match. Record what `createdAt` looks like in an answer, and whether two
   records created in one `createEckProbes` call share it.
6. **Soft delete, restore, destroy** one record; record the answer of each
   and what find-many returns before and after (with and without a filter on
   `deletedAt`).

## Deliverable

```
eck/contract/v2.59.3/field-types/probe.mjs            the script (Node, no dependencies, built-in fetch)
eck/contract/v2.59.3/field-types/NN-<what>.json       one file per request: { "request": ..., "status": ..., "response": ... }
eck/docs/upstream/08-field-types-observed.md          the findings
```

The script takes the key file's path as its argument, is safe to run twice
(it finds its object and fields if they exist), and writes the JSON files.
The `Authorization` header is not written into them.

`08-field-types-observed.md`, in the style of the other files of that
directory:

- one table, a row per field type: the GraphQL input type; the answer when
  unset, when null, when empty, when typical - as JSON; whether null is
  accepted; what an invalid value is answered with;
- update semantics per composite and for `RAW_JSON` and arrays;
- the time-precision findings;
- delete / restore / destroy;
- refusals and surprises, each pointing at its JSON file;
- a last section "Read, not observed" for anything stated from source
  without a request behind it. Keep it short or empty.

## Acceptance

`node eck/contract/v2.59.3/field-types/probe.mjs <key file>` runs to the end
twice in a row; `bash eck/scripts/check-fork-diff.sh` passes; `grep` for the
first eight characters of the key over `eck/` finds nothing.

## Out of scope

Ordering, pagination, relations' nested reads, aggregates - the recorded
corpus covers them. Reading the reference's Postgres (the supervisor does
that for the same records afterwards). Changing the stack. Drawing design
conclusions - report what was seen.
