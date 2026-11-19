# What the import showed (WP-041)

`crm-import` run against the reference stack (stock Twenty v2.59.3, seeded demo
workspace `20202020-1c25-4d02-bf25-6aeccf7ea419`, through the tunnel at
`127.0.0.1:3410`, a key allowing 100 requests per 60 s, used at 60), on
2026-11-19. Three runs on one store directory: a first import into an empty
directory, `--verify`, a second import; and a second `--verify` after the one
fix to the importer that the first one called for. The numbers are what the
tool printed.

## 0. Final result (after the three amended rules)

The first round (sections 1 to 5 below) found three disagreements between
`canonicalize` / `present` and the API. WP-031 was amended on 2026-11-19 (see
its Specification, last paragraph), and the three runs were made again into a
fresh directory, `C:\Users\Dmytro\twenty-crm-wt\import-data-2` (the first
store was deleted):

| run | result | exit | requests | seconds |
|---|---|---|---|---|
| import | 39 objects imported, 9 not readable; 40,215 read, **40,215 created, 0 rejected**; 694 pages | 0 | 712 | 716.5 (721 wall) |
| `--verify` | 48 objects, **40,215 records compared, 0 differences, 0 missing, 0 extra, 0 not canonical**; 9 not readable | 0 | 718 | 859.6 (867 wall) |
| second import | **0 created, 40,215 unchanged, 0 replaced, 0 rejected** | 0 | 711 | 705.4 (710 wall) |

Store: `import-data-2\store`, 101,408,808 bytes (96.7 MiB); beside it
`definitions.json` (954,386 bytes) and an empty `rejected.jsonl`.

What each amended rule fixed:

- **RawJson / Files keep `{}` / `[]`** (was: null): the 1,914
  `timelineActivity.properties` values that the API shows as `{}` now
  round-trip.
- **Actor `name` shown `""` when null** (was: unchanged): the 30 values
  (`createdBy.name`, `updatedBy.name` of 15 seeded records) now round-trip.
- **`Numeric` accepts a decimal string and keeps it as that string** (was:
  numbers only): the 6 `agentChatThread` records (`"0"` in four `NUMERIC`
  fields) are no longer rejected; 40,215 read = 40,209 + 6.

The sections below describe the first round as it happened.

## 1. The numbers (first round)

| | |
|---|---|
| objects in the workspace | 48 (all active), 926 fields (none inactive) |
| objects imported | 39 |
| objects not readable | 9 (see section 3) |
| records read / created / rejected | 40,215 / 40,209 / 6 |
| pages, requests | 694 pages, 711 requests (the three definition queries included) |
| first import | 724.5 s of requests (12 min 8 s of wall time), 60 requests a minute is the limit, not the machine |
| `--verify` | 40,209 records compared, 691 s |
| second import | 0 created, **40,209 unchanged**, 0 replaced, the same 6 rejected, 689.6 s |
| store on disk | 97 MiB (`store/`, 101,468,371 bytes); `definitions.json` 954 KB |

The first round's store was `C:\Users\Dmytro\twenty-crm-wt\import-data\store`
(deleted after the final runs; the final one is `import-data-2`). Both kept
`definitions.json` and `rejected.jsonl` beside the store, outside the
repository.
The server's `totalCount` agreed with the number of records read for every
object.

Records per object (readable ones with records; the objects with none:
`agentChatThreadTargets`, `messageChannelMessageAssociationMessageFolders`,
`workflowVersions`, `eckProbeReqs`, `blocklists`, `callRecordings`,
`agentChatThreadParticipants`):

