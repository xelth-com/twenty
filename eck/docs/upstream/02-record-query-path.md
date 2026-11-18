# Upstream facts 02 - the record query path: Postgres layout, read pipeline, result shaping, generated schema, writes, Redis, test assets

Derived from upstream release twenty/v2.60.0 on 2026-11-18. These are facts about upstream code, not decisions of this fork. Lines marked "inference" were not confirmed in code and must be confirmed by a differential test before anything relies on them. Re-derive after every upstream merge (see eck/docs/UPSTREAM_SYNC.md); a stale line here is worse than a missing one.

All paths are relative to `packages/twenty-server/src/engine/` unless they start with `twenty-shared/`, `twenty-server/` or `test/`.

## 1. Postgres layout

### Schemas and metadata tables

- The workspace schema name is `workspace_${uuidToBase36(workspaceId)}` (`workspace-datasource/utils/get-workspace-schema-name.util.ts:3-4`).
  - `uuidToBase36` strips the dashes, reads the hex as a BigInt and calls `.toString(36)` (`twenty-shared/src/utils/uuidToBase36.ts`).
  - The ORM calls this function every time (`twenty-orm/table-shape/utils/build-workspace-table-shape.util.ts:121`).
  - `core."dataSource".schema` still exists (`metadata-modules/data-source/data-source.entity.ts:17,30`), but the read path does not use it.
- Metadata lives in schema `core` (inference: there is no explicit schema in the decorator, so it comes from the core datasource).
  - `core."objectMetadata"` (`metadata-modules/object-metadata/object-metadata.entity.ts:48`). Columns: id, dataSourceId, nameSingular, namePlural, labelSingular/labelPlural, isActive, isSystem, isSearchable, isAuditLogged, duplicateCriteria (jsonb), labelIdentifierFieldMetadataId, imageIdentifierFieldMetadataId, applicationId, universalIdentifier.
  - `targetTableName` (:120) is deprecated: mocks set it to `'DEPRECATED'`. Do not use it.
  - `core."fieldMetadata"` (`metadata-modules/field-metadata/field-metadata.entity.ts:52`). Columns: objectMetadataId, type (varchar), name, defaultValue, options and settings (jsonb), isNullable, isUnique, relationTargetFieldMetadataId, relationTargetObjectMetadataId, morphId, isActive, isSystem.
  - The runtime never reads these tables per request. It reads "flat" maps from the workspace cache: `flatObjectMetadataMaps` and `flatFieldMetadataMapsOrm`, shaped by `metadata-modules/flat-*-metadata`.
- Each workspace has `core.workspace.metadataVersion` (int) (`core-modules/workspace/workspace.entity.ts:282`).

### Naming rules

The canonical derivation is `twenty-orm/table-shape/utils/build-workspace-table-shape.util.ts:25-127`.

| Thing | Rule | Ref |
|---|---|---|
| Table | `nameSingular`, prefixed with `_` when the object's application is not the Twenty standard app (custom objects and app-installed objects) | `utils/compute-table-name.util.ts:3`, `utils/compute-object-target-table.util.ts:6-16` |
| Scalar column | field `name` | table-shape:110 |
| Composite column | `${fieldName}${pascalCase(subField)}`, e.g. FULL_NAME `name` -> `nameFirstName`, `nameLastName` | `metadata-modules/field-metadata/utils/compute-column-name.util.ts:42-48` |
| Relation FK | MANY_TO_ONE side only: `${name}Id`; ONE_TO_MANY has no column | `metadata-modules/field-metadata/utils/compute-morph-or-relation-field-join-column-name.util.ts:5`; table-shape:50-75 |
| Morph relation | one fieldMetadata row per target, sharing a `morphId`. Row name is `${name}${Capitalize(target.nameSingular)}` for MANY_TO_ONE and `...namePlural` for ONE_TO_MANY. FK is `${thatName}Id` | `metadata-modules/field-metadata/utils/compute-morph-relation-flat-field-name.util.ts`; `metadata-modules/flat-field-metadata/utils/from-morph-relation-create-field-input-to-flat-field-metadatas.util.ts:89-99` |
| Enum type | `"<schema>"."<table>_<column>_enum"` for SELECT, MULTI_SELECT and RATING (and the ACTOR `source` sub-column, e.g. `createdBySource`) | `workspace-manager/workspace-migration/utils/compute-postgres-enum-name.util.ts:12`; `workspace-manager/workspace-migration/workspace-migration-runner/utils/generate-column-definitions.util.ts:86-90` |

### Column types

From `workspace-manager/workspace-migration/workspace-migration-runner/utils/field-metadata-type-to-column-type.util.ts`:

