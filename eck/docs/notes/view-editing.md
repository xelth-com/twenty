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
