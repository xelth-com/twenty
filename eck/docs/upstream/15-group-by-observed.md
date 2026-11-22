# What the reference answers to a group-by record query, observed (WP-070a)

Facts about the reference (Twenty v2.59.3 at `127.0.0.1:3411`, told its address is `http://localhost:3410`), read from runs of
`eck/corpus/tools/groupby-observe.mjs` (library `groupby-lib.mjs`, cases `groupby-cases.mjs`), plus, where it says **"from source, not run"**, the
upstream source of the next minor version (`C:\Users\Dmytro\twenty-crm`, read-only; a recording always wins over it, and where they disagree the
text says so). **Observation only:** every document the tool sends is a query (the tool refuses anything else), every REST call is a GET; the
only mutations of the whole work are the sign-in and sign-out of a caller. The reference's permission code is Enterprise-licensed and was never
opened, read, searched or quoted (every upstream path was matched against `eck/docs/enterprise-files.txt` before a search, and every file that was
opened was checked for an `@license Enterprise` header: none had one). WP-070 specifies group-by from this document; nothing here is a design.

Taken on 2026-11-22. **790 recordings** under `eck/contract/v2.59.3/group-by/<part>/<case>.json` (the caller named in the file, the request, the HTTP
status, the whole body, no credential), plus three derived files (`schema/fields.json`, `index.json`, `twin-cases.json`). About 1,090 requests in all
(1,056 by the tool, the rest exploration reads: metadata and a read-out of five objects used as ground truth), paced at 55 a minute, **0 failed
sign-ins**, every session signed out by its cookie, no write, no retry. Data the answers depend on: the seeded workspace "Apple" as the earlier
packages left it (150 opportunities, 1,800 tasks, 599 companies, 1,200 people, 325 live and 2 soft-deleted `eckProbe` rows, 1 pet): every count below
is a count of **that** data on 2026-11-22.

| part (directory) | recordings | what it asks |
|---|---|---|
| `schema` | (derived file) | the `<plural>GroupBy` field of all 48 objects, from the schema recording |
| `frontend` | 24 | the 12 distinct group-by operations of the corpus, replayed as Admin and as the demo user |
| `dims` | 158 | the dimension value of every field the grouping input of six objects offers |
| `dates` | 84 | every granularity, time zones, week starts, on DATE_TIME and DATE |
| `relations` | 28 | grouping through relations, `ownerId` as the frontend sends it |
| `two` | 20 | two and three dimensions, empty and NULL, options with no record |
| `order` | 49 | order of groups: none, on a dimension, on an aggregate, both; ties; NULLs; text collation |
| `records` | 33 | the records in a group: counts, offsets, cursors, `pageInfo`, selections, `viewId` |
| `limits` | 27 | `limit`, `offsetForRecords`, the cut at 50 groups |
| `filter` | 28 | filters on the grouped field, on others, empty, soft-deleted, the stage-for-owner compat case |
| `aggs` | 82 | every aggregate of six objects; one request per field of `eckProbe` and `pet` |
| `validate` | 61 | refusals, word for word |
| `relate` | 10 | the same selection in the list and in a group |
| `who` | 170 | 34 cases x 5 callers (Admin, Member, Guest, demo user, import key) |
| `rest` | 16 | `GET /rest/<plural>/groupBy` |

Callers, as in `13-permissions-observed.md` section 0: `admin` jane.austen (Admin), `member` jony.ive, `guest` phil.schiler, `demo` tim@apple.dev
(Object-restricted: `pet` read-only, `rocket` nothing, `company.linkedinLink` cannot be read), `key` the import API key (Admin). Everything that is
not in `who` and `frontend` was asked as Admin.

**Read this first: the reference does not validate a group-by document against its schema** (surprise 1). A selected field the answer type does
not have is answered `null`, a document with no sub-selection is answered `[{},{},...]`, an input key the schema does not declare is accepted if the
server's own code knows it (`ownerId`). Only a parse error and an unknown root field are refused by the GraphQL layer (`GRAPHQL_PARSE_FAILED`,
`GRAPHQL_VALIDATION_FAILED`, with `locations`); everything else is the server's own checks, below, and **those errors carry no `path` and no
`locations`**.

---

## 1. Gestures to requests (question 1)

