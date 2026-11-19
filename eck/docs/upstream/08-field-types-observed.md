# Upstream facts 08 - field types, observed on the reference

Observed on 2026-11-18 against the reference stack, stock Twenty v2.59.3 (official image, seeded with upstream's development seed, workspace `Apple`), by `eck/contract/v2.59.3/field-types/probe.mjs` (WP-008); section 10 is a second round, by `probe-write.mjs` (WP-009). Every statement below is a request that was sent and an answer that came back; the pair is the numbered JSON file named beside it (`NNN-*.json` in `eck/contract/v2.59.3/field-types/`). The source tree is v2.60.0; nothing here is read from it except where a section says so. Re-run the script after an upstream merge that touches record writes or field types; a stale line here is worse than a missing one.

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
| PHONES (`fPhones`) | `PhonesCreateInput {primaryPhoneNumber, primaryPhoneCountryCode, primaryPhoneCallingCode, additionalPhones: [{number, callingCode, countryCode}]}` | `{"primaryPhoneNumber":"","primaryPhoneCountryCode":"","primaryPhoneCallingCode":"","additionalPhones":[]}` | accepted, same | all variants -> same as unset | `{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+49","additionalPhones":[{"number":"1234567","callingCode":"+49","countryCode":"DE"}]}` | yes | a number that is not valid refused: `Provided phone number is invalid 999` (`203`, `574`). **(Corrected in the second round: it is not "valid for the stored country". The check uses only the country code and calling code sent in the same request, never the stored ones, and it fills in the missing one: the calling code from the country (`578`), the country from the calling code (`579`; `160` is one case of this); the number is normalised to its national digits (`587`). A calling code without `+` (`"49"`) is stored as given (`160`, `580`). A national number with no country and no calling code is refused (`591`). See 10.B1, 10.B2, 10.C2.)** |
| LINKS (`fLinks`) | `LinksCreateInput {primaryLinkLabel, primaryLinkUrl, secondaryLinks: [{label, url}]}` | `{"primaryLinkLabel":"","primaryLinkUrl":"","secondaryLinks":[]}` | accepted, same | all variants -> same | `{"primaryLinkLabel":"Home","primaryLinkUrl":"https://example.com","secondaryLinks":[{"label":"Docs","url":"https://example.com/docs"},{"label":"Blog","url":"https://example.com/blog"}]}` | yes | `"not a url"` refused: `The URL of the link is not valid`, subCode `INVALID_URL` (`159`) |
| ADDRESS (`fAddress`) | `AddressCreateInput {addressStreet1, addressStreet2, addressCity, addressPostcode, addressState, addressCountry, addressLat, addressLng}` | text parts `""`, `addressLat` / `addressLng` `null` | accepted, same | all variants -> same | `addressStreet1 "Unter den Linden 1"`, ..., `addressLat 52.517`, `addressLng 13.3889` (numbers) | yes | - |
| FULL_NAME (`fFullName`) | `FullNameCreateInput {firstName, lastName}` | `{"firstName":"","lastName":""}` | accepted, same | all variants -> same | `{"firstName":"Ada","lastName":"Lovelace"}` | yes | - |
| ARRAY (`fArray`) | `[String]` | `[]` | accepted, `[]` | `[]` -> `[]` | `["a","b","c"]` | yes | the scalar `"a"` is coerced to `["a"]` by GraphQL (`155`) |
| RAW_JSON (`fRawJson`) | `JSON` | `null` | accepted, `null` | `{}` -> `null`; `[]` -> `null`; `""` refused: `Invalid object value ''` | `{"a":1,"b":{"c":[1,2]}}` | yes | a string or a number refused (`156`); an array is accepted as a value (`210`) |
| RICH_TEXT (`fRichText`) | `RichTextCreateInput {markdown, tiptap}` | `{"markdown":"","tiptap":null}` | **server error** `INTERNAL_SERVER_ERROR: Cannot destructure property 'tiptap' of ... as it is null` on create and on update (`064`, `247`) | `{}`, both `""`, both `null` -> same as unset | input `{markdown:"# Title"}` answered with `markdown "# Title"` **and a generated `tiptap`** (a JSON string of a ProseMirror document) | no (500) | - |
| FILES (`fFiles`) | `[FileItemInput {fileId, label}]` | `null` | accepted, `null` | `[]` -> `null` | `[{"label":"probe.txt","fileId":"<uuid>","extension":".txt","url":"<signed url>"}]` | yes | the file must exist (uploaded through `createFileUpload` / PUT / `completeFileUpload` on `/metadata`, `035`-`040`): otherwise `File not found: <id>` (`BAD_USER_INPUT`, no `subCode`, `894`); a file already attached to a record is refused: `File <id> is already associated with a permanent files field` (`BAD_USER_INPUT`, no `subCode`, `900`). **(Corrected in the second round: the first round quoted these two messages and no first-round file contains either; the second round's files show the texts above - the second one is longer than first quoted. See 10.B9.)** |
| UUID (`fUuid`) | `UUID` | `null` | accepted, `null` | `""` refused: `Invalid UUID value ''` | `"22222222-2222-4222-8222-222222222222"` | yes | `"not-a-uuid"` refused (`149`) |
| ACTOR (`fActor`) | `ActorCreateInput {source: ActorSourceEnum!, context: {provider}}` | `{"source":"MANUAL","workspaceMemberId":null,"name":"System","context":null}` (the field default) | accepted, same as unset | `{}` and `{source:"MANUAL"}` -> same as unset | `{source:"IMPORT", context:{provider:"probe"}}` answered `{"source":"IMPORT","workspaceMemberId":null,"name":"System","context":{"provider":"probe","applicationId":null,"workflowId":null}}`; `name` is not taken from the input **(corrected in the second round: `name` and `workspaceMemberId` ARE stored when the client sends them, `879`, `880`, `1173`; the first round never sent them. `source` is checked against ten values, 10.B8)** | yes (ignored) | - |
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
| a composite sent as `{}` (`fAddress {}`) | **no change** **(corrected in the second round: for `fAddress`, `fFullName`, `fCurrency` and `fActor` only (`218`, `1113`, `1155`, `1158`); `fEmails {}` clears `primaryEmail` (`960`), `fLinks {}` clears all three parts (`1032`), `fPhones {}` clears `additionalPhones` (`1002`), `fRichText {}` clears both parts (`1235`); see 10.C1-C3, 10.C10)** | `218` |
| a composite part sent as `null` (`fFullName {firstName:null}`) | that part becomes `""`, the other kept | `217` |
| a composite sent as `null` (`fCurrency`, `fEmails`, `fPhones`, `fLinks`, `fAddress`, `fFullName`, `fActor`) | **no change** - `null` on a whole composite is ignored on update (on create it yields the empty form) | `239`-`244`, `250` (for example `239-update-null-fCurrency`: still `{5, USD}`; `244-update-null-fFullName`: `lastName` kept) **(corrected in the second round: `240` and `242` (`fEmails`, `fLinks`) were sent to records whose emails and links were already empty, so they showed nothing for those two. Re-run on populated records (10.C5): `fCurrency` `1083`, `fEmails` `1086`, `fPhones` `1089`, `fLinks` `1092`, `fAddress` `1095`, `fFullName` `1098`, `fActor` `1101`: every one answers with the record unchanged. The statement is true for all seven composites.)** |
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

## 10. Second round: write input

Observed on 2026-11-18 against the same reference (stock Twenty v2.59.3) by `eck/contract/v2.59.3/field-types/probe-write.mjs` (WP-009). It runs the probes listed as "Not observed - to be probed before implementation" at the end of WP-035a, b, c and d (ids A3 ... D6) and saves each request as `NNN-<probe id>-<what>.json`, numbered from 400 upward (the first round ends at 309); `probe-write-index.json` maps each probe id to its file numbers (some files serve two probes: the file name carries the first id, the index lists both). About 1,000 requests, one file each. Same rules as sections 1-9: a request that was sent and the answer that came back; a refusal is a finding; nothing is worked around.

How to read the tables.

- **Create probes** (A, B, D, A11): one `createEckProbe` per row; the records are named `w2-<probe>-<what>`. "Sent" is `variables.data` without the name. "Answer" is either the refusal (message, `extensions.code`, `extensions.subCode`; every refusal is HTTP 200 with `errors` and `data: null`, as in section 1) or the part of the created record that the request named. **A refusal is shown as its message only when it is `BAD_USER_INPUT` with `subCode` `INVALID_ARGS_DATA` (the common case); any other `code` / `subCode` is written after the message, and a refusal with no `subCode` is marked `(no subCode)`.**
- **Update probes** (C): one fresh record per probe, made holding every field (the same values as the first round's `typical`, no file except in C4). Three files per probe: the create (its answer is the state), a find-one read (**the state BEFORE**, file number in the middle), and the update (its answer is the state after). The "Files" column lists them in that order; the "Result" column compares the before read with the update's answer, part by part: `kept` lists the parts that did not move. A refused update was not followed by a second read; the before read is the record's state, and the refusal happens before anything is written (the same record was never read again, so "unchanged" after a refusal is not proved by a read).
- Signed file urls are left out of the cells (they are in the files). `updatedAt` / `updatedBy` move on every update (C9) and are not listed as "also changed".
- Values are JSON as the API answered. File numbers refer to `eck/contract/v2.59.3/field-types/`.

Sign-in for C9 (the demo member `tim@apple.dev`) went through `getLoginTokenFromCredentials` and `getAuthTokensFromLoginToken` on `/metadata` with `origin` `http://localhost:3410`; those two requests carry tokens and are not saved, the access token was held in memory only.

Things the script created beyond records of `eckProbe`: the field `fOrdSelect` (A6), the fields `fDefText`, `fDefNumber`, `fDefSelect`, `fReqDefText`, `fReqDefNumber` on `eckProbe` (A11), and an **empty custom object `eckProbeReq`** with the not-nullable fields `fReqText`, `fReqNumber`, `fReqSelect`, `fReqBoolean`, `fReqFullName`, `fReqDefText` (A11: a not-nullable field without a default cannot be added to a table that has rows, file `1328`; the object is the way to observe such a field). For A12 one record of the standard object `agentChatThread` titled `eckProbe NUMERIC probe` was created and destroyed (`1396, 1416`). No record of any other object was created and no seeded record was changed.

### 10.1 A3 - JSON kinds never sent

Files 406-491 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 406 | `{"fText":true}` | **refused** `Invalid string value true for text field "fText"` |
| 407 | `{"fText":[]}` | **refused** `Invalid string value [] for text field "fText"` |
| 408 | `{"fText":{}}` | **refused** `Invalid string value {} for text field "fText"` |
| 409 | `{"fText":5}` | **refused** `Invalid string value 5 for text field "fText"` |
| 410 | `{"fText":"x"}` | accepted; answer: fText = `x` |
| 411 | `{"fText":[1]}` | **refused** `Invalid string value [ 1 ] for text field "fText"` |
| 412 | `{"fText":[""]}` | **refused** `Invalid string value [ '' ] for text field "fText"` |
| 413 | `{"fNumber":true}` | **refused** `Invalid number value true for field "fNumber"` |
| 414 | `{"fNumber":[]}` | **refused** `Invalid number value [] for field "fNumber"` |
| 415 | `{"fNumber":{}}` | **refused** `Invalid number value {} for field "fNumber"` |
| 416 | `{"fNumber":5}` | accepted; answer: fNumber = `5` |
| 417 | `{"fNumber":"x"}` | **refused** `Invalid number value 'x' for field "fNumber"` |
| 418 | `{"fNumber":[1]}` | **refused** `Invalid number value [ 1 ] for field "fNumber"` |
| 419 | `{"fNumber":[""]}` | **refused** `Invalid number value [ '' ] for field "fNumber"` |
| 420 | `{"fBoolean":true}` | accepted; answer: fBoolean = `true` |
| 421 | `{"fBoolean":[]}` | **refused** `Invalid boolean value [] for field "fBoolean"` |
| 422 | `{"fBoolean":{}}` | **refused** `Invalid boolean value {} for field "fBoolean"` |
| 423 | `{"fBoolean":5}` | **refused** `Invalid boolean value 5 for field "fBoolean"` |
| 424 | `{"fBoolean":"x"}` | **refused** `Invalid boolean value 'x' for field "fBoolean"` |
| 425 | `{"fBoolean":[1]}` | **refused** `Invalid boolean value [ 1 ] for field "fBoolean"` |
| 426 | `{"fBoolean":[""]}` | **refused** `Invalid boolean value [ '' ] for field "fBoolean"` |
| 427 | `{"fDate":true}` | **refused** `Invalid value true for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 428 | `{"fDate":[]}` | **refused** `Invalid value [] for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 429 | `{"fDate":{}}` | **refused** `Invalid value {} for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 430 | `{"fDate":5}` | **refused** `Invalid value 5 for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 431 | `{"fDate":"x"}` | **refused** `Invalid value 'x' for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 432 | `{"fDate":[1]}` | **refused** `Invalid value [ 1 ] for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 433 | `{"fDate":[""]}` | **refused** `Invalid value [ '' ] for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 434 | `{"fDateTime":true}` | **refused** `Invalid value true for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 435 | `{"fDateTime":[]}` | **refused** `Invalid value [] for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 436 | `{"fDateTime":{}}` | **refused** `Invalid value {} for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 437 | `{"fDateTime":5}` | **refused** `Invalid value 5 for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 438 | `{"fDateTime":"x"}` | **refused** `Invalid value 'x' for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 439 | `{"fDateTime":[1]}` | **refused** `Invalid value [ 1 ] for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 440 | `{"fDateTime":[""]}` | **refused** `Invalid value [ '' ] for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 441 | `{"fSelect":true}` | **refused** `Invalid string value true for text field "fSelect"` |
| 442 | `{"fSelect":[]}` | **refused** `Invalid string value [] for text field "fSelect"` |
| 443 | `{"fSelect":{}}` | **refused** `Invalid string value {} for text field "fSelect"` |
| 444 | `{"fSelect":5}` | **refused** `Invalid string value 5 for text field "fSelect"` |
| 445 | `{"fSelect":"x"}` | **refused** `Invalid value "x" for field "fSelect". Valid values are: ONE, TWO, THREE` |
| 446 | `{"fSelect":[1]}` | **refused** `Invalid string value [ 1 ] for text field "fSelect"` |
| 447 | `{"fSelect":[""]}` | **refused** `Invalid string value [ '' ] for text field "fSelect"` |
| 448 | `{"fRating":true}` | **refused** `Invalid string value true for text field "fRating"` |
| 449 | `{"fRating":[]}` | **refused** `Invalid string value [] for text field "fRating"` |
| 450 | `{"fRating":{}}` | **refused** `Invalid string value {} for text field "fRating"` |
| 451 | `{"fRating":5}` | **refused** `Invalid string value 5 for text field "fRating"` |
| 452 | `{"fRating":"x"}` | **refused** `Invalid value "x" for field "fRating". Valid values are: RATING_1, RATING_2, RATING_3, RATING_4, RATING_5` |
| 453 | `{"fRating":[1]}` | **refused** `Invalid string value [ 1 ] for text field "fRating"` |
| 454 | `{"fRating":[""]}` | **refused** `Invalid string value [ '' ] for text field "fRating"` |
| 455 | `{"fMultiSelect":true}` | **refused** `Invalid value true for field "fMultiSelect - Array values need to be string"` |
| 456 | `{"fMultiSelect":[]}` | accepted; answer: fMultiSelect = `[]` |
| 457 | `{"fMultiSelect":{}}` | **refused** `Invalid value {} for field "fMultiSelect - Array values need to be string"` |
| 458 | `{"fMultiSelect":5}` | **refused** `Invalid value 5 for field "fMultiSelect - Array values need to be string"` |
| 459 | `{"fMultiSelect":"x"}` | **refused** `Invalid value 'x' for multi select field "fMultiSelect"` |
| 460 | `{"fMultiSelect":[1]}` | **refused** `Invalid value [ 1 ] for field "fMultiSelect - Array values need to be string"` |
| 461 | `{"fMultiSelect":[""]}` | **refused** `Invalid value [ '' ] for multi select field "fMultiSelect"` |
| 462 | `{"fArray":true}` | **refused** `Invalid value true for field "fArray - Array values need to be string"` |
| 463 | `{"fArray":[]}` | accepted; answer: fArray = `[]` |
| 464 | `{"fArray":{}}` | **refused** `Invalid value {} for field "fArray - Array values need to be string"` |
| 465 | `{"fArray":5}` | **refused** `Invalid value 5 for field "fArray - Array values need to be string"` |
| 466 | `{"fArray":"x"}` | accepted; answer: fArray = `["x"]` |
| 467 | `{"fArray":[1]}` | **refused** `Invalid value [ 1 ] for field "fArray - Array values need to be string"` |
| 468 | `{"fArray":[""]}` | accepted; answer: fArray = `[""]` |
| 469 | `{"fRawJson":true}` | **refused** `Invalid object value true for field "fRawJson"` |
| 470 | `{"fRawJson":[]}` | accepted; answer: fRawJson = `null` |
| 471 | `{"fRawJson":{}}` | accepted; answer: fRawJson = `null` |
| 472 | `{"fRawJson":5}` | **refused** `Invalid object value 5 for field "fRawJson"` |
| 473 | `{"fRawJson":"x"}` | **refused** `Invalid object value 'x' for field "fRawJson"` |
| 474 | `{"fRawJson":[1]}` | accepted; answer: fRawJson = `[1]` |
| 475 | `{"fRawJson":[""]}` | accepted; answer: fRawJson = `[""]` |
| 476 | `{"fUuid":true}` | **refused** `Invalid UUID value true for field "fUuid"` |
| 477 | `{"fUuid":[]}` | **refused** `Invalid UUID value [] for field "fUuid"` |
| 478 | `{"fUuid":{}}` | **refused** `Invalid UUID value {} for field "fUuid"` |
| 479 | `{"fUuid":5}` | **refused** `Invalid UUID value 5 for field "fUuid"` |
| 480 | `{"fUuid":"x"}` | **refused** `Invalid UUID value 'x' for field "fUuid"` |
| 481 | `{"fUuid":[1]}` | **refused** `Invalid UUID value [ 1 ] for field "fUuid"` |
| 482 | `{"fUuid":[""]}` | **refused** `Invalid UUID value [ '' ] for field "fUuid"` |
| 483 | `{"fRelationId":true}` | **refused** `Invalid UUID value true for field "fRelationId"` |
| 484 | `{"fRelationId":[]}` | **refused** `Invalid UUID value [] for field "fRelationId"` |
| 485 | `{"fRelationId":{}}` | **refused** `Invalid UUID value {} for field "fRelationId"` |
| 486 | `{"fRelationId":5}` | **refused** `Invalid UUID value 5 for field "fRelationId"` |
| 487 | `{"fRelationId":"x"}` | **refused** `Invalid UUID value 'x' for field "fRelationId"` |
| 488 | `{"fRelationId":[1]}` | **refused** `Invalid UUID value [ 1 ] for field "fRelationId"` |
| 489 | `{"fRelationId":[""]}` | **refused** `Invalid UUID value [ '' ] for field "fRelationId"` |
| 490 | `{"fMultiSelect":"ONE"}` | accepted; answer: fMultiSelect = `["ONE"]` |
| 491 | `{"fArray":""}` | accepted; answer: fArray = `[""]` |

- Every kind outside the first round's table is **refused with a message of the family already recorded** (`BAD_USER_INPUT`, `subCode` `INVALID_ARGS_DATA`, HTTP 200). None is a different error class.
- The refused kinds, per type: TEXT (`true`, `[]`, `{}`, `5`, `[1]`, `[""]`): `Invalid string value {v} for text field "fText"`; NUMBER (everything but a number): `Invalid number value {v} for field "fNumber"` (`true` is refused too); BOOLEAN: `Invalid boolean value {v} for field "fBoolean"`; DATE: `Invalid value {v} for date field "fDate". Expected format: 'YYYY-MM-DD'`; DATE_TIME: `Invalid value {v} for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'`; UUID and the relation id: `Invalid UUID value {v} for field "fUuid"` / `"fRelationId"`; RAW_JSON `true`, `5`, `"x"`: `Invalid object value {v} for field "fRawJson"`.
- **SELECT and RATING given a non-string** (`true`, `[]`, `{}`, `5`, `[1]`, `[""]`) get the *text* message: `Invalid string value 5 for text field "fSelect"` (`444`; `fRating`: `451`). A string that is not an option gets `Invalid value "x" for field "fSelect". Valid values are: ONE, TWO, THREE`.
- **MULTI_SELECT**: `true`, `{}`, `5`, `[1]` give `Invalid value {v} for field "fMultiSelect - Array values need to be string"` (the field name and the clause share one pair of quotes); `[""]` and `"x"` give `Invalid value [ '' ] for multi select field "fMultiSelect"` / `Invalid value 'x' for multi select field "fMultiSelect"`; **a scalar string that is an option is accepted and becomes a one-item list**: `fMultiSelect: "ONE"` -> `["ONE"]` (`490`).
- **ARRAY**: `true`, `{}`, `5`, `[1]` give `Invalid value {v} for field "fArray - Array values need to be string"`; `[""]` is accepted and kept as `[""]` (`468`); **the scalar `""` is accepted too and becomes `[""]`** (`491`), a scalar `"x"` becomes `["x"]` (as in 155).
- RAW_JSON: `[1]` and `[""]` are accepted as values; `[]` and `{}` answer `null` (as in the first round).
- The value is shown as Node's `util.inspect` shows it: `true`, `[]`, `{}`, `5`, `'x'` (single quotes), `[ 1 ]`, `[ '' ]`; see D5 for objects.

### 10.2 A4 - dates

Files 499-509 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 499 | `{"fDate":"20240501"}` | accepted; answer: fDate = `2024-05-01` |
| 500 | `{"fDate":"2023-02-29"}` | **refused** `Invalid value '2023-02-29' for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 501 | `{"fDate":"2024-05-01T12:00:00.123Z"}` | accepted; answer: fDate = `2024-05-01` |
| 502 | `{"fDate":"2024-05-01T12:00:00+00:00"}` | **refused** `Invalid value '2024-05-01T12:00:00+00:00' for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 503 | `{"fDate":"2024-05-01T23:00:00-05:00"}` | **refused** `Invalid value '2024-05-01T23:00:00-05:00' for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 504 | `{"fDate":"banana"}` | **refused** `Invalid value 'banana' for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 505 | `{"fDateTime":"yesterday"}` | **refused** `Invalid value 'yesterday' for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 506 | `{"fDateTime":"2024-13-01T00:00:00Z"}` | **refused** `Invalid value '2024-13-01T00:00:00Z' for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 507 | `{"fDateTime":"2024-05-01 12:00:00+00"}` | accepted; answer: fDateTime = `2024-05-01T12:00:00.000Z` |
| 508 | `{"fDateTime":"2024-05-01T12:00:00"}` | accepted; answer: fDateTime = `2024-05-01T12:00:00.000Z` |
| 509 | `{"fDateTime":"2023-02-29T00:00:00Z"}` | **refused** `Invalid value '2023-02-29T00:00:00Z' for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |

- **DATE**: `2023-02-29` is refused with the ordinary message (`Invalid value '2023-02-29' for date field "fDate". Expected format: 'YYYY-MM-DD'`), not a different class (`500`). `2024-05-01T12:00:00.123Z` (with milliseconds) is **accepted** and answers `"2024-05-01"` (`501`); `2024-05-01T12:00:00+00:00` and `2024-05-01T23:00:00-05:00` are refused (offsets are refused even when the UTC date would be the same day: `502, 503`); `banana` is refused; **`20240501` is accepted** and answers `"2024-05-01"` (`499`).
- **DATE_TIME**: `yesterday`, `2024-13-01T00:00:00Z` and `2023-02-29T00:00:00Z` are refused (`505, 506, 509`); `2024-05-01 12:00:00+00` (space, short offset) is **accepted** -> `2024-05-01T12:00:00.000Z`; `2024-05-01T12:00:00` (no zone) is **accepted** and read as UTC -> `2024-05-01T12:00:00.000Z` (`507, 508`; the reference server's own time zone may be what decides this).

### 10.3 A6 - options

Files 1317-1327 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 1317 | `{"fMultiSelect":["ONE","ONE"]}` | accepted; answer: fMultiSelect = `["ONE","ONE"]` |
| 1318 | `{"fMultiSelect":["ONE",""]}` | **refused** `Invalid value [ 'ONE', '' ] for multi select field "fMultiSelect"` |
| 1319 | `{"fSelect":"one"}` | **refused** `Invalid value "one" for field "fSelect". Valid values are: ONE, TWO, THREE` |
| 1320 | `{"fMultiSelect":["one"]}` | **refused** `Invalid value [ 'one' ] for multi select field "fMultiSelect"` |
| 1322 | `{"fOrdSelect":"BOGUS"}` | **refused** `Invalid value "BOGUS" for field "fOrdSelect". Valid values are: ALPHA, MID, ZETA` |
| 1324 | `{"fOrdSelect":"BOGUS"}` | **refused** `Invalid value "BOGUS" for field "fOrdSelect". Valid values are: ZETA, ALPHA, MID` |
| 1326 | `{"fOrdSelect":"BOGUS"}` | **refused** `Invalid value "BOGUS" for field "fOrdSelect". Valid values are: ZETA, ALPHA, MID` |
| 1327 | `{"fOrdSelect":"ALPHA"}` | accepted (record created) |

- `fMultiSelect ["ONE","ONE"]` is **accepted and kept as two items** (`1317`). `["ONE",""]` is refused: `Invalid value [ 'ONE', '' ] for multi select field "fMultiSelect"`. `fSelect "one"` is refused (`Invalid value "one" for field "fSelect". Valid values are: ONE, TWO, THREE`); `["one"]` is refused likewise. Option values are case-sensitive.
- **The order of the "Valid values" list is the options' `position` order, not the order they were declared in.** The field `fOrdSelect` was created with the options listed ZETA (position 2), ALPHA (0), MID (1): the message lists `ALPHA, MID, ZETA` (`1322`). After the positions were changed to ZETA 0, ALPHA 1, MID 2 (`1323`) it lists `ZETA, ALPHA, MID` (`1324`). Sending the same options in another array order with the positions unchanged does not change the list (`1325`, `1326`).

### 10.4 A7 - UUID form

Files 510-518 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 510 | `{"fUuid":"11111111-1111-1111-1111-111111111111"}` | **refused** `Invalid UUID value '11111111-1111-1111-1111-111111111111' for field "fUuid"` |
| 511 | `{"fUuid":"22222222-2222-4222-8222-22222222222A"}` | accepted; answer: fUuid = `22222222-2222-4222-8222-22222222222a` |
| 512 | `{"fRelationId":"11111111-1111-1111-1111-111111111111"}` | **refused** `Invalid UUID value '11111111-1111-1111-1111-111111111111' for field "fRelationId"` |
| 513 | `{"fRelationId":"20202020-A000-4485-94DE-70C2A98DAEF2"}` | accepted; answer: fRelationId = `20202020-a000-4485-94de-70c2a98daef2` |
| 514 | `{"fRelationId":"22222222-2222-4222-8222-22222222222A"}` | **refused** `insert or update on table "_eckProbe" violates foreign key constraint "FK_8c705e472885cb8a59b77971900"` `BAD_USER_INPUT` (no subCode) |
| 515 | `{"id":"11111111-1111-1111-1111-111111111111"}` | **refused** `Value "11111111-1111-1111-1111-111111111111" is not a valid UUID` `BAD_USER_INPUT` / `INVALID_QUERY_INPUT` |
| 516 | `{"id":"22222222-2222-4222-8222-22222222222A"}` | accepted; answer: id = `22222222-2222-4222-8222-22222222222a` |
| 517 | `{"id":"not-a-uuid"}` | **refused** `Value "not-a-uuid" is not a valid UUID` `BAD_USER_INPUT` / `INVALID_QUERY_INPUT` |
| 518 | `{"id":"22222222-2222-4222-8222-22222222222a"}` | **refused** `A duplicate entry was detected: unique constraint _eckProbe._eckProbe_pkey was violated` `BAD_USER_INPUT` (no subCode) |

- **`11111111-1111-1111-1111-111111111111` is refused** for `fUuid` and `fRelationId` (`Invalid UUID value '11111111-1111-1111-1111-111111111111' for field "fUuid"`): the check is stricter than a pattern of hex digits (the variant digit of this value is `1`; it was not tried which other values pass). For `id` the same value is refused with a **different message and subCode**: `Value "11111111-1111-1111-1111-111111111111" is not a valid UUID`, `BAD_USER_INPUT` / `INVALID_QUERY_INPUT` (`515`); `id: "not-a-uuid"` gives the same message form (`517`).
- **Upper case is accepted and lower-cased**: `fUuid "22222222-2222-4222-8222-22222222222A"` answers `...22222a` (`511`); the company id in capitals as `fRelationId` answers the lower-case id (`513`); `id` in capitals is stored lower-case: the same id in lower case afterwards is a duplicate (`516, 518`).
- A well-formed id of no company in `fRelationId` (here in capitals) is refused by Postgres: `insert or update on table "_eckProbe" violates foreign key constraint "FK_..."`, no `subCode` (`514`; as 151).

### 10.5 A8 - system fields with values

Files 519-528 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 519 | `{"createdBy":{"source":"MANUAL"}}` | accepted; answer: createdBy = `{"source":"MANUAL","workspaceMemberId":null,"name":"eck-r1-test","context":{"provider":null,"applicationId":null,"workflowId":null}}` |
| 520 | `{"updatedAt":"2024-05-01T12:00:00Z"}` | accepted; answer: updatedAt = `2024-05-01T12:00:00.000Z` |
| 521 | `{"deletedAt":"2024-05-01T12:00:00Z"}` | accepted; answer: deletedAt = `2024-05-01T12:00:00.000Z` |
| 524 | `{"position":"x"}` | **refused** `Invalid position value 'x' for field "position"` |
| 525 | `{"createdAt":""}` | **refused** `Invalid value '' for date-time field "createdAt". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 526 | `{"createdAt":"yesterday"}` | **refused** `Invalid value 'yesterday' for date-time field "createdAt". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 527 | `{"updatedBy":{"source":"MANUAL"}}` | accepted; answer: updatedBy = `{"source":"API","workspaceMemberId":null,"name":"eck-r1-test","context":{"provider":null,"applicationId":null,"workflowId":null}}` |
| 528 | `{"createdBy":{"source":"WEBHOOK","context":{"provider":"p"}}}` | accepted; answer: createdBy = `{"source":"WEBHOOK","workspaceMemberId":null,"name":"eck-r1-test","context":{"provider":"p","applicationId":null,"workflowId":null}}` |

- **`createdBy`**: the client's `source` **and** `context` are kept (`{source:"MANUAL"}` answers `source "MANUAL"`; `{source:"WEBHOOK", context:{provider:"p"}}` keeps both); `name` and `workspaceMemberId` stay the server's (`name` is the API key's name) (`519, 528`). **`updatedBy`** sent on create is ignored: the answer is the server's actor (`527`).
- **`updatedAt` sent on create is kept** (`2024-05-01T12:00:00.000Z`, `520`) - the first round saw only `createdAt` kept. **`deletedAt` sent on create is accepted: the record is created already soft-deleted** (answer `deletedAt "2024-05-01T12:00:00.000Z"`; a find-many without a `deletedAt` filter then finds 0 records, with `deletedAt is NOT_NULL` it finds 1: `522, 523`).
- `position: "x"` -> `Invalid position value 'x' for field "position"`; `createdAt: ""` and `"yesterday"` -> `Invalid value '' for date-time field "createdAt". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` (the value shown as `'yesterday'`).

### 10.6 A10 - relation objects

Files 529-546 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 529 | `{"fRelation":{"connect":{"where":{"id":"20202020-a000-4485-94de-70c2a98daef2"}}}}` | accepted; answer: fRelation = `{"id":"20202020-a000-4485-94de-70c2a98daef2"}` |
| 530 | `{"fRelation":{"connect":{"where":{"id":"33333333-3333-4333-8333-333333333333"}}}}` | **refused** `Expected 1 record to connect to fRelation, but found 0 for id = 33333333-3333-4333-8333-333333333333` `BAD_USER_INPUT` (no subCode) |
| 531 | `{"fRelation":{"create":{"name":5}}}` | **refused** `Invalid string value 5 for text field "name"` |
| 532 | `{"fRelation":{"create":{"zzz":1}}}` | **refused** `Object company doesn't have any "zzz" field.` |
| 533 | `{"fRelation":{"disconnect":true}}` | accepted; answer: fRelation = `null` |
| 534 | `{"fRelation":{"disconnect":{"where":{"id":"20202020-a000-4485-94de-70c2a98daef2"}}}}` | **refused** `Column "fRelation" does not exist on "eckProbe"` `BAD_USER_INPUT` (no subCode) |
| 535 | `{"fRelation":{"connect":{"where":{"id":"20202020-a000-4485-94de-70c2a98daef2"}},"disconnect":true}}` | **refused** `Cannot have both connect and disconnect for the same relation field fRelation.` `BAD_USER_INPUT` (no subCode) |
| 536 | `{"fRelation":{"connect":{"where":{"id":"20202020-a000-4485-94de-70c2a98daef2"}}},"fRelationId":"20202020-a018-492d-89de-f9cd4ee80437"}` | **refused** `fRelation and fRelationId cannot be both provided.` `BAD_USER_INPUT` (no subCode) |
| 537 | `{"fMorphRelationCompany":{"connect":{"where":{"id":"20202020-a000-4485-94de-70c2a98daef2"}}}}` | accepted; answer: fMorphRelationCompany = `{"id":"20202020-a000-4485-94de-70c2a98daef2"}` |
| 538 | `{"fMorphRelationCompany":{"disconnect":true}}` | accepted; answer: fMorphRelationCompany = `null` |
| 539 | `{"fMorphRelationCompany":{"disconnect":{"where":{"id":"20202020-a000-4485-94de-70c2a98daef2"}}}}` | **refused** `Column "fMorphRelationCompany" does not exist on "eckProbe"` `BAD_USER_INPUT` (no subCode) |
| 540 | `{"fMorphRelation":null}` | **refused** `Object eckProbe doesn't have any "fMorphRelation" field.` |
| 541 | `{"attachments":[]}` | **refused** `One-to-many relation attachments field does not support write operations.` |

- **`connect`** works: `{connect:{where:{id}}}` answers `fRelation {id}` (and the same for the morph field) (`529, 537`); a missing target is `Expected 1 record to connect to fRelation, but found 0 for id = <id>` (`BAD_USER_INPUT`, no `subCode`, `530`).
- **`disconnect` is a Boolean** in the input type (introspection, `405`): `{disconnect:true}` is accepted and `fRelation` answers `null` (`533, 538`). The form the draft wrote, `{disconnect:{where:{id}}}`, is refused: `Column "fRelation" does not exist on "eckProbe"` (`534, 539`).
- `connect` together with `disconnect`: `Cannot have both connect and disconnect for the same relation field fRelation.`; `fRelation` together with `fRelationId`: `fRelation and fRelationId cannot be both provided.` (both `BAD_USER_INPUT`, no `subCode`).
- **`create` was not run with a valid payload**: it would create a company, and the task allows no record outside `eckProbe`. Only refusals were recorded: `{create:{name:5}}` -> `Invalid string value 5 for text field "name"`; `{create:{zzz:1}}` -> `Object company doesn't have any "zzz" field.` (`531, 532`). What `create` does with a valid payload is **not settled**.
- `data: {fMorphRelation: null}` (the head): `Object eckProbe doesn't have any "fMorphRelation" field.` `BAD_USER_INPUT` / `INVALID_ARGS_DATA`; `data: {attachments: []}`: `One-to-many relation attachments field does not support write operations.` `BAD_USER_INPUT` / `INVALID_ARGS_DATA` (`540, 541`).
- On **update** `connect` (to another company), `disconnect: true`, and `connect` again are all accepted (`543-543`).

### 10.7 A-unknown key - unknown key; two invalid fields

Files 547-573 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 547 | `{"zzz":1}` | **refused** `Object eckProbe doesn't have any "zzz" field.` |
| 548 | `inline literal: mutation { createEckProbe(data: { name: "w2-D2-zzz-inline", zzz: 1 }) { id } }` | **refused** `Object eckProbe doesn't have any "zzz" field.` |
| 549 | `{"fFullName":{"middleName":"x"}}` | **refused** `Invalid subfield middleName for full name field "fFullName"` |
| 550 | `inline literal: mutation { createEckProbe(data: { name: "w2-D2-mn-inline", fFullName: { middleName: "x" } }) { id } }` | **refused** `Invalid subfield middleName for full name field "fFullName"` |
| 551 | `{"zzz":null}` | **refused** `Object eckProbe doesn't have any "zzz" field.` |
| 555 | `{"fText":123,"fNumber":"x"}` | **refused** `Invalid string value 123 for text field "fText"` |
| 556 | `{"fNumber":"x","fText":123}` | **refused** `Invalid number value 'x' for field "fNumber"` |
| 557 | `{"fUuid":"x","fBoolean":"x"}` | **refused** `Invalid UUID value 'x' for field "fUuid"` |
| 558 | `{"fBoolean":"x","fUuid":"x"}` | **refused** `Invalid boolean value 'x' for field "fBoolean"` |
| 559 | `{"fSelect":"FOUR","fDate":"x"}` | **refused** `Invalid value "FOUR" for field "fSelect". Valid values are: ONE, TWO, THREE` |
| 560 | `{"fDate":"x","fSelect":"FOUR"}` | **refused** `Invalid value 'x' for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 561 | `{"fNumber":"x","fUuid":"x"}` | **refused** `Invalid number value 'x' for field "fNumber"` |
| 562 | `{"fUuid":"x","fNumber":"x"}` | **refused** `Invalid UUID value 'x' for field "fUuid"` |
| 563 | `{"zzz":1,"fNumber":"x"}` | **refused** `Object eckProbe doesn't have any "zzz" field.` |
| 564 | `{"fNumber":"x","zzz":1}` | **refused** `Invalid number value 'x' for field "fNumber"` |
| 565 | `{"fFullName":{"middleName":"x"},"fNumber":"x"}` | **refused** `Invalid subfield middleName for full name field "fFullName"` |
| 566 | `{"fNumber":"x","fFullName":{"middleName":"x"}}` | **refused** `Invalid number value 'x' for field "fNumber"` |
| 567 | `{"fAddress":{"addressLat":"x"},"fText":123}` | **refused** `Invalid number value NaN for field "fAddress.addressLat"` |
| 568 | `{"fText":123,"fAddress":{"addressLat":"x"}}` | **refused** `Invalid string value 123 for text field "fText"` |
| 569 | `{"fEmails":{"primaryEmail":"not an email"},"fLinks":{"primaryLinkUrl":"not a url"}}` | **refused** `Invalid string value 'not an email' for email field "fEmails.primaryEmail"` |
| 570 | `{"fLinks":{"primaryLinkUrl":"not a url"},"fEmails":{"primaryEmail":"not an email"}}` | **refused** `The URL of the link is not valid` `BAD_USER_INPUT` / `INVALID_URL` |
| 571 | `{"fCurrency":{"amountMicros":1,"currencyCode":"ZZZ"},"fPhones":{"primaryPhoneNumber":"999"}}` | **refused** `Invalid currency code "ZZZ" for currency field "fCurrency"` |
| 572 | `{"fPhones":{"primaryPhoneNumber":"999"},"fCurrency":{"amountMicros":1,"currencyCode":"ZZZ"}}` | **refused** `Provided phone number is invalid 999` `BAD_USER_INPUT` / `INVALID_PHONE_NUMBER` |
| 573 | `{"fAddress":{"addressLat":"x","addressLng":"y"}}` | **refused** `Invalid number value NaN for field "fAddress.addressLat"` |

- **An unknown key** is `Object eckProbe doesn't have any "zzz" field.`, `BAD_USER_INPUT` / `INVALID_ARGS_DATA`, HTTP 200 - a resolver error, **not** a GraphQL validation error: the same text comes back when `zzz` is written inline in the query (`547, 548`), with a `null` value (`551`), and on update (`553`). An unknown **part** of a composite: `Invalid subfield middleName for full name field "fFullName"` (`INVALID_ARGS_DATA`, `549`), also refused when the other part is valid (`845`).
- **Order**: the error reported is the one for the **first key in the order the client wrote the keys** - for both known fields and unknown keys. See D4.

### 10.8 B1 - create-path phone check

Files 574-575 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 574 | `{"fPhones":{"primaryPhoneNumber":"999"}}` | **refused** `Provided phone number is invalid 999` `BAD_USER_INPUT` / `INVALID_PHONE_NUMBER` |
| 575 | `{"fPhones":{"primaryPhoneNumber":"999","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+49"}}` | **refused** `Provided phone number is invalid 999` `BAD_USER_INPUT` / `INVALID_PHONE_NUMBER` |

- The create path refuses a bad number exactly as update does: `Provided phone number is invalid 999`, `BAD_USER_INPUT` / `INVALID_PHONE_NUMBER` (`574`); also when a country and calling code are sent with it (`575`).

### 10.9 B2 - phones, other shapes

Files 576-598 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 576 | `{"fPhones":{"primaryPhoneCountryCode":"DE"}}` | accepted; answer: fPhones = `{"primaryPhoneNumber":"","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"","additionalPhones":[]}` |
| 577 | `{"fPhones":{"primaryPhoneCallingCode":"+49"}}` | accepted; answer: fPhones = `{"primaryPhoneNumber":"","primaryPhoneCountryCode":"","primaryPhoneCallingCode":"+49","additionalPhones":[]}` |
| 578 | `{"fPhones":{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"DE"}}` | accepted; answer: fPhones = `{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+49","additionalPhones":[]}` |
| 579 | `{"fPhones":{"primaryPhoneNumber":"301234567","primaryPhoneCallingCode":"+49"}}` | accepted; answer: fPhones = `{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+49","additionalPhones":[]}` |
| 580 | `{"fPhones":{"primaryPhoneNumber":"301234567","primaryPhoneCallingCode":"49"}}` | accepted; answer: fPhones = `{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"49","additionalPhones":[]}` |
| 581 | `{"fPhones":{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+43"}}` | **refused** `Provided country code and calling code are conflicting` `BAD_USER_INPUT` / `CONFLICTING_PHONE_CALLING_CODE_AND_COUNTRY_CODE` |
| 582 | `{"fPhones":{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"AT","primaryPhoneCallingCode":"+49"}}` | **refused** `Provided country code and calling code are conflicting` `BAD_USER_INPUT` / `CONFLICTING_PHONE_CALLING_CODE_AND_COUNTRY_CODE` |
| 583 | `{"fPhones":{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"de","primaryPhoneCallingCode":"+49"}}` | **refused** `Invalid country code de` `BAD_USER_INPUT` / `INVALID_PHONE_COUNTRY_CODE` |
| 584 | `{"fPhones":{"primaryPhoneCountryCode":"ZZ"}}` | **refused** `Invalid country code ZZ` `BAD_USER_INPUT` / `INVALID_PHONE_COUNTRY_CODE` |
| 585 | `{"fPhones":{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"ZZ"}}` | **refused** `Invalid country code ZZ` `BAD_USER_INPUT` / `INVALID_PHONE_COUNTRY_CODE` |
| 586 | `{"fPhones":{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"ZZ","primaryPhoneCallingCode":"+49"}}` | **refused** `Invalid country code ZZ` `BAD_USER_INPUT` / `INVALID_PHONE_COUNTRY_CODE` |
| 587 | `{"fPhones":{"primaryPhoneNumber":"030 1234567","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+49"}}` | accepted; answer: fPhones = `{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+49","additionalPhones":[]}` |
| 588 | `{"fPhones":{"primaryPhoneNumber":"030 1234567"}}` | **refused** `Provided phone number is invalid 030 1234567` `BAD_USER_INPUT` / `INVALID_PHONE_NUMBER` |
| 589 | `{"fPhones":{"primaryPhoneNumber":"+49301234567"}}` | accepted; answer: fPhones = `{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+49","additionalPhones":[]}` |
| 590 | `{"fPhones":{"primaryPhoneNumber":"+49301234567","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+49"}}` | accepted; answer: fPhones = `{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+49","additionalPhones":[]}` |
| 591 | `{"fPhones":{"primaryPhoneNumber":"301234567"}}` | **refused** `Provided phone number is invalid 301234567` `BAD_USER_INPUT` / `INVALID_PHONE_NUMBER` |
| 592 | `{"fPhones":{"additionalPhones":[{"number":"999","callingCode":"+49","countryCode":"DE"}]}}` | **refused** `Provided phone number is invalid 999` `BAD_USER_INPUT` / `INVALID_PHONE_NUMBER` |
| 593 | `{"fPhones":{"additionalPhones":[{"number":"1234567","countryCode":"DE"}]}}` | accepted; answer: fPhones = `{"primaryPhoneNumber":"","primaryPhoneCountryCode":"","primaryPhoneCallingCode":"","additionalPhones":[{"number":"1234567","callingCode":"+49","countryCode":"DE"}]}` |
| 594 | `{"fPhones":{"additionalPhones":[{"number":"1234567","callingCode":"+49"}]}}` | accepted; answer: fPhones = `{"primaryPhoneNumber":"","primaryPhoneCountryCode":"","primaryPhoneCallingCode":"","additionalPhones":[{"number":"1234567","callingCode":"+49","countryCode":"DE"}]}` |
| 595 | `{"fPhones":{"additionalPhones":[{"number":"1234567"}]}}` | **refused** `Provided phone number is invalid 1234567` `BAD_USER_INPUT` / `INVALID_PHONE_NUMBER` |
| 596 | `{"fPhones":{"additionalPhones":[{"callingCode":"+49","countryCode":"DE"}]}}` | accepted; answer: fPhones = `{"primaryPhoneNumber":"","primaryPhoneCountryCode":"","primaryPhoneCallingCode":"","additionalPhones":[]}` |
| 597 | `{"fPhones":{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+49","additionalPhones":[{"number":"1234567","callingCode":"+49","countryCode":"DE"}]}}` | accepted; answer: fPhones = `{"primaryPhoneNumber":"301234567","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+49","additionalPhones":[{"number":"1234567","callingCode":"+49","countryCode":"DE"}]}` |
| 598 | `{"fPhones":{"additionalPhones":[{"number":"1234567","callingCode":"+49","countryCode":"DE"},{"number":"7654321","callingCode":"+49","countryCode":"DE"}]}}` | accepted; answer: fPhones = `{"primaryPhoneNumber":"","primaryPhoneCountryCode":"","primaryPhoneCallingCode":"","additionalPhones":[{"number":"1234567","callingCode":"+49","countryCode":"DE"},{"number":"7654321","callingCode":"+49","countryCode":"DE"}]}` |

- **The calling code is derived from the country, and the country from the calling code**: number `301234567` + country `DE` stores calling code `+49` (`578`); number + `+49` stores country `DE` (`579`); with `"49"` (no plus) the calling code stays `"49"` and the country is `DE` (`580`, as 160).
- **The number is normalised**: `"030 1234567"` with `DE` / `+49` is stored `"301234567"` (`587`); `"+49301234567"` alone is accepted and stored `301234567` with `DE` and `+49` (`589`). Without a country or calling code a national number is refused: `"301234567"` alone and `"030 1234567"` alone -> `Provided phone number is invalid ...` (`591, 588`).
- **Country alone or calling code alone is accepted** without a number (`576, 577`; nothing is derived then). **A country that is not a country**: `Invalid country code ZZ`, `BAD_USER_INPUT` / `INVALID_PHONE_COUNTRY_CODE`; `de` in lower case gives the same (`584, 583`). **A country and a calling code that disagree** (`DE` with `+43`, `AT` with `+49`): `Provided country code and calling code are conflicting`, `BAD_USER_INPUT` / `CONFLICTING_PHONE_CALLING_CODE_AND_COUNTRY_CODE` (`581, 582`).
- **`additionalPhones` items** go through the same check: an invalid number is refused (`592`); an item **without `callingCode` or without `countryCode` is accepted and the missing one is derived** (stored `{number:"1234567", callingCode:"+49", countryCode:"DE"}`, `593, 594`); an item with the number only is refused (`595`); **an item without a number is dropped silently** (`additionalPhones` answers `[]`, `596`).

### 10.10 B3 - e-mail

Files 599-608 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 599 | `{"fEmails":{"additionalEmails":["not an email"]}}` | **refused** `Invalid string value 'not an email' for email field "fEmails.additionalEmails"` |
| 600 | `{"fEmails":{"primaryEmail":"a@b"}}` | accepted; answer: fEmails = `{"primaryEmail":"a@b","additionalEmails":[]}` |
| 601 | `{"fEmails":{"primaryEmail":"A@B.COM"}}` | accepted; answer: fEmails = `{"primaryEmail":"a@b.com","additionalEmails":[]}` |
| 602 | `{"fEmails":{"primaryEmail":" a@b.co"}}` | **refused** `Invalid string value ' a@b.co' for email field "fEmails.primaryEmail"` |
| 603 | `{"fEmails":{"primaryEmail":"a@b.co "}}` | **refused** `Invalid string value 'a@b.co ' for email field "fEmails.primaryEmail"` |
| 604 | `{"fEmails":{"additionalEmails":["X@Y.COM"," z@y.co"]}}` | **refused** `Invalid string value ' z@y.co' for email field "fEmails.additionalEmails"` |
| 605 | `{"fEmails":{"additionalEmails":["ok@example.com","nope"]}}` | **refused** `Invalid string value 'nope' for email field "fEmails.additionalEmails"` |
| 606 | `{"fEmails":{"additionalEmails":[""]}}` | accepted; answer: fEmails = `{"primaryEmail":"","additionalEmails":[""]}` |
| 607 | `{"fEmails":{"primaryEmail":"d@example.com","additionalEmails":["d@example.com"]}}` | accepted; answer: fEmails = `{"primaryEmail":"d@example.com","additionalEmails":["d@example.com"]}` |
| 608 | `{"fEmails":{"primaryEmail":"first.last+tag@mail.example.co.uk"}}` | accepted; answer: fEmails = `{"primaryEmail":"first.last+tag@mail.example.co.uk","additionalEmails":[]}` |

- An invalid item of `additionalEmails` is refused with the primary's message and the part in the path: `Invalid string value 'not an email' for email field "fEmails.additionalEmails"`, `INVALID_ARGS_DATA` (`599, 605`).
- `a@b` is accepted as is (`600`). **`A@B.COM` is stored lower-case** (`a@b.com`, `601`). **No trimming**: `" a@b.co"` and `"a@b.co "` are refused (`602, 603`). An item `""` in `additionalEmails` is accepted and kept (`[""]`, `606`); a primary repeated in `additionalEmails` is kept as given.
- Whether items of `additionalEmails` are also lower-cased was not seen (the probe with an upper-case item also carried a spaced item and was refused: `604`).

### 10.11 B4 - links

Files 609-623 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 609 | `{"fLinks":{"secondaryLinks":[{"label":"x","url":"not a url"}]}}` | **refused** `The URL of the link is not valid` `BAD_USER_INPUT` / `INVALID_URL` |
| 610 | `{"fLinks":{"primaryLinkUrl":"example.com"}}` | accepted; answer: fLinks = `{"primaryLinkLabel":"","primaryLinkUrl":"example.com","secondaryLinks":[]}` |
| 611 | `{"fLinks":{"primaryLinkUrl":"http://x"}}` | **refused** `The URL of the link is not valid` `BAD_USER_INPUT` / `INVALID_URL` |
| 612 | `{"fLinks":{"secondaryLinks":[{"url":"https://example.com/a"}]}}` | accepted; answer: fLinks = `{"primaryLinkLabel":"","primaryLinkUrl":"https://example.com/a","secondaryLinks":[]}` |
| 613 | `{"fLinks":{"secondaryLinks":[{"label":"x"}]}}` | accepted; answer: fLinks = `{"primaryLinkLabel":"","primaryLinkUrl":"","secondaryLinks":[]}` |
| 614 | `{"fLinks":{"primaryLinkUrl":"https://example.com/"}}` | accepted; answer: fLinks = `{"primaryLinkLabel":"","primaryLinkUrl":"https://example.com","secondaryLinks":[]}` |
| 615 | `{"fLinks":{"primaryLinkUrl":"https://example.com"}}` | accepted; answer: fLinks = `{"primaryLinkLabel":"","primaryLinkUrl":"https://example.com","secondaryLinks":[]}` |
| 616 | `{"fLinks":{"primaryLinkUrl":"HTTPS://EXAMPLE.COM/Path?Q=1#Frag"}}` | accepted; answer: fLinks = `{"primaryLinkLabel":"","primaryLinkUrl":"https://example.com/Path?Q=1#Frag","secondaryLinks":[]}` |
| 617 | `{"fLinks":{"primaryLinkUrl":" https://example.com "}}` | accepted; answer: fLinks = `{"primaryLinkLabel":"","primaryLinkUrl":"https://example.com","secondaryLinks":[]}` |
| 618 | `{"fLinks":{"primaryLinkUrl":"ftp://example.com/a"}}` | **refused** `The URL of the link is not valid` `BAD_USER_INPUT` / `INVALID_URL` |
| 619 | `{"fLinks":{"primaryLinkUrl":"javascript:alert(1)"}}` | **refused** `The URL of the link is not valid` `BAD_USER_INPUT` / `INVALID_URL` |
| 620 | `{"fLinks":{"primaryLinkUrl":"mailto:a@example.com"}}` | accepted; answer: fLinks = `{"primaryLinkLabel":"","primaryLinkUrl":"nulla@example.com","secondaryLinks":[]}` |
| 621 | `{"fLinks":{"primaryLinkUrl":"www.example.com"}}` | accepted; answer: fLinks = `{"primaryLinkLabel":"","primaryLinkUrl":"www.example.com","secondaryLinks":[]}` |
| 622 | `{"fLinks":{"primaryLinkLabel":"only a label"}}` | accepted; answer: fLinks = `{"primaryLinkLabel":"","primaryLinkUrl":"","secondaryLinks":[]}` |
| 623 | `{"fLinks":{"secondaryLinks":[{"label":"a","url":"https://example.com/a"},{"label":"b","url":"https://example.com/b"}]}}` | accepted; answer: fLinks = `{"primaryLinkLabel":"a","primaryLinkUrl":"https://example.com/a","secondaryLinks":[{"label":"b","url":"https://example.com/b"}]}` |

- An invalid `secondaryLinks[].url` is refused like the primary: `The URL of the link is not valid`, `BAD_USER_INPUT` / `INVALID_URL` (`609`).
- **`example.com` and `www.example.com` are accepted and kept as given** (no scheme added); `http://x` is refused; `ftp://example.com/a` and `javascript:alert(1)` are refused (`610, 621, 611, 618, 619`). **`mailto:a@example.com` is accepted and stored as `nulla@example.com`** (`620`) - recorded as seen.
- **The URL is normalised**: a trailing slash is removed (`https://example.com/` -> `https://example.com`), surrounding spaces are trimmed, scheme and host are lower-cased and the path, query and fragment are kept (`HTTPS://EXAMPLE.COM/Path?Q=1#Frag` -> `https://example.com/Path?Q=1#Frag`) (`614, 617, 616`).
- **Create also promotes**: `secondaryLinks:[{url}]` alone gives `primaryLinkUrl` = that url and `secondaryLinks []` (`612`); two items and no primary give the first as primary and the second as the only secondary (`623`); an item with a label and no url gives all-empty (`613`); **`primaryLinkLabel` alone gives an empty label** - a label without a url is dropped (`622`).

### 10.12 B5 - currency codes and amounts

Files 624-825 (as listed in `probe-write-index.json`).

**Currency codes.** One create per code (the server refuses a request that names one root resolver twice, aliases included, and allows 20 root resolvers, so a batch cannot carry them): 185 candidates, the ISO 4217 list (active and a few retired codes) plus `BTC`, `XBT`, `USDT`, `ZZZ` - files 640-824 (one per code, `create-cur-<CODE>`). **Accepted (152):** AED AFN ALL AMD AOA ARS AUD AWG AZN BAM BBD BDT BGN BHD BIF BMD BND BOB BRL BSD BTN BWP BYN BZD CAD CDF CHF CLF CLP CNY COP CRC CUP CVE CZK DJF DKK DOP DZD EGP ERN ETB EUR FJD FKP GBP GEL GHS GIP GMD GNF GTQ GYD HKD HNL HTG HUF IDR ILS INR IQD IRR ISK JMD JOD JPY KES KGS KHR KMF KPW KRW KWD KYD KZT LAK LBP LKR LRD LSL LYD MAD MDL MGA MKD MMK MNT MOP MRU MUR MVR MWK MXN MYR MZN NAD NGN NIO NOK NPR NZD OMR PAB PEN PGK PHP PKR PLN PYG QAR RON RSD RUB RWF SAR SBD SCR SDG SEK SGD SHP SLE SOS SRD SSP STN SVC SYP SZL THB TJS TMT TND TOP TRY TTD TWD TZS UAH UGX USD UYU UZS VES VND VUV WST XCD XOF YER ZAR ZMW. **Refused (33), all with `Invalid currency code "<CODE>" for currency field "fCurrency"`, `BAD_USER_INPUT` / `INVALID_ARGS_DATA`:** ANG BOV CHE CHW COU CUC HRK MXV SLL USN UYI UYW VED XAF XAG XAU XBA XBB XBC XBD XDR XPD XPF XPT XSU XTS XUA XXX ZWL BTC XBT USDT ZZZ. (The records the accepted codes made were destroyed in the same run, `825`.)

| File | Sent | Answer |
|---|---|---|
| 624 | `{"fCurrency":{"amountMicros":5}}` | accepted; answer: fCurrency = `{"amountMicros":5,"currencyCode":null}` |
| 625 | `{"fCurrency":{"currencyCode":"EUR"}}` | accepted; answer: fCurrency = `{"amountMicros":null,"currencyCode":"EUR"}` |
| 626 | `{"fCurrency":{"amountMicros":"5","currencyCode":"EUR"}}` | accepted; answer: fCurrency = `{"amountMicros":5,"currencyCode":"EUR"}` |
| 627 | `{"fCurrency":{"amountMicros":1.5,"currencyCode":"EUR"}}` | accepted; answer: fCurrency = `{"amountMicros":1,"currencyCode":"EUR"}` |
| 628 | `{"fCurrency":{"amountMicros":-5,"currencyCode":"EUR"}}` | accepted; answer: fCurrency = `{"amountMicros":-5,"currencyCode":"EUR"}` |
| 629 | `{"fCurrency":{"amountMicros":9007199254740993,"currencyCode":"EUR"}}` | accepted; answer: fCurrency = `{"amountMicros":9007199254740992,"currencyCode":"EUR"}` |
| 630 | `{"fCurrency":{"amountMicros":1e21,"currencyCode":"EUR"}}` | accepted; answer: fCurrency = `{"amountMicros":1e+21,"currencyCode":"EUR"}` |
| 631 | `{"fCurrency":{"amountMicros":"123456789012345678901234567890","currencyCode":"EUR"}}` | accepted; answer: fCurrency = `{"amountMicros":1.2345678901234568e+29,"currencyCode":"EUR"}` |
| 632 | `{"fCurrency":{"amountMicros":"x","currencyCode":"EUR"}}` | **refused** `Invalid number value NaN for field "fCurrency.amountMicros"` |
| 633 | `{"fAddress":{"addressLat":"x"}}` | **refused** `Invalid number value NaN for field "fAddress.addressLat"` |
| 634 | `{"fAddress":{"addressLat":"1.5"}}` | accepted; answer: fAddress = `{"addressStreet1":"","addressStreet2":"","addressCity":"","addressPostcode":"","addressState":"","addressCountry":"","addressLat":1.5,"addressLng":null}` |
| 635 | `{"fAddress":{"addressLat":999}}` | accepted; answer: fAddress = `{"addressStreet1":"","addressStreet2":"","addressCity":"","addressPostcode":"","addressState":"","addressCountry":"","addressLat":999,"addressLng":null}` |
| 636 | `{"fAddress":{"addressLng":999}}` | accepted; answer: fAddress = `{"addressStreet1":"","addressStreet2":"","addressCity":"","addressPostcode":"","addressState":"","addressCountry":"","addressLat":null,"addressLng":999}` |
| 637 | `{"fAddress":{"addressLat":1}}` | accepted; answer: fAddress = `{"addressStreet1":"","addressStreet2":"","addressCity":"","addressPostcode":"","addressState":"","addressCountry":"","addressLat":1,"addressLng":null}` |
| 638 | `{"fAddress":{"addressLat":1.0000000000000001}}` | accepted; answer: fAddress = `{"addressStreet1":"","addressStreet2":"","addressCity":"","addressPostcode":"","addressState":"","addressCountry":"","addressLat":1,"addressLng":null}` |
| 639 | `{"fAddress":{"addressLat":null,"addressLng":1}}` | accepted; answer: fAddress = `{"addressStreet1":"","addressStreet2":"","addressCity":"","addressPostcode":"","addressState":"","addressCountry":"","addressLat":null,"addressLng":1}` |

- `{amountMicros: 5}` without a code is accepted (`currencyCode` answers `null`, `624`); a code without an amount likewise (`amountMicros null`).
- **`amountMicros` as a string `"5"` is accepted and answers `5`**; `"x"` is refused with `Invalid number value NaN for field "fCurrency.amountMicros"` (the value shown as `NaN`, not as the input; `626, 632`); `-5` is kept; **`1.5` answers `1`** (`627`); `9007199254740993` answers `9007199254740992` and `1e21` answers `1e+21` (a double, not kept exactly; `629, 630`); the string `"123456789012345678901234567890"` answers `1.2345678901234568e+29`.
- `addressLat: "x"` -> `Invalid number value NaN for field "fAddress.addressLat"`; `"1.5"` is accepted -> `1.5`; `999` is accepted (no range check, also `addressLng: 999`); `1.0000000000000001` answers `1` (`633, 634, 635, 636, 638`).

### 10.13 B6 - composite kinds

Files 826-845 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 826 | `{"fFullName":"Ada"}` | **refused** `Invalid object value 'Ada' for field "fFullName"` |
| 827 | `{"fFullName":[]}` | accepted; answer: fFullName = `{"firstName":"","lastName":""}` |
| 828 | `{"fFullName":{"firstName":5}}` | **refused** `Invalid string value 5 for text field "fFullName.firstName"` |
| 829 | `{"fFullName":{"firstName":true}}` | **refused** `Invalid string value true for text field "fFullName.firstName"` |
| 830 | `{"fFullName":{"lastName":[]}}` | **refused** `Invalid string value [] for text field "fFullName.lastName"` |
| 831 | `{"fFullName":{"middleName":"x"}}` | **refused** `Invalid subfield middleName for full name field "fFullName"` |
| 832 | `{"fAddress":{"addressLat":"x"}}` | **refused** `Invalid number value NaN for field "fAddress.addressLat"` |
| 833 | `{"fAddress":{"addressCity":5}}` | **refused** `Invalid string value 5 for text field "fAddress.addressCity"` |
| 834 | `{"fAddress":"Berlin"}` | **refused** `Invalid object value 'Berlin' for field "fAddress"` |
| 835 | `{"fCurrency":{"amountMicros":"x"}}` | **refused** `Invalid number value NaN for field "fCurrency.amountMicros"` |
| 836 | `{"fCurrency":{"currencyCode":5}}` | **refused** `Invalid string value 5 for text field "fCurrency.currencyCode"` |
| 837 | `{"fCurrency":"EUR"}` | **refused** `Invalid object value 'EUR' for field "fCurrency"` |
| 838 | `{"fEmails":{"primaryEmail":5}}` | **refused** `Invalid string value 5 for email field "fEmails.primaryEmail"` |
| 839 | `{"fEmails":"a@b.co"}` | **refused** `Invalid object value 'a@b.co' for field "fEmails"` |
| 840 | `{"fPhones":{"primaryPhoneNumber":5}}` | **refused** `Invalid string value 5 for text field "fPhones.primaryPhoneNumber"` |
| 841 | `{"fLinks":{"primaryLinkLabel":5}}` | **refused** `Invalid string value 5 for text field "fLinks.primaryLinkLabel"` |
| 842 | `{"fLinks":{"primaryLinkUrl":5}}` | **refused** `Invalid string value 5 for text field "fLinks.primaryLinkUrl"` |
| 843 | `{"fRichText":{"markdown":5}}` | **refused** `Invalid string value 5 for text field "fRichText.markdown"` |
| 844 | `{"fActor":{"source":5}}` | **refused** `Invalid string value 5 for text field "fActor.source"` |
| 845 | `{"fFullName":{"firstName":"Ada","middleName":"x"}}` | **refused** `Invalid subfield middleName for full name field "fFullName"` |

- A **string where a composite is declared**: `Invalid object value 'Ada' for field "fFullName"` (also `fAddress`, `fCurrency`, `fEmails`); an **empty array** `[]` for `fFullName` is **accepted** and reads as the empty form (`826, 834, 837, 839, 827`).
- A **text part** of the wrong kind: `Invalid string value 5 for text field "fFullName.firstName"` (the same form for `true`, `[]`, and for the parts of Address, Currency (`currencyCode`), Phones, Links, RichText `markdown`, Actor `source`); for an e-mail part it is `Invalid string value 5 for email field "fEmails.primaryEmail"`.
- A **number part** of the wrong kind: `Invalid number value NaN for field "fCurrency.amountMicros"`, `... "fAddress.addressLat"` (`NaN`, as in B5).
- An **unknown part**: `Invalid subfield middleName for full name field "fFullName"`, `INVALID_ARGS_DATA` (`831`).

### 10.14 B7 - rich text

Files 846-874 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 846 | `{"fRichText":{"markdown":"x","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"from tiptap\"}]}]}"}}` | accepted; answer: fRichText = `{"markdown":"from tiptap","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"from tiptap\"}]}]}"}` |
| 847 | `{"fRichText":{"tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"from tiptap\"}]}]}"}}` | accepted; answer: fRichText = `{"markdown":"from tiptap","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"from tiptap\"}]}]}"}` |
| 848 | `{"fRichText":{"tiptap":"not json"}}` | **refused** `Invalid tiptap value for field "fRichText.tiptap" - ✖ Invalid input: expected object, received null` |
| 849 | `{"fRichText":{"tiptap":"{\"a\":1}"}}` | **refused** `Invalid tiptap value for field "fRichText.tiptap" - ✖ Invalid input: expected "doc"\n  → at type` |
| 850 | `{"fRichText":{"markdown":"x","tiptap":""}}` | accepted; answer: fRichText = `{"markdown":"x","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"x\"}]}]}"}` |
| 851 | `{"fRichText":{"blocknote":"x"}}` | **refused** `Invalid blocknote value for field "fRichText.blocknote" - must contain valid JSON` |
| 852 | `{"fRichText":{"markdown":"x"}}` | accepted; answer: fRichText = `{"markdown":"x","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"x\"}]}]}"}` |
| 853 | `{"fRichText":{"markdown":"  "}}` | accepted; answer: fRichText = `{"markdown":"  ","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\"}]}"}` |
| 854 | `{"fRichText":{"markdown":"# Title\n\nbody"}}` | accepted; answer: fRichText = `{"markdown":"# Title\n\nbody","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"heading\",\"attrs\":{\"level\":1},\"content\":[{\"type\":\"text\",\"text\":\"Title\"}]},{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",…` |
| 855 | `{"fRichText":{"markdown":"**bold** and _italic_"}}` | accepted; answer: fRichText = `{"markdown":"**bold** and _italic_","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"bold\",\"marks\":[{\"type\":\"bold\"}]},{\"type\":\"text\",\"text\":\" and \"},{\"t…` |
| 856 | `{"fRichText":{"markdown":"- a\n- b"}}` | accepted; answer: fRichText = `{"markdown":"- a\n- b","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"bulletList\",\"content\":[{\"type\":\"listItem\",\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"a\"}]}]},{\"type\":\"l…` |
| 857 | `{"fRichText":{"markdown":"1. one\n2. two"}}` | accepted; answer: fRichText = `{"markdown":"1. one\n2. two","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"orderedList\",\"content\":[{\"type\":\"listItem\",\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"one\"}]}]},{\"t…` |
| 858 | `{"fRichText":{"markdown":"[link](https://example.com)"}}` | accepted; answer: fRichText = `{"markdown":"[link](https://example.com)","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"link\",\"marks\":[{\"type\":\"link\",\"attrs\":{\"href\":\"https://example.co…` |
| 859 | `{"fRichText":{"markdown":"'''js\nlet a = 1;\n'''"}}` | accepted; answer: fRichText = `{"markdown":"'''js\nlet a = 1;\n'''","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"codeBlock\",\"attrs\":{\"language\":\"js\"},\"content\":[{\"type\":\"text\",\"text\":\"let a = 1;\"}]}]}"}` |
| 860 | `{"fRichText":{"markdown":"> quote"}}` | accepted; answer: fRichText = `{"markdown":"> quote","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"blockquote\",\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"quote\"}]}]}]}"}` |
| 861 | `{"fRichText":{"markdown":"line1\nline2"}}` | accepted; answer: fRichText = `{"markdown":"line1\nline2","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"line1\"},{\"type\":\"hardBreak\"},{\"type\":\"text\",\"text\":\"line2\"}]}]}"}` |
| 862 | `{"fRichText":{"markdown":"a  \nb"}}` | accepted; answer: fRichText = `{"markdown":"a  \nb","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"a\"},{\"type\":\"hardBreak\"},{\"type\":\"text\",\"text\":\"b\"}]}]}"}` |
| 863 | `{"fRichText":{"markdown":"<b>html</b>"}}` | accepted; answer: fRichText = `{"markdown":"<b>html</b>","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"<b>html</b>\"}]}]}"}` |
| 864 | `{"fRichText":{"markdown":"# H1\n## H2\n### H3"}}` | accepted; answer: fRichText = `{"markdown":"# H1\n## H2\n### H3","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"heading\",\"attrs\":{\"level\":1},\"content\":[{\"type\":\"text\",\"text\":\"H1\"}]},{\"type\":\"heading\",\"attrs\":{\"level\":2},\"content…` |
| 865 | `{"fRichText":{"markdown":"![img](https://example.com/a.png)"}}` | accepted; answer: fRichText = `{"markdown":"![img](https://example.com/a.png)","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"image\",\"attrs\":{\"src\":\"https://example.com/a.png\",\"alt\":\"img\"}}]}"}` |
| 866 | `{"fRichText":{"markdown":"---"}}` | accepted; answer: fRichText = `{"markdown":"---","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"divider\"}]}"}` |
| 867 | `{"fRichText":{"markdown":"ünï 日本 😀"}}` | accepted; answer: fRichText = `{"markdown":"ünï 日本 😀","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"ünï 日本 😀\"}]}]}"}` |
| 868 | `{"fRichText":{"markdown":"~~strike~~"}}` | accepted; answer: fRichText = `{"markdown":"~~strike~~","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"strike\",\"marks\":[{\"type\":\"strike\"}]}]}]}"}` |
| 869 | `{"fRichText":{"markdown":"'code'"}}` | accepted; answer: fRichText = `{"markdown":"'code'","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"code\",\"marks\":[{\"type\":\"code\"}]}]}]}"}` |
| 870 | `{"fRichText":{"markdown":"a\n"}}` | accepted; answer: fRichText = `{"markdown":"a\n","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"a\"}]}]}"}` |
| 871 | `{"fRichText":{"markdown":"a\n\n\n\nb"}}` | accepted; answer: fRichText = `{"markdown":"a\n\n\n\nb","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"a\"}]},{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"b\"}]}]}"}` |
| 872 | `{"fRichText":{"markdown":"- a\n  - b\n- c"}}` | accepted; answer: fRichText = `{"markdown":"- a\n  - b\n- c","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"bulletList\",\"content\":[{\"type\":\"listItem\",\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"a\"}]},{\"type\…` |
| 873 | `{"fRichText":{"markdown":"\| a \| b \|\n\|---\|---\|\n\| 1 \| 2 \|"}}` | accepted; answer: fRichText = `{"markdown":"\| a \| b \|\n\|---\|---\|\n\| 1 \| 2 \|","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"table\",\"content\":[{\"type\":\"tableRow\",\"content\":[{\"type\":\"tableHeader\",\"content\":[{\"type\":\"paragraph\",\"conten…` |
| 874 | `{"fRichText":{"markdown":"- [ ] todo\n- [x] done"}}` | accepted; answer: fRichText = `{"markdown":"- [ ] todo\n- [x] done","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"taskList\",\"content\":[{\"type\":\"taskItem\",\"attrs\":{\"checked\":false},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":…` |

- **`tiptap` is accepted from the client and wins**: `{markdown:"x", tiptap:<doc with "from tiptap">}` answers `markdown "from tiptap"` and that `tiptap` (`846`); `{tiptap}` alone gives a `markdown` derived from it (`847`). `{markdown:"x", tiptap:""}` is the markdown route (`850`).
- Bad `tiptap`: not JSON -> `Invalid tiptap value for field "fRichText.tiptap" - ✖ Invalid input: expected object, received null`; JSON that is not a document (`{"a":1}`) -> `Invalid tiptap value for field "fRichText.tiptap" - ✖ Invalid input: expected "doc"\n  → at type` (message text as recorded in the file: it contains a newline and an arrow). `{blocknote:"x"}` -> `Invalid blocknote value for field "fRichText.blocknote" - must contain valid JSON`. All `BAD_USER_INPUT` / `INVALID_ARGS_DATA`.
- `markdown "  "` gives a document with one empty paragraph (`{"type":"doc","attrs":{"schemaVersion":1},"content":[{"type":"paragraph"}]}`, `853`). Test vectors for the generator: the table lists the exact `tiptap` of 23 markdown inputs (`846-874`: headings, bold/italic, bullet/ordered/nested/task lists, link, code block with language, blockquote, line break, hard break, html text, image, rule, strike, inline code, table, unicode, trailing newline, blank lines). The `markdown` part answers exactly what was sent (not normalised).

### 10.15 B8 - actor

Files 875-893 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 875 | `{"fActor":{"context":{"provider":"x"}}}` | accepted; answer: fActor = `{"source":"MANUAL","workspaceMemberId":null,"name":"System","context":{"provider":"x","applicationId":null,"workflowId":null}}` |
| 876 | `{"fActor":{"source":"BOGUS"}}` | **refused** `Invalid value "BOGUS" for field "fActor.source". Valid values are: EMAIL, CALENDAR, WORKFLOW, AGENT, API, IMPORT, MANUAL, SYSTEM, WEBHOOK, APPLICATION` |
| 877 | `{"fActor":{"source":"IMPORT","context":null}}` | accepted; answer: fActor = `{"source":"IMPORT","workspaceMemberId":null,"name":"System","context":null}` |
| 878 | `{"fActor":{"source":null}}` | accepted; answer: fActor = `{"source":null,"workspaceMemberId":null,"name":"System","context":null}` |
| 879 | `{"fActor":{"source":"IMPORT","name":"Bob"}}` | accepted; answer: fActor = `{"source":"IMPORT","workspaceMemberId":null,"name":"Bob","context":null}` |
| 880 | `{"fActor":{"source":"IMPORT","workspaceMemberId":"20202020-a000-4485-94de-70c2a98daef2"}}` | accepted; answer: fActor = `{"source":"IMPORT","workspaceMemberId":"20202020-a000-4485-94de-70c2a98daef2","name":"System","context":null}` |
| 881 | `{"fActor":{"source":"import"}}` | **refused** `Invalid value "import" for field "fActor.source". Valid values are: EMAIL, CALENDAR, WORKFLOW, AGENT, API, IMPORT, MANUAL, SYSTEM, WEBHOOK, APPLICATION` |
| 882 | `{"fActor":{"source":"IMPORT","context":{"provider":"x","zzz":1}}}` | accepted; answer: fActor = `{"source":"IMPORT","workspaceMemberId":null,"name":"System","context":{"provider":"x","applicationId":null,"workflowId":null}}` |
| 883 | `{"fActor":{"source":"IMPORT","context":{}}}` | accepted; answer: fActor = `{"source":"IMPORT","workspaceMemberId":null,"name":"System","context":null}` |
| 884 | `{"fActor":{"source":"EMAIL"}}` | accepted; answer: fActor = `{"source":"EMAIL","workspaceMemberId":null,"name":"System","context":null}` |
| 885 | `{"fActor":{"source":"CALENDAR"}}` | accepted; answer: fActor = `{"source":"CALENDAR","workspaceMemberId":null,"name":"System","context":null}` |
| 886 | `{"fActor":{"source":"WORKFLOW"}}` | accepted; answer: fActor = `{"source":"WORKFLOW","workspaceMemberId":null,"name":"System","context":null}` |
| 887 | `{"fActor":{"source":"AGENT"}}` | accepted; answer: fActor = `{"source":"AGENT","workspaceMemberId":null,"name":"System","context":null}` |
| 888 | `{"fActor":{"source":"API"}}` | accepted; answer: fActor = `{"source":"API","workspaceMemberId":null,"name":"System","context":null}` |
| 889 | `{"fActor":{"source":"IMPORT"}}` | accepted; answer: fActor = `{"source":"IMPORT","workspaceMemberId":null,"name":"System","context":null}` |
| 890 | `{"fActor":{"source":"MANUAL"}}` | accepted; answer: fActor = `{"source":"MANUAL","workspaceMemberId":null,"name":"System","context":null}` |
| 891 | `{"fActor":{"source":"SYSTEM"}}` | accepted; answer: fActor = `{"source":"SYSTEM","workspaceMemberId":null,"name":"System","context":null}` |
| 892 | `{"fActor":{"source":"WEBHOOK"}}` | accepted; answer: fActor = `{"source":"WEBHOOK","workspaceMemberId":null,"name":"System","context":null}` |
| 893 | `{"fActor":{"source":"APPLICATION"}}` | accepted; answer: fActor = `{"source":"APPLICATION","workspaceMemberId":null,"name":"System","context":null}` |

- **The source is checked against the `ActorSourceEnum` values**: `EMAIL, CALENDAR, WORKFLOW, AGENT, API, IMPORT, MANUAL, SYSTEM, WEBHOOK, APPLICATION` (introspection `405`); `"BOGUS"` and `"import"` give `Invalid value "BOGUS" for field "fActor.source". Valid values are: EMAIL, CALENDAR, WORKFLOW, AGENT, API, IMPORT, MANUAL, SYSTEM, WEBHOOK, APPLICATION` (`876, 881`). Each of the ten values is accepted (`884-884`...).
- **`context` without `source` is accepted**: source answers `"MANUAL"` (the field default) and the context is kept (`875`). **`{source: null}` is accepted and stores `null`** (`878`). `context: null` and `context: {}` both answer `context null`; an unknown key in the context is dropped (`877, 883, 882`).
- **`name` and `workspaceMemberId` sent by the client ARE taken**: `{source:"IMPORT", name:"Bob"}` answers `name "Bob"`; `workspaceMemberId` is stored as sent (`879, 880`; the id used there is a company id, so no check that it names a member). This contradicts "name is not taken from the input" in section 3, ACTOR row, which was seen only for an input that did not carry `name`.

### 10.16 B9 - files

Files 894-942 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 894 | `{"fFiles":[{"fileId":"00000000-0000-4000-8000-000000000000","label":"probe.txt"}]}` | **refused** `File not found: 00000000-0000-4000-8000-000000000000` `BAD_USER_INPUT` (no subCode) |
| 895 | `{"fFiles":[{"fileId":"99999999-9999-4999-8999-999999999999","label":"probe.txt"}]}` | **refused** `File not found: 99999999-9999-4999-8999-999999999999` `BAD_USER_INPUT` (no subCode) |
| 899 | `{"fFiles":[{"fileId":"d5a9ea4a-b1d0-410a-b98a-fab527648248","label":"probe.txt"}]}` | accepted; answer: fFiles = `[{"label":"probe.txt","fileId":"d5a9ea4a-b1d0-410a-b98a-fab527648248","extension":".txt"}]` |
| 900 | `{"fFiles":[{"fileId":"d5a9ea4a-b1d0-410a-b98a-fab527648248","label":"probe.txt"}]}` | **refused** `File d5a9ea4a-b1d0-410a-b98a-fab527648248 is already associated with a permanent files field` `BAD_USER_INPUT` (no subCode) |
| 919 | `{"fFiles":[{"fileId":"6c8b64db-3549-4648-9b72-4c1471fcefe6","label":"f1.txt"},{"fileId":"124f7054-5773-4bf7-a2aa-c06dc71c9c7e","label":"f2.txt"},{"fileId":"a0863168-933b-4865-9a61-6317fb65dde2","label":"f3.txt"},{"fileId":"554ec3a1-93fa-48d3-af2c-9085d4da4701","label":"f4.txt"},{"fileId":"44b03bb6-…` | **refused** `Max number of files is 5 for field "fFiles"` |
| 920 | `{"fFiles":[{"fileId":"6c8b64db-3549-4648-9b72-4c1471fcefe6","label":"f1.txt"},{"fileId":"124f7054-5773-4bf7-a2aa-c06dc71c9c7e","label":"f2.txt"},{"fileId":"a0863168-933b-4865-9a61-6317fb65dde2","label":"f3.txt"},{"fileId":"554ec3a1-93fa-48d3-af2c-9085d4da4701","label":"f4.txt"},{"fileId":"44b03bb6-…` | accepted; answer: fFiles = `[{"label":"f1.txt","fileId":"6c8b64db-3549-4648-9b72-4c1471fcefe6","extension":".txt"},{"label":"f2.txt","fileId":"124f7054-5773-4bf7-a2aa-c06dc71c9c7e","extension":".txt"},{"label":"f3.txt","fileId":"a0863168-933b-4865-9a61-6317fb65dde2","extension":".txt"},…` |
| 924 | `{"fFiles":[{"fileId":"4eeb5378-ad9f-4f4f-aa7a-f3e773eb2e2f","label":"a.txt"},{"fileId":"4eeb5378-ad9f-4f4f-aa7a-f3e773eb2e2f","label":"b.txt"}]}` | accepted; answer: fFiles = `[{"label":"b.txt","fileId":"4eeb5378-ad9f-4f4f-aa7a-f3e773eb2e2f","extension":".txt"},{"label":"b.txt","fileId":"4eeb5378-ad9f-4f4f-aa7a-f3e773eb2e2f","extension":".txt"}]` |
| 928 | `{"fFiles":[{"fileId":"35c4f21b-9316-4f4d-b059-8b1bf2da4ca9"}]}` | **refused** `Invalid value "[ { fileId: '35c4f21b-9316-4f4d-b059-8b1bf2da4ca9' } ]" for FILES field "fFiles" - 0.label: Invalid input: expected string, received undefined` |
| 929 | `{"fFiles":[{"fileId":"35c4f21b-9316-4f4d-b059-8b1bf2da4ca9","label":""}]}` | accepted; answer: fFiles = `[{"label":"","fileId":"35c4f21b-9316-4f4d-b059-8b1bf2da4ca9","extension":".txt"}]` |
| 933 | `{"fFiles":[{"fileId":"fade1df5-17e5-426e-aa62-33a5b6810b62","label":"w.txt","bogus":1}]}` | **refused** `Invalid value "[\n  {\n    fileId: 'fade1df5-17e5-426e-aa62-33a5b6810b62',\n    label: 'w.txt',\n    bogus: 1\n  }\n]" for FILES field "fFiles" - 0: Unrecognized key: "bogus"` |
| 934 | `{"fFiles":[{"fileId":"fade1df5-17e5-426e-aa62-33a5b6810b62","label":"w.txt","extension":".zip"}]}` | **refused** `Invalid value "[\n  {\n    fileId: 'fade1df5-17e5-426e-aa62-33a5b6810b62',\n    label: 'w.txt',\n    extension: '.zip'\n  }\n]" for FILES field "fFiles" - 0: Unrecognized key: "extension"` |
| 935 | `{"fFiles":[{"label":"only.txt"}]}` | **refused** `Invalid value "[ { label: 'only.txt' } ]" for FILES field "fFiles" - 0.fileId: Invalid input: expected string, received undefined` |
| 936 | `{"fFiles":[{"fileId":null,"label":"x"}]}` | **refused** `Invalid value "[ { fileId: null, label: 'x' } ]" for FILES field "fFiles" - 0.fileId: Invalid input: expected string, received null` |
| 937 | `{"fFiles":[{"fileId":"nope","label":"x"}]}` | **refused** `Invalid value "[ { fileId: 'nope', label: 'x' } ]" for FILES field "fFiles" - 0.fileId: Invalid UUID` |
| 938 | `{"fFiles":"x"}` | **refused** `Invalid value "'x'" for FILES field "fFiles" - It should be an array of objects with "fileId" and "label" properties.` |
| 939 | `{"fFiles":{"fileId":"fade1df5-17e5-426e-aa62-33a5b6810b62","label":"probe.txt"}}` | **refused** `Invalid value "{ fileId: 'fade1df5-17e5-426e-aa62-33a5b6810b62', label: 'probe.txt' }" for FILES field "fFiles" - : Invalid input: expected array, received object` |
| 940 | `{"fFiles":{}}` | **refused** `Invalid value "{}" for FILES field "fFiles" - : Invalid input: expected array, received object` |
| 941 | `{"fFiles":[null]}` | **refused** `Invalid value "[ null ]" for FILES field "fFiles" - 0: Invalid input: expected object, received null` |

- **D3 is answered here.** Unknown `fileId`: `File not found: <id>`, `BAD_USER_INPUT`, **no `subCode`** (`894, 895`). File already attached to another record: **`File <id> is already associated with a permanent files field`**, `BAD_USER_INPUT`, no `subCode` (`900`; the control create that attached it is `899`).
- Six items into a field with `maxNumberOfValues` 5: `Max number of files is 5 for field "fFiles"`, `INVALID_ARGS_DATA`; five items are accepted (`919, 920`).
- **The same `fileId` twice is accepted and stored twice**, and **both items carry the label of the last one** (`b.txt`, `b.txt`; `924`). An item **without `label`** is refused by a schema check: `Invalid value "[ { fileId: '...' } ]" for FILES field "fFiles" - 0.label: Invalid input: expected string, received undefined`; `label: ""` is accepted; an item **with an extra key** (`bogus`, or `extension`) is refused: `... - 0: Unrecognized key: "bogus"` (the value is shown multi-line, as `util.inspect` breaks it at 72 columns); a missing / null / non-uuid `fileId` is refused (`0.fileId: Invalid input: expected string, received undefined`, `... received null`, `0.fileId: Invalid UUID`).
- Wrong shapes: `fFiles: "x"` -> `Invalid value "'x'" for FILES field "fFiles" - It should be an array of objects with "fileId" and "label" properties.`; a single object or `{}` -> `... - : Invalid input: expected array, received object`; `[null]` -> `... - 0: Invalid input: expected object, received null` (all `BAD_USER_INPUT` / `INVALID_ARGS_DATA`; `938, 939, 940, 941`). The stored item gets `extension` from the file (`.txt`).

### 10.17 D1 - quoting of the offending value

Files 1291-1316 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 1291 | `{"fNumber":"it's"}` | **refused** `Invalid number value "it's" for field "fNumber"` |
| 1292 | `{"fNumber":"say \"hi\""}` | **refused** `Invalid number value 'say "hi"' for field "fNumber"` |
| 1293 | `{"fNumber":"it's \"x\""}` | **refused** `Invalid number value 'it's "x"' for field "fNumber"` |
| 1294 | `{"fNumber":"a\nb"}` | **refused** `Invalid number value 'a\nb' for field "fNumber"` |
| 1295 | `{"fNumber":"a\\b"}` | **refused** `Invalid number value 'a\\b' for field "fNumber"` |
| 1296 | `{"fNumber":"ünï—日本😀"}` | **refused** `Invalid number value 'ünï—日本😀' for field "fNumber"` |
| 1297 | `{"fNumber":"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx…` | **refused** `Invalid number value 'xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx…` |
| 1298 | `{"fNumber":{"__longString":{"length":5000,"sha256":"3c45db29c8ef328025296a2b8b1db1afe7229eedd84a62f5290a1f60c47c6ee6","head":"yyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyy"}}}` | **refused** `{"__longString":{"length":5043,"sha256":"7173e585c4d39378b7f4c59275108b84c83c0605b0f09611c931bd9da6cdbe15","head":"Invalid number value 'yyyyyyyyyyyyyyyyyy"}}` |
| 1299 | `{"fNumber":"a\tb"}` | **refused** `Invalid number value 'a\tb' for field "fNumber"` |
| 1300 | `{"fUuid":"it's"}` | **refused** `Invalid UUID value "it's" for field "fUuid"` |
| 1301 | `{"fUuid":"say \"hi\""}` | **refused** `Invalid UUID value 'say "hi"' for field "fUuid"` |
| 1302 | `{"fUuid":"it's \"x\""}` | **refused** `Invalid UUID value 'it's "x"' for field "fUuid"` |
| 1303 | `{"fUuid":"a\nb"}` | **refused** `Invalid UUID value 'a\nb' for field "fUuid"` |
| 1304 | `{"fUuid":"a\\b"}` | **refused** `Invalid UUID value 'a\\b' for field "fUuid"` |
| 1305 | `{"fUuid":"ünï—日本😀"}` | **refused** `Invalid UUID value 'ünï—日本😀' for field "fUuid"` |
| 1306 | `{"fUuid":"xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx…` | **refused** `Invalid UUID value 'xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx…` |
| 1307 | `{"fUuid":{"__longString":{"length":5000,"sha256":"3c45db29c8ef328025296a2b8b1db1afe7229eedd84a62f5290a1f60c47c6ee6","head":"yyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyyy"}}}` | **refused** `{"__longString":{"length":5039,"sha256":"843b3dbc0058207d4224824d125aa7e19014a440a0d7fcca4e7d334f1c3cc206","head":"Invalid UUID value 'yyyyyyyyyyyyyyyyyyyy"}}` |
| 1308 | `{"fUuid":"a\tb"}` | **refused** `Invalid UUID value 'a\tb' for field "fUuid"` |
| 1309 | `{"fSelect":"it's"}` | **refused** `Invalid value "it's" for field "fSelect". Valid values are: ONE, TWO, THREE` |
| 1310 | `{"fDate":"it's"}` | **refused** `Invalid value "it's" for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 1311 | `{"fBoolean":"it's"}` | **refused** `Invalid boolean value "it's" for field "fBoolean"` |
| 1312 | `{"fText":123}` | **refused** `Invalid string value 123 for text field "fText"` |
| 1313 | `{"fDateTime":"it's"}` | **refused** `Invalid value "it's" for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 1314 | `{"fEmails":{"primaryEmail":"it's"}}` | **refused** `Invalid string value "it's" for email field "fEmails.primaryEmail"` |
| 1315 | `{"fLinks":{"primaryLinkUrl":"it's"}}` | **refused** `The URL of the link is not valid` `BAD_USER_INPUT` / `INVALID_URL` |
| 1316 | `{"fCurrency":{"amountMicros":1,"currencyCode":"it's"}}` | **refused** `Invalid currency code "it's" for currency field "fCurrency"` |

- **The quote style follows `util.inspect`**: a string without a single quote is shown in single quotes (`'a\nb'` - the newline as the two characters `\n`; a backslash doubled: `'a\\b'`; unicode as is); a string **with a single quote and no double quote** is shown in **double** quotes (`"it's"`); with both kinds, in backticks (`` `it's "x"` ``); with only double quotes, single quotes (`'say "hi"'`). In the `Valid values` message the offending value is always in double quotes, and `"it's"` stays so.
- **A long value is not cut**: a 1,500-character string is whole in the message; a 5,000-character value gives a 5,043-character message (the saved file keeps its length and SHA-256: `errorMessageLengths`, `1298`).

### 10.18 D2 - unknown key and part

Files 547-554 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 547 | `{"zzz":1}` | **refused** `Object eckProbe doesn't have any "zzz" field.` |
| 548 | `inline literal: mutation { createEckProbe(data: { name: "w2-D2-zzz-inline", zzz: 1 }) { id } }` | **refused** `Object eckProbe doesn't have any "zzz" field.` |
| 549 | `{"fFullName":{"middleName":"x"}}` | **refused** `Invalid subfield middleName for full name field "fFullName"` |
| 550 | `inline literal: mutation { createEckProbe(data: { name: "w2-D2-mn-inline", fFullName: { middleName: "x" } }) { id } }` | **refused** `Invalid subfield middleName for full name field "fFullName"` |
| 551 | `{"zzz":null}` | **refused** `Object eckProbe doesn't have any "zzz" field.` |

- See A-unknown key. Unknown key: `Object eckProbe doesn't have any "zzz" field.`; unknown part: `Invalid subfield middleName for full name field "fFullName"`; both `BAD_USER_INPUT` / `INVALID_ARGS_DATA`, HTTP 200, and **neither is a GraphQL validation error** (`GRAPHQL_VALIDATION_FAILED` never appears; an inline literal with the unknown key gives the same resolver error).

### 10.19 D4 - which error comes first

Files 555-573, 1248-1277 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 555 | `{"fText":123,"fNumber":"x"}` | **refused** `Invalid string value 123 for text field "fText"` |
| 556 | `{"fNumber":"x","fText":123}` | **refused** `Invalid number value 'x' for field "fNumber"` |
| 557 | `{"fUuid":"x","fBoolean":"x"}` | **refused** `Invalid UUID value 'x' for field "fUuid"` |
| 558 | `{"fBoolean":"x","fUuid":"x"}` | **refused** `Invalid boolean value 'x' for field "fBoolean"` |
| 559 | `{"fSelect":"FOUR","fDate":"x"}` | **refused** `Invalid value "FOUR" for field "fSelect". Valid values are: ONE, TWO, THREE` |
| 560 | `{"fDate":"x","fSelect":"FOUR"}` | **refused** `Invalid value 'x' for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 561 | `{"fNumber":"x","fUuid":"x"}` | **refused** `Invalid number value 'x' for field "fNumber"` |
| 562 | `{"fUuid":"x","fNumber":"x"}` | **refused** `Invalid UUID value 'x' for field "fUuid"` |
| 563 | `{"zzz":1,"fNumber":"x"}` | **refused** `Object eckProbe doesn't have any "zzz" field.` |
| 564 | `{"fNumber":"x","zzz":1}` | **refused** `Invalid number value 'x' for field "fNumber"` |
| 565 | `{"fFullName":{"middleName":"x"},"fNumber":"x"}` | **refused** `Invalid subfield middleName for full name field "fFullName"` |
| 566 | `{"fNumber":"x","fFullName":{"middleName":"x"}}` | **refused** `Invalid number value 'x' for field "fNumber"` |
| 567 | `{"fAddress":{"addressLat":"x"},"fText":123}` | **refused** `Invalid number value NaN for field "fAddress.addressLat"` |
| 568 | `{"fText":123,"fAddress":{"addressLat":"x"}}` | **refused** `Invalid string value 123 for text field "fText"` |
| 569 | `{"fEmails":{"primaryEmail":"not an email"},"fLinks":{"primaryLinkUrl":"not a url"}}` | **refused** `Invalid string value 'not an email' for email field "fEmails.primaryEmail"` |
| 570 | `{"fLinks":{"primaryLinkUrl":"not a url"},"fEmails":{"primaryEmail":"not an email"}}` | **refused** `The URL of the link is not valid` `BAD_USER_INPUT` / `INVALID_URL` |
| 571 | `{"fCurrency":{"amountMicros":1,"currencyCode":"ZZZ"},"fPhones":{"primaryPhoneNumber":"999"}}` | **refused** `Invalid currency code "ZZZ" for currency field "fCurrency"` |
| 572 | `{"fPhones":{"primaryPhoneNumber":"999"},"fCurrency":{"amountMicros":1,"currencyCode":"ZZZ"}}` | **refused** `Provided phone number is invalid 999` `BAD_USER_INPUT` / `INVALID_PHONE_NUMBER` |
| 573 | `{"fAddress":{"addressLat":"x","addressLng":"y"}}` | **refused** `Invalid number value NaN for field "fAddress.addressLat"` |

- Both key orders of each pair report the **first key written**: `{fText:123,fNumber:"x"}` -> the `fText` message, `{fNumber:"x",fText:123}` -> the `fNumber` message; the same for `fUuid`/`fBoolean`, `fSelect`/`fDate`, `fNumber`/`fUuid`. The order of the fields in the object does not decide. An **unknown key is not checked first**: `{zzz:1, fNumber:"x"}` reports `zzz`, `{fNumber:"x", zzz:1}` reports `fNumber`. A refused part and a refused field: the first key written again (`{fFullName:{middleName}, fNumber}` -> the part; reversed -> `fNumber`; `addressLat` and `fText` likewise). Composites next to composites (`fEmails` before `fLinks`, `fCurrency` before `fPhones`): the first written. Two bad parts in one composite: the first part written (`addressLat`).
- The update rows are C-order.

### 10.20 D5 - messages for kinds not recorded

Files 406-498 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 406 | `{"fText":true}` | **refused** `Invalid string value true for text field "fText"` |
| 407 | `{"fText":[]}` | **refused** `Invalid string value [] for text field "fText"` |
| 408 | `{"fText":{}}` | **refused** `Invalid string value {} for text field "fText"` |
| 409 | `{"fText":5}` | **refused** `Invalid string value 5 for text field "fText"` |
| 410 | `{"fText":"x"}` | accepted; answer: fText = `x` |
| 411 | `{"fText":[1]}` | **refused** `Invalid string value [ 1 ] for text field "fText"` |
| 412 | `{"fText":[""]}` | **refused** `Invalid string value [ '' ] for text field "fText"` |
| 413 | `{"fNumber":true}` | **refused** `Invalid number value true for field "fNumber"` |
| 414 | `{"fNumber":[]}` | **refused** `Invalid number value [] for field "fNumber"` |
| 415 | `{"fNumber":{}}` | **refused** `Invalid number value {} for field "fNumber"` |
| 416 | `{"fNumber":5}` | accepted; answer: fNumber = `5` |
| 417 | `{"fNumber":"x"}` | **refused** `Invalid number value 'x' for field "fNumber"` |
| 418 | `{"fNumber":[1]}` | **refused** `Invalid number value [ 1 ] for field "fNumber"` |
| 419 | `{"fNumber":[""]}` | **refused** `Invalid number value [ '' ] for field "fNumber"` |
| 420 | `{"fBoolean":true}` | accepted; answer: fBoolean = `true` |
| 421 | `{"fBoolean":[]}` | **refused** `Invalid boolean value [] for field "fBoolean"` |
| 422 | `{"fBoolean":{}}` | **refused** `Invalid boolean value {} for field "fBoolean"` |
| 423 | `{"fBoolean":5}` | **refused** `Invalid boolean value 5 for field "fBoolean"` |
| 424 | `{"fBoolean":"x"}` | **refused** `Invalid boolean value 'x' for field "fBoolean"` |
| 425 | `{"fBoolean":[1]}` | **refused** `Invalid boolean value [ 1 ] for field "fBoolean"` |
| 426 | `{"fBoolean":[""]}` | **refused** `Invalid boolean value [ '' ] for field "fBoolean"` |
| 427 | `{"fDate":true}` | **refused** `Invalid value true for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 428 | `{"fDate":[]}` | **refused** `Invalid value [] for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 429 | `{"fDate":{}}` | **refused** `Invalid value {} for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 430 | `{"fDate":5}` | **refused** `Invalid value 5 for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 431 | `{"fDate":"x"}` | **refused** `Invalid value 'x' for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 432 | `{"fDate":[1]}` | **refused** `Invalid value [ 1 ] for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 433 | `{"fDate":[""]}` | **refused** `Invalid value [ '' ] for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 434 | `{"fDateTime":true}` | **refused** `Invalid value true for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 435 | `{"fDateTime":[]}` | **refused** `Invalid value [] for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 436 | `{"fDateTime":{}}` | **refused** `Invalid value {} for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 437 | `{"fDateTime":5}` | **refused** `Invalid value 5 for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 438 | `{"fDateTime":"x"}` | **refused** `Invalid value 'x' for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 439 | `{"fDateTime":[1]}` | **refused** `Invalid value [ 1 ] for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 440 | `{"fDateTime":[""]}` | **refused** `Invalid value [ '' ] for date-time field "fDateTime". Expected format: 'YYYY-MM-DDTHH:mm:ssZ'` |
| 441 | `{"fSelect":true}` | **refused** `Invalid string value true for text field "fSelect"` |
| 442 | `{"fSelect":[]}` | **refused** `Invalid string value [] for text field "fSelect"` |
| 443 | `{"fSelect":{}}` | **refused** `Invalid string value {} for text field "fSelect"` |
| 444 | `{"fSelect":5}` | **refused** `Invalid string value 5 for text field "fSelect"` |
| 445 | `{"fSelect":"x"}` | **refused** `Invalid value "x" for field "fSelect". Valid values are: ONE, TWO, THREE` |
| 446 | `{"fSelect":[1]}` | **refused** `Invalid string value [ 1 ] for text field "fSelect"` |
| 447 | `{"fSelect":[""]}` | **refused** `Invalid string value [ '' ] for text field "fSelect"` |
| 448 | `{"fRating":true}` | **refused** `Invalid string value true for text field "fRating"` |
| 449 | `{"fRating":[]}` | **refused** `Invalid string value [] for text field "fRating"` |
| 450 | `{"fRating":{}}` | **refused** `Invalid string value {} for text field "fRating"` |
| 451 | `{"fRating":5}` | **refused** `Invalid string value 5 for text field "fRating"` |
| 452 | `{"fRating":"x"}` | **refused** `Invalid value "x" for field "fRating". Valid values are: RATING_1, RATING_2, RATING_3, RATING_4, RATING_5` |
| 453 | `{"fRating":[1]}` | **refused** `Invalid string value [ 1 ] for text field "fRating"` |
| 454 | `{"fRating":[""]}` | **refused** `Invalid string value [ '' ] for text field "fRating"` |
| 455 | `{"fMultiSelect":true}` | **refused** `Invalid value true for field "fMultiSelect - Array values need to be string"` |
| 456 | `{"fMultiSelect":[]}` | accepted; answer: fMultiSelect = `[]` |
| 457 | `{"fMultiSelect":{}}` | **refused** `Invalid value {} for field "fMultiSelect - Array values need to be string"` |
| 458 | `{"fMultiSelect":5}` | **refused** `Invalid value 5 for field "fMultiSelect - Array values need to be string"` |
| 459 | `{"fMultiSelect":"x"}` | **refused** `Invalid value 'x' for multi select field "fMultiSelect"` |
| 460 | `{"fMultiSelect":[1]}` | **refused** `Invalid value [ 1 ] for field "fMultiSelect - Array values need to be string"` |
| 461 | `{"fMultiSelect":[""]}` | **refused** `Invalid value [ '' ] for multi select field "fMultiSelect"` |
| 462 | `{"fArray":true}` | **refused** `Invalid value true for field "fArray - Array values need to be string"` |
| 463 | `{"fArray":[]}` | accepted; answer: fArray = `[]` |
| 464 | `{"fArray":{}}` | **refused** `Invalid value {} for field "fArray - Array values need to be string"` |
| 465 | `{"fArray":5}` | **refused** `Invalid value 5 for field "fArray - Array values need to be string"` |
| 466 | `{"fArray":"x"}` | accepted; answer: fArray = `["x"]` |
| 467 | `{"fArray":[1]}` | **refused** `Invalid value [ 1 ] for field "fArray - Array values need to be string"` |
| 468 | `{"fArray":[""]}` | accepted; answer: fArray = `[""]` |
| 469 | `{"fRawJson":true}` | **refused** `Invalid object value true for field "fRawJson"` |
| 470 | `{"fRawJson":[]}` | accepted; answer: fRawJson = `null` |
| 471 | `{"fRawJson":{}}` | accepted; answer: fRawJson = `null` |
| 472 | `{"fRawJson":5}` | **refused** `Invalid object value 5 for field "fRawJson"` |
| 473 | `{"fRawJson":"x"}` | **refused** `Invalid object value 'x' for field "fRawJson"` |
| 474 | `{"fRawJson":[1]}` | accepted; answer: fRawJson = `[1]` |
| 475 | `{"fRawJson":[""]}` | accepted; answer: fRawJson = `[""]` |
| 476 | `{"fUuid":true}` | **refused** `Invalid UUID value true for field "fUuid"` |
| 477 | `{"fUuid":[]}` | **refused** `Invalid UUID value [] for field "fUuid"` |
| 478 | `{"fUuid":{}}` | **refused** `Invalid UUID value {} for field "fUuid"` |
| 479 | `{"fUuid":5}` | **refused** `Invalid UUID value 5 for field "fUuid"` |
| 480 | `{"fUuid":"x"}` | **refused** `Invalid UUID value 'x' for field "fUuid"` |
| 481 | `{"fUuid":[1]}` | **refused** `Invalid UUID value [ 1 ] for field "fUuid"` |
| 482 | `{"fUuid":[""]}` | **refused** `Invalid UUID value [ '' ] for field "fUuid"` |
| 483 | `{"fRelationId":true}` | **refused** `Invalid UUID value true for field "fRelationId"` |
| 484 | `{"fRelationId":[]}` | **refused** `Invalid UUID value [] for field "fRelationId"` |
| 485 | `{"fRelationId":{}}` | **refused** `Invalid UUID value {} for field "fRelationId"` |
| 486 | `{"fRelationId":5}` | **refused** `Invalid UUID value 5 for field "fRelationId"` |
| 487 | `{"fRelationId":"x"}` | **refused** `Invalid UUID value 'x' for field "fRelationId"` |
| 488 | `{"fRelationId":[1]}` | **refused** `Invalid UUID value [ 1 ] for field "fRelationId"` |
| 489 | `{"fRelationId":[""]}` | **refused** `Invalid UUID value [ '' ] for field "fRelationId"` |
| 490 | `{"fMultiSelect":"ONE"}` | accepted; answer: fMultiSelect = `["ONE"]` |
| 491 | `{"fArray":""}` | accepted; answer: fArray = `[""]` |
| 492 | `{"fText":{"a":1}}` | **refused** `Invalid string value { a: 1 } for text field "fText"` |
| 493 | `{"fText":[1,2]}` | **refused** `Invalid string value [ 1, 2 ] for text field "fText"` |
| 494 | `{"fNumber":[1]}` | **refused** `Invalid number value [ 1 ] for field "fNumber"` |
| 495 | `{"fNumber":{"a":{"b":2}}}` | **refused** `Invalid number value { a: { b: 2 } } for field "fNumber"` |
| 496 | `{"fBoolean":{"a":1}}` | **refused** `Invalid boolean value { a: 1 } for field "fBoolean"` |
| 497 | `{"fBoolean":"x"}` | **refused** `Invalid boolean value 'x' for field "fBoolean"` |
| 498 | `{"fText":"a\u0000b"}` | **refused** `Data validation error.` `INTERNAL_SERVER_ERROR` (no subCode) |

- The probe rows are the A3 rows (one request serves both) plus `492, 493, 494, 495, 496, 497`.
- `{v}` is always `util.inspect`: `true`, `[]`, `{}`, `{ a: 1 }`, `{ a: { b: 2 } }`, `[ 1 ]`, `[ 1, 2 ]`, `[ '' ]`, `'x'`, `5`.
- A text value containing a NUL character is **not** a validation error: `Data validation error.`, `INTERNAL_SERVER_ERROR`, no `subCode` (`498`).

### 10.21 D6 - messages for refusals inside composite parts

Files 826-844 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 826 | `{"fFullName":"Ada"}` | **refused** `Invalid object value 'Ada' for field "fFullName"` |
| 827 | `{"fFullName":[]}` | accepted; answer: fFullName = `{"firstName":"","lastName":""}` |
| 828 | `{"fFullName":{"firstName":5}}` | **refused** `Invalid string value 5 for text field "fFullName.firstName"` |
| 829 | `{"fFullName":{"firstName":true}}` | **refused** `Invalid string value true for text field "fFullName.firstName"` |
| 830 | `{"fFullName":{"lastName":[]}}` | **refused** `Invalid string value [] for text field "fFullName.lastName"` |
| 831 | `{"fFullName":{"middleName":"x"}}` | **refused** `Invalid subfield middleName for full name field "fFullName"` |
| 832 | `{"fAddress":{"addressLat":"x"}}` | **refused** `Invalid number value NaN for field "fAddress.addressLat"` |
| 833 | `{"fAddress":{"addressCity":5}}` | **refused** `Invalid string value 5 for text field "fAddress.addressCity"` |
| 834 | `{"fAddress":"Berlin"}` | **refused** `Invalid object value 'Berlin' for field "fAddress"` |
| 835 | `{"fCurrency":{"amountMicros":"x"}}` | **refused** `Invalid number value NaN for field "fCurrency.amountMicros"` |
| 836 | `{"fCurrency":{"currencyCode":5}}` | **refused** `Invalid string value 5 for text field "fCurrency.currencyCode"` |
| 837 | `{"fCurrency":"EUR"}` | **refused** `Invalid object value 'EUR' for field "fCurrency"` |
| 838 | `{"fEmails":{"primaryEmail":5}}` | **refused** `Invalid string value 5 for email field "fEmails.primaryEmail"` |
| 839 | `{"fEmails":"a@b.co"}` | **refused** `Invalid object value 'a@b.co' for field "fEmails"` |
| 840 | `{"fPhones":{"primaryPhoneNumber":5}}` | **refused** `Invalid string value 5 for text field "fPhones.primaryPhoneNumber"` |
| 841 | `{"fLinks":{"primaryLinkLabel":5}}` | **refused** `Invalid string value 5 for text field "fLinks.primaryLinkLabel"` |
| 842 | `{"fLinks":{"primaryLinkUrl":5}}` | **refused** `Invalid string value 5 for text field "fLinks.primaryLinkUrl"` |
| 843 | `{"fRichText":{"markdown":5}}` | **refused** `Invalid string value 5 for text field "fRichText.markdown"` |
| 844 | `{"fActor":{"source":5}}` | **refused** `Invalid string value 5 for text field "fActor.source"` |

- See B6: every refusal inside a composite part has a message of the families `Invalid string value {v} for text field "<field>.<part>"` / `... for email field ...` / `Invalid number value NaN for field "<field>.<part>"`, `INVALID_ARGS_DATA`. The probes of D6 are the B6 rows `fFullName {firstName:5}`, `fAddress {addressLat:"x"}`, `fCurrency {amountMicros:"x"}` and their neighbours.

### 10.22 A11 - not nullable, defaults

Files 1328-1389 (as listed in `probe-write-index.json`).

| File | Sent | Answer |
|---|---|---|
| 1334 | `{}` | accepted (record created) |
| 1335 | `{"fDefText":null}` | accepted; answer: fDefText = `` |
| 1336 | `{"fDefNumber":null}` | accepted; answer: fDefNumber = `null` |
| 1337 | `{"fDefSelect":null}` | accepted; answer: fDefSelect = `null` |
| 1338 | `{"fReqDefText":null}` | **refused** `null value in column "fReqDefText" of relation "_eckProbe" violates not-null constraint` `BAD_USER_INPUT` (no subCode) |
| 1339 | `{"fReqDefNumber":null}` | **refused** `null value in column "fReqDefNumber" of relation "_eckProbe" violates not-null constraint` `BAD_USER_INPUT` (no subCode) |
| 1340 | `{"fDefText":"given"}` | accepted; answer: fDefText = `given` |
| 1341 | `{"fDefText":""}` | accepted; answer: fDefText = `` |
| 1342 | `{"fDefNumber":1}` | accepted; answer: fDefNumber = `1` |
| 1343 | `{"fDefNumber":0}` | accepted; answer: fDefNumber = `0` |
| 1344 | `{"fDefSelect":"THREE"}` | accepted; answer: fDefSelect = `THREE` |
| 1345 | `{"fReqDefText":"given"}` | accepted; answer: fReqDefText = `given` |
| 1346 | `{"fReqDefText":""}` | **refused** `null value in column "fReqDefText" of relation "_eckProbe" violates not-null constraint` `BAD_USER_INPUT` (no subCode) |
| 1347 | `{"fReqDefNumber":1}` | accepted; answer: fReqDefNumber = `1` |

- **Defaults** (`fDefText` default `'dflt'`, `fDefNumber` 7, `fDefSelect` `'TWO'`; defaults are written as `"'dflt'"`, `7`, `"'TWO'"` in the metadata API): a record created without the field gets the default (`1334`). **An explicit `null` does not get the default**: `fDefText: null` answers `""`, `fDefNumber: null` answers `null`, `fDefSelect: null` answers `null` (`1335, 1336, 1337`); on update `null` clears likewise (`1350, 1352, 1354`). `fDefText: ""` answers `""` (the default is not applied). A given value is kept.
- **Not nullable with a default** (`fReqDefText`, `fReqDefNumber`): unset gives the default; `null` is refused **by Postgres**: `null value in column "fReqDefText" of relation "_eckProbe" violates not-null constraint` (`1338, 1339`; code `BAD_USER_INPUT`, no `subCode`). So is `""` for the text (`1346`: an empty string is stored as NULL, as in 6a) and an update to `null` (`1356, 1358`).
- **A not-nullable field without a default cannot be added to an object that has rows**: `Migration action 'create' for 'fieldMetadata' ... failed: [workspaceSchema] column "fReqText" of relation "_eckProbe" contains null values (pg code: 23502)`, code `APPLICATION_INSTALLATION_FAILED` (`1328`). On the empty object `eckProbeReq`: created without the field -> `null value in column "fReqText" of relation "_eckProbeReq" violates not-null constraint` (for TEXT, NUMBER, SELECT, BOOLEAN alike: `1367, 1374, 1375, 1376, 1377`); **an explicit `null` is refused earlier, with another message and a subCode: `Field fReqText is not nullable and has no default value.`, `BAD_USER_INPUT` / `INVALID_ARGS_DATA`** (`1369, 1370, 1371, 1372, 1373`; on update the same message, `1382`); `""` for the required text is the Postgres not-null violation (`1379`).
- A **not-nullable composite** (`fReqFullName`) left out of the create is accepted and reads back `{firstName:"", lastName:""}` (`1378`); `{}` and empty parts likewise.
- A record that predates the new fields reads the default for them: `1348` (the first round's `unset` record).

### 10.23 C1 - emails on update

Files 943-966 (as listed in `probe-write-index.json`).

| Files (base, read, update) | Sent | Result |
|---|---|---|
| 943, 944, 945 | `{"fEmails":{"additionalEmails":["n@example.com"]}}` | fEmails changed: primaryEmail: "ada@example.com" -> ""; additionalEmails: ["b@example.com","c@example.com"] -> ["n@example.com"] |
| 946, 947, 948 | `{"fEmails":{"primaryEmail":"n@example.com","additionalEmails":[]}}` | fEmails changed: primaryEmail: "ada@example.com" -> "n@example.com"; additionalEmails: ["b@example.com","c@example.com"] -> [] |
| 949, 950, 951 | `{"fEmails":{"primaryEmail":""}}` | fEmails changed: primaryEmail: "ada@example.com" -> ""; kept: additionalEmails |
| 952, 953, 954 | `{"fEmails":{"primaryEmail":null}}` | fEmails changed: primaryEmail: "ada@example.com" -> ""; kept: additionalEmails |
| 955, 956, 957 | `{"fEmails":{"primaryEmail":"n@example.com","additionalEmails":["m@example.com"]}}` | fEmails changed: primaryEmail: "ada@example.com" -> "n@example.com"; additionalEmails: ["b@example.com","c@example.com"] -> ["m@example.com"] |
| 958, 959, 960 | `{"fEmails":{}}` | fEmails changed: primaryEmail: "ada@example.com" -> ""; kept: additionalEmails |
| 961, 962, 963 | `{"fEmails":{"additionalEmails":null}}` | fEmails changed: primaryEmail: "ada@example.com" -> ""; additionalEmails: ["b@example.com","c@example.com"] -> [] |
| 964, 965, 966 | `{"fEmails":{"primaryEmail":"not an email"}}` | **refused** `Invalid string value 'not an email' for email field "fEmails.primaryEmail"` |

- `fEmails` is **not** a clean per-part merge. In every row `primaryEmail` ends as what was sent, or `""` when it was **not sent** (`additionalEmails` alone, `{}`, `additionalEmails: null`); `additionalEmails` is **kept when not sent** and replaced when sent (`[]` empties it, `null` empties it).
- `{}` is not "no change" for emails: it clears `primaryEmail` (`960`), while it was "no change" for Address (218, C6).
- This is consistent with 202 (`primaryEmail` alone keeps `additionalEmails`) and 213 (`additionalEmails: []` alone clears `primaryEmail`).

### 10.24 C2 - phones on update

Files 967-1008 (as listed in `probe-write-index.json`).

| Files (base, read, update) | Sent | Result |
|---|---|---|
| 967, 968, 969 | `{"fPhones":{"primaryPhoneNumber":"301234567","primaryPhoneCallingCode":"+49"}}` | fPhones changed: additionalPhones: [{"number":"1234567","callingCode":"+49","countryCode":"DE"}] -> []; kept: primaryPhoneNumber, primaryPhoneCountryCode, primaryPhoneCallingCode |
| 970, 971, 972 | `{"fPhones":{"primaryPhoneNumber":"301234568","primaryPhoneCallingCode":"+49"}}` | fPhones changed: primaryPhoneNumber: "301234567" -> "301234568"; additionalPhones: [{"number":"1234567","callingCode":"+49","countryCode":"DE"}] -> []; kept: primaryPhoneCountryCode, primaryPhoneCallingCode |
| 973, 974, 975 | `{"fPhones":{"primaryPhoneNumber":"301234568","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+49"}}` | fPhones changed: primaryPhoneNumber: "301234567" -> "301234568"; additionalPhones: [{"number":"1234567","callingCode":"+49","countryCode":"DE"}] -> []; kept: primaryPhoneCountryCode, primaryPhoneCallingCode |
| 976, 977, 978 | `{"fPhones":{"primaryPhoneCountryCode":null}}` | fPhones changed: primaryPhoneCountryCode: "DE" -> ""; additionalPhones: [{"number":"1234567","callingCode":"+49","countryCode":"DE"}] -> []; kept: primaryPhoneNumber, primaryPhoneCallingCode |
| 979, 980, 981 | `{"fPhones":{"primaryPhoneCallingCode":null}}` | fPhones changed: primaryPhoneCallingCode: "+49" -> ""; additionalPhones: [{"number":"1234567","callingCode":"+49","countryCode":"DE"}] -> []; kept: primaryPhoneNumber, primaryPhoneCountryCode |
| 982, 983, 984 | `{"fPhones":{"primaryPhoneNumber":""}}` | fPhones changed: primaryPhoneNumber: "301234567" -> ""; additionalPhones: [{"number":"1234567","callingCode":"+49","countryCode":"DE"}] -> []; kept: primaryPhoneCountryCode, primaryPhoneCallingCode |
| 985, 986, 987 | `{"fPhones":{"primaryPhoneNumber":null}}` | fPhones changed: primaryPhoneNumber: "301234567" -> ""; additionalPhones: [{"number":"1234567","callingCode":"+49","countryCode":"DE"}] -> []; kept: primaryPhoneCountryCode, primaryPhoneCallingCode |
| 988, 989, 990 | `{"fPhones":{"additionalPhones":[{"number":"7654321","callingCode":"+49","countryCode":"DE"}]}}` | fPhones changed: additionalPhones: [{"number":"1234567","callingCode":"+49","countryCode":"DE"}] -> [{"number":"7654321","callingCode":"+49","countryCode":"DE"}]; kept: primaryPhoneNumber, primaryPhoneCountryCode, primaryPhoneCallingCode |
| 991, 992, 993 | `{"fPhones":{"additionalPhones":[{"number":"7654321","callingCode":"+49","countryCode":"DE"}],"primaryPhoneNumber":"301234999"}}` | **refused** `Provided phone number is invalid 301234999` `BAD_USER_INPUT` / `INVALID_PHONE_NUMBER` |
| 994, 995, 996 | `{"fPhones":{"additionalPhones":[{"number":"7654321","callingCode":"+49","countryCode":"DE"}],"primaryPhoneNumber":"301234999","primaryPhoneCountryCode":"DE","primaryPhoneCallingCode":"+49"}}` | fPhones changed: primaryPhoneNumber: "301234567" -> "301234999"; additionalPhones: [{"number":"1234567","callingCode":"+49","countryCode":"DE"}] -> [{"number":"7654321","callingCode":"+49","countryCode":"DE"}]; kept: primaryPhoneCountryCode, primaryPhoneCallingCode |
| 997, 998, 999 | `{"fPhones":{"additionalPhones":null}}` | fPhones changed: additionalPhones: [{"number":"1234567","callingCode":"+49","countryCode":"DE"}] -> []; kept: primaryPhoneNumber, primaryPhoneCountryCode, primaryPhoneCallingCode |
| 1000, 1001, 1002 | `{"fPhones":{}}` | fPhones changed: additionalPhones: [{"number":"1234567","callingCode":"+49","countryCode":"DE"}] -> []; kept: primaryPhoneNumber, primaryPhoneCountryCode, primaryPhoneCallingCode |
| 1003, 1004, 1005 | `{"fPhones":{"primaryPhoneCountryCode":"AT"}}` | fPhones changed: primaryPhoneCountryCode: "DE" -> "AT"; additionalPhones: [{"number":"1234567","callingCode":"+49","countryCode":"DE"}] -> []; kept: primaryPhoneNumber, primaryPhoneCallingCode |
| 1006, 1007, 1008 | `{"fPhones":{"additionalPhones":[{"number":"999","callingCode":"+49","countryCode":"DE"}]}}` | **refused** `Provided phone number is invalid 999` `BAD_USER_INPUT` / `INVALID_PHONE_NUMBER` |

- **`additionalPhones` is cleared by every update that does not send it** (any phone update that names a primary part, `{}` included, `1002`); it is replaced when sent (`990`), and `additionalPhones: null` clears it (`999`). Primary parts not sent are **kept**; a primary part sent as `null` or `""` becomes `""`.
- **The number is checked with the country / calling code sent in the same request, never with the stored country**: `{number "301234567", calling "+49"}` is accepted (`969`), `{number "301234568", calling "+49"}` is accepted (`972`) although the number alone was refused (226); `{additionalPhones:[...], primaryPhoneNumber:"301234999"}` is refused: `Provided phone number is invalid 301234999` (`993`), the same with country and calling code sent is accepted (`996`). `{primaryPhoneCountryCode: "AT"}` alone replaces the country and keeps number and calling code (the number is not re-checked against it, `1005`).
- Whether `{number, calling code}` also **derives** the country on update cannot be told from these files: the record already held `DE`.

### 10.25 C3 - links on update

Files 1009-1047 (as listed in `probe-write-index.json`).

| Files (base, read, update) | Sent | Result |
|---|---|---|
| 1009, 1010, 1011 | `{"fLinks":{"secondaryLinks":[]}}` | fLinks changed: primaryLinkLabel: "Home" -> ""; primaryLinkUrl: "https://example.com" -> ""; secondaryLinks: [{"label":"Docs","url":"https://example.com/docs"},{"label":"Blog","url":"https://example.com/blog"}] -> [] |
| 1012, 1013, 1014 | `{"fLinks":{"secondaryLinks":[{"label":"One","url":"https://one.example.com"},{"label":"Two","url":"https://two.example.com"}]}}` | fLinks changed: primaryLinkLabel: "Home" -> "One"; primaryLinkUrl: "https://example.com" -> "https://one.example.com"; secondaryLinks: [{"label":"Docs","url":"https://example.com/docs"},{"label":"Blog","url":"https://example.com/blog"}] -> [{"label":"Two","url":"https://two.example.com"}] |
| 1015, 1016, 1017 | `{"fLinks":{"primaryLinkUrl":"https://x.example.com","secondaryLinks":[{"label":"One","url":"https://one.example.com"}]}}` | fLinks changed: primaryLinkLabel: "Home" -> ""; primaryLinkUrl: "https://example.com" -> "https://x.example.com"; secondaryLinks: [{"label":"Docs","url":"https://example.com/docs"},{"label":"Blog","url":"https://example.com/blog"}] -> [{"label":"One","url":"https://one.example.com"}] |
| 1018, 1019, 1020 | `{"fLinks":{"primaryLinkLabel":"L","secondaryLinks":[{"label":"One","url":"https://one.example.com"}]}}` | fLinks changed: primaryLinkLabel: "Home" -> "One"; primaryLinkUrl: "https://example.com" -> "https://one.example.com"; secondaryLinks: [{"label":"Docs","url":"https://example.com/docs"},{"label":"Blog","url":"https://example.com/blog"}] -> [] |
| 1021, 1022, 1023 | `{"fLinks":{"primaryLinkLabel":null}}` | fLinks changed: primaryLinkLabel: "Home" -> ""; primaryLinkUrl: "https://example.com" -> ""; secondaryLinks: [{"label":"Docs","url":"https://example.com/docs"},{"label":"Blog","url":"https://example.com/blog"}] -> [] |
| 1024, 1025, 1026 | `{"fLinks":{"primaryLinkUrl":""}}` | fLinks changed: primaryLinkLabel: "Home" -> ""; primaryLinkUrl: "https://example.com" -> ""; secondaryLinks: [{"label":"Docs","url":"https://example.com/docs"},{"label":"Blog","url":"https://example.com/blog"}] -> [] |
| 1027, 1028, 1029 | `{"fLinks":{"primaryLinkUrl":null}}` | fLinks changed: primaryLinkLabel: "Home" -> ""; primaryLinkUrl: "https://example.com" -> ""; secondaryLinks: [{"label":"Docs","url":"https://example.com/docs"},{"label":"Blog","url":"https://example.com/blog"}] -> [] |
| 1030, 1031, 1032 | `{"fLinks":{}}` | fLinks changed: primaryLinkLabel: "Home" -> ""; primaryLinkUrl: "https://example.com" -> ""; secondaryLinks: [{"label":"Docs","url":"https://example.com/docs"},{"label":"Blog","url":"https://example.com/blog"}] -> [] |
| 1033, 1034, 1035 | `{"fLinks":{"secondaryLinks":null}}` | fLinks changed: primaryLinkLabel: "Home" -> ""; primaryLinkUrl: "https://example.com" -> ""; secondaryLinks: [{"label":"Docs","url":"https://example.com/docs"},{"label":"Blog","url":"https://example.com/blog"}] -> [] |
| 1036, 1037, 1038 | `{"fLinks":{"secondaryLinks":[{"label":"bad","url":"not a url"}]}}` | **refused** `The URL of the link is not valid` `BAD_USER_INPUT` / `INVALID_URL` |
| 1039, 1040, 1041 | `{"fLinks":{"secondaryLinks":[{"label":"bad","url":"not a url"},{"label":"Two","url":"https://two.example.com"}]}}` | **refused** `The URL of the link is not valid` `BAD_USER_INPUT` / `INVALID_URL` |
| 1042, 1043, 1044 | `{"fLinks":{"primaryLinkLabel":"L","primaryLinkUrl":"https://x.example.com","secondaryLinks":[{"label":"One","url":"https://one.example.com"},{"label":"Two","url":"https://two.example.com"}]}}` | fLinks changed: primaryLinkLabel: "Home" -> "L"; primaryLinkUrl: "https://example.com" -> "https://x.example.com"; secondaryLinks: [{"label":"Docs","url":"https://example.com/docs"},{"label":"Blog","url":"https://example.com/blog"}] -> [{"label":"One","url":"https://one.example.com"},{"label":"Two","url":"https://two.example.com"}] |
| 1045, 1046, 1047 | `{"fLinks":{"primaryLinkUrl":"not a url"}}` | **refused** `The URL of the link is not valid` `BAD_USER_INPUT` / `INVALID_URL` |

- **Any update of `fLinks` that does not send a `primaryLinkUrl` together with the label, or that sends `{}` or a `null` or `""` part, clears the whole composite**: `secondaryLinks: []` on a populated record (`1011`), `primaryLinkLabel: null` (`1023`), `primaryLinkUrl: ""` / `null`, `secondaryLinks: null`, and `{}` (`1032`) all leave label `""`, url `""`, `secondaryLinks []`.
- `secondaryLinks: [two items]` **promotes the first and keeps the second** as the only secondary link (`1014`; 223 showed one item). `{primaryLinkUrl, secondaryLinks:[one]}`: the url is set, the label is `""`, the secondary link is **kept** (not promoted, `1017`). `{primaryLinkLabel:"L", secondaryLinks:[one]}`: the secondary item is promoted and **the label sent is lost** (the label becomes the item's, `1020`). Label, url and two secondary links together are all kept as sent (`1044`).
- An invalid url is refused wherever it is: in a secondary item (also when it is the first of two, which would be promoted), in the primary: `The URL of the link is not valid`, `INVALID_URL`.

### 10.26 C4 - files on update

Files 1048-1080 (as listed in `probe-write-index.json`).

| Files (base, read, update) | Sent | Result |
|---|---|---|
| 1051, 1052, 1053 | `{"fFiles":null}` | fFiles [{"label":"probe.txt","fileId":"c7069ff9-40cd-4200-bc9a-91d8b1186d4f","extension":".txt"}] -> null |
| 1060, 1061, 1062 | `{"fFiles":[{"fileId":"6aba467c-cfce-4bf9-a3ff-344c42c145a8","label":"other.txt"}]}` | fFiles [{"label":"probe.txt","fileId":"20c1b8e7-a890-4f06-aab1-c023d28e4946","extension":".txt"}] -> [{"label":"other.txt","fileId":"6aba467c-cfce-4bf9-a3ff-344c42c145a8","extension":".txt"}] |
| 1066, 1067, 1068 | `{"fFiles":[{"fileId":"a4ce3fb2-4cf9-4a02-8d7f-60cf26911dd1","label":"probe.txt"}]}` | fFiles unchanged |
| 1072, 1073, 1074 | `{"fFiles":[{"fileId":"2fc2b41f-714a-4089-a387-ace8843a3e04","label":"renamed.txt"}]}` | fFiles [{"label":"probe.txt","fileId":"2fc2b41f-714a-4089-a387-ace8843a3e04","extension":".txt"}] -> [{"label":"renamed.txt","fileId":"2fc2b41f-714a-4089-a387-ace8843a3e04","extension":".txt"}] |
| 1078, 1079, 1080 | `{"fFiles":[]}` | fFiles [{"label":"probe.txt","fileId":"f83d6b74-d5dd-4f1b-8511-3e556e56efd7","extension":".txt"}] -> null |

- `fFiles: null` on a record that has a file **clears it** (`1053`); `[]` clears it too (`1080`). A list with **another** file replaces the list (`1062`). **The same file again is accepted** (`1068`), and the same file with a new label changes the label (`1074`) - the "already associated" refusal of B9 does not fire for the record that holds the file. What becomes of the replaced file was not read.

### 10.27 C5 - whole-composite null on populated composites

Files 1081-1104 (as listed in `probe-write-index.json`).

| Files (base, read, update) | Sent | Result |
|---|---|---|
| 1081, 1082, 1083 | `{"fCurrency":null}` | fCurrency unchanged |
| 1084, 1085, 1086 | `{"fEmails":null}` | fEmails unchanged |
| 1087, 1088, 1089 | `{"fPhones":null}` | fPhones unchanged |
| 1090, 1091, 1092 | `{"fLinks":null}` | fLinks unchanged |
| 1093, 1094, 1095 | `{"fAddress":null}` | fAddress unchanged |
| 1096, 1097, 1098 | `{"fFullName":null}` | fFullName unchanged |
| 1099, 1100, 1101 | `{"fActor":null}` | fActor unchanged |
| 1102, 1103, 1104 | `{"fRichText":null}` | **refused** `Cannot destructure property 'tiptap' of '(intermediate value)(intermediate value)(intermediate value)' as it is null.` `INTERNAL_SERVER_ERROR` (no subCode) |

- On records whose composites are **populated**, a whole `null` changes nothing for `fCurrency`, `fEmails`, `fPhones`, `fLinks`, `fAddress`, `fFullName` and `fActor` - all seven (`1083-1083`...). The statement of section 5 is true for seven composites, not five. `fRichText: null` is the same `INTERNAL_SERVER_ERROR` as in 247 (`Cannot destructure property 'tiptap' of ... as it is null.`, `1104`).

### 10.28 C6 - per-part merge

Files 1105-1161 (as listed in `probe-write-index.json`).

| Files (base, read, update) | Sent | Result |
|---|---|---|
| 1105, 1106, 1107 | `{"fFullName":{"firstName":"A","lastName":"B"}}` | fFullName changed: firstName: "Ada" -> "A"; lastName: "Lovelace" -> "B" |
| 1108, 1109, 1110 | `{"fFullName":{"lastName":"B"}}` | fFullName changed: lastName: "Lovelace" -> "B"; kept: firstName |
| 1111, 1112, 1113 | `{"fFullName":{}}` | fFullName unchanged |
| 1114, 1115, 1116 | `{"fFullName":{"lastName":null}}` | fFullName changed: lastName: "Lovelace" -> ""; kept: firstName |
| 1117, 1118, 1119 | `{"fFullName":{"firstName":""}}` | fFullName changed: firstName: "Ada" -> ""; kept: lastName |
| 1120, 1121, 1122 | `{"fAddress":{"addressCity":"A","addressLat":1}}` | fAddress changed: addressCity: "Berlin" -> "A"; addressLat: 52.517 -> 1; kept: addressStreet1, addressStreet2, addressPostcode, addressState, addressCountry, addressLng |
| 1123, 1124, 1125 | `{"fAddress":{"addressLat":null}}` | fAddress changed: addressLat: 52.517 -> null; kept: addressStreet1, addressStreet2, addressCity, addressPostcode, addressState, addressCountry, addressLng |
| 1126, 1127, 1128 | `{"fAddress":{"addressStreet1":""}}` | fAddress changed: addressStreet1: "Unter den Linden 1" -> ""; kept: addressStreet2, addressCity, addressPostcode, addressState, addressCountry, addressLat, addressLng |
| 1129, 1130, 1131 | `{"fAddress":{"addressLat":"x"}}` | **refused** `Invalid number value NaN for field "fAddress.addressLat"` |
| 1132, 1133, 1134 | `{"fAddress":{"addressLat":1,"addressLng":2}}` | fAddress changed: addressLat: 52.517 -> 1; addressLng: 13.3889 -> 2; kept: addressStreet1, addressStreet2, addressCity, addressPostcode, addressState, addressCountry |
| 1135, 1136, 1137 | `{"fCurrency":{"amountMicros":5,"currencyCode":"USD"}}` | fCurrency changed: amountMicros: 1234560000 -> 5; currencyCode: "EUR" -> "USD" |
| 1138, 1139, 1140 | `{"fCurrency":{"amountMicros":null}}` | fCurrency changed: amountMicros: 1234560000 -> null; kept: currencyCode |
| 1141, 1142, 1143 | `{"fCurrency":{"currencyCode":null}}` | fCurrency changed: currencyCode: "EUR" -> null; kept: amountMicros |
| 1144, 1145, 1146 | `{"fCurrency":{"currencyCode":"ZZZ"}}` | **refused** `Invalid currency code "ZZZ" for currency field "fCurrency"` |
| 1147, 1148, 1149 | `{"fCurrency":{"currencyCode":""}}` | fCurrency changed: currencyCode: "EUR" -> null; kept: amountMicros |
| 1150, 1151, 1152 | `{"fCurrency":{"amountMicros":"x"}}` | **refused** `Invalid number value NaN for field "fCurrency.amountMicros"` |
| 1153, 1154, 1155 | `{"fCurrency":{}}` | fCurrency unchanged |
| 1156, 1157, 1158 | `{"fActor":{}}` | fActor unchanged |
| 1159, 1160, 1161 | `{"fActor":{"source":"WEBHOOK"}}` | fActor changed: source: "IMPORT" -> "WEBHOOK"; kept: workspaceMemberId, name, context |

- **FullName, Address, Currency: per-part merge, as the first round saw.** Several parts at once are replaced together; a part sent as `null` or `""` becomes `""` (text) or `null` (number part); parts not sent are kept; `{}` changes nothing (`1113, 1155`); `{currencyCode: "ZZZ"}` is refused as on create (`Invalid currency code "ZZZ" for currency field "fCurrency"`, `1146`), `{currencyCode: ""}` clears the code; an `amountMicros` of `"x"` is refused with the `NaN` message.
- **Actor**: `{}` changes nothing (`1158`).

### 10.29 C7 - actor on update

Files 1162-1185 (as listed in `probe-write-index.json`).

| Files (base, read, update) | Sent | Result |
|---|---|---|
| 1162, 1163, 1164 | `{"fActor":{"context":{"provider":"y"}}}` | fActor changed: context: {"provider":"probe","applicationId":null,"workflowId":null} -> {"provider":"y","applicationId":null,"workflowId":null}; kept: source, workspaceMemberId, name |
| 1165, 1166, 1167 | `{"fActor":{"source":null}}` | fActor changed: source: "IMPORT" -> null; kept: workspaceMemberId, name, context |
| 1168, 1169, 1170 | `{"fActor":{"source":"IMPORT","context":{"provider":"y"}}}` | fActor changed: context: {"provider":"probe","applicationId":null,"workflowId":null} -> {"provider":"y","applicationId":null,"workflowId":null}; kept: source, workspaceMemberId, name |
| 1171, 1172, 1173 | `{"fActor":{"name":"x"}}` | fActor changed: name: "System" -> "x"; kept: source, workspaceMemberId, context |
| 1174, 1175, 1176 | `{"fActor":{"context":null}}` | fActor changed: context: {"provider":"probe","applicationId":null,"workflowId":null} -> null; kept: source, workspaceMemberId, name |
| 1177, 1178, 1179 | `{"fActor":{"context":{}}}` | fActor changed: context: {"provider":"probe","applicationId":null,"workflowId":null} -> null; kept: source, workspaceMemberId, name |
| 1180, 1181, 1182 | `{"fActor":{"source":"BOGUS"}}` | **refused** `Invalid value "BOGUS" for field "fActor.source". Valid values are: EMAIL, CALENDAR, WORKFLOW, AGENT, API, IMPORT, MANUAL, SYSTEM, WEBHOOK, APPLICATION` |
| 1183, 1184, 1185 | `{"fActor":{"workspaceMemberId":"20202020-a000-4485-94de-70c2a98daef2"}}` | fActor changed: workspaceMemberId: null -> "20202020-a000-4485-94de-70c2a98daef2"; kept: source, name, context |

- `fActor {context:{provider:"y"}}` changes only the context (`provider` becomes `y`); whether it **merges** or **replaces** cannot be told, because the context before held only `provider` (the other keys were `null`). `{source: null}` sets the source to `null`; `{context: null}` and `{context: {}}` set the context to `null`; `{name: "x"}` **changes the name** (`1173`) and `{workspaceMemberId}` sets it - the client's values are taken (as B8); an invalid source is refused with the enum message.

### 10.30 C8 - system fields on update

Files 1186-1220 (as listed in `probe-write-index.json`).

| Files (base, read, update) | Sent | Result |
|---|---|---|
| 1186, 1187, 1188 | `{"position":5}` | position -275 -> 5 |
| 1189, 1190, 1191 | `{"createdAt":"2024-05-01T12:00:00Z"}` | createdAt "2026-11-18T23:12:45.101Z" -> "2024-05-01T12:00:00.000Z" |
| 1192, 1193, 1194 | `{"updatedAt":"2024-05-01T12:00:00Z"}` | updatedAt "2026-11-18T23:13:37.748Z" -> "2024-05-01T12:00:00.000Z" |
| 1195, 1196, 1197 | `{"deletedAt":"2024-05-01T12:00:00Z"}` | deletedAt null -> "2024-05-01T12:00:00.000Z" |
| 1198, 1199, 1200 | `{"createdBy":{"source":"MANUAL"}}` | createdBy changed: source: "API" -> "MANUAL"; kept: workspaceMemberId, name, context |
| 1201, 1202, 1203 | `{"updatedBy":{"source":"MANUAL"}}` | updatedBy unchanged |
| 1204, 1205, 1206 | `{"id":"77777777-7777-4777-8777-777777777777"}` | id unchanged |
| 1207, 1208, 1209 | `{"position":"x"}` | **refused** `Invalid position value 'x' for field "position"` |
| 1210, 1211, 1212 | `{"searchVector":"'x':1"}` | **refused** `searchVector TS_VECTOR-typed field does not support write operations` |
| 1213, 1214, 1215 | `{"position":null}` | **refused** `Invalid position value null for field "position"` |
| -, -, 1219 | `{"fText":"changed"}` | fText undefined -> "changed"; **also changed:** id, name, createdAt, deletedAt, position, createdBy, fNumber, fBoolean, fDate, fDateTime, fSelect, fMultiSelect, fRating, fUuid, fArray, fRawJson, fCurrency, fEmails, fPhones, fLinks, fAddress, fFullName, fRichText, fFiles, fActor, fRelationId, fMorphRelationCompanyId, fRelation, fMorphRelationCompany |

- `position: 5` is accepted. **`createdAt` and `updatedAt` sent on update are written** (`updatedAt` answers the client's `2024-05-01T12:00:00.000Z`, `1194`); **`deletedAt` sent on update soft-deletes** the record (`1197`); **`createdBy {source:"MANUAL"}` changes `createdBy.source`** and keeps the other parts (`1200`); `updatedBy` sent is ignored; **`id` in `data` is ignored** (the id does not change and nothing is refused, `1206`). `position: "x"` and `null`, and `searchVector`, are refused (messages as on create).
- **An update of a soft-deleted record succeeds**: the record stays soft-deleted and `updatedAt` moves (`1217, 1218, 1219, 1220`, in that order: the soft delete, the read of the deleted record, the update, the read after). The same soft delete had already moved `updatedAt`.

### 10.31 C10 - rich text on update

Files 1221-1247 (as listed in `probe-write-index.json`).

| Files (base, read, update) | Sent | Result |
|---|---|---|
| 1221, 1222, 1223 | `{"fRichText":{"markdown":""}}` | fRichText changed: markdown: "# Title" -> ""; tiptap: "{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"heading\",\"attrs\":{\"level\":1},\"content\":[{\"type\":\"text\",\"text\":\"Title\"}]}]}" -> null |
| 1224, 1225, 1226 | `{"fRichText":{"markdown":"X","tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"from tiptap\"}]}]}"}}` | fRichText changed: markdown: "# Title" -> "from tiptap"; tiptap: "{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"heading\",\"attrs\":{\"level\":1},\"content\":[{\"type\":\"text\",\"text\":\"Title\"}]}]}" -> "{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"from tiptap\"}]}]}" |
| 1227, 1228, 1229 | `{"fRichText":{"tiptap":"{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"from tiptap\"}]}]}"}}` | fRichText changed: markdown: "# Title" -> "from tiptap"; tiptap: "{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"heading\",\"attrs\":{\"level\":1},\"content\":[{\"type\":\"text\",\"text\":\"Title\"}]}]}" -> "{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"from tiptap\"}]}]}" |
| 1230, 1231, 1232 | `{"fRichText":{"blocknote":"x"}}` | **refused** `Invalid blocknote value for field "fRichText.blocknote" - must contain valid JSON` |
| 1233, 1234, 1235 | `{"fRichText":{}}` | fRichText changed: markdown: "# Title" -> ""; tiptap: "{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"heading\",\"attrs\":{\"level\":1},\"content\":[{\"type\":\"text\",\"text\":\"Title\"}]}]}" -> null |
| 1236, 1237, 1238 | `{"fRichText":{"markdown":"X"}}` | fRichText changed: markdown: "# Title" -> "X"; tiptap: "{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"heading\",\"attrs\":{\"level\":1},\"content\":[{\"type\":\"text\",\"text\":\"Title\"}]}]}" -> "{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"paragraph\",\"content\":[{\"type\":\"text\",\"text\":\"X\"}]}]}" |
| 1239, 1240, 1241 | `{"fRichText":{"tiptap":""}}` | fRichText changed: markdown: "# Title" -> ""; tiptap: "{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"heading\",\"attrs\":{\"level\":1},\"content\":[{\"type\":\"text\",\"text\":\"Title\"}]}]}" -> null |
| 1242, 1243, 1244 | `{"fRichText":{"markdown":null}}` | fRichText changed: markdown: "# Title" -> ""; tiptap: "{\"type\":\"doc\",\"attrs\":{\"schemaVersion\":1},\"content\":[{\"type\":\"heading\",\"attrs\":{\"level\":1},\"content\":[{\"type\":\"text\",\"text\":\"Title\"}]}]}" -> null |
| 1245, 1246, 1247 | `{"fRichText":{"tiptap":"not json"}}` | **refused** `Invalid tiptap value for field "fRichText.tiptap" - ✖ Invalid input: expected object, received null` |

- `{markdown: ""}`, `{}`, `{tiptap: ""}` and `{markdown: null}` all **clear both parts** (`markdown ""`, `tiptap null`) - `{}` is not "no change" for rich text. `{markdown: "X", tiptap: <doc>}` and `{tiptap: <doc>}`: the **tiptap wins** and `markdown` is derived from it (`1226, 1229`). `{markdown: "X"}` regenerates `tiptap` (as 207). `{blocknote: "x"}` and a `tiptap` that is not JSON are refused with the B7 messages.

### 10.32 C-order - several invalid fields in one update

Files 1248-1277 (as listed in `probe-write-index.json`).

| Files (base, read, update) | Sent | Result |
|---|---|---|
| 1248, 1249, 1250 | `{"fText":123,"fNumber":"x"}` | **refused** `Invalid string value 123 for text field "fText"` |
| 1251, 1252, 1253 | `{"fNumber":"x","fText":123}` | **refused** `Invalid number value 'x' for field "fNumber"` |
| 1254, 1255, 1256 | `{"fUuid":"x","fBoolean":"x"}` | **refused** `Invalid UUID value 'x' for field "fUuid"` |
| 1257, 1258, 1259 | `{"fBoolean":"x","fUuid":"x"}` | **refused** `Invalid boolean value 'x' for field "fBoolean"` |
| 1260, 1261, 1262 | `{"fSelect":"FOUR","fDate":"x"}` | **refused** `Invalid value "FOUR" for field "fSelect". Valid values are: ONE, TWO, THREE` |
| 1263, 1264, 1265 | `{"fDate":"x","fSelect":"FOUR"}` | **refused** `Invalid value 'x' for date field "fDate". Expected format: 'YYYY-MM-DD'` |
| 1266, 1267, 1268 | `{"fCurrency":{"currencyCode":"ZZZ"},"fPhones":{"primaryPhoneNumber":"999","primaryPhoneCountryCode":"DE"}}` | **refused** `Invalid currency code "ZZZ" for currency field "fCurrency"` |
| 1269, 1270, 1271 | `{"fPhones":{"primaryPhoneNumber":"999","primaryPhoneCountryCode":"DE"},"fCurrency":{"currencyCode":"ZZZ"}}` | **refused** `Provided phone number is invalid 999` `BAD_USER_INPUT` / `INVALID_PHONE_NUMBER` |
| 1272, 1273, 1274 | `{"zzz":1,"fNumber":"x"}` | **refused** `Object eckProbe doesn't have any "zzz" field.` |
| 1275, 1276, 1277 | `{"fNumber":"x","zzz":1}` | **refused** `Invalid number value 'x' for field "fNumber"` |

- The first error is the one for **the first key as the client wrote it**, in both orders, for scalars and for a composite next to a scalar, and for an unknown key (`1250, 1253, 1274, 1277`). The order of the object's fields does not matter.

## Read, not observed

- Nothing in this file is stated from source without a request behind it.
- Not observed: what Postgres holds (the supervisor reads it), REST writes, bulk operations (`updateEckProbes`, `deleteEckProbes`), `mergeEckProbes`, sorting, pagination, aggregates, nested relation reads.
- Section 10 (second round) is observed the same way and covers write input (create and update): see `eck/docs/wp/WP-035-probe-results.md` for what it settles and what it leaves open.
