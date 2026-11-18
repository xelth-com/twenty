# Upstream facts 04 - size, licensing, runtime, build, background work, upgrades

Derived from upstream release twenty/v2.60.0 on 2026-11-18. These are facts about upstream code, not decisions of this fork. Re-derive after every upstream merge (see eck/docs/UPSTREAM_SYNC.md); a stale line here is worse than a missing one.

## 1. Size inventory

Counted with `git grep -c '' -- '*.ts' '*.tsx'` on tracked files, at tag `twenty/v2.60.0` (HEAD 158e2f0). Empty files are not counted, since git grep omits them.

Excluded from "prod":
- tests: `*.spec.ts`, `*.test.ts(x)`, `__tests__/`, `__mocks__/`, `/test/`
- any path containing `generated`
- `legacy-typeorm-migrations-do-not-add/`, plus any `/migrations/` or `/migration/` directory

Grand totals over all TS/TSX under `packages/`:

| class | files | lines |
|---|---|---|
| prod | 30,778 | 1,921,406 |
| tests | 7,816 | 1,006,899 |
| generated | 169 | 126,118 |
| migrations | 205 | 9,297 |

The 205 migration files are all in twenty-server: 182 legacy TypeORM (`database/typeorm/core/legacy-typeorm-migrations-do-not-add/common`), 3 billing, plus the `core/migrations/utils` and `clickhouse/migrations` files.

(a) Prod TS per package:

| package | files | lines |
|---|---|---|
| twenty-server | 10,371 | 791,141 |
| twenty-front | 10,806 | 646,427 |
| twenty-apps (examples, fixtures, public apps) | 2,867 | 112,959 |
| twenty-website | 1,085 | 99,089 |
| twenty-ui | 1,655 | 98,875 |
| twenty-front-component-renderer | 1,488 | 64,908 |
| twenty-shared | 1,315 | 41,463 |
| twenty-cli | 605 | 35,163 |
| twenty-sdk | 220 | 7,674 |
| twenty-companion | 101 | 5,575 |
| twenty-oxlint-rules | 40 | 4,135 |
| twenty-client-sdk | 61 | 3,930 |
| twenty-e2e-testing | 37 | 2,754 |
| twenty-emails | 64 | 2,488 |
| twenty-utils | 31 | 2,141 |
| twenty-docs | 17 | 1,572 |
| twenty-zapier | 13 | 1,085 |
| create-twenty-app | 2 | 27 |

twenty-agent-skills and twenty-claude-skills have no TS.

Large generated files were excluded:
- twenty-front: 83.5k lines in 54 files
- twenty-client-sdk: 33k lines in 14 files
- twenty-front-component-renderer: 9.3k lines

(b) twenty-server/src prod, top level (`src/` total about 788k):

| dir | files | lines |
|---|---|---|
| engine | 7,808 | 590,543 |
| database | 1,083 | 93,613 |
| modules | 1,383 | 86,167 |
| utils | 38 | 17,322 |
| other (root files, queue-worker, command, filters, constants) | 9 | about 650 |

Of `database/`, 85,738 lines in 1,005 files are `database/commands/upgrade-version-command/`. That is upgrade code, not migrations in the strict sense, so it was not excluded. Its 71 version directories hold:
- 257 fast instance commands
- 58 slow instance commands
- 321 workspace commands

`src/engine/*` (all 21 directories):

| dir | files | lines |
|---|---|---|
| core-modules | 3,306 | 216,003 |
| metadata-modules | 2,394 | 161,923 |
| workspace-manager | 925 | 130,053 |
| api | 558 | 36,939 |
| permissions | 298 | 17,705 |
| twenty-orm | 98 | 13,132 |
| subscriptions | 45 | 3,348 |
| workspace-cache | 34 | 2,721 |
| dataloaders | 5 | 1,890 |
| guards | 30 | 1,271 |
| utils | 23 | 1,184 |
| workspace-query-executor | 15 | 958 |
| workspace-event-emitter | 16 | 778 |
| middlewares | 9 | 566 |
| record-filter | 9 | 563 |
| core-entity-cache | 6 | 414 |
| trash-cleanup | 9 | 349 |
| decorators | 17 | 317 |
| workspace-cache-storage | 3 | 282 |
| workspace-datasource | 4 | 118 |
| constants | 4 | 29 |

