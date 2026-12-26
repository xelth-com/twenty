# To-many relations in a selection, and what they taught about the reference (WP-049)

> v2.74.0 changed rules 1, 2, 3 and 5 below (`first` counts and `filter`/`orderBy` are honoured, `totalCount` is no longer capped, a relation below a
> to-one is always there), and several records are now served in an order of ours: `record-reads-cursors-and-order.md` (WP-072) has the present rules.

Everything below was run on 2026-11-19 against the reference (stock Twenty v2.59.3, seeded demo workspace) and a copy of the verified
import (`native-store-049`, copied from `native-store-051`: 40,215 records in 39 objects, the import mark kept), with debug builds on the
development machine, the gateway on port 3420. The reference answers the importing API key for the probe, the scan, the timings and the
single questions below; the replay (the oracle) asks it as the demo user, the way the stock frontend does.

How to repeat it (the store is copied first):

```
node eck/corpus/tools/native-replay.mjs --native-store <copy>/store --port 3420 [--native-objects <list>]    # the oracle: ALL record reads
node eck/corpus/tools/probe-native.mjs  --key-file <key> --store <copy>/store --port 3420 --skip-people-companies --relations company,person,opportunity,note,workspaceMember,task,eckProbe
node eck/corpus/tools/scan-native.mjs   --key-file <key> --store <copy>/store --port 3420 --only-relations
node eck/corpus/tools/bench-native.mjs  --key-file <key> --store <copy>/store --port 3420 --relations
```

## 1. What the reference does with a to-many relation (each rule with the question that showed it)

The brief pointed at upstream's `process-nested-relations.helper.ts` for the arguments of a nested relation. That file is **v2.60**'s: the
commit "Apply filter, orderBy and first on nested one-to-many connections" (#30347, 2026-11-16) came after v2.59.3. The version before it
(`git show 6ba55e041d^:...`) is what the reference runs, and every rule below was asked of the reference anyway.

1. **Every argument of a to-many relation is accepted and ignored.** Asked, for a workspace member who owns 193 companies:
   `workspaceMember(filter: {id: {eq: M}}) { accountOwnerForCompanies(ARGS) { totalCount edges { node { id } } } }` with ARGS one of
   `first: 3`, `first: 0`, `first: 100`, `first: -1`, `first: "x"`, `first: 3.5`, `first: null`, `offset: 5`, `last: 2`, `after: "abc"`,
   `foo: 1`, `orderBy: [{id: DescNullsLast}]`, `orderBy: "x"`, `orderBy: [{nope: AscNullsFirst}]`, `filter: {name: {eq: "zzzz"}}`,
   `filter: {nope: {eq: 1}}`, `filter: {deletedAt: {is: NOT_NULL}}`: every answer is the answer without arguments (60 records, the same 60,
   in the same order). No validation either: a malformed value, an unknown name, a required variable that was not supplied
   (`query($l: Int!) { ... people(first: $l) ... }` with no variables) are all answered normally. We accept and ignore them all.
2. **At most 60 records per parent, and `totalCount` is the number loaded, not the number there are.** The same member shows
   `totalCount: 60` and 60 edges; the root `companies(filter: {accountOwnerId: {eq: M}}) { totalCount }` says 193. (Also `ownedOpportunities`
   150 -> 60, `assignedTasks` 591 -> 60, `timelineActivities` 14,387 -> 60.) Without `edges` the answer is the same (`people { totalCount }` is 2 for
   a company of two).
3. **The order of a parent's records is not stated, and is not reproducible from the data.** The reference's statements for a to-many relation
   have no `ORDER BY` (a per-parent `LIMIT 60` subquery, then `WHERE id IN (...)`): the order is Postgres' heap order. Asked: the people of
   all 599 companies (`companies(first: 200) { edges { node { id people { edges { node { id } } } } } }`, three pages) against every candidate
   order the data offers. By `id`: 290 of 598 two-person companies match, i.e. chance. By `createdAt`: all 1,200 people have the same
   `createdAt` (a bulk seed), so it orders nothing. By `position`: 596 of 598 match, and two do not (the pairs 988/987 and 1186/1185 come
   in the other order). So the heap order of this seed is almost, not exactly, `position`; what it is for a given parent after an update cannot
   be known here. A find-one gives the same order as a page (checked on 25 companies), so there is no "small query" order to learn.
   **Therefore** a relation's records are shown only where no choice among them exists: the parent has at most one (then the order is moot, the
   set is known), or the selection does not show records (`totalCount`, `__typename`, `pageInfo { hasNextPage hasPreviousPage }` need none:
   the count is exact for any number of records, being capped at 60). A parent with two or more shown is refused, by name, with the parent
   and the count.
