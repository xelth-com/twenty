# Upstream facts 01 - network surface, frontend serving, authentication, permissions, caches

Derived from upstream release twenty/v2.60.0 on 2026-11-18. These are facts about upstream code, not decisions of this fork. Re-derive after every upstream merge (see eck/docs/UPSTREAM_SYNC.md); a stale line here is worse than a missing one.

Report on twenty-server at `158e2f0095` (HEAD of branch `eck`, which should be `twenty/v2.60.0`). Paths are relative to `packages/twenty-server/src` unless they start with `twenty-front/` or `twenty-shared/`. Items marked (inference) are not confirmed in code.

## 1. Network entry points

**GraphQL.** There are three Yoga endpoints, and none of them uses a WebSocket.

| path | schema | where |
|---|---|---|
| POST `/graphql` | Workspace record data (dynamic per-workspace resolvers) plus a few static "core" resolvers: search, client-config, timeline, workflow, dpa | `engine/api/graphql/graphql-config/graphql-config.service.ts:55,88-90` (`resolverSchemaScope:'core'`) |
| POST `/metadata` | Static metadata schema: auth, user, workspace, object/field metadata, and the subscription `onEventSubscription` | `engine/api/graphql/metadata.module-factory.ts:42-75`; `@MetadataResolver` on `core-modules/auth/auth.resolver.ts:153` |
| POST `/admin-panel` | Server-admin schema (`@AdminResolver`) | `engine/api/graphql/admin-panel.module-factory.ts:54`; `core-modules/admin-panel/admin-panel.resolver.ts:140` |

- `/graphql` splits requests with the `useDirectExecution` plugin (`engine/api/graphql/direct-execution/hooks/use-direct-execution.hook.ts:35`). Workspace record fields skip the Yoga schema: the plugin matches them against the cached `graphQLResolverNameMap` and runs the resolver factories directly (`:80-135`).
- A request that mixes core fields and workspace fields is refused (`:107-119`). Subscriptions fall through to Yoga (`:75`).
- Without `req.workspace`, `/graphql` answers "Authentication required" (`:40-58`).
- Multipart upload middleware is mounted on `/graphql` and `/metadata` in `main.ts:89-107`.

**Real-time.** Server-sent events (graphql-sse) over `/metadata`.
- `twenty-front/src/modules/sse-db-event/components/SSEClientEffect.tsx:12,61-62` uses `createClient` from `graphql-sse` with url `${REACT_APP_SERVER_BASE_URL}/metadata`.
- The server resolver is `engine/subscriptions/event-stream.resolver.ts:90` (`@Subscription`, class decorated `@MetadataResolver` at `:36`).
- A repo-wide grep for `graphql-ws`, `useServer` and `WebSocket` in the server `src` finds nothing.
- Fan-out is Redis pub/sub: `engine/subscriptions/subscription.service.ts:43,61,120` uses `redisClient.getPubSubClient()`. Stream state is stored in cache namespace `engine:subscriptions` (`engine/subscriptions/event-stream.service.ts:34`).
- (inference) The client defaults to one POST per subscription with `Accept: text/event-stream`, and Yoga serves it. I did not check the graphql-sse mode.

**REST and MCP.**

| path | method | file | purpose |
|---|---|---|---|
| `/rest/*path` (+`/batch/*`, `/*/duplicates`, `/*/groupBy`, `/*/restore`, `/*/merge`) | GET/POST/PUT/PATCH/DELETE | `engine/api/rest/core/controllers/rest-api-core.controller.ts:27-173` | Record CRUD over REST |
| `/mcp` | POST | `engine/api/mcp/controllers/mcp-core.controller.ts:44,67` | MCP JSON-RPC. Replies as SSE if `Accept: text/event-stream` (`:126-129`) |
| `/rest/metadata/{objects,fields,views,viewFields,viewFilters,viewFilterGroups,viewGroups,viewSorts,pageLayouts,pageLayoutTabs,pageLayoutWidgets,apiKeys,webhooks}` | CRUD | `engine/metadata-modules/*/controllers/*.controller.ts` | Metadata REST |
| `/rest/apiKeys`, `/rest/webhooks` | CRUD | `core-modules/api-key/controllers/api-key.controller.ts:36`, `engine/metadata-modules/webhook/controllers/webhook.controller.ts:36` | Aliases of the metadata ones |
| `/rest/ai/generate-text` | POST | `engine/metadata-modules/ai/ai-generate-text/controllers/ai-generate-text.controller.ts:42,76` | AI text generation |
| `/rest/{front-components,ai-front-components,front-component-shared-dependencies,sdk-client,dashboards}/...` | GET/POST | controllers of the same names | App/SDK assets, dashboard duplicate |
| `/rest/open-api/{core,metadata}`, `/open-api/{core,metadata}` | GET | `core-modules/open-api/open-api.controller.ts:23,34` | OpenAPI documents |

