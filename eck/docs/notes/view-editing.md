# View editing: the rule and what stage 2 must build (WP-064, stage 1)

Written 2026-11-22 with the pure crate `crates/crm-views`. Parts (a) and (b) describe what is built and tested; parts (c) to (f)
are **proposals for the supervisor**: described, not built. "Doc 14" is `docs/upstream/14-view-writes-observed.md`; recordings are
`contract/v2.59.3/view-writes/<part>/<case>.json`.

## What exists after stage 1

| piece | where |
|---|---|
| the rule (pure: no engine, no I/O, no clock, no random source) | `crates/crm-views/src` (`apply.rs` the seventeen mutations, `coerce.rs` what GraphQL itself rejects, `rules.rs` the four forms of a refusal, `rows.rs` the stored rows) |
| its data: messages, codes, inner errors, fill-ins, operand tables, limits, hash table, the flag | `compat/view-rules.json`, derived by `corpus/tools/derive-view-rules.mjs` (`--write`, `--check`) |
| the table of the recordings with the stored state each case met | `crates/crm-views/tests/recorded/cases.json`, `meta.json`, derived by `corpus/tools/derive-view-cases.mjs` (`--write`, `--check`) |
| tests | `tests/recorded.rs` (the table), `tests/clauses.rs` (each clause from the recording it names, controls, the data file against the recordings) |