`engine/core-modules` has 89 subdirectories. Top 25:

| dir | files | lines |
|---|---|---|
| application | 648 | 49,703 |
| billing | 221 | 13,073 |
| auth | 171 | 12,792 |
| workflow | 119 | 9,282 |
| logic-function | 107 | 8,219 |
| usage-limit | 175 | 7,334 |
| admin-panel | 92 | 6,543 |
| message-queue | 81 | 5,685 |
| emailing-domain | 176 | 5,443 |
| twenty-config | 52 | 5,326 |
| file | 79 | 5,219 |
| tool-provider | 80 | 5,151 |
| workspace | 52 | 4,397 |
| tool | 73 | 4,297 |
| upgrade | 42 | 4,146 |
| record-crud | 67 | 3,976 |
| open-api | 13 | 3,647 |
| file-storage | 34 | 3,518 |
| event-logs | 83 | 3,327 |
| user | 27 | 2,708 |
| two-factor-authentication | 43 | 2,678 |
| user-session | 30 | 1,983 |
| usage | 46 | 1,934 |
| billing-webhook | 21 | 1,927 |
| messaging | 17 | 1,869 |

`engine/metadata-modules` top 20 (total 161,923):

| dir | files | lines |
|---|---|---|
| ai | 717 | 44,977 |
| flat-entity | 87 | 8,400 |
| flat-field-metadata | 112 | 7,890 |
| view | 67 | 6,871 |
| metadata-side-effect | 76 | 6,348 |
| page-layout | 41 | 5,859 |
| message-channel | 45 | 5,085 |
| object-metadata | 58 | 4,766 |
| page-layout-widget | 85 | 4,397 |
| field-metadata | 57 | 3,557 |
| role | 32 | 3,001 |
| flat-page-layout-widget | 42 | 2,761 |
| navigation-menu-item | 29 | 2,737 |
| mcp-server | 32 | 2,433 |
| logic-function | 34 | 2,354 |
| flat-object-metadata | 31 | 2,192 |
| webhook | 34 | 2,146 |
| row-level-permission-predicate | 27 | 2,137 |
| view-field-group | 18 | 2,110 |
| connected-account | 26 | 1,869 |

`src/modules/` (all):

| dir | files | lines |
|---|---|---|
| workflow | 374 | 23,865 |
| messaging | 299 | 18,494 |
| emailing | 131 | 9,993 |
| calendar | 148 | 8,669 |
| dashboard | 112 | 7,024 |
| connected-account | 76 | 4,781 |
| timeline | 47 | 3,685 |
| match-participant | 20 | 1,756 |
| messaging-webhooks | 39 | 1,488 |
| contact-creation-manager | 21 | 1,359 |
| connected-account-sync-webhooks | 24 | 1,223 |
| blocklist | 24 | 1,140 |
| workspace-member | 14 | 679 |
| onboarding-invite-suggestions | 13 | 428 |
| onboarding-recent-messages-import | 8 | 383 |
| call-recording | 10 | 258 |
| task | 8 | 248 |
| note | 8 | 243 |
| dashboard-sync | 2 | 198 |
| person / company / attachment / opportunity | 1 each | 42-57 |

Test code in twenty-server, 566,017 lines in 4,026 files:
- `src/**/*.spec.ts`: 1,963 files, 261,824 lines
- `test/` (integration): 2,005 files, 296,026 lines
- other `__tests__` / `__mocks__` files in `src`: 58 files, 8,167 lines

twenty-front has 204,510 test lines in 1,831 files.

## 2. Licensing

Enterprise files:
- `git grep -l "@license Enterprise"` returns 835 files. 732 are non-test; 103 are spec or integration-test files.
- The grouping below is by directory. It is not a feature list the repo publishes.

