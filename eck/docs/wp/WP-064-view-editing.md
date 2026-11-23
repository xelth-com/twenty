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

## Stage 2 - the supervisor's decisions on the stage 1 proposals (2026-11-22)

Stage 1 (`crm-views`, `eck/docs/notes/view-editing.md`) is accepted. Its
proposals (c)-(f) are decided as follows; stage 2 is split so that the first
half needs no database engine.

**Stage 2a - the state, pure (`crm-state` has no engine in it).**

- The six kinds of the note's part (c) are stored as the flat rows of
  `crm-views::rows`, keyed by id; `View`, `ViewField`, ... and the roots
  `getViews`, `getView*`, `FindMinimalMetadata.views` are **read from those
  rows**; the six entity types leave the normalised copy. Everything else of
  the state stays as it is.
- `collectionHashes` is stored as tokens a write replaces.
- `State` gains the one way a view write changes it: applying the `Effects` of
  the rule (puts, removes, hash moves) and giving back the state after. A
  state revision (a counter) moves with every applied write.
- The normaliser builds the rows from the two sources of an import: the
  GraphQL answers (as today) and the flat rows of the REST list routes (doc 14
  section 6). The REST row is the base; a key both sources have must agree
  (a disagreement is a conflict, reported as today); a row only one source has
  stops the import of views with the reason. A key neither source has stays
  absent, and a write that needs it is refused by name.
- **No converter and no second reader.** A store whose state was imported
  before this package is not opened for native state: the gateway says so at
  start, with the command that imports the state again. Reads never go through
  two code paths.
- Proof, pure: the round trip of every recorded state answer stays equal **as
  text, key order included** (`tests/roundtrip.rs`), from a state built by the
  new normaliser out of the recorded GraphQL answers and the recorded REST rows
  (`contract/v2.59.3/view-writes/rest/`; where the recordings lack a REST list
  the test says so and stage 2b's import run is the proof); and the chains of
  the stage 1 table applied to a `State` answer `FindAllViews` and
  `FindMinimalMetadata` as the recorded `*.after.json` do (hash tokens and
  server-made ids by position).

**Stage 2b - the engine.**

- The store: the rows of the state are written by a view write in one
  transaction with the new tokens, the state revision and the engine's own
  event of the change. The transaction checks that the stored revision is the
  one the gateway's in-memory state has; if it is not (another process wrote),
  the gateway reads the state again and applies the rule again. After the
  commit the gateway swaps its in-memory state for the new one, and only then
  sends the frames. Writes of one workspace are serialised in the process.
  One gateway process per store is still the rule of this engine; this check
  only makes a second writer safe, not fresh.
- The gateway (note part d): a `/metadata` request whose root fields are all
  among the seventeen becomes a write; a document that mixes one with anything
  else is refused by name. Order: identity, the caller's computed permissions
  (`VIEWS` among its flags as `crm-perm` computes them; per object, readable
  or not), `Meta` and `Stored` from the in-memory state, the rule, the store,
  the frames. With native identity off there is no caller: view writes are
  refused by name (unlike records, nothing here was ever served unchecked).
- The stream (note part e): a bounded channel per stream, `publish` to every
  stream of the workspace, a stream whose channel is full is closed (the
  client reconnects and resyncs by the hashes), the empty `next` every 30 s.
- The importer: the REST list routes, as the key, at the reference's page
  size; the rule above for rows only one source has.
- The data file's `inferred` hash row (a plain `createManyViewFields` on an
  existing view) is settled by the live twin: recorded, derived, the flag gone.
- One sanctioned write to an existing view of the reference, for the default
  views nobody could observe (stage 1 review, item B): on ONE view with key
  `INDEX`, each kind of `updateView` the frontend sends that the corpus does
  not already show (rename, icon, compact, the board options that apply),
  each immediately written back to its recorded value; never `destroyView`,
  never a type or visibility change. The before/after state proves the view is
  as found, `updatedAt` and the hash tokens excepted.

