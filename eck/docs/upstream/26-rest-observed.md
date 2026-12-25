# 26. The REST API as v2.74.0 answers it: the reads

Recorded on the read clone (3590) on 2026-12-25 with `corpus/tools/rest-observe.mjs`; the questions are `corpus/tools/rest-cases.mjs`, the answers
`contract/v2.74.0/rest/<caller>.jsonl` (2,910 answers: the Admin key 1,455, a session of each role 224 to 402, no credential 13, a bad one 13). A body over
60,000 characters is kept as its length and SHA-256, file links have lost their token. Only reads and sign-ins were sent; there is one key, of the role Admin
(making another would be a write), so the other roles were asked with sessions. A rule below names its case; what was only read in the source says so.

## 1. The credential comes first

* `/rest` and `/rest/` have no route and no check: 404 `{"message":"Cannot GET /rest","error":"Not Found","statusCode":404}` (`credential.root`); a query is part of the sentence
  (`Cannot GET /rest/?x=1`).
* Every other path, known or not, is refused before anything of it is read (`credential.*`), with `Content-Type: application/json` (no charset):
  none: 403 `{"statusCode":403,"messages":["Missing authentication token"],"error":"FORBIDDEN_EXCEPTION"}`;
  a bearer that is no token: 401 `{"statusCode":401,"messages":["Token invalid."],"error":"UNAUTHENTICATED"}`.
  An access token past its 30 minutes: the same with `Token has expired.` (seen by the twin, not in the recordings).
* A session's token works as a bearer the way it does on `/graphql`.

## 2. Three error envelopes

| where | body |
| --- | --- |
| records, and everything the global filter sees | `{"statusCode","error","messages":[..]}`; `error` is the class name (`BadRequestException`, `NotFoundException`, `UserInputError`, `InternalServerErrorException`) |
| the same, for an exception with a code of its own | `error` is `"Error"` and there is a fourth key `code` (`PERMISSION_DENIED`, `VIEW_NOT_FOUND`, `PAGE_LAYOUT_NOT_FOUND`, `FRONT_COMPONENT_NOT_FOUND`, ...) |
| Nest's own exceptions of the metadata controllers | `{"message","error":"Bad Request","statusCode"}` |

`/rest/metadata/webhooks` and `/rest/metadata/apiKeys` word the same pagination errors in the first form, the other metadata lists in the third.

## 3. Paths of the records (`path.*`)

* `/rest/<plural>` a list, `/rest/<plural>/<uuid>` one record, `/rest/<plural>/groupBy` groups, `POST /rest/<plural>/duplicates` (a read). `GET /rest/batch/<plural>`,
  `/rest/<plural>/duplicates` and `/rest/<plural>/merge` are lists too. Empty segments do not count (`//companies`, `/companies/`).
* The path is not percent-decoded (`/comp%61nies` is an unknown object). A name is matched exactly: a singular name says `object 'company' not found. Did you mean
  'companies'?`, any other `object 'nothing' not found. eg: companies`, 400.
* A second segment that is no UUID of version 1 to 8 with the right variant: `'abc' is not a valid UUID`, before the object is looked at. More than two segments:
  `Query path '..' invalid. Valid examples: /rest/companies/id or /rest/companies or /rest/batch/companies`.
* A missing record: 404 `NotFoundException`, `Record not found`; a soft-deleted one is missing too. An id in upper case finds the record.

## 4. Arguments of a list

The query string is node's `querystring`: `+` is a space, a name given twice is a list, `limit[]` is a parameter called `limit[]` and means nothing. An unknown
parameter is ignored. The order of the checks: path, `depth`, `limit`, `order_by`, `filter`, `fields` (its form), object, `fields` (its names), then the query runner:
filter names and values, ordering names (`order-of-errors.*`).

| parameter | rule |
| --- | --- |
| `limit` | 60 when absent or empty; more than 200 is 200; `0` is an empty page with the count and `hasNextPage: true`; JavaScript's `Number` reads it (`0x2`, `2e0`, blanks); otherwise `limit 'x' is invalid. Should be an integer` |
| `depth` | 0 (also when absent or empty) or 1; anything else `'depth=2' parameter invalid. Allowed values are 0, 1`. There is no depth 2 |
| `order_by` | `field[Direction],field2`; the direction is `AscNullsFirst` when absent; parts (`address.addressCity`) and to-one relations (`accountOwner.name.firstName`) with dots; blanks belong to the name; given twice it is ignored |
| `filter` | `field[operator]:value`, joined with `and(..)`, `or(..)`, `not(..)` (one condition), a bare list is an `and`; operators `eq neq in containsAny is gt gte lt lte startsWith endsWith like ilike`; which of them a type takes is the GraphQL rule and its message; `is` takes `NULL` or `NOT_NULL`, unquoted; given twice it is ignored |
| `fields` | field names, commas, blanks trimmed; `id` is always added; a relation by its own name (`accountOwner`, not `accountOwnerId`); a part is no field; unknown or unreadable: `'fields' parameter invalid. Unknown or unreadable fields on 'company': nope` |
| `starting_after`, `ending_before` | the cursors of `pageInfo`, the same as GraphQL's; not both; an empty `starting_after` is none, an empty `ending_before` **turns the page around** (the last records) |
| `view_id` | the filters of a view on top; `View x not found for company` |