| feature (dir) | files |
|---|---|
| Billing: `core-modules/billing` 236, `billing-webhook` 25 | 261 |
| Permissions: `engine/permissions`, which holds row-level (rls), access-group, record-share, private-record, related-record-path, role and principal | 208 |
| Row-level-permission predicate entities (metadata-modules) | 29 |
| Validation rules (metadata-modules) | 38 |
| Related-record-path (metadata-modules) | 13 |
| Flat variants of the three metadata groups above | about 24 |
| workspace-manager migration builders and runners for the groups above | 36 |
| Usage and usage-limit | 43 |
| SSO (SAML/OIDC) | 19 |
| Event logs (audit) | 16 |
| `core-modules/enterprise` (the key checker) | 21 |
| twenty-front `settings/security` (SSO UI) | 23 |
| twenty-front `settings/roles` (record-level permissions UI) | 21 |
| auth (guards, strategies) | 10 |
| jwt (signing-key rotation cron) | 4 |
| emailing-domain, cloudflare and dns-manager (custom and emailing domains) | 7 |
| admin-panel (custom AI provider) | 3 |
| application, twenty-orm and others | about 13 |
| `twenty-shared/src/types/RowLevelPermissionPredicate*.ts` | 5 |

- A MIT-licensed package (twenty-shared) contains 5 Enterprise-marked files: the RLS predicate types, `twenty-shared/src/types/RowLevelPermissionPredicate*.ts`.
- Billing is Enterprise-marked even though `IS_BILLING_ENABLED` defaults to false (`config-variables.ts:1058`).
- There are also Enterprise files in `modules/emailing/services/campaign-tracking-content.service.ts` and the upgrade command `2-4-workspace-command-...-migrate-to-billing-v2`.

Runtime key check:
- Config variables are in `twenty-config/config-variables.ts`: `ENTERPRISE_KEY` (:2512), `ENTERPRISE_VALIDITY_TOKEN` (:2522), `ENTERPRISE_API_URL` (:2531, default `https://twenty.com/api/enterprise`), `ENTERPRISE_INSTANCE_TYPE` (:1859).
- Validator: `engine/core-modules/enterprise/services/enterprise-plan.service.ts` (732 lines). `onModuleInit` (:65) verifies `ENTERPRISE_KEY` as an RS256 JWT, then loads a validity token (:84).
- JWT verification is `utils/verify-enterprise-jwt.util.ts`, against the public key in `constants/enterprise-public-key.constant.ts:3`.
- `refreshValidityToken` (:287) calls `ENTERPRISE_API_URL` with `fetch`. This is a phone-home to twenty.com. The key is bound to one server ID, and seats are reported (`reportSeats` :390).
- The validity token is stored in the DB. It is re-checked every 15 minutes (`enterprise-validity-token-reload-interval.constant.ts`), and the cron `organization-key-validation.cron.job.ts` also re-validates it.
- `isValid()` (:214) is true only while the validity token has not expired. This is a signed-JWT plus online check, so it cannot be bypassed by setting an env var.
- Consumers of `isValid()`:
  - `EnterpriseFeaturesEnabledGuard`, used on `sso.resolver.ts` and `sso-auth.controller.ts`
  - row-level-permission-predicate services (`row-level-permission-predicate.service.ts:516`)
  - `event-logs.service.ts:208`
  - `workspace-orm.manager.ts:154`
  - `rotate-signing-keys.cron.job.ts:29`
  - `email-group-access.service.ts:35`
  - billing entitlements (`billing-subscription.service.ts:230,265`)
- Free-tier caps without a key:
  - `MAX_WORKSPACES_WITHOUT_ENTERPRISE_KEY = 5` (`auth/constants/max-workspaces-without-organization-key.constant.ts:1`), enforced at `sign-in-up.service.ts:586-604`
  - `MAX_SEATS_WITHOUT_ENTERPRISE_KEY = 25`, for custom AI providers (`enterprise/constants/max-seats-without-organization-key.constant.ts:6`)

