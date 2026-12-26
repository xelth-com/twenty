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

Table (`tests/it/recorded.rs`, `cargo test -p crm-views --test it recorded:: -- --nocapture`): 564 cases, 389 equal, 175 refused by name, 0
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
and `getViewFilterGroup(id)` of an id that is not stored (both are served roots now, and WP-085 answers the second as the reference does), a key the import did not have (`View.createdAt` after a GraphQL-only import of the frontend's `GetView`,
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
2. **A read by id of a row that is not there** is answered as the reference does, for the roots whose recording shows it: `getView`, `getViewField`, `getViewFilter`, `getViewGroup`, `getViewFieldGroup`, and since WP-085 `getViewFilterGroup` (HTTP 200, `{"errors":[{"message":"View (id: <id>) not found","extensions":{"code":"NOT_FOUND","userFriendlyMessage":"An error occurred."}}],"data":{"<root>":null}}`; the field group's message is `View field group with id <id> not found`). The condition: the state holds views at all, the root is one of these five, the only argument is `id` and it is a uuid, and `State::top` has no row. Equal as text to the `E.destroy.after.*` recordings (test), and **equal to the live reference** for an id that exists nowhere (5 of 5 byte-equal, status 200; a control run before the change showed the gateway refusing all five). `getViewSort` and `getViewFilterGroup` by id are not served roots at all (the reference's NOT_FOUND for them is recorded too, but this engine cannot answer them for a row that exists, so both are refused by name whatever the id, as before), and an id that is not a uuid is refused by name (the reference answers a database error there, decision 4). The lists by the id of a view that is gone (`E.destroy.after.list.*`, `[]`) are not reads by id: still refused by name.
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

## Stage 2b-2: the write path (WP-064, 2026-11-22)

The engine serves the seventeen view mutations: a store transaction, the gateway route behind the gate, the event stream, and a twin that sends every recorded case to **our** gateway. Nothing was sent to the reference except the reads of the state replay and the record replay; nothing was written there. Branch `eck-wp/064-2a`; four commits (store, stream, route, twin and the two defects it found).

### The store's write and how a failure is classified

`Store::write_state_change(StateChange) -> Result<StateChangeWritten, StateWriteError>` (default: refuses). A `StateChange` is the view rows put (kind, id, place, text as `State::to_stored` gives them) and removed, the entities removed (a destroyed view's view field groups), the hash tokens, the control (its `revision` is the new one, it must be `expect_revision + 1`), the number of view rows and the instant. `StandaloneStore` does it in **one transaction** under the same lock as `apply` and `replace_state`: it reads inside the transaction the mark, the event sequence, the rows and entities the change touches and the control text, compares the mark's **generation and revision together** with the change's (the revision restarts with every import), refuses a mark that is stale or of another format, then writes `DELETE` + `INSERT` of the changed rows, the control, the engine's own `crm_state_event` rows (`view_row` created / updated / destroyed with `before` and `after` as `<place>\n<text>`, `entity` destroyed, `control` updated; the sequence goes on from the import's) and the mark's new revision, view-row count and entity count (the generation is kept).

A failure is told from the per-statement errors, never from `check()`: through the Rust SDK a failed transaction's `.await` does not return `Err`, and `check()` gives statement 1's "not executed", never the cause (`surrealdb-4.0.1.md`). `classify_state_errors` drops the `NotExecuted` echoes; a `TransactionConflict` (or its text "This transaction can be retried"), from a statement or from the commit, is `StateWriteError::Moved`; the mark's generation or revision differing is `Moved`; anything else is `Fault(StoreError)` - a timeout, a statement the database refused, a malformed change, no mark, a stale mark, a row to remove that is not there. A fault is never retried as if the state had moved. Tests: `crm-store/tests/state.rs` (a write lands with its five events; a stale revision and a stale generation are refused and change nothing - including an import in between that restarts the revision at the same number; malformed change, no state and a stale mark are faults) and, in the crate, the classifier on constructed errors and a **real** fault (an event of the table, defined under the store, refuses the rows: `Fault(Statement)`, nothing left behind, the same change lands once the event is removed).

The read: `read_state(store) -> (StateMark, StoredState)` is **one** read (one read-only transaction); no mark is an error (`read_state_rows` is it without the mark). `StateServing::current()` loads from it and keeps the generation and the revision of that same mark; it loads again when the mark's generation **or** revision differs from the loaded one.

### The route and the gate, in order

`StateServing::handle(&Arc<Self>, body, locale, callers)` (`crm-gateway/src/state.rs`, `state/write.rs`). A mutation document whose root fields include one of the seventeen **or one of the sixteen the rule refuses by name** (decision 1) is a view write: it is never forwarded and never marks the state stale (before this stage a refused-by-name `deleteView` marked the state stale with no reference to forward to, and killed every later write). Then, in order:

1. **document shape**: one root field; a document that mixes a view mutation with anything else, or holds several, is refused by name; every argument must be passed as the variable of its name (`id: $id`, `input: $input`: the rule coerces variables by that name), anything else is refused by name.
2. **identity**: the caller the gateway authenticated. With native identity or native writes off (`Native::writes_enabled`) there is no caller and view writes are refused by name.
3. **the caller's computed permissions** (`Native::view_caller`: `crm-perm`'s flags and the objects readable, per request from the stored state; the user workspace of a session is its membership's id, a key has none); a caller whose permissions cannot be computed is refused by name with the reason.
4. the write runs in **its own task** (a client that goes away between the commit and the swap does not leave a committed write unannounced), one at a time per process (`writing`): the state is read (`current_marked`; stale: refused by name), `State::write` = `meta_for` + `stored_for` + `crm_views::apply` + `apply_effects`.
5. **the rule's words**: a refusal is answered as the rule says (HTTP status and body, the four forms), an `unsupported` by name. **Neither calls the store** (test with a counting store: not one `write_state_change`, `replace_state`, `mark_state_stale` or `apply`).
6. the answer is projected through the request's selection **before** the store is written (a selection the answer cannot satisfy, e.g. `isCustom`, is refused by name and leaves no write behind); an update that changes nothing is answered with no store call.
7. `write_state_change`; **moved**: the state is read again and the rule applied again, at most `MAX_ATTEMPTS` (4), then refused by name; **fault**: refused by name, the state in memory untouched, no frame.
8. **the swap** of the in-memory state (unless an import or a reload has already replaced it), and only then the frames (`Streams::publish`).

Tests (`crm-gateway/tests/view_writes.rs`, through `handle`, a counting store, a state with one object and one view): committed, answered through the selection, announced to two streams with the hash the store holds, read back; the rule's refusals (FORBIDDEN, HTTP 400, BAD_USER_INPUT, NOT_FOUND), `unsupported`, a mixed document, two view mutations, no caller, a caller without permissions, an unanswerable selection, a literal argument: **zero store calls, no frame, the revision untouched**; the state moved once (another writer got in: written on top of its state) and always (refused by name after 4 tries, nothing changed); a store fault; an import in between; a stale mark. `tests/state.rs` `the_stale_mark` now says that a view mutation is refused by name and sets no mark, and uses `createOneField` for the forwarded one.

### The stream

`Streams` (`stream.rs`): a bounded channel per open stream (`Caps::queued`, 64) with the session's workspace; `publish(workspace, frames)` `try_send`s every frame of the write, in order, to every stream of the workspace (the writer's own included); a stream whose channel is full is taken out of the registry and its response ends once what it has queued is sent (the client reconnects and resyncs by the hashes); nothing ever waits. The response selects over the channel, the comment every 12 s and **the empty `next` every 30 s** (it did not send one; `Startup` takes `next_every`); frames follow the subscription: `__typename: "EventSubscription"` is sent when the subscription selects it (the recorded frame has it; the first frame now too). `StateServing::attach_streams` is called by `main` after the start-up layer has made them. Tests (`stream.rs`): two streams receive a write's frames in order and another workspace's none; a full channel closes only its stream, which still gets what it had queued; the empty `next` comes besides the comment; a refused write sends nothing (`view_writes.rs`).

### The twin (`corpus/tools/view-twin.mjs`)

```
ECK_PERM_LOCAL=1 ECK_PERM_HOST=127.0.0.1:3480 ECK_REFERENCE=http://127.0.0.1:3480 \
node eck/corpus/tools/view-twin.mjs --key-file <a key of ours, Admin role> --out <dir>
```
It refuses to run unless the target is local. It sends the recorded request of each of the 564 cases of `tests/recorded/cases.json` as it is, as the recorded caller (Admin, Member, Guest, the demo user, our key), in the order the observation ran them (gestures, mutations, effects, hashes, events, who; the 11 corpus cases last, so that the baselines of the checkpoints are the tool's own), on a **fresh copy** of the store. Each part is a run of the recorded observation: it starts from the state it finds. Masks: times (both sides a time); ids and hash tokens the server makes (not in the request, one binding per id, recorded -> ours, used to rewrite later requests); the rows the server made are paired by what they say apart from ids and times; nested lists are matched by id. Everything else, key for key, counts. Classes: **equal**, **by name** (ours is `eck_unsupported`, with its reason), **not compared** (with its reason) and **different**. A refused-by-name write the reference accepted taints the ids it names and makes; a later case that names a tainted id (in its request or in the recorded answer, where the rows of an UNLISTED view that the tool made unrecorded appear) and answers otherwise is *not compared*, and the checkpoint windows it falls in are not covered.

**Numbers** (run 5, fresh store, 1,296 requests, 0 failed sign-ins): 564 sent: **358 equal, 126 by name, 80 not compared, 0 different** (no "same class, other text": an answer is equal or it is not). Per part (equal / by name / not compared): gestures 71/1/0, mutations 140/87/9, effects 8/1/1, hashes 19/0/0, events 17/1/2, who 92/36/68, corpus 11/0/0.

* **By name, 126**: `mutation-not-served` 70 (the sixteen, and `createViewField` / `createViewGroup` / `updateViewGroup` singular), `guest-and-no-view` 20, `unlisted` 18, `reference-database-error` 13, `not-observed` 3 (`destroyViewField` hashes), `view-type` 2.
* **Not compared, 80, one reason**: the case names a row that an earlier case this gateway refused by name left out of our store (the UNLISTED views of the who and events parts, a calendar view...); our answer is NOT_FOUND where the reference answers about a row. This is where the expected 389 equal / 175 by name of the offline table differ: the table rebuilds each case's stored "before" from the recordings, a live run has the state our own writes made. 389 + 175 = 564 = 358 + 126 + 80; the 31 equal of the table that are not equal here are among the 80, and none became different.
* **Checkpoints** (`*.after.json`, 70): 0 different; 27 had every check compared and equal, 47 had a check not covered (a window with a write the gateway refused by name, or a write that touched what such a write left different); of the checks compared: the views of the tool in `FindMinimalMetadata` 21 of 21, the difference of the 19 start-up reads 3 of 3.
* **Event frames** of a second admin session (20 cases): 17 equal to the recorded frames (hash tokens and server-made ids bound), 3 not compared (the write itself was refused by name or not comparable), 0 different.
* **The 19 start-up reads**, before the first write and after the last (no clean-up: the tool's views stay): only `FindMinimalMetadata` and `FindAllViews` differ (rule 12), for the key and for Admin.

**What the twin found** (stage 1 bound every server-made uuid by position and could not see either): (1) a filter group's `universalIdentifier` is its **own id** (3 of 3 recorded CREATED events; every other kind's is a uuid of its own): `compat/view-rules.json` says `$row-id`, derived (`derive-view-rules.mjs`), the rule does it; test `a_filter_groups_universal_identifier_is_its_own_id_and_no_other_kinds`. (2) The groups a change of the group-by destroys are announced in the order they were **made**, not in the physical order, where an updated row has moved to the end (recorded `V.kan.groupby`: a group updated before is still second): `the_groups_a_group_by_change_destroys_are_announced_in_the_order_they_were_made` (fails without the fix). The offline table is unchanged: 564 cases, 389 equal, 175 by name, 0 different. Both fixes are in `crm-views`, the only change there.

### The oracles

| oracle | expected | now |
|---|---|---|
| state replay (`native-state-replay.mjs`, our key, gateway on 3480) | 93 / 0 / 0 / 0 | **93 equal, 0 refused, 0 forwarded, 0 different** |
| record replay (`native-replay.mjs --identity`, demo user; needs `ECK_CRM_NATIVE_STATE=on` in the environment) | 390 equal, 92 unsupported, 2 different | **390, 92, 2** (`workflowRun` drift) |
| first boot without Node (`first-boot.mjs`) | People 80 rows | **80 rows**; 55 API requests (native 33, answered 10, refused by name 10, 2 streams); 2 console errors |
| store-call net (`store_calls.rs`, `ECK_WP067_NET_STORE` = the store's root directory) | 4,645 cases, 2,658 equal, 0 wrong | **4,645, 2,658, 0 wrong** |
| twin writes of WP-067 (`twin-write.mjs`) | 593 sent, 564 equal, 29 by name, 0 different | **not run**: it creates and destroys records **on the reference**, which this stage's brief forbids; nothing in this stage touches the record path (the store-call net and the record replay, which do, are unchanged). To be run by the supervisor's word |
| tests, one crate at a time | all pass | crm-state (chains, roundtrip, views_state 7, corpus) and crm-views (`clauses` 24 with the two new, `recorded` 564 / 389 / 175 / 0) pass; crm-store 16 + 14 + 18 + 9 + 7 + 43 (3 new in `state`, 2 in the crate); crm-import 30; crm-gateway 137 (9 new: `view_writes` 6, 3 in `stream`); crm-exec 81; fmt and `clippy --all-targets -D warnings` clean for crm-store, crm-views, crm-gateway, crm-state, crm-import; the fork guard OK; the credential scan of the files this stage changed: no hit |

### What stage 2b-3 meets

* **Running our gateway for a twin**: the store copy is `wp064-store` (format 2); issue a key with the Admin role in the copy (`eck-crm key issue --store <dir>/store --name ... --role 3e5532cc-55e1-4040-88b7-40980616bd60`, the secret to a file), the four callers' passwords are the seed's (`tim@apple.dev`); start with `ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=on ECK_CRM_NATIVE_WRITES=on ECK_CRM_STARTUP=on` and the public origin = the address the tool uses; a run is about three minutes. A store used by a twin is not fresh: copy again.
* **The live twin** (reference and ours side by side) needs the same requests in the same order on both; `view-twin.mjs` has the tainting and the per-part baselines. The reference **accepts** what ours refuses by name (UNLISTED views, calendar views, the sixteen), so the cases that follow them stay *not compared* live too; only a gesture-level live run of the table and board chains is meaningful there, where nothing is refused.
* **The browser run** needs: frames with `__typename` (done, follows the subscription), the stream of the writer's own session receives its write (done, tested), an event for a write of a second process is not delivered (one process per store). The frontend sends `isCustom`-free documents (`ViewFragment`); a selection the answer cannot satisfy is refused by name, so the browser run shows whether any frontend document asks a key the rows lack.
* **Settled only by the live reference**: the `inferred` hash row of a plain `createManyViewFields` (the twin's checkpoint after `G.tbl.created` agrees, but it is one case); the order of the DELETED events of a cascade other than a group-by change (a destroyed view announces only itself); the physical order of the nested lists after a multi-row update (the covered checkpoints agree; the weakest rule of 2a stands); the stale mark when an upstream **is** configured (a forwarded REST mutation still marks it, as decision 10 says; not exercised here).
* **Not built, by decision**: UNLISTED, calendar / list / widget views, view field groups, REST, delivery to another process; a document with several root fields is refused by name.

## Stage 2b-3: the live half (WP-064, 2026-11-22)

What this stage did against the **live reference** (`http://127.0.0.1:3411`; only views of its own and the one INDEX view of part 3 were written): a live twin of the gesture chains, the things only the live reference settles, and the sanctioned observation on one INDEX view. **The live twin does not give 0 different yet.** It found five things in the reference that the offline table could not see; three are fixed here, two are decisions for the supervisor (last section). The WP-067 twin writes on this build are in the last section: unchanged numbers.

### The live twin (`corpus/tools/view-live-twin.mjs`)

```
node eck/corpus/tools/view-live-twin.mjs --key-file <the reference's api key> --ours-key-file <a key of ours, Admin role> [--out <dir>] [--run <id>]
```
The `gestures` plan of the observation tool (a table on person with its sorts, filters, filter groups and a duplicate; a board on opportunity; a table on company: 71 steps) is sent to the reference AND to our gateway (`127.0.0.1:3480`, a fresh copy of `wp064-store`, native state, identity and writes on), the same request to both, the reference first. After each write it compares: the two answers (key for key, key order and list order included), the hashes that moved, `FindMinimalMetadata` and `FindAllViews` (the 19 start-up reads at the 18 steps the plan marks `full`), and the metadata frames a SECOND signed-in session (a second Admin session) receives on each side's event stream. The client makes every id, so both sides get one request; the ids the server makes (a board's groups, `universalIdentifier`) and the hash tokens are bound by consistency, one binding per id (reference to ours, used to rewrite later requests); times are masked; nothing else is.

Not run, each with its reason: the two UNLISTED steps (decision 2 refuses them by name here, the reference accepts them, so the two sides cannot be run in step after them); `GetViewGroups` (a document the frontend never sends, refused by name; the groups are taken from the answers of `updateView`); the three **concurrent pairs** of the frontend (swap of two columns, two sorts added, two destroyed) are sent one after the other in the recorded order, because which of two racing writes lands first is a race on the reference, not a rule.

The reference side keeps every rule of the observation tool: own views only (`eck-wp064b-<run>-<n>`), the guard before every request, the ledger, the clean-up by destroy, the 19 start-up reads as the key and as Admin before and after with every differing path named, at most 45 requests a minute (623 in a run), 0 failed sign-ins in every run.

* **The control** (both sides OURS: two gateways on two store copies, `ECK_PERM_LOCAL=1`): 71 steps, **0 different** in answers, hashes, reads, frames (156 events) and the 19 reads. It shows that the comparison does not invent differences; a first control, before the ids the server makes were bound apart from the ids the tool makes, showed 4 differences, as it should.
* **Baseline** (the 19 reads as the key and as Admin, reference against ours, before the first write): **0 different of 38**, once the sanctioned writes of part 3 are replayed on our copy (`view-index-replay.mjs`; before that the order of `FindMinimalMetadata.views` differed, because the reference had moved the INDEX view it was written to).
* **Run 1** stopped at step 13: **our gateway process died** (below); the reference was left as found. **Run 2** and **run 3** ran to the end. **Run 3**, with this stage's fixes in the gateway, 71 steps: answers 65 equal / 6 different; hashes that moved 71 of 71 equal; `FindMinimalMetadata` and `FindAllViews` 37 equal / 34 different; frames 69 equal / 2 different (156 events); the 19 reads at the 18 full steps 12 equal / 6 different. By chain (table 42 steps, duplicate 6, board 19, company 4): the company and duplicate chains are equal in answers and frames, the table chain differs only in the reads, the board chain in six answers, one frame and its reads.
* **The 19 start-up reads before and after** (views destroyed at the end): on the reference and on ours the same one difference, `FindMinimalMetadata` (`collectionHashes[i]/hash` x10: the tokens of the collections the run touched), for the key and for Admin. **Left on the reference by the runs: 0 views.**

**What the live twin found**, in the order of finding:

1. **The key order of the flat row in an event.** The reference sends a row's keys in the entity's order (`isSystemSideEffect, key, deletedAt, createdByUserWorkspaceId, name, ...`), ours in the order of its struct; no earlier stage compared it (the offline table compares objects by key). `compat/view-rules.json` now carries `flat.event_key_order`, derived from the recorded frames (they agree on one order per kind), and the rule orders the rows of its events by it. Run 3: the key order is no longer a difference.
2. **A filter's `value` is a jsonb column in the answer, and as sent in the event.** The answer of `G.filter.create-relation` has the object keys by length, then bytes (`selectedRecordIds` before `isCurrentWorkspaceMemberSelected`); the event has them as sent. The rule now orders the answer and the state's read that way and leaves the event alone (test `a_filter_value_is_jsonb_ordered_in_the_answer_and_as_sent_in_the_event`). Not yet seen equal live.
3. **A regroup that destroys no group sends no empty frame** (the offline table's two cases `S.cas.groupby-stage` and `S.cas.to-board` failed on it): fixed in `finish`.
4. **The nested lists have two orders in the reference** (decision for the supervisor). In `FindAllViews` the lists of a view (`viewFields`, `viewGroups`, `viewFilterGroups`) keep the order the rows were **made** in, whatever is updated afterwards, positions included: `S.ord.groups-before/after` (three groups updated by one `updateManyViewGroups`: the list did not move) and, in the live twin, `viewFields` after `G.field.hide`, `move-drag` and the swap. In the **answer of an `updateView`** the nested lists are in the database's physical order, where an updated row has moved to the end: run 3 compares those answers strictly and they are equal for `viewFields`, different for `viewGroups`. `FindMinimalMetadata.views` is a third thing, the heap order of the reference's database: at `G.dup.createView` the reference lists the new view BEFORE the table written earlier, where the recorded run of stage 1 had it after; it is not a rule and cannot be compared in order (the twin should compare it as a set).
5. **A cascade's DELETED events** (`S.cas.*`: 9 cases with frames from a second session, strict test `the_cascade_events_come_in_the_order_the_live_reference_sent_them`): the groups of a regroup come in the order they were made (groups made later by hand, at positions -1 and 2.5, last), for a change of the group-by, for the group-by taken away and for the switch to a table; a destroyed board and a destroyed filter group that holds two filters announce only themselves. As the rule had it; its one sort (creation time, position) is gone, the state's order is the made order.

### What the reference settled (part 2: `contract/v2.59.3/view-writes/settle/`, 246 requests, 0 views left)

* **The `inferred` hash row**: a plain `createManyViewFields` on a view that exists (five fields at once, then one field) moves `fieldMetadata, view, viewField, viewFieldGroup`, the lookup's four. `derive-view-rules.mjs` takes the row from `S.cmvf.plain`, `S.cmvf.one` and `G.field.create-lookup` (it fails if they disagree); the flag is gone; test `rule_11` holds both new cases.
* **The order of the cascade-DELETED events**: item 5 above. **The physical order of nested lists after a multi-row update**: item 4 above; rows made by one `createManyViewFields` are listed in the input order (`S.ord.fields-created`).
* `crm-state`: an updated **group** keeps its place (`ord` is not moved); test `an_updated_group_keeps_its_place_and_an_updated_field_does_not`. The settle recordings are in the offline table: 591 cases (564 + 21 settle + 6 index), **416 equal, 175 refused by name, 0 different**.

### The sanctioned observation on one INDEX view (part 3: `index/`, `state/index-residue.json`)

The view is `3d9c59e9-1ed6-48f2-bf86-78ca3adcd425`, "All Rockets" (the `rocket` object, TABLE, WORKSPACE; no other part uses that object; the only id the part may name, and kept out of every clean-up). None of the workspace's 38 INDEX views is a board, so **no board option applies**; the kinds observed are rename, icon and compact, each followed at once by its write-back.

* **The rename is an override.** The reference writes the new name into `overrides` / `universalOverrides` of the view, keyed by the custom application (`c2a8c66c-...`), and leaves the base `name`; the GraphQL `name` answers the override. The write-back of the old name wrote the old name into that entry. The view is as found in every key of its GraphQL view, but its flat row now carries `overrides` and `universalOverrides` (`{c2a8c66c-...: {name: "All Rockets"}}`, before `null`) and `updatedAt` moved. **Accepted by the supervisor; nothing can undo it** (no mutation removes an entry, `UpdateViewInput` has no overrides key; a clear was not tried). The tool stopped there (run `ix001`), as ordered, and went on from the state it found (`ix002`, `--index-kinds icon,compact`), stating before each probe the after-state it expects (`index/I.<kind>.expected.json`) and checking it: icon and `isCompact` are written to the base column and their probes and write-backs left the overrides as they were. Every after-state was the expected one; the 19 start-up reads before and after differ only in `FindMinimalMetadata`'s hash tokens.
* **The rule**: `index_views` of the data file carries what the recordings show: `observed_mutations` `["updateView"]`, `observed_update_keys` `["icon","isCompact","name"]`, `override_keys` `["name"]` (the keys the flat row held in `overrides` after the rename and after the other two probes), derived by `derive-view-rules.mjs` from `index/` (`view-rules-lib.mjs: indexCases`). An `updateView` of an INDEX view is served only with those keys; the name goes to `overrides` / `universalOverrides[custom application]` and the base name stays; the answer and the state's GraphQL view carry the override; the flat row of an event has the two keys only when the view has them. Tests: `an_index_view_is_written_only_as_the_sanctioned_observation_showed`, `a_rename_of_an_index_view_is_an_override_and_the_base_name_stays`, and in `crm-state` `the_graphql_view_answers_its_name_override_and_the_flat_row_keeps_the_base_name`; the six index cases are in the offline table.
* **Not observed**: the event and the hashes of a write to an INDEX view (the paragraph allowed no second session and no checkpoint on that view). The rule sends the ordinary `UPDATED view` event and the `updateView` hash row; that is a guess until a later stage looks.
* Run against our gateway (`view-index-replay.mjs`): the six recorded index requests, **6 equal, 0 different**.

### The gateway's death (run 1)

Our gateway died with `thread 'tokio-rt-worker' panicked at tokio-1.54.1/src/runtime/io/driver.rs:207: unexpected error when polling the I/O driver: Os { code: 1450 }` (Windows `ERROR_NO_SYSTEM_RESOURCES`), then `worker thread panicking; aborting process`, while the other session was building. The error comes out of the completion port the runtime polls, **inside tokio**; none of our code is in the trace and no handler can catch it (the runtime aborts the process). It did not recur in the two later runs (about 600 requests and 17 minutes each) with no build running. Nothing small and local fixes it, and "a resource error must fail the request" cannot be kept for an error of the I/O driver itself.

### Where this stopped, what is left, and the decisions

* **Part 4, the WP-067 twin writes on this build** (`twin-write.mjs --sets many,seeded --objects person,company,task,note`, a key of ours named `eck-r1-test`, our gateway on a fresh copy of `wp064-store`, the gateway built with this stage's changes): **sent 593, equal 564, refused 29 by name, different 0; read-backs 261, equal 261; clean-up 16 destroy calls, records left on either side 0** - the numbers of WP-067, so the record path did not move under the stage 2b-2 routing. The refusals by reason: 16 rich text given as Markdown, 8 `upsert`, 4 the value of the unique field `emails` of `person` already held, 1 the unique field `domainName` of `company`. 665 mutations asked, 72 skipped because their record's create was refused. It left on the reference what its worker makes by side effect (workflow runs and timeline entries that name its test records), as in WP-067.
* **Decision 1 (the two orders, item 4).** One order cannot serve both: the state has one `ord` per row. With the change made here (a group keeps its place) `FindAllViews` agrees for groups and the answers of `updateView` do not (6 answers of the board chain); fields are left as they were (answers equal, `FindAllViews` lists differ in the table chain: 34 of 71 reads differ, from the first `G.field.hide`). The honest fix is a second stored number per row (creation order), which changes the stored row of format 2: a state format 3 and a new import. Not done.
* **Decision 2.** `FindMinimalMetadata.views` is a heap order: the twin must compare it as a set (not done), and the rule's physical order for it is only as good as one observation.
* Open frame difference in run 3: `G.kan.to-table` (the order of the destroyed groups after a reorder and a hide; follows from decision 1).
* **On the reference**: nothing of the twin or the settle part (0 views); **one INDEX view with a name override** (`state/index-residue.json`); the seven soft-deleted rows of the earlier run, no eighth.
* **What the browser run of stage 2b-4 meets**: the two orders above (a second session sees a list in the order of a frame, a reload shows the made order); an INDEX view renamed in the browser: the state answers the override and the event is a guess; the gateway can die with a Windows resource error under load from another process.

## Stage 2b-3b: the live half finished (WP-064, 2026-11-22)

Carries out the supervisor's decisions after the first live run of 2b-3 and brings the live twin to the final build. **Three of the four parts are done as decided; the live twin does NOT give 0 different, and the cause is a finding against the decision "one stored order" (below, "What is left")**: answers 71 of 71 equal, hashes 71 of 71, frames 70 of 71, but 60 of 71 state reads differ, in the order of three nested lists only, reproduced in a second run. Branch `eck-wp/064-2a`; three commits (the one stored order; the sets only where decided; the INDEX event and hash row), then this note.

### The one stored order

A view row's place (`ord`) is given when the row is **created** and no update moves it, for all six kinds (`crm-state`, `State::apply_effects`: a put of a row that is there keeps its `ord` and takes no place; a created row takes `next_ord`; a destroyed and made again row is a new row and goes last). Stage 2b-3 did this for groups only; it is now one rule. `FindAllViews`, the whole-table roots, the state reads and the cascade events follow the order the rows were made in. The reference's other orders (the nested lists in the answer of a mutation, `FindMinimalMetadata.views`) are its heap and cache order; the twins compare exactly those as sets (below).

What it changed in the tests: `applying_effects_moves_the_revision_by_one_and_the_row_to_the_end` became `..._and_the_row_keeps_its_place` (its assertion on the place is the decision itself: a written row used to move to the end; every other assertion of the test is as it was); `an_updated_group_keeps_its_place_and_an_updated_field_does_not` became `an_updated_group_keeps_its_place` (the field half is the old rule); new `one_stored_order_the_order_the_rows_were_made_in_for_every_kind` (an update of the first row of each kind keeps its place and the list, a destroyed and made again row goes last). The round trip, the chains, the corpus and prune tests of `crm-state`, and every test of `crm-views`, kept their outcome. The imported store's own `ord` is what the import merged from the recordings (the physical order of that day); the baseline of the live twin (0 different of 38) says it equals the reference's `FindAllViews`.

### The set-compared paths (the only ones)

In `view-live-twin.mjs` and `view-twin.mjs`, ONLY these lists are compared as sets of rows by id (each row still compared as text, key order included); every other list, the lists of the events and of every other read, `FindAllViews` included, is compared in order:

1. `answer: viewFields | viewFieldGroups | viewFilters | viewFilterGroups | viewSorts | viewGroups`: the children's lists inside the answer of a mutation (`/data/<mutation>/<list>`);
2. `FindMinimalMetadata.views` (`/data/minimalMetadata/views`), in every comparison of that read (live twin); in the twin against our gateway the checkpoint's views of the tool are compared as a sorted set of ids (they always were).

A row is paired by its id (the ids both sides were given, and the bound ids of what the server made); rows the server made on both sides that no id pairs are paired in order; a row on one side only is a difference. Both tools count every set comparison in their output (`setCompared`). The twin against our gateway used to match EVERY keyed list by id (the stage 2b-2 behaviour); it now does so only for path 1 and only in the answer of a mutation, so the lists of the events and of the other reads are compared in order there too.

### The second observation on the INDEX view (`index/I2.*`, run `ix003`)

On `3d9c59e9-1ed6-48f2-bf86-78ca3adcd425` ("All Rockets") only: `name` (to `Rockets (eck-wp064b-ix003)` and back to "All Rockets"), `icon` (`IconStar`, back to `IconTable`), `isCompact` (`true`, back to `false`), each write-back at once; a second Admin session on the event stream; the collection hashes read after each write; the whole view (GraphQL and flat row, overrides included) read after each write-back and compared with the view as found (`updatedAt` excepted); the expected after-state stated before each probe. **Every probe left the view exactly as found; the 19 start-up reads before and after differ only in one `collectionHashes[i]/hash` (the `view` token), for the key and for Admin.** 105 requests, 0 retries, 0 failed sign-ins, the second session signed out.

What it showed (derived from the recordings by `derive-view-rules.mjs`, which checks every fact against all six writes and stops where they disagree):

* **All three kinds go to the override entry**, not only the name: the event of every one of the six writes says `updatedFields: ["overrides"]`. Stage 2b-3 had the icon and the compact mode in the base column (its check saw the overrides after the write-back and read "unchanged"; the write-back to the base value had **taken the key out of the entry again**). The base columns stay; the GraphQL answer carries the override.
* **The event**: one frame, one `UPDATED view` event; `properties.updatedFields` `["overrides"]`; `before` and `after` are the view **with the override applied** (the key of the write holds the effective value) and have **no `overrides` / `universalOverrides` key**; `properties.diff` is `{ "overrides": { "before": <the whole column>, "after": <the whole column> } }`; the entry the probe wrote lists the probed key first (`{icon, name}`, `{isCompact, name}`), a stored entry is read back in jsonb order (`{name, isCompact}`: length, then bytes). In every state the rule serves the first-key-first order and the alphabetical order coincide, so the recordings cannot tell them apart; nothing is served where they would differ.
* **Removal**: a write of `icon` or `isCompact` back to the base value takes the key out of the entry; a write of `name` to the base name (observed) leaves `{name: "All Rockets"}`.
* **The hash row**: the collection `view`, for every probe and every write-back: the same row as an ordinary `updateView`. The stage 2b-3 guess (the ordinary `UPDATED` event with the key's name, `updateView` hash row) was right about the hash row and wrong about the event; it is dropped.
* The empty `next` frame of the stream (every 30 s) arrived once between two writes; the table keeps only frames with events.

The rule (`index_views.write` of the data file, `crm-views` `update_index_view`) serves an INDEX write **only as observed**: one key per write, among `name`, `icon`, `isCompact`; the view's `overrides` hold exactly the entry of the custom application (`{name}`, or `{name, <key>}`) and `universalOverrides` equal them; `name` is set whatever the value; `icon` / `isCompact` are added when the value is not the base's and the entry has none, and removed when the entry has the key and the value is the base's. Everything else is refused by name (`index-view-not-observed`, with the reason): a view with no override entry (the event of a first override was never observed), a replaced icon or compact mode, the base value written where the entry has none, a write that changes nothing, an entry with another key, another application's override, two keys in one write. Tests in `crm-views/tests/clauses.rs`: `a_write_to_an_index_view_is_an_override_with_the_event_the_second_observation_showed`, `an_index_write_the_recordings_do_not_show_is_refused_by_name`, and the six `I2.*` cases in the offline table with their frames.

**The offline table is now 597 cases** (591 + the six `I2.*`): **421 equal, 176 refused by name, 0 different** (was 416 / 175). The six `I.*` cases of stage 2b-3 now meet the state they really met (the table's worlds are rebuilt from `viewBefore` of the recordings and the entry a probe left, no longer by replaying the answers, which show the resolved view): five are equal; `I.rename` (ix001, the first override on a view with none) is refused by name, as that event was never observed. The 11 of `index/` equal plus 1 by name.

**What this means for the stores**: a store copy whose INDEX view holds no override entry refuses the INDEX writes by name. The reference's view holds the entry, so the base copy is seeded once: `wp064m-seeded` = `wp064-store` + a key of ours + the six `I.*` requests replayed by the gateway of stage 2b-3 (a copy of the executable built before this stage's rule: `view-index-replay.mjs --series I`, 6 equal). Every run copies `wp064m-seeded` fresh. The gateway of this stage then answers the six `I2.*` requests of `view-index-replay.mjs --series I2` equal to the recordings, **and the frames of a second session equal to the recorded frames, key order included, hash token masked** (6 of 6 answers, 6 of 6 frames).

### The final runs, on the final build (each on a fresh copy of `wp064m-seeded`)

**The live twin against the reference** (`view-live-twin.mjs`, run `fin02` with a correct key of ours; run `fin01` was the same with a key file that held the label "secret " in front of the secret, so ITS key reads on our side were UNAUTHENTICATED: baseline 19 different of 38 and nothing else; every other number of the two runs is the same): 71 steps, 623 requests to the reference, 0 failed sign-ins, **baseline 0 different of 38**.

| | expected | `fin02` |
|---|---|---|
| answers | 0 different | **71 equal**, 0 different |
| hashes that moved | 0 different | **71 of 71 equal** |
| frames (156 events) | 0 different | **70 equal, 1 different** (`G.kan.to-table`: the order of the DELETED events of the groups) |
| `FindMinimalMetadata` + `FindAllViews` after each write | 0 different | **11 equal, 60 different** (the 19 reads at the 18 `full` steps: 3 equal, 15 different) |
| the 19 start-up reads before and after (reference; ours) | only the hash tokens | **only the hash tokens**: `FindMinimalMetadata` `collectionHashes[i]/hash` x10, for the key and for Admin, on both sides |

Not compared, with the reason (2): `G.view.visibility-unlisted / -workspace` (an UNLISTED view is refused by name here and accepted by the reference, so the two sides cannot be run in step after it) and `G.kan.groups-now / groups-after-table` (`GetViewGroups` is not a document the frontend sends; the groups are taken from the answers). **Set-compared paths of the run** (lists / rows): `FindMinimalMetadata.views` 73 / 5,863; `answer: viewFields` 26 / 232; `viewFieldGroups` 26 / 0; `viewFilters` 26 / 0; `viewFilterGroups` 26 / 0; `viewSorts` 26 / 0; `viewGroups` 26 / 53.

**The 60 read differences are one thing, in three lists.** Every one of them is the order of a view's child list in `FindAllViews`, never a value: `viewFields` of the table (from `G.field.create-hidden-then-shown` until the table is destroyed: 31 + 6 + 19 + 4 reads, the table stays while the other chains run), `viewGroups` of the board (7 reads, from `G.kan.group-add` to `G.kan.opt-aggregate-clear`) and, once, `viewFilterGroups` (`G.group.destroy-filter-b`). Our lists are in the order the rows were made in, as decided. The reference's are in **its physical order from the first create or destroy after updates**: after `G.field.hide`, `show`, `move-drag`, `move-swap`, `resize` and the aggregates (all updates) its list was still in the made order (those reads are equal), and the first write that is a **create** (a field added: `[.. 3553, b322, 152e, c3aa, b229]`, the three updated rows, in the order they were updated, ahead of the new row; a group added) or a **destroy** (`G.group.destroy-filter-b` right after `G.group.update-root`) shows the list with the rows updated since moved behind the rows that were not. So `FindAllViews` is the made order only while nothing has been created or destroyed under the view since the updates, and the physical order after: the list comes from a cache that a create or a destroy refreshes from the database. The same cause is the one frame difference (the groups the switch to a table destroys are announced in the physical order of that moment). The frontend orders children by `position`, so a client does not ask for this; but it means **one stored order cannot reproduce `FindAllViews` after a create or a destroy**, whatever the order is: the two orders the first live run found are not "the answer of a mutation against `FindAllViews`", they are "the cache against the database", and both appear in `FindAllViews`. The decision stands as built; this is for the supervisor (below).

**The twin against our gateway** (`view-twin.mjs`, fresh copy, 1,296 requests, 0 failed sign-ins): **564 sent: 358 equal, 126 by name, 80 not compared, 0 different**: the same numbers as stage 2b-2, with the sets only where decided (the old matching of every keyed list by id is gone). The table is **597 cases** (591 + the six `I2.*`), but the twin runs its seven parts (gestures, mutations, effects, hashes, events, who, corpus), which are 564 cases; the 21 `settle` and the 12 `index` cases are in the offline table and, for the INDEX writes, in `view-index-replay.mjs`. Per part (equal / by name / not compared): gestures 71/1/0, mutations 140/87/9, effects 8/1/1, hashes 19/0/0, events 17/1/2, who 92/36/68, corpus 11/0/0. Checkpoints 70: 27 equal, 47 not covered, **0 different**; the views of the tool in `FindMinimalMetadata` 21 of 21 (as a sorted set), the difference of the 19 reads 3 of 3; event frames of a second session, 20 cases: 17 equal, 3 not compared, 0 different. Set-compared paths (lists / rows): `answer: viewFields` 82 / 336; `viewFieldGroups` 79 / 0; `viewFilters` 79 / 1; `viewFilterGroups` 79 / 1; `viewSorts` 79 / 1; `viewGroups` 79 / 88. The 19 start-up reads before and after (no clean-up): only `FindMinimalMetadata` and `FindAllViews` differ (rule 12), for the key and for Admin. The by-name (126) and not-compared (80, one reason) are those of 2b-2.

**The oracles**

| oracle | expected | now |
|---|---|---|
| state replay (`native-state-replay.mjs --b-key-file <ours>`, gateway on 3480) | 93 / 0 / 0 / 0 | **88 equal, 0 refused, 0 forwarded, 5 different**: all five are `FindMinimalMetadata`, one path, `views/68/id`: the reference lists the INDEX view at 68, where ours has it in its made place. That is the heap order of `FindMinimalMetadata.views` that the decision compares as a set **in the twins**; this older tool compares as text. Before, the replay of the six `I.*` requests on the copy made our physical order follow the reference's; with one stored order nothing moves a written row, so it no longer can. `FindAllViews` 5 of 5 equal |
| record replay (`native-replay.mjs --identity --native-state on`, demo user, `--a-gap-ms 1100`) | 390 equal, 92 unsupported, 2 different | **390, 92, 2** (`AggregateWorkflowRuns`, `FindManyWorkflowRuns`: the reference moved), 0 errors |
| first boot without Node (`first-boot.mjs`, gateway on 3480) | People 80 rows | **80 rows**; 54 API requests (native 26, answered 8, refused by name 5, 1 stream, 14 bodies not read); 2 console errors |
| store-call net (`store_calls.rs`) | 4,645 cases, 2,658 equal, 0 wrong | **4,645, 2,658, 0 wrong** (answered 2,090; validation 526; refused 429; not a record request 200) |
| tests, one crate at a time | all pass | `crm-state`: `views_state` 10, `chains` 2, `roundtrip` 1, `corpus` 1, `prune` 1, lib 26; `crm-views`: `clauses` 28, `recorded` 1 (597 / 421 / 176 / 0), lib 0; `crm-store` 16 + 14 + 18 + 9 + 7 + 43 (2 ignored); `crm-import` 12 + 14 + 4; `crm-gateway` 57 (lib and bin) + `commands` 1, `frontend` 5, `identity` 14, `native` 18, `proxy` 14, `record` 11, `state` 6, `view_writes` 6, `writes` 5 = 137; `crm-exec` 2 + 46 + 2 + 1 + 30 = 81 (1 ignored) |
| `cargo fmt --all -- --check`; `clippy --all-targets -D warnings` for `crm-state`, `crm-views`, `crm-store`, `crm-import`, `crm-gateway` (every crate the branch changed; `crm-gateway` included this time) | clean | **clean** |
| the WP-067 twin writes | not run (the record path is not touched) | not run |

The gateway did not die in any run of this stage (no Windows error 1450; no build ran while a live run was under way).

### What is left

* **On the reference**: 0 views of the tool (`cleanup.ref.json` of both runs: every view destroyed by its maker, `left` 0, and a `GetView` of every id answers nothing); **the INDEX view `3d9c59e9-...` exactly as found** (the proof of `ix003`: the whole view, GraphQL and flat row, compared after each write-back; the 19 reads before and after differ only in the `view` hash token); nothing soft-deleted by this stage (no `Delete*` was sent). `state/index-residue.json` is still true: the override `{name: "All Rockets"}` from run `ix001`. Requests to the reference: `ix003` 105, live twin 623 + 623, state replay and record replay at their own pace; 0 failed sign-ins in the tools that count them; every session signed out.
* **The decision "one stored order" does not reach `FindAllViews` after a create or a destroy** (above). For the supervisor: the reads are equal in values and differ in the order of three lists; the options are (a) to leave it (the frontend orders by `position`) and to name those three lists of `FindAllViews` in the twins as order-free, which the decision forbids today, or (b) a second stored order per row with the refresh rule (made order until a create or a destroy under the view, physical order after), which is a state format 3 and a new import. The recordings that bear on (b) are the two runs' reports (`view-live-twin.fin0*.json`, kept in `C:\Users\Dmytro\twenty-crm-wt\keep-wp064b`, outside the repository, until the supervisor has them).
* `FindMinimalMetadata.views` in the state replay (above): the same order question, in a tool that is not a twin.
* The seeding of the base copy (above): a store whose INDEX view has no override entry refuses INDEX writes by name. A new base copy of `wp064-store` needs the six `I.*` requests replayed by a gateway of stage 2b-3 (its executable is not kept); alternatively the supervisor decides to serve the first override too, which needs one more observation (the event of an override added to a view with none).
* Not observed, so refused: an INDEX write of two keys, a replaced icon or compact mode, an entry with other keys, a write that changes nothing, the first override of a view.

### What the browser run (stage 2b-4) meets

* A second session sees a list in the order of a frame and a reload shows the order of `FindAllViews`; after a create or a destroy under a view the reference's reload order is its physical one (above), ours the made one: the column order after a reload can differ from the reference's after a hide-then-add. Check it first.
* An INDEX view: icon, compact mode and name write into the override entry (the frontend's own toggles on a default view); our gateway serves them only on a view that holds the entry `{name}` (the demo store's "All Rockets" after seeding), everything else says so by name. The event the browser receives is the observed one.
* The frontend sends `isCustom`-free documents; a selection the answer cannot satisfy is still refused by name.

## Stage 2b-4: a fresh import and the browser (WP-064, 2026-11-22)

Carries out the supervisor's order decision, imports the state afresh from the reference into a new base store (`wp064-store2`), runs every oracle on it (each on a fresh copy), and runs view editing in a real browser against our gateway alone, with a second signed-in session. Branch `eck-wp/064-2a`; commits: the order decision (part 1), the importer fix found by the fresh import (part 2), then the oracles' tools, the browser tool and this note. **Every number below is the expected one**; three findings are named where they were met (the `--to` path, the lost override, the filter chips of the second session), and the one number the brief asked to explain (the first-boot request count) is explained.

### 1. The order decision, carried out

**The set-compared paths** (the only ones; each row of a set is still compared as text, key order included; a row is paired by its id, rows no id pairs are paired in order, a row on one side only is a difference; every tool counts them):

| tool | paths compared as sets | counted in the run |
|---|---|---|
| `crm-state` round trip (`roundtrip`, `common::as_sets`) | `FindMinimalMetadata.views` and a view's children in the answers | 493 lists |
| `crm-state` corpus read (`corpus`) | the same | 2,375 lists |
| `native-state-replay.mjs` (`alignSets` in `view-writes-lib.mjs`, used where an answer is not equal as text) | the same | `FindMinimalMetadata.views` 5 lists / 395 rows |
| `view-twin.mjs` | the six children lists in the answer of a mutation; `FindMinimalMetadata.views` (the checkpoints: a sorted set of ids); **new:** `frame events: DELETED <kind>`, the events of ONE cascade within one frame | children 82/336, 79/0, 79/1, 79/1, 79/1, 79/88; frame events DELETED viewGroup 1 list / 5 rows |
| `view-live-twin.mjs` | the six children lists in the answer of a mutation; **new:** the same six in `FindAllViews` (`/data/getViews[i]/<list>`, the list of views itself stays in order); `FindMinimalMetadata.views`; **new:** the frame cascade | `FindMinimalMetadata.views` 73/5,863; `FindAllViews` viewFields 3,819/28,875, viewFieldGroups 3,819/0, viewFilters 3,819/195, viewFilterGroups 3,819/46, viewSorts 3,819/53, viewGroups 3,819/955; answers viewFields 26/232, viewGroups 26/53 (the other four 26/0); frame events DELETED viewGroup 3 lists / 16 rows |

A cascade is a run of two or more consecutive `DELETED` events of one metadata kind inside one frame (the groups a group-by change or a switch to a table destroys), paired by `recordId`; a run of another length or kind on the other side, any other event and the order of the frames are still differences. The checkpoint's "difference of the 19 reads" in `view-twin.mjs` pairs every list keyed by id, as the observation tool that recorded it did (it is a difference of two reads of one side, not an order): left as it was. Three existing `views_state` tests chose "the first view / field in the stored order" and relied on it being shown to the caller; with the order of `FindAllViews` the first two views are ones the caller is not shown, so they now pick the first one the answer shows (the assertions are the same).

**The importer** takes the order `FindAllViews` shows (`getViews`, the nested lists of its views) first, merges the other answers' orders (`MinimalMetadata.views`, the whole-table roots) into it and, where they contradict, keeps the order of `FindAllViews`. Each answer that disagrees is an `OrderContradiction` (row type, the answer, its rows, the neighbouring pairs the other way round) in `State::order_contradictions`; the import report prints them under "order contradictions". It is **not a `Conflict` and not a stop**; every other disagreement is as before (a conflict, REST kept) or stops the import (a row only one source has, a list that does not end, a wrong `totalCount`). Test (`views_state`): the recorded answers contradict (`MinimalMetadata.views` against `getViews`, 79 rows, 39 pairs) and import with that count and no conflict; the same answer reversed gives the same state and the other 38 pairs; an answer in the order of `FindAllViews` gives none; with REST giving no views the import still stops ("only GraphQL has").

### 2. The fresh import (`wp064-store2`)

`crm-import --state-only --from http://127.0.0.1:3411 --key-file <file> --to <store directory> --rate 50`, onto a copy of `wp064-store`: **1,952 requests in 2,345.6 s**, 1,081 root answers, 2,925 entities, **756 view rows** (View 79, ViewField 663, ViewFilter 2, ViewFilterGroup 0, ViewSort 0, ViewGroup 12); REST lists (rows/pages) views 79/2, viewFields 663/12, viewFilters 2/1, viewFilterGroups 0/1, viewSorts 0/1, viewGroups 12/1.

* **Conflicts: 19, all as before** (12 `Role`, 7 `Application`); **none among view rows**. **Rows only one source has: none**; **keys no source had: none**.
* **Order contradictions: 1**: `View - MinimalMetadata.views`, 79 rows, 39 of 78 neighbouring pairs the other way round against `FindAllViews` (the reference's `FindMinimalMetadata.views` is its heap order, which the live runs moved; this is exactly the contradiction the decision names). The taken order is the one of `getViews`.
* **Finding 1, the path of `--to`.** `--to` is the store directory itself (the one that holds `manifest`, `sstables`, `vlog`, `wal`: `<copy>/store`), not its parent. The first run was given the parent: it made a second, new store beside `store/` and wrote the 4,763 rows into it as "created" (events 1..4763); the copy was untouched. Its numbers are the same as above; the stray files were removed and the import run again with the right path (39 minutes lost, nothing else).
* **Finding 2, the override of "All Rockets" was not imported (fixed).** The import of the right path wrote 0 created, 743 updated, 4,020 unchanged (the copy's state was older), and the base did NOT hold the override: `inspect_a_real_store` (now naming the views that hold one) printed none, and our gateway refused a write to "All Rockets" with "the view's overrides are not the one entry of the custom application". The reference has it (`overrides` and `universalOverrides` of that view in the REST list: `{c2a8c66c-...: {name: "All Rockets"}}`). Cause: the importer takes a REST key only if it is one of `flat_keys(kind)`, the keys of a skeleton row's serialisation, and a view's `overrides` / `universalOverrides` are `skip_serializing_if = Option::is_none`: they were never keys, so every import dropped them, silently (GraphQL has no such key, so nothing conflicted). Stage 2b-3 never met it because its base was seeded by replaying the writes. Fix (`viewimport.rs`): the two keys are accepted for a view (and are not counted as absent keys). Test: a REST row with the entry holds it, one without holds none. The import was run a third time (**0 created, 2 updated, 4,761 unchanged**; every other number as above): the base now holds the entry for exactly one view, `3d9c59e9-1ed6-48f2-bf86-78ca3adcd425`, and a `name` write to it reaches the rule's last check ("a write that changes nothing", refused by name): no replay of the stage 2b-3 writes is needed any more. A store imported by an earlier build is wrong in that one row and must be imported again.

### 3. The oracles on the new base, final build (each on a fresh copy `wp064n-*`, deleted after)

| oracle | expected | now |
|---|---|---|
| state replay (`native-state-replay.mjs`, a key of ours with the Admin role) | 93 / 0 / 0 / 0 | **93 equal, 0 refused, 0 forwarded, 0 different**; sets: `FindMinimalMetadata.views` 5 lists / 395 rows (the order contradiction above); every `FindAllViews` equal as text |
| record replay (`native-replay.mjs --identity --native-state on --a-gap-ms 1100`, demo user) | 390 equal, 92 unsupported, 2 different | **390, 92, 2** (`FindManyWorkflowRuns`, `AggregateWorkflowRuns`), 0 errors |
| first boot without Node (`first-boot.mjs`, demo user) | People, 80 rows | **80 rows** in every run (5 runs); 2 console messages, both the router's "No `HydrateFallback`" warning; the request count: below |
| twin against our gateway (`view-twin.mjs`) | 564 sent, 358 equal, 126 by name, 80 not compared, 0 different | **564, 358, 126, 80, 0**; by name: mutation-not-served 70, guest-and-no-view 20, unlisted 18, reference-database-error 13, not-observed 3, view-type 2; not compared 80, one reason (the case names a row that an earlier by-name refusal left out of the store or left different); checkpoints 70: 27 equal, 47 not covered, 0 different (the views of the tool in `FindMinimalMetadata` 21 of 21, the 19 reads 3 of 3); event frames 20: 17 equal, 3 not compared, 0 different |
| live twin of the gesture plan against the reference (`view-live-twin.mjs`, run `fin5`) | **0 different** | answers **71 of 71**, hashes that moved **71 of 71**, `FindMinimalMetadata` + `FindAllViews` after each write **71 of 71**, frames **71 of 71** (156 events), the 19 reads at the 18 full steps **18 of 18**, baseline **0 different of 38**; the 19 start-up reads before and after differ only in `collectionHashes[i]/hash` x10, for the key and for Admin, on both sides; 623 requests, 0 failed sign-ins, **left on the reference: 0 views** (the clean-up's "not found" attempts are the views already destroyed); not run: the two UNLISTED steps and `GetViewGroups`, as before. The report is `view-live-twin.fin5.json` in `C:/Users/Dmytro/twenty-crm-wt/keep-wp064b` (outside the repository) |
| store-call net (`store_calls.rs`, `ECK_WP067_NET_STORE` a copy) | 4,645 cases, 2,658 equal, 0 wrong | **4,645 cases, 2,658 equal, 0 wrong** (answered 2,090; validation 526; refused 429; not a record request 200; unsupported by the engine 1,348; by the rule 52) |
| tests, one crate at a time | all pass | `crm-state` lib 26, `chains` 2, `corpus` 1, `prune` 1, `roundtrip` 1, `views_state` 11 (2 new); `crm-views` `clauses` 28, `recorded` 1; `crm-store` 16 + 14 + 18 + 9 + 7 + 43 (3 ignored); `crm-import` 12 + 14 + 4; `crm-gateway` 57 + 1 + 5 + 14 + 18 + 14 + 11 + 6 + 6 + 5; `crm-exec` 2 + 46 + 2 + 1 + 30; `cargo fmt --all -- --check` and `clippy --all-targets -D warnings` for `crm-state`, `crm-views`, `crm-store`, `crm-import`, `crm-gateway`: clean |

**The first-boot request count.** The last run of stage 2b-3b made 54 API requests where earlier runs made 55; on this build five runs on fresh copies (three on the base before the override fix, two after) made **42, 54, 43, 52 and 41**, always with the People table at 80 rows. The count is not a property of the build: it depends on whether the page's start-up wave (the 12 reads `FindMinimalMetadata`, `ObjectMetadataItems`, `FindAllViews`, ... `FindManyFrontComponents`, plus `GetCurrentUser`, `TrackAnalytics`) runs twice. After the sign-in the app starts it; the tool then navigates the page to `/objects/people`, and if that lands while the first wave is still under way the second page load asks for the whole wave again (the 54-request run shows the wave twice, 12 requests more than the 43-request run); the rest is how many `AddQueryToEventStream`, `TrackAnalytics` and `AggregatePeople` have been sent when the tool stops reading, and how many are still in flight (4 or 5, not classified). No refusal, error or answer differs between runs; 55 and 54 are two points of the same spread.

### 4. The browser run (acceptance 3: `corpus/tools/view-browser.mjs`, report `corpus/out/view-browser.json`)

```
node eck/corpus/tools/view-browser.mjs --base http://127.0.0.1:3480 --out <dir> --password-file <file> [--shots <dir>]
```
Our gateway alone on `127.0.0.1:3480` (a fresh copy of the base; native state, identity and writes on; **no upstream configured**, nothing behind it), two headless browsers each with its own profile (so its own cookies), both signed in as the demo user and on the same view. After each gesture, in both sessions, the tool reads what the user sees from the screen (columns and their order, the view's name, the board's groups and their order, the filter and sort chips, the list of views in the picker) and checks it against what the gesture meant and against the state, read through the session's own `FindAllViews` and ordered by `position` (the frontend orders by `position`; the live twin shows our positions equal to the reference's). Each page carries a marker set after its first load; none of the 12 gestures lost it in either session: **no reload anywhere**. Screenshots of every step are in the scratch directory (not committed); the report holds the screens as text, the checks, the operations each session sent, the console errors and the mutations with their outcomes. **12 gestures, every check true.** The time is how long the second session needed to show the change.

| gesture (how it is made) | session 1 | session 2, no reload | against the state |
|---|---|---|---|
| hide "Job Title" of "All People" (Options > Fields, the eye) | the column is gone, the others as before | the same, 0.8 s | the field is hidden; both screens = order by position |
| move "Emails" down one place (drag in Options > Fields) | Name, Created by, Emails, Company, ... | the same, 0.6 s | both screens = order by position |
| make a table view (Add view) | the view opens, named as made, with its columns | its picker lists it (the new view and All People), 2.2 s; opening it in the app gives the same columns | a TABLE view; columns = order by position in both |
| rename it (picker, More options, Edit) | title and list say the new name | title (it had the view open) and list changed, 0.8 s | the view carries the name |
| make a board on Opportunities (Add view, Kanban) | opens, groups New, Screening, Meeting, Proposal, Customer | its picker lists it, 2.0 s; opening it gives the same groups | KANBAN grouped by Stage; groups = order by position |
| change the group-by to Owner | one group, "No Value" | the same, 0.6 s | group-by Owner; groups = order by position |
| change it back to Stage | the five groups again | the same, 0.6 s | group-by Stage; groups = order by position |
| save a filter (Job Title contains Engineer; Filter, then Update view) | chip "Job Title : Engineer", nothing left to save | see finding 3 | one filter, CONTAINS "Engineer" |
| save a sort (Name; Sort, then Update view) | chips "Name · First name" and the filter | see finding 3 | one sort on Name, ASC |
| destroy the table view (picker, More options, Delete) | gone from the list; the app moves to "All People" | gone from its list, 2.2 s | the view and its rows are gone |
| destroy the board (both sessions looking at it) | gone from the list; the app moves to the Opportunities index view | gone from its list and the app moved to "By Stage", 2.2 s | the view and its groups are gone |

The 13 mutations the pages sent (`UpdateViewField` 2, `CreateView` 2, `CreateManyViewFields` 2, `UpdateView` 3, `CreateViewFilter`, `CreateViewSort`, `DestroyView` 2) were all answered, none refused; the views the run made are all destroyed (**nothing left in the state**; the frontend made no view of its own).

* **Finding 3, the filter and the sort do not follow live on a screen that has the view open.** Session 2 had the view open when session 1 saved the filter: its chips stayed empty (and it shows "Reset" and "Update view": it sees a difference between what it displays and what the view now holds); for the sort the same. The change IS in its store: it sent no request about views or metadata during the gesture, and after switching to another view and back inside the app (still no reload) it shows exactly the saved chips ("Job Title : Engineer"; then "Name · First name" with it), having asked only for records. So the events arrived (they equal the reference's: 71 of 71 frames in the live twin); the stock frontend initialises the chips of the open view only when the view is selected. Every other change (columns, name, list, groups) did follow live. **Not run against the reference in a browser** (nothing may be written there by a browser): whether the reference's frontend does the same is open.
* **The refused rename of the INDEX view "All People".** (a) The stock frontend has **no screen that renames an INDEX view**: in the picker the INDEX row's "More options" menu holds only "Add to Favorite" (the other views have Add to Favorite, Edit, Delete), and the view's Options menu holds only "Default View", "Fields", "Copy link to view", "Create custom view"; the same for the INDEX-only "Runs" of Workflow Runs. (b) The INDEX "All People" (`23807da7-...`) is not in the picker while another view is open (the picker lists the non-INDEX "All People", `1958193d-...`, a table view of the same name from 11-18); it is listed when it is the open view, which its address (`/objects/people?viewId=<id>`) makes it. So the tool opens that address in session 1 and sends the frontend's own `UpdateView` document with `{id, input: {name}}` from the page. **What happened:** the answer is `eck_unsupported`, "not served natively: updateView: updateView on a view with key Some("INDEX"): the view's overrides are not the one entry of the custom application that was observed (index-view-not-observed)", no `data`; the title stays "All People", session 2's list is unchanged, and **nothing changed in the state**: every view (the INDEX view with all its children included) is equal before and after as JSON, and the collection hashes did not move. The user sees nothing, because no screen makes the gesture (the red toast the app shows for an error answer was not observed: no gesture reaches it).
* **Console errors** (session 1: 3, session 2: 1; none from a view mutation): `CombinedGraphQLErrors: not served natively: the GroupBy operation opportunitiesGroupBy` (both sessions, when a board is open: the grouped record query of a board is refused by name; **new** relative to the first-boot runs, which open no board), and `CombinedGraphQLErrors: not served natively: previousCompanies of person ...: 2 related records, and the reference gives a parent's records in no stated order` twice (session 1, from the 14-column INDEX "All People" opened for the refused gesture; the same family of refusals as 5 of the 92 unsupported of the record replay: **old**). The router's two warnings of the first boot are not repeated (the tool does not reload the page).

### 5. Left open after WP-064

* The INDEX gesture of the browser run is not one a user can make (above): an INDEX view's name, icon and compact toggle are reachable only by a client that sends them. Whether another frontend version offers them is not known.
* Finding 3 (the chips of a second screen that has the view open) is the frontend's; the reference's behaviour in a browser is not compared.
* `opportunitiesGroupBy` (the record query of a board) is refused by name: a board shows its groups and no records until it is built.
* The importer: a base imported before part 2 of this stage lacks every override. `--to` takes the store directory (finding 1); the importer could refuse a directory that holds no store files.
* The first-boot request count varies from run to run (41 to 54); no oracle should rest on it.

## Stage 3: the findings of acceptance round 1 (WP-064, 2026-11-22)

Four outside reviewers read the merged package and said HOLD (`collab/wp-064/state.md`). Stage 3 fixes parts A to L of the specification's "Stage 3" section, in that order, each from a test that was **run and seen to fail on the code as merged** before the fix. Branch `eck-wp/064-3`, one commit per part.

### A. The stale mark and the routing (blocker)

**The failing tests** (`crm-gateway/tests/routing.rs`, new: the gateway router over real HTTP, a store that counts every stale mark and every write, a proxy that counts every request; each test runs once with a reference configured and once with none, `Extras::no_upstream`), and `view_writes.rs` `a_view_mutation_in_a_root_fragment_is_refused_by_name_with_no_store_call` (a caller who may write views). On the merged code all six failed: a named root fragment, an inline root fragment, a fragment inside a fragment, a mixed document through a fragment and the variables form inside a fragment were forwarded (with an upstream) after a stale mark, and with no upstream marked the state stale and were then refused by the proxy; a JSON array holding a view mutation was forwarded after a mark; with no upstream, a batch without a view mutation, a body that is not JSON (four forms) and `createOneField` each wrote the stale mark (4 marks for the four bodies), after which every state read was refused - the reproduction of the supervisor's run. Through `handle`, the root-fragment document with a writing caller came back as `Forward`.

**The fix** (`crm-gateway/src/state.rs`, `state/write.rs`, `proxy.rs`):
* `StateServing::route(body, locale, callers, Upstream)`; `handle` is `route` with `Upstream::Configured` (the tests' form); the proxy passes `Upstream::None` when `Extras::no_upstream` is set. Every place that marked and forwarded goes through `forward_marked`: with no upstream it is a refusal by name ("... no reference server is configured to forward it to ...: nothing is marked") **before** any write; with one, the old rule (mark, then forward). `note_unreadable` takes the same argument.
* The root fields of a mutation are resolved through fragments by `root_field_names` (schema-free, iterative: named spreads entered once, inline fragments whatever their type condition or directives; an unknown fragment contributes nothing - the reference rejects such a document). Any view mutation among them sends the document to the native route; there a fragment at the root is refused by name ("not served; the recordings show it only as the one root field"), before identity and before any store call.
* A JSON array: every element's document is read (every mutation operation of it, roots through fragments); one view mutation anywhere refuses the whole body by name. A batch with none keeps the old rule with an upstream, and is refused by name with none.

**To keep it true:** nothing on `/metadata` may call `stale()` except through `forward_marked`; a new way to reach the reference from `/metadata` must take the `Upstream` argument. The no-upstream flag is `Extras::no_upstream`, which `main` sets only when the start-up layer is on (it was so before this stage); a gateway without that layer keeps forwarding to its configured or default upstream, as before.

### B. Only the observed document is served (blocker)

**The derivation.** `derive-view-rules.mjs` now reads the document of every recorded request (`view-rules-lib.mjs` `documents()`: the parts, `index/`, and the corpus sessions' view mutations) with `documentHead` (a small lexer and recursive descent of the GraphQL grammar: operations, variable definitions with their types as written, defaults, directives, root selections with alias, arguments and their binding), and writes for each of the seventeen `mutations.<name>.document` = `{ variables: [{name, type}], arguments: [...] }`. Every recorded document of one mutation has the same shape, or the derivation stops; a recorded view mutation with an alias, a directive, a default, a second operation, a sibling root selection or an argument not bound to the variable of its name stops it too. The recordings give one shape per mutation: the schema's arguments, in the schema's order, each declared as a variable of its name and its schema type (`$id: String!`, `$input: UpdateViewInput!`, `$inputs: [CreateViewFieldInput!]!`, ...). `compat/view-rules.json` changed only by the 17 `document` entries (`--check` passes; `derive-view-cases.mjs --check` and `derive-view-chains.mjs --check` unchanged).

**The failing test** (`view_writes.rs` `only_the_observed_document_is_served`, a caller with VIEWS): on the code after A the first case, `updateView(id: $id)` with `$input` declared and supplied but **not bound**, was served and written (the rule took `input` from the variable map). The other cases of the test (a variable of another type, `$id: String` nullable, one variable more, another order, an unknown argument bound to its own variable, an operation directive, a field directive, a default, an alias, a second operation, an unused fragment, an argument bound to the variable of another name) are each refused by name after the fix; the alias and the other-name binding were refused before as well.

**The fix** (`state/write.rs` `observed_document`): a document of one operation, a mutation with no directive, whose one root selection is the mutation as a plain field (no fragment, alias or directive); variable definitions equal, name, type and order, to the derived ones, no default; arguments equal to the derived ones, each bound to the variable of its name; every fragment the document defines used. The rule receives the **bound arguments** (argument -> the supplied variable's value; absent when not supplied), never the variable map. The sixteen of `unsupported_mutations` have no shape and stay with the rule, which refuses them by name whatever the document (so the by-name reasons of the twin do not move).

**To keep it true:** a new recording of a view mutation in another shape makes the derivation stop; serve it by recording it and deciding, never by widening the check by hand.

### C. An unknown commit outcome is reconciled

**The failing test** (`crm-store/tests/state.rs` `a_commit_whose_outcome_was_not_told_is_reconciled_from_the_mark`). A fault can only be put at the commit from inside the store, so the store got a test seam first, alone: `StandaloneStore::inject_commit_fault(CommitFault)` (`#[doc(hidden)]`, one-shot, never set outside tests) - `AfterCommit` (the transaction commits and the commit reports an error that is not a conflict: an acknowledgement lost), `WithoutCommit` (cancelled, the same error), `AfterCommitRereadFails` (commits, the error, and the mark cannot be read again), `Conflict` (cancelled, a typed `TransactionConflict`). With the seam and the merged handling the test failed: a commit that did not land answered the raw fault ("statement 0 refused: injected ...", no reconciliation), and - run first, in a temporary copy of the test - a commit that **landed** and reported an error answered `Err(Fault(Statement {..}))` while the store held revision 5 and the 5 events of the change: the gateway would have refused, kept the old state in memory and sent no frame for a committed write.

**The fix** (`crm-store`): `StateChange.id` (made by the gateway per change, a uuid) is written into the mark (`data.change`) in the same transaction as the rows; `StateMark.change: Option<String>` - absent or null is "no change recorded" (an import writes null; a store written by the merged build has no such key and opens: test `a_mark_without_a_change_id_is_no_change_recorded`). After a commit error that is not a confirmed conflict the store, still under its write lock, reads the mark again: it holds the change's id - **landed**, `Ok` with what was written (the gateway swaps, publishes, answers); generation and revision as the change expected - **nothing landed**, `Fault` ("the commit failed and nothing landed"); otherwise - `Moved`; the mark cannot be read, or is gone - `StateWriteError::Unknown`. A conflict is recognised from the SDK's typed error (`QueryError::TransactionConflict`) and from its message ("This transaction can be retried") **only for the commit**: on a statement the message alone is that statement's fault (the classifier's test now says both). In `crm-gateway`, `Unknown` is refused by name ("the outcome of the write is unknown ..."), the in-memory state is dropped (the next read loads the store's) and every stream of the workspace is closed (`Streams::close_workspace`); test `view_writes.rs` `a_write_whose_outcome_is_unknown_drops_the_state_and_closes_the_streams`.

**To keep it true:** the change's id must be written by the same statement batch as the revision; the `Moved` branch of the reconciliation (a mark that moved to another change between the failed commit and the re-read) cannot happen while the store's write lock is held in one process and is not exercised by a test.

### D. Writers racing, tested

D asks for kept tests, not for a fix: each was run on the code after C (the store's test needs the change id of C). The store's test passed at its first run. The two gateway tests failed at their first runs for faults **of the tests**, not of the engine: the rig's state held no hash token for the collections a `createView` moves (the rule refused by name: "the hash of fieldMetadata moves and the state holds no token for it"; the rig now holds the ten tokens), and the commit order was first read with the import's own `created` event of the view included. Corrected, they pass; no defect was found by D, and no engine code was changed for it.
* `crm-store/tests/state.rs` `many_writers_on_one_mark_one_winner_per_revision`: five rounds of eight concurrent `write_state_change` against the same revision on one store: exactly one lands per round, the seven others are `Moved` with nothing of theirs written; the winner's row and change id are what the store holds; the revisions go 5..9 and the event sequences are contiguous across the rounds (two events per winner), and the event table holds one row per sequence number.
* `crm-gateway/tests/view_writes.rs` `two_view_writes_at_once_land_in_turn_and_are_announced_in_commit_order`: a rename and a `createView` sent at once through `handle`: both answered 200, the answers' ids are the stored rows' ids, two revisions, nothing doubled, and the two frames of the stream come in the order of the store's events (commit order).
* `view_writes.rs` `a_create_view_whose_state_moved_is_made_again_once`: a `createView` whose first attempt meets another writer's change (`Moved`): made again on the new state, landed once with the id it was asked with, the other writer's change kept, announced once.

### E. The caller is computed for the attempt

**The failing test** (`view_writes.rs` `the_caller_is_computed_again_for_every_attempt`: a `Callers` that counts its calls and answers VIEWS first and no flag after; another writer gets in before the first attempt reaches the store, so the write is `Moved` once): on the code after D the caller was computed **once** (1 call, not 2), before the lock, and the second attempt wrote with the permissions of the first.

**The fix** (`state/write.rs`, `state.rs`): `view_write` no longer computes the caller; `run_view_write` takes the `Callers`, and each attempt takes the lock (`writing` is now `Arc<Mutex<()>>`, taken owned), then calls `view_caller`, then reads the state and applies the rule. The commit, the swap and the frames (and, for an unknown outcome, the drop of the state and the closing of the streams) run in a task of their own that holds the lock to its end: a client that goes away after the commit still leaves the write swapped and announced, and one that goes away before it leaves nothing. Now the test's second attempt is refused in the rule's words (FORBIDDEN), the store was written once (the first, moved attempt), and the other writer's name stands.

**To keep it true:** nothing about the caller may be computed outside the loop of attempts; anything the rule reads must be read after the lock is taken.

### F. Who receives a view event: observed

**The observation** (`corpus/tools/view-reader-observe.mjs`, new; run `f1` against the reference, recordings in `contract/v2.59.3/view-writes/reader/`). The subscriber is the demo user (role "Object-restricted": `rocket` nothing, doc 14 section 5), the writer Admin; both had the event stream open (Admin's own stream the control). Admin made one TABLE view on `rocket` (`88985f29-...`, WORKSPACE-visible, its id made by the tool and written to the ledger first), renamed it and destroyed it (never a soft delete). What was seen:
* the demo user's stream received **every event of the three writes** - `CREATED view`, `UPDATED view`, `DELETED view`, one frame each - and its event frames are **equal** to Admin's (3 of 3, compared whole);
* the demo user is told of `rocket` in `FindMinimalMetadata.objectMetadataItems`, and sees the view in `FindAllViews` and by `getView` (`F.demo.*`);
* clean-up: nothing left (`getView` of the id and the key's `FindAllViews`); the 19 start-up reads as the key and as Admin before and after: 18 equal, `FindMinimalMetadata` differing only in hash tokens; 89 requests at 25 a minute, 0 failed sign-ins, both sessions signed out.

So: a subscriber who may not read a view's object is sent the view's events, the same as anyone of the workspace - for a WORKSPACE view (an UNLISTED one goes only to its maker, doc 14 rule 14, and is refused by name here). **The engine already does exactly this** (`Streams::publish` sends every frame of a write to every stream of the workspace, with no filter by object); nothing in the engine was changed, and the "closed, never fed" fallback of the specification is not needed. The existing stream tests pin the delivery to every stream of the workspace. Doc 14's open item 2 is settled for the event stream by this run (the supervisor may carry it into `docs/upstream/14-view-writes-observed.md`).

### G. A session that ended gets nothing more

**The failing test** (`stream.rs` `a_queued_frame_is_not_sent_after_the_session_ended`: a stream whose `alive` turns false, then a write's frame is published to it): on the merged code the frame **was sent** (`event: next ... metadataEvents: [UPDATED view v1]`) - the queued-frame branch of the response won the biased select, and liveness was asked only at the ticks.

**The fix** (`stream.rs`, `identity.rs`, `identity/ops.rs`, `startup.rs`, `main.rs`):
* every registration has a `cut` flag; `Streams::close_session(session)` and `Streams::close_workspace(workspace)` take the streams out of the registry **and cut them**: what they had queued is not sent, the response ends at its next turn;
* a frame of a write is sent only after the stream is checked not cut **and its session is asked again** (`alive`); a session that ended - signed out, revoked, expired - ends the stream and the frame is dropped;
* the response ends at the session's expiry (`response_until`, the deadline from `Identity::expires_in`), with or without frames;
* `signOut` tells the start-up layer (`Identity::on_session_end`, set in `main`): the session's streams are closed at once;
* `Identity::session_is_live` says **no** when the identity store cannot be read (it said yes): a session that may have ended gets nothing; the client reconnects and the gate asks again.
Tests: the failing one, `closing_a_session_ends_its_streams_and_drops_what_they_queued` (the other session's stream still gets its frame), `a_stream_ends_when_its_session_expires`. A revocation made by another process (the CLI) is seen at the next frame or tick: the per-frame check is what makes "nothing more" hold there.

**To keep it true:** no frame may leave `respond` without the two checks; anything new that ends a session must call `session_ended` (or rely on the per-frame check).

### H. A stream's registration has its own identity

**The failing test** (`stream.rs` `the_guard_of_an_evicted_stream_does_not_remove_a_newer_registration_of_its_id`: a stream whose channel is full is taken out; the client opens the same id again while the old response body still exists; the old guard is dropped; the next frame is published): on the code after G the old guard's drop removed the **newer** registration (`open_count` 0, the next publish delivered to no stream).

**The fix** (`stream.rs`): every registration gets a serial (`Inner::serial`, one more per `open_in`); the guard holds it, and its drop removes the entry of its id only when the entry's serial is its own.

**To keep it true:** anything that removes a registration on behalf of a guard must compare the serial; the registry's own removals (full channel, `close_*`) remove by id, which is right because they act on the entry they hold at that moment.

### I. One workspace

**The failing tests.** `crm-views/tests/clauses.rs` `a_view_of_another_workspace_is_refused_by_name` (the recorded `G.view.rename` with the stored view saying `workspaceId: another-workspace`): on the merged code the rename was **applied** (effects, the row renamed). `crm-state/tests/views_state.rs` `view_rows_of_another_workspace_stop_the_import` (the views of the recorded runs given again as REST rows, all of one workspace, then one of them of another): the one-workspace import passed and the mixed one **imported too**.

**The fix.** The rule's write guard (`guard_write`, every write to an existing view and its children goes through it) compares the view's `workspaceId`, where the row has one, with the caller's (`Context.workspace_id`): another is refused by name, `other-workspace` (a new reason in `REASONS`). The importer (`viewimport.rs`) stops when two view rows name different workspaces ("view rows of another workspace stop the import of views"). The offline table is unchanged: `recorded` passes (564 / 389 / 175 / 0; its stored views carry no `workspaceId`, so the guard does not apply there).

**To keep it true:** the importer knows no workspace of its own (the state import is not told which workspace it reads): it can only require that the rows agree; the guard compares with the caller's. A row without `workspaceId` is not refused (the GraphQL answers do not carry it).

### J. The live twin fails when its proof is missing

**The tool check before.** The merged exit was `died || differences || leftover.ref || leftover.ours || baseline.different`: a final state read that threw only logged a line, a clean-up that could not list the views skipped the listing (`if (!vs) continue`), and a difference of the 19 start-up reads after the run was printed and never counted. Evaluated on those three faults (`died` null, no difference, no leftover, baseline 0) the merged expression gives exit **0**.

**The fix** (`corpus/tools/view-live-twin.mjs`): `proofProblems`, written into the report and printed as `PROOF MISSING: ...`, and part of the exit: the start-up reads not taken before the first write (no final comparison), the final read failing, a clean-up or a post-clean-up listing that could not be had (or had no session to list with), and any read of the 19 that differs after the run beyond the expected - an expected difference is one where every differing path (all of them seen, none cut off by the cap) is `/data/minimalMetadata/collectionHashes[i]/hash` (`compareSnapshots` marks it `expected`). The final live twin of this stage must therefore exit 0 with `proofProblems: []`.

### K. Fail closed on a damaged state

**The failing tests.** `crm-store` (`state.rs`, unit) `a_damaged_state_stops_the_start_by_name`, through a store that answers `read_state`'s five reads with canned results: on the merged code a state of format 2 **with no control record was read** (a default control), and so were row counts that differ from the mark and a control text naming a collection twice (the test stopped at the first: "a damaged state was read"). `crm-state` (`views_state.rs`) `a_damaged_answer_stops_the_import_by_name`: the recorded runs with one collection named twice in `minimalMetadata.collectionHashes` **imported**. The other two cases of that test - a REST row without an id, a REST row listed twice - were already refused by name on the merged code (`Normaliser::ingest_rest`: "a REST view row has no id", "the REST view ... is listed twice"); the reviewers' finding was right only for the paths below, and nothing was added for those two.

**The fix.** `read_state` (the read every start and every reload goes through): a format-2 state without its control record is refused ("has no control record ... it is damaged; import it again"); the view rows, entities and roots read must equal the mark's counts, else refused with both numbers. `control_from_text`: a collection with two hash tokens is refused. The importer (`viewimport.rs`): a collection named twice in `collectionHashes` stops the import. The gateway does not start on such a store (`StateServing::open` reads it); a reload in a running gateway refuses the reads by name.

**To keep it true:** every writer of the state keeps the mark's counts (the import writes them, `write_state_change` updates `view_rows` and `entities`); a new kind of stored row needs its count in the mark and here.

### L. A row removed and put again in one write

**The proof** (`crm-views/tests/clauses.rs` `no_rule_removes_a_row_and_puts_it_again_in_one_write`): the effects of every recorded case of the offline table (and of each singular case through its plural) - no (kind, id) is both put and removed by one write. The test passed at its first run (on the code after K; since the merge the rule changed only by the refusal of part I, which takes effects away and adds none): no rule emits it, so nothing was changed; were one to, `change_of` would keep the row and drop the removal, and the row would get a new place - the test would then fail and name the case.

### The final runs (on the final build, each on a fresh copy `wp064p-*` of `wp064-store2`, deleted after)

| run | expected | now |
|---|---|---|
| state replay (`native-state-replay.mjs --b-key-file <ours>`, gateway on 3480) | 93 / 0 / 0 / 0 | **88 equal, 0 refused, 0 forwarded, 5 different** - explained, not an engine difference: the five are `FindMinimalMetadata` of the five sessions, and the only paths that differ are hash tokens. A direct comparison of the two `FindMinimalMetadata` (reference against ours, scratch script): objects equal, views equal as a set, collections in the same order, and the tokens that differ are exactly the ten a `createView` moves (`fieldMetadata, objectMetadata, view, viewField, viewFieldGroup, viewGroup, viewSort, viewFilterGroup, viewFilter, navigationMenuItem`). The reference's tokens moved after the base was imported: views were made and destroyed on it since (part F's run of this stage; the live twin `fin5` of stage 2b-4 too) - WORKPLAN rule 9; the tokens are opaque, so no build can equal them without a new import. A new import of the state (about 2,000 requests to the reference) was not made |
| record replay (`native-replay.mjs --identity --native-state on --a-gap-ms 1100 --port 3480`, demo user) | 390 equal, 92 unsupported, 2 different | **390, 92, 2** (`AggregateWorkflowRuns`, `FindManyWorkflowRuns`: `workflowRuns/totalCount`, the reference moved), 0 errors |
| first boot without Node (`first-boot.mjs`) | People, 80 rows | **80 rows**; 54 API requests; 2 console errors (as before) |
| twin against our gateway (`view-twin.mjs`) | 564 sent, 358 equal, 126 by name, 80 not compared, 0 different | **564, 358, 126, 80, 0**; by name: mutation-not-served 70, guest-and-no-view 20, unlisted 18, reference-database-error 13, not-observed 3, view-type 2; checkpoints 70: 27 equal, 47 not covered, 0 different (`FindMinimalMetadata` views 21 of 21, the 19 reads 3 of 3); event frames 20: 17 equal, 3 not compared, 0 different; 1,296 requests, 0 failed sign-ins |
| store-call net (`store_calls.rs`) | 4,645 cases, 2,658 equal, 0 wrong | **4,645, 2,658, 0 wrong** (answered 2,090; validation 526; refused 429; not a record request 200; unsupported by the engine 1,348, by the rule 52) |
| live twin of the gesture plan (`view-live-twin.mjs`) | 0 different; a non-zero exit when its proof is missing | **exit 0, `proofProblems` empty**; run `fin6` at 30 requests a minute: answers **71 of 71**, hashes that moved **71 of 71**, `FindMinimalMetadata` + `FindAllViews` after each write **71 of 71**, frames **71 of 71** (156 events), the 19 reads at the 18 full steps **18 of 18**, baseline **0 different of 38**; the 19 start-up reads before and after differ only in `collectionHashes[i]/hash` x10 (marked expected), for the key and for Admin, on both sides; 623 requests, 0 failed sign-ins, **left on the reference: 0 views** (nothing soft-deleted); not compared 2, as before (the UNLISTED steps, `GetViewGroups`). The reports of the live twin, the twin and the browser run are in `C:/Users/Dmytro/twenty-crm-wt/keep-wp064c` (outside the repository) |
| browser (`view-browser.mjs`, 12 gestures, two sessions) | every check true, no reload | **12 gestures, every check true, `noReloadEverywhere` true**; 13 view mutations of the pages (`UpdateViewField`, `CreateView`, `CreateManyViewFields`, `UpdateView`, `CreateViewFilter`, `CreateViewSort`, `DestroyView`) all answered - so the documents of the stock frontend are the shapes part B derived; nothing left in the state; finding 3 of 2b-4 (the chips of a second screen with the view open) as before; console errors 3 + 1, as before |

**Tests, one crate and one target at a time** (all pass): `crm-state` lib 26, `chains` 2, `corpus` 1, `prune` 1, `roundtrip` 1, `views_state` 13; `crm-views` `clauses` 30, `recorded` 1; `crm-store` lib 18, `auth` 14, `confinement` 18, `mark` 9, `state` 9 (1 ignored), `store` 43 (1 ignored), `changefeed_probe` (2 ignored); `crm-import` lib 12, `import` 14, `state` 4; `crm-gateway` lib 61, `commands` 1, `frontend` 5, `identity` 14, `native` 18, `proxy` 14, `record` 11, `routing` 5 (new), `state` 6, `view_writes` 12, `writes` 5; `crm-exec` lib 2, `exec` 46 (1 ignored), `phone_golden` 2, `write` 30. `cargo fmt --all -- --check`: clean. `clippy --all-targets -D warnings` for `crm-views`, `crm-state`, `crm-store`, `crm-gateway`: clean (two findings in this stage's tests - `err().expect()` and two `format!` without arguments - corrected and run again). `check-fork-diff.sh`: OK. The credential scan of every file the stage changed (recordings included): no hit.

**Two tools mended on the way** (oracle tools, no number of theirs touched): `lib.mjs` `startGateway` waited only 10 s for the gateway to answer, and the record replay failed twice with "the gateway did not come up" while a build ran (a debug gateway on this store needs 5 to 13 s); it now waits up to 90 s and kills the process it started if it never answers. `replay.mjs` left the reference session it had opened when the gateway did not start: it now signs it out first. Of the two failed starts, the second session was signed out by hand (its cookie file); **the first one's cookie was overwritten and that session could not be signed out** - it ends when it expires.

### What is left open after stage 3

* The state replay against `wp064-store2` can no longer give 93: the reference's hash tokens moved after that import (above). An import of the state after the last write to the reference would give it back.
* Doc 14 open item 2 is settled for the event stream and the view reads by part F; it should be carried into `docs/upstream/14-view-writes-observed.md` (not changed here).
* Part C: the reconciliation's `Moved` branch (a mark moved to another change between a failed commit and its re-read) is not exercised (one process holds the store's write lock).
* Part I: the importer is not told the workspace it imports, so it can only require that the rows agree.
* As recorded by the specification and not built: an import overlapping a write (a shared-store mode), and a process that dies between the commit and the publication.

### After acceptance: part C one step further, and doc 14

**After ANY error of the commit the mark decides.** A typed conflict reported by the commit returned `Moved` without reading the mark, and a retry is safe only after a confirmed abort. **The failing tests:** a new injected fault, `CommitFault::ConflictAfterCommit` (the transaction commits and the commit reports a typed `TransactionConflict`): the store's test got `Moved("a transaction conflict: ...")` while the change was in the store; the gateway's new test (`view_writes.rs` `a_create_view_whose_commit_landed_and_said_conflict_is_answered_once`) showed what that does to a `createView`: the gateway applied the rule a second time and answered its own committed view with a refusal by name ("createView: an id that exists"), so the client was told no for a write that had landed. **The fix** (`standalone.rs`): every commit error goes to the re-read of the mark - the change's id in the mark: landed (`Ok`); the mark as the change expected it: nothing landed - `Moved` if the commit said conflict, the fault otherwise; moved otherwise: `Moved`; not readable: `Unknown`. Both tests now pass: `Ok` with revision 5 and its five events once; through the gateway one store write, one view, one set of frames, no second attempt. The other fault cases (`WithoutCommit`, `Conflict` cancelled - still `Moved`, `AfterCommit`, `AfterCommitRereadFails`) are unchanged.

**Doc 14**: its open item 2 (a view of an object the caller may not read) is settled by part F and is now rule 17 of `docs/upstream/14-view-writes-observed.md`, with the recordings of `reader/`; the item keeps its number in section 8 as a pointer.

No oracle was run again for this: the change is inside the commit's error path, which no oracle reaches (no commit fails in their runs).

## Stage 4: the findings of acceptance round 2 (WP-064, 2026-11-23)

Stage 3 was merged and read again; two reviewers held with new findings, verified by the supervisor (F10-1..4, F11-1, F09-1). Stage 4 fixes parts A, B, C of the specification's "Stage 4" section, each from a test or tool check run and seen to fail on the merged code. Branch `eck-wp/064-4`. The build rule changed during the stage: `HOLD` is now a lock every session takes (atomically, one cargo command, released on every path); the wrapper of this stage does exactly that.

### A. The response selection is validated before the rule; an unreadable view write is refused

**The failing tests.** `view_writes.rs` `a_selection_the_schema_does_not_allow_is_refused_before_the_rule` (ten documents with a caller who may write views): on the merged code the first, `updateView(id: $id, input: $input)` with **no selection set**, was answered `{"updateView":{}}` and written - the reproduction of F10-2. `routing.rs` `an_unparsable_document_that_names_a_view_mutation_is_refused_by_name` (a directive on a variable definition, a syntax error in a `destroyView` document, a `deleteView` that does not parse; each with and without an upstream): on the merged code the first document (a directive on a variable definition, which our parser cannot read) was **forwarded** with an upstream configured (and with none it was refused only by the missing-upstream refusal, not as a view write).

**The fix.** `state/write.rs` `validate_selection`, run after the document's shape (part B of stage 3) and **before any rule**: a composite result has a selection, a scalar or an enum has none; every selected field exists on its type (`__typename` with no selection of its own); a fragment exists and can apply to the type; at every level and through fragments (each named fragment entered once per path; a fragment that contains itself is refused); no alias, argument or directive below the root (none was observed). Anything else is refused by name: no store call, no frame. `state.rs`: a document that does not parse, or whose operation cannot be chosen, and whose text names one of the seventeen or the sixteen (`named_view_mutations`: every GraphQL name of the text, fail closed) is refused by name - never forwarded, never a reason for the mark - in both modes; one that names none goes as before. An element of a batch that does not parse and names a view mutation counts as a view mutation (the whole batch is refused).

**To keep it true:** the projection of the answer (`project`) still checks the same things on the answer; the validation is what keeps a write from happening at all - a new kind of selection must be added to it, never only to the projection.
### B. No frame after the end, also in flight; an overflowed stream is cut at once

**The failing tests** (`stream.rs`): `a_cut_during_the_liveness_check_ends_the_stream_without_the_frame` and `a_deadline_passed_during_the_liveness_check_ends_the_stream_without_the_frame` - a liveness check that stops until it is released; a frame is dequeued, then the stream is cut (or its deadline passes), then the check is released with "alive"; and `a_stream_whose_channel_is_full_is_closed_and_the_others_go_on`, changed: on the merged code all three failed - the first two sent the frame (`Some(true)` where the body should end), the overflow test met the two drained frames.

**The fix.** After the liveness check returns, the cut flag and the deadline are looked at again before the frame is handed to the response. `Identity::session_is_live` takes the time after the store's lookup, not before. A stream that overflows is cut at once when its registration is removed: what it had queued is not sent. **This is a decision that changed, not a test made to pass:** stage 2b-2 drained the queue of an overflowed stream before ending it; now its client, which has lost frames and must read the state again anyway, gets nothing more, so that an invalidation of the workspace (`close_workspace`) reaches every stream.

**Redone after the shared target was found (05:12 onwards).** Two working copies had built into one target directory; cargo treats a workspace crate of either copy as the same artefact, so a binary could link the other copy's crates. The supervisor stopped the other worker's builds; inside the lock every workspace crate was cleaned (`cargo clean -p <crate>` for all fourteen) and **every result of this stage was redone**: the "fails before" runs of A and B on the merged sources with only the new tests in (the fixes taken out for the run, put back after) - the same failures as above; then the tests after the fixes (below). Nothing found before the clean is relied on.

### C. The live twin's final proof compares whole documents

**The tool check before** (a scratch script: the merged `compareSnapshots` verbatim, fed the reviewer's fixtures): a `FindMinimalMetadata` whose `objectMetadataItems` were reordered and a hash changed, and one with a view row duplicated and a hash changed, were both judged `expected=true` - the path difference pairs lists by id, so a reordered or a duplicated row leaves no path, and the hash path alone passed the gate.

**The fix** (`corpus/tools/view-live-twin.mjs`): the gate masks only the hash **values** of `FindMinimalMetadata.collectionHashes` and then requires the two reads to be equal as whole documents (`JSON.stringify` of both: key order, list order and duplicates count); the path difference stays in the report. `node eck/corpus/tools/view-live-twin.mjs --self-check` runs the gate offline on four fixtures (the control: only the hash values moved - expected; the two of the review and a renamed collection - not expected) and exits 1 on a wrong verdict; it now prints four `ok`.

### The final runs of stage 4 (after the clean; each on a fresh copy `wp064q-*` of `wp064-store2`, deleted after; the gateway binary copied out of the target directory inside the lock)

| run | expected | now |
|---|---|---|
| tests of `crm-gateway`, one target at a time | all pass | lib 63 (2 new, 1 changed), `identity` 14, `view_writes` 14 (1 new), `routing` 6 (1 new), `commands` 1, `frontend` 5, `native` 18, `proxy` 14, `record` 11, `state` 6, `writes` 5 |
| `cargo fmt --all -- --check`; `clippy -p crm-gateway --all-targets -D warnings` | clean | clean (two `format!` without arguments in the new routing test corrected first) |
| `view-live-twin.mjs --self-check` (part C) | the four verdicts right | 4 `ok` |
| twin against our gateway | 564 / 358 / 126 / 80 / 0 | **564, 358, 126, 80, 0**; by name: mutation-not-served 70, guest-and-no-view 20, unlisted 18, reference-database-error 13, not-observed 3, view-type 2; checkpoints 70: 27 equal, 47 not covered, 0 different; frames 20: 17 equal, 3 not compared, 0 different; 1,296 requests, 0 failed sign-ins - so every recorded document passes the new selection check (no recorded document selects what the embedded schema does not know) |
| browser (`view-browser.mjs`) | 12 gestures, every check true, every stock mutation served | **12 gestures, every check true, no reload**; the 13 view mutations of the stock frontend (`UpdateViewField`, `CreateView`, `CreateManyViewFields`, `UpdateView`, `CreateViewFilter`, `CreateViewSort`, `DestroyView`) all answered; nothing left |
| live twin against the reference (the stricter proof) | 71 of 71, proof whole | **exit 0, `proofProblems` empty**; run `fin7` at 25 requests a minute: answers, hashes, reads after each write and frames (156 events) **71 of 71**, the 19 reads at the 18 full steps 18 of 18, baseline 0 of 38; the 19 start-up reads before and after: only `FindMinimalMetadata` differs, and it is **equal as a whole document once its hash values are masked** (key and Admin, both sides); 623 requests, 0 failed sign-ins, every session signed out, **0 views left**, nothing soft-deleted |

`crm-gateway` is the only crate changed (and the live twin tool). The state replay was not run (it returns to 93 with the fresh base WP-070 imports).

The reports of the twin, the browser run and the live twin are in `C:/Users/Dmytro/twenty-crm-wt/keep-wp064d` (outside the repository).

## Stage 5: the findings of acceptance round 3 (WP-064, 2026-11-23)

Round 3: two reviewers accepted, one held with small findings (F14-1..3, F15-1/2, F16-1/2). Stage 5 fixes parts A to D of the specification's "Stage 5" section. Branch `eck-wp/064-5`. Everything that needs no compiler (the tests, the fixes, part D's tool change) was prepared first; the builds ran only after the supervisor's "go", alone among his workers in the shared target directory, under `HOLD`, starting with `cargo clean -p` for every workspace crate.

### A. The selection check does bounded work

**The failing tests** (`view_writes.rs`): `a_selection_whose_fragments_share_descendants_is_checked_at_once` (ten fragments, each spreading the next ten times: 10^9 visits when every spread is followed again; the check runs on a thread of its own with a 60 s limit) - on the merged code it did not end within 60 s ("Timeout": the check follows every spread anew); `a_selection_nested_too_deep_or_in_a_cycle_is_refused_by_name` (forty nested inline fragments; and a fragment cycle A -> B -> A) - on the merged code the forty nested inline fragments were served and written ("Too deep").

**The fix** (`state/write.rs`): `validate_selection` is now three functions over a `Seen` record. A named fragment is checked once per (fragment, type, depth) and the result reused - the work is at most the fragments times the types times the depth; a fragment met again while it is being checked at that type is a cycle, refused as before. Every level - an object below a field, a named fragment, an inline fragment - counts one; deeper than `MAX_SELECTION_DEPTH` (24) the document is refused by name ("nested more than 24 levels deep"). The recorded documents are four or five levels deep. The depth is part of the key so that a fragment checked shallow is not taken as checked where it would reach deeper than the bound.
### B. The keepalive follows the same rule as a frame

**The failing tests** (`stream.rs`): `a_cut_during_the_keepalive_check_ends_the_stream_without_the_comment` and `a_deadline_passed_during_the_keepalive_check_ends_the_stream_without_the_comment` - the paused liveness check on the timer arm; a cut (or an elapsed deadline) while it waits, then "alive": on the merged code both sent the keepalive (`Some(true)` where the body should end).

**The fix** (`stream.rs`): after the liveness check of the timer branch, the cut flag and the deadline are looked at again before the comment or the empty `next` is handed over, exactly as in the frame branch.
### C. A view mutation's name inside a string or a comment is not a view mutation

**The failing test** (`routing.rs` `a_view_mutation_named_only_in_a_string_or_a_comment_goes_the_ordinary_way`, with and without an upstream; four unparsable documents whose only view-mutation name is in a string, a block string, a comment, or a string with escaped quotes; and a document with a real occurrence after a string and a comment): on the merged code the first document (the name in a string) was refused as an unreadable view write instead of going the ordinary way (with an upstream it was not forwarded).

**The fix** (`state.rs` `named_view_mutations`): the scan reads the text as bytes (every delimiter is ASCII) and skips comments (`#` to the end of the line), block strings (to the next unescaped `"""`), strings (to the next unescaped `"` or the end of the line) and numbers; only names outside them count. Fail closed as before for everything else.
### D. The self-check's order, and the comment on `Streams::publish`

**The tool check before**: with `ECK_REFERENCE` pointing elsewhere, `view-live-twin.mjs --self-check` stopped with "the reference is http://127.0.0.1:3411" before running its fixtures; with `--out <new dir>` it created the directory. **The fix**: the gate is now two function declarations (`maskHashes`, `finalGate`, the slot of `FindMinimalMetadata` passed in), and the self-check runs right after the arguments are read, before any target check or `mkdirSync`; the tool's `compareSnapshots` is `finalGate` with its slot. Now: four `ok` with the wrong reference, and no directory made. The comment on `Streams::publish` says what the code does since stage 4: an overflowed stream is cut at once and nothing it queued is sent.

### The final runs of stage 5 (after "go": `cargo clean -p` for all fourteen workspace crates inside `HOLD`, then each build under its own `HOLD`; the binary copied out inside the lock)

| run | expected | now |
|---|---|---|
| "fails before" (merged sources, only the new tests) | each new test fails | A: the doubling chain did not end within 60 s, the forty-level nesting was served and written; B: both keepalive tests got the comment; C: the name in a string was refused as an unreadable view write; D: the self-check threw on the reference check and made `--out` |
| tests of `crm-gateway`, one target at a time | all pass | lib 65 (2 new), `identity` 14, `view_writes` 16 (2 new), `routing` 7 (1 new), `commands` 1, `frontend` 5, `native` 18, `proxy` 14, `record` 11, `state` 6, `writes` 5 |
| `cargo fmt --all -- --check`; `clippy -p crm-gateway --all-targets -D warnings` | clean | clean |
| `view-live-twin.mjs --self-check` | four verdicts right, before any target check | 4 `ok` (also with a wrong `ECK_REFERENCE`; no directory made) |
| twin against our gateway | 564 / 358 / 126 / 80 / 0 | **564, 358, 126, 80, 0** (on `127.0.0.1:3482`, see below); by name: mutation-not-served 70, guest-and-no-view 20, unlisted 18, reference-database-error 13, not-observed 3, view-type 2; checkpoints 70: 27 equal, 47 not covered, 0 different; frames 20: 17 equal, 3 not compared, 0 different; 1,296 requests, 0 failed sign-ins |

No browser run and no live twin: nothing they exercise changed in a way the tests do not pin (the selection check passes every recorded and stock document - the twin shows the 564 unchanged; the keepalive change only ends a stream that has already ended; the scan of unreadable documents never sees a document that parses).

**An incident on the way.** The first twin run went to the WRONG gateway: `127.0.0.1:3480` (the port both briefs named) was held by the WP-070 worker's `wp070-gw.exe`; this stage's gateway could not bind (os error 10048) and exited, the wait loop saw the port answer, and `view-twin.mjs` ran against that gateway for about three minutes (11:15 to 11:18) before it was stopped. It signed in as the seeded callers and sent the twin's view writes there; the supervisor was told at once and that worker deals with its store copy. The run that counts used this stage's gateway on `127.0.0.1:3482` (public origin the same address), after checking that the process listening there was this stage's binary (`wp064e-scratch\wp064r-gw.exe`, by pid). A tool is started only after that check.

## Stage 6: the findings of acceptance round 4 (WP-064, 2026-11-23)

The reviewer who held called every round-3 finding resolved and left three small things (F18-1, F18-2, the rest of F14-3). Branch `eck-wp/064-6`; our gateway on `127.0.0.1:3482` (3480 is the other worker's), its listener checked by process id before a tool ran. Builds after `cargo clean -p` for every workspace crate, each under `HOLD`.

### A. The scan of an unparseable document recovers at every line end

**The failing test** (`routing.rs` `a_backslash_before_a_line_end_does_not_hide_the_next_line`: an unterminated string ending in a backslash before LF, CR or CRLF, a view mutation's name on the next line; as a single request and as a batch member; with and without an upstream): on the merged code, with an upstream, the LF document was **forwarded** (the backslash carried the string over the line end and the name on the next line was missed).

**The fix** (`state.rs` `named_view_mutations`): in an ordinary string a backslash before LF or CR no longer skips it - the line end ends the string whatever stands before it; block strings and comments keep their rules.
### B. The first two chunks of a stream follow the rule too

**The failing tests** (`stream.rs`): `a_stream_cut_before_its_first_chunks_sends_nothing` (cut before the first poll; cut between the opening comment and the first empty `next`) and `a_stream_past_its_deadline_before_its_first_chunks_sends_nothing` (the same with the deadline): on the merged code both sent the opening comment after the cut, and after the passed deadline.

**The fix** (`stream.rs` `respond`): every chunk - the opening comment and the first empty `next` included - is produced only while the stream is not cut and its deadline has not passed (the check now stands before the step, for all three).
### C. The self-check before the libraries' guards

**The tool check before**: `ECK_PERM_LOCAL=1 node view-live-twin.mjs --self-check` (and the same with `ECK_REFERENCE=http://127.0.0.1:3411`) died with perm-lib's guard ("ECK_PERM_LOCAL=1 with the reference as the target: the pacing would be off") before any fixture ran - its static import ran the guard first. **The fix**: `perm-lib.mjs` is loaded by a dynamic import after the self-check; the libraries the self-check uses import nothing guarded. After: four `ok` in both environments and in a plain one; a real run with `ECK_PERM_LOCAL=1` still stops on the guard before anything is sent or made.

### The final runs of stage 6 (after `cargo clean -p` for every workspace crate; each build under `HOLD`; our gateway on `127.0.0.1:3482`, its listener checked by process id before the twin ran)

| run | expected | now |
|---|---|---|
| "fails before" (merged sources, only the new tests) | each new test fails | A: the LF document forwarded with an upstream; B: the opening comment sent after the cut and after the deadline; C: the self-check died on perm-lib's guard in both of the reviewer's environments |
| tests of `crm-gateway`, one target at a time | all pass | lib 67 (2 new), `routing` 8 (1 new), `identity` 14, `view_writes` 16, `commands` 1, `frontend` 5, `native` 18, `proxy` 14, `record` 11, `state` 6, `writes` 5 |
| `cargo fmt --all -- --check`; `clippy -p crm-gateway --all-targets -D warnings` | clean | clean |
| `--self-check` with `ECK_PERM_LOCAL=1`, and with it plus `ECK_REFERENCE=http://127.0.0.1:3411` | four verdicts right | 4 `ok`, exit 0, in both |
| twin against our gateway (port 3482) | 564 / 358 / 126 / 80 / 0 | **564, 358, 126, 80, 0**; by name: mutation-not-served 70, guest-and-no-view 20, unlisted 18, reference-database-error 13, not-observed 3, view-type 2; checkpoints 70: 27 equal, 47 not covered, 0 different; frames 20: 17 equal, 3 not compared, 0 different; 1,296 requests, 0 failed sign-ins |

No browser run, no live twin, nothing on the reference. The session was cut off by the account's usage limit after the twin had finished; the results above are read from its logs, nothing was run again.

## On v2.74.0 (WP-071 stage 6, 2026-12-23)

Recorded again on a clone of the v2.74.0 stack; what the release changed is `docs/upstream/20-v2.74.0-changed-answers.md`, section 6.

| check | result |
|---|---|
| table of recordings (`crm-views`, `recorded`) | 646 cases: 513 equal, 133 refused by name, 0 different |
| chains applied to a state (`crm-state`, `chains`) | 393 writes, 210 applied; hashes 112 of 112, the reads after a write 27 of 27 |
| `view-twin.mjs`, the recorded cases sent to our gateway | 619 sent: 428 equal, 113 by name, 78 not compared, **0 different**; checkpoints and frames 0 different |
| `view-index-replay.mjs --series I2` | 6 of 6 equal, the frames of a second session too |
| `view-live-twin.mjs`, the frontend's gestures at the reference and at ours | 71 steps: answers 71, moved hashes 70, reads 70, frames 71 (150 events) equal, start-up reads before the first write 34 of 34, **0 different, exit 0** |

- The 78 cases that are not compared are named in `contract/v2.74.0/view-writes/twin/view-twin-cases.json`. All have one reason: an earlier case of the same series was refused by name here, so the row they name is not in our store. 68 of them
  belong to the series of the callers (`W.*`), which begin with a private view, refused here.
- The live twin starts from a store imported from the clone it is compared with. Over an older import two start-up reads differed before the first write (the order of `FindManyApplications`, the checksum of the core SDK client), and it exited 1.
- The live twin compares, on the reference's side, only the collections both of its reads list in `collectionHashes`: the reference lists what its cache holds, 23 collections right after a run and 30 a minute later. On our side the lists must be equal, order included. So a collection the reference lists for the first time after a write has not moved; it is named (`hashesAppeared`). One that comes back with another token has.
- The white space of a column's label is JavaScript's (`N.label.*`, 16 cases): U+FEFF folds, U+0085 and U+200B do not, and the limit of 63 counts UTF-16 units after folding.
- `collectionHashes` is compared by shape in the live twin as in the state replay; which hashes moved is compared for each write.
- `view-twin.mjs` no longer excuses a difference because the case names the same field, object or caller as an earlier refused one, only because it names the same row.
- Refused by name as before: private views of one's own, calendar and list views, the mutations the frontend does not send.
- **What only the browser showed**: the frontend of v2.74.0 sends keys the plans of v2.59.3 do not (`presetFilter: null` in `createView`), and the rule refused them, so no view could be made on the screen. Its writes were recorded (`contract/v2.74.0/view-writes/frontend`, 45 writes) and are served: a column's label, a field of the related record in a column, a sort and a filter, `destroyViewField` (`docs/upstream/20-v2.74.0-changed-answers.md`, section 6).
- The reader observation (`contract/v2.74.0/view-writes/reader`) gives what it gave on v2.59.3: the user who may not read the object is sent the events of the view and sees it in the list.