Evidence: the corpus (`eck/corpus/v2.59.3/05-kanban-and-groups.jsonl`, `01-navigation.jsonl`) and its replays (`frontend/`, 24 recordings, **all 24
answered byte for byte as the corpus recorded them**, for Admin and for the demo user: `corpusComparison.equal` in every file), and the frontend
source of 2.59.3 (**from source, not run**, paths relative to `packages/twenty-front/src/modules/`). The frontend was not driven in a browser by this
package (the demonstration gateway on port 3410 is another session's); a gesture with no recording in the corpus is from source.

### 1.1 The three documents (as sent; the selection set of the records is the board's field list)

| operation | document (arguments) | variables as sent | built by |
|---|---|---|---|
| `<Plural>GroupByRecords` | `query OpportunitiesGroupByRecords($groupBy: [OpportunityGroupByInput!]!, $filter: OpportunityFilterInput, $orderByForRecords: [OpportunityOrderByInput!], $limit: Int, $offsetForRecords: Int) { opportunitiesGroupBy(groupBy: $groupBy filter: $filter orderByForRecords: $orderByForRecords limit: $limit offsetForRecords: $offsetForRecords) { groupByDimensionValues edges { node {<fields>} __typename } pageInfo { endCursor hasNextPage __typename } __typename } }` | `groupBy` (an OBJECT, `{"stage":true}`, which GraphQL coerces to a one-element list), `filter`, `orderByForRecords` (`[{"position":"AscNullsFirst"}]`), `limit`, `offsetForRecords` (absent on the first request) | `object-record/record-aggregate/utils/generateGroupsRecordsGroupByQuery.ts`, `record-index/hooks/useRecordIndexGroupsRecordsLazyGroupBy.ts` |
| `<Plural>GroupByAggregates` | `query OpportunitiesGroupByAggregates($groupBy, $filter, $orderBy: [OpportunityOrderByWithGroupByInput!], $viewId: UUID, $limit: Int) { opportunitiesGroupBy(groupBy filter orderBy viewId limit) { groupByDimensionValues sumAmountAmountMicros __typename } }` (ONE aggregate field is selected; `totalCount` when the operation is COUNT) | `groupBy`, `filter`, `limit`; `orderBy` and `viewId` are declared and never given | `record-aggregate/utils/generateGroupByAggregateQuery.ts`, `record-index/hooks/useRecordIndexGroupsAggregatesGroupBy.ts` |
| `GroupBy<Plural>` (calendar only) | `query GroupByTasks($groupBy: [TaskGroupByInput!]!, $filter, $orderBy, $orderByForRecords, $viewId) { tasksGroupBy(...) { edges { node {<fields>} cursor } pageInfo { hasNextPage hasPreviousPage startCursor endCursor } totalCount groupByDimensionValues } }` | `groupBy` (a list: one date field, `{"granularity":"DAY","timeZone":<the user's>}`), `filter` (the visible date range as `gte` / `lt`), `orderByForRecords` `[{"position":"AscNullsFirst"}]`; **no `limit`, no offset** | `object-record/utils/generateGroupByRecordsQuery.ts`, `record-calendar/hooks/useRecordCalendarGroupByRecords.ts` (`fetchPolicy: cache-and-network`) |

Not in the corpus: the calendar document (from source only). The operation name of the first two is built from the plural: `OpportunitiesGroupByRecords`,
`TasksGroupByRecords`. The reference does not look at the operation name (`rel.var.opp.unknownkey` runs a document named `X`).

### 1.2 What a gesture sends

| gesture | requests | evidence |
|---|---|---|
| **open a board** (Opportunities "By Stage", Tasks "By Status") | `Aggregate<Plural>` (count of the view's filter), then **one** `<P>GroupByRecords` for all visible columns together (`limit` = number of visible columns: 5 for stages, 3 for task statuses; `filter` = the stage filter `{"stage":{"in":[...5 values]}}`; no `offsetForRecords`), and **one** `<P>GroupByAggregates` (the figure on top of the columns) in the same second; no other record query. The records of all columns come back in the one answer: 10 per column. | corpus `05` seq 45-49, `01` ; replays `frontend/fe.01`, `fe.02` |
| **scroll a column to its next window** | `<P>GroupByRecords` again with `offsetForRecords` = previous + 10 (`RECORD_BOARD_QUERY_PAGE_SIZE = 10`, `record-board/constants/RecordBoardQueryPageSize.ts`) and a `filter` narrowed to the columns that still have more (`{"stage":{"in":["NEW","MEETING","PROPOSAL"]}}`); `limit` stays at the first request's value (5, 3). **One request for all columns that continue, not one per column.** A column that answers fewer than 10 records stops being asked; a column the filter dropped is simply absent. Offsets seen: 10, 20, 30. | corpus `05` seq 52, 54, 55; `frontend/fe.03`, `fe.07`, `fe.08` |
| **open a card** | no group-by request (the board's query identifier is filter + sort + shown fields, `record-board/hooks/useRecordBoardQueryIdentifier.ts`; opening a record changes none of them) | from source |
| **change the board's filter or sort** | the query identifier changes: one new initial `<P>GroupByRecords` (offset absent, new `filter` / `orderByForRecords`) and a new `<P>GroupByAggregates` and `Aggregate<Plural>`; scroll back to the top | from source (`RecordBoardQueryEffect.tsx`) |
| **hide or show a column** | the visible groups change, so the group-options filter and `limit` change: a new initial query with the shown values in `in:[...]` and `limit` = number shown; **collapsing** a column is not part of the identifier: no request | from source |
| **change the group-by field** (Options > Group by) | `UpdateView` (a write), then `<P>GroupByAggregates`, `Aggregate<Plural>`, `<P>GroupByRecords`, `FindOneWorkspaceMember`. For a SELECT field `groupBy:{"stage":true}`; **for a relation field the frontend sends `{"ownerId":true}` and a filter `{"or":[{"ownerId":{"is":"NULL"}}]}` and `limit: 1`: it does not enumerate relation groups, it asks for the "no value" group only** (the answer is `[]` here, because every opportunity has an owner). For the frame between the old filter and the new grouping the corpus holds a request the reference refuses (`AggregateOpportunities` with `ownerId in [NEW, ...]`, section 3.8, rule 32) | corpus `05` seq 56-72 (relation: seq 58-65), `frontend/fe.09`-`fe.12`, `filter/filter.owner.in.stages` |
| **grouped table view** (a TABLE view with a group-by field) | **no `<P>GroupByRecords`**: the table reads its rows with the ordinary list query (`useRecordIndexTableQuery` -> `FindMany<Plural>`, the group field added to the selected fields) and groups them in the browser; the group headers get their counts from `<P>GroupByAggregates`. The corpus's `TasksGroupByRecords` is the **Tasks "By Status" board**, not a table | from source (`record-index/hooks/useRecordIndexTableQuery.ts`, `RecordIndexGroupAggregatesDataLoader.tsx`); corpus `01` |
| **grouped list shown as tabs** (flag `IS_RECORD_GROUP_TABS_ENABLED`, ON on the reference) | `<P>GroupByAggregates` selecting `totalCount` per group (the count on each tab) | from source (`record-group/components/RecordGroupTabsRecordCountsEffect.tsx`) |
| **calendar view** | `GroupBy<Plural>`, one per visible date range (`useQuery`, refetched on navigation), with the date-range filter and a DAY granularity in the user's time zone | from source, not run |
| **a record changes elsewhere** | the cache refetches active `<plural>GroupBy` queries on an SSE event (`cache/components/RecordCacheStaleQueriesSSEEffect.tsx`), and a mutation patches them in the cache without a request (`apollo/optimistic-effect/group-by/utils/triggerUpdateGroupByQueriesOptimisticEffect.ts`) | from source |

Beside the group-by queries the same screen sends `Aggregate<Plural>` (the count in the header), `FindOneWorkspaceMember`, `GetRecordPermissions`,
`FindAllViews` and the event-stream subscription calls (all in the corpus, nothing new for the engine).

### 1.3 Every other caller of the field

Searched in the whole frontend (`twenty-front/src`, `twenty-shared/src`, `twenty-client-sdk`, `twenty-sdk`, outside Enterprise files): the field name is built in
exactly four places: `generateGroupsRecordsGroupByQuery.ts`, `generateGroupByAggregateQuery.ts`, `generateGroupByRecordsQuery.ts` (calendar) and
`page-layout/utils/getGroupByQueryResultGqlFieldName.ts` (a name helper used by the board hooks). So the callers are: the board (records and
aggregates), the grouped table and tabs (aggregates), the calendar (`GroupBy<Plural>`). **The charts of dashboards do not call it**: bar, line and pie
widgets use the `/metadata` queries `barChartData`, `lineChartData`, `pieChartData` (`generated-metadata/graphql.ts`), and a table widget on a dashboard
or a record page is a record index (same hooks as above). The REST surface `GET /rest/<plural>/groupBy` exists on the server (section 2.4) and is not used
by the frontend. The apps SDK (`twenty-client-sdk`) generates the field from the schema and has no call of its own.

---

## 2. The field itself (question 2)

Evidence: `schema/fields.json` (derived from `contract/v2.59.3/schema/graphql.graphql`, no request) and the recordings named in section 3.

### 2.1 Arguments

**48 objects have the field**, named `<plural>GroupBy`, every one with the same seven arguments (`schema/fields.json`: one distinct signature):

| argument | type | what the reference does with it (recordings) |
|---|---|---|
| `groupBy` | `[<Object>GroupByInput!]!` | required; a list of single-key objects (`[{stage:true}]`); an object (not a list) is coerced; `[]`, `[{}]`, `{}` are **accepted** and answer **one group holding every row**, `groupByDimensionValues: []` (`validate.empty.*`: `[{"totalCount":150,"groupByDimensionValues":[]}]`); `null` or missing: `BAD_USER_INPUT`/`INVALID_QUERY_INPUT` `Missing required argument: "groupBy" must be an array.` |
| `filter` | `<Object>FilterInput` | the record filter of the list queries (sections 3.8); `null` and `{}` filter nothing |
| `orderBy` | `[<Object>OrderByWithGroupByInput]` | order of the groups (3.5); `[]` = none |
| `orderByForRecords` | `[<Object>OrderByInput]` | order of the records inside each group (3.6); `[]` = none |
| `viewId` | `UUID` | accepted; **no visible effect** on the one filtered view the seed has (3.8); a UUID no view has is accepted; a non-UUID: `INTERNAL_SERVER_ERROR` `invalid input syntax for type uuid: "not-a-uuid"` (HTTP 200); `null` accepted |
| `limit` | `Int` | **the number of groups**, not of records (3.7); invalid values fall back to 50 silently |
| `offsetForRecords` | `Int` | the offset of the records **inside every group**, the same for all groups (3.6) |

No argument has a declared default (the schema recording declares none); the effective defaults are 50 groups, 10 records per group, offset 0.
An argument the field does not declare (`first: 2`) is refused by the server: `BAD_USER_INPUT`/`INVALID_QUERY_INPUT` `Argument not allowed: first` (`validate.arg.unknown`); the same
argument given twice: the last one is used (`validate.arg.dup`); the same root field twice in one document (two aliases): `BAD_USER_INPUT` `Duplicate root resolver: "opportunitiesGroupBy"` (`validate.dup.root`).

### 2.2 The answer type

`[<Object>GroupByConnection!]`: a list with **one element per group**. An element has:

| field | holds |
|---|---|
| `groupByDimensionValues: JSON!` | a JSON list, one value per `groupBy` entry, in the order asked (3.1: raw database values) |
| `totalCount: Int` | the number of records **of this group** (not of the whole query) that match the filter; unaffected by `offsetForRecords`, `limit` or the 10-record page: `records.default` MEETING `totalCount 36` with 10 edges; `records.offset.30` the same 36 with 6 edges |
| `edges: [<Object>Edge!]!` | `{cursor, node}`: the records of this group's page (at most 10); `[]` when the group has no record in the page (`offset.36`: four groups with `[]`) |
| `pageInfo: PageInfo!` | `startCursor`, `endCursor` (null when the page is empty), `hasNextPage`, `hasPreviousPage` - **both booleans are always `false`**, also for a group with 36 records and a 10-record page (3.6, rule 25) |
| the aggregate fields | `countUniqueValues<F>`, `countEmpty<F>`, `countNotEmpty<F>`, `percentageEmpty<F>`, `percentageNotEmpty<F>` for every field F (12 for an opportunity, one per field), `min<F>`, `max<F>` (5 for an opportunity), `avg<F>`, `sum<F>` (4), and `totalCount`: 37 to 212 per object (`schema/fields.json`); what each holds: 3.9 |

The records are selected like the list's nodes (section 6). Asking for no sub-selection returns `[{},{}...]`.

### 2.3 What can be grouped

The grouping input of each object (`<Object>GroupByInput`) lists direct fields (a Boolean, or a date input `{granularity, weekStartDay, timeZone}`), composite
fields (an input with one Boolean per sub-field: `amount: {amountMicros, currencyCode}`, `createdBy: {source, workspaceMemberId, name}`, address,
full name, emails, phones, links) and, for a relation, **the target object's own grouping input** (`company: {name: true}`, `owner: {name: {firstName: true}}`).
Recorded (158 `dims` + 28 `relations` cases) and **not as the schema declares**:

* refused by the server: `id`, `position`, `deletedAt`, `searchVector` (`BAD_USER_INPUT`/`INVALID_QUERY_INPUT` `Field "<f>" is not supported in groupBy`), RAW_JSON and FILES (same message), a morph relation (`Unidentified field in groupBy: fMorphRelation`), a relation as a plain Boolean (`{owner:true}`: **`INTERNAL_SERVER_ERROR` `Data validation error.`**, HTTP 200; also `{amount:true}`, a composite as a Boolean).
* accepted: TEXT, NUMBER, BOOLEAN, RATING, SELECT, MULTI_SELECT, ARRAY, UUID (`fUuid`), RICH_TEXT through its `markdown` sub-field, DATE, DATE_TIME, every composite sub-field, the foreign key of a relation (`ownerId`, `companyId`, `assigneeId`, `fRelationId`: **not declared in the grouping input and accepted**; this is what the frontend sends, 3.2), a sub-field of a relation (`company.name`, `company.address.addressCity`, `owner.name.firstName`, `owner.createdAt` with a date input), two or three groupings at once (3.4).
* a relation of a relation is refused: `Cannot group by a relation field of the relation field: "accountOwner" is a relation field of "company"` (`BAD_USER_INPUT`/`INVALID_QUERY_INPUT`).

### 2.4 REST

`GET /rest/<plural>/groupBy?group_by=<json>&limit=&filter=&order_by=&order_by_for_records=&viewId=&include_records_sample=true&aggregate=<json list>` (parameter names from
source, behaviour recorded in `rest/`): `group_by` required (`400 BadRequestException` "Invalid group_by query parameter - should be a valid array of objects - ex: [{...}]"); the answer is
the bare list `[{"groupByDimensionValues":[...]}]` **with no `totalCount` unless asked** (`aggregate=["sumAmountAmountMicros","totalCount"]`, and then **aggregates are strings**: `"totalCount":"21"`, `"sumAmountAmountMicros":"7725000000000"`);
`include_records_sample=true` adds `records: [{...}]` per group (not edges); `limit` 0 = default, `-1` or `abc` = 400 `limit '-1' is invalid. Should be an integer`; a date without a time zone: 400 with the GraphQL message;
`order_by_for_records` takes REST syntax (`field[direction]`), the GraphQL object form is refused (400). A caller who may not read the object: 403 (section 5).

---

## 3. Semantics (question 3)

### 3.1 The dimension value by field type: the raw database value

**`groupByDimensionValues` holds what the database holds, not what the list query returns for the same record** (`dims/*`, 158). The list query shapes values
(an empty text is `""`, a number is a number, a multi-select is a list); the group-by does not:

| field type | value in `groupByDimensionValues` | recording (`dims.<object>.<field>`) |
|---|---|---|
| SELECT, RATING | the option's value, a string (`"MEETING"`, `"RATING_4"`); NULL is `null` | `opportunity.stage`, `eckProbe.fRating`, `eckProbe.fSelect` |
| MULTI_SELECT | **the PostgreSQL array literal as a string**: `"{ONE,THREE}"`, `"{CURIOUS,FRIENDLY}"`, `"{ONE,ONE}"`; NOT unnested (two groupings that would each unnest are accepted too, `validate.multi.unnest`); NULL `null` | `eckProbe.fMultiSelect`, `pet.traits` |
| BOOLEAN | `true` / `false` / `null` | `eckProbe.fBoolean` (110 true, 215 null), `company.visaSponsorship` |
| TEXT | the string; **an empty text that was saved as empty is `null`** for `eckProbe.fText` (213 rows the list shows as `""`), while a column stored as `''` stays `""` (`company.tagline`: `[""]` x 599); the group of NULL and the group of `''` are kept apart by the database, and what a row holds is what its writer stored | `eckProbe.fText`, `company.tagline`, `eckProbe.name` (6 x `null`) |
| NUMBER | a JSON **number** (double precision): `42.5`, `5`, `1.5e-7`, `9007199254740992`, `1e+21`; NULL `null` | `eckProbe.fNumber`, `pet.age` |
| CURRENCY | `amountMicros`: **a string** (bigint / numeric): `"75000000000"`, `"123456789012345680000000000000"`, `"-5"`, `"1.5"`; `currencyCode`: string | `opportunity.amount.amountMicros`, `eckProbe.fCurrency.*` |
| ADDRESS | strings; `addressLat`, `addressLng` are **strings** (`"52.517"`, `"999"`); an unset sub-field is `null` | `eckProbe.fAddress.*`, `company.address.*` |
| FULL_NAME, EMAILS, PHONES, LINKS (sub-field) | strings; **an empty sub-field is `null`** (`fFullName.firstName`: 217 groups of `null` for rows the list shows with `""`); a calling code is as stored (`"49"` and `"+43"` both occur) | `eckProbe.fFullName.firstName`, `person.phones.*`, `eckProbe.fEmails.primaryEmail` |
| ACTOR (sub-field) | `source` string, `name` string, `workspaceMemberId` string or `null` | `opportunity.createdBy.*`, `eckProbe.fActor.*` |
| ARRAY | a JSON list as stored (`["a","b","c"]`, `[""]`); NULL `null` | `eckProbe.fArray`, `pet.interestingFacts` |
| UUID, a relation's foreign key | the string | `eckProbe.fUuid`, `rel.opp.companyId` |
| RICH_TEXT (`markdown`) | the string | `validate.fRichText` |
| DATE_TIME with a granularity | a string: `YYYY-MM-DD` for DAY, WEEK (the first day of the week), MONTH (`-01`), QUARTER (first month's `-01`), YEAR (`-01-01`); the weekday / month / quarter **name** for the three "of the" granularities; for NONE the instant `"2026-12-09T17:05:34.240Z"` | section 3.3 |
| DATE | the same strings; for NONE the date `"2024-05-01"` | `dates.fDate.*` |

So a JSON number is a number only where the column is a floating-point one (NUMBER); a bigint or numeric column answers a string. The values are the driver's types.

### 3.2 A relation, and `ownerId`

`{ownerId: true}` (what the frontend sends, a foreign key that the grouping input does not declare) is accepted and groups by the foreign key's value, a UUID string (`rel.opp.ownerId`: the one group `["20202020-0687-4c41-b707-ed1bfca972a7"]`, `totalCount` 150; as a variable holding an object, `rel.var.opp.ownerId`; unknown keys are refused: `rel.var.opp.unknownkey`). `{owner:{name:{firstName:true}}}` groups by the related record's field (`"Tim"` x 150);
`{company:{name:true}}` by the company name; both join the related table. A record with no related record is the group `[null]` (`rel.probe.fRelationId`: `[null]` x 213). The records of the group,
selected with the owner, come back with it (`rel.records.opp.ownerId`). Grouping tasks by `assigneeId` gives three groups of 591/599/610.

### 3.3 Dates: what decides the day

Verified by recomputing the buckets independently (JavaScript `Intl`) from the list read of the same rows: **32 of 32** grouped answers (`dates.closeDate.*.utc`, `dates.tz.*`, `dates.week.*`) are
equal to the independent computation, so the rules below are the whole rule for those cases.

* **The time zone is an argument and only an argument** (`timeZone` in the date input). Not the workspace, not the caller's settings, not the server: the same grouping asked as Admin, Member, Guest, the demo user and the key answers alike (`who.day.berlin`, `who.dow`); a day grouping of `eckProbe.createdAt` (rows at 20:11-23:18 UTC on 2026-11-18) splits into 18th and 19th in `Europe/Berlin` (157 / 166), is one group in `UTC` and in `America/Los_Angeles` (323) and one group on the 19th in `Asia/Kolkata` and `Pacific/Kiritimati` (`dates.tz.01..04.createdAt.DAY`; Berlin is `01`, Los Angeles `02`, Kolkata `03`, Kiritimati `04`).
* **Required** for DAY, WEEK, MONTH, QUARTER, YEAR **on a DATE_TIME**: without it `BAD_USER_INPUT`/`MISSING_TIMEZONE_FOR_DATE_GROUP_BY` "Time zone should be specified for a group by date on Day, Week, Month, Quarter or Year" (`dates.closeDate.<g>.notz`; an empty string and a number count as missing: `dates.tz.09`, `validate.tz.number`). **Not required** (and ignored) for NONE, DAY_OF_THE_WEEK, MONTH_OF_THE_YEAR, QUARTER_OF_THE_YEAR, and for every granularity on a DATE field (`dates.fDate.*.notz` all 200).
* A time zone must be an exact name of the IANA list: `UTC`, `Europe/Berlin`, `Etc/GMT+12`, `CET`, and the old alias `Asia/Calcutta` are accepted; `europe/berlin` (case), `UTC+1`, `Z`, `Mars/Phobos`: `BAD_USER_INPUT`/`INVALID_TIMEZONE` `Invalid timezone: <value>` (`dates.tz.07`, `08`, `10`, `12`). The check applies only where a time zone is used (DATE_TIME with DAY..YEAR).
* **The day / month / quarter / year of a DATE_TIME** is the one the instant has in that zone: `closeDate` (17:05:34 UTC) by DAY in `Pacific/Kiritimati` (UTC+14) is the next day; by MONTH in the same zone 48/35/22/45 instead of 49/32/23/46.
* **The names of the "of the" granularities** (`DAY_OF_THE_WEEK` "Tuesday", `MONTH_OF_THE_YEAR` "November", `QUARTER_OF_THE_YEAR` "Q4") are English, computed **without** the time zone argument, in the database session's zone (UTC as far as the data can tell: `closeDate` is 17:05 UTC, which no zone within 6 hours of UTC can tell apart), regardless of `timeZone`.
* **The first day of a week**: Monday unless `weekStartDay` says `SUNDAY` or `SATURDAY`; the group value is the date of that first day (`dates.week.default|MONDAY|SUNDAY|SATURDAY`); `weekStartDay` on a DATE works the same (`dates.week.fDate.SUNDAY`: `"2024-04-28"` instead of `"2024-04-29"`); on DAY it is ignored. An unknown value (`WEDNESDAY`) is **accepted and treated as the default** (`validate.weekStart.bad`).
* An invalid `granularity` (`HOUR`, `day`, `{}` or only a time zone) is not named: `BAD_USER_INPUT`/`INVALID_QUERY_INPUT` `Field "closeDate" does not support nested subfields in groupBy` (`validate.gran.bad`, `gran.lower`, `dates.args.empty`, `dates.args.tzonly`); a granularity written as a string literal (`"DAY"`) is accepted; `{createdAt: true}` is accepted and means NONE (`dates.boolean-on-date`). A date input on a non-date: the same "nested subfields" message (`validate.date.on.nondate`).
* The group holding rows with no date is `[null]` (`dates.dueAt.DAY.utc`: 225 `null`).

### 3.4 Two or more dimensions

Allowed, any number (three asked, `two.opp.three`); `groupByDimensionValues` has one entry per grouping, **in the order of `groupBy`** (`two.opp.stage.createdBy` vs `two.opp.createdBy.stage`); each group is one combination that occurs; a NULL in one dimension is `null` in that slot (`two.probe.select.bool`: `[null,null]` x 215, `[null,true]` x 1, `["TWO",true]` x 109); the same field twice is accepted (`["CUSTOMER","CUSTOMER"]`); two fields in **one** grouping object, or two sub-fields of one composite in one object, are refused: `BAD_USER_INPUT`/`INVALID_QUERY_INPUT` `You cannot provide multiple fields in one GroupByInput, split them into multiple GroupByInput` and `You cannot provide multiple subfields in one GroupByInput, split them into multiple GroupByInput`. The sources' note "only one grouping can unnest" did **not** reproduce: a multi-select and an array together are accepted, and neither is unnested.

### 3.5 The order of the groups

* **No `orderBy`: the order is the database's, not defined**, but it **was the same in every repetition, across callers and in the corpus** for the same data: stage always `CUSTOMER, SCREENING, MEETING, NEW, PROPOSAL` (`order.opp.stage.none.1|2`, `frontend/*`, the corpus). The frontend never relies on it (it looks a group up by its value). An engine cannot reproduce it; compare as a set.
* `orderBy: [{<dimension>: Dir}]` with `Dir` one of `AscNullsFirst`, `AscNullsLast`, `DescNullsFirst`, `DescNullsLast`: ascending / descending by the value; **a SELECT is ordered as text, alphabetically** (`CUSTOMER, MEETING, NEW, PROPOSAL, SCREENING`), not in the order the options are declared (`order.opp.stage.*`); numbers numerically (`order.probe.fNumber.*`, a bigint-as-string by value: `order.opp.amount.desc`); **the NULL group's place is decided by the direction word** (`AscNullsFirst` and `DescNullsFirst`: first; `...Last`: last; `order.probe.fSelect.*`, `fOrdSelect.*`, `fNumber.*`).
* **Text order is the collation oracle's**: ascending and descending lists of 319 (`eckProbe.name`), 599 (`company.name`), 546 (`person.jobTitle`), 6 (`eckProbe.fText`) distinct texts equal the order `tools/pg-collate.sh order` gives for the same strings (descending is the exact reverse); `order.probe.name.asc|desc`, `order.company.name.asc`, `order.person.jobTitle.asc`, `order.probe.fText.asc`.
* A date grouping is ordered with the date input `{orderBy: Dir, granularity: G}` where G is the **grouping's** granularity: `MONTH` ascending is calendar order; `DAY_OF_THE_WEEK` is **weekday order** (Monday first), `MONTH_OF_THE_YEAR` is month order (January first), `QUARTER_OF_THE_YEAR` Q1 first; not alphabetical (`order.opp.closeDate.*`). A date order with no granularity: `BAD_USER_INPUT` `Cannot order by a field that is not in groupBy or that is not an aggregate field: orderBy`; with a different granularity than grouped: `Cannot order by a date granularity that is not in groupBy criteria: YEAR`; a plain direction on a date (`{closeDate: AscNullsFirst}`) is accepted.
* `orderBy: [{aggregate: {<aggregateField>: Dir}}]` orders by an aggregate of the group (`totalCount`, `sumAmountAmountMicros`, ...); an unknown aggregate: `Unknown aggregate field: nope`. **Several entries are applied in order** (`[aggregate, stage]` vs `[stage, aggregate]` give different orders: `order.opp.both.*`); one object holding both keys works as a list in key order (`order.opp.both.one-object`).
* **Ties** (equal `totalCount`, 37/37/38/38 and 300 x 4) come out in the same relative order as in the unordered answer (`order.opp.ties.count.asc|desc`, `order.person.ties.count`): the database's hash order; stable in 2 runs, not defined.
* `orderBy` on something not grouped: `BAD_USER_INPUT`, no sub-code, `Cannot order by a field that is not an aggregate nor in groupBy criteria: name.` (a different sentence than the date case; the sentence "...not in groupBy or that is not an aggregate field: <name>" also occurs for a relation foreign key and for another sub-field of the grouped composite, `validate.order.other.dim`); `orderBy` on `ownerId` while grouping by `ownerId`: `Cannot orderBy unknown field: ownerId.`; an unknown direction: `Unknown orderBy value: Sideways`.

### 3.6 The records inside a group

* **Ten records per group, fixed**: a group's page is the records ranked `offsetForRecords + 1 .. offsetForRecords + 10` within the group; `limit` does not change it (`records.limit.2`: two groups, 10 records each). **`offsetForRecords` is one number for all groups** (it is applied to every group alike; `records.offset.*`: at 30 the groups with 21, 24 and 30 records answer `[]` and the groups with 36 and 39 answer 6 and 9; at 36 only the 39-group has 3; at 100 none). It was checked page by page against the independent sort of the list read: **the records of every group and every offset 0, 5, 10, 20, 30, 35, 36, 40, 100 are exactly the expected ones** (`records.default`, `records.offset.*`). A negative offset (-1) acts as a window shifted: ranks 0..9, so **9 records** (`records.offset.neg`); `1.5` acts as 1 (rows 2..11, `limits.offset.float`); `null` as 0; `2147483648` and `2147483647`: no records (`limits.offset.big|huge`).
* **Order inside the group**: `orderByForRecords` as the list's `orderBy` (`[{position: AscNullsFirst}]` as the board sends it; several keys; a composite sub-key `{amount: {amountMicros: DescNullsLast}}`, `{createdBy: {name: Asc}}`; a relation sub-key `{company: {name: ...}}` is **accepted**, `validate.ofr.relation`). **With none, or `[]`, the order is the database's physical order, which was identical in 2 runs and does not follow `position`** (`records.noorder.1|2`, `records.order.empty`). Ties inside the group (`orderByForRecords: name`) are in no defined order. An unknown field: `BAD_USER_INPUT`/`FIELD_NOT_FOUND` `Field "nope" does not exist or is not sortable`; a direction that does not exist or a plain scalar given an object: `INVALID_QUERY_INPUT` `Scalar field "position" requires a direction value (AscNullsFirst, AscNullsLast, DescNullsFirst, DescNullsLast)` ...; **an invalid `orderByForRecords` is not looked at when no `edges` are selected** (`validate.ofr.noedges`: answered).
* **What tells the client a group has more: nothing the reference says.** `totalCount` per group (select it) is the group's size; `pageInfo.hasNextPage` and `hasPreviousPage` are **always `false`** (every one of the group-bys that had more than 10 records; `records.*`, `limits.*`, and the corpus). The board decides itself: a column that returned 10 records is asked again (frontend rule, 1.2). `startCursor` / `endCursor` are the first and last edge's cursor (null for an empty page), a cursor is the base64 of `{"position": <number>, "id": "<record id>"}` and **equals the list query's cursor for the same record** (section 6). Records recordings hold the cursors decoded (`cursor:{"position":3,"id":"..."}`): a base64 cursor starts `eyJ`, which the credential scrubber takes for a token; `cursorsDecoded` in the file says so.
* The records of a NULL group and of a date group are the same shape (`records.probe.fSelect.null`, `records.dates.records`); the records carry their own to-one relations selected in the board's document (`records.sel.relations`) and to-many connections (`records.sel.manyrel`).
* **`viewId`**: accepted and **without a visible effect** on the one view of the seed that has a filter (Tasks "Assigned to Me", `isCurrentWorkspaceMemberSelected`): grouped by status with it or without it the answers are equal (225 / 525 / 1050) for Admin, Member, Guest, the demo user and the key (`who.view.tasks.*`); an explicit `filter` and the `viewId` together = the explicit filter (`who.view.tasks.assigned.filter`); a view of another object or a random UUID: no effect, no error (`records.view.*`). The server source reads the view's filters; with this view the "current workspace member" value is not resolvable there and the filter is dropped (from source, not run, plus the recordings): **open, section 9.**

### 3.7 Limits

* `limit` is the **number of groups**. Absent, `null`, `0`, a negative number and a non-integer (`1.5`) give **50 groups, silently**: `company.name` has 599 groups and the answer holds 50 with no sign of the cut (`limits.none`, `limits.n.0`, `n.-1`, `float`, `null`; `limits.people.email.default`: 50 of 1,200). Any positive integer gives that many (1, 49, 50, 51, 100); **there is no maximum**: 600, 5,000, 100,000, 2,147,483,647 and **2,147,483,648 (beyond Int, accepted)** all give every group (599; the 1,200 groups of `person.emails.primaryEmail` at 100,000, `limits.people.email.max`). A string (`"3"`): `BAD_USER_INPUT`/`INVALID_QUERY_INPUT` `Invalid argument: "limit" must be a number`. The groups kept are the first `limit` in the order of 3.5 (with no order: an arbitrary 50).
* Groups with no records on the page are still listed (`edges: []`, section 2.2); groups are cut by `limit` before the records are fetched, so `limit: 2` costs two groups' records.
* No byte limit was reached: the biggest answer asked was the 1,200 groups of `limits.people.email.max` (dimension values only).

### 3.8 Filters

* The `filter` is the list queries' filter: the grouped field itself (`stage in`, `eq`, `neq`), another field (`amount.amountMicros gt` empties some groups: `CUSTOMER 6, SCREENING 6, MEETING 27, ...`), `like`, `ilike`, `and` / `or` / `not`, a related record's field (`company: {name: {like}}`), date ranges (`filter.date.range`). **A group the filter empties is absent from the answer** (`filter.amount.gt.big`: `[]`); a filter matching nothing gives `[]`, HTTP 200; a group with rows but none on the requested page is present with `edges: []` (3.6).
* **Soft-deleted rows are not grouped by default**: `eckProbe.fSelect` groups sum to the 325 live rows, and `{deletedAt: {is: NOT_NULL}}` returns exactly the soft-deleted ones (`filter.probe.deleted.notnull`: `["TWO"]` x 1, `[null]` x 1: the two soft-deleted probes; opportunities, tasks, people, companies have none: `[]`). So the filter's own `deletedAt` is what decides, as in the list.
* `eq ""` on a text matches the NULL-stored rows (`filter.probe.fText.empty`: `[null]` x 213), as `is NULL` does.
* Errors, as the list gives them: an unknown field `BAD_USER_INPUT`/`INVALID_ARGS_FILTER` `Object opportunity doesn't have any "nope" field. Filter keys must be field names or and/or/not, ...`; `in: []`: `INVALID_QUERY_INPUT` `Invalid filter value for field stage. Expected non-empty array`; **a value that is not an option: `BAD_USER_INPUT` with no sub-code and the database's own sentence, naming the workspace schema:** `invalid input value for enum workspace_1wgvd1injqtife6y4rvfbu3h5.opportunity_stage_enum: "NOPE"` (`filter.wrong.enum`; `eq: 5` the same with `"5"`); **the corpus's compat case**: `{"and":[{},{"ownerId":{"in":["NEW","SCREENING",...]}}]}` -> `BAD_USER_INPUT`/`INVALID_ARGS_FILTER` `Invalid UUID value 'NEW' for field "ownerId"` (`filter.owner.in.stages`, HTTP 200).

### 3.9 Aggregates per group

Asked as fields of the group (`groupByDimensionValues sumAmountAmountMicros`). 37 to 212 per object (2.2). Values (`aggs/*`, 82):

| aggregate | on | value |
|---|---|---|
| `totalCount` | the group | integer (a JSON number; a **string** in REST) |
| `countUniqueValues<F>`, `countEmpty<F>`, `countNotEmpty<F>` | every field | integers (numbers): 12, 0, 36 for `Name` in the MEETING group |
| `percentageEmpty<F>`, `percentageNotEmpty<F>` | every field | a **fraction between 0 and 1**, a JSON number (`0`, `1`, `0.9583333333333334`: not rounded, not a percent) |
| `min<F>`, `max<F>` | DATE_TIME and DATE | a **string** (`"2026-11-20T17:05:34.240Z"`, `"2024-05-01"`) |
| `min<F>`, `max<F>` | NUMBER, CURRENCY amount | a **number** (`180000000000`); RATING: `null`; an all-NULL group: `null` |
| `sum<F>`, `avg<F>` | NUMBER and CURRENCY amount only (4 per object at most) | a JSON number (`37800000000000`; `avg` `1050000000000`; floats not rounded: `1.0000180143985095e+21`, `111113112710945500000`); an all-NULL group: `null` (`aggs.company.employees.minmax`); `avg` of RATING: `null` |

The board asks `sumAmountAmountMicros` per stage: `CUSTOMER 7725000000000, SCREENING 13110000000000, MEETING 37800000000000, NEW 16410000000000, PROPOSAL 31125000000000` (numbers). Per field: **every** aggregate of 36 fields of `eckProbe` and 26 of `pet`
(`aggs.field.*`) is answered; **the exceptions are the fields of a morph relation**: `eckProbe.fMorphRelation*` and `pet.polymorphicOwner*` / `polymorphicHelper*`: `INTERNAL_SERVER_ERROR` `Data validation error.`, HTTP 200, so a full-aggregate selection of an object with a morph relation fails whole (`aggs.probe.fSelect.all`, `aggs.pet.species.all`, `aggs.probe.fBoolean.all`; bisected by `aggs.field.*`). **An aggregate the object does not have (`sumNope`, `sumName`) is not an error: `null` per group** (`aggs.opp.stage.nonexistent`, `sum.on-text`), by the leniency of the first page. A group-by with only `__typename` selected answers `[{"__typename":...}]` x 5.

---

## 4. Validation answers, word for word (question 4)

HTTP status **200** for every GraphQL refusal (REST: 400, section 2.4); `data` is `{"<plural>GroupBy": null}`, `errors[0]` has `message` and `extensions` only (no `path`, no `locations`), except the two GraphQL-layer refusals.
`userFriendlyMessage` is `"An error occurred."` where there is a sub-code; the permission refusals are in section 5. Every row is a recording `validate/validate.<id>.json` unless named.

| id | asked | `extensions.code` / `subCode` | message |
|---|---|---|---|
| unknown.field | `groupBy [{nope:true}]` (also as a variable) | `BAD_USER_INPUT` / `INVALID_QUERY_INPUT` | `Unidentified field in groupBy: nope` |
| id, position, deletedAt, searchVector, fRawJson, fFiles | `groupBy` those | same | `Field "<f>" is not supported in groupBy` |
| rel.morph | a morph relation | same | `Unidentified field in groupBy: fMorphRelation` |
| empty.list / empty.obj / empty.objnotlist | `[]`, `[{}]`, `{}` | none: answered | one group, `groupByDimensionValues: []`, `totalCount` = all rows |
| null / missing | `groupBy: null` / absent | `BAD_USER_INPUT` / `INVALID_QUERY_INPUT` | `Missing required argument: "groupBy" must be an array.` |
| two.keys | `[{stage:true, name:true}]` | same | `You cannot provide multiple fields in one GroupByInput, split them into multiple GroupByInput` |
| false, null.val, notbool | `{stage:false}`, `{stage:null}`, `{stage:"yes"}` | same | `Invalid groupBy definition for field "stage"` |
| sub.of.scalar, date.on.nondate, gran.bad, gran.lower, gran.var.bad | `{stage:{x:true}}`, a granularity on text, `HOUR`, `day` | same | `Field "stage" does not support nested subfields in groupBy` (the field named is the one asked) |
| composite.unknown.sub | `{amount:{nope:true}}` | same | `Composite subfield "nope" is not supported in groupBy for "amount"` |
| composite.sub.false | `{amount:{currencyCode:false}}` | same | `Composite subfield "currencyCode" must be set to true in groupBy for "amount"` |
| composite.noSub | `{amount:{}}` | none | answered as `groupBy: []` |
| composite.bool, rel.bool | `{amount:true}`, `{company:true}`, `{owner:true}` | `INTERNAL_SERVER_ERROR` / - | `Data validation error.` |
| rel.ofrel, opp.poc.company.name | a relation of a relation | `BAD_USER_INPUT` / `INVALID_QUERY_INPUT` | `Cannot group by a relation field of the relation field: "accountOwner" is a relation field of "company"` |
| opp.nested.unknown (`rel.`), rel.opp.owner.empty | `{company:{nope:true}}`, `{owner:{}}` | same | `Nested field "nope" not found in target object "company"`, `Nested field "undefined" not found in target object "workspaceMember"` |
| rel.object | `{owner:{id:true}}` (the relation as an object, asked for its id) | none | answered: groups by the owner's id (`validate.rel.object`) |
| tz.* | see 3.3 | `BAD_USER_INPUT` / `MISSING_TIMEZONE_FOR_DATE_GROUP_BY`, `INVALID_TIMEZONE` | `Time zone should be specified for a group by date on Day, Week, Month, Quarter or Year`, `Invalid timezone: <value>` |
| limit "3" | string limit | `BAD_USER_INPUT` / `INVALID_QUERY_INPUT` | `Invalid argument: "limit" must be a number` (`limits.string`) |
| limit 0, -1, 1.5, null, 2147483648 | | none | 50 groups (3.7) |
| arg.unknown | `first: 2` | `BAD_USER_INPUT` / `INVALID_QUERY_INPUT` | `Argument not allowed: first` |
| order.unknown | `orderBy [{nope: ...}]` | `BAD_USER_INPUT` / - | `Cannot orderBy unknown field: nope.` |
| order.notgrouped | `orderBy name` (grouped by stage) | same | `Cannot order by a field that is not an aggregate nor in groupBy criteria: name.` |
| order.other.dim, order.date.nogran (granularity absent) | | same | `Cannot order by a field that is not in groupBy or that is not an aggregate field: name` / `...: orderBy` |
| order.date.nogran (other granularity) | | same | `Cannot order by a date granularity that is not in groupBy criteria: YEAR` |
| order.notgrouped.agg | `aggregate: {nope: ...}` | same | `Unknown aggregate field: nope` |
| order.badDir | `orderBy stage: Sideways` | same | `Unknown orderBy value: Sideways` |
| ofr.unknown | `orderByForRecords nope` (with edges selected) | `BAD_USER_INPUT` / `FIELD_NOT_FOUND` | `Field "nope" does not exist or is not sortable` |
| ofr.badDir | `position: Sideways` | `BAD_USER_INPUT` / `INVALID_QUERY_INPUT` | `Scalar field "position" requires a direction value (AscNullsFirst, AscNullsLast, DescNullsFirst, DescNullsLast)` |
| view.notuuid | `viewId: "not-a-uuid"` | `INTERNAL_SERVER_ERROR` / - | `invalid input syntax for type uuid: "not-a-uuid"` |
| dup.root | two aliases of the same root | `BAD_USER_INPUT` / - | `Duplicate root resolver: "opportunitiesGroupBy"` |
| plural.unknown | `foosGroupBy` | `GRAPHQL_VALIDATION_FAILED` | `Cannot query field "foosGroupBy" on type "Query".` (with `locations`) |
| syntax | a parse error | `GRAPHQL_PARSE_FAILED` | `Syntax Error: Expected Name, found "{".` (with `locations`) |
| sel.edges.unknown | `edges { nope }` | `INTERNAL_SERVER_ERROR` / - | `Cannot read properties of undefined (reading 'id')` (a server fault spelled out) |
| sel.unknown, sel.node.unknown, sel.pageInfo.unknown | an unknown field in the answer | none | the key with `null` |
| filter.* | see 3.8 | `BAD_USER_INPUT` / `INVALID_ARGS_FILTER`, `INVALID_QUERY_INPUT`, none | as in 3.8 |

---

## 5. Who may (question 5)

WP-067a's recordings already held the group-by cases (`permissions/A-records/A.<o>.read.groupby.<c>` and `.rest.groupby.<c>` for note, company, person, pet, rocket; `A-fields/F.company.linkedinLink.read|rest.groupby.<c>`,
`F.person.jobTitle.read.groupby.<c>`: **65 files**, plus `B.thread.read.groupby` x 5). By script: **every caller (Admin, Member, Guest, the demo user, the key) is answered on note, company, person and pet**;
**on `rocket` only the demo user is refused** (GraphQL: HTTP 200, `FORBIDDEN`/`PERMISSION_DENIED` `Entity performing the request does not have permission`, `userFriendlyMessage` `User does not have permission.`, root null; REST: 403); grouping by
`company.linkedinLink.primaryLinkUrl` is refused to the demo user only, **with the field named** (`...: no permission to read field "linkedinLink" on "company"`); `person.jobTitle` (readable) is answered to all; the thread group-by was never answered (time zone missing). This package recorded only what that leaves (`who/`, 34 cases x 5 callers):

| asked | Admin / Member / Guest / key | demo user |
|---|---|---|
| opportunities, the board's records query; the aggregates query; by `ownerId`; by `owner.name.firstName`; records with `owner { }` selected | answered | answered (`who.opp.*`) |
| tasks, the board's records query with `assignee { id }` | answered | answered |
| `pet` (read-only for the demo user) | answered | answered |
| `rocket` | answered | **refused, the object** (no field named) (`who.rocket.groupby`, `who.rest.rocket.groupby`) |
| `agentTurn` (denied to everyone) | **refused to all five**: `FORBIDDEN`/`PERMISSION_DENIED` `...: records of "agentTurn" are not readable through the API` | same |
| `workflowRun` | Admin, key answered; **Member and Guest refused** (`PERMISSION_DENIED`, object) | answered |
| `workspaceMember` grouped by `createdBy.source` | answered to all five | answered |
| company grouped by `linkedinLink.primaryLinkUrl` | answered | refused, **field named** (as WP-067a) |
| company, **an aggregate ON the unreadable field** (`countNotEmptyLinkedinLink`; `countUniqueValuesLinkedinLink`, `percentageEmptyLinkedinLink`) | answered | refused, field named |
| company records **selecting the unreadable field** in the nodes (`edges{node{linkedinLink{...}}}`) | answered | refused, field named |
| company, `orderByForRecords` on the unreadable field | answered | refused, field named |
| company, **a filter on** the unreadable field | answered | refused, **the object-level sentence with no field** (`Entity performing the request does not have permission`, `FORBIDDEN`/`PERMISSION_DENIED`) |
| company, `orderBy` on the unreadable field | `BAD_USER_INPUT` `Cannot order by a field that is not in groupBy or ...` to **all five**: the order check comes **before** permission, so the permission of an order by an unreadable field can only be seen through `orderByForRecords` | same |
| person, or opportunity, grouped **through a relation** by `company.linkedinLink.primaryLinkUrl`; opportunity records selecting `company { linkedinLink }` | answered | refused, field named |
| opportunity grouped by `company.name` (the readable field of the same object) | answered | answered |
| the same through REST (`GET /rest/opportunities/groupBy`, `/rest/rockets/groupBy`) | answered | opportunities answered, rockets 403 |

The caller does not change what a group-by means: the day of a time-zone grouping, a day-of-the-week grouping and a `viewId` grouping are answered alike for all five. The permission model reads like the list's (section 4 of `13-permissions-observed.md`: object, then field, the field named
except for a filter), with the order of checks of 3.5.

---

## 6. How it relates to the record list (question 6)

* **A record inside a group is selected and shaped exactly as the same record in `<plural>`**: for five (object, group) pairs with the same selection set and the same order, **the first ten nodes of the group equal the list's first ten nodes, byte for byte, 10 of 10 (pets 1 of 1)** with no masking needed: opportunities (MEETING, the board's relations and `createdBy`), tasks (DONE), `eckProbe` with **every field type** (composites, `""` for empty text, `[]` multi-select, rich text, raw JSON, links; group `TWO` and the NULL group), `pet` (`relate.*.list` / `relate.*.group`). The list read and the dimension value differ (3.1: raw values), the nodes do not.
* **Cursors and page information**: the group-by answer carries them. `edges[].cursor`, `pageInfo.startCursor` and `endCursor` are **equal to the list's** for the same records (`{"position":2,"id":"..."}`); `totalCount` per group equals the list's `totalCount` for the same filter (36, 225, 109, 216, 1). `hasNextPage` is **`false` in the group-by and `true` in the list** where more records exist, and `hasPreviousPage` is `false` in both: **the one difference** (rule 25).
* So the engine can reuse the list path for the node (selection, permissions, shaping, relations, cursors) and needs a new path for: the group keys and their raw value types, the aggregates, the per-group ranking with the shared offset, the group order and the group limit.

---

## 7. The rules (what an engine must do to answer as the reference does)

Each rule names its recordings (directory `eck/contract/v2.59.3/group-by/`).

| # | Rule | Recordings |
|---|---|---|
| 1 | The field is `<plural>GroupBy(groupBy, filter, orderBy, orderByForRecords, viewId, limit, offsetForRecords)` for each of the 48 objects; the answer is a list, one element per group. | `schema/fields.json` |
| 2 | A document is **not** validated against the schema beyond parse and root-field existence: unknown selected fields are `null`, no sub-selection is `{}`, unknown aggregates are `null`; a parse error is `GRAPHQL_PARSE_FAILED`, an unknown root field `GRAPHQL_VALIDATION_FAILED` (both with `locations`); every other refusal is HTTP 200, `data: {<root>: null}`, one error with `extensions` and no `path` / `locations`. | `validate.sel.*`, `aggs.opp.stage.nonexistent`, `validate.syntax`, `validate.plural.unknown` |
| 3 | `groupBy` is a list of single-key objects (an object is a one-element list); `[]` / `[{}]` / `{}` is one group of all rows with `groupByDimensionValues: []`; missing or `null` is `INVALID_QUERY_INPUT` `Missing required argument: "groupBy" must be an array.` | `validate.empty.*`, `validate.null`, `validate.missing` |
| 4 | Groupable: TEXT, NUMBER, BOOLEAN, RATING, SELECT, MULTI_SELECT, ARRAY, UUID, RICH_TEXT (`markdown`), DATE, DATE_TIME, composite sub-fields, the foreign key of a relation (not declared by the schema) and relation sub-fields one level deep; not: `id`, `position`, `deletedAt`, `searchVector`, RAW_JSON, FILES, morph relations, a relation of a relation, a relation or composite given as a Boolean. | `dims.*`, `validate.*`, `relations/*` |
| 5 | `groupByDimensionValues` holds raw database values: SELECT/RATING string; MULTI_SELECT the PostgreSQL array literal string `"{A,B}"`; NUMBER a JSON number; CURRENCY `amountMicros` and ADDRESS `addressLat`/`addressLng` strings; BOOLEAN boolean; ARRAY list; NULL `null`. | `dims.*` |
| 6 | An empty value stored as empty is `null` for a TEXT written empty through the API and for composite text sub-fields; a value stored as `''` is `""`; NULL and `''` are separate groups. (An engine groups what it stores; the stored values of the reference's rows are the ones in the recordings.) | `dims.eckProbe.fText`, `dims.company.tagline`, `dims.eckProbe.fFullName.firstName`, `two.probe.fText.fDefText` |
| 7 | A group that is an option and has no record is **not** in the answer; NULL appears only when a row has it. | `two.probe.fSelect.options`, `dims.eckProbe.fSelect`, `dims.pet.species` |
| 8 | Two or more groupings: one slot per grouping in `groupBy` order, groups are the combinations that occur; two fields (or two sub-fields) in one grouping object are refused with the two "multiple fields / subfields" sentences. | `two.*`, `validate.two.keys` |
| 9 | A date input is `{granularity, timeZone, weekStartDay}`. DAY, WEEK, MONTH, QUARTER, YEAR on a DATE_TIME require `timeZone` (`MISSING_TIMEZONE_FOR_DATE_GROUP_BY`), which must be an exact IANA name (`INVALID_TIMEZONE` `Invalid timezone: x`, case-sensitive, aliases such as `Asia/Calcutta` and `CET` accepted). | `dates.closeDate.*.notz`, `dates.tz.*` |
| 10 | The bucket is the date, in `timeZone`, of the instant: DAY `YYYY-MM-DD`, WEEK the first day of the week, MONTH `YYYY-MM-01`, QUARTER first month `-01`, YEAR `YYYY-01-01`; NONE the instant `...T..:..:...mmmZ` (date for a DATE). | `dates.*`, `verify`: 32 of 32 computed independently equal |
| 11 | DAY_OF_THE_WEEK, MONTH_OF_THE_YEAR, QUARTER_OF_THE_YEAR are English names (`Tuesday`, `November`, `Q4`), computed without the time zone argument (database zone, UTC as far as the data shows), no time zone needed or used. | `dates.closeDate.DAY_OF_THE_WEEK.*`, `...MONTH_OF_THE_YEAR.*`, `...QUARTER_OF_THE_YEAR.*` |
| 12 | A DATE field never needs and never uses a time zone. | `dates.fDate.*` |
| 13 | A week starts on Monday; `weekStartDay` `SUNDAY` / `SATURDAY` move it; any other value is the default. The zone is an argument only: no workspace, caller or server setting applies. | `dates.week.*`, `validate.weekStart.bad`, `who.dow`, `who.day.berlin` |
| 14 | An invalid granularity (not in the enum) is `Field "<f>" does not support nested subfields in groupBy`; `{f: true}` on a date means NONE. | `validate.gran.*`, `dates.boolean-on-date` |
| 15 | Without `orderBy` the group order is not defined (the reference's is a stable hash order); with `orderBy` the groups are sorted by the keys in order, ascending or descending, the NULL group first or last as the direction word says. | `order.*` |
| 16 | A SELECT sorts as text (alphabetical), a number numerically, a bigint-as-string by value, text by the reference's collation (`crm-collate`). | `order.opp.stage.*`, `order.opp.amount.desc`, `order.*name*`, `order.company.name.asc`, `order.person.jobTitle.asc` |
| 17 | An order on a date uses `{orderBy, granularity}` with the grouping's granularity; `DAY_OF_THE_WEEK` orders Monday-first, `MONTH_OF_THE_YEAR` January-first, `QUARTER_OF_THE_YEAR` Q1-first. | `order.opp.closeDate.*` |
| 18 | `orderBy: [{aggregate: {<f>: Dir}}]` orders by an aggregate; entries are applied in order; ties are left to the database (the unordered order). | `order.opp.agg.*`, `order.opp.both.*`, `order.opp.ties.*` |
| 19 | The order refusals: `Cannot order by a field that is not an aggregate nor in groupBy criteria: name.`, `...not in groupBy or that is not an aggregate field: name` (and `: orderBy` for a date order with no granularity), `Cannot order by a date granularity that is not in groupBy criteria: YEAR`, `Cannot orderBy unknown field: x.`, `Unknown aggregate field: x`, `Unknown orderBy value: x`; all `BAD_USER_INPUT`, no sub-code. These come **before** the permission check. | `validate.order.*`, `who.company.linkedin.order` |
| 20 | `limit` is the number of groups: absent, null, 0, negative or non-integer -> 50; a string -> `Invalid argument: "limit" must be a number`; any positive integer is honoured with no maximum (also beyond Int); the cut is silent and takes the first groups in order. | `limits.*` |
| 21 | The records of a group are its ranks `offsetForRecords + 1 .. + 10` (10 per group fixed, `limit` does not change it); `offsetForRecords` is one number for all groups; -1 yields 9 records, 1.5 acts as 1, null as 0. | `records.offset.*`, `records.limit.*`, `limits.offset.*` |
| 22 | Inside a group the records follow `orderByForRecords` (the list's order syntax, composite and relation sub-keys allowed); with none the order is the physical one; ties undefined. An invalid `orderByForRecords` is refused only when `edges` are selected: `FIELD_NOT_FOUND` `Field "x" does not exist or is not sortable`, `Scalar field "position" requires a direction value (...)`. | `records.order.*`, `records.noorder.*`, `validate.ofr.*` |
| 23 | `totalCount` of a group is its size under the filter, independent of limit, offset and page; `edges` is `[]` and both cursors `null` for an empty page; the group stays in the answer. | `records.offset.*`, `records.default` |
| 24 | A cursor is base64 of `{"position":n,"id":"..."}`, the same as the list's cursor for that record; `startCursor`/`endCursor` are the page's first and last edge's. | `records.sel.cursor`, `relate.*` |
| 25 | `pageInfo.hasNextPage` and `hasPreviousPage` are always `false` in a group-by answer, whatever the group's size. (The list says `true`.) | `records.default`, `relate.opportunities.*` |
| 26 | The nodes of a group are the list's nodes: same selection, shaping, relations, permission refusals. | `relate.*` (5 pairs, 10 of 10 equal) |
| 27 | The filter is the list's filter; a group the filter empties disappears; no match is `[]`; soft-deleted rows are excluded unless the filter's `deletedAt` asks; its refusals are the list's (`INVALID_ARGS_FILTER`, a database sentence with the workspace schema name for a wrong enum value). | `filter.*` |
| 28 | Aggregates: `totalCount`, `countUniqueValues` / `countEmpty` / `countNotEmpty` integers, `percentageEmpty` / `percentageNotEmpty` fractions in 0..1 unrounded, `min` / `max` (dates as strings, numbers as numbers, RATING `null`), `sum` / `avg` (numbers, `null` for an all-NULL group); an aggregate the object has no field for is `null`, an aggregate on a morph-relation field is `INTERNAL_SERVER_ERROR` `Data validation error.`; REST gives them as strings. | `aggs.*`, `rest.aggregate` |
| 29 | The board asks one aggregate per request (`sum<F>` or `totalCount`) with `limit` = shown columns and the stage filter. | `frontend/fe.01`, `aggs.opp.stage.sum.only`, `aggs.opp.stage.count.only` |
| 30 | `viewId` is accepted (any UUID, `null`), with no effect on the reference's one filtered view; a non-UUID is `INTERNAL_SERVER_ERROR` `invalid input syntax for type uuid: "x"`. | `who.view.*`, `records.view.*`, `validate.view.*` |
| 31 | Permission: the object, then the field (named, except for a filter); refused whole with `data: {<root>: null}`; a field of a related object is checked wherever it is used in grouping or selection; an aggregate or `orderByForRecords` on an unreadable field is refused; workflow objects and `agentTurn` as in `13`. | `who.*`, `permissions/A-records/*groupby*`, `A-fields/*groupby*` |
| 32 | The corpus's compat case: `ownerId in ["NEW", ...]` -> `BAD_USER_INPUT`/`INVALID_ARGS_FILTER` `Invalid UUID value 'NEW' for field "ownerId"`. | `filter.owner.in.stages` |
| 33 | The frontend's relation grouping `{ownerId:true}` with `filter {"or":[{"ownerId":{"is":"NULL"}}]}` and `limit 1` answers the groups of the filter (`[]` when no row has a NULL owner). | `frontend/fe.09..12` |
| 34 | The calendar's group-by has no `limit`: the default 50 groups (days) applies. | `limits.none` (from source for the calendar) |
| 35 | Two root fields of the same name in one document: `Duplicate root resolver: "opportunitiesGroupBy"`. | `validate.dup.root` |
| 36 | The 24 recorded replays of the frontend's documents answer byte for byte as the corpus did. | `frontend/*` |

---

## 8. The cases a twin can replay

`twin-cases.json` classifies all 790 recordings by how an engine's answer is compared with them (classes by script, from the request and the answer):

| class | meaning | recordings |
|---|---|---|
| A | a refusal: status, code, sub-code and message compared word for word | 118 |
| B | an exact answer: the group order is decided (an `orderBy`, one group, or none) and records are in a decided order | 202 |
| C | a set of groups: several groups, no `orderBy`; compared as a set (the reference's own order is a hash order) | 388 |
| D | the records are not in a decided order (no `orderByForRecords`, or ties): compared as sets of records per group | 55 |
| E | REST answers that are not refusals, and the list-vs-group comparisons: compared as sections 2.4 and 6 say | 27 |

**Answers to compare with: 708** (A + B + C; 790 less D and E), of which **320 exact** (A + B), and the 55 class-D ones only as record sets. By object (A / B / C / D; E):
`opportunity` 61 / 60 / 147 / 31; `eckProbe` 15 / 19 / 132 / 0 (E 4); `company` 17 / 26 / 40 / 13; `person` 1 / 11 / 32 / 5; `task` 0 / 14 / 30 / 6 (E 2); `pet` 5 / 67 / 0 / 0 (E 2); `rocket` 1 / 0 / 4 / 0; `workflowRun` 2 / 0 / 3 / 0; `workspaceMember` 0 / 5 / 0 / 0; `agentTurn` 5 / 0 / 0 / 0; REST and the unknown root: 11 / 0 / 0 / 0 (E 17). By kind
(`tags.kind`): dimension 158 (B 81, C 77), date kinds 84, relation 28, two-dimension 20, group-order 49, records 33, limit 27, filter 28, aggregate 82, validation 61, who 170, frontend replay 24, list-vs-group 10, rest 16 (see `byKind` in the file).
A caution for whoever replays them: **every answer depends on the data as it was on 2026-11-22** (the seeded workspace plus the earlier packages' leftovers); the `eckProbe` rows and the 2 soft-deleted ones are ground truth only until another package changes them. The dump the checks above used is not in the repository.

---

## 9. What is open (what could not be settled and what it would take)

1. **`viewId` with a filter that the server can apply.** The one filtered view of the seed has the filter "assignee is the current workspace member", which the server does not resolve (no effect). What `viewId` does with an ordinary filter (a stage filter) needs a view with one: creating a view is a write. Until then the engine can accept and ignore `viewId` (rule 30); the frontend never sends it (the corpus has none).
2. **A group with `NULL` and `''` of a text kept apart through the API**: the recordings show a TEXT written empty is stored NULL, and `company.tagline` is stored `''`; a record with an empty value in a field nobody left empty (rule 6) cannot be made without a write. How the reference's own writers decide between `''` and NULL is a write-path question (WP-050 notes).
3. **The calendar document**: from source only; a calendar view on a record page is not in the corpus. Its filter and time-zone input is settled (3.3, rule 9); its exact selection and ordering are not recorded.
4. **Time zones on workspace-member settings**: the frontend sends the user's time zone from the browser / settings; the server never reads a stored one (the same answer for five callers). A caller whose settings say another zone could not be compared without changing the setting (a write).
5. **Row-level permissions and sharing on groups**: not observed (needs a role change, as in `13`).
6. **Large groups**: no group above 1,800 rows and no answer above 7 KB with nodes were asked; the cost of a big group-by on the reference was not measured. The 50-group cut was seen on 599 and 1,200 groups only.
7. **The reference's hash order**: not derivable; it was stable for the same data in every repetition; nothing was learned about when it changes (after a write, a vacuum).
8. **A real pet or workflow object with several rows**, and the tie order inside a group with `orderByForRecords` on a non-unique field: not asked beyond the cases above.
9. **Aggregate field coverage**: every aggregate of 36 `eckProbe` fields and 26 `pet` fields was asked (one request per field); `opportunity`, `company`, `person` and `task` were asked in the full selection (all answered); the other 42 objects' aggregates were not asked.

---

## 10. What surprised me

1. **The reference does not validate group-by documents against its own schema.** A selection of a field that does not exist answers `null`, `{ opportunitiesGroupBy(groupBy: ...) }` with no sub-selection answers `[{}, {}, ...]`, `limit: 2147483648` and `limit: 1.5` pass an `Int`, `{ownerId: true}` passes a grouping input that does not declare it. An engine that validates strictly would answer differently from the reference to many documents.
2. **`hasNextPage` is `false` always.** The board lives on the 10-record rule instead (frontend), and `totalCount` per group is the only count.
3. **`groupByDimensionValues` is the raw database value**: a multi-select is the string `"{ONE,THREE}"`, an empty text saved through the API is `null` although the list says `""`, `amountMicros` is a string.
4. **`limit` is a number of groups and invalid values mean 50, silently; `offsetForRecords` is global.** A frontend that passes `limit: 5` for five columns asks for five groups, not five records.
5. **`ownerId` works though the schema never mentions it** (it is exactly what the frontend sends), and the board's relation grouping asks only for the "no value" group, so a regrouped board by Owner of this workspace is empty.
6. **`{owner: true}` and `{amount: true}` are a 500-class answer ("Data validation error.") inside an HTTP 200**; an aggregate on a morph-relation field fails the whole full-aggregate selection the same way.
7. **A wrong enum value in a filter leaks the workspace's schema name** (`workspace_1wgvd1injqtife6y4rvfbu3h5.opportunity_stage_enum`) in a `BAD_USER_INPUT`: an engine must decide whether to copy that sentence (rule 27 says what the reference does).
8. **The permission order differs from the list's**: an `orderBy` on an unreadable field that is not grouped is refused for everyone by the order check, so only `orderByForRecords` shows the field-level refusal.
9. **A grouped TABLE does not use group-by for its rows at all**: it is an ordinary list grouped in the browser; the corpus's `TasksGroupByRecords` is the Tasks board.
10. **The unnest warning of the source did not reproduce**: two unnesting groupings are accepted and neither unnests.

---

## 11. The tool

`eck/corpus/tools/groupby-observe.mjs --part <schema|frontend|dims|dates|relations|two|order|records|limits|filter|aggs|validate|relate|who|rest|index|twin> [--callers admin,member,guest,demo,key] [--key-file <file>] [--per-minute 55] [--only <id substring>] [--dry]`.
Reads only (`groupby-lib.mjs` `assertQuery` refuses a document that is not one `query` or anonymous selection, and the REST helper sends only GET); `--dry` prints what would be sent and signs nobody in; the pacing, the retry of load, the sign-in budget and the secret scrubbing are
`perm-lib.mjs`'s. The API key is read from its file inside the program and never printed. A recording is `{case, caller, title, tags, ok, digest, shape, request, response, [corpusComparison], [cursorsDecoded]}`.
Each part is one command, re-runnable (a case overwrites its own file). Leftovers on the reference: none (no row, no session, no setting).

The independent computations quoted above (the 32 date buckets recomputed with JavaScript `Intl` from a list read of the same rows, the five list-vs-group node comparisons, the page-by-page check of the board's records against an independent sort, the collation check through `tools/pg-collate.sh order`) were made by scratch scripts that are **not** in the repository; the recordings they read are.