- text: TEXT, ARRAY, RICH_TEXT sub-fields
- uuid: UUID
- numeric: NUMERIC
- float: NUMBER, POSITION
- boolean: BOOLEAN
- timestamptz: DATE_TIME
- date: DATE
- enum: RATING, SELECT, MULTI_SELECT
- jsonb: FILES, RAW_JSON
- tsvector: TS_VECTOR
- ARRAY and MULTI_SELECT columns are `[]` arrays (`generate-column-definitions.util.ts:170-172`).

### Base columns

- Every object has `id`, `createdAt`, `updatedAt`, `deletedAt` (`twenty-orm/base.workspace-entity.ts`).
- Custom objects add `name`, `position`, `createdBy*`, `updatedBy*` and `searchVector` (`twenty-orm/custom.workspace-entity.ts`).
- Soft delete: unless the filter mentions `deletedAt` (directly or under and/or/not), every select appends `"alias"."deletedAt" IS NULL`. The same applies to joined and EXISTS targets (`twenty-orm/sql/utils/build-select-statement.util.ts:441-448,509-523`; `api/graphql/graphql-query-runner/graphql-query-parsers/graphql-query.parser.ts:77-116`).

### Search vector

- Column `searchVector` (`metadata-modules/search-field-metadata/constants/search-vector-field.constants.ts`) is `GENERATED ALWAYS AS (to_tsvector('simple', <col1> || ' ' || ...))`. The columns come from searchable fields (`workspace-manager/utils/get-ts-vector-column-expression.util.ts:20-31`).
- PHONES fields add international-format variants (:61-78).
- Because the column is generated, there is no search-indexing job.

### FieldMetadataType enum

From `twenty-shared/src/types/FieldMetadataType.ts`: ACTOR, ADDRESS, ARRAY, BOOLEAN, CURRENCY, DATE, DATE_TIME, EMAILS, FILES, FULL_NAME, LINKS, MORPH_RELATION, MULTI_SELECT, NUMBER, NUMERIC, PHONES, POSITION, RATING, RAW_JSON, RELATION, RICH_TEXT, SELECT, TEXT, TS_VECTOR, UUID.

### Composite types

From `twenty-shared/src/types/composite-types/*`. FILES is plain jsonb, not composite.

| Type | Sub-fields (type) |
|---|---|
| ACTOR | source (SELECT, required), workspaceMemberId (UUID), name (TEXT, required), context (RAW_JSON) |
| ADDRESS | addressStreet1, addressStreet2, addressCity, addressPostcode, addressState, addressCountry (TEXT); addressLat, addressLng (NUMERIC) |
| CURRENCY | amountMicros (NUMERIC), currencyCode (TEXT) |
| EMAILS | primaryEmail (TEXT), additionalEmails (RAW_JSON) |
| FULL_NAME | firstName, lastName (TEXT) |
| LINKS | primaryLinkLabel, primaryLinkUrl (TEXT), secondaryLinks (RAW_JSON) |
| PHONES | primaryPhoneNumber, primaryPhoneCountryCode, primaryPhoneCallingCode (TEXT), additionalPhones (RAW_JSON) |
| RICH_TEXT | blocknote (TEXT, deprecated), markdown (TEXT), tiptap (TEXT) |

## 2. The read pipeline

### GraphQL workspace queries do not run through graphql-js

- `api/graphql/direct-execution/hooks/use-direct-execution.hook.ts` is a Yoga `onRequest` plugin. For any authenticated request whose top-level fields are all workspace resolvers, it parses the document and calls `DirectExecutionService.execute`.
  - Mixing core and workspace fields is rejected ("split it into separate queries").
  - Subscriptions and core fields such as `search` fall through to normal execution.
  - I found no feature-flag gate.

### Call order

1. `api/graphql/direct-execution/direct-execution.service.ts:232` `executeWorkspaceQuery`: extract top-level fields, fragments, apply variable defaults, `extractArgumentsFromAst`.
2. Resolver name to entry via the `graphQLResolverNameMap` cache.
3. `api/graphql/workspace-resolver-builder/factories/find-many-resolver.factory.ts` (and `find-one-...`, etc.).
4. `api/common/common-query-runners/common-find-many-query-runner.service.ts`, via `CommonBaseQueryRunnerService.execute` (`api/common/common-query-runners/common-base-query-runner.service.ts:125`): speed limit, `validate`, `parseSelectedFields`, `computeArgs` (orderBy and filter arg processors), pre-query hooks, complexity check, then `run` inside `executeInWorkspaceContext`, then `processQueryResult` (result getters), visibility restrictions, post hooks.
5. `api/graphql/graphql-query-runner/graphql-query-parsers/graphql-query.parser.ts` (filter, order, deletedAt).
6. Custom SQL builder `twenty-orm/query-builder/workspace-select-query-builder.ts` with `twenty-orm/sql/utils/build-select-statement.util.ts`. It is no longer TypeORM's QueryBuilder.
7. `twenty-orm/utils/format-result.util.ts`.
8. `ObjectRecordsToGraphqlConnectionHelper.createConnection`.
9. `api/graphql/direct-execution/utils/graphql-format-result-from-selected-fields.util.ts`.

