# The first native reads: what was measured (WP-036)

The gateway answers the stock frontend's list, count and single-record queries for `person` and `company` from
its own store (embedded SurrealDB), refuses by name what it cannot answer exactly, and forwards what is not a
record request. Everything below was run on 2026-11-19 against the reference (stock Twenty v2.59.3, seeded
demo workspace) and our copy of the same workspace (`import-data-2`, WP-041: 40,215 records, verified record
by record), with a debug build, on the development machine, through the SSH tunnel to the reference.

How to repeat it (the store is copied first; the verified import is never opened):

```
node eck/corpus/tools/native-replay.mjs --native-store <copy of the store dir>      # the oracle loop: the six operations
node eck/corpus/tools/probe-native.mjs --key-file <api key file> --store <store dir> # crafted questions, both servers
node eck/corpus/tools/bench-native.mjs  --key-file <api key file> --store <store dir> # timings
node eck/corpus/tools/screenshot-people.mjs --out <png> [--native-store <dir> --unserved forward]
```

Without `--native-store` the replay is the control: the gateway is the plain proxy, everything is forwarded,
and it reports `equal 354` (run before any native code). A control for the other direction: with
`--text-order code-point` (below) the same loop reports `different 5`, so the comparison does see a wrong answer.

## 1. The replay, per operation name

`native-replay.mjs`: 354 requests of the corpus carry one of the six operation names. Each is sent to the
reference and to the gateway (native serving on, `ECK_CRM_UNSERVED=refuse`). **`different` is the only
failure**; a refusal (`eck_unsupported`, HTTP 200, the message names the operator, argument or field) is counted.
Two runs in a row, identical:

| operation | requests | answered natively and equal | refused | different |
|---|--:|--:|--:|--:|
| FindManyPeople | 60 | 56 | 4 | 0 |
| FindManyCompanies | 49 | 35 | 14 | 0 |
| FindOnePerson | 34 | 20 | 14 | 0 |
| FindOneCompany | 11 | 3 | 8 | 0 |
| AggregatePeople | 175 | 175 | 0 | 0 |
| AggregateCompanies | 25 | 25 | 0 | 0 |
| **all six** | **354** | **314** | **40** | **0** |

Refused, by reason (the same in both runs):

| operation | requests | reason |
|---|--:|---|
| FindManyPeople | 2 | `orderBy` on the text field `name.firstName`: Postgres orders text by collation, this store by code point, and the two orders are not equal |
| FindManyPeople | 2 | `orderBy` on the text field `linkedinLink.primaryLinkUrl`: Postgres orders text by collation, this store by code point, and the two orders are not equal |
| FindManyCompanies | 12 | `orderBy` on the text field `name`: Postgres orders text by collation, this store by code point, and the two orders are not equal |
| FindManyCompanies | 2 | `orderBy` on the text field `domainName.primaryLinkUrl`: Postgres orders text by collation, this store by code point, and the two orders are not equal |
| FindOnePerson | 14 | `agentChatThreadTargets` of `person`: a to-many or morph relation (the reference gives its rows in no stated order) |
| FindOneCompany | 8 | `agentChatThreadTargets` of `company`: a to-many or morph relation (the reference gives its rows in no stated order) |

Before the aggregate fields (`countNotEmptyAddress`, `countUniqueValuesEmails`, `percentageEmptyPhones`,
`minCreatedAt`, 132 of the 354 requests) were served, the same loop, run twice, reported `equal 182,
unsupported 172, different 0`; they were then added and verified against the reference (section 5). Of the 40
refusals that remain, 16 are orderings by a text field (section 3) and 22 are record pages that select one-to-many
relations; none is a wrong answer. Every one of the 40 names its reason.

