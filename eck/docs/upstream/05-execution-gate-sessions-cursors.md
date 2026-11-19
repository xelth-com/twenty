# Upstream facts 05 - the direct-execution gate, resolver-name map, table shape, cursors, session resolution, cache keys

Derived from upstream release twenty/v2.60.0 on 2026-11-18 by reading the source; no Enterprise-marked file was opened. These are facts about upstream code, not decisions of this fork. Re-derive after every upstream merge (see eck/docs/UPSTREAM_SYNC.md); a stale line here is worse than a missing one. Paths are relative to packages/twenty-server/src/engine/ unless they start with twenty-shared/.

Files outside `engine/` are written as `packages/twenty-server/src/...`.

## 1. Resolver-name map

- Built by `buildResolverNameMap` (`api/graphql/direct-execution/utils/build-resolver-name-map.util.ts:12-44`). The input is
  `Object.values(flatObjectMetadataMaps.byUniversalIdentifier)`, keeping the defined entries
  (`api/graphql/direct-execution/services/workspace-resolver-name-map-cache.service.ts:22-30`).
- The object cache loads `objectMetadata: true` with no filter
  (`metadata-modules/flat-object-metadata/services/workspace-flat-object-metadata-map-cache.service.ts:14`). This means the map
  contains every object, whether active or inactive, system or not. Nothing under `api/graphql/` reads `isActive`.
- For every object, all 15 methods are registered unconditionally. No feature flag, object flag or object kind excludes
  any of them (`build-resolver-name-map.util.ts:20-41`). The method lists are in
  `api/graphql/workspace-resolver-builder/factories/factories.ts:36-56`:
  - queries: `findMany`, `findOne`, `findDuplicates`, `groupBy`;
  - mutations: `createMany`, `createOne`, `updateOne`, `deleteOne`, `updateMany`, `deleteMany`, `destroyOne`,
    `destroyMany`, `restoreOne`, `restoreMany`, `mergeMany`.
- Names come from `getResolverName` (`utils/get-resolver-name.util.ts:8-54`):
  - findMany = `camelCase(plural)`; findOne = `camelCase(singular)`; findDuplicates = `camelCase(singular) + "Duplicates"`;
    groupBy = `camelCase(plural) + "GroupBy"`;
  - `create|update|delete|destroy|restore` + `pascalCase(singular)` for the One methods and `pascalCase(plural)` for
    the Many methods; mergeMany = `"merge" + pascalCase(plural)`.
  - `camelCase` is `lodash.camelcase` (`packages/twenty-server/src/utils/camel-case.ts:2-6`). `pascalCase` is
    `capitalize(lodash.camelcase(s))` (`twenty-shared/src/utils/strings/pascalCase.ts:4`). `capitalize` upper-cases the
    first character, and returns `''` for an empty string (`twenty-shared/src/utils/strings/capitalize.ts`).
- Collisions: entries are written as `map[resolverName] = ...` in iteration order, so the last write wins and no error is raised
  (`build-resolver-name-map.util.ts:35`).
- Each entry carries `objectMetadataUniversalIdentifier`, `method` and `operationType` (`'query' | 'mutation'`)
  (`build-resolver-name-map.util.ts:6-10`). The gate (section 2) uses only the set of names; it does not read
  `operationType` (`api/graphql/direct-execution/direct-execution.service.ts:184-193`).
- When a field is executed, the object is looked up again with `entry.objectMetadataUniversalIdentifier`
  (`api/graphql/direct-execution/utils/build-workspace-schema-builder-context.util.ts:15-24`).

## 2. The direct-execution gate

Hook: `api/graphql/direct-execution/hooks/use-direct-execution.hook.ts` (`onRequest`).

- No `req.workspace` on the request: a response "Authentication required" is sent (`UNAUTHENTICATED`). Outside production,
  development-tooling requests are let through instead (`use-direct-execution.hook.ts:39-59`,
  `api/graphql/direct-execution/utils/is-development-tooling-request.util.ts`).
