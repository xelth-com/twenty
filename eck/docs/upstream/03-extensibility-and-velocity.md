# Upstream facts 03 - extensibility, integration surfaces, frontend data access, twenty-shared, rate of change

Derived from upstream release twenty/v2.60.0 on 2026-11-18. These are facts about upstream code, not decisions of this fork. Re-derive after every upstream merge (see eck/docs/UPSTREAM_SYNC.md); a stale line here is worse than a missing one.

Version is 2.60.0 (tag `twenty/v2.60.0`).

## 1. Extensibility packages

Short paragraphs:

- **twenty-sdk** (`packages/twenty-sdk`): "Application authoring and runtime SDK" (`README.md:12`).
  - Exports: `define` (`defineObject`, `defineField`, `defineLogicFunction`, `defineFrontComponent`, `defineView`, `defineRole`, `defineAgent`, `defineSkill`, `defineWorkflow`, `defineMcpServer`, `defineConnectionProvider`, `defineMessagingProvider`, `defineNavigationMenuItem`, `definePageLayout*`, `defineCommandMenuItem` and others; `src/sdk/define/index.ts`), `front-component`, `logic-function`, `billing`, `utils` (`package.json:26-49`).
  - Built with esbuild/vite.
- **twenty-client-sdk**: generates typed GraphQL clients, using genql, for the core schema (`src/generate/generate-core-client.ts`) and the metadata schema (`generate-metadata-client.ts`), plus a REST client (`src/rest/index.ts`).
  - Inside front components it takes tokens from `globalThis.frontComponentHostCommunicationApi.requestAccessTokenRefresh` (`src/generate/twenty-client-template.ts:450-454`).
- **twenty-apps**: sample and real apps, not a library.
  - `examples/` (4), `fixtures/` (5 test apps), `internal/real-estate`, and `public/` (14 integrations: slack, linear, fireflies, call-recorder, companion, etc.).
- **create-twenty-app**: retired. Its README says "This package is retired", and the package version is stuck at 2.54.0.
  - Scaffolding is now `twenty app init`, in twenty-cli.
- **twenty-front-component-renderer**: host and remote halves for rendering app UI. Details are below.
  - Dependencies are `@remote-dom/core`, `@remote-dom/react` and `@quilted/threads` (`package.json:23-25`).
- **twenty-companion**: Electron desktop app (package `@twentyhq/companion` 0.1.0).
  - It shows calendar events and records calls; the current build targets Apple Silicon macOS only (`README.md`). Not relevant to the backend.
- **twenty-cli**: npm package `twenty` 2.60.0, Node 24.5+.
  - Commands: `auth`, `metadata`, `data`, `api rest|graphql`, and `app init|build|plan|apply|dev|install|publish|pull|exec|function-logs|typecheck|uninstall|generate-client` (`src/commands/app/*`).
  - It talks to the server only through the `/metadata` GraphQL endpoint (`src/app/deployment/*.ts` use `createMetadataClient(...).mutation`).
- **twenty-agent-skills**: harness-agnostic Agent Skills for building apps.
  - Five skills: `create-app`, `develop-app`, `manage-app`, `publish-app`, `use-twenty-mcp`. Published to an `agent-skills` branch (`README.md`).
- **twenty-claude-skills**: one skill, `twenty-record-presentation`, for formatting records.

**How an application is defined.**
- The manifest type is `Manifest` (`twenty-shared/src/application/manifestType.ts:42-76`).
- It declares: `application`, `objects`, `fields`, `indexes`, `logicFunctions`, `frontComponents`, `permissionFlags`, `roles`, `skills`, `agents`, `connectionProviders`, `messagingProviders`, `mcpServers`, `publicAssets`, `sourceFiles`, `views`, `viewFields`, `navigationMenuItems`, `pageLayouts` / `pageLayoutTabs` / `pageLayoutWidgets`, `commandMenuItems`, `timelineActivityTypes`, `settingsMenuItems`, `validationRules`, `relatedRecordPaths`, `workflows`, `translations`.
- Application metadata is in `applicationType.ts:15-40`: default role, requested capabilities, iframe media permissions, application variables, billing, server variables.
- A logic function can have these triggers (`logicFunctionManifestType.ts:9-24`):
  - cron
  - event (record events)
  - httpRoute
  - serverRoute
  - tool
  - workflowAction