The function: `apply(rules, caller, context, meta, stored, mutation, source) -> Outcome` where `Outcome` is `Effects` (rows to put and
remove, the answer, the event frames, the collections whose hash moves, each with a token from `source`), `Refusal` (HTTP status and
the whole body in the reference's words) or `Unsupported` (a code of `REASONS` and a detail). `Source` makes ids, the time and tokens.

**The stored rows (WP-064 decision 6).** A view and each child is **one flat row** with the keys of the flat entity of an event
(doc 14 4.4): `ViewRow` 30 keys, `ViewFieldRow` 19, `ViewFilterRow` 15, `ViewFilterGroupRow` 11, `ViewSortRow` 11, `ViewGroupRow` 11
(`rows.rs`). `Row::to_value` IS the flat row of an event; the GraphQL object is the same keys (the frontend selects some) and, for a
view, its six lists (`view_json`); the state reads are the same rows read by `viewId`. Keys the present import does not have are
`Option`, `None` after an import, and are listed by the data file (`flat.not_in_the_import`):

| kind | keys the import lacks |
|---|---|
| view | `createdAt`, `updatedAt`, `deletedAt`, `isSystemSideEffect`, `openRecordIn`, `workspaceId` |
| viewField | `applicationId`, `universalIdentifier`, `workspaceId`, `isSystemSideEffect`, `overrides`, `relationTargetFieldMetadataId` (the 2.59.3 fragment does not select it) |
| viewFilter, viewSort, viewGroup | `applicationId`, `universalIdentifier`, `workspaceId` |
| viewFilterGroup | `applicationId`, `universalIdentifier`, `workspaceId`, `createdAt`, `updatedAt`, `deletedAt` |

## (a) The rule clause by clause

1. **Which mutations.** The seventeen of the frontend (`create/update/destroy` of view, view field(s), filter, filter group, sort,
   group(s); only the plural of view fields and groups). Anything else, and `destroyViewField` (its hashes were never observed),
   is `unsupported`. Rec.: `schema/view-schema.json`; doc 14 2.1.
2. **Coercion (HTTP 400, no `data`).** Variables are coerced against the schema of the data file in graphql-js's order: required
   value, null in a non-null place, scalar, enum (with its "did you mean", `suggestionList`), unknown key. Rec.: all 26 `400` cases.
3. **Who (rule 15).** A user without the flag `VIEWS` (data: `who.flag`) is refused `FORBIDDEN` on any write to a WORKSPACE view and
   on making one; the key and a flag holder may. A key making an UNLISTED view gets the same words as making a workspace view.
   Rec.: `who/W.*` (255 cases).
4. **Decisions 2 and 3.** UNLISTED, a view type other than TABLE or KANBAN, an object the caller may not read: `unsupported`
   (except where the recordings show the refusal: a flagless caller on someone else's UNLISTED view, sharing one's own).
4a. **Fail closed on what the rule was not told.** A view whose object is not in `Meta` is `unsupported` (`object-not-readable`: the rule
   was told nothing about it), never "readable"; the label-field rule does not skip itself for it. A field not in `Meta` is the recorded
   `NOT_FOUND` where a probe shows that lookup (`relation_lookups_seen`), `unsupported` otherwise.
4b. **Engine-owned default views (key INDEX).** The observation wrote only views it made (key null); the corpus shows no INDEX view
   written (table below). A write to an INDEX view's row or to a child of one is `unsupported` (`index-view-not-observed`) unless the
   data file lists the mutation as seen answered on one (`index_views.observed_mutations`: empty); `destroyView` of one never.
5. **`createView` (rules 2, 3).** Fill-ins from the data; a board gets one group per option (positions 0..n-1, visible), a many-to-one
   relation one group with `fieldValue ""`; nothing else is made. Rec.: `M.life.createView-minimal`, `G.kan.createView`, `G.kan.groupby-owner`.
6. **`createView` checks.** `INDEX` is reserved and one exists (two inner errors); a board needs a group-by; an invalid group-by gives
   the view entry and the `viewGroup: View not found` entry; an unknown object is `NOT_FOUND`. Rec.: `M.probe.createView.*`.
7. **`updateView` (rule 4).** Writes the keys named; `{}` and an unchanged value change nothing (no row, event or hash); the `id`
   argument wins over `input.id`; empty name, `groupLoadLimit` outside 8/25/50/100 and `kanbanColumnWidth` under 150 are `BAD_USER_INPUT`.
   Rec.: `M.probe.updateView.*`, `H.ab.*`.
8. **Group-by (rule 5).** A `mainGroupByFieldMetadataId` in the input destroys every group and makes new ones (new ids; SELECT: options,
   relation: one empty group, null: none); events `UPDATED view` / `DELETED viewGroup` x n / `CREATED viewGroup` in three frames. The
   group-by type is checked on any view; a board needs one when made or when `type` is sent, **not** when it is taken away alone.
   Rec.: `G.kan.groupby-*`, `G.kan.to-*`, `V.kan.groupby`, `H.refused`.
9. **`destroyView` (rule 6, 13).** Removes the view and all six kinds of children; one event, `DELETED view`; answer `true`.
   Rec.: `E.destroy.*`, `V.tbl.destroy`, `V.kan.destroy`.
10. **View fields (rule 10).** One per field and view (a lookup excepted); a lookup only on a many-to-one relation; the label field
    is visible, has the lowest position (strictly: nothing else at or below it) and is never an extra column; a new field is not put
    below it; checked on the whole batch, row by row, with the inner errors in the recorded order. A tie of a *new non-label* field
    with the label field is accepted. Updating another field below the label is accepted (and then the label field cannot be touched).
    Rec.: `M2.label.*`, `M2.createViewField.*`, `M.probe.createViewField.*` (run as the plural, see below), `M.probe.createManyViewFields.*`.
11. **Sorts.** One per field and view; `direction: null` on update is refused; a bogus `subFieldName`, a field of another object are
    stored. Rec.: `M.probe.*ViewSort.*`, `G.sort.*`.
12. **Filter groups.** Not its own parent (update); an `input.id` that differs from the argument finds nothing; destroy removes the
    filters inside and announces only the group. Rec.: `M.probe.*ViewFilterGroup.*`, `G.group.*`, `V.tbl.group-destroy`.
13. **Filters.** Operand by field type (`operands.supported` where a refusal listed them; `operands.observed` otherwise), default operand
    by type, the value by operand (ISO date, number, array of options, uuid-or-variable; any JSON for text), a group of another view
    accepted. Rec.: `M.probe.createViewFilter.*`, `M2.createViewFilter.*`, `G.filter.*`.
14. **Groups.** A group needs a grouped view (an unknown view answers the same words); a duplicate value, a taken position stored;
    a batch is all or nothing. Rec.: `M.probe.*ViewGroup*`, `G.kan.group-*`.
15. **Refusals first.** Lookups (`NOT_FOUND`, with the `RELATION_UNIVERSAL_IDENTIFIER_NOT_FOUND` sub-code where a referenced id is
    missing) come before the metadata engine's rules; a refusal makes no effect, no event, no hash.
16. **Hashes (rule 11).** The collections of `hash_moves` (data) each get a fresh token; every event carries the token of its
    collection. Rec.: the `*.after.json` of 15 clean single writes (`rule_11_...` in `clauses.rs`).
17. **Events (rule 13).** One frame per kind of row of the write, in the order recorded; `UPDATED` carries `updatedFields` (sorted keys
    that changed, `updatedAt` excepted) and `diff`; cascades are silent. Rec.: `events/V.stream.*`, segmented by `V.marks.json`.

**Evidence from the singular mutations.** `createViewField`, `createViewGroup` and `updateViewGroup` are refused by name (decision 1),
but 39 recordings of them are the only evidence for clauses of the plural mutation the frontend sends, which validates the same way.
The table therefore also runs them as the plural with one input (`compare_via`): 35 equal, 4 refused by name, 0 different.

## (b) What is `unsupported`, and why

The codes (`rules::REASONS`; a test checks every code a recorded case produced is listed):

- `mutation-not-served`: the 16 others of doc 14 2.1 (every `delete*`, the singular create/update/destroy of fields and groups, view
  field groups, `upsertViewWidget`) and any unknown name.
- `index-view-not-observed`: any write to a view with a key (INDEX) or to a child of one; see the table below.
- `view-type`: a view made or switched to CALENDAR, LIST or a widget type (the two recorded calendar refusals included), any write to
  a stored view of such a type, the `calendar*` keys.
- `unlisted`: making, turning into, or writing to an UNLISTED view (decision 2), other than the recorded refusals of rule 3 above.
- `object-not-readable`: a view of an object the caller may not read (decision 3), or of one the rule was told nothing about.
- `guest-and-no-view`: a caller without the flag naming a view or child that does not exist (doc 14 open 4).
- `reference-database-error`: an id that exists (create), `name`/`isVisible`/`position`/`size`/`value`/... null, a view id that is no uuid for
  `updateView`/`destroyView` (decision 4). A filter-group id that is no uuid is `NOT_FOUND` (recorded), not an error.
- `lookup-not-recorded`: a referenced id that does not exist, for a mutation and argument no probe covered (the 18 seen are in the data
  file as `relation_lookups_seen`; e.g. an unknown aggregate field on create).
- `operand-not-observed`, `value-not-observed`: a filter on a field type or operand the probes did not cover (observed: TEXT, BOOLEAN,
  DATE_TIME, EMAILS, FULL_NAME, RATING, MULTI_SELECT, RELATION - see `operands.observed`), a value of a kind not seen for that pair.
- `not-observed` (with its detail): `destroyViewField` (hashes); `translations`; a type change without a group-by key while a group-by
  is stored; the group-by set to what it already is; an invalid group-by on a view that is *made* as a table; a group-by field of a
  type or object the probes did not cover (**a SELECT of another object**: the probes used a TEXT field of another object); key INDEX on
  an object with no INDEX view; `groupLoadLimit` or column width outside their limits on **create**; `direction: null` on sort create;
  a filter group moved to another view; a filter group that holds a group (open 7); a view that a navigation item or widget points at
  (open 1); `fieldMetadataId` of a view group update; `relationTargetFieldMetadataId` on a view field update; the same group twice in a
  batch; a view that holds view field groups is answered (fine) but one is never written.
- `row-shape`: a stored row or an input that does not fit the row types.

Table (`tests/recorded.rs`, `cargo test -p crm-views --test recorded -- --nocapture`): 564 cases, 389 equal, 175 refused by name, 0
different. 553 are the recorded mutations of the five parts of `view-writes` plus 11 of the corpus sessions (below); the 88 reads
(`GetView*`, lists, `W.seen.get.*`) carry no effect and are not in it.

### The engine-owned default views (key INDEX): what the corpus shows

Scan of every view mutation in `corpus/v2.59.3/*.jsonl` (`corpusCases` in `view-rules-lib.mjs`, run by `derive-view-rules.mjs`), the key
of the written view taken from the session's own recorded `FindAllViews`:

| mutation | on an INDEX view | on a view with key null | answered |
|---|--:|--:|---|
| `updateViewField` (hide, show, aggregate on "All People", "All Companies": sessions 02) | 0 | 8 | ok |
| `updateView` (group-by of the board "By Stage": session 05) | 0 | 3 | ok |
| every other view mutation | 0 | 0 | not recorded |

11 view mutations in all, none on an INDEX view: "All People" and "All Companies", which the frontend edits first, have key null in this
workspace, and the INDEX views are other rows (34 of 390 in `FindAllViews`). So the corpus gives no INDEX write an answer, and the rule
allows none (`index_views.observed_mutations` is empty, derived, with the scan in `index_views.corpus_scan`). The 11 corpus mutations are
in the table: the stored "before" is rebuilt from the session's first `FindAllViews` (all views with their lists, read before the first
write) and the recorded answers of the mutations before it; the caller is the session's `demo-admin` (the demo user, all flags). 11 equal.