`ignore.toml` got three rules for cursors (`/data/*/edges/*/cursor`, `startCursor`, `endCursor`), each with its
reason. They never matched in the runs above: for the orders the corpus uses (`position`, then `id`) our codec
produces the very bytes the reference does; they matter for orderings by a date-time (the reference's cursor
holds Postgres' text of the timestamp), which the corpus does not sort by.

## 2. What had to be learnt from the reference

The package's documents did not say these; each was asked of the reference with a query of its own
(`probe-native.mjs` keeps the ones that are comparisons; the others are single questions, answers quoted).

- **Default order and tie-break.** No `orderBy`: ascending by `id` (a UUID, so bytewise = the order of its
  lower-case text). With an `orderBy`, `{id: AscNullsLast}` is appended unless the list already orders by `id`
  (probes: ordering by `id` in all four placements equals).
- **What `totalCount` counts.** Every record the filter selects (soft-deleted ones left out unless the filter
  names `deletedAt`), whatever `first` and `offset` say; `offset` past the end gives `edges: []`,
  `startCursor` / `endCursor` null, `totalCount` unchanged. `first` above 200 is answered with 200 silently,
  no `first` is 200 (`QUERY_MAX_RECORDS`); `first: 0` answers `edges: []` with `hasNextPage: true` (refused here),
  `first: -1` is `BAD_USER_INPUT`, `offset: -1` an `INTERNAL_SERVER_ERROR` (both refused here).
- **Null in filters.** Equal to the reference in every probe (180 filter cases equal, none different once the
  two items below were fixed): `neq` of a value includes the nulls (`f != :p OR f IS NULL`); `not` of a comparison
  does **not** (`NOT (f = 'a')` is unknown for a null), so the pair "true where TRUE / true where FALSE" of
  `crm-core::filter` is needed: SurrealDB says `NULL < 2` is true and `NOT (NULL = 'a')` is true; `lt` / `lte` and
  `not` are the places this shows. `is NULL` on a text also matches `''`; `eq ''` matches the nulls, `neq ''`
  leaves them out; `in` takes no widening. A text never holds `''` in the reference's rows (Postgres keeps NULL),
  and `present` shows null as `''`.
- **`ilike` / `like`.** Case-insensitive for ASCII; `%` and `%%` match every non-null text and no null;
  `ilike ''` matches the nulls; **`_` is a wildcard** (`%_%` selected all 1,200 people) and `\` escapes, so a
  pattern with `_`, `\` or an inner `%` is refused here. A pattern with text outside ASCII is refused (Postgres'
  case folding was not shown equal to Rust's). The forms served: literal text with a `%` at either end, both or neither.
- **Empty conditions.** `and: []`, `or: []`, `or: [{}]`, `and: [{}]`, `not: {}` restrict nothing (1,200);
  `or: [{}, X]` selects what `X` selects: an empty condition is dropped. `and` / `or` given an object instead of
  a list fail on the reference (`value.map is not a function`, `INTERNAL_SERVER_ERROR`) - the package's
  documents said "an array or an object" (`upstream/02`); refused here.
- **Operands.** `eq: null` selects nothing (0, not an error; refused here); `is: null` is an error ("Expected
  NULL or NOT_NULL"); `in: []` is an error; a malformed UUID is `BAD_USER_INPUT` (`Invalid UUID value 'nope' for
  field "id"`); a date-time with microseconds or an offset is `BAD_USER_INPUT` ("Expected format:
  'YYYY-MM-DDTHH:mm:ssZ'"); seconds and 1-3 fractional digits are accepted and compared at the millisecond
  (`eq .453Z` matches a column holding `.453582`; `gt .453Z` does not).
- **Shape of an empty relation.** A many-to-one relation with no target is `company: null` and `companyId: null`.
  The composites show their null parts as the empty forms (`""`, `[]`) through `present`, `createdBy.context`
  as `null`, `avatarFile` as `null`. `__typename`: `Person`, `PersonConnection`, `PersonEdge`, `PageInfo`,
  and for a composite the PascalCase of its type (`FullName`, `Links`, `Emails`, `Phones`, `Actor`, `Address`,
  `Currency`). Introspection gives the names of the objects below `context`, `secondaryLinks` and
  `additionalPhones` (`ActorContext`, `SecondaryLink`, `AdditionalPhone`) but no seeded record has one, so a
  `__typename` there is refused when there is an object to name.
- **Single record.** A find-one that finds nothing answers `data.person: null` and the error
  `{"message":"Record not found","extensions":{"subCode":"RECORD_NOT_FOUND","userFriendlyMessage":"This record
  does not exist or has been deleted.","code":"NOT_FOUND"}}` (served, `crm-exec`: unit-tested; the live
  answer is the same text); no filter is `BAD_USER_INPUT` "Missing filter argument" (refused). The reference
  gives no order for a find-one that matches several records, so that is refused.
- **`edges` without `node`** (`{ people { edges { cursor } } }`) is an `INTERNAL_SERVER_ERROR` on the
  reference ("Cannot read properties of undefined (reading 'id')"); refused here.
- **Aliases.** Below the root they collapse onto the field name in the reference; refused here, not guessed.
- **A to-one relation's target** is loaded `withDeleted` in upstream's code, and then answered `null` - with the join column `null`
  too - when it is soft-deleted. (WP-049 asked the reference: a timeline activity of a deleted `eckProbe` has `targetEckProbe: null` and
  `targetEckProbeId: null`. This note said the deleted target was answered, and so did the executor; `to-many-relations.md`, rule 6.)
- **Aggregate fields.** `countNotEmpty` and friends read a fixed list of a composite's parts
  (`getSubfieldsForAggregateOperation`), a row is empty when `NULLIF(CONCAT(parts), '')` is null, no row at all
  gives `null`, a percentage is a number without a fraction when whole (`0`, not `0.0`), `minCreatedAt` is the
  date-time at the millisecond (section 5).

## 3. The text-order finding

**Postgres orders these texts by a locale collation; SurrealDB by code point; the two differ on the seeded
data, so ordering by a text field is refused.** Evidence, two ways:

- Asked of the reference: all 599 companies ordered by `name` (`AscNullsLast`). The order begins `2020`,
  `[24]7.ai`, `3Pillar Global`, `6sense`, `Accolite Digital`, `AccountantsWorld`, `Accruent`, `Acquia`,
  `ACS Technologies`, `ActiveCampaign`, `ACTIVE Network`, `ACV Auctions`, `Addepar`, ... `Agora`, `airSlate`,
  `Airtable`. By code point it would be `2020`, `3Pillar Global`, `6sense`, `ACS Technologies`,
  `ACTIVE Network`, `ACV Auctions`, ... (`[` is 0x5B, after the digits; capitals before lower case). The
  first pair that differs is at position 1: the reference has `[24]7.ai`, code point has `3Pillar Global`.
  What Postgres evidently does: punctuation and spaces are ignored at the first level (`[24]7.ai` sorts as
  `247ai`, `Accolite Digital` before `AccountantsWorld`), case is ignored at the first level (`airSlate` among
  the `Ai...`, `ACS` among the `Ac...`), and a tie is broken lower case first (`ActiveCampaign` before
  `ACTIVE Network`). That is glibc's `en_US.UTF-8`-style collation.
- Through the gateway: `native-replay.mjs --text-order code-point` (`ECK_CRM_TEXT_ORDER=code-point`, a switch that
  exists to measure this and logs a warning at start-up) serves the text orderings by code point. Of the 109
  `FindManyPeople` / `FindManyCompanies` requests, **5 differ** (all five are companies sorted by `name` or
  `domainName.primaryLinkUrl`, or the relation picker's `name` ilike with `orderBy name`; e.g. `02-table-views.jsonl#120`,
  `edges/1/node/name`: reference `"[24]7.ai"`, ours `"3Pillar Global"`); the 4 requests sorting *people* by
  name or by Linkedin happen to come out equal under code point, because every seeded person name is plain
  capitalised ASCII. That is luck of the data, not a property, and it is not relied on: the default,
  `ECK_CRM_TEXT_ORDER=refuse`, refuses every ordering by a text field, by name, and so does a text `gt` / `gte` /
  `lt` / `lte` filter.

What would end the refusal: an implementation of the collation (not attempted), or a database whose text
order is the reference's (a SurrealDB collation on the field, not tried).

## 4. Timings

`bench-native.mjs`, median of 15 runs, milliseconds, minimum and maximum in brackets. The reference is asked
with the API key through the tunnel to the reference server; the gateway is a **debug build** on this machine,
which other builds were using at the time, with the store opened from a copy on disk.

```
median of 15 runs, milliseconds (min-max in brackets)
request                                                               reference           native
FindManyPeople, first page (limit 60, by position)                 130 [91-187]   758 [475-1584]
FindManyPeople, a scrolled window (limit 60, offset 600)           134 [99-164]   510 [374-1063]
AggregatePeople, no filter (totalCount)                             67 [49-112]    348 [142-461]
AggregatePeople, ilike on both name parts                            50 [42-70]    211 [173-337]
```

The native page costs a scan and a sort of the 1,200 people (no index: indexes are out of scope for this
package, ARCHITECTURE section 8 puts the first at about 5,000 records) and, in a debug build, about 60 us a row
for the shaping. The count is a scan. These are not release figures, and the reference's include its tunnel.

## 5. Crafted questions, and the aggregate fields

The aggregate fields (`crm-core::aggregate`, executed in `crm-exec`) follow upstream's `process-aggregate.helper`:
a row is empty when every column of the field is null (a composite's columns are the fixed list of
`getSubfieldsForAggregateOperation`), `count(*) = 0` gives `null` for all of them, `countUniqueValues` counts the
distinct values of a one-column field (a field of several columns is refused: the reference counts distinct
concatenations), `min` / `max` serve date-time fields. Fields Postgres holds as `{}` or `[]` (lists, JSON) are
refused: Postgres counts those as values, this store holds none. The 184 aggregate probes include a filter that
selects no row, one that selects every row with a value, and the same fields over companies.


`probe-native.mjs` puts the same crafted request to the reference and to the gateway and compares the answers
(cursors left out). Results at the end of the work:

| group | equal | refused (by name) | different |
|---|--:|--:|--:|
| filters (operators, null, empty, ilike / like forms, date-time windows, ids, relation ids, composites, `not`, `and`, `or`) | 180 | 34 | 0 |
| orders (four placements on numbers, dates, ids, a relation id; text; shapes of `orderBy`) | 33 | 10 | 0 |
| paging (`first` 0 / 1 / 200 / 201 / 1000 / null, `offset` up to past the end) | 15 | 3 | 0 |
| selection and shape (composites, actors, relations, files, aliases, root forms, find-one cases) | 23 | 9 | 0 |
| aggregates (the corpus's four and the whole family, over five filters including one with no rows) | 184 | 36 | 0 |
| **all** | **435** | **92** | **0** |

The refusals in these groups are the ones listed in section 7 (text collation, `_` / `\` / non-ASCII patterns,
operators and field kinds not served, a to-many relation, `first: 0`, negative `offset`, and so on).

The two probe findings that were wrong in the first draft and are fixed: `and` / `or` given as an object (the
reference fails; we answered), and `edges` selected without `node` (the reference fails; we answered with empty
edges). Every other probe case was equal or refused by name.

## 6. Where the package was wrong or silent

- `eck_unsupported` was specified as HTTP 200 with a GraphQL error, while `crm-difftest` knew only the 501 form
  with an `eck_unsupported` key; the tester now counts both (and has `--operations` and a per-operation table).
- "the aggregate the frontend uses for counts (a connection selecting only `totalCount`)": the table's footer asks
  four more kinds in 132 of the 354 requests (`countUniqueValuesEmails`, `percentageEmptyPhones`, `minCreatedAt`,
  `countNotEmptyAddress`), and they are what the People table shows under its columns. They are served (section 5).
- The record page's `FindOne` selects one-to-many relations of every kind (`agentChatThreadTargets`, `people`,
  `noteTargets`, ...), whose order the reference does not state (`upstream/02`: "with no orderBy, row order is
  unspecified"). They are refused, so the record pages fall back to the reference only with `ECK_CRM_UNSERVED=forward`.
- The tester's `--b-header host=...` trick (WP-007) is still needed; the gateway forwards `Host` unchanged.
- `Cargo.toml` of `crm-gateway` now depends on the store, which pulls in `rkyv`; a test of WP-002 compared a
  `SocketAddr` with an un-annotated `parse()` and stopped compiling (an ambiguous `PartialEq`); annotated.

## 7. What is served, in plain words, and what is not

Served natively for `person` and `company` (`eck/compat/capabilities.toml`): the list (`people`, `companies`)
with `filter`, `orderBy`, `first` and `offset`; the count; one record by a filter on its id; the aggregate fields
of section 5; the fields, composites and many-to-one relations the corpus selects, in the order selected,
with `__typename`. Refused by name: an ordering or comparison by a text field (collation), `after` / `before` /
`last`, `ilike` / `like` patterns with `_`, `\` or an inner `%` or non-ASCII text, `startsWith` / `endsWith`,
filters on selects, multi-selects, lists and JSON, a to-many or morph relation in a selection, a relation inside
a relation, aliases and fragments below the root, other aggregates (`sum`, `avg`, numeric `min` / `max`,
`countTrue`), and every write. Records of other objects, group-by, search and the record page's tabs are not
served (out of scope); with `ECK_CRM_UNSERVED=forward` they go to the reference.