- The runtime is `LogicFunctionRuntime` NODE18 or NODE22 (`logic-function.entity.ts:29-32`).

**Install and sync, all on `/metadata` GraphQL.**
- `createDevelopmentApplication`, `syncApplication(manifest, dryRun, inferDeletionFromMissingEntities)`, `createApplicationFileUploads`, `completeApplicationFileUploads`, `uploadApplicationFile` (`application-development.resolver.ts:84-194`).
- `installMarketplaceApp`, `installApplication`, `triggerInstallApplication`, `triggerUninstallApplication`, job-status queries, `updateApplication`, `uninstallApplication` (`application-install.resolver.ts:95-361`).
- `triggerUpgradeApplication` (`application-upgrade.resolver.ts:48`).
- Sync results arrive as a workspace migration (`WorkspaceMigrationDTO`).
- REST and other surfaces around apps:
  - OAuth: `/oauth/register|token|revoke` and `/.well-known/oauth-*`.
  - Connection providers: `/auth/apps/*` and `/apps/connections`.
  - Logic-function routes: `/s/...` (`server-route-trigger.controller.ts:25-114`).
- Dirs: `engine/core-modules/application/{application-manifest,-install,-development,-package,-marketplace}`.

**Logic function drivers** (`engine/core-modules/logic-function/logic-function-drivers/`):
- Chosen by config `LOGIC_FUNCTION_TYPE` (`twenty-config/config-variables.ts:811`). The default is LOCAL in development and DISABLED otherwise.
- Factory: `logic-function-driver.factory.ts:55` (DISABLED, LOCAL, LAMBDA).
- `drivers/local.driver.ts`:
  - esbuild builds the bundle.
  - It runs in a spawned Node child process (`local/services/local-child-process-runner.service.ts:222`).
  - Flags are `--permission --allow-fs-read/write` plus optional `--allow-net` (`local/utils/build-local-child-process-node-flags.util.ts`).
  - It is not an isolate, not a VM and not WASM.
- `drivers/lambda.driver.ts`: AWS Lambda via `InvokeCommand`, with a layer manager (`drivers/lambda/services/*`).
- `drivers/disabled.driver.ts`: a stub.
- Separately, the workflow "code" action reuses `LogicFunctionExecutorService` (`modules/workflow/.../code/code.workflow-action.ts:9`).
- A sandbox for the AI code interpreter is a different mechanism: `core-modules/code-interpreter/drivers/{e2b,local,disabled}.driver.ts`.

**Front components.**
- The host creates a hidden `<iframe sandbox="allow-scripts" srcdoc=...>` (`twenty-front-component-renderer/src/remote/sandbox/utils/createFrontComponentSandboxIframe.ts:1-17`).
- The iframe boots a Web Worker (`sandbox-bootstrap.ts`, `remote/worker/createFrontComponentRemoteWorker.ts`).
- The component's React tree runs in that worker and is serialized with remote-dom over a `MessageChannel` + `@quilted/threads` (`host/effect-components/FrontComponentWorkerEffect.tsx:105-134`).
- The host renders the tree with a whitelist of HTML elements (`constants/AllowedHtmlElements.ts`).
- A component's own `<iframe>` is sanitized (`host/elements/utils/sanitizeIframeSandbox.ts`).
- Worker network access goes through a fetch proxy to the host (`remote/worker/fetch-proxy`).

## 2. Native / WASM / Rust

- **Rust:** none. `git ls-files` finds no `Cargo.toml` and no `*.rs`.
- **WASM:** none in source.
  - The only hits are `@napi-rs/wasm-runtime` entries in `packages/twenty-apps/public/google-meet/yarn.lock` and the bundled `yarn-4.9.2.cjs` in `.../application-package/constants/yarn-engine/`.
  - No `.wasm` file is tracked.
- **Not found:** `isolated-vm`, `quickjs`, `@node-rs/*`.
- **Build tooling only:**
  - `@swc/core` and `@swc/jest` (server, front, shared, ui).
  - `esbuild ^0.28.1` (every package).
  - `oxlint` (every app, front, `twenty-oxlint-rules`).
  - `lightningcss` (front, ui).