## (c) Storage: how a view is stored today, and what must change

**Today** (`crm-state`): an answer of the reference is walked with the schema; an object whose type has an `id` is an *entity* kept once
under (type name, id), a field that holds an entity stores a reference (`norm.rs`); roots are keyed by (field, arguments) and hold
references (`State::root`). A `View` entity is therefore the GraphQL selection merged over all sightings, its six lists are lists of
references to `ViewField`, `ViewFilter`, ... entities, and `getViews`, `FindMinimalMetadata.views` and `collectionHashes` are stored roots.
`reader.rs` walks a request's selection over that copy. Nothing writes it after the import (`crm-import --state`).

**Proposal.**
1. Six stored kinds (`view`, `view_field`, `view_filter`, `view_filter_group`, `view_sort`, `view_group`) hold the flat rows of `rows.rs`,
   keyed by id, with an index on `view_id`; `view_field_group` keeps what `ViewFieldGroupRef` keeps. These are the truth.
2. The reader serves `View`, `ViewField`, ... **from those rows**: the nested lists are the rows with that `viewId`, `getViews` /
   `getView` / `getViewFields(viewId)` ... are queries over them, `FindMinimalMetadata.views` is `{id, type, key, objectMetadataId}` of
   them. The six entity types of the present normalised copy are no longer stored (no second copy to keep in step); every other entity and
   root stays as it is (rule 12: the other 17 reads never change).
3. `collectionHashes` is a stored root of 43 `{collectionName, hash}` rows, imported once; a write replaces the tokens the rule names
   in `hash_moves`. The tokens of `fieldMetadata`, `objectMetadata`, `navigationMenuItem` move without a change of what those reads answer.
4. A write is one transaction: puts and removes of `Effects`, the new tokens, and the engine's own change-feed event, as in
   `crm-exec` / `crm-store` (two writes of a workspace never interleave; a conflict is retried). `Stored` for the rule is read inside it:
   the view, all its children, every row whose id the request carries, the field groups, and `pointed_at` from the stored navigation items.
5. **Importer.** The flat keys the import lacks (table above) come from `GET /rest/metadata/{views,viewFields,viewFilters,viewFilterGroups,
   viewGroups,viewSorts}` (doc 14 section 6: cursor pages of 60, flat rows with `workspaceId`, `applicationId`, `universalIdentifier`,
   `isSystemSideEffect`, `openRecordIn`, `overrides`, `navigationMenuItemIds`). The REST row is the base; the GraphQL import is compared
   on the shared keys and a disagreement is a conflict as today. `workspaceId` and a child's `applicationId` could be filled from the
   session and the view; a child's `universalIdentifier` cannot: where a row lacks it, an `UPDATED`/`DELETED` event of it and a
   refusal that names it (`flatEntityMinimalInformation`) cannot be exact, and that write is refused by name (decision 6).
6. After a write the roots are right because they are derived (2), except the hash tokens (3), which the write sets.

## (d) The gateway: where a `/metadata` mutation goes today, and where stage 2 routes it

Today `crm-gateway/src/state.rs` (`verdict`, branch `OpKind::Mutation`) does **not** refuse a `/metadata` mutation: unless every root
field is on the data file's list of operations that change no workspace state, it **marks the stored state stale and forwards** to the
reference (`StateVerdict::Forward`); with no upstream there is nothing to forward to. The only refusal of a mutation by name is for a GET
(`identity.rs`, `gate_get`). Stage 2: in that branch, before the stale mark, a request whose root fields are all among
`frontend_mutations` of `view-rules.json` becomes a new verdict `Write`, handled in the order of the records: identity (`caller.rs`), the
caller's computed permissions (`crm-perm::compute` gives `Caller.flags`; the key gets Admin's), `Meta` (field types, label field, INDEX
views, `readable` per object from `crm-perm`), `Stored`, `apply`, then the store transaction, then the frames. A forwarded non-GET to
`/rest/metadata` and any other forwarded mutation keep marking the state stale (decision 10).

## (e) The stream: a frame to every stream of a workspace