- The REST core controller is built on the shared query layer. `engine/api/rest/core/handlers/rest-api-find-many.handler.ts:10,24` injects `CommonFindManyQueryRunnerService` from `engine/api/common/common-query-runners/`.
- The GraphQL resolver factories (`find-many-resolver.factory.ts:10`), MCP via `core-modules/record-crud/services/find-records.service.ts:10,31`, and record export (`core-modules/record-export/services/record-export-query.service.ts`) use the same `Common*QueryRunnerService`. So REST, GraphQL, MCP and export share one query layer.

**Auth, OAuth and discovery.**

| path | method | file | purpose |
|---|---|---|---|
| `/auth/google`, `/auth/google/redirect`, `/auth/microsoft`, `/auth/microsoft/redirect` | GET | `core-modules/auth/controllers/google-auth.controller.ts:23`, `microsoft-auth.controller.ts:22` | Social login |
| `/auth/google-apis[/get-access-token]`, `/auth/microsoft-apis[/get-access-token]` | GET | `google-apis-auth.controller.ts:36`, `microsoft-apis-auth.controller.ts:36` | Mailbox/calendar connect |
| `/auth/saml/metadata/:id`, `/auth/saml/login/:id`, `/auth/oidc/login/:id`, `/auth/oidc/callback` (GET); `/auth/saml/callback/:id` (POST) | | `core-modules/auth/controllers/sso-auth.controller.ts:53-124` | SSO |
| `/auth/oauth-propagator/callback` | GET | `core-modules/auth/controllers/oauth-propagator.controller.ts:25` | OAuth propagation |
| `/auth/apps/{client-metadata.json,authorize,callback}`, `/auth/apps/custom/callback` (GET/POST) | | `core-modules/application/connection-provider/connection-provider-{oauth,custom}.controller.ts` | App connections |
| `/apps/connections/{list,get}` | POST | `.../connections/application-connections.controller.ts:32` | App connections |
| `/oauth/{register,token,revoke,introspect}`, `/oauth/register/:clientId` | POST/GET | `core-modules/application/application-oauth/controllers/oauth-{registration,token}.controller.ts` | OAuth authorization server |
| `/.well-known/{oauth-authorization-server,oauth-protected-resource[/mcp],mcp/server-card.json,api-catalog}` | GET | `application-oauth/controllers/oauth-discovery.controller.ts:16`, `core-modules/well-known/controllers/well-known.controller.ts:17` | Discovery |
| `/application-registration-claim/github/callback` | GET | `.../application-registration-claim.controller.ts:23` | App registration claim |
| `/client-config` | GET | `core-modules/client-config/client-config.controller.ts:10` | Public client config |

**Files, webhooks, health, other.**