- **Runtime native or compiled things:**
  - `esbuild` also runs at runtime in the server (`drivers/local.driver.ts:1`) and is in the Lambda layer (`logic-function-drivers/constants/common-layer-dependencies/package.json`).
  - `bcrypt` and `sharp` are dependencies of the app runtime layer (`application-package/constants/standard-application-dependencies/package.json:20,41`).
  - `bcrypt` is also in `twenty-server/package.json:88`.
  - `@sentry/profiling-node` (`twenty-server/package.json:79`) ships a native profiler addon. Whether it is a real addon here is my inference from the package.
  - `jsdom` is in the server (`twenty-server/package.json:124`).
  - The local driver passes `--allow-addons` so apps can load native addons such as `sharp` (`build-local-child-process-node-flags.util.ts:11-12`).
- Evaluating expressions in JS: `expr-eval-fork` (in twenty-shared, a pure JS interpreter, not WASM). See section 5.

## 3. Integration surfaces

- **Outbound webhooks.**
  - Entity: `engine/metadata-modules/webhook/entities/webhook.entity.ts` (`targetUrl`, `operations[]` default `['*.*']`, `secret`).
  - Managed over REST at `/rest/webhooks` and `/rest/metadata/webhooks`, with GET, POST, PATCH and DELETE (`webhook/controllers/webhook.controller.ts:36-95`).
  - Flow:
    - Record events are queued in `api/graphql/workspace-query-runner/listeners/entity-events-to-db.listener.ts:183`.
    - `CallWebhookJobsJob` (`webhook/jobs/call-webhook-jobs.job.ts:27`) matches webhooks, filters events by the webhook's role permissions, applies a rate limit, then chunks into groups of 20 with `retryLimit: 3` (`:136`).
    - `CallWebhookJob` (`webhook/jobs/call-webhook.job.ts:29`) is the sender.
  - The send is an HTTP POST of JSON:
    - Headers: `X-Twenty-Webhook-Timestamp`, `-Signature` (HMAC-SHA256 hex over `"${timestamp}:${JSON.stringify(payload)}"`, `:38-45,93`) and `-Nonce`.
    - Timeout is 5s (`:117`).
  - The payload shape is `CallWebhookJobData` minus `secret` (`webhook/types/webhook-job-data.type.ts`):
    - `targetUrl`, `eventName`, `workspaceId`, `webhookId`, `eventDate`, `userId`, `workspaceMemberId`, `objectMetadata{id,nameSingular}`, `record`, `updatedFields?`.
  - There is also a metadata-event webhook variant (`call-webhook-jobs-for-metadata.job.ts`).
- **API keys:** `core-modules/api-key`, REST at `/rest/apiKeys` (`controllers/api-key.controller.ts:36`). Each key has a role.
- **REST and OpenAPI:**
  - REST API under `/rest/*` (`api/rest/core/controllers`, using the shared `api/common` query runners).
  - OpenAPI at `/open-api/{core,metadata}` and `/rest/open-api/{core,metadata}` (`core-modules/open-api/open-api.controller.ts:23,34`).
  - GraphQL: `/graphql` (core, per workspace) and `/metadata`. There is also `/admin-panel`.
- **MCP:**
  - `POST /mcp` (`api/mcp/controllers/mcp-core.controller.ts:44,67`), using `McpAuthGuard`.
  - Mode is chosen by `parseMcpToolMode` (`utils/parse-mcp-tool-mode.util.ts`): `generic` (default), `direct` or `meta`. How the client passes the mode is not verified, probably a query parameter.
  - Tools:
    - Generic record tools: `find_records`, `group_records`, `create_records`, `update_record`, `update_records`, `upsert_records`, `delete_records`, `merge_records` (`tools/generic-record-tools.tool.ts:225-310`).
    - `list_object_metadata_names`, `list_skills`.
    - Meta tools `get_tool_catalog`, `learn_tools`, `execute_tool` (`core-modules/tool-provider/tools/*`).
    - Metadata-category registry tools are listed in generic mode (`constants/mcp-generic-mode-listed-tool-categories.constant.ts`).
    - Everything else (workflow, page layout, per-application tools) goes through `execute_tool`.
  - Excluded: `code_interpreter`, `http_request`, `read_file`, navigation tools (`constants/mcp-excluded-tool-names.constant.ts`).
  - Responses can stream as SSE (`utils/write-sse-event.util.ts`).