**Stage 2b split (2026-11-22, after stage 2b-1).** Stage 2b-1 (done) made the
engine carry state format 2 and import the REST lists. The rest is split so
that each part fits one worker:

- **2b-2 - the write path, against our gateway only.** The store transaction,
  the gateway routing and gate, the stream, and the twin of every recorded
  case run against our gateway (acceptance 1, 2 without its live half, 4, 5).
  No request to the reference except the reads of the existing oracles.
- **2b-3 - the live half.** The live twin of the gesture chains (reference and
  our gateway side by side), the `inferred` hash row and the two orders only
  the reference settles, the sanctioned INDEX-view observation, the WP-067
  twin writes on the final build (acceptance 2 live).
- **2b-4 - the browser.** The browser run with a second session, no Node
  (acceptance 3); then the merge of the whole branch.

**The supervisor's decisions after the first run of 2b-3 (2026-11-22).**

- *The order of the nested lists.* The reference shows a view's children in
  two orders. `FindAllViews` keeps the order the rows were made in, whatever
  is updated later. The answer of a mutation lists them in its database's
  physical order: an updated row moves to the end. `FindMinimalMetadata.views`
  is in that physical order as well. These orders come from the reference's
  heap and cache, not from anything the client asks for; the frontend orders
  children by `position`. Decision: **one stored order, the order the rows
  were made in** - a row's place is given when it is created and an update
  never moves it, for every kind. No second number and no new state format.
  `FindAllViews`, the state reads and the cascade events then follow the
  reference as text. In the twins (offline and live), **only** these lists
  are compared as sets of rows by id, every row still compared as text: the
  children's lists inside a mutation's answer, and `FindMinimalMetadata.views`.
  Each path compared this way is named in the tool and in the note. The
  browser run (2b-4) checks that the column order on screen is the
  reference's.
- *A write to an INDEX view.* Its event and its hash row were not observed,
  and a guess is not served. The override of the first rename is already on
  "All Rockets", so a rename and its write-back now leave that view exactly
  as found. The three kinds (`name`, `icon`, `isCompact`) are observed once
  more on that view only, with a second session listening and the hashes read
  after each write, under the same expected-after-state check and the same
  stop. Then the event and the hash row are derived. Until then an INDEX
  write is refused by name.
- *The gateway's death on Windows error 1450* (inside tokio's I/O driver,
  while another build used the machine; not seen again without one) is
  recorded as known, not fixed in this package.

**The supervisor's decisions after 2b-3b (2026-11-22).** The last live run
gave answers 71/71, hashes 71/71, frames 70/71, and 60 of 71 state reads
different, only in the order of a view's children in `FindAllViews`. The
reference shows them in the order they were made only until a create or a
destroy under the view; after that, in its physical order. That is its cache
being rebuilt from its heap. A restart of the reference would rebuild every
view's cache the same way, and nothing in an import shows the heap order of a
view's children. So no stored order can follow the reference in general, and a
second stored number would only fit the history of one run.

- **List order is not part of the contract for these lists:** a view's
  children (`viewFields`, `viewFilters`, `viewFilterGroups`, `viewSorts`,
  `viewGroups`, `viewFieldGroups`), in `FindAllViews`, in `FindMinimalMetadata`
  and in a mutation's answer, and `FindMinimalMetadata.views`. Our engine
  serves one stable order: the order the rows were made in, and at an import
  the order `FindAllViews` shows. Every comparison (the round trip where it
  needs it, the offline and live twins, the state replay) compares exactly
  these lists as sets of rows by id, each row still compared as text, with
  the paths named in the tool. By the same reasoning, the order of the events
  of one cascade within one frame (the groups a group-by change or a switch to
  a table destroys) is compared as a set; the frontend applies each event on
  its own. Every other list stays compared in order. No state format 3.
- **The importer does not stop on an order contradiction** among these lists
  (for example `FindAllViews` and `FindMinimalMetadata.views` placing a view
  differently). It takes the order of `FindAllViews` and counts and reports
  each contradiction as a finding, not as a conflict. Any other disagreement
  still stops the import of views.