- No `req.body.query`: the hook does nothing and the normal GraphQL Yoga path runs (`:61-63`).
- Parse: graphql-js `parse(query)`. A parse error makes the hook return without acting, and Yoga produces the error (`:68-73`).
- Choosing the operation (`api/graphql/direct-execution/utils/find-operation-definition.util.ts:8-30`): only
  `OPERATION_DEFINITION` nodes count. If `operationName` is truthy, the operation with that name is taken (undefined if none
  matches). An empty-string `operationName` counts as absent. With no name and more than one operation, a
  `GraphQLError` "Must provide operation name..." is thrown. Otherwise `operations[0]` is used.
- No operation found, or the operation is a subscription: the hook returns without acting (`use-direct-execution.hook.ts:82-92`,
  `api/graphql/direct-execution/utils/is-subscription-operation.util.ts`).
- Root-field extraction (`api/graphql/direct-execution/utils/graphql-extract-top-level-fields.util.ts:19-39`):
  - `FIELD` selections are taken as they are;
  - a `FRAGMENT_SPREAD` is replaced by the `FIELD` selections of the named fragment, one level only;
  - for an `INLINE_FRAGMENT`, its `FIELD` selections are taken, one level only;
  - directives are never evaluated: `@include` / `@skip` and operation directives are ignored.
- Classification (`api/graphql/direct-execution/utils/classify-top-level-fields.util.ts:19-27`), checked in this order for each field
  name:
  1. `__schema` or `__type` are introspection fields;
  2. a name in the resolver-name set is a workspace field;
  3. anything else is a core field. This includes `__typename` and every static field.

  Because workspace names are checked before core names, a root field whose name equals a generated resolver name is
  always treated as a workspace field.
- Mixed requests: core and workspace fields together cause a `UserInputError` "This query cannot be executed as a single
  request. Please split it into separate queries." (`use-direct-execution.hook.ts:106-116`). If there are core fields only,
  the hook returns without acting and Yoga executes the request (`:118-120`).
- Otherwise `execute` runs introspection fields (if any) against a schema built from the workspace SDL, and workspace
  fields (if any). The two run in parallel and the results are merged (`direct-execution.service.ts:195-212,342-398`).
- Workspace execution (`direct-execution.service.ts:232-340`):
  - `checkRootResolverLimitsOrThrow` (`:531-556`):
    - more root fields than `GRAPHQL_MAX_ROOT_RESOLVERS` (default 20,
      `core-modules/twenty-config/config-variables.ts:2097`) causes the `UserInputError` "Query too complex - Too many root
      resolvers requested";
    - a root field **name** that repeats causes the `UserInputError` `Duplicate root resolver: "<name>"`. The check uses the name,
      not the alias, so `{ a: people {..} b: people {..} }` is refused.
    - The count includes fields that came out of flattened fragments.
  - All root fields are executed with `Promise.all`, in parallel, mutations included (`:282-330`). No schema validation is done.
    The arguments are checked by the per-method `assert*Args` functions (`:165-181,425`).
  - Response key = `field.alias?.value ?? field.name.value` (`:285`). A field that fails sets `data[responseKey] = null` and
    adds a formatted error (`:325-328`).

## 3. Table shape

`buildWorkspaceTableShape` (`twenty-orm/table-shape/utils/build-workspace-table-shape.util.ts:25-128`):

- Fields come from `getFlatFieldsFromFlatObjectMetadata`
  (`metadata-modules/flat-object-metadata/utils/get-flat-fields-for-flat-object-metadata.util.ts:9-19`). It returns every field
  in `flatObjectMetadata.fieldIds` that is present in the field maps, **inactive fields included** (the field cache has no
  `isActive` filter: `metadata-modules/flat-field-metadata/services/workspace-flat-field-metadata-map-cache.service.ts:19-20`).
  It **excludes morph-relation heads**.
- Morph-relation head: `type === MORPH_RELATION && universalIdentifier === morphId`
  (`twenty-shared/src/utils/fieldMetadata/isMorphRelationHead.ts:21-22`). The migration code also creates no column for a head
  (`workspace-manager/workspace-migration/workspace-migration-runner/utils/generate-column-definitions.util.ts:189-191`).