- **Remote / foreign objects:** not found. There is no remote-server module under `metadata-modules`, and the grep hits are unrelated.
- **Workflow actions** (`modules/workflow/workflow-executor/workflow-actions/`): `http-request`, `code` (runs through the logic-function executor), `logic-function`, `mcp-tool`, `ai-agent`, `record-crud`, `mail-sender`, `iterator`, `filter`, `if-else`, `form`, `delay`, `wait-for-event`, `classify`, `create-calendar-event`, `send-chat-message`, `tool-backed`.
- **Event streams for consumers:**
  - GraphQL subscription `onEventSubscription(eventStreamId)` plus mutations `addQueryToEventStream` and `removeQueryFromEventStream` (`engine/subscriptions/event-stream.resolver.ts:76,217,264`). Auth is user, API key or application.
  - It delivers `objectRecordEventsWithQueryIds`, `metadataEvents` and `queueJobEvents`.
  - Also `event-logs-live.resolver.ts:91` (a subscription) and `event-logs.resolver.ts:55` (a query), with ClickHouse sinks under `core-modules/event-logs/ingest`.
  - `packages/twenty-zapier` is a separate Zapier integration.

## 4. Frontend data access

- **Client:** Apollo Client 4 (`twenty-front/package.json:32`), `graphql-sse` (`:101`) and `apollo-link-rest`.
  - Chain: `UploadHttpLink`, `RestLink`, `StreamingRestLink`, `setContext`, `RetryLink`, `ErrorLink` (`modules/apollo/services/ApolloFactory.ts:84-135`).
- **Dynamic queries from metadata:** yes.
  - `object-record/utils/generateFindManyRecordsQuery.ts` builds the gql string from `objectMetadataItem.namePlural`, `nameSingular` and a `RecordGqlFields` selection, using `object-metadata/utils/mapObjectMetadataToGraphQLQuery`.
  - Same pattern for mutations: `object-metadata/utils/generateCreateOneRecordMutation.ts`, `generateUpdateOneRecordMutation.ts`.
  - Hooks in `object-record/hooks/`: `useFindManyRecords`, `useFindOneRecord`, `useCreateOneRecord`, `useUpdateManyRecords`, `useGroupByRecordsQuery`, `useAggregateRecords`, and others.
  - Metadata is held in `modules/metadata-store`.
  - Static generated clients: `src/generated` and `src/generated-metadata`, from `codegen*.cjs`.
- **Two endpoints:** `/metadata` for metadata (`modules/apollo/components/ApolloProvider.tsx:14`) and `/graphql` for records (`:52`).
  - REST base `${SERVER}/rest` (`modules/apollo/constants/RestApiBaseUrl.ts`).
- **Real-time is SSE through GraphQL subscriptions.**
  - `createClient` from `graphql-sse` points to `${SERVER}/metadata` with `credentials:'include'` (`modules/sse-db-event/components/SSEClientEffect.tsx:59-63`).
  - The server side is Yoga (`app.module.ts:52`).
  - On reconnect the front resyncs the metadata store.
- **Persisted queries or request signing:** none found (grep for `persistedQueries`, `sha256` and schema-version headers is empty).
- **Headers and cookies the front sends** (`ApolloFactory.ts:101-118`):
  - `x-twenty-session-cookie: 1` (`twenty-shared/src/constants/SessionCookieOptInHeaderName.ts:2`), the opt-in to cookie sessions, together with `credentials: 'include'`.
  - `x-locale`.
  - `X-App-Version` (read by the server, `core-modules/graphql/hooks/use-graphql-error-handler.hook.ts:37`).
  - An `Authorization` Bearer header is still accepted (`middlewares/cookie-session-csrf.middleware.ts`).
- **What a reverse proxy must keep:**
  - The `Origin` header. Cookie-authenticated unsafe requests get 403 `CSRF_ORIGIN_MISMATCH` if Origin is missing or not allowed (`cookie-session-csrf.middleware.ts:47-70`).
  - `Host` / `Origin`: the workspace is resolved from the origin (`core-modules/domain/workspace-domains/services/workspace-domains.service.ts:106`). I found no workspace-id header, so this part is inferred.
  - `Cookie`, `Set-Cookie`, and an SSE stream that is not buffered.
  - Multipart uploads on `/graphql` and `/metadata` (`main.ts:90-101`).
- **Frontend runtime configuration:**
  - `window._env_.REACT_APP_SERVER_BASE_URL`, injected into `build/index.html` by `scripts/inject-runtime-env.sh`. The fallback is `window.location.origin` (`src/config/index.ts:1-2`).
  - Everything else comes from `GET /client-config` (`core-modules/client-config/client-config.controller.ts:10`).