### REST

- `api/rest/core/controllers/rest-api-core.controller.ts` (GET `*path`, GET `*path/groupBy`, POST `*path/duplicates`, PATCH `*path/restore` and `/merge`, etc.) goes through `api/rest/core/services/rest-api-core.service.ts` and `api/rest/core/handlers/rest-api-*.handler.ts` into the same `Common*QueryRunnerService`.
- The REST find-many response is `{data:{<plural>:[...]}, totalCount:Number, pageInfo}` (`api/rest/core/handlers/rest-api-find-many.handler.ts:91-98`).

### Find-many algorithm

From `api/common/common-query-runners/common-find-many-query-runner.service.ts:64-265`:

- Filter is applied twice: once to an aggregate clone and once to the main query.
- orderBy is the user list plus `{id: AscNullsLast}` (`api/common/constants/default-id-order-by-tiebreaker.constant.ts`), deduplicated by path (`api/utils/resolve-order-by-leaves.utils.ts:188-361`).
- Page size is `min(first ?? last ?? 200, 200)` (`api/common/common-query-runners/utils/get-find-many-page-size.util.ts`; QUERY_MAX_RECORDS=200). The query runs with `LIMIT size+1`; `offset` is passed through.
- Validation errors: first+last, before+after, before+first, after+last, negative first or last (:317-363).
- Filtering or ordering through a to-many join is rejected (:175-185).

### Filter operators

- Allowed operators per field type: `api/common/common-args-processors/filter-arg-processor/utils/get-operators-for-field-type.util.ts`. SQL: `record-filter/utils/compute-where-condition-parts.ts:63-233`.
- Parameter names are `key + random 10-hex`.
- "nullEq" in the table below means the null-equivalent value; the full rule is in the next subsection.

| Op | SQL (f = `"alias"."col"`) |
|---|---|
| eq | `f = :p`; DATE_TIME: `(f >= :p AND f < :p::timestamptz + interval '1 millisecond')`; if the value is nullEq, adds ` OR f IS NULL` |
| neq | `(f != :p OR f IS NULL)`; value null gives `f IS NOT NULL`; nullEq gives `(f != '' AND f IS NOT NULL)`; DATE_TIME uses the ms window |
| gt / gte / lt / lte | `>`, `>=`, `<`, `<=`; DATE_TIME gt is `>= p+1ms`, lte is `< p+1ms` |
| in | `f IN (:...p)` (empty array rejected) |
| is | `f IS NULL` when the value is `'NULL'`, otherwise `IS NOT NULL`; plus ` OR f = <nullEq>` for text/array types |
| like / ilike | `f::text LIKE / ILIKE :p` (+ `OR f IS NULL` when nullEq) |
| startsWith | `f::text ^@ :p` |
| endsWith | `RIGHT(f::text, LENGTH(:p)) = :p` |
| containsAny | `f::text[] && ARRAY[:...p]::text[]` |
| containsIlike | `EXISTS (SELECT 1 FROM unnest(f) AS elem WHERE elem ILIKE :p)` |
| isEmptyArray | true: `(f = '{}' OR f IS NULL)`; false: the negation |
| gtField / gteField / ltField / lteField | column-to-column comparison (`twenty-shared/src/constants/FieldReferenceFilterOperators.ts`); the parser's field-reference branch (`api/graphql/graphql-query-runner/graphql-query-parsers/graphql-query-filter/graphql-query-filter-field.parser.ts`) |
| internal only | contains, notContains, search, isStrictly, gtStrict, eqStrict (keyset cursors use the *Strict forms) |

Operator sets per type (`api/common/common-args-processors/filter-arg-processor/constants/filter-operators.constant.ts`):

- TEXT: eq, neq, gt..lte, in, is, like, ilike, startsWith, endsWith
- NUMBER/NUMERIC/POSITION and DATE/DATE_TIME: eq, neq, gt..lte, in, is, plus the *Field operators
- BOOLEAN: eq, is
- UUID/RELATION: eq, neq, gt..lte, in, is
- ARRAY: containsIlike, is, isEmptyArray
- MULTI_SELECT: containsAny, is, isEmptyArray
- SELECT/RATING: eq, neq, gt..lte, in, containsAny, is, isEmptyArray
- RAW_JSON/FILES: is, like, ilike
- RICH_TEXT: ilike
- Composite and TS_VECTOR top level: eq, neq, is