| object | read | created | rejected | pages | seconds |
|---|---|---|---|---|---|
| timelineActivities | 16703 | 16703 | 0 | 279 | 296.8 |
| messageThreadTargets | 3647 | 3647 | 0 | 61 | 60.7 |
| calendarEventParticipants | 2059 | 2059 | 0 | 35 | 23.5 |
| messageParticipants | 1831 | 1831 | 0 | 31 | 22.0 |
| noteTargets / taskTargets / tasks / notes | 1800 each | 1800 each | 0 | 30 each | 47.5 / 21.0 / 39.2 / 21.8 |
| calendarEventTargets | 1776 | 1776 | 0 | 30 | 20.6 |
| people | 1200 | 1200 | 0 | 20 | 15.4 |
| workspaceMembers | 1005 | 1005 | 0 | 17 | 11.6 |
| calendarChannelEventAssociations / calendarEvents | 800 each | 800 each | 0 | 14 each | 28.3 / 29.2 |
| messageChannelMessageAssociations / messages | 600 each | 600 each | 0 | 10 each | 6.8 / 7.2 |
| companies | 599 | 599 | 0 | 10 | 7.4 |
| attachments | 400 | 400 | 0 | 7 | 26.7 |
| eckProbes (2 of them soft-deleted) | 327 | 327 | 0 | 6 | 4.7 |
| messageThreads | 300 | 300 | 0 | 5 | 3.3 |
| messageListMembers | 182 | 182 | 0 | 4 | 2.5 |
| opportunities | 150 | 150 | 0 | 3 | 2.3 |
| agentChatThreads | 6 | **0** | **6** | 1 | 0.1 |
| devices | 6 | 6 | 0 | 1 | 0.9 |
| employmentHistories | 5 | 5 | 0 | 1 | 0.8 |
| rockets, dashboards, surveyResults, petCareAgreements | 3 each | 3 each | 0 | 1 each | |
| messageCampaigns, workflowRuns, messageLists | 2 each | 2 each | 0 | 1 each | |
| pets | 1 | 1 | 0 | 1 | 0.2 |

The workspace holds 327 `eckProbe` records and none of `eckProbeReq`, not the
"about a thousand" the brief expected; the import took what the API shows.

## 2. Rejected records (first round; fixed by the Numeric amendment)

Six, all one cause, all in `agentChatThread`
(`20202020-0000-4000-8000-000000000011`, `...13`, `...14`, `...1f`, `...20`,
`...23`), in `rejected.jsonl`:

    "totalCacheReadTokens" is not a number