`containsAny` on a `SELECT`, `RATING` or the source of an actor is accepted by the validation and fails in Postgres: 500 `InternalServerErrorException`, `Data validation error.`

## 5. The answer

* A list: `{"data":{"companies":[..]},"totalCount":599,"pageInfo":{..}}`. One: `{"data":{"company":{..}}}`. Records are plain objects, no `edges`.
* Without `fields` a record shows every field its caller may read, `searchVector` included, a to-one relation as `<name>Id`; one-to-many relations are left out at
  depth 0. At depth 1 each relation is there with the fields of its records (60 at most and in no stated order, both from the source), except `timelineActivities`, which is left
  out silently even when named, and relations to objects the caller may not read.
* A field the caller may not read is left out of the default answer; named in `fields` it is unknown (400), in a filter, an ordering or a group it is 403.
* JSON parts come as stored: `context: {}`, no key that is not there (GraphQL shows `null` for them).
* The order without `order_by` is by `id`.
* The order of a record's keys is the order of the object's fields in the server's cache; it is not compared.

## 6. Groups

`group_by`, `aggregate`, `order_by`, `order_by_for_records` are JSON text here. The answer is a bare list, `[{"groupByDimensionValues":["Austin"],"totalCount":"22"}]`. Counts, sums of
amounts, means and percentages are **texts** (GraphQL: numbers). `limit=0` is not an empty answer but the default number of groups. A date dimension by day, week, month,
quarter or year needs a `timeZone`. Without `aggregate` nothing is counted. `include_records_sample=true` adds `records` to each group; how many at most was not observed. An unknown name in
`order_by` is `UserInputError`, 400. A system field is no dimension: `Field "locale" is not supported in groupBy`, 400, but for `createdAt`, `updatedAt`, `createdBy` and `updatedBy`;
the same for a one-to-many relation, whatever the definition. A field a morph relation stands for (`targetPerson`) is a relation like another: `{"id":true}` groups, `true` is the 500
`Data validation error.`; the relation's own name (`target`) is `Unidentified field in groupBy: target`. A nested field follows the rule for itself:
`Nested field "avatarUrl" is not supported in groupBy`. All of this is the same on GraphQL.

## 7. Where REST and GraphQL differ

The GraphQL column is what the earlier observations (documents 01 to 25) and the ported source say; it was not asked again for this document.

| | REST | GraphQL |
| --- | --- | --- |
| page size | 60, at most 200 | 60 or more by `first`, the same maximum |
| relations | `depth`, two levels in all | the selection |
| names | snake case for parameters, `<name>Id` for a to-one | the schema's |
| JSON parts, group aggregates | as stored, texts | typed |
| page size 0 | an empty page | not looked at here |
| system objects closed to the API, permission, filter and ordering errors | the same rules and sentences, 403 / 400 with the envelope | `errors[]` |

## 8. The other routes

* `/rest/metadata/{objects,fields,views,viewFields,viewFilters,viewFilterGroups,viewGroups,viewSorts,pageLayouts,webhooks,apiKeys}`: pages of `limit`, `starting_after`, `ending_before`
  (plain ids, not encoded). `objects` and `fields` wrap (`{"data":{"objects":[..]}}`, newest id first), the others answer `{"data":[..],"pageInfo","totalCount"}` and one entity
  without an envelope. The order of those lists is no function of the rows: `viewFilters` and `viewSorts` came by id, `views`, `viewFields` and `viewGroups` by nothing the rows hold. `views` takes `objectMetadataId`, the children `viewId`. `pageLayoutTabs` and `pageLayoutWidgets` need their parent (`Page layout ID is required`).
  A cursor of a row that is not there gives an empty page, for `objects` and `fields` the rows after that id.
* Every role reads objects, fields, views and page layouts; `webhooks` and `apiKeys` need the settings permission: 403 for Member, Guest and Impersonate-only. A missing webhook or key is 200 with an
  empty body.
* The language: with the API key and `x-locale: de-DE` or `fr-FR`, `/rest/metadata/objects`, `fields`, `views` and `pageLayouts` answer translated names and labels.
  `/rest/metadata/apiKeys`, `/rest/companies` and the errors tried (a bad filter, a bad limit, a group-by over `id`, an unknown object, an unknown id) are byte for byte the same.
  Not observed: a session whose member has another locale.
* `/rest/open-api/core` (1,155,165 characters for this workspace) and `/rest/open-api/metadata` (77,200): for Guest the first is as long as for the Admin key and not the same text; why was not looked into.
* `/rest/webhooks`, `/rest/apiKeys` (bare lists), `/rest/front-components/..`, `/rest/front-component-shared-dependencies/..`, `/rest/sdk-client/..`, `/rest/ai-front-components/drafts/..` have controllers of their own.