Root LICENSE (762 lines), lines 2-7:
- `LICENSE:2` "This project is mostly licensed under the GNU Affero General Public License v3.0 (AGPLv3) as described below, with two qualifications:"
- `LICENSE:4` "1. Certain files are licensed under a commercial license. These files are clearly marked with the following comment at the top of the file: /* @license Enterprise */"
- `LICENSE:7` "2. Certain packages are licensed under the MIT license instead of the AGPLv3, as indicated by the license field of their package.json and the LICENSE file at the package root. This currently includes the application development toolkit (the twenty CLI, twenty-sdk, twenty-client-sdk, create-twenty-app, twenty-shared), the twenty-ui component library, and the applications under packages/twenty-apps."
- Commercial terms start at `LICENSE:727`. `LICENSE:732-738`: "may only be used in production, if you (and any entity that you represent) have agreed to, and are in compliance with, the Terms available at https://twenty.com/legal/terms, or other agreements governing the use of the Software, ... and otherwise have a valid Twenty Enterprise Edition subscription for the correct number of hosts and seats as defined in the Commercial Terms." `LICENSE:745`: copying and modifying for development and testing needs no subscription.
- `LICENSE:9` onward adds an AGPL section 7 additional permission.

Per-package licence (the `license` field of package.json):
- MIT, with a LICENSE file at the package root: create-twenty-app, twenty-cli, twenty-client-sdk, twenty-sdk, twenty-shared, twenty-ui. All twenty-apps packages and `twenty-cli/app-template` are MIT too.
- AGPL-3.0: root, twenty-server, twenty-companion, twenty-docs, twenty-e2e-testing, twenty-emails, twenty-front-component-renderer, twenty-agent-skills, twenty-claude-skills.
- No `license` field: twenty-front, twenty-oxlint-rules, twenty-utils, twenty-website, twenty-zapier. Inference: they fall under the root AGPL.

## 3. Runtime footprint

`docker-compose.yml`, 147 lines, 4 services and 2 volumes:
- `server` (:4-64)
  - Image `twentycrm/twenty:${TAG:-latest}`; `stop_grace_period: 120s`; port 3000.
  - Volume `server-local-data:/app/packages/twenty-server/.local-storage`.
  - Healthcheck `curl --fail http://localhost:3000/healthz`, interval 5s, 20 retries; `restart: always`.
  - Env: NODE_PORT, PG_DATABASE_URL, SERVER_URL, REDIS_URL, REDIS_CACHE_PREFIX, DISABLE_DB_MIGRATIONS, DISABLE_CRON_JOBS_REGISTRATION, STORAGE_TYPE, the STORAGE_S3_* variables (REGION, NAME, ENDPOINT, ACCESS_KEY_ID, SECRET_ACCESS_KEY), ENCRYPTION_KEY, FALLBACK_ENCRYPTION_KEY, APP_SECRET. Google and Microsoft auth and EMAIL_* are commented out.
- `worker` (:66-118)
  - Same image; `command: ["yarn","worker:prod"]` (:70).
  - Sets `DISABLE_DB_MIGRATIONS: "true"` and `DISABLE_CRON_JOBS_REGISTRATION: "true"` (:76-77). It waits for the server to be healthy and has no healthcheck of its own.
- `db` (:120-133): `postgres:16`, volume `db-data`, `pg_isready` healthcheck.
- `redis` (:135-143): image `redis` (no tag), `command: ["--maxmemory-policy","noeviction"]`.
- No `mem_limit`, `deploy` or other memory settings anywhere in compose. The only memory settings are the redis policy and the build-time `NODE_OPTIONS=--max-old-space-size=8192` for the front build (`twenty/Dockerfile:90`). Server tests use 6144.

One image, two roles: the image `ENTRYPOINT` is `/app/entrypoint.sh`, with `CMD ["node","dist/main"]` (`Dockerfile:168-169`).
- The entrypoint, if `DISABLE_DB_MIGRATIONS` is not "true", does the following:
  - If the `core` schema is missing, it runs `yarn database:init:prod`.
  - It then runs `cache:flush`, `command:prod upgrade` and `cache:flush` again.
  - A failed upgrade only prints a warning; startup continues (`entrypoint.sh:4-32`).