| path | method | file | purpose |
|---|---|---|---|
| `/files/application-registrations/:id/*`, `/public-assets/:ws/:app/*`, `/file/record-export/:id`, `/file/:fileFolder/:id` | GET | `core-modules/file/controllers/file.controller.ts:59,121,195,241` | File download (uses FILE tokens) |
| `/file-upload/:id` | PUT | `core-modules/file/file-upload/controllers/file-upload.controller.ts:27` | Upload (FILE_UPLOAD token) |
| `/webhooks/stripe` | POST | `core-modules/billing-webhook/billing-webhook.controller.ts:54` | Billing |
| `/webhooks/google/{messaging,calendar}`, `/webhooks/microsoft/{messaging,calendar}` | POST | `src/modules/connected-account-sync-webhooks/connected-account-sync-webhooks.controller.ts:41-83` | Mail/calendar push |
| `/webhooks/messaging/{ses/inbound,ses/outbound,resend}` | POST | `src/modules/messaging-webhooks/messaging-webhooks.controller.ts:33-65` | Email events |
| `/webhooks/cloudflare`, `/cloudflare/custom-hostname-webhooks` | POST | `core-modules/cloudflare/controllers/dns-cloudflare.controller.ts:24` | DNS |
| `/webhooks/workflows/:ws/:wf` | GET/POST | `core-modules/workflow/controllers/workflow-trigger.controller.ts:36,50,64` | Workflow webhook trigger |
| `/webhooks/server/:id/:fn` (+ `/:fn`) | GET/POST | `core-modules/server-route-trigger/server-route-trigger.controller.ts:25` (`SERVER_ROUTE_PATH`) | Logic-function routes |
| `/s/*path` | GET/POST/PUT/PATCH/DELETE | `engine/metadata-modules/route-trigger/route-trigger.controller.ts:25-68` | Workspace route trigger (scoped by domain) |
| `/app/billing/{credits,charge}` | GET/POST | `core-modules/billing/app-billing/app-billing.controller.ts:49` | App billing (Enterprise) |
| `/emailing/{c,o}/:token`, `/emailing/unsubscribe` (+`preferences`, `all`) | GET/POST | `src/modules/emailing/controllers/*.ts` | Campaign tracking and unsubscribe |
| `/healthz` | GET | `core-modules/health/controllers/health.controller.ts:8,12` | Health |

- Complete prefix list: `twenty-shared/src/types/ApiPath.ts:3-26`. The header comment says nginx ingress routes these prefixes to the server and everything else to the front.
- I did not read `core-modules/open-api/open-api.controller.ts` or the file controller bodies beyond the decorators.

## 2. Frontend serving and config

- **Node serves the front itself.** `engine/core-modules/frontend/frontend.module.ts:17-19,28-60` registers `express.static` on `join(__dirname,'../../../front')`, then `FrontendService.serveDocument`.
- That directory is `packages/twenty-server/dist/front`, copied from `twenty-front/build` (`twenty-docker/twenty/Dockerfile:191,289`; Vite `outDir:'build'` at `twenty-front/vite.config.ts:225`).
- The front is enabled only if `index.html` exists in that directory, or `FRONTEND_INDEX_URL` is set (`frontend.service.ts:40-58`).
- **HTML routing.** Non-GET/HEAD requests, ApiPath prefixes, and requests whose `Sec-Fetch-Dest` is not `document`/`iframe`/`frame` do not get HTML (`frontend/utils/is-frontend-document-request.util.ts:7-27`).
- **Server URL discovery.** `twenty-front/src/config/index.ts:1-2` reads `window._env_?.REACT_APP_SERVER_BASE_URL || window.location.origin`.
  - The server rewrites the template. `render-frontend-html.util.ts:17-31` replaces the `<!-- BEGIN: Twenty Config -->…<!-- END -->` block with `window._env_ = {};`, so the URL always falls back to the page origin.
  - It then injects `<script id="twenty-client-config" type="application/json">` holding the whole `ClientConfig`, and a second one for iframe media permissions.
  - The front reads it in `twenty-front/src/modules/client-config/utils/getInitialClientConfig.ts:9`. The id constant is `twenty-shared/src/constants/ClientConfigBootstrapElementId.ts:1`.
  - `GET /client-config` serves the same payload.
  - The injection happens in `FrontendService.serveDocument` (`frontend.service.ts:151-228`).
  - `twenty-front/scripts/inject-runtime-env.sh` also exists, but I did not read it.
- **No path prefix support (high confidence).**
  - `twenty-front/vite.config.ts` has no `base` option.
  - `twenty-front/index.html:9,12,13` uses root-absolute `/images/...` and `/manifest.json`.
  - Routers are plain `createBrowserRouter` with no basename (`modules/app/hooks/useCreateRootAppRouter.tsx:32`, `useCreateWorkspaceAppRouter.tsx:108`).
  - The front also assumes `/graphql`, `/metadata` and `/rest` at the origin root.
