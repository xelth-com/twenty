# WP-062  Workspace state: imported, and `/metadata` reads answered from it

Phase: 4    Depends on: WP-060, WP-061, WP-050    Executor: Sonnet worker; the supervisor reviews the diff

(WP-063 of the first cut is folded into this package: the stored form is
only proved by serving from it.)

## Objective

The gateway answers the frontend's read operations on `/metadata` - the
definitions with their labels and icons, views, page layouts, navigation and
command-menu items, applications and their components - from our own store,
equal to the reference, so that the 24 requests every session starts with
stop depending on Node one group at a time.

## What exists

- `eck/contract/v2.59.3/schema/metadata.json`: the endpoint's schema by
  introspection (161 root query fields, 307 mutations).
- `eck/contract/v2.59.3/schema/full-selection/`: for every root query field,
  a query that asks for everything; `eck/contract/v2.59.3/non-record-state/`:
  the 338 answers, to the API key and to a session, and `runs.json`.
  `eck/docs/upstream/11-schema-and-callers.md` section 3 is the table: which
  field answers to whom, how much, and whether the two answers are equal.
- `eck/docs/upstream/10-non-record-surface-observed.md`: which operations the
  frontend actually sends, their texts are in the corpus
  (`eck/corpus/v2.59.3/*.jsonl`).
- The store (`crm-store`), the importer and its mark (`crm-import`), the
  gateway's native serving of records (`crm-gateway/src/native.rs`).

## The design: a normalised copy of what the API answers

The same view, layout or field appears in many answers (`getViews`,
`getView`, `minimalMetadata`, `currentWorkspace`). Stored answer by answer it
would be kept many times and go out of step at the first write. So:

1. **Entities.** Walking an answer with the schema beside it: an object whose
   type has an `id` field and which carries an id is an *entity*. It is
   stored once, under (type name, id), with its scalar fields and its
   embedded objects that are not entities; where a field holds an entity or a
   list of entities, the stored value is the reference or the list of
   references, in the answer's order. The same entity met again is merged
   field by field; two sightings that disagree on a field's value are a
   **conflict**: reported with both paths, never resolved silently.
2. **Roots.** For each root query field run at import: its name, its
   arguments in a canonical form, and the answer's top as references or as
   an embedded value.
3. **Reading** is the reverse: a request's root field with its arguments is
   looked up; the selection is walked over the stored entities, following
   references, in the order of the selection; `__typename` wherever asked.
   A field with arguments inside a selection, an argument form of a root
   field that was not imported (a filter, a page smaller than the list), a
   fragment on a type the stored value is not: each either follows a rule
   proved on the recorded answers or is refused by name.
4. **Validation.** A request is checked against the schema snapshot before it
   is answered: an unknown field or argument gets the reference's own
   validation error (ask the reference for its exact shape once, record it);
   what cannot be reproduced exactly is refused by name.

Fields with arguments the frontend uses (`objects(paging: ...)`, connection
types with `edges` and `pageInfo`): find each form in the corpus, and serve
the forms whose result is the whole stored list; anything else is refused.

## Which fields

Workspace state only - the root query fields that answer **the same to the
key and to the session** in document `11` (58 of them; the importer reads
them with the API key). Not here: anything about the caller (`currentUser`,
`my*`, `currentUserSessions`), the agent-chat fields, fields refused to
both, billing. `currentWorkspace` is imported (its parts answer to the key)
but not served yet - it is asked inside `GetCurrentUser`, which belongs to
the identity packages.

The answer for an id (`getView(id)`, `getPageLayout(id)`,
`getPageLayoutWidget(id)`, ...) is served from the entity of the list
collection, **if** the import shows them equal for every id of the list (the
importer asks each one once and compares); where they differ, that field is
imported and served per id.

## When the stored state is no longer the reference's (development mode)

Until view editing is native (WP-064), a mutation on `/metadata` still goes
to the reference - and then the reference has moved and our copy has not.
The rule: **a forwarded `/metadata` mutation marks the stored state stale**,
in the store, unless it is on the short list of operations that change no
workspace state (the list is data, each entry with the evidence: page-view
analytics, the live-update registrations, the sign-in exchange, the
application token pair). While the mark is set, every state read is
forwarded (or refused, per `ECK_CRM_UNSERVED`) and the log says why;
`crm-import --state` imports again and clears it. Never a stale answer.

## Shape of the code

- A new pure crate **`crm-state`** (no I/O, no dependency on the store):
  the schema snapshot reader, the normaliser, the reader/projector, request
  validation. It is developed and proved first, with its own small target
  directory, on the committed answers - before anything touches the store.
- `crm-store`: two tables (entities; roots) and the stale mark, written in
  one transaction per import, with events as for records.
- `crm-import`: `--state` (and `--state-only`): runs the full-selection
  queries, normalises, stores; `--verify` asks again and compares.
- `crm-gateway`: `ECK_CRM_NATIVE_STATE` (`off` by default): a POST to
  `/metadata` whose every root field is a served state read is answered
  natively with `x-eck-served: native`; everything else goes the way it goes
  today. Loopback only, like native record serving.

## Acceptance

1. **Round trip, pure, no server** (`cargo test -p crm-state`): every
   committed answer of a field in scope is normalised into one store; each
   full-selection query is then read back and equals its recorded answer
   exactly, key order included. Conflicts: none, or each listed in the notes
   with what it means. The test asserts how many answers and entities.
2. **The corpus's own queries, pure**: every `/metadata` read operation of
   the corpus whose root fields are in scope is read from that same store and
   compared with its recorded answer; differences are explained one by one
   as drift between the two recordings (a view edited by a session script)
   or are defects. Count: read / equal / refused by reason / different.
3. **Live**: a fresh `--state` import, `--verify` with 0 differences; then
   the corpus replay with `ECK_CRM_NATIVE_STATE=on` beside native records:
   the state reads `different 0`, twice, and the operations of the start-up
   sequence that are in scope **answered natively**, not refused.
4. **The stale mark**: an executed gateway test - a forwarded mutation sets
   it, state reads are no longer served, a re-import clears it; a listed
   no-state operation does not set it.
5. `fmt`; `clippy -D warnings` on every crate touched; `check-fork-diff.sh`;
   the record oracle still `different 0`.

## Notes to write (`eck/docs/notes/workspace-state.md`)

What is an entity and what is not, with counts per type; the conflicts; the
argument forms served and refused; the per-id fields and whether they equal
the list's items; the validation errors as the reference gives them; the
replay table per operation; timings of `ObjectMetadataItems` and
`FindAllViews` natively beside the reference.

## Out of scope

Any mutation of workspace state (WP-064). The caller (WP-065, WP-066).
Recomputing `collectionHashes` after a write. Subscriptions. Serving the
frontend's files.