- RELATION and MORPH_RELATION fields that are not heads (`build-workspace-table-shape.util.ts:43-78`):
  - the relation type is `field.settings.relationType`, and a field without one is skipped;
  - `MANY_TO_ONE` gives one column `${name}Id` (`metadata-modules/field-metadata/utils/compute-morph-or-relation-field-join-column-name.util.ts:8`);
    any other type gives no column;
  - targets come from `relationTargetObjectMetadataId` and `relationTargetFieldMetadataId` (defaults to `null`).
- Composite fields: one column per property of `compositeTypeDefinitions`, in property order. The column name is
  `computeCompositeColumnName` = `fieldName + pascalCase(property.name)`
  (`metadata-modules/field-metadata/utils/compute-column-name.util.ts:42-62`), and `compositeParentFieldName` = the field name
  (`build-workspace-table-shape.util.ts:80-108`).
- Every other field gives one column named after the field, whatever its type (`:110-115`).
- Columns are stored in a JS object keyed by column name (`:39`). `columnNames = Object.keys(...)` (`:124`). A repeated
  column name keeps its first position and the last field to write it wins. `hasDeletedAtColumn` is true when the `deletedAt`
  key exists (`:126`).
- Field order follows `objectMetadataEntity.fields` (`metadata-modules/flat-object-metadata/utils/from-object-metadata-entity-to-flat-object-metadata.util.ts:78`).
  No ORDER BY fixes it.
- Table name: `nameSingular`, with a `_` prefix when the object's `applicationUniversalIdentifier` is not the standard
  application's (`utils/compute-object-target-table.util.ts:12-16`, `utils/compute-table-name.util.ts:3-5`). The standard
  application universal identifier is `20202020-64aa-4b6f-b003-9c74b97cee20`
  (`twenty-shared/src/application/constants/TwentyStandardApplicationUniversalIdentifier.ts:2`).
- Object-name validation (`metadata-modules/flat-object-metadata/validators/utils/validate-flat-object-metadata-name.util.ts:14-15,44-54`):
  both names must match `^[a-z][a-zA-Z0-9]*$` and satisfy `camelCase(name) === name`. Names that are not camel case can
  therefore exist only in data created before this rule. For names made only of `[a-zA-Z0-9]`, lodash `camelCase` changes
  nothing except letter case.

## 4. Cursors

Source: `api/graphql/graphql-query-runner/utils/cursors.util.ts`.

Encode (`encodeCursor`, `:36-91`):

1. Leaves = `resolveOrderByLeaves({ orderBy: order, ... }).filter(checkIfLeafCanCarryCursorValue)`.
   - `checkIfLeafCanCarryCursorValue` removes composite and relation leaves whose property type is RAW_JSON
     (`api/utils/resolve-order-by-leaves.utils.ts:46-55`).
   - A leaf whose path repeats is dropped, keeping the first occurrence (`api/utils/resolve-order-by-leaves.utils.ts:215-225`).
2. For each leaf, the value is read from `orderByValuesFromScan`, or, when that is absent (nested connections), from
   `objectRecord`. Reading follows the path and stops at `null`; a non-object along the way gives `undefined` (`:61-70`).
3. A leaf of kind `relation` whose value is `undefined` is skipped entirely (`:72-74`).
4. Inserting a value (`:76-82`): for each intermediate key, `container[key] = isPlainObject(container[key]) ? container[key] : {}`.
   A value that is not an object is replaced by `{}` and the key keeps its position. The final key is assigned unconditionally,
   overwriting any value, objects included. An existing key keeps its original position.
5. `cursorData = { ...orderByValues, id: objectRecord.id }` (`:85-88`). `id` comes last unless a leaf already created an
   `id` key; in that case it keeps that position and takes `objectRecord.id`.
6. `Buffer.from(JSON.stringify(cursorData)).toString('base64url')` (`:93-95`): URL-safe alphabet, no padding.
   `JSON.stringify` drops keys whose value is `undefined`. An intermediate object whose children are all undefined
   serialises as `{}`.