- **Workspace from origin.** `WorkspaceDomainsService.resolveWorkspaceAndPublicDomain(origin)` (`core-modules/domain/workspace-domains/services/workspace-domains.service.ts:112-205`).
  - Origin is `${protocol}://${host}`, honouring trust proxy (`src/utils/get-request-base-url.util.ts`).
  - The hostname is split by `DomainServerConfigService.getSubdomainAndCustomDomainFromUrl` using `FRONTEND_URL` (falling back to `SERVER_URL`), `DEFAULT_SUBDOMAIN` and the public base domain (`core-modules/domain/domain-server-config/services/domain-server-config.service.ts:12-65`).
  - If `IS_MULTIWORKSPACE_ENABLED` is false, `getDefaultWorkspace()` (`workspace-domains.service.ts:76-104`) returns the `SEED_APPLE_WORKSPACE_ID` workspace, or the newest by `createdAt`.
  - If it is true, lookup is by `core.workspace.customDomain` or `core.workspace.subdomain` (`:173-183`), with a `publicDomain` table fallback.
  - Callers: `frontend.service.ts:177`, `auth.resolver.ts:254,358,972`, `workspace.resolver.ts:558`, and the route-trigger service.
- **Direct API requests resolve the workspace from the token, not the host.** Only the HTML document, login-time resolvers and route triggers use the origin.

## 3. Authentication

**Token types** (`core-modules/auth/types/jwt-token-type.enum.ts`): ACCESS, REFRESH, WORKSPACE_AGNOSTIC, LOGIN, FILE, FILE_UPLOAD, API_KEY, REMOTE_SERVER, KEY_ENCRYPTION_KEY, APPLICATION_ACCESS, APPLICATION_REFRESH, APP_OAUTH_STATE, APPLICATION_REGISTRATION_GITHUB_CLAIM_STATE, APPROVED_ACCESS_DOMAIN, PLAYGROUND. A TRANSIENT token also exists (`auth/token/services/transient-token.service.ts`).

**Opaque session token (new in this version).** It looks like `sess_<base64url 32 random bytes>` (`user-session/utils/generate-user-session-token.util.ts`).
- The cookie is `twenty-session`, or `__Host-twenty-session` on secure deployments (`user-session/constants/*`).
- The DB row is `core.userSession`, keyed by `tokenHash = sha256(token)` hex (`user-session/utils/hash-user-session-token.util.ts`).
- `resolveSession` (`user-session/services/user-session.service.ts:353-398`) checks Redis namespace `engine:auth-session` (key = tokenHash, TTL 60 s, `:42`), then falls back to the `userSession` table.
- Lifetimes: `SESSION_ABSOLUTE_LIFETIME=180d`, `SESSION_IDLE_TIMEOUT=30d` (`twenty-config/config-variables.ts:410,420`), impersonation 1d (`user-session.service.ts:45`).

**The web front authenticates by cookie, not Bearer.**
- `twenty-front/src/modules/apollo/services/ApolloFactory.ts:90-110` sets `credentials:'include'` and header `x-twenty-session-cookie: 1` (`twenty-shared/src/constants/SessionCookieOptInHeaderName.ts`).
- A repo-wide grep for `Bearer` in the front finds only the API playground and the MCP setup text.
- Session tokens are refused as Bearer (`auth/token/services/access-token.service.ts:208-217`).
- A CSRF Origin check applies to cookie-authenticated unsafe methods (`engine/middlewares/cookie-session-csrf.middleware.ts`, mounted for all routes in `app.module.ts:103-112`).

**JWT algorithm and secret.**
- `JwtWrapperService.signAsyncOrThrow` (`core-modules/jwt/services/jwt-wrapper.service.ts:50-72`) signs every new token as ES256 with a `kid` header. The key is the current row of `core."signingKey"` (`jwt/entities/signing-key.entity.ts:12`). Its `privateKey` is stored as `enc:v2:` encrypted with `ENCRYPTION_KEY`, not `APP_SECRET`.
- Verification (`jwt-wrapper.service.ts:98-130`) goes by the `kid` header. The public PEM is read from `core.signingKey.publicKey` where `revokedAt IS NULL`, through core-entity-cache key `signingKeyPublicKey` (`jwt/services/signing-key-entity-cache-provider.service.ts`).
- Without a `kid`, it falls back to legacy HS256. The key is `sha256_hex(APP_SECRET + (workspaceId || userId) + type)` (`jwt-wrapper.service.ts:187-198`; the body comes from `extractAppSecretBody`, `:219-231`). Old API_KEY tokens also try the `ACCESS` type (`:151-175`).
- Constants: `jwt/constants/jwt-algorithm.constant.ts`. A Rust gateway can verify ES256 with only the public keys from Postgres.