### Null-equivalent rule (filters)

`findPostgresDefaultNullEquivalentValue(value, fieldType, subFieldKey)` (`record-filter/utils/find-postgres-default-null-equivalent-value.util.ts:10`) returns a null-equivalent only when the filter value is itself null-equivalent (`isNullEquivalentTextFieldValue` / `isNullEquivalentArrayFieldValue`) or the string `'NULL'`. Otherwise it returns undefined and no widening happens. Values are from `record-filter/constants/null-equivalent-values.constant.ts`: text `''` (:3), array `'{}'` (:9).

| Field type | Sub-field | Null-equivalent | Ref (util.ts) |
|---|---|---|---|
| TEXT | (whole field) | `''` | :16 |
| MULTI_SELECT, ARRAY | (whole field) | `'{}'` | :20-21 |
| ACTOR | name | `''` | :25-27 |
| ADDRESS | addressStreet1, addressStreet2, addressCity, addressState, addressPostcode, addressCountry | `''` | :35-57 |
| EMAILS | primaryEmail | `''` | :65-67 |
| EMAILS | additionalEmails | `'{}'` | :71 |
| LINKS | primaryLinkUrl, primaryLinkLabel | `''` | :79-85 |
| LINKS | secondaryLinks | `'{}'` | :89 |
| PHONES | primaryPhoneNumber, primaryPhoneCountryCode, primaryPhoneCallingCode | `''` | :98-108 |
| PHONES | additionalPhones | `'{}'` | :112 |
| RICH_TEXT | markdown | `''` | :120-122 |
| FULL_NAME | firstName, lastName | `''` | :130-136 |
| all other types and sub-fields (incl. ADDRESS lat/lng, CURRENCY, ACTOR source/workspaceMemberId/context, RICH_TEXT blocknote/tiptap) | - | none | - |

Read-side counterpart (`DEFAULT_COMPOSITE_FIELDS_NULL_EQUIVALENT_VALUE`, constant.ts:11-51; used by `twenty-orm/utils/format-result.util.ts`): the same composite sub-fields read NULL back as `''` (text) or `[]` (array), and top-level TEXT reads back as `''` and ARRAY/MULTI_SELECT as `[]` (constant.ts:5,7).

### Combinators and nesting

- `and`/`or` take an array or an object and become bracket groups. `not` becomes NotBrackets (`api/graphql/graphql-query-runner/graphql-query-parsers/utils/apply-filter-entries-to-where-expression.util.ts:61-67`).
- A composite filter `{name:{firstName:{eq}}}` becomes column `${field}${Capitalize(sub)}`, and the sub-conditions are ANDed (`graphql-query-filter-field.parser.ts:434`).
- Relation filters (`:178-300`) go at most 1 hop deep (`MAX_RELATION_FILTER_DEPTH=1`). Many-to-one adds a join with alias equal to the field name. One-to-many becomes a correlated `EXISTS`, and only on the root object.
- A filter key may be a field name or a join column name (`companyId`).

### orderBy

- Direction enum: AscNullsFirst, AscNullsLast, DescNullsFirst, DescNullsLast. Each maps to `ASC|DESC NULLS FIRST|LAST`. For `before` (backward) pagination both the direction and the nulls placement flip (`api/utils/get-effective-scan-order.util.ts:11-25`).
- Composite fields need a sub-field: `{name:{firstName:Dir}}`. Relations need a nested field: `{company:{name:Dir}}`, a to-one join.
- RAW_JSON sub-fields are sortable but do not appear in cursors.
- The parser computes `useLower` and `castToText` (TEXT/SELECT, `api/graphql/graphql-query-runner/graphql-query-parsers/graphql-query-order/graphql-query-order.parser.ts`). The find-many path drops them because `buildOrderByClauses` only reads order and nulls (`twenty-orm/sql/utils/build-order-by-clauses.util.ts`). Inference: plain `ORDER BY "person"."name" ASC NULLS LAST` with no `LOWER()`. Only groupBy's `getOrderByRawSQL` applies `LOWER(...)` and `::text` (`graphql-query.parser.ts:173-216`).

### Cursor pagination