## 5. packages/twenty-shared (1654 files)

LOC columns are non-test and all. `utils/` `all` includes tests (35k).

| module | purpose | LOC non-test / all |
|---|---|---|
| `utils` | pure helpers: filters, validation-rule, tiptap, expression-date, url, csv, sort | 14804 / 35208 |
| `application` | manifest and entity types for apps | 5281 / 8470 |
| `workflow` | workflow schemas (zod), structure validation, layout | 4689 / 9816 |
| `metadata` | metadata constants (`ALL_METADATA_NAME`, 3919 LOC) and types | 4413 / 8811 |
| `types` | shared types and enums (`ApiPath`, `RecordGqlFields`, etc.) | 3229 / 3477 |
| `constants` | shared constants | 2340 / 2376 |
| `front-component-build` | esbuild/TS tooling for front components | 2277 / 3709 |
| `ai` | AI tool and model types | 1810 / 3143 |
| `logic-function` | execution context types and helpers | 692 / 1788 |
| `i18n`, `database-events`, `markdown`, `vite`, `translations`, `workspace`, `testing`, `application-runtime`, `timeline`, `pending-wake-up` | small modules | each 35-217 |

**Pure** (no React, Nest or I/O; imports only `zod`, `temporal-polyfill`, `expr-eval-fork`, `@sniptt/guards`, `date-fns`, `uuid`, `lodash.escaperegexp`):
- `utils/filter` (6164 LOC)
- `utils/validation-rule` (1258)
- `utils/expression-date` (349)
- `utils/template-variable` + `utils/variable-resolver.ts`
- `workflow/schemas`, `workflow-schema`, `validation`, `utils`
- `utils/{sort,csv,email,date,validation,fieldMetadata}`
- `metadata/constants`

**Not pure:**
- `front-component-build` (esbuild, TypeScript).
- `utils/navigation` (`getAppPath` and `getSettingsPath` use `react-router-dom`).
- `utils/tiptap` (2115 LOC). I did not verify its dependencies.
- `utils/sentry` (name only; not checked).

**Main functions of the three most valuable pure modules:**
- `utils/filter` (`utils/filter/index.ts`, `utils/index.ts:115+`):
  - `computeRecordGqlOperationFilter`
  - `turnRecordFilterIntoGqlOperationFilter`
  - `turnRecordFilterGroupIntoGqlOperationFilter`
  - `turnAnyFieldFilterIntoRecordGqlFilter`
  - `combineFilters`
  - `filterOutInvalidRecordFilters`
  - `isRecordFilterValueValid`
  - `isMatching{Array,Boolean,Composite,Currency,Date,Float,Select,String,UUID,...}Filter`
  - The server uses the `isMatching*` set in `engine/permissions/utils/is-record-matching-filter.util.ts`.
- `utils/validation-rule` (`utils/index.ts:400+`):
  - `compileValidationRuleExpression`
  - `createValidationRuleEvaluator`
  - `evaluateValidationRuleExpression`
  - `buildValidationRuleEvaluationContext`
  - `getValidationRuleSyntaxError`
  - `renameValidationRuleExpressionFields`
  - Built on `expr-eval-fork`.
- Workflow variables (`utils/index.ts:292-296,445`):
  - `resolveInput`
  - `resolveStringTemplate`
  - `isVariableReference`
  - `replaceTemplateVariables`
  - `parseTemplateVariableWithFallback`
  - `findMalformedTemplateVariable`
  - `validateWorkflowStructure` (`workflow/index.ts:218`)
  - `computeWorkflowLayout`
- Honorable mention: `evaluateConditionalAvailabilityExpression` and the `expression-date` family.

## 6. What changed since March 2026

(a) Features (2 lines each, with directory):
- **Shared query layer** `engine/api/common`: `Common*QueryRunnerService` (find, create, update, group-by, merge, ...) and arg processors.
  - Used by GraphQL resolvers, REST handlers (`api/rest/core/handlers`), `core-modules/record-crud` and `record-export`. It is the logic a Rust gateway would have to match.