4. **A to-many nested in a to-many is the reference's error**, whatever lies between them (a to-one included):
   `{"message":"Query complexity is too high. One-to-Many relation cannot be nested in another One-to-Many relation.","extensions":{"code":"BAD_USER_INPUT"}}`
   (`company { people { edges { node { company { people ...` and `noteTargets { edges { node { note { attachments { ...` both). Refused here by name; not served.
5. **A relation below a to-one relation is empty unless the to-one's selection names `deletedAt`.** The reference assigns a to-one target as a copy,
   made before the target's own relations are loaded (`assignManyToOneRelationRecords`); only when `deletedAt` is selected is the record itself
   assigned. Asked: `person { company { id people { edges { node { id } } } } }` for a company of two answers `people: {edges: []}`; with
   `deletedAt` on the company it answers both. A to-one below a to-one is `null` the same way (`company { id accountOwner { id } }`); a to-many
   gives an empty connection (`edges: []`, `totalCount: 0`, `pageInfo` with `false`, `false`, `null`, `null`). The record page always selects
   `deletedAt` (`note { ... deletedAt id noteTargets { ... } }` in the corpus's `FindManyNoteTargets`, answered in full). Implemented as the reference
   does: the plan knows whether a to-one's target selection names `deletedAt` (`NodeItem::Relation::shows_deleted`), shaping gives the copy's
   empty answer, and the levels below a copy are not read.
6. **A to-one whose target is soft-deleted is `null`, and the join column that points at it is `null` too** wherever it is selected in that record
   (found in the code, then asked: five timeline activities have `targetEckProbeId` = one of the two soft-deleted `eckProbe`s; the reference answers
   `targetEckProbeId: null, targetEckProbe: null`, with and without `deletedAt` selected on the probe). **This was wrong in the executor before this
   package**, which answered the deleted target's data (its test said "the reference loads it withDeleted"); no corpus request or probe had a deleted
   target, and the whole-data scan did not select to-one relations. Fixed in `shape_node`, tested, and covered by the relation scan.
7. **Depth.** A record at relation depth 5 (the root is 0; every relation hop, to-one or to-many, adds one) is `{"data": {"root": null}, "errors": [{"message":
   "Maximum depth of 5 reached", "extensions": {"subCode": "MAX_DEPTH_REACHED", "userFriendlyMessage": "An error occurred.", "code": "BAD_USER_INPUT"}}]}`;
   a record at depth 4 is answered (asked, with the chain `timelineActivity > targetPerson > company > people > company [> accountOwner]`, `deletedAt`
   selected at each step). It depends on the data: a company with no people ends the chain early and there is no error. Served as the reference
   does (a rejection once a record at depth 5 is shaped), not refused.
8. **Shape of an empty and of a one-record connection.** `edges: []`, `pageInfo: {hasNextPage: false, hasPreviousPage: false, startCursor: null, endCursor: null}`,
   `totalCount: 0`; with one record `startCursor` = `endCursor` = the edge's cursor, which is base64url of `{"id":"<the record's id>"}` for a find-one. A nested
   cursor is built from the *root's* order applied to the nested record's own loaded values, so under a root ordered by `position` a nested person's cursor holds its
   `position` when the selection loaded it. We write the id alone; the differences go into `corpus/ignore.toml` as three paths with `**` (a new
   wildcard of `crm-difftest`: one or more path segments), with their reason.
9. **No validation of the selection.** An unknown field of a nested connection is `null` (`people { fooBar }` -> `"fooBar": null`), as at the root; a relation selected
   without fields returns a whole record (refused here); an alias collapses onto the field name (refused here); `edges` without `node` is `INTERNAL_SERVER_ERROR`
   ("Cannot read properties of undefined (reading 'id')", refused here); `@skip` on a relation is not honoured by our parser (refused).
10. **Morph relations.** `company.noteTargets` points at the *head* `noteTarget.target`, which has no column; the records of the relation are those whose join column
    of the **member** that points back at the company is the company's id (`targetCompanyId`; `company.eckprobesmorphcompany` -> `eckProbe.fMorphRelationCompanyId`). 125 of the
    128 to-many fields of the workspace resolve to a stored join column this way (checked against the definitions, then by the relation scan); the other three are
    the head of the morph one-to-many of `pet` (`polymorphicHelper`, no field of the schema) and its two members (`polymorphicHelperRockets`,
    `polymorphicHelperSurveyResults`), served since WP-089: a member's records hold the pet's id in the column of the plain field it names (`rocket.helpedPetsId`). A **member of a morph relation as a to-one** (`noteTarget { targetCompany { id name } }`,
    `eckProbe { fMorphRelationCompany { id } }`) behaves as a plain to-one with the join column `<name>Id`; served (it was refused before).
11. **Ordering by a field of a related record** (`orderBy: [{thread: {lastActivityAt: DescNullsLast}}]`): the reference left-joins the target and orders by its field, a record with
    no target, or a soft-deleted one, reads as null (asked: timeline activities ordered by `targetEckProbe.createdAt` with and without the five whose probe is deleted: equal).
    Served for a non-text field (the six corpus requests); text stays refused (collation, another package).

## 2. The oracle, before and after

Columns: *equal / refused (`eck_unsupported`) / different*. Only the operations whose result changed are listed; the other 31 are as in
`native-reads-all-objects.md`. Before = the code of WP-051 as it was (built from `HEAD`, run first, `replayed 484 equal 360 unsupported 124 different 0`).
After = this package's code, the gateway serving every object of the import mark (the default). The last column is the same code with the objects
the reference's *other users* make unreliable not served (section 2b).

| operation | requests | before | after, every object served | after, 3 objects not served (2b) |
|---|--:|--:|--:|--:|
| FindManyAgentChatThreadTargets | 6 | 0 / 6 / 0 | 6 / 0 / 0 | 0 / 6 / 0 |
| FindManyAgentChatThreads | 5 | 0 / 5 / 0 | 0 / 0 / **5** | 0 / 5 / 0 |
| FindManyMessageCampaigns | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| FindManyNoteTargets | 6 | 0 / 6 / 0 | 6 / 0 / 0 | 0 / 6 / 0 |
| FindManyNotes | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 0 / 1 / 0 |
| FindManyTaskTargets | 6 | 0 / 6 / 0 | 6 / 0 / 0 | 0 / 6 / 0 |
| FindManyEckProbes, AggregateEckProbes, FindManyEckProbeReqs (2), AggregateEckProbeReqs | 5 | 5 / 0 / 0 | 5 / 0 / 0 | 0 / 5 / 0 |
| **all 41 operations** | **484** | **360 / 124 / 0** | **380 / 99 / 5** | **356 / 128 / 0** |

The twenty requests turned into equal answers: the six `FindManyAgentChatThreadTargets` (ordering by `thread.lastActivityAt`, rule 11), the six `FindManyNoteTargets`
and six `FindManyTaskTargets` (the whole record-page tab: a to-many below a to-one with `deletedAt`, morph members as to-one relations, rules 5 and 10), `FindManyNotes` and
`FindManyMessageCampaigns` (to-many relations whose parents hold at most one record). One `FindManyMessageLists` stays refused (a list with two members).

**2a. The five that differ.** `FindManyAgentChatThreads` was refused before only because its selection holds `participants`; served, it answers the importing key's six threads, and the
demo user's session, which the replay asks, is shown more (the same query on the reference with the API key answers six, equal to the store). Agent chat threads are private
to their owner: *what a key sees of an object and what a session sees are different row sets*, which the import mark does not record (it records only fields withheld, WP-051 defect 2).
The root listing without the relation (not in the corpus) was a wrong answer for that viewer before this package too. This is not special-cased: it needs a decision for the importer and the mark
(rows a key cannot see), and is an OPEN QUESTION of this package. With `ECK_CRM_NATIVE_OBJECTS` naming every marked object but `agentChatThread` the five are refused by name (last column).

**2b. The reference is written to while this runs.** From about 20:40 on 2026-11-19 other work created records in the same reference (`eckProbe`s with supplied dates, `eckProbeReq`s, 8 then 24
people named `eck-r1-test`, 800+ timeline activities): the store is a copy of an earlier moment. Runs of this package therefore drifted from each other and not because of the code:
the first run above was made on the build before the last refinement (the count of a relation with soft-deleted records, below); the two runs on the final build (`cargo test` and clippy clean on it) were `376 / 99 / 9` and `378 / 99 / 7`: the five of 2a, and the rest the drift (`eckProbe` list and aggregate in the first, in both `workflowRun` list and aggregate: workflow runs the other work created); with `eckProbe` and `eckProbeReq` not served `362 / 117 / 5` (twice, identical),
and with `agentChatThread` not served too `356 / 128 / 0` (the last column; its repeat was hit by the 8 new people: `AggregatePeople` 1208 against 1200). The last column also loses 12
requests that are equal when `eckProbe` is served (the morph members `noteTarget.targetEckProbe` and `taskTarget.targetEckProbe` name it): not serving an object takes every relation to it too (WP-051 defect 6).
The probe and the scan below leave `eckProbe` out for the same reason, and the scan reads `timelineActivity` with `--created-before 2026-11-19T00:00:00Z` (records of the seed, the store's moment).

## 3. What is still refused, by reason

The 99 refusals of the default run, by reason:

| requests | reason | operations |
|--:|---|---|
| 41 | a to-many relation shown, a parent with several records and no order stated: `accountOwnerForCompanies` of the workspace member (193 companies; at most 60 are kept, and which is not known) | FindOneWorkspaceMember 41 |
| 33 | `calendarEvent.title` withheld from the importing key (the record page's `calendarEventTargets { node { calendarEvent { title } } }`; the placeholder is stored, WP-051 defect 2) | FindOneCompany 8, FindOnePerson 14, FindOneOpportunity 9, CombinedFindManyRecords 2 |
| 18 | `orderBy` on a text field (collation) | FindManyCompanies 14, FindManyPeople 4 |
| 6 | a files field that holds a value (signed url) | FindManyAttachments 6 |
| 1 | a to-many relation shown, a parent with two records: `members` of a message list | FindManyMessageLists 1 |
| **99** | | |

Of the 92 to-many refusals of before: 20 are equal now; 42 stay refused for the one reason a to-many can still be refused for (several records shown, no order: 41 + 1); 31 stay refused, and
now name another cause, the withheld title, which is met before the data is read (their `people` / `noteTargets` / ... may or may not hold several records: not known until that is fixed in the importer);
and the 5 `FindManyAgentChatThreads` are 2a. Nothing in the corpus is now refused for "a to-many relation" as such.

What else is refused by name, not in the corpus (the probe shows it): a to-many below a to-many (the reference errors, rule 4); an aggregate field in a relation (`minCreatedAt`: the reference reads it per parent over
every record); an alias or a directive on a relation; `edges` without `node`; a relation with no selection; a soft-deleted related record where it matters (below);
a relation to an object that is not in the mark; a field or join column withheld from the importing key.

*A soft-deleted related record* (only the two `eckProbe`s have one, so this is not seen live): a count is answered whenever the number of live records is at least 60 or there is none deleted
(the count stops at 60 either way); a record that is shown, or a count that a deleted record could change, is refused by name. How the reference treats a soft-deleted child was not shown.

## 4. The probe and the scan

**The probe** (`probe-native.mjs --relations`, generated from the definitions and a sample of 60 records of each object read from the reference): for company, person, opportunity, note,
workspace member, task (and eckProbe, see 2b): the counts of every relation at once and one by one; each relation's records for parents with none, one, a mix, several (refused) and a find-one; the
relation's arguments at their limits (16 forms: `first: 0/1/61/1000/-1/null`, `offset`, `last`, `after`, `before`, `filter` with a deleted filter, `orderBy` two forms, an unknown name, all together);
the to-one relations of the nodes; a to-many below a to-one with and without `deletedAt`; an alias, an aggregate field, an unknown field, `edges` without `node`, a to-many in a to-many; and ten hand-written
cases (a deleted to-one target and its join column, three forms; morph members as to-one relations; the morph to-many counts, also for the company with 113 probes; depth 3, 4, 5 as a find-many and a find-one; a
to-many through a to-one in a to-many; the record page's note with and without `deletedAt`).

| group | equal | refused (by name) | different |
|---|--:|--:|--:|
| company (14 to-many relations) | 290 | 67 | 0 |
| person (13) | 257 | 55 | 0 |
| opportunity (7) | 134 | 28 | 0 |
| note (3) | 46 | 11 | 0 |
| workspaceMember (12) | 218 | 70 | 0 |
| task (3) | 71 | 13 | 0 |
| hand-written, 14 cases | 10 | 3 | 1 (2b: the `eckProbes` listing) |
| **without eckProbe** | **1,026** | **247** | **1** (2b) |
| eckProbe (5 relations), run while the reference gained probes | 48 | 18 | 12 (2b: all `totalCount` of the `eckProbes` root, 325 against 370; one list order) |

(The refusals: 60 a parent with several records shown, 52 each an alias, an aggregate field and `edges` without `node` (one per relation), 17 a to-many in a to-many, the rest relations of the workspace
member to the objects that are not in the mark - `agentMessage`, `agentMessageReaction` - 8 forms each.) Not one answer differed from the reference's other than through 2b. The first
run of the probe had stopped halfway on a closed connection (`ask` now asks again); the run above is the full one, once.

**The scan** (`scan-native.mjs --only-relations`, the whole data: soft-deleted records too; the reference is asked with the key at most once in 1.1 s):

| what is compared | scans | records | pages |
|---|--:|--:|--:|
| every to-one relation and its join column, `rel { id }` | 30 objects | 35,978 | 197 |
| `totalCount` of every to-many relation (at most 60: exact for any number) | 23 objects | 8,890 | 103 |
| the records of each to-many relation (nodes with `deletedAt` and their to-one relations, `pageInfo`, cursors left out), for the parents with at most one | 98 (object, relation) pairs | 42,598 | 488 |
| **together** | **151 scans** | | **788 pages compared, each with the reference** |

`different 0` over 38 objects (`eckProbe` is left out: 2b). The first run found one difference, `timelineActivity` (the reference had gained records); read again with `--created-before` the 16,703
timeline activities are equal, as is everything else. Along the way the scan is what showed that the 125 resolved join columns (rule 10) are right for every relation: a wrong one
would have given a different count somewhere.

## 5. Cost of a record page

Measured with `bench-native.mjs --relations` (median of 9 runs, milliseconds, minimum and maximum in brackets; the reference asked with the key through the tunnel, the gateway a debug build on this machine with
other builds running, the store opened from a copy on disk): the corpus's `FindOneOpportunity` with every to-many relation of the record (7, less `calendarEventTargets`, which the withheld title
refuses; 6 selected, one with a record: `timelineActivities`) for an opportunity whose relations hold at most one record each:

```
request                                                               reference           native
FindOneOpportunity record page (records of every relation)          91 [65-127]   849 [745-1086]
the same page, every relation counted only                          84 [73-105]   976 [912-1294]
```

Store statements of that page: **two reads, ten statements**: one read for the record (1 statement); one read for what it needs, holding one statement per to-one relation (3: `company`, `pointOfContact`,
`owner`) and one per to-many relation (6) - never one per parent; and one more read per to-many relation whose records have relations of their own (here none do: the nodes select `id` and
`linkedRecordCachedName`). A `FindOneCompany` of the corpus is, by the same rule, one read for the record, one for 1 + 13 statements (14 to-many less `calendarEventTargets`, and `accountOwner`), and one read
per to-many relation with records and to-one relations in its nodes (the morph members of `noteTargets`: one statement per target object, the ids of all nodes together). Every statement has a `LIMIT`; the table
and every value are bindings; the only text written into a statement is the join column or a to-one's key, each a key of the object's stored layout.

The time is the debug build's scans, not an index: every relation statement scans its table (`timelineActivity` has 16,703 rows) with no index on the join column (indexes are out of scope here;
ARCHITECTURE section 8 puts the first at about 5,000 records), and a debug build is slow in the shaping. About 0.1 s a statement against 5-10 ms in the reference's Postgres, through the tunnel. These
are not release figures.

**Tests.** `crm-core` 162 (pure: `relation` 6 - join column of a plain, of a morph head with its member, refusals, counts capped at 60, soft-deleted, one record per parent -; `select` the plans (arguments ignored, to-many below a to-many
through any chain, `deletedAt` and the copy, withheld) and shaping (empty connection, one record, several refused, the copy, a deleted to-one and its column, the depth error); `order` the relation term, its SQL, refusals), `crm-exec` 33 (executed on a small store:
one statement per relation not per parent, the cap at 60, empty and one-record connections, several refused, arguments ignored, a soft-deleted child refused, below a to-one with and without `deletedAt`,
withheld keys and unserved targets, the order through a relation with a deleted and a missing target, text refused), `crm-difftest` 23 + 4 (`**`).

## 6. What the documents got wrong, or did not say

- The brief's "its own arguments first / filter / orderBy, its default order and default limit, how many nesting levels are allowed" describes v2.60 upstream; the reference (v2.59.3) ignores the
  arguments and has no order (rule 1, 3). The source in the repository is newer than the reference: for reading the reference, the commit before #30347 is the reference's.
- `first-native-reads.md` section 2 says "A to-one relation's target is loaded `withDeleted` in upstream's code": true, and then the reference answers it `null` with its join column `null` (rule 6);
  the executor answered the deleted record.
- `first-native-reads.md` and `native-reads-all-objects.md` say the record page's to-many relations are refused because "the reference gives its rows in no stated order": true of the order,
  but the count, the empty and single-record cases, and most of the record page's own selection are exact (rules 2, 3, 5); and what stops the record pages now is not the order but
  `calendarEvent.title` (section 3).
- `native-reads-all-objects.md` called all 92 refusals "a to-many or morph relation in the selection". Behind them were three different things (section 3).