`crm-gateway/src/stream.rs` holds `Streams { inner: Mutex<HashMap<stream_id, Entry{session, queries}>> }`; `response()` is an
`unfold` over `Comment -> Next -> Tick` and has no way to be handed a frame. Proposal: `open()` creates a bounded `tokio::sync::mpsc` channel
per stream and keeps the sender in `Entry` (with the session's workspace id); the `Guard` carries the receiver; `response()` does a
`select!` of the receiver, the 12 s comment and a new 30 s empty `next`, and writes a received frame as
`event: next\ndata: {"data":{"onEventSubscription":{eventStreamId, objectRecordEventsWithQueryIds:[], metadataEvents:[...], queueJobEvents:[], __typename}}}`.
`Streams::publish(workspace, frames)` walks the entries of the workspace (the writer's own included; an API key never has one) and
`try_send`s each frame; a stream whose channel is full is dropped, the client reconnects and resyncs (doc 14 4.3), which is why the hashes
exist. UNLISTED filtering (per entry user) is the later package. One process only; other processes are the change feed's job.

## (f) Where the specification or doc 14 is wrong or incomplete

- **Group-by "other object".** Doc 14 2.5 and rule 10 say a group-by field "of another object" is refused. The three probes
  (`kanban-groupby-other-object`, `updateView.groupby-other-object`, `H.refused`) used a **TEXT** field of another object, so they show
  that a TEXT field is refused, not that the object matters. The rule refuses TEXT, accepts SELECT / many-to-one on the view's own object,
  and says `unsupported` for the rest.
- **A board always needs a group-by** (rule 10) is wrong for an update that takes it away alone: `G.kan.groupby-null` is accepted (the
  view stays a board). The refusal comes when a board is made or `type` is sent. And the group-by type is checked on a TABLE too (`H.refused`).
- **One view field per field and view, "also with `isCanonical:false`"** (2.5): a non-canonical duplicate of the label field answers only
  "A non-canonical view field cannot use the label identifier field" (`same-field-noncanonical`).
- **Label field.** Doc 14 says "lowest position"; the recordings need *strictly* lowest for the label row itself (a duplicate label field at
  the same position is refused), while a new other field at the label's position is accepted, as is an update of another field below it.
- **Hash table (4.2)** has no row for a plain `createManyViewFields` on an existing view (only the lookup was recorded alone; the
  `createView + createManyViewFields` row mixes two writes) and none for `destroyViewField`. The data takes the lookup's four for the first
  (`inferred: true`: moving more than the reference is harmless, fewer leaves a client stale) and refuses the second.
- **Nested lists in answers** (`viewFields` of an `UpdateView` answer) come in the database's physical order (a changed row moves to the
  end); they cannot be reproduced and the table compares them as sets by id. A client must not depend on the order.
- **Answers about someone else's UNLISTED view carry empty lists** (`W.admin.member-unlisted.rename`): the answer, like the reads, is
  viewer-dependent. The recorded rows of such a view are therefore not "the stored lists".
- **`destroyViewFilter` answers the destroyed row with `deletedAt` set** (G.filter.destroy); doc 14 2.3 says "the row (destroyed ...)" without
  the detail. `destroyViewSort`, `destroyViewFilterGroup`, `destroyView` answer `true`.
- **Spec decision 3** says the permission check is before the first store call; the recordings do not settle whether permission or lookup comes
  first for a caller without the flag naming a missing row (doc 14 open 4): `unsupported`. For a caller with the flag, permission cannot be told
  from lookup, so lookup answers.
- **Order of refusals of different classes** (coercion, lookup, rule) when two apply is not observed anywhere; the rule uses
  coercion, permission, lookup, metadata rule. Only single faults were probed.
- **The key's flags.** Doc 14 gives the key Admin's role; the rule is given `Caller.flags` and the table gives the key Admin's flags. That is
  `crm-perm`'s to compute in stage 2, not observed for the key (its `getApiKeyRoles` flag lists are empty).
- **The order of the recordings.** The recordings carry no clock; the table places each case by the line of the observation tool's source that
  makes it (`view-rules-lib.mjs`, `planOrder`) and rebuilds each stored "before" by replaying the recorded answers in that order. The one case
  doc 14 names as order-sensitive (`M2.label.update-size`) is equal, which is the check of the method.


## Stage 2a: the state (WP-064, pure; 2026-11-22)

`crates/crm-state` (now depending on the pure `crm-views`, nothing else) holds a view as **one flat row**, answers every read about
a view from that row, takes the effects of a write, and gives its rows out in a new format. No store, gateway, importer run or request
to the reference. `cargo test -p crm-state -p crm-views`, `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` for the
two crates are clean; `crm-views` itself is unchanged (564 cases, 389 equal, 175 refused by name, 0 different).

### What is stored now, and how it is read

| what | stored as | read as |
|---|---|---|
| a view and its five kinds of children (`view`, `viewField`, `viewFilter`, `viewFilterGroup`, `viewSort`, `viewGroup`) | `ViewState.rows: (Kind, id) -> Held { ord, row: crm_views::Row, absent }` | `State::doc(type, id)` builds the GraphQL object from the row: the flat keys the row has, the six nested lists as references, `View.isCustom`, `ViewField.isOverridden` |
| `MinimalView` | not stored | `State::doc("MinimalView", id)`: `{id, type, key, objectMetadataId}` of the view row |
| the roots `getViews`, `getView`, `getViewFields`, `getViewField`, `getViewFilters`, `getViewFilter`, `getViewFilterGroups`, `getViewSorts`, `getViewGroups`, `getViewGroup` | not stored | `State::top(field, args)`: derived from the rows, only in the forms that were imported (the others are refused as before) |
| `FindMinimalMetadata.views` | not stored | all views, in physical order |
| `collectionHashes` | `State.hashes: Vec<(collection, token)>` (43, in the reference's order) | spliced back into the `minimalMetadata` root by `State::top`; `apply_effects` replaces tokens |
| view field groups | stay entities (`ViewFieldGroup`, 38) plus `ViewState.field_group_order: view -> [group id]` | `ViewFieldGroup.viewFields` is derived from the rows with that `viewFieldGroupId` (38 of 38 groups equal the recorded list, set and order) |
| everything else (every other entity and root) | unchanged | unchanged |

`Held.absent` is the set of keys of the flat row that no source of the import had. In the row they are `None`, which is not `null`: the
reader leaves them out of the document, so a selection of one is refused as before (`View.createdAt is not in the imported state`).
Nothing is filled in. `View.isCustom` is "made by the workspace's own application": the importer finds that application from the views
that GraphQL says are custom (all of them must agree; none of the not-custom views may come from it, or the import of views stops) and the
state keeps it in `ViewState.custom_application_id`; without it `isCustom` is refused. `ViewField.isOverridden` is "the row has
`overrides`" (GraphQL `isOverridden: false` is stored as `overrides: null`; `true` without the overrides stops the import).

**Orders** (found in the recordings; three different ones, which one stored order could not give):

* The nested lists of a `View`, the whole-table roots (`getViewFilters`, ...) and `MinimalMetadata.views` are the **physical** order of
  their table: every row has `ord`, the place in it. The normaliser makes `ord` by merging the orders the answers show (each nested
  list, each whole-table root, `MinimalMetadata.views`) into one total order; two answers that contradict each other are a `Conflict`
  (none in the recordings). A row that is written moves to the end (`next_ord`): the finding of stage 1 (f), extended to every list.
* `getViews()` is sorted by (position, id): the 79 views are, and the three tied positions are in id order.
* `getViewFields(viewId)` is sorted by (position, id): one of the three recorded lists (13 fields, four ties, in id order) differs from the
  nested physical order of the same view, so the two cannot be one stored order. Only these recordings show it (ties by id 4 of 4);
  a tie-break by `createdAt` fits them equally. It is the weakest rule here, and it is a rule of this engine, not observed in the reference.

### The normaliser

The walk of an answer is unchanged (so sightings still merge and conflict field by field). At `finish()` the entities of the six types
and `MinimalView` are taken out and made into rows (`viewimport.rs`):

* `finish()` is now `Result<(State, Vec<Conflict>), StateError>`: the import of views stops, with the reason, when a view's list was never
  selected (`view X: viewFilters was never selected`), a listed child was never selected with its fields, a child is listed by no view
  (or by another one), a key is not a key of the flat row, a row does not fit its type (`Row::from_value`), `MinimalMetadata.views` and
  the views are not the same set, or anything left in the copy still refers to a type that is gone.
* `Normaliser::ingest_rest(kind, rows)` takes the flat rows of a REST list route (all pages). **The REST row is the base**; a key both
  have must agree (numbers by value) or it is a `Conflict { first_path: "REST", second_path: "GraphQL" }` (the REST value is kept); a row only
  one source has stops the import of views (`ViewFilter: 1 row(s) only the REST list has (first: ...)`). A kind given as an empty list is
  given: GraphQL's rows are then "only GraphQL has". With no REST for a kind the rows are GraphQL's alone and the keys only REST has stay absent.
* **The REST list recordings are trimmed** (`"data": {"_trimmed": true, "items": 60}`): there is no REST list to build rows from. The merge
  is proved (`tests/views_state.rs`) on the single rows the recordings do have: the view of the REST calls, as the frontend's `GetView`
  answered it after the rename (GraphQL: 24 of the 30 keys; the six it lacks are exactly `flat.not_in_the_import.view` of the data file)
  against the REST row after the rename (patch, empty patch: **agreement, 0 conflicts, all 30 keys present**), against the REST row from before
  the rename (**one conflict, `name`**, REST kept), against REST lists with another view, with no view, and with a filter no view lists
  (**stops with the reason**). Stage 2b's import run is the proof for the lists.

### The store format (version 2)

`State::to_stored() -> StoredState` and `State::from_stored(StoredState)` replace `from_rows` for the store (`STATE_FORMAT = 2`; format 1,
which had no number, is any store that was written before). `from_stored` of another format is an error that names the format and the
command (`import the state again (crm-import --state-only)`): no converter and no second reader.

| field | content |
|---|---|
| `format` | `2` |
| `entities` | `(type, id, text)`, as before, **without** the six types and `MinimalView`; text is JSON with its key order |
| `roots` | `(field, canonical arguments, text)`, as before, **without** the ten row roots; the `minimalMetadata` root no longer holds `views` or `collectionHashes` |
| `view_rows` | `StoredViewRow { kind: "view" \| "viewField" \| ..., id, ord, text }`: `text` is the flat row as JSON with **only the keys the import had** (an absent key is a missing key; `null` is `null`) |
| `hashes` | `(collection name, token)` in the reference's order (position matters: it is the order of `collectionHashes`) |
| `control` | `revision`, `next_ord`, `custom_application_id`, `field_group_order: [(view id, [group id])]` |

`from_stored` also checks that every child names a view that is there, every listed view field group is an entity, and every `ord` is below
`next_ord`. Stage 2b writes `view_rows`, `hashes` and `control` (the revision is what its transaction compares) with the entities and roots it
writes today; one row per view row keeps a write at the size of the rows it changes.

### Applying a write, and what the rule needs from a state

* `State::apply_effects(&Effects) -> Result<State, StateError>`: the removes (a destroyed view field group is an entity: it and its place in
  `field_group_order` go), the puts (a put row moves to the end; a key that was absent and is still `None` stays absent), the new tokens, `revision + 1`.
  Effects that change nothing return the state as it is, revision untouched. An effect that does not fit (a row to remove that is not there, a
  collection without a token, a child whose view is not there afterwards) is an `Err`, and the caller keeps its state (`&self` is never changed).
* `State::write(rules, caller, context, readable, mutation, source) -> Result<Written, StateError>`: `stored_for` + `meta_for` + `crm_views::apply`
  + `apply_effects`. `Written::Applied { state, effects }`, `Refused`, `Unsupported`; the last two give no state: the engine keeps the one it has.
* `State::stored_for(&variables) -> Stored`: every view and every row whose id (any uuid anywhere in the variables) the request names, a row's
  view too, each view with its six lists and its view field groups, and `pointed_at`: the views that a stored `NavigationMenuItem.viewId` or a
  `viewId` anywhere in a `PageLayoutWidget.configuration` points at (29 views in the recordings).
* `State::meta_for(&readable) -> Meta`: fields (object, type, universal identifier, option values in order, relation type) from the `Field`
  entities, objects (label field) from the `Object` entities, the INDEX view of each object from the rows; an object or field whose needed key
  differs by where it was seen is left out (the rule then refuses by name). **Proved equal to the table of stage 1** (`meta.json`): 846 fields, 48 objects.

### Public interface of `crm-state`, before and after (stage 2b's first task)

`crm-store`, `crm-exec`, `crm-gateway` and `crm-import` do not compile against this; nothing of them was built.

| before | after |
|---|---|
| `State { entities, roots }` | `State { entities, roots, views: ViewState, hashes, revision }` (a struct literal needs `..State::default()`) |
| `State::entity(type, id)` serves every entity | the same, but `None` for the six view types and `MinimalView`: use **`State::doc(type, id)`** (Cow; entity or row document) |
| `State::root(field, args)` | still the stored roots only; **`State::top(field, args) -> Option<Value>`** is what a read uses (derived row roots, `minimalMetadata` with `views` and `collectionHashes`) |
| `State::entity_counts()` | the same, without the 7 types |
| `State::from_rows(entities, roots)` | kept (entities and roots only, no views); the store uses **`to_stored` / `from_stored`** and `StoredState`, `StoredViewRow`, `StoredControl`, `STATE_FORMAT` |
| `Normaliser::finish() -> (State, Vec<Conflict>)` | **`-> Result<(State, Vec<Conflict>), StateError>`**; new `ingest_rest(kind, rows)`. `entity_ids("View")`, `entity_count()` still count the entities seen while ingesting, view types included (the importer's per-id requests are unchanged) |
| - | `State::{apply_effects, write, stored_for, meta_for, pointed_at, check_links}`, `viewstate::{ViewState, Held, KINDS, flat_keys, type_of, kind_of, list_of, is_row_root, is_row_type, Written}` |
| `Reader::{new, read, root_fields}` | unchanged signatures; the reader answers from `doc`/`top`; `Refusal` kinds and messages unchanged |
| `Cargo.toml` | + `crm-views = { path = "../crm-views" }` |

What stage 2b must also do: the importer asks the per-id forms from the **normaliser's** entity ids as today, then calls `ingest_rest` for the six lists
(at the reference's page size) before `finish()`; the store's `replace_state` diffs rows, tokens and control as well as entities and roots; **a read of
the id of a destroyed view is refused by name** (`getView(id)` is `argument-form`), whereas the reference answered it (`E.destroy.after.getView`): decide
in 2b whether the gateway answers that read itself; `ViewFieldGroup` rows are never written here (only removed with their view).

### The round trip (tests/roundtrip.rs)

Every one of the 104 recorded answers (91 plus the 13 parts of `currentWorkspace`) is read back from the state **equal as text, key order
included**. The numbers the test asserts changed where entities became rows, and no answer changed:

* entities **4686 -> 3851**: the six types and `MinimalView` are rows now (View 79, MinimalView 79, ViewField 663, ViewFilter 2, ViewGroup 12,
  ViewFilterGroup 0, ViewSort 0 = 835);
* roots **92 -> 73**: the 19 that list view rows are derived (`getViews`, `getView` x3, `getViewFields` x3, `getViewField` x3, `getViewFilters`,
  `getViewFilter` x2, `getViewFilterGroups`, `getViewSorts`, `getViewGroups`, `getViewGroup` x3);
* new: 79 + 663 + 2 + 0 + 0 + 12 rows, 43 tokens, revision 0; `ViewFieldGroup` 38 stays an entity; the 19 conflicts (12 + 7) are unchanged.
* `tests/corpus.rs`: **read 93, equal 65, refused 18, different 10**, the same paths of drift: unchanged. The other tests of the crate: unchanged.

### The chains (tests/chains.rs, `corpus/tools/derive-view-chains.mjs`, `tests/chains/chains.json`)

The recordings of each run (gestures, mutations, effects, events) in the order the tool ran them, with the checkpoints (`*.after.json`)
placed after the case of the same id (`step`) or where the tool's source calls `checkpoint(...)`; `chains.json` is derived and `--check`ed.
Each write is run through `State::write` on a state built from the recorded answers, server-made ids bound by position from the answers of the
writes that made them, times and tokens from the test's source. After each checkpoint the state is asked what the recording says:

1. `hashesChanged`: the collections whose token differs from the previous checkpoint;
2. `minimalViewsOfThisTool`: the views of the run in `FindMinimalMetadata.views` (by the bound ids);
3. for a full checkpoint, `changedReads`: **the recordings keep only the difference** of the 19 start-up reads against the last full read of the run
   (a count and up to 24 collapsed paths such as `/data/getViews[id]/viewFields[id]/isVisible x1`), **not the answers** (the brief's "whole of
   `FindAllViews` and `FindMinimalMetadata` for 23 writes" is not in the files). The same difference of the same two reads of the state is made with
   the tool's own diff (`diffPaths` / `collapsePaths`, ported) and compared: count and set of paths.

| | gestures | mutations | effects | events | all |
|---|--:|--:|--:|--:|--:|
| writes in the chains (of the 564 cases; `who`, `hashes` and the corpus have no checkpoints) | 72 | 236 | 10 | 20 | **338** |
| accepted by the reference | 71 | 101 | 9 | 20 | 201 |
| refused by the reference and by the rule | 1 | 131 | 1 | 0 | 133 |
| **refused by the reference and made by the rule** | 0 | 0 | 0 | 0 | **0** |
| accepted by the reference, applied by the rule | 70 | 66 | 7 | 17 | 160 |
| accepted by the reference, **not applied** by the rule | 1 | 35 | 2 | 3 | 41 |

The 41 not applied: `mutation-not-served` 33 (every `delete*` - a soft delete cannot be reproduced and the rows stay in ours -, the singular
`createViewField` / `createViewGroup` / `updateViewGroup`, the view field groups), `unlisted` 2, `not-observed` 1 (`destroyViewField`), and 5 refusals
`NOT_FOUND` that follow from an earlier one that was not applied (the row it names was never made). A window with one of these, and any write
that touches a view an earlier one touched (149 writes), is **not covered**: the state of the reference moved where ours did not. Nothing was
weakened: a check is covered or it is not.

| check | covered | equal | different | not covered |
|---|--:|--:|--:|--:|
| hashes moved (70 checkpoints) | 62 | 62 | **0** | 8 |
| views of the run in `FindMinimalMetadata` (70) | 64 | 64 | **0** | 6 |
| `FindAllViews` against the last full read (24 full checkpoints) | 12 | 12 | **0** | 12 |
| `FindMinimalMetadata` against the last full read (24) | 12 | 12 | **0** | 12 |

70 applied writes lie in a window whose hashes were compared, 36 in one whose reads were compared (a write is counted in the window of the checkpoint
after it). The 12 full checkpoints that are not covered are those whose window held one of the writes above (gestures 6, mutations 4, effects 2). A control
(`a_chain_with_a_write_missing_is_seen`) leaves `G.field.hide` out of the gestures and the checks do see it. **0 different among the covered.**
Two things the chains settled: the first run found the checkpoints of a loop of the tool (`G.kan.groupby-owner/-poc/-stage`) placed after all three writes
instead of each after its own (fixed in the derivation: a step checkpoint follows its case), and after a write the rule answers differently the later
writes on that view are no longer compared (the first run reported them as differences; they were consequences).

### Refused by name (nothing becomes servable by accident)

The reader refuses what it refused: `getViews(objectMetadataId: ...)`, `getViews(viewTypes: [])`, the id of a view that is not stored, `getViewSort(id)`
and `getViewFilterGroup(id)` (not served roots), a key the import did not have (`View.createdAt` after a GraphQL-only import of the frontend's `GetView`,
`View.isCustom` without a known custom application) - `tests/views_state.rs`, `what_the_reader_refused_before_it_still_refuses`; and the 18 refusals of the
corpus test are unchanged. New refusals, all at import or at `from_stored`/`apply_effects`, none at a read that worked: those of "The normaliser" above, a
stored state of another format, a stored row that does not fit its kind, an effect that does not fit the state.

### What turned out wrong or incomplete

* **Stage 1 (c)** proposed rows that hold the keys the import lacks as `Option`: an `Option` cannot say "absent" from "null"; the state keeps the set of absent keys
  (`Held.absent`) and a missing key in the stored text. `isCustom` and `isOverridden` are in no flat row (the data file's 30 and 19 keys) and are derived (above).
* **The specification's "every read from that one row"** holds for the content; the **order** of a list is not in the row: a view's lists, the whole-table roots and the
  minimal list are the physical order (`ord`), `getViews` and `getViewFields(viewId)` are sorted by (position, id). The stage 1 note's finding "nested lists come in the
  database's physical order" is true of every nested list, and also of `FindMinimalMetadata.views`, which is neither `getViews`' order nor sorted by position.
* **Doc 14 / the brief**: the REST list recordings are trimmed and the `*.after.json` files hold differences, not answers (above).
* The hash row of a plain `createManyViewFields` (`inferred: true`) is exercised by the chains (`G.dup.createManyViewFields`, `G.tbl.created` ...) and
  agrees with the reference wherever the window was covered; 2b's live twin still settles the flag.
* `ViewFieldGroup` is not a row: it stays an entity, and `View.viewFieldGroups` is a stored order list. Nothing here writes one; if a later package edits
  field groups they belong in the rows.

## Stage 2b-1: the engine carries the new state (WP-064, 2026-11-22)

The engine crates build and run on the state as stage 2a left it (format 2: views as flat rows), the importer brings the REST rows of the six
view lists, a fresh import of the state from the reference is in a copy of `wp069-store`, and what a reader sees did not change. **No view write
is served**: a `/metadata` mutation is still forwarded and marks the state stale, as before.

### What changed in each crate

| crate | change |
|---|---|
| `crm-store` | depends on the pure `crm-state` (for the stored form only). `StateImport` carries `format`, `view_rows`, `hashes`, `control` (built by `StateImport::from_stored(State::to_stored(), ...)`); `replace_state` refuses another format and diffs **view rows and the control row** as well as entities and roots, each change with its event; `read_state_rows` gives back a `crm_state::viewstate::StoredState`; `StateMark` carries `format`, `revision`, `view_rows` (mark version 2; a mark of version 1 is read as "format 1" and nothing more). Tests: `tests/state.rs` (4, and one `#[ignore]`d inspection of a real store) and 2 new unit tests |
| `crm-import` | `TwentyApi::rest_get` (default `None`: an API with no REST routes, the mocks); `HttpApi::exchange` is the one request loop (pacing, retries) for `post` and `rest_get`; `fetch_state` reads the six lists (`/rest/metadata/<kind>s?limit=60[&starting_after=<last id>]`, cursor pages, read to the end, `totalCount` checked against the rows read, a list that does not end stops the import), hands each to `Normaliser::ingest_rest` and calls `finish()` (now a `Result`: its reason stops the import and nothing is written); `import_state` writes `State::to_stored()`; `verify_state` compares view rows (place and text), tokens and control as well; the report says the view rows, the REST lists (rows/pages) and the keys of the flat rows no source had. Tests: the REST lists page by page and in agreement; a disagreement is a conflict (REST kept); a row only REST has stops the import; a wrong `totalCount` stops it |
| `crm-gateway` | `StateServing::open` stops with a message when the mark's format is not 2 (`crm-import --state-only --from <the reference> --key-file <file> --to <store directory>`); `current()` loads with `State::from_stored`; `Outcome::AnsweredWithErrors` is answered as `{errors, data}` (below). Test: a store of format 1 (a version-1 mark written straight into a store) is not opened and the message names the command; after the import of format 2 the same store opens |
| `crm-state` | the one change the brief asked for in part 5: `State::not_found` and `Outcome::AnsweredWithErrors` (reads by id of a row that is not there). Test in `tests/views_state.rs` against the recordings. Nothing else; `crm-views` untouched |
| `crm-exec`, `crm-difftest` | no change (neither uses `crm-state`) |

### The store format as written

Besides `crm_state_entity` and `crm_state_root` (unchanged in form: the six view types and `MinimalView` are no longer among the entities, the ten row roots are not roots):

* `crm_state_view_row`: one row per view row, record id `<kind>/<id>`, fields `kind` (`view`, `viewField`, ...), `row_id`, `ord` (int), `text` (the flat row as JSON with only the keys the import had);
* `crm_state_control:current`: `text`, JSON `{hashes: [[collection, token], ...] (the reference's order), next_ord, custom_application_id, field_group_order: [[view, [group ids]], ...]}` - the revision is not in it, it is the mark's;
* `crm_state_mark:current.data`: version 2 with `format` (2), `revision`, `view_rows`, besides what it had;
* `crm_state_event`: `what` is now `entity`, `root`, `view_row` or `control`. The definition of that one field is `OVERWRITE` (every other definition is `IF NOT EXISTS`, which would have left the old assertion in an existing store and refused the new events); an old binary opening a store that a new one defined only loses the right to write `what` values it does not know.

`replace_state` is one transaction as before (entities, roots, view rows, control, events, mark with a new generation). A forwarded mutation still sets `stale` in the mark.
**A store of format 1 is not opened for native state**: run on the real store before the import, the gateway stopped at start with
`native state: the stored workspace state is of format 1, this gateway reads format 2; import the state again: crm-import --state-only --from <the reference> --key-file <file> --to <store directory>`.
No converter, no second reader: the importer writes format 2 over a store of format 1 (the old entities of the six types and the roots by id of the rows go by the same diff: 1,675 rows removed in that import, mostly those).

### The real import with REST (reference at `http://127.0.0.1:3411`, the key, 50 requests a minute)

`crm-import --state-only` on a copy of `wp069-store`: **1,952 requests in 2,347 s** (1,934 as before + 18 REST pages), 1,081 root answers, 2,925 entities, **756 view rows**
(View 79, ViewField 663, ViewFilter 2, ViewGroup 12, ViewFilterGroup 0, ViewSort 0); written 757 created, 39 updated, 1,675 removed, 3,967 unchanged. Exit 0.

* **REST lists** (route rows/pages): views 79/2, viewFields 663/12, viewFilters 2/1, viewFilterGroups 0/1, viewSorts 0/1, viewGroups 12/1. The cursor parameter is `starting_after=<id of the last row>` and the pages are ordered by id (they say nothing about the physical order). `totalCount` was the number of rows read in all six.
* **Conflicts: 19, all as before** (12 `Role`, 7 `Application`: sightings of one entity from two roots differ). **None among view rows**: every key that both GraphQL and REST had agreed, in 756 rows.
* **Rows only one source has: none** (the sets of ids are equal in all six kinds; no soft-deleted row appears in either).
* **Keys still absent after the real import: none.** Every key of a view (30) and of the five child kinds is in every row (REST brings the six keys that GraphQL lacks). `View.isCustom` is derived from the custom application `c2a8c66c-6085-41e3-a809-38b0d6dc515a` (all the custom views agree, none of the others comes from it); `ViewField.isOverridden` agreed with `overrides` in all 663 rows.
* The store afterwards: mark format 2, revision 0, 756 view rows, 43 hash tokens, `next_ord` 756, 79 field group orders; `State::from_stored` of what the store holds is accepted.

### The three things of part 5

1. **Navigation items and widgets name the views they point at.** All 23 stored `NavigationMenuItem` entities carry the key `viewId` (1 of them names a view; the others are `null`); all 257 `PageLayoutWidget` entities carry `configuration`. `State::pointed_at()` on the real state returns **29 views, all of them stored views** (the same 29 as in the recordings). Stage 2b-2 can trust `pointed_at` as a complete answer for this workspace and refuse `destroyView` of those 29 by name; it must still refuse by name when a state lacks either key (not the case here). Inspect a store with `ECK_WP064_STORE=<dir> cargo test -p crm-store --test state -- --ignored --nocapture inspect`.
2. **A read by id of a row that is not there** is answered as the reference does, for the roots whose recording shows it: `getView`, `getViewField`, `getViewFilter`, `getViewGroup`, `getViewFieldGroup` (HTTP 200, `{"errors":[{"message":"View (id: <id>) not found","extensions":{"code":"NOT_FOUND","userFriendlyMessage":"An error occurred."}}],"data":{"<root>":null}}`; the field group's message is `View field group with id <id> not found`). The condition: the state holds views at all, the root is one of these five, the only argument is `id` and it is a uuid, and `State::top` has no row. Equal as text to the `E.destroy.after.*` recordings (test), and **equal to the live reference** for an id that exists nowhere (5 of 5 byte-equal, status 200; a control run before the change showed the gateway refusing all five). `getViewSort` and `getViewFilterGroup` by id are not served roots at all (the reference's NOT_FOUND for them is recorded too, but this engine cannot answer them for a row that exists, so both are refused by name whatever the id, as before), and an id that is not a uuid is refused by name (the reference answers a database error there, decision 4). The lists by the id of a view that is gone (`E.destroy.after.list.*`, `[]`) are not reads by id: still refused by name.
3. **The three orders after the fresh import.** The recorded reads are equal as text to the reference's live answers: the state replay is **93 equal, 0 refused, 0 forwarded, 0 different** (it includes `FindAllViews`, `FindMinimalMetadata`, `FindFieldsWidgetViews`, `FindTableWidgetViews`, 5 asks each). What each order rests on, as the import now shows it: the **physical order** (`ord`) of the nested lists, of the whole-table roots and of `MinimalMetadata.views` is merged by the normaliser from those answers, and it stops on a contradiction - the real import did not stop, so the three kinds of answer agree on one total order for the 756 rows; REST adds nothing to it (its pages are ordered by id). `getViews()` by (position, id) and `getViewFields(viewId)` by (position, id) rest on the recorded answers only; the live replay being equal says they hold for today's data too (79 views, 663 fields), but it is one workspace's evidence and the tie-break of `getViewFields(viewId)` remains the weakest rule of 2a.

### The oracles

| oracle | expected | now |
|---|---|---|
| state replay (`native-state-replay.mjs --b-key-file`, a key of ours issued with the Admin role, gateway on `127.0.0.1:3480`) | 93 equal, 0 refused, 0 forwarded, 0 different | **93 equal, 0 refused, 0 forwarded, 0 different** (run twice: before and after the change of part 5.2) |
| record replay (`native-replay.mjs --identity`, demo user) | 390 equal, 92 unsupported, 2 different (`workflowRun` totals) | **390 equal, 92 unsupported, 2 different** of 484: the two are `FindManyWorkflowRuns` and `AggregateWorkflowRuns` (`workflowRun` totals 662 against 609 at the reference after the corpus was recorded, known drift). A first run of the copy gave **339 equal, 92 unsupported, 53 different**: the 51 other differences were `companies` (totals 599 against 600, and every page that sorts the extra row in): the copy of `wp069-store` holds a company `a0690000-0000-4000-8000-000000000069` "wp069 store check" (created 2026-11-21T17:39:59Z by the store-opening check of WP-069, in no reference). Asked of both (`companies` created since 2026-11-21): the reference 0, ours 1 (that row). It was destroyed in the copy (through the gateway, as the key of ours), the replay run again: the numbers above. It is a record of the copy, not of the state, and not the stage's doing |
| first boot without Node (`first-boot.mjs`, demo user, gateway on 3480, no upstream) | People table, 80 rows | **80 rows**; 55 API requests: native 33, answered by identity 10, refused by name 10, 2 streams (as WP-067); 2 console errors |
| tests, one crate at a time | all pass | crm-state and crm-views 61 passed; fmt and `clippy --all-targets -D warnings` clean for crm-state, crm-views, crm-store, crm-import, crm-gateway (`views_state` 7, one new; `corpus` read 93, equal 65, refused 18, different 10, as before); crm-store 102 passed (4 new, 4 ignored of which one new); crm-import 30 passed (2 new); crm-gateway 128 passed (1 new); crm-exec 80 passed; store-call net (`store_calls.rs`, `ECK_WP067_NET_STORE` a copy of the imported store): 4,645 cases, 2,658 equal to the recording, 0 wrong (the same numbers as WP-067) |

The record replay starts its own gateway (`--port 3481`) on the same store, so the gateway on 3480 was stopped for its run; the state replay and the first boot ran against the gateway on 3480.
A gateway killed with `taskkill` leaves the store's `LOCK`: it was deleted before the next start (a stale lock of the copy). The replay tools wait 10 s for a gateway to come up; the first start after a kill took longer once and the replay was started again.

### What stage 2b-2 meets (the code as it stands)

* **Where a write enters the gateway.** `StateServing::handle` (`crates/crm-gateway/src/state.rs`), the `OpKind::Mutation` branch: today every mutation not on the no-state list marks the state stale (`stale()`) and returns `Forward`. A view write is a branch before that one: all root fields among the seventeen -> identity and permissions (`Native::computed_of`, `permissions.rs`) -> `State::write(...)` on `current()`'s `Arc<State>` -> the store -> swap the in-memory state -> frames. `Native::enable_state` / `StateServing::open` is where the state is loaded and checked for format 2.
* **What the store lacks.** `Store` has `replace_state` (the whole state diffed) and `mark_state_stale`. A write needs a `Store` method that, in one transaction, compares the mark's `revision` with the caller's, then writes the changed `crm_state_view_row` rows (delete + insert, as `plan_state` does for a changed row), the removed rows, the `crm_state_control:current` text (new tokens, `next_ord`, `field_group_order`) and the mark with `revision + 1`, with the events (`what` `view_row` / `control` exist; the engine's own event of the change for the stream is not stored yet). `plan_state`'s view-row and control parts are the pieces to reuse (they key on `(kind, id)` and compare `ord` + text). The mark's `generation` is what `current()` uses to decide to reload: a write by this process either keeps the generation and swaps `loaded` itself, or changes it and is reloaded; a write by another process is told by `revision`.
* **What the state gives.** `State::write(rules, caller, context, readable, mutation, source)`, `stored_for`, `meta_for`, `apply_effects`, `to_stored` (2a). The control row changes with every write (tokens, `next_ord`), so it is written each time (43 tokens, 79 orders: small).
* **The reads in between.** A view read after a write is served from the swapped state: `Reader` takes `&State`; the not-found answers of part 5.2 hold for a destroyed view with no further work (its id is no longer a row).
* **Left as found.** `crm_state_event` has no reader; `stream.rs` sends no frame. REST mutations and forwarded `/metadata` mutations still mark the state stale: with a write path they must keep doing so for what is not served.