`agentChatThread` has four `NUMERIC` fields (`totalCacheReadTokens`,
`totalOutputCredits`, `totalCacheCreationTokens`, `totalInputCredits`, default
`'0'`). The record API shows a `NUMERIC` value as a **string**
(`"totalCacheReadTokens":"0"`; GraphQL's `BigFloat`), where
`canonicalize` accepts only a JSON number for `Numeric` (WP-031 rule 4). Not
repaired. The same applies to the other `NUMERIC` fields of `agentTurn`
(not readable here). `NUMERIC` cannot be created on a custom object (WP-008),
so the probe never met it.

## 3. What the API did that the package did not foresee

1. **The object's own field list leaves out morph-relation tails.** An object's
   `fields` and `fieldsList` in the metadata API lack the morph field that
   carries the join column (`fMorphRelationCompany`, 43 fields for `eckProbe`
   by the top-level query, 42 by the object's list). The importer lists fields
   through the top-level `fields` query, paged by cursor (200 per page), and
   attaches them by `objectMetadataId`. 91 of the 926 fields are morph relations;
   every `target<Object>Id` key of `noteTarget`, `taskTarget`, `attachment`,
   `timelineActivity` and the rest compared equal.
2. **Morph head and tail** are told apart by the API's own `morphId`: the head's
   `morphId` equals its `universalIdentifier`. The model's `is_morph_head`
   rule held on all 91.
3. **GraphQL answers a file's signed `url` although it is not selected.** The
   selection for `FILES` is `{ fileId label extension }`; the answer carries
   `url` all the same. The importer drops it (as step 4 says); the first
   `--verify` did not apply the same exclusion to the API's side and reported
   408 differences for it (`attachment.file` 400, `eckProbe.fFiles` 8). Fixed in
   `verify`; nothing to do with `canonicalize`.
4. **Aliases are refused**: `Duplicate root resolver: "eckProbes"`. One root
   field per request.
5. **The record API reaches nine objects only through a permission refusal**:
   `Entity performing the request does not have permission: records of
   "<object>" are not readable through the API` (GraphQL error, HTTP 200).
   Listed as "not readable": `agentMessageReaction`, `shortLink`,
   `campaignDelivery`, `accessGroup`, `recordShare`, `agentMessage`,
   `agentMessagePart`, `agentTurn`, `messageSuppression`. The metadata API lists
   them as active objects.
6. **Soft-deleted records** come back when the filter names `deletedAt` in any
   form; `{or: [{deletedAt: {is: NULL}}, {deletedAt: {is: NOT_NULL}}]}` gives
   every record (`eckProbes`: 327 = 325 + 2). `totalCount` of that query counts
   them.
7. **Page size**: 60 is accepted; 200 is accepted; `first: 201` is not refused
   but answered with 200 records. The importer's default is 60.
8. `currentWorkspace { id }` on `/metadata` is readable with the API key (the
   workspace id has no other source). `findManyApplications` too (it tells
   the standard application from the others).
9. No run failed on a dropped connection (the tool does not log its retries, so
   whether the tunnel dropped one is not recorded); the retry path (connection
   errors, 502 to 504, "Rate limit exceeded") is covered by a test against a
   local server.
10. A cursor of the record API is the base64 of `{"id": ...}` for the order
    used (`orderBy: [{id: AscNullsFirst}]`); the importer treats it as opaque.

Not formed into a rule: the rich text part `blocknote` is not offered by
GraphQL, so it is stored `null` for every record (REST shows it). Listed by the
importer as a field it cannot show.

## 4. The verify result of the first round, and what it said about `canonicalize` / `present`

40,209 records compared, nothing missing, nothing extra. Every value of every
record is equal after `present(stored)` except two causes (second run, with the
file `url` exclusion fixed): **1,944 values** (1,914 + 30).

### 4.1 `timelineActivity.properties`: 1,914 records

- object `timelineActivity`, key `properties` (type `RAW_JSON`), first example
  id `00283b12-1757-4216-a75e-29207deb6e46`;
- API value `{}`; stored `null`; `present` shows `null`.
- Rule contradicted: WP-031 rule 3, "`{}` and `[]` -> `null` for `RawJson`",
  together with the `present` table's "`RawJson` ... unchanged, `null` stays
  `null`". The rule loses the difference between an empty object in the column
  and no value, and `present` cannot bring it back. The seed wrote `{}` into
  `properties` directly (WP-008 saw `{}` -> `null` only for what a client
  sends, 08 section 3); the API shows what the column holds, `{}`.
  `canonicalize` is right for client input and wrong for what a copy of
  existing rows holds. Not changed.

### 4.2 Actor `name`: 30 values (15 records)

- objects `employmentHistory` (5 records), `pet` (1), `petCareAgreement` (3),
  `rocket` (3), `surveyResult` (3); keys `createdBy.name` and `updatedBy.name`
  of each; e.g. `rocket` `20202020-1f3b-4e2a-9c1b-8d9e0f1a2b3c`;
- API value `""`; stored `null`; `present` shows `null`.
- Rules contradicted: `canonicalize` makes `""` null for "every text part of a
  composite" (rule 3), and `present` shows an actor's every part "unchanged"
  (the `Actor` row), so a text part of an actor that the API shows `""` cannot
  be reproduced. Either the `name` part of an actor belongs with the other
  text parts in `composite_part_show` (null shown `""`), or an actor's `name`
  is not subject to "empty is null". Which one is for the supervisor: what the
  column holds (`NULL` or `''`) is not visible through the API. Not changed.

### 4.3 Not a difference, but the same family

The six `NUMERIC` records of section 2 do not reach the comparison; they are
counted by `--verify` as "records the API shows that do not canonicalize".

## 5. What `--verify` compares, so the next reader can trust "no difference"

For every object the key can read: the API is read again (same query as the
import), each record is looked up in the store by id, and over the keys and
parts that were selected `present(stored)` is compared with the API's value
(JSON equality; a key missing on one side is reported as `<absent>`). A record
present on one side only is reported (`<record>`). A part GraphQL does not offer
(`fRichText.blocknote`) is not compared. A record that does not canonicalize is
counted, not compared.

Reading it back through the store gave identical numbers (integers stayed
integers: the second import found 40,209 documents equal to what the API gave,
JSON-number equality included).
