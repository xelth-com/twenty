# Upstream facts 08 - field types, observed on the reference

Observed on 2026-11-18 against the reference stack, stock Twenty v2.59.3 (official image, seeded with upstream's development seed, workspace `Apple`), by `eck/contract/v2.59.3/field-types/probe.mjs` (WP-008). Every statement below is a request that was sent and an answer that came back; the pair is the numbered JSON file named beside it (`NNN-*.json` in `eck/contract/v2.59.3/field-types/`). The source tree is v2.60.0; nothing here is read from it except where a section says so. Re-run the script after an upstream merge that touches record writes or field types; a stale line here is worse than a missing one.

Scope: what the record API (GraphQL `/graphql`, REST `/rest`) takes in and gives out. What is stored in Postgres is not in this file; the supervisor reads the same rows from Postgres separately (record ids are in `record-ids.json` beside the script).

## 1. How the probe ran

- The metadata API (`/metadata`) created the custom object `eckProbe` / `eckProbes` (`003-createOneObject-eckProbe.json`) and one field per type (`004`-`029`). Its table is `_eckProbe` (the name appears in constraint errors, `162`, `151`).
- Records were created, read, updated, filtered, soft-deleted, restored and destroyed through GraphQL, with REST used for reads. About 300 requests; the API key allows 100 per 60 s, so the script paces itself.
- A GraphQL error comes back as HTTP **200** with an `errors` array and `data: null`. Validation refusals carry `extensions.code = BAD_USER_INPUT` (`subCode INVALID_ARGS_DATA`); a missing record is `NOT_FOUND`; a server fault is `INTERNAL_SERVER_ERROR`. REST answers 400 / 404 for the same causes (`283-filter-rest-eq-us`, `290-life-6-rest-get-after-delete`).
- The metadata API briefly refuses a schema change with "N deferred schema operation(s) are still running" while an earlier one is applied; the script waits and asks again (`retriesOnDeferredSchemaOperation` in the file). The record API is unavailable for a new object until the schema work is done.

## 2. What the object received, and what the metadata API refused

Created on request: `fText`, `fNumber`, `fBoolean`, `fDate`, `fDateTime`, `fSelect`, `fMultiSelect`, `fRating`, `fCurrency`, `fEmails`, `fPhones`, `fLinks`, `fAddress`, `fFullName`, `fArray`, `fRawJson`, `fRichText`, `fFiles`, `fUuid`, `fActor`, `fRelation`, `fMorphRelation`.

Refused (recorded, not worked around):

| Type | Answer | File |
|---|---|---|
| `NUMERIC` | `Field type NUMERIC is not supported for field creation. Use NUMBER instead.` So no NUMERIC edge cases exist on a custom object. | `007` |
| `POSITION` | `Field type POSITION must be named "position"` and `must be a system field` | `026` |
| `TS_VECTOR` | `TS Vector is not supported for field creation` | `027` |
| `FILES` without settings | `maxNumberOfValues must be defined in settings and be a number greater than 0 and less than or equal to 60`. Created with `settings {maxNumberOfValues: 5}` (`023`). | `004` |

Received without being asked (`030-metadata-fields-eckProbe-after.json`): `id` (UUID, system, default `uuid`), `name` (TEXT, nullable, the label identifier), `createdAt` and `updatedAt` (DATE_TIME, not nullable, default `now`), `deletedAt` (DATE_TIME, nullable), `position` (POSITION, not nullable, default 0), `createdBy` and `updatedBy` (ACTOR, not nullable, default `{name:'', source:'MANUAL'}`), `searchVector` (TS_VECTOR, system), and the standard one-to-many relations `timelineActivities`, `attachments`, `noteTargets`, `taskTargets`, `agentChatThreadTargets`. Two more got a default the request did not carry: `fActor` has default `{name:'System', source:'MANUAL', context:null, workspaceMemberId:null}`, and `fFiles` has the settings given.

The relation fields:
- `fRelation` (MANY_TO_ONE to `company`) has `settings {onDelete: SET_NULL, relationType: MANY_TO_ONE, joinColumnName: "fRelationId"}`.
- `fMorphRelation` (MORPH_RELATION) has `joinColumnName` `fMorphRelationCompanyId` and appears in the record API as `fMorphRelationCompany` / `fMorphRelationCompanyId`.
- **The change to the seeded `company` object** (`031-metadata-fields-company-after.json`): two inverse ONE_TO_MANY relation fields appeared on `company`, named `eckprobes` (target field `fRelation`) and `eckprobesmorphcompany` (target field `fMorphRelation`). Names are lower-cased from the labels given. They disappear with the object.

Record schema introspected after creation: `306-introspect-record-schema.json`. Notes from it: NUMBER is `Float`, DATE is `Date`, DATE_TIME is `DateTime`, CURRENCY `amountMicros` is `BigFloat`, SELECT / MULTI_SELECT / RATING are per-field enums, POSITION is a `Position` scalar, TS_VECTOR is `TSVector`, FILES is `[FileObject]` out and `[FileItemInput]` in, a relation is an id (`fRelationId`) plus an object (`fRelation`) whose input is `{connect, create, disconnect}`.

## 3. The table

Notation: "GraphQL answer" is what `createEckProbe` returned, selecting every field and every part of every composite; REST and find-one / find-many returned the same values (differences in section 4). `unset` is `createEckProbe(data: {})` (`041`); `null` is an explicit `null` for that field alone (`create-null-<field>`, `065`-`079` region); `empty` is the empty form(s) (`create-empty-<field>-<n>`, one file per variant); `typical` is `042`. All values below are JSON as the API answered.

| Field type (field) | GraphQL input type | unset | null | empty | typical | null accepted | Invalid value is answered with |
|---|---|---|---|---|---|---|---|
| TEXT (`fText`, and `name`) | `String` | `""` | accepted, reads `""` | `""` -> `""` | `"hello"` | yes | number `123` refused: `Invalid string value 123 for text field "fText"` (`154`) |
| NUMBER (`fNumber`) | `Float` | `null` | accepted, `null` | `""` refused: `Invalid number value '' ...` (`083`) | `42.5` | yes | string `"7"` refused (`138`) |
| NUMERIC | - | - | - | - | - | - | field cannot be created (`007`) |
| BOOLEAN (`fBoolean`) | `Boolean` | `null` | accepted, `null` | `""` refused | `true` | yes | `"true"` and `1` refused (`152`, `153`) |
| DATE (`fDate`) | `Date` | `null` | accepted, `null` | `""` refused: `Expected format: 'YYYY-MM-DD'` | `"2024-05-01"` | yes | a date-time with offset refused (`127`); `2024-05-01T12:00:00Z` accepted and answered `"2024-05-01"` |
| DATE_TIME (`fDateTime`) | `DateTime` | `null` | accepted, `null` | `""` refused: `Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` | `"2024-05-01T12:00:00.000Z"` | yes | see section 6 |
| SELECT (`fSelect`) | `EckProbeFSelectEnum` (ONE, TWO, THREE) | `null` | accepted, `null` | `""` refused: `Valid values are: ONE, TWO, THREE` | `"TWO"` | yes | `"FOUR"` refused (`143`) |
| MULTI_SELECT (`fMultiSelect`) | `[EckProbeFMultiSelectEnum]` | `[]` | accepted, `[]` | `[]` -> `[]` | `["ONE","THREE"]` | yes | `["ONE","FOUR"]` refused |
| RATING (`fRating`) | `EckProbeFRatingEnum` (RATING_1..5) | `null` | accepted, `null` | `""` refused | `"RATING_4"` | yes | `"RATING_9"` refused |
| CURRENCY (`fCurrency`) | `CurrencyCreateInput {amountMicros: BigFloat, currencyCode: String}` | `{"amountMicros":null,"currencyCode":null}` | accepted, same as unset | `{}`, all parts `null`, `currencyCode ""` -> same as unset | `{"amountMicros":1234560000,"currencyCode":"EUR"}` | yes | `"ZZZ"`, `"eur"`, `"EUROS"` all refused: `Invalid currency code` (`146`-`148`) |
| EMAILS (`fEmails`) | `EmailsCreateInput {primaryEmail, additionalEmails}` | `{"primaryEmail":"","additionalEmails":[]}` | accepted, same | `{}`, all `""`/`[]`, all `null` -> same | `{"primaryEmail":"ada@example.com","additionalEmails":["b@example.com","c@example.com"]}` | yes | `"not an email"` refused (`158`) |
| PHONES (`fPhones`) | `PhonesCreateInput {primaryPhoneNumber, primaryPhoneCountryCode, primaryPhoneCallingCode, additionalPhones: [{number, callingCode, countryCode}]}` | `{"primaryPhoneNumber":"","primaryPhoneCountryCode":"","primaryPhoneCallingCode":"","additionalPhones":[]}` | accepted, same | all variants -> same as unset | `{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+49","additionalPhones":[{"number":"1234567","callingCode":"+49","countryCode":"DE"}]}` | yes | a number that is not valid for the stored country refused: `Provided phone number is invalid 999` (`203`). A calling code without `+` (`"49"`) is stored as given (`160`). |
| LINKS (`fLinks`) | `LinksCreateInput {primaryLinkLabel, primaryLinkUrl, secondaryLinks: [{label, url}]}` | `{"primaryLinkLabel":"","primaryLinkUrl":"","secondaryLinks":[]}` | accepted, same | all variants -> same | `{"primaryLinkLabel":"Home","primaryLinkUrl":"https://example.com","secondaryLinks":[{"label":"Docs","url":"https://example.com/docs"},{"label":"Blog","url":"https://example.com/blog"}]}` | yes | `"not a url"` refused: `The URL of the link is not valid`, subCode `INVALID_URL` (`159`) |
| ADDRESS (`fAddress`) | `AddressCreateInput {addressStreet1, addressStreet2, addressCity, addressPostcode, addressState, addressCountry, addressLat, addressLng}` | text parts `""`, `addressLat` / `addressLng` `null` | accepted, same | all variants -> same | `addressStreet1 "Unter den Linden 1"`, ..., `addressLat 52.517`, `addressLng 13.3889` (numbers) | yes | - |
| FULL_NAME (`fFullName`) | `FullNameCreateInput {firstName, lastName}` | `{"firstName":"","lastName":""}` | accepted, same | all variants -> same | `{"firstName":"Ada","lastName":"Lovelace"}` | yes | - |
| ARRAY (`fArray`) | `[String]` | `[]` | accepted, `[]` | `[]` -> `[]` | `["a","b","c"]` | yes | the scalar `"a"` is coerced to `["a"]` by GraphQL (`155`) |
| RAW_JSON (`fRawJson`) | `JSON` | `null` | accepted, `null` | `{}` -> `null`; `[]` -> `null`; `""` refused: `Invalid object value ''` | `{"a":1,"b":{"c":[1,2]}}` | yes | a string or a number refused (`156`); an array is accepted as a value (`210`) |
| RICH_TEXT (`fRichText`) | `RichTextCreateInput {markdown, tiptap}` | `{"markdown":"","tiptap":null}` | **server error** `INTERNAL_SERVER_ERROR: Cannot destructure property 'tiptap' of ... as it is null` on create and on update (`064`, `247`) | `{}`, both `""`, both `null` -> same as unset | input `{markdown:"# Title"}` answered with `markdown "# Title"` **and a generated `tiptap`** (a JSON string of a ProseMirror document) | no (500) | - |
| FILES (`fFiles`) | `[FileItemInput {fileId, label}]` | `null` | accepted, `null` | `[]` -> `null` | `[{"label":"probe.txt","fileId":"<uuid>","extension":".txt","url":"<signed url>"}]` | yes | the file must exist (uploaded through `createFileUpload` / PUT / `completeFileUpload` on `/metadata`, `035`-`040`): otherwise `File not found: <id>`; a file already attached to a record is refused: `already associated with a permanent files field` |
| UUID (`fUuid`) | `UUID` | `null` | accepted, `null` | `""` refused: `Invalid UUID value ''` | `"22222222-2222-4222-8222-222222222222"` | yes | `"not-a-uuid"` refused (`149`) |
| ACTOR (`fActor`) | `ActorCreateInput {source: ActorSourceEnum!, context: {provider}}` | `{"source":"MANUAL","workspaceMemberId":null,"name":"System","context":null}` (the field default) | accepted, same as unset | `{}` and `{source:"MANUAL"}` -> same as unset | `{source:"IMPORT", context:{provider:"probe"}}` answered `{"source":"IMPORT","workspaceMemberId":null,"name":"System","context":{"provider":"probe","applicationId":null,"workflowId":null}}`; `name` is not taken from the input | yes (ignored) | - |
| POSITION (`position`, system) | `Position` | `0` for the first record; every later record without one got **the lowest existing position minus 1** (`-1`, `-2`, ...) | refused: `Invalid position value null` (`072`) | - | `10` kept; `3.25` kept (`132`) | no | - |
| RELATION (`fRelation` / `fRelationId`) | `fRelationId: ID` and `fRelation: CompanyRelationInput {connect, create, disconnect}` | both `null` | `fRelationId: null` accepted (`null`); `fRelation: null` refused: `Relation "fRelation" requires create, connect, or disconnect operation` (`069`) | `fRelationId ""` refused; `fRelation {}` refused (same message) | `fRelationId` = a company id; `fRelation { id }` answers the same id | `fRelationId` yes, `fRelation` no | `"not-a-uuid"` refused; a well-formed id of no company refused by Postgres: `violates foreign key constraint "FK_..."` (`151`) |
| MORPH_RELATION (`fMorphRelationCompany` / `fMorphRelationCompanyId`) | same shape as the relation, to `Company` | both `null` | as RELATION | as RELATION | as RELATION | as RELATION | as RELATION |
| TS_VECTOR (`searchVector`, system) | `TSVector` | `""` | writes refused: `searchVector TS_VECTOR-typed field does not support write operations` (`078`) | - | `"'typical':1"` (built from `name` and the other text; the `name` of the unset record gives `""`) | no | - |
| `id` | `ID` | generated | refused by Postgres: not-null violation (`079`) | - | a client-supplied id is kept (`44444444-...`); the same id again refused: `A duplicate entry was detected: unique constraint _eckProbe._eckProbe_pkey was violated` (`162`); with `upsert: true` the same id **updates** the existing record (`163`) | no | - |
| `createdAt`, `updatedAt` | `DateTime` | server time, `2026-11-18T19:47:28.731Z` form (ISO 8601, milliseconds, `Z`) | refused: not-null violation (`073`) | - | a client-supplied `createdAt` is **kept** (`2024-05-01T12:00:00.123456Z` became `"2024-05-01T12:00:00.123Z"`, `131`); `updatedAt` stayed server time | no | - |
| `createdBy`, `updatedBy` | `ActorCreateInput` | `{source:"API", workspaceMemberId:null, name:"<api key name>", context:{...}}` | accepted, ignored: the server value wins | - | - | yes (ignored) | - |
| `deletedAt` | `DateTime` | `null` | accepted, `null` | - | - | yes | - |

### What `null` does, in one line per group

- Scalars (`NUMBER`, `BOOLEAN`, `DATE`, `DATE_TIME`, `SELECT`, `RATING`, `UUID`, `FILES`, `RAW_JSON`, relation ids): `null` is accepted and reads back `null`.
- `TEXT`, `ARRAY`, `MULTI_SELECT`, and every composite: `null` is accepted and reads back the empty form (`""`, `[]`, composite with `""` / `[]` / `null` parts) - the same answer as unset. The API never answers `null` for these. Whether Postgres holds NULL or the empty form is for the Postgres read.
- Composites: every empty variant sent (`{}`, all parts `""`/`[]`, all parts `null`) read back identically to unset (`041`, `080`, `123`).
- Refusals for `null`: `RICH_TEXT` (500), relation objects, `position`, `createdAt`, `updatedAt`, `id`, `searchVector`.

## 4. Reading back: find-one, find-many, REST

- GraphQL find-one (`165`...), find-many (`197`) and REST get / list (`166`, `168`, `198`, `199`) return the same values for the same record.
- REST differences: `RICH_TEXT` has an extra key `blocknote` (null); `createdBy.context` and `updatedBy.context` are `{}` (GraphQL: `{"provider":null,"applicationId":null,"workflowId":null}`); relation objects (`fRelation { id }`) are absent, only the id columns appear; key order differs from the GraphQL selection; `secondaryLinks` items have `url` before `label`; the REST list answers `{ data, totalCount, pageInfo }` with `data.eckProbes`.
- Soft-deleted records: not returned by find-one, find-many or REST get unless the filter names `deletedAt` (section 7).
- `RICH_TEXT.markdown` update regenerates `tiptap` (`207`).
- Numbers: see section 8.

## 5. Update semantics

Observed on records `typical-for-update`, `typical-for-links`, `typical-for-phones-1/2`. Each line points at the file; the "kept / cleared" statement compares the answer with the record before the update.

| Update sent | Result | File |
|---|---|---|
| `fFullName {firstName:"X"}` | `lastName` **kept** | `201` |
| `fEmails {primaryEmail:"x@..."}` | `additionalEmails` **kept** | `202` |
| `fAddress {addressCity:"X"}` | the other seven parts **kept** | `205` |
| `fCurrency {currencyCode:"USD"}` / `{amountMicros:5}` | the other part **kept** | `206`, `219` |
| `fActor {source:"WEBHOOK"}` | `context` and `name` **kept** | `208` |
| `fRichText {markdown:"X"}` | `markdown` replaced, `tiptap` regenerated | `207` |
| `fLinks {primaryLinkLabel:"X"}` (label alone) | **everything cleared**: label `""`, url `""`, `secondaryLinks []` | `204`, `224` |
| `fLinks {primaryLinkUrl:"https://x..."}` (url alone) | url set, label and `secondaryLinks` **cleared** | `222` |
| `fLinks {secondaryLinks:[{label:"Only",url:"..."}]}` (list alone) | the **first secondary link was promoted to primary** (label `Only`, that url) and `secondaryLinks` became `[]`; the old primary was dropped | `223` |
| `fLinks {primaryLinkLabel:"Z", primaryLinkUrl:"..."}` | label and url set, `secondaryLinks` **cleared** | `225` |
| `fPhones {primaryPhoneCountryCode:"AT"}` | the other primary parts **kept**, `additionalPhones` **cleared** (`[]`) | `227` |
| `fPhones {primaryPhoneCallingCode:"+43"}` | primary parts kept (`additionalPhones` already empty on that record) | `228` |
| `fPhones {primaryPhoneNumber:"301234569", primaryPhoneCountryCode:"DE"}` | `additionalPhones` **cleared** | `229` |
| `fPhones {primaryPhoneNumber:"301234568"}` (number alone, to a record with country `DE`) | **refused**: `Provided phone number is invalid 301234568` (the number is validated without the stored country) | `226` |
| `fPhones {additionalPhones:[]}` | `additionalPhones` emptied, the primary parts **kept** | `215` |
| `fEmails {additionalEmails:[]}` (after `primaryEmail` had been set to `x@example.com`) | `additionalEmails` emptied **and `primaryEmail` cleared to `""`** - the same type kept `additionalEmails` when `primaryEmail` was sent alone (`202`) | `213` |
| a composite sent as `{}` (`fAddress {}`) | **no change** | `218` |
| a composite part sent as `null` (`fFullName {firstName:null}`) | that part becomes `""`, the other kept | `217` |
| a composite sent as `null` (`fCurrency`, `fEmails`, `fPhones`, `fLinks`, `fAddress`, `fFullName`, `fActor`) | **no change** - `null` on a whole composite is ignored on update (on create it yields the empty form) | `239`-`244`, `250` (for example `239-update-null-fCurrency`: still `{5, USD}`; `244-update-null-fFullName`: `lastName` kept) |
| `data: {}` | no change | `220` |
| unknown id | `NOT_FOUND` `Record not found` | `221` |

`RAW_JSON`:
- `{x:9}` sent over `{a:1,b:{c:[1,2]}}` **replaced** it (answer `{"x":9}`, no merge) (`209`). An array `[1,2]` replaced the object (`210`). `null` -> `null`.

Arrays:
- `fArray ["z"]` over `["a","b","c"]` -> `["z"]` (replace, `211`). `fMultiSelect ["TWO"]` over two values -> `["TWO"]` (`212`). `fFiles []` -> `null` (`216`).
- `null` on `fArray` / `fMultiSelect` -> `[]`; on `fText` / `name` -> `""`.

`null` on the other scalars (`fNumber`, `fBoolean`, `fDate`, `fDateTime`, `fSelect`, `fRating`, `fUuid`, `fRelationId`, `fRawJson`, `fMorphRelationCompanyId`) sets them `null`. `null` on `fRichText`, `fRelation`, `fMorphRelationCompany`, `position`, `createdAt`, `updatedAt`, `searchVector` is refused (same messages as on create). `null` on `createdBy`, `updatedBy`, `deletedAt` changed nothing visible.

(`null` on `fFiles` was sent on a record whose `fFiles` was already `null`, so it shows nothing.)

## 6. Time precision

The record whose `fDateTime` was given as `2024-05-01T14:00:00.123456+02:00` (`edge-dt-micro`, `124`):
- **The create answer and every read show `"2024-05-01T12:00:00.123Z"`**: the offset is applied and the value is cut to milliseconds. It is cut, not rounded: `2024-05-01T12:00:00.123999Z` also answers `.123Z` (`130`).
- Given `2024-05-01T12:00:00Z` the answer is `"2024-05-01T12:00:00.000Z"`; given `2024-05-01` (a DATE_TIME field) it is `"2024-05-01T00:00:00.000Z"` (`125`, `126`).
- Filters on that record, GraphQL `fDateTime` with `and: [{id: eq}, {fDateTime: op}]` (`262`-`281`):

| Value sent | eq | gt | gte | lt | lte |
|---|---|---|---|---|---|
| `2024-05-01T12:00:00Z` (second) | no match | **match** | **match** | no match | no match |
| `2024-05-01T12:00:00.123Z` (millisecond) | **match** | no match | **match** | no match | **match** |
| `2024-05-01T12:00:00.123456Z` (microsecond) | refused | refused | refused | refused | refused |
| `2024-05-01T14:00:00.123456+02:00` | refused | refused | refused | refused | refused |

  The refusal: `Invalid value '2024-05-01T12:00:00.123456Z' for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` (`264`). The same value over REST is a 400 with the same message (`283`); the millisecond value over REST matches (`282`). So the value the API holds equals the millisecond value exactly (eq matches, gt and lt do not), and a filter cannot carry microseconds at all.
- `createdAt` in every answer has the form `2026-11-18T19:47:28.731Z`. **Two records created in one `createEckProbes` call share one `createdAt`** to the millisecond (`164`: both `2026-11-18T20:11:41.947Z`), and get consecutive `position` values (`-77`, `-78`).
- A client-supplied `createdAt` of `2024-05-01T12:00:00.123456Z` is kept, cut to `.123Z` (`131`).
- A DATE field given `2024-05-01T12:00:00Z` answers `"2024-05-01"`; given a date-time with a `+02:00` offset it is refused (`127`).

## 6a. What Postgres holds for the same records

Read by the supervisor from the reference's database on 2026-11-18, for the
records this probe left in place. The column list is in
`eck/contract/v2.59.3/field-types/postgres/columns.txt`, seven whole rows in
`postgres/rows.txt`.

**Time. The sentence above, "the value the API holds equals the millisecond
value exactly", is an inference and it is wrong about storage.** The columns
are `timestamptz` and hold microseconds:

| Record | Given | In Postgres | In every API answer |
|---|---|---|---|
| `edge-dt-micro` | `2024-05-01T14:00:00.123456+02:00` | `2024-05-01 12:00:00.123456+00` | `2024-05-01T12:00:00.123Z` |
| `edge-dt-rounding` | `...12:00:00.123999Z` | `2024-05-01 12:00:00.123999+00` | `...12:00:00.123Z` |
| `edge-createdAt-supplied` (`createdAt`) | `...12:00:00.123456Z` | `2024-05-01 12:00:00.123456+00` | `...12:00:00.123Z` |
| `unset` (`createdAt`, from the column default `now()`) | - | `2026-11-18 20:10:37.440096+00` | `...20:10:37.440Z` |

So: the microseconds a client sends are **stored**; an answer **cuts** them;
and a filter compares at millisecond precision even though the column has
more - `eq ...123Z` matches a column holding `.123456`, and `gt ...123Z` does
not, which a plain comparison of the column would get the other way round.
How upstream does that (it is in the filter's SQL, not read here) does not
matter to us; the behaviour to reproduce is: **store what was given, to the
microsecond; show and filter at the millisecond, cut not rounded.** Ordering
was not probed here; a cursor carries the column's raw text, microseconds
included (`eck/docs/upstream/02`).

All 1,200 seeded people share one `createdAt`
(`2026-11-18 17:06:26.453582+00` - one transaction's `now()`), as do the two
records of one `createEckProbes` call. Any ordering by `createdAt` over seeded
data is therefore decided entirely by its tie-breaker.

**Unset is NULL in the column, whatever the answer shows.** The `unset` row
has `NULL` in every column the request did not name, except those with a
column default: `id`, `createdAt`, `updatedAt`, `position` (`0`),
`createdBySource` / `updatedBySource` (filled by the server: `API`),
`createdByName` (the API key's name), `createdByContext` (`{}`),
`fActorSource` (`MANUAL`), `fActorName` (`System`), `_isPrivate` (`false`).
So the `""` an answer shows for an unset TEXT, the `[]` for an unset list,
and the `""` parts of an unset composite are made when the answer is shaped;
the `name` column of the row is `NULL` while the API answers `""`.

**Null and empty are stored the same as unset.** The rows of `nulls-all`
(every field sent as `null`) and `empties-all` (every field sent in its
empty form: `""`, `[]`, `{}`, composites with empty parts) are in
`postgres/rows.txt` beside `unset`: all three hold `NULL` in exactly the same
columns. So an empty text, an empty list and an empty composite part are not
stored as empty values - nothing is stored, and the empty form is made when
the answer is shaped. (A filter can therefore not tell them apart either.)

**Columns per type**, as created by the metadata API:

| Type | Columns |
|---|---|
| TEXT | `text` |
| NUMBER | `double precision` |
| BOOLEAN | `boolean` |
| DATE | `date` |
| DATE_TIME | `timestamptz` |
| SELECT, RATING | one enum type per field |
| MULTI_SELECT | an array of the field's enum |
| ARRAY | `text[]` |
| UUID | `uuid` |
| RAW_JSON, FILES | `jsonb` (FILES: `[{label, fileId, extension}]`) |
| CURRENCY | `...AmountMicros numeric`, `...CurrencyCode text` |
| EMAILS | `...PrimaryEmail text`, `...AdditionalEmails jsonb` |
| PHONES | three `text` columns, `...AdditionalPhones jsonb` |
| LINKS | two `text` columns, `...SecondaryLinks jsonb` |
| ADDRESS | six `text` columns, `...AddressLat numeric`, `...AddressLng numeric` |
| FULL_NAME | two `text` columns |
| RICH_TEXT | **three** `text` columns: `...Blocknote`, `...Markdown`, `...Tiptap` (GraphQL shows two parts, REST three) |
| ACTOR | `...Source` enum, `...WorkspaceMemberId uuid`, `...Name text`, `...Context jsonb` |
| RELATION (many-to-one) | `<name>Id uuid` |
| MORPH_RELATION | `<name><Target>Id uuid` per target |

Two columns exist that no API answer shows: `_accessGroupIds int4[]` and
`_isPrivate boolean`. And `searchVector tsvector`.

## 7. Soft delete, restore, destroy

Record `lifecycle` (`285`-`299`), then `lifecycle-direct-destroy` (`301`-`302`) and `lifecycle-soft-deleted-left` (`304`, left in place).

| Step | Answer | File |
|---|---|---|
| find-many with `id eq` before | 1 record, `deletedAt null` | `285` |
| `deleteEckProbe(id)` | the record, `{id, deletedAt: "<time>"}` (a soft delete) | `286` |
| find-one after delete | error `NOT_FOUND`, `Record not found` | `287` |
| find-many after delete, filter on `id` only | `totalCount 0` | `288` |
| find-many after delete, filter `deletedAt is NOT_NULL` | 1 record with its `deletedAt` | `289` |
| REST get after delete | 404 `Record not found` | `290` |
| REST list with `deletedAt[is]:NOT_NULL` | lists it | `291` |
| `restoreEckProbe(id)` | the record, `deletedAt null` | `292` |
| find-many after restore | 1 record | `293` |
| `deleteEckProbe` again (soft delete) | works, new `deletedAt` | `294` |
| `deleteEckProbe` on an already soft-deleted record | `NOT_FOUND` `Record not found` | `295` |
| `destroyEckProbe(id)` on a soft-deleted record | the record (a hard delete) | `296` |
| find-many after destroy, with `deletedAt is NULL or NOT_NULL` | 0 | `297` |
| `destroyEckProbe` again | `NOT_FOUND` | `298` |
| `restoreEckProbe` on a destroyed record | `NOT_FOUND` | `299` |
| `destroyEckProbe` on a record that is **not** soft-deleted | works, record gone | `301`, `302` |

With no filter on `deletedAt`, soft-deleted records are invisible to find-one, find-many and REST get / list. A filter that mentions `deletedAt` shows them.

## 8. Numbers and other edges

All number cases were sent as literal JSON text so the server saw exactly what is written (`createRawNumber` in the script).

| Sent to `fNumber` | Answered | File |
|---|---|---|
| `1`, `1.0` | `1` | `133`, `134` |
| `2.5` | `2.5` | `135` |
| `1e21` | `1e+21` | `136` |
| `9007199254740993` (JSON text, and as an inline GraphQL literal) | `9007199254740992` (rounded to the nearest double) | `137`, `141` |
| `"7"` (string) | refused | `138` |
| `1.5e-7` | `1.5e-7` | `139` |
| `-0` | `0` | `140` |

- A `TEXT` of 100,000 characters is stored and answered whole (the saved file keeps its SHA-256, equal on request and answer, `142`).
- A client-supplied `id` is kept; the same id again is refused; with `upsert: true` it updates the existing record (`162`, `163`).
- `position` supplied is kept (`132`); not supplied, it is the lowest existing minus one.

## 9. Surprises, each with its file

1. `RICH_TEXT` `null` is a server error (500), on create and update (`064`, `247`).
2. A composite sent as `null` on **update** is ignored; on **create** it gives the empty form.
3. `LINKS` and `PHONES` partial updates are **not** partial: unsent parts, including the whole list of `secondaryLinks` / `additionalPhones`, are cleared, and a lone `secondaryLinks` is promoted to the primary link (`204`, `222`, `223`, `227`). `FULL_NAME`, `ADDRESS`, `CURRENCY`, `ACTOR` keep unsent parts; `EMAILS` kept `additionalEmails` when `primaryEmail` was sent alone but lost `primaryEmail` when `additionalEmails: []` was sent alone (`202`, `213`).
4. The API never answers `null` for `TEXT`, arrays, or composites: `""`, `[]` or empty parts instead.
5. `RAW_JSON` `{}` and `[]` read back `null`.
6. A date-time filter value must have at most millisecond precision; microseconds and offsets with microseconds are refused (`264`, `283`). The refusal message names `YYYY-MM-DDTHH:mm:ssZ`, but the millisecond form is accepted.
7. A file attaches to one record only, and must exist first; `createFileUpload` returns a `localhost:3410` URL that must be reached through the tunnel as `127.0.0.1:3410`.
8. A new record without `position` gets the lowest position minus one (the first got 0).
9. `createdAt` can be written by the client.
10. The metadata API's "deferred schema operations" refusal is transient.
11. The seeded `company` object gains two inverse fields (relation and morph relation), section 2.
12. The reference is v2.59.3, the source v2.60.0. No disagreement between them surfaced in what was observed.

## Read, not observed

- Nothing in this file is stated from source without a request behind it.
- Not observed: what Postgres holds (the supervisor reads it), REST writes, bulk operations (`updateEckProbes`, `deleteEckProbes`), `mergeEckProbes`, sorting, pagination, aggregates, nested relation reads.
