# Group-by served natively (WP-070)

The specification is `docs/wp/WP-070-group-by.md` (thirteen binding decisions); the observation is `docs/upstream/15-group-by-observed.md`
(36 rules, 790 recordings under `contract/v2.59.3/group-by/`).

## Stage 1

### Part 1: the comparator, pinned (decision 13)

**One module, `corpus/tools/groupby-compare.mjs`**, holds the classifier and the comparator; every group-by comparison of every tool goes
through it (`compare`, `compareWithRecording`), and `groupby-observe.mjs --part twin` writes `twin-cases.json` with its `classify`.

* **What is compared.** A group is compared whole: its dimension values, its `totalCount`, every selected aggregate, its records and its
  `pageInfo` - every key it has, in the order it has it. Class B exactly (groups in order, records in order); class C as a set of such
  groups, paired by their dimension values (what is left on either side is a missing or an extra group); class D with the records of a
  group as a set (edges sorted by their text; a start or end cursor that is the cursor of an edge of the same page counts as "an edge of
  the page", a cursor not on the page stays a difference). A refusal (class A) is compared whole, status and body. Cursors are compared
  decoded (`cursor:{json}`, as the recordings hold them). Our refusal by name (`eck_unsupported`) is the outcome `refused`, never equal,
  never different.
* **The classifier resolves variables.** A small reader of the document (one operation, no fragments: no recording has one) gives the root
  field's arguments with their variables put in; a variable that is neither given nor defaulted leaves its argument absent. An order is
  *decided* only where the answer shows it total: every two neighbouring groups (records) are told apart by one of the order's keys as
  the answer itself shows them (a dimension value, a selected aggregate, a selected node field). A key the answer does not show tells
  nothing apart. With no edges selected, or every page empty, the records are decided.
* **Tests** (`node --test eck/corpus/tools/groupby-compare.test.mjs`, 18): on made-up answers - a wrong aggregate in a class C answer, a
  wrong `totalCount`, two swapped records in an ordered window (B and C), a missing group, an extra group, a group with one record more
  (B, C, D), groups in another order under B, a group's keys in another order, a start cursor not on the page under D, another record in
  a set - each reported different; a swap under D, groups reordered under C, recorded (decoded) cursors against live (encoded) ones -
  equal; a refusal by name is `refused`. The classifier on made-up documents (a board's order in a variable, `orderBy: $orderBy` not
  given, ties on an aggregate) and on all 790 recordings: `twin-cases.json` must equal what `classify` makes of them.

**What changed in the classification** (790 recordings; A 118 and E 27 unchanged):

| | before | after |
|---|---|---|
| A | 118 | 118 |
| B | 202 | 205 |
| C | 388 | 380 |
| D | 55 | 60 |
| E | 27 | 27 |

48 cases changed class:

* **D -> C, 16**: the board's records documents `fe.02`-`fe.08` (14, Admin and the demo user) give `orderByForRecords` in a variable,
  which the old text match (`orderByForRecords:[{position`) did not see; `records.order.two` and `validate.ofr.relation` give an order whose
  text the match did not recognise. Their records are in a decided order (the positions shown in every group are distinct).
* **C -> B, 8**: `fe.09`-`fe.12` (Admin and demo, the relation grouping `{ownerId:true}` with the "no value" filter) answer no group
  (`[]`). The old rule gives B for an empty answer too; the committed file had them as C, so it was written before the old rule's last
  change or before these recordings were last made. No group is decided.
* **B -> C, 3**: `validate.order.empty` (`orderBy: []` orders nothing; the old text match counted it), `order.opp.agg.sum.asc` and
  `order.opp.agg.avg.desc` (ordered by an aggregate that is not selected: the answer does not show that neighbouring groups are not tied).
* **C -> D, 19** and **B -> D, 2**: records ordered by `position` where the nodes do not select `position` (`records.sel.edges.only`,
  `records.sel.nodim`, `records.sel.relations`, `records.sel.manyrel`, `records.dates.records`, `records.probe.fSelect.null`,
  `who.opp.records.*`, `who.task.records.*`, `who.view.tasks.assigned.records.*`): the answer does not show that the order is total, so the
  records of a group are compared as a set. (The data has distinct positions; a classification from the recording alone cannot know it.)

A to D: 763 before and after. The 24 frontend replays are now 16 C and 8 B; none is D.

### Part 2: a fresh base store (`C:\Users\Dmytro\twenty-crm-wt\wp070-store`)

Made from nothing, reads only, on 2026-11-23 between 06:55 and 08:20 (the reference quiet; the other session's deploy had ended at 03:23):

```
crm-import --from http://127.0.0.1:3411 --key-file <key file> --to <wp070-store>/store --rate 45 \
           --viewer-scoped eck/contract/v2.59.3/viewer-scope.json --state --eck eck
crm-import --identity --from http://127.0.0.1:3411 --key-file <key file> --to <wp070-store>/store --rate 45 --eck eck
eck-crm user set-password --store <wp070-store>/store --email <each of the four seeded callers>   (the seed's password, from standard input)
```

| | |
|---|---|
| records | 48 objects, all active; **39 imported, 47,264 records** (read 47,264, created 47,264, rejected 0), 810 pages, 1,654 s; 9 not readable by the key (the nine denied objects: `agentTurn`, `agentMessage`, `agentMessagePart`, `agentMessageReaction`, `campaignDelivery`, `messageSuppression`, `accessGroup`, `recordShare`, `shortLink`), as before |
| empty texts kept apart from null | `companies.tagline` 599, `people.avatarUrl` 245, `timelineActivities.linkedRecordCachedName` 14,215 |
| the mark | format 2, 39 objects, 47,264 records; withheld from the key `calendarEvent.description`, `calendarEvent.title`; viewer-scoped `agentChatThread`, `agentChatThreadParticipant` |
| workspace state | 1,952 requests in 2,591 s, 1,081 root answers, 2,925 entities; view rows View 79, ViewField 663, ViewFilter 2, ViewGroup 12; written 4,763 created |
| conflicts | **19, all as before** (12 `Role`, 7 `Application`), none among view rows |
| rows only one source has | **none**; keys no source had: none |
| order contradictions | 1, as before: `View - MinimalMetadata.views`, 79 rows, 39 neighbouring pairs the other way round (the order of `FindAllViews` taken) |
| identity | 19 requests: 1,005 users, 1,005 memberships, 9 roles; created 1,005 + 1,005 |
| requests | 2,938 + 19 to the reference, 0 failed |

It replaces `wp064-store2` as the base of every copy (`wp070p-*`).

### Part 3: the engine, for the two boards

**Where it lives.** The pure part is `crates/crm-core/src/group_by.rs` (no store): the plan of the selection and the arguments, the
dimension value, the grouping, `sum`, the ranking and the rank window, the shape of a group. The executor part is
`crates/crm-exec/src/group_by.rs` (the one read, the target check of a join column, the relations, the cursors) with the access in
`access.rs` (`group_access`); the route is `crm-gateway/src/native.rs` (`GroupBy` is now let through to the executor like `FindMany`
and `FindOne`). The reference's refusals are `compat/group-by-rules.json`, derived from the recordings by
`corpus/tools/derive-groupby-rules.mjs` (`--check` compares the committed file with the recordings); `crm-core` holds no sentence of
the reference.

**Served** (for every object, decision 1):

* `groupBy` of ONE dimension, as a list of one object or as the one object the frontend sends: a SELECT field (`{stage: true}`),
  or the join column of a many-to-one relation (`{ownerId: true}`). The dimension value is the stored text, or null (decision 7).
  A join column is served only where every non-null value names a live record of the target: one read of the target's table checks
  it (a relation of an object to itself is refused: that check would read the object's table twice). What the reference's join groups
  a missing or soft-deleted target under is not recorded.
* the list's `filter` (its compiler, its rejections, its soft-delete rule);
* `limit` by rule 20 (absent, null, 0, negative, not whole: 50 - `crm_port::query_constants::DEFAULT_NUMBER_OF_GROUPS_LIMIT`; a
  positive whole number as it is, no maximum);
* `totalCount` and `sum` of a NUMBER (`sum<Field>`) or of a currency's `amountMicros` (`sum<Field>AmountMicros`): accumulated in whole
  numbers (i128) and converted once; every stored value must be a whole number a double holds exactly, and every partial sum too
  (beyond 2^53 the reference's double would round): otherwise refused by name. An all-null group answers null;
* with `edges`: the records ranked by `orderByForRecords` on `position` and the list's `id` tie-break, in Rust, by a typed
  comparison with the null placement the direction word says; the rank window of rule 21 (ranks `offset + 1 .. offset + 10`;
  -1 gives 9 records, 1.5 acts as 1, null as 0, beyond Int none); nodes planned, loaded and shaped by the list's own functions
  (`plan_connection`, `load_around`, `shape_connection`), the list's cursor (`cursor_of`), `hasNextPage` and `hasPreviousPage` false;
  `pageInfo` without `edges` has null cursors; the group's `__typename` is `<Object>Connection` (recorded);
* a name the reference does not know is `null` (rule 2: `sumNope`, `sumAmount`).

**Answered word for word** (`compat/group-by-rules.json`, ten refusals derived from seventeen recordings, fifteen of which stage 1's gate answers (the other two ask a TEXT dimension, refused by name); each answered only when it is the one
thing wrong with the request - the selection planned, nothing refused by name, no second refusal, the filter not rejected):
`groupBy` absent or null; several keys in one grouping object (each a field); a key that names no field and no join column; a SELECT
field given false, null, a text or a number; a SELECT field given an object; `limit` a text; an argument the field does not declare;
with `edges`, an `orderByForRecords` key that names nothing, and `position` given a word that is not a direction; a `viewId` text no
form of a UUID can be. The envelope is the recorded one: `data: {<root>: null}` first, one error with `message` and `extensions` only.
They are validation: answered before permission, with no store call (the list's convention, doc 13 rule 5).

**Refused by name**, each with a reason code `group-by (<code>): ...` (the list stage 2 starts from):

| code | what |
|---|---|
| `dimension` | a dimension of any other type (TEXT, NUMBER, BOOLEAN, RATING, MULTI_SELECT, ARRAY, UUID, a composite and its sub-fields, RICH_TEXT); an inactive field; a SELECT given an object with `unnest`; several keys in one object when not all are fields; a grouping entry that is not an object |
| `dimensions` | two or more grouping entries; none (`[]`, `[{}]`, `{}`: one group of every row) |
| `date` | a DATE or DATE_TIME dimension (every granularity, time zones) |
| `relation` | a relation given whole or by a field of the related record (`company: {name: true}`, `owner: true`); a join column given anything but `true`; a self-relation's join column; a join column whose target is not served or is viewer-scoped; a join column value whose target is missing or soft-deleted |
| `group-order` | an `orderBy` of the groups (anything but absent, null or `[]`) |
| `aggregate` | any aggregate but `totalCount` and the served `sum`s (counts, percentages, unique values, min, max, avg, `sum` of something else) |
| `records-order` | an `orderByForRecords` on anything but `position` (text, composite and relation keys, `id`), or of another shape; a cursor (`edges.cursor`, `startCursor`, `endCursor`) of records whose order key the node does not select (part 4) |
| `view` | a non-null `viewId` that may be a UUID (decision 10) |
| `offset` | an `offsetForRecords` below -1 or of another kind |
| `limit` | a `limit` that is neither a number nor a text |
| `selection` | an alias, a fragment, a directive or an argument in the selection of a group; a field selected twice; a selection the list's planner refuses (its reason follows) |
| `cut` | the undecided cut (decision 3): more groups than `limit` with no `orderBy`; a group with records outside the window whose client keys tie at an edge of the window, or with no `orderByForRecords` at all |
| `capacity` | more matching rows than the list's text-order cap (50,000), or more than 64 MiB of documents (`GROUP_BY_BYTES_MAX`) |
| `value` | a stored dimension value that is not a text; a summed value that is not an exact whole number, or a sum beyond 2^53 |
| `validation-order` | two refusals of the reference in one request, or one and a rejected filter: which the reference reports first was never recorded |
| `permission` | a filter that matches nothing through a forbidden relation, in a group-by |

**Permissions** (decision 11): built from the compiled plan before the first store call, `OpKind::Aggregate` with or without edges.
Named: the grouped key (a join column goes to the object's `relations`, as the list does with a selected join column), the summed
fields, the fields of the nodes and, edges selected, the client's keys of `orderByForRecords`; the `id` tie-break counts as an
ordering (filtered), as in the list. Filtered: the filter's. A grouped join column's target is listed as pointed at (read only to
check that its records exist; not asked), so that every table touched is in the access.

**The one read** (decision 2): `SELECT data FROM <the object's table> WHERE <the compiled filter> LIMIT <cap + 1>` - one statement,
one read-only transaction; it carries every key of the matching rows (the id, the grouping value, the summed values, the order keys
and everything the node plan reads). Grouping, the cut, the sums, the ranking and the window are made in Rust from that result; our
own order of the groups (ascending by the raw value, the null group first) is not contract (with no cut the comparator takes the
groups as a set). The relations of every record of every page are then loaded by the list's loader, level by level, once for all the
groups.

### Part 4: the proofs, and every number

**The concurrent-write tests** (`crates/crm-exec/tests/group_by.rs`, a store wrapper `Barrier` that counts the reads of each table and,
once armed, applies a write right after the first read of the object's table has been answered - before the relation reads):

* `a_write_inside_a_request_does_not_split_the_cards_from_their_columns`: a card moves from NEW to MEETING and the cards' company is
  renamed between the one read and the relation read. The answer is one moment of the opportunities: every card's own `stage` is its
  column's value, NEW still counts 12 and holds the card, MEETING 3; the company - read by the list's loader afterwards - is the
  renamed one, exactly as a list's would be (decision 2's inherited property). The object's table was read **once**. The next request
  sees the move whole (NEW 11, MEETING 4 with the card last by position).
* `writes_between_requests_leave_each_answer_coherent`: a card moved and a card added between two requests: the sums, the counts and
  the cards of each answer are of one moment; one read of the object's table each time.
* `the_object_table_is_read_once_per_request`: the board's records document reads the object's table once and the company in a read of
  its own; the figures document makes one read in all.
* With them: the board's documents (cards, counts, the list's cursor, the next window, the exact sums), the join column (live targets
  only; a soft-deleted target refused by name), the undecided cut, the data file's refusal before any store call, stage 2's kinds
  refused before any store call, the list's filter rejection: 6 tests. The crm-core module has 9 more (the data file against the
  recordings, the board's documents, the reasons, grouping, sums, ranking and the window, the cursor refusal).

**The store-call net** (`store_calls.rs`; its corpus filter now also takes the operations whose name holds `GroupBy`; a fresh copy of
the base): **4,663 cases, 2,658 equal, 0 wrong** (before: 4,645 / 2,658 / 0). The 18 new cases are the corpus's group-by operations
(`OpportunitiesGroupByRecords` 10, `OpportunitiesGroupByAggregates` 5, `TasksGroupByRecords` 3), all answered with every table inside
their access: answered 2,108 (+18); the rest unchanged (validation 526, refused 429, not a record request 200, unsupported by the
engine 1,348, by the rule 52). The 65 group-by permission recordings of WP-067a stay "unsupported by the engine": they group by
composite sub-fields, text and relations' fields (stage 2's kinds), so the equal count did not move.

**The live twin** (`corpus/tools/groupby-twin.mjs`; the reference and our gateway side by side, reads only; our gateway on a fresh copy
of the base; the digests of the objects the cases read - ids, `updatedAt`, `deletedAt` of every record, soft-deleted included - taken
from the reference before and after: **equal, no case void**; the frozen recordings against the live reference: **0 drifted**; 861
requests to the reference at 45 a minute, 0 failed sign-ins, every session signed out):

| | equal | refused by name | different |
|---|---|---|---|
| the 24 frontend replays (16 C, 8 B) | **24** | 0 | **0** |
| the other 739: class A (118) | 19 | 99 | 0 |
| class B (197) | 20 | 177 | 0 |
| class C (364) | 59 | 305 | 0 |
| class D (60) | 10 | 50 | 0 |

The 631 refusals by name, by reason (the list stage 2 starts from): `group-by (dimension)` 245, `(date)` 129, `(aggregate)` 87,
`(relation)` 43, `(cut)` 30, `(group-order)` 27, `(dimensions)` 21, `(view)` 18, `(records-order)` 5, `(selection)` 4; REST
(`/rest/<plural>/groupBy`, decision 12: not served, no reference configured) 10; an object not imported (`agentTurn`) 5; the list's
filter refusals 5 (a relation in a filter, `in: []`, an unknown field, a value that is no option, a number for a SELECT); the duplicate
root field 1; the parse error 1.

* **The one difference found, fixed by refusing**: `records.probe.fSelect.null` (class D) - ordered by `position`, the node does not
  select `position`, and the reference's `endCursor` is `{"id": ...}` without the position, where ours (the list's cursor) holds it.
  Every other recording that shows a cursor selects the order key. So the reference's cursor of a group's record carries an order key
  only when the node selects it - **decision 4's "the cursor is the list's" does not hold in that case** (whether the list does the
  same is not recorded: every list recording with a cursor selects the key). Stage 1 refuses that shape by name
  (`group-by (records-order)`) instead of making it from one recording; the run above is after the fix.
* **A first full run was void** and is not counted: the sessions' access tokens expire after about half an hour, and from case 405 on
  the reference AND our gateway both answered `Token has expired.`, which the comparator rightly called equal. The tool now signs a
  session in again every 15 minutes and never compares a pair in which either side answered a credential failure.

**Every number against the expected one:**

| oracle | expected | now |
|---|---|---|
| state replay (a fresh copy of the base) | 93 / 0 / 0 / 0 | **93 / 0 / 0 / 0**, after the state was imported a second time: at the first try 88 / 5 - the five `FindMinimalMetadata`, only the `fieldMetadata` hash token, which the reference had moved after the first import; the re-import (`--state-only`, ended 2026-11-23 11:22) updated that one row |
| record replay (`native-replay.mjs --identity --native-state on`, the demo user) | 390 equal, 92 unsupported, 2 different | **392 equal, 92 unsupported, 0 different**: the two `workflowRun` reads are equal on a fresh import (the reference had moved them against the old base); the 92 are the known ones |
| the group-by operations of the corpus | on their own line | **not part of the record replay**: its operation set is `FindMany* / FindOne* / Aggregate* / CombinedFindMany*`, which `*GroupByRecords` and `*GroupByAggregates` do not match - so none of the 92 was a group-by (the brief's premise does not hold). They are exactly the 12 distinct documents of the twin's frontend part: as the demo user **12 of 12 equal**, as Admin 12 of 12 |
| first boot without Node (`first-boot.mjs`) | People, 80 rows | **80 rows** (a first run counted 60: the tool stops at the first count above 5 while the table still renders; the next run 80) |
| twin of the view writes (`view-twin.mjs`, a fresh copy) | 564 / 358 / 126 / 80 / 0 | **564 / 358 / 126 / 80 / 0** |
| store-call net | 4,645 / 2,658 / 0 wrong | **4,663 / 2,658 / 0 wrong** (+18: the group-by cases) |
| tests, one target at a time | all pass | crm-core lib 179, `document_fixtures` 3; crm-exec lib 2, `exec` 46 (1 ignored), `group_by` 6 (new), `phone_golden` 2, `write` 30, `store_calls` 1 (with its store); crm-gateway lib 61, `commands` 1, `frontend` 5, `identity` 14, `native` 18, `proxy` 14, `record` 11, `routing` 5, `state` 6, `view_writes` 13, `writes` 5: 0 failed; `node --test groupby-compare.test.mjs` 18 |
| `cargo fmt --all -- --check`; `clippy --all-targets -D warnings` (crm-core, crm-exec, crm-gateway) | clean | clean |

**How the runs were made, and what was void.** The target directory is shared. On 2026-11-23 a second working copy built into it at the
same time, and because a path package's artifact hash does not hold its path, each copy's builds counted as up to date with the other's
sources: a gateway built at 06:59 and 08:30 held none of this branch's crm-exec, and the state replay and the first twin made on it were
void. From then on every crate of the workspace was cleaned (`cargo clean -p` for every member) before this branch's first build after a
pause, every binary and test executable was copied out of the target directory while the lock was held, and every oracle above ran on
those copies. The results that could only have compiled from this branch (the crm-core and crm-exec group-by tests) stood; the base store
stands (none of the crates the importer links differs between the two branches). Between 11:15 and 11:18 another worker's view twin
reached a gateway of this branch on a store copy: the copy was discarded; the records of the objects the twin reads on it were checked
equal to a fresh copy's (digests) before.

### Left open after stage 1

* **Stage 2's list**: the reasons above, by count; dates, two dimensions, the order of groups, every aggregate, the validation answers
  beyond the ten of the data file, a relation's sub-field, `viewId`.
* **The cursor of an unselected order key** (above): one recording; decision 4 needs a sentence for it, and the list's behaviour in the
  same case is not recorded.
* **A join column whose target is missing or soft-deleted**: refused by name; what the reference's join groups it under is not recorded.
* **The order of validation and permission**: a refusal of the arguments is answered before permission (the list's convention, doc 13
  rule 5); no group-by recording shows a forbidden caller with an invalid argument.
* **`sum` of a value that is not a whole number** (a NUMBER with a fraction): refused by name - Postgres adds `float8` in its own order,
  so an exact decimal sum is not surely the reference's answer there; it needs a recording.
