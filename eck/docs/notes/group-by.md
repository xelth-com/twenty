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

**Answered word for word** (`compat/group-by-rules.json`, ten refusals, sixteen recordings; each answered only when it is the one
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
| `records-order` | an `orderByForRecords` on anything but `position` (text, composite and relation keys, `id`), or of another shape |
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