Which order is passed in:

- Page-info cursors are built from `orderByWithIdCondition`, which is the caller's `orderBy` followed by
  `DEFAULT_ID_ORDER_BY_TIEBREAKER` (`{ id: AscNullsLast }`, `api/common/constants/default-id-order-by-tiebreaker.constant.ts:3-5`).
  Repeated paths are removed and the first occurrence is kept
  (`api/common/common-query-runners/common-find-many-query-runner.service.ts:97-107,220-228`, `api/common/utils/get-page-info.util.ts`).
- Edge cursors are built from `processedArgs.orderBy`
  (`api/graphql/workspace-resolver-builder/factories/find-many-resolver.factory.ts:61-71`,
  `api/graphql/graphql-query-runner/helpers/object-records-to-graphql-connection.helper.ts:93-100`).
- findDuplicates uses `[{ id: AscNullsFirst }]` (`api/graphql/workspace-resolver-builder/factories/find-duplicates-resolver.factory.ts:59`).

Decode (`decodeCursor`, `:24-34`):

- `JSON.parse(Buffer.from(cursor, 'base64').toString())`. Any thrown error is turned into `CommonQueryRunnerException`
  `INVALID_CURSOR`.
- The top-level JSON value can be of any type. `toString()` decodes as UTF-8 and is lossy on invalid bytes.

Use (`getCursor`, `:97-110`; `common-find-many-query-runner.service.ts:109-131,216-218`):

- `args.after` is used if truthy, else `args.before` if truthy, else there is no cursor. An empty-string cursor is treated as absent.
- The direction is `isForwardPagination = !isDefined(args.before)`. With both `after` and `before`, the cursor value comes
  from `after` and the direction is backward.
- The cursor filter is applied only when the decoded value is truthy (`if (cursor)`, `:113`). A cursor that decodes to
  `null`, `0`, `false` or `""` applies no keyset filter.
- `hasAfterCursor` / `hasBeforeCursor` are `Boolean(args.after)` / `Boolean(args.before)` (`:217-218`).

## 5. Session resolution

When the cookie is read:

- `resolveAuthContextFromRequest` (`core-modules/auth/token/services/access-token.service.ts:206-232`) tries the Bearer token first.
  If one is present, the cookie is never read. A Bearer token starting with `sess_` is rejected with "Session tokens are only
  accepted from the session cookie".
- The cookie is read only if the request has the header `x-twenty-session-cookie` (any value) or has
  `Sec-Fetch-Mode: navigate`. Otherwise it is ignored (`core-modules/user-session/utils/resolve-session-cookie-access.util.ts:9-21`,
  `twenty-shared/src/constants/SessionCookieOptInHeaderName.ts:2`,
  `core-modules/user-session/services/user-session-cookie.service.ts:28-52`).
- Names: `__Host-twenty-session` is always tried first. `twenty-session` is accepted only when the deployment is not secure,
  meaning `SERVER_URL` is not https and `AUTH_COOKIE_SAME_SITE` is not `none`
  (`core-modules/user-session/utils/is-secure-cookie-deployment.util.ts:16-22`, `user-session-cookie.service.ts:47-59`,
  `core-modules/user-session/constants/`).
- Parsing: the header is split on `;`, the name is trimmed, and the first non-empty value is taken. No URL-decoding is done
  (`core-modules/user-session/utils/read-cookie-value.util.ts:3-29`). The value must start with `sess_`
  (`core-modules/user-session/utils/extract-user-session-token-from-request.util.ts:26-36`). A token is `sess_` followed by
  32 random bytes in base64url (`core-modules/user-session/utils/generate-user-session-token.util.ts:5-7`).

Lookup (`core-modules/user-session/services/user-session.service.ts:353-398`):

- Hash: `sha256(token)` as lowercase hex, computed over the full token including `sess_`
  (`core-modules/user-session/utils/hash-user-session-token.util.ts:3-5`).