- Unless `DISABLE_CRON_JOBS_REGISTRATION` is "true", it runs `command:prod cron:register:all` (:34-46).
- The worker runs the same entrypoint and execs `yarn worker:prod`, which is `node dist/queue-worker/queue-worker` (`twenty-server/package.json:11`). Its migration and cron steps are skipped by the two env flags above.
- Server-plus-front is Dockerfile target `twenty`: `twenty-server` plus `COPY ... twenty-front/build /app/packages/twenty-server/dist/front` (`Dockerfile:189-191`).
- Other targets: `twenty-server` (no front), `twenty-server-aws`, `twenty-aws`, and `twenty-app-dev` (an all-in-one image with Postgres 18, Redis and ClickHouse 25.8 under s6).
- Nest serves the front from `FRONTEND_PATH = join(__dirname,'../../../front')`, which is `dist/front` (`core-modules/frontend/frontend.module.ts:22`).
- Base image `node:26.13.1-alpine3.23` (`Dockerfile:5`; `.nvmrc` is 26.13.1; engines are `^26.5.1`). The runtime image has no npm and no src, and runs as user 1000. It includes `postgresql18-client` (psql, for the entrypoint) and curl.

Env vars:
- Only `PG_DATABASE_URL` carries `@IsDefined()` (`config-variables.ts:1552`).
- The compose file also passes SERVER_URL (default `http://localhost:3000`, :1811), REDIS_URL (:1638) and the secrets.
- `.env.example` makes ENCRYPTION_KEY the primary secret. `APP_SECRET` is "legacy: only required for instances that pre-date ENCRYPTION_KEY".
- Storage is `STORAGE_TYPE` local (default) or S3 via `STORAGE_S3_*`.
- Optional services:
  - ClickHouse, via `CLICKHOUSE_URL` (:1021), used for event logs, usage and `BILLING_USAGE_CAP_CLICKHOUSE_ENABLED`
  - S3
  - SMTP or SES or Resend
  - Google and Microsoft OAuth
  - AI provider keys
  - Stripe
  - Lambda for logic functions
  - Cloudflare
  - Sentry
- Also in `packages/twenty-docker`: helm, k8s, terraform and podman.

Postgres:
- The compose file uses 16. Docs (`upgrade-guide.mdx:39-41`): "Twenty v2.34 requires PostgreSQL 15 or newer".
- Required extensions are created in `database/scripts/setup-db.ts`: `uuid-ossp` (:18), `unaccent` (:23), `citext` (:28), plus the function `public.unaccent_immutable`. `2-37-instance-command-fast-...make-user-email-case-insensitive.ts:11` also does `CREATE EXTENSION IF NOT EXISTS citext`.
- `postgres_fdw`, `wrappers` and `mysql_fdw` are created only if `IS_FDW_ENABLED=true` (:46-60, commented "We paused the work on FDW").
- Not found: pgvector, pg_trgm, ltree, pgcrypto.
- Postgres full-text is used: `recompute-search-vectors` appears in upgrade commands 2-18 and 2-20.

## 4. Build, dev, test commands

From the root `CLAUDE.md` (Commands section) and the `project.json` files:
- Dev setup: `bash packages/twenty-utils/setup-dev-env.sh` (Postgres, Redis, DB init).
- `yarn start` (root `package.json:46`) runs front, server and worker together via concurrently and nx.
- Server dev: `nx start twenty-server` is `NODE_ENV=development nest start --watch` (`twenty-server/project.json:71-78`). Worker dev: `nx worker twenty-server` (:138) uses `--entryFile queue-worker/queue-worker`.
- Server build: `nx build twenty-server` (:7) runs `rimraf dist`, `nest build --path ./tsconfig.build.json`, then copies the client-sdk into `dist/assets`. Always run `nx build twenty-shared` first.
- Front build: `nx build twenty-front` (Vite, output `packages/twenty-front/build`, `twenty-front/project.json:7`). Dev server: `nx start twenty-front` (`@nx/vite:dev-server`, :27).
- Production commands (`twenty-server/package.json:9-14`): `start:prod`, `command:prod`, `worker:prod`, `database:init:prod`, `database:migrate:prod` (`run-instance-commands`), `clickhouse:migrate:prod`.
- Unit tests: `nx test twenty-server`, or a single file with `npx jest <file> --config=packages/<pkg>/jest.config.mjs`. twenty-ui uses vitest.
- Server integration tests (`project.json:32-48`):
  - `nx run twenty-server:test:integration:with-db-reset` runs `database:reset`, then `jest --config ./jest-integration.config.ts`.
  - Without the reset configuration it runs jest directly.
  - There is also `test:integration:secure`.
  - Integration tests need Postgres and Redis (and ClickHouse for some).
  - `nx run twenty-server:generate:integration-test` generates the GraphQL test client.