- **The contract the client sees is checked in the browser (2b-4).** The
  frontend orders columns, groups and views by `position`, which the live twin
  shows equal to the reference's. In the browser, the on-screen order after
  each gesture must be the order by `position`.
- **The first override on an INDEX view stays refused by name.** Its event was
  never observed, and observing it would leave an override on a second INDEX
  view of the reference. This refuses a rename, an icon or a compact toggle on
  every INDEX view without an override. It is recorded as a follow-up, not
  observed in this package.

From the review of 2b-1, binding on 2b-2:

- The state revision restarts with every import, so the transaction compares
  the mark's **generation and revision** together, never the revision alone.
- The mark, the rows and the control are read in **one** read when the
  in-memory state is (re)built (today `read_state_rows` reads the mark in a
  query of its own, and assumes format 2 when there is no mark: with writes
  that is no longer good enough - no mark is an error there).
- A failed transaction is classified from its per-statement errors (a revision
  that moved, a `TransactionConflict` - read again and apply the rule again -
  against a fault - refused), as `eck/docs/notes/surrealdb-4.0.1.md` says the
  Rust SDK reports them.
- The copy `wp069-store` holds a company `a0690000-0000-4000-8000-000000000069`
  ("wp069 store check") the reference does not have; `wp064-store` no longer
  does. New store copies are made from `wp064-store`.

## The supervisor's decisions after 2b-4 (the package is accepted, 2026-11-22)

Stage 2b-4 gave every expected number on the fresh base `wp064-store2` and the
browser run passed (12 gestures, two sessions, no reload). The branch is
merged (`ea243827bd`). Decided:

- **The importer's lost override is a defect that was fixed, not a finding
  about the reference.** A store imported by a build before `2a49ea87fc`
  lacks the override of "All Rockets"; `wp064-store2` is the only base, and
  the older copies are deleted.
- **The rename of an INDEX view is not a gesture of the stock frontend.** No
  screen offers it; the tool had to send the document from the page. The
  refusal by name stays, and the first override on an INDEX view is a
  follow-up of low priority.
- **Filter and sort chips on a second screen.** With the same view open, a
  filter or a sort saved elsewhere shows as an unsaved difference (`Reset` /
  `Update view`), and the chip appears when the view is entered again, with
  no request. The events arrive and equal the reference's (live twin, 156
  events), so this is taken to be the frontend's own handling of an open
  view. It was **not** compared with the reference in a browser; that
  comparison is a follow-up, and until it is made nobody may state that the
  reference behaves the same.
- **A board shows no cards.** The record query of a board
  (`opportunitiesGroupBy`) is refused by name, as before this package; view
  editing made it visible. It is the next thing a user of the demonstration
  meets, and gets its own package.
- **No oracle rests on the number of requests of a first boot** (41 to 54 in
  five runs of one build); the 80 rows and the classes of the answers are the
  oracle.

## Stage 3 - the findings of acceptance round 1 (2026-11-22)

A panel of four outside reviewers read the package and all four said HOLD
(`eck/collab/wp-064/`: the brief, the four replies, `state.md` with the
supervisor's judgement of every finding). **The "accepted" above is
withdrawn**: the package is merged but not accepted until stage 3 is done and
the same reviewers have read it again. Binding on stage 3, in this order:

A. **The stale mark and the routing** (blocker; reproduced on a gateway with
   no upstream: a view mutation inside a root fragment, and the stock
   `createOneField`, each marked the stored state stale, after which every
   state read was refused).
   - With **no upstream configured** nothing is ever marked stale: a
     `/metadata` request that would be forwarded is refused by name before
     any write to the store. A reference that does not exist cannot have
     changed.
   - A document whose root fields, **resolved through fragments**, include a
     view mutation is never forwarded and never marks anything: it goes to
     the native route, which serves the observed shape and refuses every
     other shape by name (a root fragment is such a shape).
   - A body that is a JSON array (a batch): each element is read; if any is a
     view mutation the whole body is refused by name; with an upstream the
     old rule (mark, forward) stays for a batch that holds none.
B. **Only the observed document is served** (blocker). The native route
   serves a view mutation only when the operation's variable definitions
   (names and types) and the root field's arguments (each argument present
   and bound to the variable of its name, none besides) are the ones the
   recordings show for that mutation; the rule receives the bound arguments,
   never the bare variable map. Everything else is refused by name. The list
   of observed shapes is derived from the recordings, not written by hand.