- Redis key: `[<REDIS_CACHE_PREFIX>:]engine:auth-session:<hash>` (`core-modules/cache-storage/utils/get-cache-storage-key.util.ts:16-17`,
  `core-modules/cache-storage/cache-storage.module.ts:28-32`). `REDIS_CACHE_PREFIX` defaults to `''`
  (`core-modules/twenty-config/config-variables.ts:1649`).
- The value is `JSON.stringify(CachedUserSession)` (`core-modules/cache-storage/cache-storage.module-factory.ts:57`). Its fields are
  `sessionId, userId, workspaceId, userWorkspaceId, authProvider, isImpersonating, impersonatorUserWorkspaceId,
  impersonatedUserWorkspaceId, expiresAt, lastActiveAt, authenticatedAt` (ISO strings for the dates)
  (`core-modules/user-session/types/cached-user-session.type.ts:3-15`). TTL is 60 s (`user-session.service.ts:42`).
- On a cache miss, the row is read from `core."userSession"` by `tokenHash` (`core-modules/user-session/user-session.entity.ts:19`,
  `user-session.service.ts:375`). Columns used: `id, tokenHash, userId, workspaceId, userWorkspaceId, authProvider,
  isImpersonating, impersonatorUserWorkspaceId, impersonatedUserWorkspaceId, expiresAt, lastActiveAt, createdAt` (used as
  `authenticatedAt`), `revokedAt, revokedReason` (`user-session.service.ts:718-732`).

Rejection conditions for a session that exists:

1. Cached copy: `expiresAt <= now`, or `lastActiveAt + SESSION_IDLE_TIMEOUT <= now`; the cache key is then deleted
   (`user-session.service.ts:363-368,643-651`). The default idle timeout is `30d`, and the default absolute lifetime is `180d`
   (`core-modules/twenty-config/config-variables.ts:410,420`). Impersonation sessions last `1d` (`user-session.service.ts:45`).
   The cached path does not check `revokedAt`, because revocation deletes the cache key (`:620`).
2. Database row: missing, `revokedAt` set, expired, or idle (`:375-379,636-641`). If `revokedReason = SUPERSEDED`, the error code
   is `SESSION_SUPERSEDED`; in every other case it is `UNAUTHENTICATED` (`:47-61`).
3. Touch failure: see "lastActiveAt touch" below. If the update affects 0 rows, the session is rejected (`:695-704`). After any cache
   write, upstream re-reads `revokedAt` and rejects if it is set (`:413-427`).
4. `workspaceId` set but `userWorkspaceId` null (`:746-748`). A session with `workspaceId` null becomes a WORKSPACE_AGNOSTIC
   payload (`:737-744`). A request with such a payload has no `req.workspace`, so `/graphql` direct execution answers
   "Authentication required" (section 2).
5. JWT strategy (`core-modules/auth/strategies/jwt.auth.strategy.ts:108-214`):
   - the workspace is not found in the core entity cache;
   - for an impersonating session, impersonation validation fails (both ids present, impersonated = `userWorkspaceId`,
     not self, both rows exist, authorization check passes; `:249-317`);
   - the user is not found;
   - `userWorkspace` is not found, or belongs to another workspace (`:216-247`);
   - unless the workspace's `activationStatus` is `PENDING_CREATION` or `ONGOING_CREATION`, no workspace member exists for
     the user in `flatWorkspaceMemberMaps`. For this token type, the member's `deletedAt` is not checked.
6. Server-admin identity assertion: applies when `SERVER_ADMIN_WORKSPACE_ID` and any `SERVER_ADMIN_IDENTITY_ASSERTION_*`
   setting are configured and the request's workspace is the server-admin workspace
   (`core-modules/auth/identity-assertion/services/server-admin-identity-assertion.service.ts:41-80`, called from
   `access-token.service.ts:197-201`).
7. Suspended workspace: `activationStatus` is `SUSPENDED` or `INACTIVE` and `deletedAt` is not set
   (`middlewares/graphql-refuse-suspended-workspace.middleware.ts:17-35`, `core-modules/workspace/utils/is-workspace-suspended.util.ts:6-21`).
   Applied on `/graphql` after token hydration (`packages/twenty-server/src/app.module.ts:108-115`).