- DB seed and reset (`project.json:223-290`):
  - `database:init` runs `setup-db.js` then `database:migrate --include-slow`.
  - `database:reset` has two configurations. `seed` (the default) truncates ClickHouse and Postgres, runs `database:init`, `cache:flush`, then `workspace:seed:dev`. `no-seed` skips the seed.
  - `database:migrate` runs `command.js run-instance-commands --force`.
  - `clickhouse:migrate` and `clickhouse:seed` exist.
- Generating an instance migration from entity changes: `nx run twenty-server:database:migrate:generate --name <n> --type <fast|slow>`.
- GraphQL types: `nx run twenty-front:graphql:generate` (default config `codegen.cjs`; `--configuration=metadata` or `admin`) (`twenty-front/project.json:295-312`). The server also has `lingui:extract` and `lingui:compile`.

Config variable system:
- Declared as decorated properties of one class in `engine/core-modules/twenty-config/config-variables.ts` (2,886 lines).
- 280 `@ConfigVariablesMetadata` declarations, each with a group, description and type, and optionally `isSensitive` and `isEnvOnly`. There are about 20 groups; the largest are ADVANCED_SETTINGS (56), SERVER_CONFIG (32), RATE_LIMITING (28), BILLING_CONFIG (23), TOKENS_DURATION (18), LOGGING (17) and LLM (17).
- `IS_CONFIG_VARIABLES_IN_DB_ENABLED = true` by default (:1616). Two drivers sit behind it: `drivers/environment-config.driver.ts` and `drivers/database-config.driver.ts`.
- Database-storable means "not env-only": 49 of the 280 have `isEnvOnly: true`, so about 231 can live in the DB and be edited from the admin panel (12 are hidden there via `isHiddenInAdminPanel`).
- The env-only ones include PG_DATABASE_URL, REDIS_URL, REDIS_QUEUE_URL, APP_SECRET, ENCRYPTION_KEY, NODE_ENV, TRUST_PROXY, WORKER_ENABLED_QUEUES and the SSL paths.
- Sensitive ones are encrypted at rest.

## 5. Background work

- 132 `@Processor(...)` files exist, on 28 queues (enum `MessageQueue`, `core-modules/message-queue/message-queue.constants.ts:5-34`).
- 35 `*.cron.job.ts` files and 38 `*.cron.command.ts` files exist. Crons run as jobs on `cronQueue`.
- Registration: `yarn command:prod cron:register:all` at startup (`entrypoint.sh:41`).
- Queue driver: BullMQ on Redis, with `WORKER_ENABLED_QUEUES` and `WORKER_EXCLUDED_QUEUES`.
- Per-queue processor counts come from a script over the processor files. The names below are the processor class files' base names; the module directory is added where it is known.

- **Messaging and email sync**
  - Queues: `messagingQueue` (12), `contactCreationQueue` (1), `emailQueue` (1)
  - Cron: `messaging-message-list-fetch`, `messaging-messages-import`, `messaging-ongoing-stale`, `messaging-relaunch-failed-message-channels`, `messaging-message-channel-sync-status-monitoring`
  - Jobs (`modules/messaging`): `messaging-message-list-fetch`, `messaging-messages-import`, `messaging-blocklist-reimport-messages`, `messaging-connected-account-deletion-cleanup`, `messaging-inbound-email-import`, `message-participant-match-participant`, `reconcile-person-company-targets`, `messaging-clean-cache`, and the rest
  - `contactCreationQueue`: `create-company-and-contact`
  - `emailQueue`: `email-sender`
- **Calendar sync**
  - Queue `calendarQueue` (9): `calendar-event-list-fetch`, `calendar-events-import`, `calendar-ongoing-stale`, `calendar-relaunch-failed-calendar-channel`, `calendar-channel-deletion-cleanup`, `calendar-event-participant-match-participant`, and blocklist reimport and delete
  - Same-named crons exist on `cronQueue`
