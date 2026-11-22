# WP-064 - view editing

Status: specified 2026-11-22 by the supervisor, from the observation of WP-064a
(`eck/docs/upstream/14-view-writes-observed.md`, 677 recordings in
`eck/contract/v2.59.3/view-writes/`; "doc 14" below, its rules as "rule N").
**What the observation does not settle is refused by name, never guessed.**

## Objective

Today the engine reads the workspace's state natively and cannot write any of
it: a user who hides a column, renames a view or makes a board gets a refusal.
After this package the table and board screens of the stock frontend edit
their views against our engine: the seventeen view mutations the frontend
sends are served, answered as the reference answers them, announced on the
event stream, and visible in the state reads that follow - proved by the
recorded cases and by a twin run.

## What exists

- `crm-state`: the workspace's state as normalised entities (types, ids,
  fields, roots), read by query (`reader.rs`), imported once from the
  reference (`crm-import`). Nothing writes it after the import.
- The gateway answers `/metadata` reads from it and refuses every mutation by
  name; `stream.rs` holds the event streams of the signed-in sessions (a
  comment frame, one empty `next`, a comment every 12 s) and sends no event.
- `crm-perm::compute` gives a caller's permission flags; the record engine
  writes each change with its event in one transaction (`crm-exec`, `crm-store`).
- Doc 14: the gestures (section 1), every mutation with its fill-ins and
  refusals (2), side effects (3), state reads, hashes and events (4), who may
  (5), REST (6), the sixteen rules (7), what is open (8).

## Decisions

1. **Scope: the seventeen mutations of the frontend** (doc 14, 2.1, column
   "frontend: yes"), on views of type TABLE and KANBAN. Refused by name: the
   other sixteen mutations (every `delete*` - a soft delete can never be
   finished through the API, rule 7 - the singular `createViewField` /
   `createViewGroup` / `updateViewGroup` / `destroyViewGroup`, the view field
   groups, `upsertViewWidget`); a view of any other type, made or switched to
   (calendar, list, the widget types: doc 14, open 8); a write to a view that
   is not TABLE or KANBAN.
2. **WORKSPACE views only.** A view that only its maker reads (`UNLISTED`)
   makes the state reads and the event stream depend on who asks (rule 14);
   that is a package of its own. Until then: making an UNLISTED view, turning
   a view UNLISTED, and any write to an UNLISTED view are refused by name.
   (The imported state has none: the importing key never sees one.)
3. **Who may** (rule 15, within decision 2): a caller whose computed flags
   hold `VIEWS` may make, change and destroy WORKSPACE views; a caller without
   it is refused in the reference's words (`FORBIDDEN`, the two messages of
   doc 14 section 5, HTTP 200, `data` null) wherever the recordings show that
   refusal, and by name where they show something else (its own UNLISTED
   views). The key makes views with no maker. **A view of an object the caller
   may not read is refused by name** (not observed: open 2). The check is
   before the first store call, as for records.
4. **Validation is the reference's, word for word, in its four forms**
   (rule 9, doc 14 sections 2.4-2.7): HTTP 400 without `data` for what GraphQL
   itself rejects; HTTP 200 with `data` null for `NOT_FOUND`, `BAD_USER_INPUT`,
   `FORBIDDEN`; `METADATA_VALIDATION_FAILED` with its inner list. What the
   reference **checks** (rule 10) is checked; what it **does not check** is
   accepted and stored as it stores it (a negative size, a taken position, an
   aggregate on any field type, a field of another object) - nothing is
   "corrected". **Where the reference answers its own database's error**
   (`INTERNAL_SERVER_ERROR` with Postgres text: an id that exists, `name:
   null`, `isVisible: null`, a view id that is not a uuid) the engine refuses
   by name: those words are an accident of another database. A filter operand
   or a field type the probes did not cover is refused by name.
5. **Side effects as observed**: `createView` makes nothing under the view but
   the groups of a grouped view (rule 2); a change of the group-by field
   destroys every group and makes the new ones with new ids (rule 5);
   `destroyView` takes everything that belongs to the view with it and
   `destroyViewFilterGroup` the filters inside (rule 6). Refused by name: the
   destroy of a view that a navigation item or a widget of the stored state
   points at, and of a filter group that holds another group (open 1 and 7).
   Plural mutations are all or nothing (rule 8).
6. **One stored truth.** A view and each of its children is stored once; the
   GraphQL answer, the flat row of an event and the state reads are all read
   from that one row. No second copy to keep in step. The importer is extended
   to bring what the flat row has and the GraphQL selection does not (doc 14
   section 4.4: 30 keys for a view; the REST routes of section 6 answer flat
   rows) - what cannot be imported exactly makes the kind of event that needs
   it refused by name, not approximated.