- `api/graphql/graphql-query-runner/utils/cursors.util.ts:36-95`: cursor = `base64url(JSON.stringify({...orderByLeafValues, id}))`, base64url without padding. Decoding uses `Buffer.from(c,'base64')`, which also accepts url-safe input (:24).
- Leaf values are nested by path, e.g. `{"name":{"firstName":"Ann"},"id":"…"}`.
- Values come from the raw rows, not the formatted records (`api/utils/build-order-by-values-by-record-id.util.ts`). `getRawAndEntities` parses TIMESTAMPTZ and DATE as raw Postgres TEXT (`twenty-orm/query-builder/workspace-select-query-builder.ts:615-633`).
- Example with no orderBy: `{"id":"20202020-…"}`. With orderBy createdAt: `{"createdAt":"2024-05-01 12:00:00.123456+00","id":"…"}` (Postgres text form, inference) encoded base64url.
- The keyset filter is an OR of `(eq on earlier leaves AND strict compare on this leaf)` (`api/utils/compute-cursor-arg-filter.util.ts`), ANDed with the user filter. A cursor missing a leaf value is an error.
- pageInfo:
  - forward: hasNextPage = fetched > limit; hasPreviousPage = Boolean(after)
  - backward: rows are reversed; hasNextPage = Boolean(before); hasPreviousPage = fetched > limit
  - `api/utils/build-cursor-page.util.ts`. startCursor and endCursor come from the first and last record, null when empty.
- totalCount is an aggregate field, computed only when selected: `COUNT("obj"."id")` on the filter-only clone (no cursor, no limit) (`api/graphql/graphql-query-runner/helpers/process-aggregate.helper.ts`; `api/graphql/workspace-schema-builder/utils/get-available-aggregations-from-object-fields.util.ts:218`).

### Aggregate fields and nested relations

- Aggregate field names: `countUniqueValues|countEmpty|countNotEmpty|percentageEmpty|percentageNotEmpty|min|max|avg|sum|countTrue|countFalse` + `Capitalize(field)`. The SQL is `NULLIF(CONCAT(cols),'')`-based CASE expressions (`process-aggregate.helper.ts`).
- Nested relations (`api/common/common-nested-relations-processor/process-nested-relations.helper.ts`) run one or more SQL queries per relation per level. There are no joins. Concurrency is limited.
  - Many-to-one: `WHERE id IN (:...ids)` with `withDeleted`.
  - One-to-many: per-parent limit via `FROM (VALUES ('id'::uuid),…) CROSS JOIN LATERAL (… LIMIT n)`, then a hydration query by ids (:547-611).
  - Per-parent limit is `min(first, 60)` (QUERY_MAX_RECORDS_FROM_RELATION).
  - Nested connections accept filter, orderBy and first. With no orderBy, row order is unspecified.
  - Limits: selection depth `MAX_SELECTION_DEPTH=2`; connection depth 5 (`api/graphql/graphql-query-runner/constants/connection-max-depth.constant.ts`).
  - In nested connections, totalCount defaults to the array length (helper :252); hasNext and hasPrevious are always false.
- groupBy:
  - Resolver `<plural>GroupBy`, args groupBy, filter, orderBy, orderByForRecords, viewId, limit, offsetForRecords.
  - Code: `api/common/common-query-runners/common-group-by-query-runner.service.ts`, `api/graphql/graphql-query-runner/group-by/*`, `api/common/common-query-runners/utils/get-group-by-expression.util.ts`.
  - Not traced in detail.
- findDuplicates: args `ids` or `data[]`, using `objectMetadata.duplicateCriteria` (`api/common/common-query-runners/common-find-duplicates-query-runner.service.ts`, `api/utils/build-duplicate-conditions.util.ts`). Not traced in detail.
- search: a core resolver, not per-object (`core-modules/search/search.resolver.ts:54`, `core-modules/search/services/search.service.ts:302-362`).
  - Ranking: `ts_rank_cd("searchVector", to_tsquery('simple', public.unaccent_immutable(:terms)))` DESC, then `ts_rank` on the OR-terms DESC.
  - ILIKE fallback with a timeout; its own cursor is encoded through `encodeCursorData`.

## 3. Result shaping

1. `twenty-orm/utils/format-result.util.ts`
   - Rebuilds composites from flat columns via a map from composite column to `{parentField, prop}` (:230-260).
   - NULL text becomes `''`; NULL arrays become `[]`; NULL composite sub-fields get the null-equivalent table values (`''`/`[]`).
   - The string array `'{a,b}'` is split.
   - The ACTOR default is `{source:'MANUAL', name:'', workspaceMemberId:null, context:{}}`. A nullable composite whose selected required sub-fields are all null becomes null.
   - A DATE_TIME string is turned into a Date.
2. `twenty-orm/utils/format-composite-field-value.util.ts`: CURRENCY `amountMicros` goes through `parseInt`; ADDRESS lat and lng go through `parseFloat`.
3. `api/common/common-result-getters/common-result-getters.service.ts`
   - FILES and RICH_TEXT (tiptap) handlers re-sign file URLs.
   - workspaceMember `avatarUrl` is re-signed (`api/graphql/workspace-query-runner/factories/query-result-getters/handlers/workspace-member-query-result-getter.handler.ts`).
   - The signed URL is `${serverUrl}/file/<folder>/<id>?token=<JWT>` and expires (`core-modules/file/file-url/file-url.service.ts:207-213`). It is time-variant, so differential tests must normalize it.
