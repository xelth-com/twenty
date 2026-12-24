# Native reads for every imported object, and the import mark (WP-050, WP-051)

Everything below was run on 2026-11-19 against the reference (stock Twenty v2.59.3, seeded demo workspace) and a copy of
its verified import (`native-store-051`, copied from `import-data-2`: 40,215 records in 39 objects), with debug builds on
the development machine. The gateway was run on port 3420 (the demonstration instance on 3410 was not touched); the replay
tools send the reference's own `Host`, whatever the gateway's port (`--port`).

How to repeat it (the store is copied first; a verified import is never opened):

```
crm-import --mark-only --from <reference url> --to <store dir> --objects <the imported objects>   # a store imported before marks
node eck/corpus/tools/native-replay.mjs --native-store <copy of the store dir> --port 3420        # the oracle: ALL record reads
node eck/corpus/tools/scan-native.mjs   --key-file <api key file> --store <copy> --port 3420       # every record of every object
node eck/corpus/tools/probe-native.mjs  --key-file <api key file> --store <copy> --port 3420 --extra opportunity,note,task
```

## 1. WP-050: a store that is not the import of its definitions is refused

**The incident.** The gateway was pointed one directory too high. The embedded engine creates whatever is missing, so it
made an empty store there and answered `{"people":{"edges":[],"totalCount":0}}` natively: a wrong answer, not a refusal.