7. **A write is one transaction**: the rows, the collection hashes that move
   (the table of doc 14 section 4.2, each a fresh opaque token: rule 11), and
   the engine's own event of the change, together or not at all. The frontend
   sends batches as concurrent single mutations: two writes of one workspace
   never interleave, and a conflict is retried, as in the record engine.
8. **Events** (rule 13): after the commit every open stream of the workspace,
   the writer's own included, gets the `metadataEvents` frames of the write -
   per kind of row, with `updatedCollectionHash`, flat rows, `updatedFields`
   and `diff`; a cascade announces only the row that was asked. The stream
   also gets the empty `next` every 30 s the reference sends. Delivery is in
   this process (one gateway); reaching other processes is the change feed's
   job and is not built here. An API key does not subscribe (the reference's
   words).
9. **After a write** (rule 12) `FindAllViews` and `FindMinimalMetadata` answer
   with the change, the other state reads are untouched, and `updatedAt` of a
   written row moves (`createdAt` never).
10. **REST is not served** (`/rest/metadata/...`): refused as today; where the
    gateway is configured to forward what it does not serve, a forwarded
    non-GET to `/rest/metadata` or a forwarded `/metadata` mutation marks the
    stored state stale, and that is tested.
11. **The reference is written only by the tool's own views**, as in WP-064a
    (marker, clean-up, before/after proof), and **never soft-deleted**.

## Part A - the rule (pure, stage 1)

A pure crate (`crm-views`, no engine, no I/O): given the caller (flags, kind,
user workspace), the stored rows it needs (the view, its children, the fields
and their types and options, the object's label-identifier field, what points
at the view) and one mutation with its coerced input, it returns one of:

- the **effects**: rows to create, change and remove; the answer in the
  reference's shape; the events in the reference's order; the collections
  whose hash moves;
- a **refusal** in one of the four forms, word for word;
- **unsupported**, with the reason (refused by name).

Ids and times the server makes come from a source the caller of the rule
passes in, so the rule is deterministic under test. No object, field or flag
is named in code: the operand tables per field type, the messages, the
fill-ins and the hash table are data derived from the recordings by a script
(as `derive-enforcement.mjs` does), and a test holds data and recordings
together.

Tests: every clause from a recording, and **the recordings themselves as a
table** - every `M.*`, `M2.*`, `G.*`, `E.*` and `W.*` case whose stored
"before" can be rebuilt from the recordings (say how many can and why the
rest cannot): the rule's outcome equals the recorded answer (ids and times
the server made excepted, by position) and the recorded events.

Also in stage 1, as a note for the supervisor (`eck/docs/notes/view-editing.md`):
how a view row and its children are stored and changed in `crm-state` today
and after this package (decision 6), what the importer must add, where the
gateway routes a `/metadata` mutation, how the stream registry gets a frame
to every stream of a workspace. **Stage 1 ends there: stop and report.**

## Part B - the engine (stage 2, on the supervisor's word)

- `crm-state` / `crm-store`: the write of decision 7.
- `crm-import`: what decision 6 needs.
- The gateway: the seventeen mutations on `/metadata` behind the same gate as
  the records (identity, then the caller's computed permissions, then the
  rule, then the store); the events of decision 8; decision 10.
- The twin tool: the plan of `view-writes-observe.mjs` run against our
  gateway and compared case by case with the recordings (the same classes as
  `perm-twin.mjs`: equal, refused by name, not compared with its reason,
  different), and a live twin of the gesture chains against the reference and
  our gateway side by side.

## Acceptance

1. The offline table of Part A: 0 different.
2. The twin: every recorded case run against our gateway - 0 different, no
   "same class, other text"; the live twin of the gesture chains (table and
   board) equal in answers, state reads and event frames; the reference left
   as found (the before/after proof), nothing soft-deleted.
3. In a browser, no Node: the demo user hides and moves a column, renames a
   view, makes a view and a board, changes the group-by field, saves a filter
   and a sort, destroys the view - and a second signed-in session sees each
   change arrive without a reload (`first-boot.mjs` extended, or a tool like it).
4. A refused write makes no store call (test); the state reads that must not
   change do not (the 19 start-up reads before and after a chain: only the two
   of rule 12 differ); the existing oracles unchanged (state replay, record
   replay, twin writes, the store-call net).
5. Tests, fmt, clippy `-D warnings`, the fork guard, the secret search.

## Out of scope

UNLISTED views and everything viewer-dependent; calendar, list and widget
views; view field groups; favourites and every other navigation item; page
layouts; soft deletes; REST; object and field metadata writes; delivery of
events to another process.