4. `api/graphql/graphql-query-runner/helpers/object-records-to-graphql-connection.helper.ts`
   - Builds `{...aggregates, edges:[{node,cursor}], pageInfo, totalCount}`.
   - Arrays become connections; objects become nested records.
   - Dates go through `toISOString()`.
   - Nested-connection cursors are encoded with the parent's `order` (inference: values read from the formatted record).
5. `api/graphql/direct-execution/utils/graphql-format-result-from-selected-fields.util.ts`. This step determines the bytes:
   - Keys are emitted in selection order, keyed by field name. Aliases are honored only at the top level; nested aliases collapse onto the field name (`api/graphql/workspace-resolver-builder/utils/get-resolver-selected-fields.util.ts`), which is an inference from that code.
   - Missing values become null.
   - Typenames: record `__typename` is `pascalCase(nameSingular)`, Connection is `XConnection`, Edge is `XEdge`, `PageInfo`, GroupByConnection is `XGroupByConnection` (`twenty-shared/src/utils/graphql/graphql-get-typename.util.ts`). Composite typename is `pascalCase(FieldMetadataType)`, e.g. `FullName` (:218).
   - NUMBER values that arrive as numeric strings are converted with `Number()` (:197). Aggregate numeric strings are converted too (:340s).
   - NUMERIC stays a string (inference).
   - The output goes through `Response.json`, i.e. `JSON.stringify`.
6. pg type parsing: DATE stays the raw `'YYYY-MM-DD'` (`workspace-query-executor/services/workspace-query-executor.service.ts:26-31`; `twenty-server/src/database/pg/set-pg-date-type-parser.ts`).

## 4. The generated GraphQL schema

- Built in `api/graphql/workspace-schema.factory.ts`, `api/graphql/workspace-schema-builder/workspace-graphql-schema.factory.ts` and `api/graphql/workspace-schema-builder/graphql-type-generators/*`. The SDL is cached by `api/graphql/workspace-graphql-schema-sdl/workspace-graphql-schema-sdl.service.ts`.
- Operation names come from `utils/get-resolver-name.util.ts`. The same table drives `graphQLResolverNameMap` (`api/graphql/direct-execution/utils/build-resolver-name-map.util.ts`).

| Method | Name | Method | Name |
|---|---|---|---|
| findMany | camel(plural) | findOne | camel(singular) |
| findDuplicates | camel(singular)+`Duplicates` | groupBy | camel(plural)+`GroupBy` |
| createOne / createMany | `create`+Pascal(singular / plural) | updateOne / updateMany | `update`+… |
| deleteOne / deleteMany | `delete`+… | destroyOne / destroyMany | `destroy`+… |
| restoreOne / restoreMany | `restore`+… | mergeMany | `merge`+Pascal(plural) |

- Arguments (`api/graphql/workspace-schema-builder/utils/get-resolver-args.util.ts`):
  - findMany: first, last, offset, before, after, filter, orderBy[]
  - findOne: filter!
  - createOne: data!, upsert, shareWith
  - updateOne: id!, data!
  - findDuplicates: ids, data
  - mergeMany: ids, conflictPriorityIndex, dryRun
- Type names:
  - inputs: `XFilterInput`, `XOrderByInput`, `XCreateInput`, `XUpdateInput`, `XGroupByInput`, `XOrderByWithGroupByInput`, `XRelationInput`, `XConnectInput`, `XWhereUniqueInput`
  - composites: `FullNameFilterInput`, etc.
  - enums: `${Pascal(object)}${Pascal(field)}Enum`
  - outputs: `X`, `XConnection`, `XEdge`, `XGroupByConnection`
  - (`api/graphql/workspace-schema-builder/graphql-type-generators/**`)
- Version and hash:
  - SDL cache key `graphql:type-defs:<wsId>:<metadataCacheHash>`. The hash is sha256 of the sorted per-key hashes of flatObjectMetadataMaps, flatFieldMetadataMaps, flatFieldMetadataOptionMaps, flatIndexMaps and flatApplicationMaps (`workspace-cache/utils/combine-cache-hashes.util.ts`; `api/graphql/workspace-graphql-schema-sdl/constants/schema-sdl-cache-dependencies.constant.ts`; `workspace-graphql-schema-sdl.service.ts:139`).
  - Every workspace cache entry `<keyName>:<wsId>` also has a `:hash` key.
  - `metadataVersion` is incremented in Postgres and in Redis (`metadata:workspace-metadata-version:<wsId>`) by `metadata-modules/workspace-metadata-version/services/workspace-metadata-version.service.ts`.