**Access-token claims** (`auth/types/access-token-jwt-payload.type.ts`): `sub`, `type:'ACCESS'`, `userId`, `workspaceId`, `workspaceMemberId?`, `userWorkspaceId`, `authProvider`, `isImpersonating?`, `impersonatorUserWorkspaceId?`, `impersonatedUserWorkspaceId?`.
- API_KEY: `sub`, `workspaceId`, `workspaceMemberId?`, `jti` (the apiKey id).
- APPLICATION_ACCESS: `workspaceId`, `applicationId`, `userWorkspaceId?`, `userId?`, `agentId?`.
- REFRESH: `userId`, `workspaceId?`, `jti`, `targetedTokenType`, impersonation fields.
- LOGIN: `workspaceId`, `authProvider`, `jti`.
- WORKSPACE_AGNOSTIC: `userId`, `authProvider`.
- FILE: `workspaceId`, `fileId`.

**Lifetimes** (`twenty-config/config-variables.ts`): ACCESS 30m `:373`; WORKSPACE_AGNOSTIC 30m `:382`; REFRESH 60d `:390` (reuse grace 1m `:400`); LOGIN 15m `:458`; FILE 1d `:467`; APPLICATION_ACCESS 30m `:492`; APPLICATION_REFRESH 60d `:501`; PLAYGROUND 2h `:511`; SHORT_TERM 5m `:483`; PASSWORD_RESET 5m `:158`; EMAIL_VERIFICATION 1h `:149`; `CACHE_STORAGE_TTL` = 7d `:1624`.

**Per-request hydration.**
- `/graphql`, `/metadata` and `/admin-panel` run `GraphQLHydrateRequestFromTokenMiddleware` → `MiddlewareService.hydrateGraphqlRequest` (`engine/middlewares/middleware.service.ts:155-186`). `/rest/*` runs `RestCoreMiddleware` → `hydrateRestRequest` (`:118-135`). Both are registered in `app.module.ts:98-141`.
- All paths then go through `AccessTokenService.validateTokenByRequest` (`access-token.service.ts:191-258`) and `JwtAuthStrategy.validate`. The strategy is in `core-modules/auth/strategies/jwt.auth.strategy.ts:68-214`; I did not confirm that `validateToken` calls its `validate` method (`:187`).
- **Lookups.** All of these are cache-first (no per-request SQL):
  - `workspaceEntity`, `user` and `userWorkspaceEntity` come from core-entity-cache (`:114,224,230`).
  - `flatWorkspaceMemberMaps` and `apiKeyMap` come from workspace-cache (`:84-90,187-192`).
  - Roles and permissions are resolved later, in `WorkspaceOrmManager.loadWorkspaceContext`.
- **Exception.** Impersonation does 2 `userWorkspace` SQL reads with relations ("not cached", `:277-288`).
- `WorkspaceAuthContextMiddleware` (`core-modules/auth/middlewares/workspace-auth-context.middleware.ts`) builds the `WorkspaceAuthContext`; I did not read it.
- Agent tokens are refused on GraphQL (`middleware.service.ts:171-177`).

**Login sequence as the front performs it** (mutations on `/metadata`, from `twenty-front/src/modules/auth/graphql/mutations/` and `auth/hooks/useAuth.ts:340-373`):
1. `signIn(email, password, captchaToken)` (`auth.resolver.ts:285-328`) returns a workspace-agnostic token, a refresh token, and `availableWorkspaces` with per-workspace `loginToken`s. It also calls `issueSessionForTokenPair`, which sets the session cookie.
2. The front calls `loadCurrentUser`, then navigates to the target workspace's origin.
3. `getAuthTokensFromLoginToken(loginToken, origin)` (`auth.resolver.ts:854-`) returns ACCESS and REFRESH tokens and swaps the cookie to a workspace-scoped session.
- Other paths: `getLoginTokenFromCredentials`, 2FA (`getAuthTokenFromOTP`), `signUp`, `verifyEmailAndGetLoginToken`, `getAuthTokensFromSSOExchangeToken`.
- `renewToken` and `signOut` also exist.