C. **An unknown commit outcome is reconciled.** Each state change carries its
   own id, written into the mark in the same transaction. After a commit
   error that is not a confirmed conflict the store reads the mark again:
   the change's id is there - the write landed (swap, publish, answer); the
   mark is as it was - nothing landed (`Fault`, refused); the mark moved
   otherwise - `Moved`; the mark cannot be read - the outcome is unknown: the
   answer says so by name, the in-memory state is dropped and every stream of
   the workspace is closed, so that nobody keeps a view of a state that may
   be wrong. A conflict is recognised from the SDK's typed error where it
   gives one, and from the message only for the commit statement itself.
D. **Writers racing, tested.** Kept tests: many concurrent
   `write_state_change` on one mark (one winner per revision, the others
   `Moved`, revisions and event sequences contiguous, nothing doubled); two
   view writes through the gateway at once, one of them a `createView` (each
   answer's ids are the stored rows' ids, the frames in commit order); a
   `Moved` retry of a `createView`.
E. **The caller is computed for the attempt**, inside the lock, again on
   every retry.
F. **Who receives a view event is unsettled** (the observation left it open):
   observe it on the reference - a subscriber who may not read the view's
   object, while another caller edits a view of that object the tool made -
   and make the engine do what was observed. Where it stays unsettled, a
   stream that would have to carry such an event is closed (the subscriber
   reads the state again), never fed and never silently skipped.
G. **A session that ended gets nothing more**: its streams are closed at
   sign-out, revocation and expiry, and a queued frame is not sent after
   that.
H. **A stream's registration has its own identity**: the guard of an evicted
   stream cannot remove a newer registration of the same id.
I. **One workspace**: the importer stops on a view row of another workspace;
   the write guard compares the workspace of the view with the caller's.
J. **The live twin fails when its proof is missing**: a final read that
   throws, a cleanup that could not list, or a final difference outside the
   expected hash tokens is a non-zero exit and a line in the report.
K. **Fail closed on a damaged state**: a duplicate collection name among the
   hash tokens, a missing control record, row counts that differ from the
   mark, a REST row without an id or with one twice - each stops the import
   or the start, by name.
L. **A row removed and put again in one write**: prove by a test over every
   rule that no mutation emits it, or make it an update that keeps the row's
   place.

Not built, recorded: an import cannot overlap a write today (a second process
cannot open the embedded store while a gateway holds it - checked by a run);
with a shared store it could, and that mode needs the replacement guarded by
the mark and the streams invalidated. A process that dies between the commit
and the publication loses the live announcement; reads stay correct.

Every fix starts from a test that fails on the code as merged. Acceptance of
stage 3: those tests, every oracle of stage 2b-4 with its number unchanged,
and acceptance round 2 by the same four reviewers.

## Stage 4 - the findings of acceptance round 2 (2026-11-23)

Stage 3 was merged (`2982118be8`) and read again by the same four reviewers
(`eck/collab/wp-064/`, handoffs 06 to 12). One accepted; two held with new
findings, which the supervisor verified. Binding on stage 4:

A. **The response selection is validated before the rule** (blocker;
   reproduced: `updateView(...)` with no selection set, and with a
   sub-selection on a scalar, were each served AND written, where the
   reference rejects the document). Before any rule is applied: a composite
   result has a selection set, a scalar or an enum has none, every selected
   field exists on its type - at every level and through fragments. Anything
   else is refused by name; nothing is written and no frame is sent.
   Also: **a document that does not parse and names a view mutation is refused
   by name, never forwarded** (today a document our parser cannot read is
   forwarded without a mark when an upstream is configured; a directive on a
   variable definition is such a document - by a run it is refused with no
   upstream, and a test now pins both modes).