## 5. Writes and side effects

- Sequence (`api/common/common-query-runners/common-base-query-runner.service.ts:125-190`, 240-272, 335-363): validate, then `computeArgs`, then pre-query hooks, then run, then result getters and visibility, then post-query hooks (run after commit when inside a transaction).
- `computeArgs` for writes uses `DataArgProcessorService`, which runs the per-type validators and transformers in `api/common/common-args-processors/data-arg-processor/*`, plus `RecordPositionService.overridePositionOnRecords`.
- Position (`core-modules/record-position/services/record-position.service.ts:78-145`): `'first'` or undefined becomes `MIN(position) - index - 1`; `'last'` becomes `MAX + index + 1`; a number is kept.
- Actor: pre-hooks `*.createOne/createMany` set createdBy and updatedBy; `*.updateOne/updateMany` set updatedBy (`core-modules/actor/query-hooks/*`). Values (`core-modules/actor/utils/*`):
  - user: `{source:'MANUAL', workspaceMemberId, name:"<first> <last>", context:{}}`
  - API key: `{source:'API', name:apiKey.name, workspaceMemberId:null, context:{}}`
  - application or agent: their own builders

### Events

- The ORM repository emits `<nameSingular>.<action>` with action in created, updated, deleted (soft delete), destroyed, restored, upserted (`twenty-orm/repository/workspace-repository.ts:103-106,1403-1417`). Inside a transaction the emit is deferred with `afterCommit` (`twenty-orm/datasource/workspace-data-source.ts:90-120`).
- Transport is the in-process EventEmitter2 (`workspace-event-emitter/workspace-event-emitter.ts`).
- Payload: `{name, workspaceId, objectMetadata (flat), events:[{recordId, userId?, userWorkspaceId?, workspaceMemberId?, properties:{before?, after?, updatedFields?, diff?}}]}` (`twenty-shared/src/database-events/*`).

### Consumers

The main consumer is `api/graphql/workspace-query-runner/listeners/entity-events-to-db.listener.ts`.

- Realtime: `ObjectRecordEventPublisher.publish`, in-process, then Redis pub/sub.
- Webhooks: `webhook-queue` job `CallWebhookJobsJob`.
- Logic-function and agent DB triggers: `trigger-queue` jobs `CallDatabaseEventTriggerJobsJob` and `CallAgentDatabaseEventTriggersJob`.
- Timeline: `entity-events-to-db-queue` job `UpsertTimelineActivityFromInternalEvent` (not for destroy).
- Audit: `event-log-queue` job `CreateEventLogFromInternalEvent`, only when `objectMetadata.isAuditLogged` and the sink is enabled.
- Workflow DB triggers are a separate listener (`twenty-server/src/modules/workflow/workflow-trigger/automated-trigger/listeners/workflow-database-event-trigger.listener.ts`). Dispatch goes via WorkflowTriggerDispatchWorkspaceService; inference: `workflow-queue`.
- About 25 other listeners handle messaging, calendar, billing, usage, files and access groups (grep `@OnDatabaseBatchEvent`).

### Query hooks (69 files)

- `*.createOne/Many`, `*.updateOne/Many`: actor stamping.
- blocklist: validates create, update and delete; forbids restore, merge and many-deletes.
- calendarEventTarget / messageThreadTarget create: applies a "manually assigned" default.
- callRecording create: stamps the applicationId.
- dashboard create and destroy: syncs the page layout; merge is forbidden.
- note / task delete and restore (post): cascades noteTargets / taskTargets.
- timelineActivity create and update: stamps the activity type snapshot.
- workflowRun / workflowVersion CRUD: validation; most direct writes are forbidden.
- workspaceMember CRUD: permission checks; delete (post) transfers connected-account ownership.
- agentChatThread create and delete (post): assigns the thread to its creator.

## 6. Redis