**Impersonation.**
- Mutations `impersonate` and `stopImpersonation` (`core-modules/impersonation/impersonation.resolver.ts:58,94`) mint an ACCESS token with `isImpersonating`. The strategy validates it (`jwt.auth.strategy.ts:249-310`).
- The session lifetime is 1d, and the impersonator's cookie is parked in a separate cookie (`user-session.service.ts:159-167`).

**SSO is Enterprise.** Files marked `/* @license Enterprise */` include `auth/controllers/sso-auth.controller.ts`, `auth/guards/{oidc,saml}-auth.guard.ts`, `auth/strategies/{oidc,saml}.auth.strategy.ts`, and `core-modules/sso/*`. Google/Microsoft social login is not marked. Also Enterprise: app billing, and 208 of ~310 files under `engine/permissions` (see section 4).

## 4. Permissions

**Data model** (TypeORM entities in schema `core`):
- `role` (`engine/metadata-modules/role/role.entity.ts:27`). It has blanket flags `canReadAllObjectRecords`, `canCreate…`, `canUpdate…`, `canSoftDelete…`, `canDestroy…`, `canUpdateAllSettings`, `canAccessAllTools` and others.
- `roleTarget` (`role-target.entity.ts:26`). It points at one of `userWorkspaceId`, `apiKeyId`, `agentId`, `webhookId` or `targetApplicationId`.
- `objectPermission` (`object-permission.entity.ts:20`): `roleId`, `objectMetadataId`, `canRead/Create/Update/SoftDelete/DestroyObjectRecords` (nullable).
- `fieldPermission` (`field-permission.entity.ts:24`): `roleId`, `fieldMetadataId`, `canReadFieldValue`, `canUpdateFieldValue`.
- `permissionFlag` and `rolePermissionFlag` (`role-permission-flag/role-permission-flag.entity.ts:22`).
- Row-level security: `rowLevelPermissionRule` (`row-level-permission-rule.entity.ts:21`, per role and object with `canRead/Create/Update/SoftDelete/DestroyRecords`), `rowLevelPermissionPredicate` and `rowLevelPermissionPredicateGroup` (same folder).
- Also present: access groups, private records, record shares and related-record paths (`engine/permissions/internal/*`).

**Where it is enforced.**
- Object-level: `WorkspaceRepository` calls `recordPermissions.assertCanRunOperationOrThrow` (`engine/twenty-orm/repository/workspace-repository.ts:1772,1984,2079`), implemented in `engine/permissions/record-permissions-read.service.ts:292-`.
- Field-level: `buildUnreadableFieldsSQLConditions` (`workspace-repository.ts:1913`) plus the `unreadableFieldMetadataIds` set in `RecordReadRestrictions`. GraphQL filters and order are also checked (`api/graphql/graphql-query-runner/.../assert-field-is-readable-or-throw.util.ts`).
- Row-level and record access: `buildReadRecordsAccessSQLCondition` and `buildWriteRecordsAccessSQLCondition` (`workspace-repository.ts:2093,2100`), based on `permissions/internal/rls/utils/build-rls-access-sql-condition.util.ts`. They are SQL conditions pushed into the query.
- Results are post-filtered by `CommonRecordVisibilityService.applyVisibilityRestrictions` (`api/common/common-query-runners/common-base-query-runner.service.ts:337-344`).
- Row-level and record-level permissions are `/* @license Enterprise */` (`build-rls-access-sql-condition.util.ts:1`, `record-permissions-read.service.ts:1`). Plain role, object and field permissions live in files that are not all marked; I only checked a few.