- **Webhooks**
  - `webhookQueue` (7): `call-webhook`, `call-webhook-jobs`, `call-webhook-jobs-for-metadata`, and create, renew, revoke and sync of webhook subscriptions
  - `connectedAccountSyncWebhookQueue` (2): `calendar-event-webhook-sync`, `messaging-message-webhook-sync`
  - Cron: `webhook-subscription-renewal`
- **Workflow**
  - `workflowQueue` (5, request-scoped): `run-workflow`, `workflow-trigger`, `workflow-run-enqueue`, `workflow-handle-staled-runs`, `workflow-clean-workflow-runs`
  - `delayedJobsQueue` (4): `resume-delayed-workflow`, `resume-pending-wake-up`, and agent chat snoozes
  - `triggerQueue` (2): `call-database-event-trigger-jobs`, `call-agent-database-event-triggers`
  - Crons: `workflow-cron-trigger-cron`, `cron-trigger`, `pending-wake-up-sweep`
  - `logicFunctionQueue`: `logic-function-trigger`
  - `lambdaManagementQueue`: `warm-up-logic-function`
- **AI**
  - `aiQueue` (4): `run-agent`, `continue-agent-run`, `deliver-agent-run-outcome`, `run-agent-trigger`
  - `aiStreamQueue` (2, request-scoped): `stream-agent-chat`, `flush-queued-agent-chat-messages`
  - Cron: `agent-cron-trigger`
- **Campaigns and emailing**
  - `campaignQueue` (9): `materialize-campaign`, `materialize-campaign-chunk`, `send-campaign-email`, `send-scheduled-campaign`, `refresh-campaign-stats`, `reconcile-workspace-campaign-stats`, `recover-workspace-stale-campaigns`, `add-people-to-message-list`, `messaging-outbound-delivery-event`
  - `campaignSendQueue`: `send-campaign-email-batch`
  - `campaignEngagementQueue`: `record-campaign-engagement`
  - Crons: `emailing-ongoing-stale`, `reconcile-campaign-stats`, `check-emailing-domain-verification`
- **Billing**
  - `billingQueue` (2): `update-subscription-quantity`, `usage-limit-instance-override-expiry`
  - Crons: `billing-reminder`, `application-recurring-charge`, `usage-limit-instance-override-expiry`
- **Events, audit and timeline**
  - `entityEventsToDbQueue` (2): `upsert-timeline-activity-from-internal-event`, `forward-event-log-from-entity-events-to-db-queue`
  - `eventLogQueue`: `create-event-log-from-internal-event`
  - Cron: `event-log-cleanup`
- **Cleanup, retention and data lifecycle**
  - `deleteCascadeQueue` (6): `file-deletion`, `file-workspace-folder-deletion`, `files-field-deletion`, `linked-timeline-activity-deletion`, `navigation-menu-item-deletion`, `emailing-domain-workspace-cleanup`
  - `workspaceDestroyQueue`: `destroy-soft-deleted-workspace`
  - `workspaceQueue` includes `trash-cleanup`
  - Crons: `trash-cleanup`, `clean-onboarding-workspaces`, `clean-suspended-workspaces`, `pending-file-cleanup`, `user-session-cleanup`, `workspace-data-export-cleanup`, `code-interpreter-session-cleanup`, `stale-registration-cleanup`
  - Exports: `recordExportQueue` and `workspaceDataExportQueue`
- **Workspace, application and access**
  - `workspaceQueue` (11): `clean-workspace-deletion-warning-user-vars`, `generate-sdk-client`, `handle-workspace-member-deleted`, `install-pre-installed-apps`, `rewrite-agent-chat-channel-grants`, `run-deferred-workspace-operations`, `trigger-install-application`, `trigger-upgrade-application`, `trigger-uninstall-application`, `update-workspace-member-email`
  - `applicationUpgradeQueue` (2): `upgrade-applications`, `upgrade-workspace-application`
  - `applicationLifecycleHookQueue` (2): `application-lifecycle-hook`, `workspace-deletion-application-uninstall`
  - `accessGroupQueue` (3): `sync-access-groups`, `recompute-record-access-group-ids-of-records`, `recompute-related-record-path-targets`
  - Crons: `deferred-workspace-operation-recovery`, `marketplace-catalog-sync`
