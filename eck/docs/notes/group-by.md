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