**The import mark** is one row of its own table in the store, `crm_import_mark:current` (not a record of any object: it takes part in
no event and no query of records). Contents: version, workspace id, the source URL's origin (scheme, host, port; never a
path, a query or a password), the time, and per imported object its id, singular name, record count (soft-deleted ones
included) and `withheld` (section 3, defect 3). Where it lives, and why: `crm-store`'s trait gained **one** method,
`set_import_mark(&ImportMark)` (a default that refuses, so the three other `Store` implementations, in `crm-bench` and
the executor's tests, did not change); it is read back with the existing `Store::read` (`read_import_mark`).
A reserved record through `apply` was rejected: it would write an event to the durable log, which a later sync would take for a
CRM record.

**Who writes it.** `crm-import`, when an import (also of a few `--objects`), a `--verify` or a re-import ends without a reject
(exit 0): for the objects that were copied (a not-readable object is never in it) - by counting the store, not by trusting the run:
rows per object, and a scan of the rows for the placeholder. An import of a few objects merges into a mark of the same workspace
(the others stay), of another workspace replaces it. **`crm-import --mark-only --from <url> --to <store> --objects a,b,c`** computes
the mark of an existing store without a call to the API (a store cannot tell an empty object from one the key could not read -
both have an empty table - so the objects are named; the command refuses to run without `--objects`). It was used on the copy given
for this work:
`39 objects, 40215 records; fields withheld from the key (calendarEvent: description, title)` (24 s). The 40,215 is the
verified import's number.
`--mark-only` makes the checks of an import (`rows-hidden`, `target-not-told`) over the objects it is given, not over an earlier mark: it replaces the mark, so name them all.
On a copy of the v2.74.0 store it marked 48 objects and refused nothing.

**Who checks it.** `StandaloneStore::open_existing` (the gateway's way in; the importer still uses `open`): the directory must
exist, be a directory, hold SurrealKV's `manifest`, and the database must hold our `crm_meta:store` row - all checked
**before** the engine is handed the directory, because the engine offers no "open only if it exists" (it creates the directory and
its files unconditionally; looked at in `surrealdb-kvs-surrealkv` 4.0.0), and a foreign SurrealKV database is refused before a
single definition is written to it. Then the gateway (`Native::open` -> `Native::from_mark`) refuses to start native serving when:
there is no mark; the mark is of another workspace than `definitions.json`; the mark lists an object the definitions do not have;
`ECK_CRM_NATIVE_OBJECTS` names an object that is not in the mark; the mark lists no object. Each error says what is wrong and what
to do. `ECK_CRM_NATIVE_OBJECTS` unset now means **every object in the mark**. An object in the mark with zero records
answers an empty list (true); an object not in the mark is never answered natively (a request names it in a refusal, or is forwarded
with `ECK_CRM_UNSERVED=forward`), and neither is a relation to one (the table would be empty and the relation would answer `null`).

Live, against the copy (gateway on 3421, nothing started natively):

```
store = ...\native-store-051 (one directory too high) -> the store is unavailable: there is no store at ...: the directory holds no SurrealKV database (no `manifest`)
store = an empty directory                            -> the same; the directory is still empty afterwards
store = a directory that does not exist               -> ...: the directory does not exist; it was not created
```

Tests (all executed, on a real store on disk): `crm-store/tests/mark.rs` (8: missing directory, empty directory, the directory above a
store, a file, a foreign SurrealKV database - none gets a file, a table or a row -, a mark written/replaced/read back/survives a
reopen/makes no event, a store with no mark, counting); `crm-gateway/tests/native.rs` start-up (10: non-loopback, no definitions file,
missing directory, empty directory, one directory too high, no mark, another workspace, an object the definitions lack, an object not in
the mark, the happy path with a zero-record object answering `totalCount: 0` and an unmarked object refused by name); `crm-import`
(mark counts / merge / replace / other workspace, verified objects, `--mark-only` arguments, the origin of a URL).

## 2. WP-051: the oracle over all record reads

`native-replay.mjs` now takes **every record read of the corpus** instead of six names: each operation name on `/graphql` that is a
find-many, a find-one, an aggregate or a combined find-many (`FindMany*`, `FindOne*`, `Aggregate*`, `CombinedFindMany*`), read from the corpus
files (`--set six` is WP-036's six). 41 names, 484 requests (the `/metadata` operations that share a prefix, `FindManyApplications` and the like, are left out by
`--only-path /graphql`, a new option of `crm-difftest`). It prints, per operation, the counts, and the refusals' reasons.
Control (gateway as the plain proxy, no `--native-store`): everything forwarded, `different 0`.

### The starting point and the final table

Columns: *equal / refused (`eck_unsupported`) / different*. The first column is the code as it was, default configuration
(`person,company` served); the second the same code with every imported object listed in `ECK_CRM_NATIVE_OBJECTS`; the third the
final code, two consecutive replays, identical.

| operation | requests | start, default configuration (equal / refused / different) | start, every object served (equal / refused / different) | final (equal / refused / different) |
|---|--:|--:|--:|--:|
| AggregateCompanies | 25 | 25 / 0 / 0 | 25 / 0 / 0 | 25 / 0 / 0 |
| AggregateDashboards | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| AggregateDevices | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| AggregateEckProbeReqs | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| AggregateEckProbes | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| AggregateEmploymentHistories | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| AggregateMessageCampaigns | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| AggregateMessageLists | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| AggregateNotes | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| AggregateOpportunities | 12 | 0 / 12 / 0 | 11 / 1 / 0 | 12 / 0 / 0 |
| AggregatePeople | 175 | 175 / 0 / 0 | 175 / 0 / 0 | 175 / 0 / 0 |
| AggregatePetCareAgreements | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| AggregatePets | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| AggregateSurveyResults | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| AggregateTasks | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| AggregateWorkflowRuns | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| CombinedFindManyRecords | 7 | 1 / 6 / 0 | 6 / 0 / 1 | 5 / 2 / 0 |
| FindManyAgentChatThreadTargets | 6 | 0 / 6 / 0 | 0 / 6 / 0 | 0 / 6 / 0 |
| FindManyAgentChatThreads | 5 | 0 / 5 / 0 | 0 / 5 / 0 | 0 / 5 / 0 |
| FindManyAttachments | 6 | 0 / 6 / 0 | 0 / 6 / 0 | 0 / 6 / 0 |
| FindManyCompanies | 49 | 35 / 14 / 0 | 35 / 14 / 0 | 35 / 14 / 0 |
| FindManyDashboards | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| FindManyDevices | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| FindManyEckProbeReqs | 2 | 0 / 2 / 0 | 2 / 0 / 0 | 2 / 0 / 0 |
| FindManyEckProbes | 1 | 0 / 1 / 0 | 0 / 1 / 0 | 1 / 0 / 0 |
| FindManyEmploymentHistories | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| FindManyMessageCampaigns | 1 | 0 / 1 / 0 | 0 / 1 / 0 | 0 / 1 / 0 |
| FindManyMessageLists | 1 | 0 / 1 / 0 | 0 / 1 / 0 | 0 / 1 / 0 |
| FindManyNoteTargets | 6 | 0 / 6 / 0 | 0 / 6 / 0 | 0 / 6 / 0 |
| FindManyNotes | 1 | 0 / 1 / 0 | 0 / 1 / 0 | 0 / 1 / 0 |
| FindManyPeople | 60 | 56 / 4 / 0 | 56 / 4 / 0 | 56 / 4 / 0 |
| FindManyPetCareAgreements | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| FindManyPets | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| FindManySurveyResults | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| FindManyTaskTargets | 6 | 0 / 6 / 0 | 0 / 6 / 0 | 0 / 6 / 0 |
| FindManyTimelineActivities | 6 | 0 / 6 / 0 | 0+6 key-order / 0 / 0 | 6 / 0 / 0 |
| FindManyWorkflowRuns | 1 | 0 / 1 / 0 | 1 / 0 / 0 | 1 / 0 / 0 |
| FindOneCompany | 11 | 3 / 8 / 0 | 3 / 8 / 0 | 3 / 8 / 0 |
| FindOneOpportunity | 9 | 0 / 9 / 0 | 0 / 9 / 0 | 0 / 9 / 0 |
| FindOnePerson | 34 | 20 / 14 / 0 | 20 / 14 / 0 | 20 / 14 / 0 |
| FindOneWorkspaceMember | 41 | 0 / 41 / 0 | 0 / 41 / 0 | 0 / 41 / 0 |
| **all 41 operations** | **484** | **315 / 169 / 0** | **353+6 key-order / 124 / 1** | **360 / 124 / 0** |

Starting point, in words: with the default configuration, 315 of the 484 requests were answered natively (the 354 of WP-036's six
operations: 314, plus one combined find-many that was refused), 169 refused. With every object served: 353 equal, **6 key-order, 1 different**, 124
refused. `key-order` is a difference of the order of keys in a JSON value only (crm-difftest counts it apart from `different`); it is
a defect here all the same (defect 1).

## 3. Defects found and their general fixes

Each is a wrong answer (or a wrong store), not a refusal. None was fixed for one operation or one object.

1. **RAW_JSON keys came out in the wrong order** (6 `FindManyTimelineActivities`, `properties.after`: reference `id, text, subject,
   receivedAt`; ours `id, receivedAt, subject, text`). The reference answers a RAW_JSON column from Postgres' `jsonb`, which keeps
   **shorter keys first, keys of one length bytewise**; our store keeps keys sorted bytewise. Fix: `crm-core::document::present` writes every RAW_JSON value
   with its objects, at every depth, in jsonb order (`jsonb_key_order`).
2. **The importing key and the frontend's user do not see the same data** (`CombinedFindManyRecords`, a calendar event's `title`: reference
   `"Code Review Session"`, ours `"FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED"`). Twenty replaces some fields of some records with
   that placeholder per viewer (upstream: `calendarEvent.title/description`, `message.text/subject`, `attachment.name/fullPath`, by
   channel visibility). The API key saw it for 800 calendar events, the demo user did not; `crm-import --verify`, which uses the same key,
   called the store verified. The store holds the placeholder as if it were the value. Fix: the mark lists, per object, the
   stored keys in which a record holds the placeholder (`withheld`: here `calendarEvent.title` and `.description`); the executor refuses a selection,
   filter, ordering or aggregate that uses such a key, by name. Every other field of the object is served.
3. **A float was stored a unit in the last place away** (found by the whole-data scan, not by the corpus: `surveyResult.average-
   EstimatedNumberOfAtomsInTheUniverse`, API `5.179064527909248e+73`, store `5.1790645279092476e+73`). `serde_json` without
   `float_roundtrip` does not read a decimal to the nearest double; the importer read the API's answer that way, and `--verify`
   read both sides that way and agreed. Fix: `float_roundtrip` in the workspace's `serde_json` (importer, gateway, tester alike); the
   one record (of 40,215) was re-imported into the copy (`1 replaced`, the mark kept its 39 objects).
4. **A malformed UUID in a filter was refused where the reference answers with an error** (`AggregateOpportunities`: `ownerId in ["NEW",
   "SCREENING", ...]`, a frontend quirk). And, worse, the UUID check was too wide: the reference's `isValidUuid` wants version 1-5 and
   variant 8, 9, a or b, so `00000000-...` is an error there where we looked it up. Fix: `filter` checks as the reference does, and answers its
   error exactly - `Invalid UUID value 'NEW' for field "ownerId"`, `INVALID_ARGS_FILTER`, `BAD_USER_INPUT`, the root `null` - but only
   once the rest of the request has been found servable, and only for a value whose `util.inspect` form is certain (plain printable ASCII); other values stay refused.
5. **An actor's `context.__typename`** was refused (`FindManyEckProbes`). Asked of the reference: `ActorContext`; the list items of
   `Links.secondaryLinks` and `Phones.additionalPhones` are `SecondaryLink` and `AdditionalPhone` by introspection (a declared object type decides `__typename`). Served.
6. **A relation to an object that is not served** answered `null` from an empty table. Now refused by name (also covers the nine objects the key could not read).

Refusals turned into exact answers beyond the defects: `__typename` below `context` / `secondaryLinks` / `additionalPhones` (5), the invalid-UUID error (4),
**filters on a select or rating field** (`eq`, `neq`, `in`, `is`, and `not` of them): the value must be one of the field's options, because the reference
answers a database error naming the workspace's Postgres schema for any other (`invalid input value for enum workspace_...opportunity_stage_enum: "NOPE"`), which is
refused; `gt`, `lt`, `like` and the ordering of a select stay refused (an enum is ordered by its declaration), and **names the reference's schema does not have**
(see below).

## 4. What is still refused, by reason (the 124 refused requests of the corpus)

| requests | reason | operations |
|--:|---|---|
| 92 | a to-many or morph relation in the selection (the reference gives its rows in no stated order): `accountOwnerForCompanies` (41), `agentChatThreadTargets` (31), `noteTargets` (7), `taskTargets` (6), `participants` (5), `campaigns` (1), `recipients` (1) | FindOneWorkspaceMember 41, FindOnePerson 14, FindOneOpportunity 9, FindOneCompany 8, FindManyNotes 1, FindManyNoteTargets 6, FindManyTaskTargets 6, FindManyAgentChatThreads 5, FindManyMessageLists 1, FindManyMessageCampaigns 1 |
| 18 | `orderBy` on a text field (collation): `name` 12, `domainName.primaryLinkUrl` 2, `name.firstName` 2, `linkedinLink.primaryLinkUrl` 2 | FindManyCompanies 14, FindManyPeople 4 |
| 6 | a files field that holds a value: its `url` is signed per call by the reference | FindManyAttachments |
| 6 | `orderBy` a field of a related record (`thread.lastActivityAt`) | FindManyAgentChatThreadTargets |
| 2 | a field withheld from the importing key (`calendarEvent.title`) | CombinedFindManyRecords |
| **124** | | |

Of the 124, 110 (the text orderings and the to-many relations) are WP-036's known refusals; the other 14 are new in kind. Nothing in the corpus is refused for a reason that a modest change would remove: an ordering by a related record's field needs a join in the store's query (the object has no record at all here, but the refusal is general), the signed `url` needs the reference's secret, the placeholder fields need the importer to be run with a key that sees them.

The known refusals of WP-036 - text ordering by collation, to-many relations in a selection, cursors - stay refused; they are other packages.
Also refused, by name, and not in the corpus (the probe shows them): `gt` / `gte` / `lt` / `lte` on text, filters on a date, a multi-select or rich text,
`startsWith`, a pattern with `_`, `\` or an inner `%`, `sum` / `avg` / `min` / `max` of numbers, a date-time operand with microseconds or an offset, ordering by
a select or by rich text, `first: 0`, negative `first` / `offset`, aliases and fragments below the root.
The nine objects the key could not read at import (`agentMessageReaction`, `shortLink`, `campaignDelivery`, `accessGroup`, `recordShare`, `agentMessage`,
`agentMessagePart`, `agentTurn`, `messageSuppression`) are not in the mark: a request for one is refused (`records of `x` are not served natively`) or, with `ECK_CRM_UNSERVED=forward`, forwarded.

## 5. The whole data, and the crafted questions

**Every record of every imported object** (`scan-native.mjs`: all stored fields and parts, soft-deleted records too, 200 a page ordered by id, reference and gateway compared):


```
scan: 48 objects; equal 39 (40,215 records), refused 9 (the objects not in the mark), different 0
```

Two runs: the first, before defect 3 was fixed, was `different 1` (`surveyResult`, one record of three); the second, on the final code after
the re-import of that object, is above. Fields left out of the selection because the gateway refuses them by name: `calendarEvent.title` and `.description` (withheld), `attachment.file` and
`eckProbe.fFiles` (files with a value). Every other stored field of every record of the 39 objects - 40,215 records, soft-deleted ones included - was compared, and is equal.

**The probe** (`probe-native.mjs`, the 527 questions of WP-036 on people and companies, plus questions generated for three more objects from
their field kinds and sample values read from the reference: opportunity, note and task - null handling, every operator, `not` / `and` / `or`, four placements of every
ordering, the aggregate family over three filters, whole-record selections, paging, find-one in four forms):


| group | equal | refused (by name) | different |
|---|--:|--:|--:|
| people and companies: filters | 182 | 32 | 0 |
| people and companies: orders | 33 | 10 | 0 |
| people and companies: paging | 15 | 3 | 0 |
| people and companies: selection and shape | 23 | 9 | 0 |
| people and companies: aggregates | 207 | 13 | 0 |
| opportunity (generated) | 483 | 57 | 0 |
| note (generated) | 266 | 63 | 0 |
| task (generated) | 358 | 73 | 0 |
| **all 1,827 questions** | **1,567** | **260** | **0** |

(WP-036's 527 questions are the first five rows: 460 equal, 67 refused, 0 different; they were 435 / 92 / 0 in WP-036.) The same probe run on the build before the select filters and
the `null` for names the schema lacks: 1,354 equal, 473 refused, 0 different. The refusals of the three new objects, by reason: a filter or ordering on a select that is not `eq` / `neq` / `in` / `is`
(or on `createdBy.source`, whose options are not in the metadata) 68; rich text (`bodyV2.markdown`) filter or order 46; text ordering (collation) 35; `countUniqueValues` of a
composite of several columns 18; `in` on a date-time 16; `gt`/`lt` on text 7; the rest single forms (a multi-select `containsAny`, `like` on a select). Not one answer differed from the reference's.

## 6. What the reference does that no document said

- **JSON order of a RAW_JSON column** is jsonb's: length, then bytes (defect 1).
- **Per-viewer placeholder fields** (defect 2); a key and a session differ. The importer's `--verify` cannot see it.
- **`isValidUuid` is stricter than a UUID** and its error text is `Invalid UUID value ${util.inspect(value)} for field "${name}"` with the user message `Invalid value for UUID: "${inspect}"`;
  an empty string is an error too; in an `in` list the first bad value is named.
- **An enum filter with a value that is no option is a database error** whose text names the workspace's schema; `neq`, `in`, `not` and `is NULL` on a select behave as on every other kind (about 20 generated cases on the two select fields, `opportunity.stage` and `task.status`, all equal).
- **Any connection field the reference's schema does not have is answered `null`, with no error and no validation**: `people { fooBar }`, `opportunities { minTitle }`,
  `people { countEmptyCompany }`, `tasks { countEmptyAssigneeId }` (a relation's join column is not aggregated), `minPosition`, `countTrueName`. The names it does have are
  `getAvailableAggregationsFromObjectFields`'s: five counts for every field that is not a RELATION, `min` / `max` for date and date-time, `countTrue` / `countFalse` for a boolean,
  `min` / `max` / `avg` / `sum` for a number, `min` / `max` / `avg` for a rating, and `...AmountMicros` ones for a currency. We answer `null` for what is not in that list, serve what we can of the
  rest and refuse the remainder by name. (`minEmployees`, `sumEmployees` of companies, which are in the list, answered `null` too in this reference with the API key: not understood, so they stay refused.)
- **A `FILES` value's `url` is answered although the selection does not ask for it**, signed per call; the object holding it is refused (attachments, 6 requests, and `eckProbe.fFiles`): the scan leaves the field out.
- **The combined find-many** (`CombinedFindManyRecords`, several root fields of different objects) is served by the same executor as one root: 5 of its 7 corpus requests equal, 2 refused (defect 2's field).
- **A float is the nearest double** only if the reader says so (defect 3).
- **The record page's find-one of every object selects the object's to-many relations** (`FindOneOpportunity` 9, `FindOneWorkspaceMember` 41: all refused): serving the record pages is the to-many package.

## 7. Where the documents I read were wrong or silent

- WP-036 says `ECK_CRM_NATIVE_OBJECTS` defaults to `person,company`; it now defaults to every object in the mark, and a store with no mark is refused.
- `import-observed.md` calls the import "verified record by record, 0 differences". True of what the key sees; it missed one float (defect 3) and, by nature, the placeholder fields (defect 2).
- `first-native-reads.md` says a `__typename` below `context` cannot be answered; it can (defect 5). It also lists "other aggregates" as refused: names the reference's schema lacks are answered `null`.
- `replay.mjs` and `probe-native.mjs` assumed port 3410 (both take `--port` now); `replay.mjs` had its `--text-order` line twice.
- The brief expected a refused answer for objects the key could not read to be "refused or forwarded": it is, and the scan shows the refusal text for all nine.
- The corpus README and `first-corpus-observed.md` classify `CombinedFindManyRecords` as "combined find-many"; it is served by the executor like any several-root request (5 of 7 equal).