- Cache key format: `[prefix:]<namespace>:<key>`, under `integration-tests:` in the test environment (`core-modules/cache-storage/utils/get-cache-storage-key.util.ts`).
- Namespaces (`core-modules/cache-storage/types/cache-storage-namespace.enum.ts`): module:applications, module:messaging, module:emailing, module:calendar, module:workflow, engine:workspace, engine:core-entity, engine:auth-session, engine:oauth-client-metadata-document, engine:lock, engine:health, engine:metrics, engine:record-export, engine:subscriptions, engine:usage-limit, engine:onboarding-invite-suggestions.
- Workspace cache: `engine:workspace:<keyName>:<wsId>:data|:hash` (`workspace-cache/services/workspace-cache.service.ts:1023`). Key names are in `workspace-cache/types/workspace-cache-key.type.ts` (flatObjectMetadataMaps, flatFieldMetadataMapsOrm, rolesPermissions, graphQLResolverNameMap, …). Plus `graphql:*`, `feature-flag:*` and `metadata:permissions:*` keys (`workspace-cache-storage/workspace-cache-storage.service.ts:11-31`).
- Event streams: `eventStream:<ws>:<id>` and `workspace:<ws>:activeStreams` (`subscriptions/event-stream.service.ts:311-322`), in namespace engine:subscriptions.
- BullMQ queues (`core-modules/message-queue/message-queue.constants.ts`): record-export, workspace-data-export, task-assigned, messaging, webhook, cron, email, campaign, campaign-send, campaign-engagement, calendar, connected-account-sync-webhook, contact-creation, billing, workspace, workspace-destroy, entity-events-to-db, event-log, workflow, delayed-jobs, delete-cascade, logic-function, lambda-management, application-lifecycle-hook, application-upgrade, trigger, ai, ai-stream, access-group. Each name ends in `-queue`.
- Pub/sub channels (`subscriptions/enums/subscription-channel.enum.ts`; `subscriptions/subscription.service.ts:21,31,109`):
  - `<CHANNEL>:<wsId>` for LOGIC_FUNCTION_LOGS_CHANNEL and WORKSPACE_EVENTS_CHANNEL
  - `EVENT_STREAM_CHANNEL:<ws>:<streamId>`
  - `AGENT_CHAT_CHANNEL:<ws>:<threadId>`

## 7. Reusable test assets

- `packages/twenty-server/test/integration`: 1075 `*.integration-spec.ts` files; 344 under `graphql/`, 26 under `rest/`.
  - The most useful folder is `graphql/suites/object-generated/` (29 specs plus `__snapshots__`), plus `graphql/suites/inputs-validation/filter-validation` (21) and `nested-relation-queries.integration-spec.ts`.
- Seeding: `nx database:reset` (default configuration `seed`) runs truncate-clickhouse, truncate-db, `database:init` (setup-db plus migrate), `cache:flush`, then `workspace:seed:dev` (`twenty-server/project.json:262-290`; `twenty-server/src/database/commands/data-seed-dev-workspace.command.ts`).
  - Integration run: `nx test:integration -c with-db-reset`. Jest: `twenty-server/jest-integration.config.ts`; globalSetup `test/integration/utils/setup-test.ts`; port 4000.
  - Seed workspace `SEED_APPLE_WORKSPACE_ID=20202020-1c25-4d02-bf25-6aeccf7ea419` (`workspace-manager/dev-seeder/core/constants/seeder-workspaces.constant.ts:21`).
  - Tokens come from `test/integration/constants/test-tokens.json`.
- Helpers in `test/integration/graphql/utils/`:
  - `find-many-operation-factory.util.ts`, `find-one-…`, `create-one-/create-many-/update-/delete-/destroy-…-operation-factory.util.ts`
  - `make-graphql-api-request.util.ts`: POST `/graphql`, Bearer `APPLE_JANE_ADMIN_ACCESS_TOKEN`
  - `-with-api-key`, `-with-member-role`, `-with-guest-role` variants
  - `test/integration/rest/utils/make-rest-api-request.util.ts`
- `generate:integration-test` (`test/integration/graphql/codegen/index.ts`) generates the object-generated suites. That makes it a natural corpus generator.

## Not determined

- Whether V8's `new Date("YYYY-MM-DD HH:MM:SS.ffffff+00")` parse path is exact for every Postgres TimeZone/DateStyle the server session uses. It affects both the output timestamps and the cursor text.
- findOne not-found behaviour, groupBy SQL and result shape, findDuplicates and mergeMany details: not traced.
- Whether `featureFlagService` in the direct-execution config can disable the path anywhere: I found no gate.
- Exact Postgres text of microsecond timestamps placed in cursors, and the session timezone setting.

## Hardest parts to reproduce exactly (reviewer's judgement)

1. Permissions: object and field read permissions, nullifying column CASE expressions, row-level predicates, record sharing (`api/common/common-record-visibility`, `columnNullifyConditions`, `rowAccessConditions`). The response differs per caller.
2. Cursor bytes: JSON key order, raw Postgres-text timestamps, base64url, nested-connection cursors built with the parent's order.
3. Null-equivalent semantics on both sides: `''`/`[]` substitution on read, and the `OR IS NULL` widening in filters.
4. Signed file URLs, which contain JWTs with expiry: normalize them in differential tests.
5. Unordered nested one-to-many results, the LATERAL per-parent limit, and dropped `LOWER()` ordering: easy to "fix" by accident and lose compatibility.
6. Direct-execution formatting rules: nested aliases collapse, NUMBER coercion, aggregate string-to-number conversion, `__typename` derivation.