8. CSRF origin check (`middlewares/cookie-session-csrf.middleware.ts:23-68`, mounted on all routes with exclusions,
   `packages/twenty-server/src/app.module.ts:100-106`). It applies to methods other than GET, HEAD and OPTIONS, when no Bearer token
   is present and a session cookie was extracted (under the cookie-reading rules above). `Origin` must be non-empty and either equal
   the request's base URL, compared as URL origins and lowercased, or be in the allowed credentialed origins
   (`core-modules/user-session/utils/is-request-origin-allowed.util.ts:16-43`). Otherwise the response is 403 with
   `error: 'CSRF_ORIGIN_MISMATCH'`.

When validation fails with one of the dead-session codes, the cookie is cleared, but only for a request authenticated by cookie
(`middlewares/middleware.service.ts`, `clearDeadSessionCookie`).

lastActiveAt touch (`user-session.service.ts:657-716`):

- A touch is due when `now - lastActiveAt >= min(5 min, floor(idleTimeout / 2))`.
- It runs `UPDATE "userSession" SET lastActiveAt = now WHERE id = :sessionId AND revokedAt IS NULL`.
- A database error during the touch is logged and ignored.
- If 0 rows are affected, the cache key is deleted and the session is rejected.
- On success, the cached copy is rewritten with the new `lastActiveAt` and a 60 s TTL.
- The touch runs on both the cached path and the database path.

## 6. Workspace cache keys

Source: `workspace-cache/services/workspace-cache.service.ts`, namespace `engine:workspace` (`:130`).

- Key base: `<keyName>:<workspaceId>` (`:1023-1028`). Full Redis keys:
  `[<REDIS_CACHE_PREFIX>:]engine:workspace:<keyName>:<workspaceId>:hash` and `...:data`
  (`:451-452,632`; `core-modules/cache-storage/utils/get-cache-storage-key.util.ts:16-17`).
- The value is JSON-encoded through Keyv (`core-modules/cache-storage/cache-storage.module-factory.ts:57`). The hash is
  therefore stored as a quoted string. It is a `crypto.randomUUID()` when written by invalidation (`:487-493`), or the
  expected hash / a new UUID when written by recompute (`:724`).
- TTL: `CACHE_STORAGE_TTL` seconds (default `3600 * 24 * 7`, `core-modules/twenty-config/config-variables.ts:1624`)
  (`:499-501,757`). The hash key can therefore be missing.
- Local staleness check: an entry in memory is trusted for `LOCAL_TTL_MS = 100` ms after its last hash check (`:63,553`).
  After that, the hash is read from Redis. The entry is valid only when the Redis hash is defined and equals the local hash.
  A missing Redis hash is treated as a change (`:583-605`).
- Invalidation writes a new random hash and deletes `:data` (`:483-505`).
- Derived caches (for example `graphQLResolverNameMap`, derived from `flatObjectMetadataMaps`) have no hash key of their own.
  They are recomputed from their source key (`api/graphql/direct-execution/services/workspace-resolver-name-map-cache.service.ts:15-21`,
  `workspace-cache/interfaces/workspace-derived-cache-provider.service.ts`).

## Not determined

- Node's `Buffer.from(s, 'base64')` accepts both the standard and the URL-safe alphabet, with or without padding. It ignores
  whitespace, skips characters outside the alphabet instead of failing, and stops at the first `=`. This is inferred from Node
  runtime behaviour, not from this repository, and has not been tested against the Node version upstream ships.
- `JSON.stringify` escaping: no escaping of non-ASCII, `/` or U+2028; short escapes for `"`, `\`, `\b \f \n \r \t`; other
  control characters as `\u00xx` in lower-case hex. This is ECMAScript behaviour and is not visible in this repository.
- Whether graphql-js `parse` and the Rust `graphql_parser` crate accept exactly the same documents. Not examined.
- Whether `coreEntityCacheService.get('workspaceEntity' | 'user')` returns soft-deleted rows. Not examined.
- What `computeCursorArgFilter` does with a decoded cursor that is truthy but not an object (for example an array or a number).
  Not examined.