**How permissions reach execution.**
- `WorkspaceOrmManager.loadWorkspaceContext` (`engine/twenty-orm/workspace-orm.manager.ts:117-178`) reads from workspace-cache the maps `flatObjectMetadataMaps`, `flatFieldMetadataMapsOrm`, `flatFieldMetadataOptionMaps`, `flatIndexMaps`, `featureFlagsMap` and `billingEntitlements`.
- It then resolves `permissionsPrincipals` (`PrincipalPermissionsReadService.resolvePermissionsPrincipals`) and `recordReadRestrictions` (`RecordPermissionsReadService.findRecordReadRestrictions`).
- Both go into `WorkspaceInternalContext` (`engine/twenty-orm/interfaces/workspace-internal-context.interface.ts:12-16`).
- `RecordReadRestrictions` is `{unreadableObjectMetadataIds:Set, unreadableFieldMetadataIds:Set}` (`engine/permissions/types/record-read-restrictions.type.ts`).
- Permission flags and records permissions are `UserWorkspacePermissions = {permissionFlags, recordsPermissions: RoleRecordsPermissions}`. `RoleRecordsPermissions` is `{canReadAllRecords, canUpdateAllRecords, canSoftDeleteAllRecords, canDestroyAllRecords, objects:{[objectMetadataId]: ObjectRecordsPermissions}}` (`engine/permissions/types/role-records-permissions.type.ts`).
- The query runner reads them from the workspace context (`common-base-query-runner.service.ts:372-391`).

**Caching.**
- Workspace-cache keys `rolesPermissions` (`metadata-modules/role/services/workspace-roles-permissions-cache.service.ts:52`), `flatRoleMaps`, `flatRoleTargetMaps`, `flatObjectPermissionMaps`, `flatFieldPermissionMaps`, `flatPermissionFlagMaps`, `flatRolePermissionFlagMaps`, `flatRowLevelPermissionPredicate{,Group}Maps`, `flatRowLevelPermissionRuleMaps`, `apiKeyMap`.
- Derived keys: `userWorkspaceRoleMap`, `apiKeyRoleMap`, `roleIdsWithAllRecordsAccess`, `flatRoleTargetByAgentIdMaps`, `flatRoleTargetByApplicationIdMaps` (`engine/workspace-cache/constants/workspace-derived-cache-key-names.constant.ts`).
- Legacy hand-rolled keys (`metadata:permissions:*-version`) also exist in `engine/workspace-cache-storage/workspace-cache-storage.service.ts:22-30`. I did not verify whether they are still used.

## 5. Workspace cache and invalidation

**What is cached.**
- Workspace-cache (`engine/workspace-cache/`):
  - All flat metadata maps (the `flat*Maps` list, from `ALL_METADATA_ENTITY_BY_METADATA_NAME`): objects, fields, field options, indexes, views and their parts, page layouts, roles, permissions, agents, skills, workflows and more.
  - Extras (`workspace-cache/types/workspace-cache-key.type.ts:28-43`): `featureFlagsMap`, `rolesPermissions`, `apiKeyMap`, `flatApplicationMaps`, `flatFieldMetadataMapsOrm`, `flatWorkspaceMemberMaps`, `userApplicationVariableValueMaps`, `currentBillingSubscription`, `billingEntitlements`, `workflowAutomatedTriggerMaps`, `usageLimits`.
  - Derived: `graphQLResolverNameMap`, `objectIdByName`, `fieldIdByObjectIdAndName`, plus the role-map keys in section 4.
- Core-entity-cache (`engine/core-entity-cache/types/core-entity-cache-key.type.ts`):
  - `workspaceEntity`, `user`, `userWorkspaceEntity`, `signingKeyPublicKey`, `marketplaceCatalog`.
  - Key stems: `workspace:<id>`, `user:<id>`, `user-workspace:<id>`, `signing-key-public-key:<id>`, `marketplace-catalog:<id>`.
- `WorkspaceCacheStorageService` (`workspace-cache-storage/workspace-cache-storage.service.ts`) only holds `metadata:workspace-metadata-version:<ws>` (integer) and `feature-flag:feature-flag-map-version:<ws>` (uuid).

**Where it lives.**
- Redis is the shared layer: `cache-storage.module-factory.ts:26-58` throws without `REDIS_URL`. Keyv has no prefix or wrapping (`:49-58`).
- Each process also keeps a local in-memory copy: `LOCAL_TTL_MS=100`, entries evicted after 30 min, plus a memoizer of 10 s (`workspace-cache.service.ts:63-72`).
- Redis key shape: `[REDIS_CACHE_PREFIX:]<namespace>:<key>` (`core-modules/cache-storage/utils/get-cache-storage-key.util.ts:15-18`).
  - Workspace-cache: `engine:workspace:<keyName>:<workspaceId>:hash` and `:data` (`workspace-cache.service.ts:1023-1028`; namespace `engine:workspace`).
  - Core-entity: `engine:core-entity:<stem>:<id>:hash` and `:data` (`core-entity-cache.service.ts:337-342`).
