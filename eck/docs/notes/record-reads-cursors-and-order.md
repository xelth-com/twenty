# Record reads: cursor pages, a withheld value, the records of a relation (WP-072)

Reference: stock Twenty v2.74.0. Everything it does below was asked of it on 2026-12-25; the questions and answers are in
`eck/contract/v2.74.0/cursor-pages/` (`arguments`, `malformed`, `contents`, `relations`, `relation-order`), taken with
`corpus/tools/cursor-observe.mjs` and `relation-order-demo.mjs`. The unit tests of `crm-core/src/page.rs` run over the first two files.
How to repeat the runs: `corpus/round/wp072/` (`cycle.sh`, `reads.sh`, `drag.sh`).

## 1. Cursor pages

- **The page.** `first`, else `last`, else 200, never more than 200. Backward if and only if `before` is given, even as `""`; `last` alone pages
  forward. The order in which bad arguments are answered: wrong type, then pairs that exclude each other, then a negative number; a bad UUID in
  the filter comes before a bad cursor.
- **The cursor.** Base64url of a JSON object of the sort values and the id. The reference reads the values by path (nested or dotted), takes a
  position as text, serves `id: null` by leaving out the last comparison, and takes a falsy JSON value for the first page. We read the same.
- **The comparison.** One branch per term (the terms before it equal, this one after the cursor's), nulls by the ordering's own rule, the id last.
  Numbers, dates and ids are compared by the database. Text is compared by the collation of WP-053 in the server, with the terms after it.
- **Whose cursors.** Ours hold the stored values (`2026-11-18T17:06:26.453582Z`), the reference's the raw Postgres text
  (`2026-11-18 17:06:26.453582+00`). Each side reads its own; ours reads the reference's too. A nested connection's cursor holds the id alone
  (the reference: the root's sort values); the reference ignores a relation's `after`, so nothing reads it.

**The paging twin** (`corpus/tools/cursor-pages-twin.mjs`, reference 3590, each side following its own cursors forward and then back, page by page: the
ids in order, both flags, whether each cursor is there, `totalCount`): 7 lists, 99 walks, of them 96 equal in 86
orderings (numbers, dates, texts, composite parts, fields of a related record, nulls first and last, ties, filters, offsets): 807 pages forward and 802
back, 0 different. Then 102 single questions with cursors and sizes of our making: 83 equal, 19 refused by name, 0 different. The report is
`pages-report.json`.

The three walks refused by name order by a select field (`tasks.status`, `opportunities.stage`) or by a text after a number. The 19 questions refused by name are the kinds listed at the end.

## 2. A withheld value

A value that the import was shown as the reference's placeholder (`FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED`: titles and descriptions of
events of other people's calendars) is answered as that placeholder, in lists, single records, relations at every depth, over `/rest` and in the
answer of a write (WP-089; WP-072 refused such an answer by name, which emptied the page of every record with such an event). It is what the
reference gives whoever may not read the value, so it tells less, never more. **One difference is known:** the owner of the calendar reads the
true title there and the placeholder here, until the channels are served (WP-092). The twins name it (`corpus/tools/owners-title.mjs`); the other
way round, ours showing what the reference hides, stays a difference.

Conditions stay refused by name: a filter (a mutation's too), an ordering, a search, a group-by, an aggregate or a join column on such a field would
work on the placeholder. So does a write whose timeline activity would keep the placeholder as the name of its record (a new link to such an
event): the reference writes the true title there and shows it to everybody. The placeholder enters the store by import only; the event itself
is written by nobody here (`v2.74.0-permissions.md`).

**The drag of a kanban card** (`corpus/tools/drag-mutation-twin.mjs`, recorded in `drag-mutation.json`). No recording holds the text of the stock
`UpdateOneOpportunity`; the tool puts it together by the frontend's rule from the selections recorded in `FindOnePerson` and `FindOneCompany`, and first
checks that the rule gives those two texts back. Against the clone on 3480: the same selection read for 24 opportunities, 16 equal, 8 refused by name (a
calendar event whose title is the placeholder), 0 different. Then one served card (59 records in its answer) was dragged to another column and back:
both mutation answers and both read-backs equal, `updatedAt`, `updatedBy` and the timeline left out of the comparison (each side's own instant and
actor). The drag of a card that reaches a placeholder: refused by name, nothing written. `inboxThreadTargets` is not in the text: our permissions answer
says the chat objects are not readable, so the stock page does not ask us for them.

## 3. The records of a to-many relation

`relation-order.json`, a company with people on the disposable stack: p1..p5 created in turn read p1 p2 p3 p4 p5, and again the same. After an update of
p2's name alone they read p1 p3 p4 p5 p2. With 65 people, 60 are shown, and an update of p27 alone puts p61 in its place. So both the order and, above 60,
the choice are where the rows lie in Postgres: an accident of storage, not something to be equal to.

- **Ours:** `createdAt`, then `id`. It is what the reference shows as long as no row was updated (the rows lie in the order they were
  written), it does not move when a record is edited, and both values are in every record. More than 60: the first 60 of that order.
- **With `first: N`** the reference orders by id and shows min(N, 60). So do we, and that is compared in order.
- `totalCount` counts every live record of the parent (v2.59.3 stopped at 60). `last`, `after` and `offset` are taken and ignored. A soft-deleted
  record is neither counted nor shown. A relation below a to-one is there whether `deletedAt` is selected or not (v2.59.3 needed it).
- **The comparison** (`corpus/tools/to-many-sets.mjs`, used by `startup-twin.mjs --records`): the edges inside a record are compared as a set by
  id, every value of every record still counts, and the answer is named as equal by design. If both sides show 60 out of the same larger
  `totalCount`, the ids both show are compared. `native-replay.mjs` (crm-difftest) still compares by position.
- **Cost:** one statement per relation and level reads the live children of all parents, up to 60 per parent and one more; only when that is not
  enough their keys are read, and then the documents of the ones shown.

**The replay of the record reads** (five callers, sessions 01 and 03, 624 requests, reference 3590): before (WP-071) 340 equal, 90 equal but for what is ours
by design, 194 refused by name; now 349, 92, 183; 0 different in both. Of the 40 refused for a withheld value 9 are answered, 18 now stop at the next
reason in the same request (the chat objects), 13 do reach a placeholder (answered with it since WP-089). The 2 refused for a relation's order are answered. Unchanged: 95 roots that are
not records, 30 with the url of a stored file. The replay of the workspace-state reads: 92 of 92 equal, as before.

## 4. A filter through a one-to-many relation (WP-089)

The page of a list asks for its people by `{listMemberships: {listId: {in: [...]}}}`. The reference asks for each person whether a member `EXISTS`
that meets all the conditions inside. 29 questions by three callers: `contract/v2.74.0/relation-filter/`, asked again by `corpus/tools/relation-filter.mjs`.

- All conditions are asked of the same child. `{}` asks for any child, `not` is the plain opposite, `and`, `or` and `not` stand inside as outside.
- Deleted children do not count, whatever the filter says about the child's own `deletedAt`. They do when the filter of the records names `deletedAt`.
- A relation inside a relation, and a member of a morph one-to-many (`pet.polymorphicHelperRockets`), are errors of the reference, answered in its words.
- Here the children are read first, one statement per relation, and the ids of their parents are bound: `data.id IN $ids`. More than 50 000 parents: refused.
- Rights: the child's object and the fields named are asked of the caller (`permissions-enforced.md`, clause 7).

Refused by name: a filter through a to-one relation (by its id column it is served), through an object of which the caller reads some records only, in a
group-by, a search or a mutation.

## What is refused by name

- An `offset` or page size the database refuses (a fraction, a negative offset), a cursor value of the wrong kind (`"abc"` for a number), an
  unpaired surrogate or odd padding in a cursor, a cursor error in a request that permissions refuse too: the reference answers with its database's error.
- `viewId`; ordering by a text after a term that is not text; ordering by a select field.
- `filter`, `orderBy`, `before`, a variable or a bad value as `first`, an unknown argument on a relation; a to-many below a to-many (the reference
  answers `TOO_COMPLEX_QUERY`).
- A filter, an ordering, a search or an aggregate on a withheld field; the url of a stored file;
  the chat objects (`inboxThread*`).