- **Platform, security and enterprise**
  - Crons: `rotate-signing-keys`, `organization-key-validation`, `check-custom-domain-valid-records`, `check-public-domains-valid-records`

## 6. Upgrade mechanics

- Upstream's guide is `packages/twenty-docs/developers/self-host/capabilities/upgrade-guide.mdx`.
- What a self-hoster is told to do (:9-27): back up with `pg_dumpall`, then `docker compose down`, change `TAG` in `.env`, and `docker compose up -d`. "The server runs all required upgrade migrations automatically on startup. No manual command is needed."
- The automation is the entrypoint's `yarn command:prod upgrade` (`entrypoint.sh:23`), wrapped in `cache:flush` before and after.
- Failure behavior: a failing upgrade only logs a warning and the server still starts (`entrypoint.sh:23-25`). Docs (:106) say the server "will not advance past the failing step" and that a restart retries.
- Instance (core) migrations, in `database/commands/upgrade-version-command/<major-minor>/`:
  - Fast instance commands run in one transaction (`InstanceCommandRunnerService`, `core-modules/upgrade/services/instance-command-runner.service.ts`).
  - Slow ones add a data backfill step.
  - The files are named `2-60-instance-command-{fast|slow}-<epochms>-<name>.ts`.
  - They are tracked in `core-modules/upgrade/upgrade-migration.entity.ts`.
  - `run-instance-commands` (`database/commands/run-instance-commands.command.ts:23`) is what `database:migrate` and `database:init` run.
  - The legacy TypeORM migrations are frozen. `legacy-typeorm-migrations-do-not-add/` is still loaded by `core.datasource.ts:56-72` with `migrationsRun: false`.
- Per-workspace migrations:
  - `2-60-workspace-command-<epochms>-...command.ts`.
  - `UpgradeCommand` (`name: 'upgrade'`, `upgrade.command.ts:28`) runs the whole sequence: instance commands first, then the workspace commands for each workspace, via `upgrade-sequence-runner.service.ts`.
  - Each workspace has its own cursor. Options are `-w`, `--start-from-workspace-id`, `--workspace-count-limit` and `--dry-run`.
  - If a workspace's cursor is invalid for the segment, the runner throws (`upgrade-sequence-runner.service.ts:347`).
  - Status: `yarn command:prod upgrade:status [-w id] [--failed-only]`.
- Skipping versions: supported.
  - `upgrade-guide.mdx:43-47`: "Starting from v1.23, Twenty supports cross-version upgrades. You can jump directly from any supported version to the latest release".
  - `upgrade-guide.mdx:116-118`: before v1.23, each tagged version must be applied in order.
  - In code, `TWENTY_PREVIOUS_VERSIONS` starts at `1.21.0` (`twenty-previous-versions.constant.ts`), and `TWENTY_CURRENT_VERSION = '2.60.0'` (`twenty-current-version.constant.ts:10`). `TWENTY_NEXT_VERSIONS` is `['2.61.0']`, and a `2-61` directory already exists in the tree.
  - The code's earliest listed version (1.21) differs from the docs' stated floor (1.23).
- Version-specific notes in the guide: v2.34 needs Postgres 15 or newer (:39); v2.5 backfills encrypted secrets via slow commands, so set `ENCRYPTION_KEY` before upgrading (:49-55).
- Repo rule (`CLAUDE.md`, Gotchas): upgrade commands are added or edited "only under the current `TWENTY_CURRENT_VERSION` directory".

## Not determined

- How many of the 636 upgrade command files (257 fast and 58 slow instance, 321 workspace) are pure SQL versus dependent on Nest services was not inspected.
- Cron patterns (`*-cron-pattern.constant.ts`) and each queue job's payload and cost were not checked; only names and queues are listed.
- `.mcp.json`, the GraphQL schema export and the `twenty-front` generated-types flow were not examined beyond the `graphql:generate` target.