- **Direct execution** `engine/api/graphql/direct-execution`: a service and hooks that run GraphQL operations without Yoga. I only saw the directory, so its exact role is unverified.
- **Flat entities and workspace migration:** 60+ `flat-*` dirs in `engine/metadata-modules/`.
  - `engine/metadata-modules/flat-entity/constant/all-metadata-entity-by-metadata-name.constant.ts` lists about 36 entities.
  - `engine/workspace-manager/workspace-migration/{workspace-migration-builder,-runner}` plus `universal-flat-entity`: metadata changes become validated actions, run by action handlers.
  - `engine/workspace-cache` holds flat maps, and `core-modules/upgrade` plus `database/commands/upgrade-version-command` hold versioned upgrade commands.
- **Applications:** `core-modules/application/*`, with marketplace, OAuth, registrations, connection providers, variables and a key-value store.
  - The standard schema is itself an application (`engine/workspace-manager/twenty-standard-application`).
- **Logic functions:** `core-modules/logic-function` and `metadata-modules/logic-function`. They replace the older serverless functions and have triggers, a prebuilt-bundle warm-up and an execution throttle.
- **AI / agents:** `metadata-modules/ai/*` (agent, chat, evaluation, runs, billing, front-component generation), `flat-agent`, `agent-chat-channel`, `skill`, `mcp-server`, `core-modules/tool` and `tool-provider`.
- **Front components, page layouts, dashboards:**
  - `metadata-modules/{front-component,page-layout,page-layout-tab,page-layout-widget}`
  - `modules/dashboard`, which is thin
  - `twenty-front-component-renderer`
- **Navigation menu items, command menu items, settings menu items:** `metadata-modules/{navigation-menu-item,command-menu-item,settings-menu-item}`.
- **Row-level security:** `flat-row-level-permission-predicate`, `RowLevelPermissionPredicate`, `...Group` and `...Rule` entities, and `canRlsRuleAccessOperation` in shared.
  - Webhooks and API keys carry a role: `CallWebhookJobsJob` checks role permissions per event and skips webhooks with no role.
- **Validation rules:** `metadata-modules/validation-rule` plus `shared/utils/validation-rule`.
- **Also big:** connection providers and messaging providers, event logs (ClickHouse), `core-modules/code-interpreter` (E2B), billing for apps, overrides (`metadata-modules/overrides`), the `twenty` CLI, MCP over the app registry, and record-event permission filtering (`engine/permissions`).

(b) Commits since 2026-03-03 (`git log --oneline --since=2026-03-03 -- <dir> | wc -l`; the clone has 18,667 commits, so history is not shallow):

| area | commits |
|---|---|
| whole repo | 8112 |
| packages/twenty-server (all) | 4018 |
| packages/twenty-front | 3421 |
| packages/twenty-server/src/engine/core-modules | 2381 |
| packages/twenty-server/src/engine/metadata-modules | 1359 |
| packages/twenty-shared | 988 |
| packages/twenty-server/src/modules | 802 |
| packages/twenty-server/src/engine/workspace-manager | 770 |
| packages/twenty-client-sdk | 758 |
| packages/twenty-apps | 636 |
| packages/twenty-sdk | 495 |
| packages/twenty-ui | 466 |
| packages/twenty-server/src/engine/api | 375 |
| packages/twenty-server/src/engine/twenty-orm | 310 |
| packages/twenty-front-component-renderer | 252 |
| packages/twenty-cli | 119 |

- Overall pace is about 8100 commits in 8.5 months.
- Subtree counts overlap, so they do not sum.
- The most stable backend areas are `engine/api` and `twenty-orm`; the fastest are `core-modules` and `metadata-modules`.

## Not determined

1. How does an MCP client select `mode`? I saw `parseMcpToolMode(mode)` at `mcp-core.controller.ts:110`, but not the source of `mode`. It is probably a query or header.
2. Is the workspace resolved only from `Host`/`Origin` or from the JWT? I only saw the origin-based lookup (`workspace-domains.service.ts:106`). A proxy should keep both.
3. Exactly which operations does `api/graphql/direct-execution` bypass?
4. Is `@sentry/profiling-node` a real native addon in this build? This is inferred from the package.
5. `twenty-shared/utils/tiptap` and `utils/sentry` were not checked for purity.
6. The event-stream SSE path is `/metadata`. Whether Yoga also serves SSE on `/graphql` I did not check; the front uses `/metadata` only.
7. Is `LOGIC_FUNCTION_TYPE=LOCAL` allowed in production? Default is DISABLED outside development, but I found no hard block on setting it.