B. **No frame after the end, also in flight.** After the liveness check
   returns, the cut flag and the deadline are looked at again before the frame
   is handed to the response; the liveness check takes the time after its
   lookup, not before. **A stream that overflowed is cut at once**: what was
   queued is not drained (its client has lost frames and must read again
   anyway), so that an invalidation of the workspace reaches every stream.
   The old overflow test changes with this decision.
C. **The live twin's final proof compares whole documents.** After masking
   only the hash values that may move, the reads before and after are equal
   as whole documents - order and duplicates included; the path difference is
   for the report only.

Decided, not built: the importer cannot know which workspace it imports (the
key's workspace IS the import), so "rows of one workspace only" is all it can
check; a task that panics after the commit loses the live announcement like a
process that dies there (reads stay correct). The state replay returns to 93
with the fresh base that WP-070 stage 1 imports.

Every fix starts from a test that fails on the code as merged. Acceptance of
stage 4: those tests; the twin against our gateway and the browser run with
their numbers unchanged (every stock mutation still served); one live twin
run that passes the stricter proof; then acceptance round 3.

## Stage 5 - the findings of acceptance round 3 (2026-11-23)

Stage 4 was merged (`13c6b51043`). Round 3: two reviewers accept, one holds
(the fourth answers when its plan reopens). Every round-2 finding is called
resolved. What is left, binding on stage 5 - all small:

A. **The selection check does bounded work.** Today a named fragment is
   checked once per PATH, so a document whose fragments share descendants
   costs exponential work, before the caller's permissions are even looked
   at. Each (fragment, type) pair is checked once and its result reused; a
   cycle is still refused. The nesting depth of a selection is bounded too:
   beyond a stated depth the document is refused by name (the recorded
   documents are a few levels deep).
B. **The keepalive follows the same rule as a frame**: after the liveness
   check on the timer branch the cut flag and the deadline are looked at
   again, so that not even an empty keepalive leaves after the end.
C. **A view mutation's name inside a string or a comment is not a view
   mutation.** The rule for a document that does not parse reads names only
   outside string literals, block strings and comments.
D. The live twin's `--self-check` runs its fixtures before any target check
   or output directory is touched. The comment on `Streams::publish` says
   what the code does (an overflowed stream is cut at once).

Recorded for the hardening before any non-loopback use (not this package): a
maximum body size and nesting depth before a document is parsed at all (the
parser itself recurses).

Every fix starts from a test that fails on the code as merged. Acceptance of
stage 5: those tests, the `crm-gateway` tests, and the twin against our
gateway with its numbers unchanged; then the reviewers who held read it again.

## Stage 6 - the findings of acceptance round 4 (2026-11-23)

Stage 5 was merged (`08038b9b9c`); the reviewer who held read it and calls
every round-3 finding resolved, with three small things left. Binding on
stage 6:

A. **The scan of an unparseable document recovers at every line end.** In an
   unterminated ordinary string a backslash before a bare LF or CR skipped
   the line end, so a view mutation's name on the next line could be missed
   and the document forwarded. A line end ends an ordinary string whatever
   stands before it (LF, CR and CRLF alike); block strings and comments keep
   their own rules. Tests for single requests and for batch members, with and
   without an upstream: a named refusal, no forward, no mark.
B. **The first two chunks of a stream follow the rule too**: the opening
   comment and the first empty `next` are not sent when the registration is
   cut or the deadline has passed before they are polled.
C. The live twin's `--self-check` runs before the tool's libraries apply
   their own target guards (they are loaded only after it).

**The evidence gate that stays open:** the state replay must show 93 equal, 0
refused, 0 forwarded, 0 different on the fresh base of WP-070 stage 1, with
the merged build, before any further run writes to the reference.

Acceptance of stage 6: tests that fail before each fix, the `crm-gateway`
tests, the twin against our gateway unchanged; then the reviewers who held.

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