- Values are plain JSON strings (`cache-storage.module-factory.ts:54-55`). Workspace-cache data is `JSON.stringify(provider.compactForStorage(data))` (`workspace-cache.service.ts:758-775`). `flatFieldMetadataMaps` may use a compact form (`CompactFlatFieldMetadataMaps`). Hash values are JSON-quoted UUID strings.
- Some keys are marked `localDataOnly`: no `:data` is written to Redis and each process recomputes from its own provider (`workspace-cache.service.ts:168-169,698-775`).

**Staleness signal.**
- A per-key `:hash` (a random UUID). It is not a content hash and not pub/sub.
- `invalidate` (`workspace-cache.service.ts:484-511`) writes a fresh random UUID to `<key>:hash` and deletes `<key>:data`. Peers detect this by comparing their `latestHash` with Redis (`validateLocalHashAgainstRedisHash`, `:563-612`).
- The metadata runner calls `invalidateAndRecompute` after every migration (`engine/workspace-manager/workspace-migration/workspace-migration-runner/services/workspace-migration-runner.service.ts:105`).
- `getOrRecomputeCombinedHash` (`workspace-cache.service.ts:372-412`) sha256-combines the sorted hashes of the requested keys. The `/metadata` response cache (`useCachedMetadata`) keys on it.
- Publication is compare-and-set through a Lua script that only writes if the current hash equals the expected one (`workspace-cache/constants/publish-workspace-cache-script.constant.ts`).
- Core-entity cache: `invalidate` deletes both `:data` and `:hash` (`core-entity-cache.service.ts:159-165,200-214`). `invalidateAndRecompute` rewrites both with a new UUID (`:168-197`). There are 27 explicit call sites; I did not check for a TypeORM subscriber doing it automatically.
- Postgres-side counter: `core.workspace."metadataVersion"` (`workspace.entity.ts:282`), bumped by `WorkspaceMetadataVersionService.incrementMetadataVersion` (`engine/metadata-modules/workspace-metadata-version/services/workspace-metadata-version.service.ts:26-46`).
  - The runner calls it only if `hasSchemaMetadataChanged` (`workspace-migration-runner.service.ts:111-114`), so it covers schema changes, not every metadata change.
  - It is mirrored in Redis `engine:workspace:metadata:workspace-metadata-version:<wsId>`.
- **What a second process could watch.**
  - Redis: `GET engine:workspace:<keyName>:<workspaceId>:hash` per key it uses, or a combined hash over those keys. A changed hash means its copy is stale, and the source of truth to reload is the Postgres tables (`core.objectMetadata`, `fieldMetadata`, `role`, and so on).
  - Postgres only: `core.workspace.metadataVersion` for schema changes. For role, permission, member and API-key changes it would need to poll the source tables or the Redis hashes.
  - There is no Redis channel for workspace-cache invalidation. Pub/sub is used only for subscription events (`engine/subscriptions/subscription.service.ts`).

## Not determined
1. Whether the REST layer enforces anything beyond `JwtAuthGuard` / `AccessPolicyGuard` / `CustomPermissionGuard` at the HTTP edge. A gateway answering natively must replicate the principal rules (`authPrincipals` matrix, `rest-api-core.controller.ts:29-45`) as well as the data permissions.
2. Whether any file under `engine/permissions` that a gateway would have to replicate for plain role, object and field permissions is Enterprise-marked. Row-level security and record permissions certainly are (208 of ~310 files carry the marker). I did not map the split precisely.
3. The exact `x-twenty-session-cookie` semantics for an unauthenticated first request, and `WorkspaceAuthContextMiddleware` behaviour. I did not read `resolve-session-cookie-access.util.ts` or the middleware.
4. Whether `rolesPermissions`, `flatFieldMetadataMapsOrm` and similar derived keys are `localDataOnly`. If so, a second process cannot read their `:data` from Redis and must recompute them itself. I only confirmed the option exists (`workspace-cache.service.ts:168`).
5. Whether the front works unchanged when `/graphql` and `/metadata` are proxied behind a different host than the page. It defaults to the page origin, and cookies use `__Host-`, `Secure` and `Path=/` (`user-session/constants/user-session-secure-cookie-name.constant.ts`).
