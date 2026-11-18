# Upstream facts 06 - what the Node server itself needs from workspace records

Derived from upstream release twenty/v2.60.0 on 2026-11-18 by reading the source; no Enterprise-marked file was opened. These are facts about upstream code, not decisions of this fork. Lines marked "inference" were not confirmed in code. Re-derive after every upstream merge (see eck/docs/UPSTREAM_SYNC.md). Paths are relative to packages/twenty-server/src/ unless they start with twenty-front/ or twenty-shared/.

Background facts from files 01, 02 and 05 are not repeated here.

## 0. Which objects are workspace records in this release

The standard objects, meaning rows in the per-workspace schema, are listed in `twenty-shared/src/metadata/constants/standard-object.constant.ts:9-1533`:

- attachment, blocklist
- calendarChannelEventAssociation, calendarEventParticipant, calendarEvent, calendarEventTarget, callRecording
- company, dashboard
- messageCampaign, messageList, messageListMember, messageChannelMessageAssociation, messageChannelMessageAssociationMessageFolder, messageParticipant, messageThread, messageThreadTarget, message
- note, noteTarget, opportunity, person, shortLink, task, taskTarget
- timelineActivity, workflowRun, workspaceMember
- accessGroup, recordShare
- agentChatThread, agentChatThreadParticipant, agentChatThreadTarget, agentTurn, agentMessage, agentMessageReaction, agentMessagePart
- campaignDelivery, messageSuppression

Some objects that are often assumed to be workspace records are TypeORM entities in `core` in this release:

- connectedAccount (`engine/metadata-modules/connected-account/entities/connected-account.entity.ts`)
- messageChannel, messageFolder, calendarChannel (same folder pattern)
- workflow and workflowVersion (`engine/core-modules/workflow/entities/workflow.entity.ts`, `workflow-version.entity.ts`)
- navigationMenuItem (`engine/metadata-modules/navigation-menu-item/entities/navigation-menu-item.entity.ts`). This is where favourites live; there is no `favorite` object.
- file (`engine/core-modules/file/entities/file.entity.ts:31`)

Upgrade command `1-21-...-migrate-messaging-infrastructure-to-metadata.command.ts` moved the messaging infrastructure out of the workspace schema.

`accessGroup` and `recordShare` are "permission storage objects". They are being removed from the standard set (`engine/permissions/utils/temporary-exclude-permission-storage-object.util.ts:4-10`), and their SQL lives in Enterprise files, for example `engine/permissions/permission-table/utils/build-create-permission-tables-statements.util.ts` (Enterprise file, not read).

## 1. Node's own use of workspace records (outside engine/api)

Method: a grep for `workspaceOrmManager` / `WorkspaceOrmManager` / `executeInWorkspaceContext` / `WorkspaceRepository<`. It found 179 non-test, non-Enterprise files outside `engine/api/`. In each of them, the first argument of `getRepository*(...)` was extracted, whether a string literal or a `*WorkspaceEntity` class.

The API in this release is `workspaceOrmManager.executeInWorkspaceContext(fn, authContext)` with `getRepository` / `getRepositoryWithoutPermissionChecks('<object>')` (`engine/twenty-orm/workspace-orm.manager.ts:44-61`).

### 1.1 workspaceMember: on the sign-in and per-request path

| when | where | read/write | what for |
|---|---|---|---|
| Every authenticated request (ACCESS token or session) | `engine/core-modules/auth/strategies/jwt.auth.strategy.ts:187-206` (`validateAccessToken`) | read, through cache `flatWorkspaceMemberMaps` | `idByUserId[user.id]` → member. Missing → `AuthException FORBIDDEN "User is not a member of the workspace"`. Skipped only while `activationStatus` is PENDING_CREATION / ONGOING_CREATION (`:180-185`). |
| Every request with an APPLICATION token that has a user | `jwt.auth.strategy.ts:397-420` (`validateApplicationToken`) | read, through the cache | Same check, but a member with `deletedAt` set is also rejected (`:409-411`) |
| Issuing an ACCESS or PLAYGROUND token (sign-in via `getAuthTokensFromLoginToken`, `renewToken`, impersonation) | `engine/core-modules/auth/token/services/access-token.service.ts:82-106` (`resolveTokenSubject`, called from `generateAccessToken` at `:128` and `generatePlaygroundToken` at `:166`); callers `auth/services/auth.service.ts:435,481`, `auth/token/services/renew-token.service.ts:120` | read, **direct SQL** (`findOne where userId`), not cached | Fills the `workspaceMemberId` claim. If no row exists in a provisioned workspace, it throws FORBIDDEN, so **sign-in fails**. |
| Building the cache | `engine/core-modules/user/services/workspace-flat-workspace-member-map-cache.service.ts:24-57` | read: `workspaceMember.find({ withDeleted: true })` plus `core.userWorkspace` rows | Builds the maps `byId`, `idByUserId`, `userWorkspaceIdByUserId`, `idByUserWorkspaceId` (`user/utils/build-flat-workspace-member-maps.util.ts:15-56`). Declared `localDataOnly: true` (`:24-27`), so every process recomputes it from the table itself. |
| `currentUser` (front boot) | `engine/core-modules/user/user.resolver.ts:250-295` (`workspaceMember`), `:297-366` (`workspaceMembers`), `:368-387` (`deletedWorkspaceMembers`); `user/services/user.service.ts:100-126,128-152,237-257` | read, direct SQL | The current member and the full member list |
| Other readers of the cached map | `engine/subscriptions/object-record-event/object-record-event-publisher.ts:120-127`, `engine/permissions/role-permissions.service.ts:116-127`, `engine/core-modules/user-workspace/services/user-workspace-auth-context.service.ts:49-61,113-120`, `engine/core-modules/tool-provider/utils/build-required-tool-auth-context.util.ts:28-58`, `engine/core-modules/logic-function/logic-function-executor/logic-function-executor.service.ts:505-510`, `engine/api/mcp/services/mcp-protocol.service.ts:150-156`, `engine/dataloaders/dataloader.service.ts:1159-1196`, AI chat services, `engine/permissions/internal/rls/utils/resolve-rls-workspace-member.util.ts:13-22` | read | Resolving user ↔ member for live updates, permissions, jobs, tools, MCP and row-level security |

### 1.2 workspaceMember: written by Node

| when | where | write |
|---|---|---|
| Workspace activation | `engine/core-modules/workspace/services/workspace.service.ts:745` → `user-workspace/user-workspace.service.ts:161-216` | `insert` of the creator's member (`:191`): name, colorScheme, uiScale, openRecordIn, userId, userEmail, avatarUrl, locale. Then it asserts that exactly one row exists for that userId (`:210-213`). |
| Invitation accepted, invited sign-in, SSO join, approved-domain join | `user-workspace.service.ts:218-260` (`addUserToWorkspaceIfUserNotInWorkspace`); callers `auth/services/auth.service.ts:201` (`validateLoginWithPasswordAndJoinWorkspaceIfInvited`), `:240` (`joinWorkspaceIfInvited`), `auth/services/sign-in-up.service.ts:350` | Same insert. Then an explicit `invalidateAndRecompute(['flatWorkspaceMemberMaps'])` (`:254-256`) |
| Member edits own settings | `user/user.resolver.ts:560-655` (`updateWorkspaceMemberSettings`, `/metadata`) | `save` (`:635`) |
| User email change | `user/jobs/update-workspace-member-email.job.ts:40-44` (queue job) | `update({userId},{userEmail})` |
| Member removed | `user/services/user.service.ts:337-445` | `delete({userId})` (`:426`) plus explicit invalidation (`:436`). It first loads all members. If exactly one member exists, it suspends and **deletes the workspace** instead (`:356-361`). |
| Inviting, approved domains | `workspace-invitation/workspace-invitation.resolver.ts:101-112,172-183`, `approved-access-domain/approved-access-domain.resolver.ts:63-74` | read, `findOneOrFail` of the caller's member; throws if missing |

Other readers of workspaceMember: `auth/services/create-connected-account.service.ts:54` (connecting a mailbox), `metadata-modules/ai/ai-agent-execution/services/agent-actor-context.service.ts:119,173`, `metadata-modules/view/services/view-query-params.service.ts:161`, `modules/workflow/workflow-executor/workflow-actions/mail-sender/email-workflow-action.base.ts:159`, `modules/workflow/workflow-executor/services/workflow-execution-context.service.ts:204`, `core-modules/record-export/services/record-export.workspace-service.ts:552`, `modules/contact-creation-manager/services/create-company-and-contact.service.ts:71,195`, `modules/timeline/services/timeline-activity.service.ts:506`, and the messaging and calendar import and blocklist services.

### 1.3 Other objects, grouped by module

| object(s) | module / file | moment | R/W | purpose |
|---|---|---|---|---|
| person, company | `modules/contact-creation-manager/services/create-company-and-contact.service.ts:51,167`, `create-person.service.ts:27-34`, `create-company.service.ts:60,155` | Queue jobs during message and calendar import | R+W | Creates contacts from email or calendar participants |
| message, messageThread, messageParticipant, messageChannelMessageAssociation(+MessageFolder), attachment | `modules/messaging/message-import-manager/*` (18 files), `message-cleaner/*`, `message-participant-manager/*`, `message-outbound-manager/*` | Cron and queue jobs (mail sync), sending | R+W | Mail import, cleanup, participant matching, outbound mail |
| calendarEvent, calendarChannelEventAssociation, calendarEventParticipant | `modules/calendar/calendar-event-import-manager/*`, `calendar-event-cleaner/*`, `calendar-event-participant-manager/*` | Cron and queue jobs (calendar sync) | R+W | Calendar import and cleanup |
| blocklist | `modules/blocklist/repositories/blocklist.repository.ts:26,52,121`; used by `messaging-messages-import.service.ts:165` and `calendar-events-import.service.ts:110` | Each import run | R | Drops blocked senders. Blocklist rows written by another store are never seen. |
| message, attachment, messageChannelMessageAssociation(+Folder), messageParticipant | `engine/metadata-modules/message-channel/services/application-message-{ingestion,send,send-attachments,read,folders}.service.ts`, `application-thread-latest-messages.service.ts:29,45` | `/metadata` mutations used by apps | R+W | App-driven mail ingestion and sending |
| messageThread, messageParticipant, calendarEvent, callRecording, person | `core-modules/messaging/services/timeline-messaging.service.ts:82-763`, `core-modules/calendar/timeline-calendar-event.service.ts:68-421`, `core-modules/related-person-ids/services/related-person-ids.service.ts` | `/graphql` core timeline queries | R | Email and calendar timeline on record pages |
| timelineActivity (+ workspaceMember, noteTarget/taskTarget lookups) | `modules/timeline/jobs/upsert-timeline-activity-from-internal-event.job.ts:19-28` → `timeline/services/timeline-activity.service.ts`, `timeline/repositories/timeline-activity.repository.ts:100,143,195` | Queue job fed by **record events** (section 5) | W | The activity feed on every record |
| noteTarget, taskTarget | `modules/note/query-hooks/note-post-query-hook.service.ts:30,54`, `modules/task/query-hooks/task-post-query-hook.service.ts:30,54` | Post-hooks of note/task delete and restore (record path) | W | Cascades soft-delete and restore to targets |
| workflowRun | `modules/workflow/workflow-runner/workflow-run/workflow-run.workspace-service.ts:44-595`, `workflow-run-queue/*` (enqueue, throttling, stale runs, clean cron), `workflow-executor/services/workflow-run-inbox-sender.workspace-service.ts:38`, `workflow-deletion/...cleanup.workspace-service.ts:49` | Workflow worker jobs, crons | R+W | Run state. Workflow definitions are core rows (section 0). |
| any object (generic) | Workflow record actions `modules/workflow/workflow-executor/workflow-actions/record-crud/*.workflow-action.ts`, AI tools `engine/core-modules/tool-provider/services/tool-executor.service.ts`, `engine/core-modules/pending-wake-up/services/pending-wake-up-resolver.service.ts`, `engine/metadata-modules/ai/ai-front-component/ai-front-component.service.ts` → `engine/core-modules/record-crud/services/*` → `Common*QueryRunnerService` | Workflow steps, AI chat tools, MCP (doc 01) | R+W | Node's own record CRUD. It writes to Postgres. |
| dashboard | Prefill (section 4); `engine/metadata-modules/page-layout/services/page-layout.service.ts:555-580` (deletes dashboards with a page layout); `modules/dashboard-sync/services/dashboard-sync.service.ts:45-126`; `modules/dashboard/services/dashboard-duplication.service.ts:62` (`/metadata` `duplicateDashboard`, REST `/rest/dashboards/:id/duplicate`); dashboard AI tools | Metadata changes, user actions | R+W | A dashboard record points to a core pageLayout |
| agentChatThread, agentChatThreadParticipant, agentChatThreadTarget, agentTurn, agentMessage, agentMessagePart | `engine/metadata-modules/ai/ai-chat/services/*` (10 call sites), `ai-history/repositories/agent-history-repository.ts:51-105` | Every AI-chat interaction on `/metadata` | R+W | Chat history is stored as workspace records |
| messageCampaign, messageList, messageListMember, campaignDelivery, messageSuppression, message, person, shortLink | `modules/emailing/services/*` (14 files), `core-modules/short-link/services/short-link.service.ts:28,64`, `core-modules/emailing-domain/services/emailing-domain.service.ts:173,181` | `/metadata` emailing mutations, delivery jobs, `/emailing/c/:token` tracking | R+W | Campaigns |
| callRecording | `modules/call-recording/services/call-recording.service.ts:33` | `/metadata` call-recording resolver | R+W | Call recordings |
| person, opportunity, messageParticipant, calendarEventParticipant, message | `modules/match-participant/participant-target-reconciliation.service.ts:130-401` | Queue jobs, person listener | R+W | Links participants to people and records |
| any object with soft-deleted rows | `engine/trash-cleanup/services/trash-cleanup.service.ts:91-133` | Cron `10 0 * * *` (`trash-cleanup/constants/trash-cleanup-cron-pattern.constant.ts:1`) | W (delete) | Purges the trash |
| any object | `engine/core-modules/workspace-data-export/services/workspace-data-export-part-writer.service.ts:134-143` | Admin-panel workspace export job | R | Full data dump |
| any object | `engine/core-modules/search/services/search.service.ts:113,302-304` | `/graphql` `search` | R | Full-text search on `searchVector` |
| any object | `engine/metadata-modules/navigation-menu-item/services/navigation-menu-item-record-identifier.service.ts:31-141` | `/metadata` `navigationMenuItems.targetRecordIdentifier`; metadata SSE enrichment (`engine/subscriptions/metadata-event/metadata-event-publisher.ts:280-302`) | R | Label and image of a favourited record |
| any object (related records) | `object-record-event-publisher.ts:255-` (`enrichEventBatchWithNestedRelations`) | Each record event with a live subscriber | R | Nested relations in live-update payloads |
| any object | `engine/workspace-event-emitter/services/database-event-trigger-condition.service.ts` | Logic-function and agent DB-event trigger jobs | R | Evaluates trigger conditions |
| position field of any object | `engine/core-modules/record-position/services/record-position.service.ts:63-80` | Record create (engine/api), dashboards, workflow runs | R | Next `position` |
| person (avatar), workflowVersion, workflow, agent*, workflowAutomatedTrigger, ... | `database/commands/upgrade-version-command/*` | `upgrade` command | R+W | Data migrations. With empty tables they have nothing to do (inference). |

Favourites: navigationMenuItem is a core row. Node reads the target record only to label it (row "any object" via navigationMenuItem above).

Connected accounts, message channels and calendar channels: core rows. Connecting an account (`auth/services/google-apis.service.ts`, `microsoft-apis.service.ts`, `create-message-channel.service.ts`, `create-calendar-channel.service.ts`) writes core entities. `create-connected-account.service.ts:54` reads the caller's workspaceMember.

## 2. Record-derived answers on non-record endpoints

With empty or foreign tables these return a plausible answer that is wrong, not an error, unless noted.

| endpoint | resolver (file) | reads | with no records |
|---|---|---|---|
| `/metadata` | `currentUser.workspaceMember` (`user/user.resolver.ts:250-295`) | workspaceMember | `null`. The front then has no `currentWorkspaceMember` (`twenty-front/src/modules/metadata-store/effect-components/UserMetadataProviderInitialEffect.tsx:149-161`). |
| `/metadata` | `currentUser.workspaceMembers`, `deletedWorkspaceMembers` (`user.resolver.ts:297-387`) | workspaceMember | `[]`: an empty member list (settings, assignee pickers) |
| `/metadata` | `navigationMenuItems { targetRecordIdentifier }` (`navigation-menu-item/navigation-menu-item.resolver.ts:202-223`) | target record of each record favourite | `null`. The front drops such items silently (`twenty-front/src/modules/navigation-menu-item/common/utils/filterAndSortNavigationMenuItems.ts:76-81`). |
| `/metadata` | `barChartData`, `lineChartData`, `pieChartData` (`modules/dashboard/chart-data/resolvers/{bar,line,pie}-chart-data.resolver.ts:37/37/36`) | `CommonGroupByQueryRunnerService` over any object (`modules/dashboard/chart-data/services/chart-data-query.service.ts:18`), plus relation labels (`chart-relation-label.service.ts`) | Empty charts |
| `/metadata` (subscription) | `exportRecords` (`core-modules/record-export/record-export.resolver.ts:44-50`) | `CommonFindManyQueryRunnerService` (`record-export/services/record-export-query.service.ts:6,26`) | An empty CSV, served at `/file/record-export/:id` |
| `/metadata` | AI chat: `agent-chat.resolver`, `agent-chat-history.resolver`, `agent-chat-channel.resolver`, `agent-inbox*.resolver`, `agent-chat-thread-participant.resolver`, `workspace-setup-chat.resolver` (all `@MetadataResolver`, `engine/metadata-modules/ai/ai-chat/resolvers/`) | agentChatThread, agentMessage, ... | Threads and history that Node wrote itself. Node wrote them to Postgres, so a record API backed by another store will not show them. |
| `/metadata` | Application messaging: `application-message-{read,send,folders,ingestion}.resolver.ts` (`engine/metadata-modules/message-channel/resolvers/`) | message, messageChannelMessageAssociation, ... | Empty or stale mail data |
| `/metadata` | Emailing: `emailing-send.resolver.ts`, `message-list.resolver.ts`, `message-suppression.resolver.ts` (`modules/emailing/resolvers/`) | campaigns, lists, person | Empty audiences and statistics |
| `/metadata` | `call-recording.resolver.ts`, `channel-sync.resolver.ts`, `calendar-channel.resolver.ts` (via `calendar-channel-sync-status.service.ts`) | callRecording, channel association tables | Stale |
| `/metadata` + REST | `duplicateDashboard` (`modules/dashboard/resolvers/dashboard.resolver.ts:34`), `POST /rest/dashboards/:id/duplicate` (`modules/dashboard/controllers/dashboard.controller.ts:32`) | dashboard | Not found (an error) |
| `/graphql` core | `search` (`core-modules/search/search.resolver.ts:23,55`) | every searchable object | Empty results. This is the command-menu search. |
| `/graphql` core | `getTimelineThreadsFrom{ObjectRecord,PersonId,CompanyId,OpportunityId}`, `getTimelineThreadChannelsFromObjectRecord`, `getMessageThreadChannel`, `searchTimelineThreads` (`core-modules/messaging/timeline-messaging.resolver.ts:146-299`) | messageThread, messageParticipant, person | Empty email tab |
| `/graphql` core | `getTimelineCalendarEventsFrom{ObjectRecord,PersonId,CompanyId,OpportunityId}`, `searchTimelineCalendarEvents` (`core-modules/calendar/timeline-calendar-event.resolver.ts:115-210`) | calendarEvent, callRecording, person | Empty calendar tab |
| `/graphql` core | `coreWorkflowRunInsights` (`core-modules/workflow/resolvers/core-workflow.resolver.ts:282-310`), `CoreWorkflowConnection.runSummaries` (`core-workflow-connection.resolver.ts:15`) | workflowRun | Zero or stale run statistics |
| `/graphql` core | `stopWorkflowRun`, `retryWorkflowRun` (`workflow-trigger.resolver.ts:52-75`), `updateWorkflowRunStep`, `submitFormStep` (`workflow-version-step.resolver.ts:145-218`) | workflowRun | Not found (an error) (inference) |

These were checked and are **not** record-derived:

- `currentWorkspace.workspaceMembersCount` counts `core.userWorkspace` (`core-modules/workspace/workspace.resolver.ts:448-453`).
- `onboardingStatus` reads `core.workspace` and userVars, the core key-value pairs (`core-modules/onboarding/onboarding.service.ts:126-157`).
- `minimalMetadata`, `myConnectedAccounts` and `applications` do not appear among the files that use the workspace ORM.

## 3. Frontend boot (signed-in user, workspace origin)

The provider order is `twenty-front/src/modules/app/components/WorkspaceAppProviders.tsx:47-113` inside `SharedAppProviders.tsx:11-21`. `ApolloProvider` targets `/metadata` (`twenty-front/src/modules/apollo/components/ApolloProvider.tsx:14`). The "core" client targets `/graphql` (`twenty-front/src/modules/apollo/hooks/useApolloFactory.ts:52`).

| # | request | endpoint | file | touches workspace records? |
|---|---|---|---|---|
| 0 | Sign-in sequence `signIn` → `loadCurrentUser` → `getAuthTokensFromLoginToken` (doc 01 §3) | `/metadata` | `twenty-front/src/modules/auth/hooks/useAuth.ts` | **Yes.** Token issue reads `workspaceMember` by SQL (§1.1), and the request fails if no row exists. |
| 1 | Client config, from the `<script id="twenty-client-config">` injected in the HTML, or `GET /client-config` | HTML / `/client-config` | `client-config/components/ClientConfigProviderEffect.tsx`, `client-config/utils/getInitialClientConfig.ts:8-30` | No |
| 2 | `query GetCurrentUser { currentUser { ...UserQueryFragment } }` | `/metadata` | `metadata-store/effect-components/UserMetadataProviderInitialEffect.tsx:73-79`; `users/graphql/queries/getCurrentUser.ts`; fragment `users/graphql/fragments/userQueryFragment.ts` | **Yes**: `workspaceMember`, `workspaceMembers` and `deletedWorkspaceMembers` read records. The rest (`currentWorkspace`, `currentUserWorkspace` permissions, `availableWorkspaces`, `onboardingStatus`, `userVars`, billing) is core. The request itself also passes the per-request member check (§1.1). |
| 3 | `query FindMinimalMetadata` (object list, views, collection hashes), after the current user has loaded | `/metadata` | `metadata-store/effect-components/MinimalMetadataLoadEffect.tsx:46-54`; `metadata-store/graphql/queries/findMinimalMetadata.ts` | No (core metadata) |
| 4 | Stale collections only: `ObjectMetadataItems`, `FindAllViews`, `FindFieldsWidgetViews`, `FindTableWidgetViews`, `FindAllRecordPageLayouts`, `FindAllRecordFormPageLayouts`, `FindManyLogicFunctions`, `FindManyNavigationMenuItems`, `FindManyCommandMenuItems`, `FindManyFrontComponents` | `/metadata` | `metadata-store/hooks/useLoadStaleMetadataEntities.ts:80-241` | Only `FindManyNavigationMenuItems`, through `targetRecordIdentifier` (`navigation-menu-item/common/graphql/fragments/navigationMenuItemQueryFragment.ts:9-13`) |
| 5 | `FindManyApplications` | `/metadata` | `applications/components/ApplicationsLoadEffect.tsx:63-66` | No |
| 6 | `query MyConnectedAccounts` | `/metadata` | `accounts/components/MyConnectedAccountsLoadEffect.tsx:17-23`; `settings/accounts/graphql/queries/getMyConnectedAccounts.ts` | No (core) |
| 7 | SSE `onEventSubscription(eventStreamId)` and `addQueryToEventStream` / `removeQueryFromEventStream` | `/metadata` | `sse-db-event/components/SSEProvider.tsx:16-21`, `SSEClientEffect.tsx` | The subscribe call checks the member. Its payloads are record events (§5). |
| 8 | Inbox and AI chat: `GetAgentChatChannels`, `GetAgentChatChannelThreadIds` (`/metadata`), then a **record** `findMany` on `agentChatThread` through the core client | `/metadata` and `/graphql` | `inbox/components/InboxEffects.tsx:14-16`, `inbox/hooks/useLoadInboxThreadList.ts:99-100`, `ai/hooks/useFetchAiChatThreadsPage.ts:35,90-92` | **Yes.** It reads Node-written agentChatThread rows through the record API. The effects are gated by permission and feature flag (inference from the hooks they import). |
| 9 | First page: object index or record show. Record `findMany` / `findOne` / groupBy and aggregates on `/graphql`, labelled from views in the metadata store | `/graphql` | object-record hooks | Yes (served by the record service) |

The front does not need records for the first render beyond rows 0, 2 and 9. Whether any boot gate waits on the SSE stream was not traced (see Not determined).

## 4. Workspace creation and invitation

Sign-up (`auth/services/sign-in-up.service.ts:692` `signUpOnNewWorkspace`) creates `core.workspace` in `PENDING_CREATION`. The `activateWorkspace` mutation (`core-modules/workspace/workspace.resolver.ts:159`) then runs `WorkspaceService.activateWorkspace` (`core-modules/workspace/services/workspace.service.ts:687-783`) in this order:

1. `workspaceManagerService.init` (`:735`; `engine/workspace-manager/workspace-manager.service.ts:38-95`):
   - creates the Postgres schema (`createWorkspaceDBSchema`, `:47-48`) and stores `databaseSchema` on the workspace;
   - creates the standard application, then synchronizes it (`:62-70`): all standard object and field metadata, views, page layouts, navigation menu items and so on, which are **core metadata**, plus the workspace tables (inference: tables are created by the migration runner during the sync);
   - creates roles (`:85-94`).
2. Default feature flags (`:740-743`).
3. `createWorkspaceMember(workspace.id, user)` (`:745`): **one workspaceMember row** (§1.2).
4. `prefillCreatedWorkspaceRecords` (`:747`, body `:1473-1546`). These are raw `INSERT`s through `coreDataSource` query builders into `<schema>.<table>`, inside one transaction. They bypass the workspace repository, so no record events are emitted (inference from the code path):
   - `prefillCompanies` → `<schema>.company` (`standard-objects-prefill-data/utils/prefill-companies.util.ts:108-129`);
   - `prefillPeople` → `<schema>.person` (`prefill-people.util.ts:23-43`);
   - `prefillWorkflows` → `core.workflow` / `core.workflowVersion` (`prefill-workflows.util.ts:150-154,712-725`); these are core rows, not records;
   - `prefillOpportunities` → reads `SELECT id FROM <schema>.workspaceMember LIMIT 1` for the owner, then inserts `<schema>.opportunity` (`prefill-opportunities.util.ts:36-48`);
   - `prefillDashboards` → `<schema>.dashboard`, id `MY_FIRST_DASHBOARD_ID`, linked to the core page layout `myFirstDashboard` (`prefill-dashboards.util.ts:25-70`);
   - then `prefillWorkflowCommandMenuItems` (core metadata, non-critical, `:1532-1546`).
5. Upgrade-state initialization and the pre-installed apps enqueue (`:752-756`).

**Prefill is not switchable.** It is called unconditionally (`workspace.service.ts:747`). The only related config variable, `SIGN_IN_PREFILLED` (`core-modules/twenty-config/config-variables.ts:90-95`), prefills the login form, not data.

**Standard views are metadata** (core `view*` entities, synchronized in step 1), not records.

Invitation acceptance and joining an existing workspace insert one workspaceMember row through `addUserToWorkspaceIfUserNotInWorkspace` (§1.2), after creating `core.userWorkspace` within the billing seat limit (`user-workspace.service.ts:233-251`).

**Minimum set of records Node inserts and later expects to find:** one `workspaceMember` per `userWorkspace`.

- It is expected at token issue (`access-token.service.ts:82-106`), on every request (`jwt.auth.strategy.ts:187-206`), in `currentUser`, by invitations and approved domains (`findOneOrFail`), and when removing a member (`user.service.ts:337-445`).
- Prefilled company, person, opportunity and dashboard rows are inserted, but nothing in Node depends on them afterwards. Nothing was found that reads them back by id, except dashboard sync and deletion keyed by `pageLayoutId` (`page-layout.service.ts:555-580`).

## 5. Record events as an input

**Mechanism.** Record events are emitted only by Node's `WorkspaceRepository` write methods (`engine/twenty-orm/repository/workspace-repository.ts:1286,1417,1718,1841-1874`). They go through `WorkspaceEventEmitter.emitDatabaseBatchEvent` (`engine/workspace-event-emitter/workspace-event-emitter.ts:42-70`), which uses Nest's in-process `EventEmitter2` (`:2,40,70`). There is no Redis or queue entry point. A write made by another process produces **no** event, and nothing can inject one.

**Consumers, and what goes stale if the write happens elsewhere:**

| consumer | file | effect lost |
|---|---|---|
| Member cache invalidation | `core-modules/user/services/global-workspace-member.listener.ts:27-47` | `flatWorkspaceMemberMaps` is recomputed only on workspaceMember events or the explicit calls in §1.2. A member written elsewhere stays invisible to the JWT check (new member → FORBIDDEN) and a removed member keeps passing, until something else invalidates the key. There is no TTL-based recompute other than `CACHE_STORAGE_TTL` (7d) expiry of the Redis hash, and the key is `localDataOnly` (inference on the expiry). |
| Locale sync to core | `global-workspace-member.listener.ts:49-80` | `core.userWorkspace.locale` (used in emails) diverges |
| Avatar file cleanup | `modules/workspace-member/listeners/workspace-member-avatar-file-deletion.listener.ts:26-38` | Orphaned `core.file` |
| Participant ↔ member matching | `modules/{messaging,calendar}/...-participant-workspace-member.listener.ts` | Participants not linked |
| Seat billing; access groups | `core-modules/billing/listeners/billing-workspace-member.listener.ts:30-32`, `permissions/internal/access-group/listeners/access-group-sync.listener.ts:100-136` | Enterprise files, not read |
| Live updates, timeline, webhooks, triggers, audit (all objects) | `engine/api/graphql/workspace-query-runner/listeners/entity-events-to-db.listener.ts:95-162` | Live update publish (`:125`), webhooks (`:126`), logic-function DB triggers (`:127`), agent DB triggers (`:128`), timelineActivity creation through the `UpsertTimelineActivityFromInternalEvent` queue job (`:131-145`), and the audit event log (`:147-158`) |
| Workflow DB-event triggers | `modules/workflow/workflow-trigger/automated-trigger/listeners/workflow-database-event-trigger.listener.ts:76-136` | Workflows on record created/updated/deleted never start |
| Workflow "wait" wake-ups | `core-modules/pending-wake-up/listeners/pending-wake-up-database-event.listener.ts:18-39` | Waiting runs never resume |
| Favourites of deleted records | `metadata-modules/navigation-menu-item/listeners/navigation-menu-item-deletion.listener.ts:23-37` | Dangling navigation items. The front hides them (§2). |
| Files of destroyed records | `core-modules/file/files-field/listeners/files-field-deletion.listener.ts:36` | Orphaned `core.file` rows and blobs |
| Person ↔ mail/calendar participants | `modules/messaging/message-participant-manager/listeners/message-participant-person.listener.ts:41,73,210`, `modules/calendar/calendar-event-participant-manager/listeners/calendar-event-participant-person.listener.ts:30,65,103`, `modules/match-participant/listeners/participant-target-person.listener.ts:25` | New or changed people are not matched to emails or events |
| Blocklist effects | `modules/{messaging,calendar}/blocklist-manager/listeners/*-blocklist.listener.ts:32,48,64` | Already-imported mail and events from blocked addresses are not removed |
| Message and event cleanup | `messaging-message-cleaner-message.listener.ts:21`, `calendar-event-cleaner-calendar-event.listener.ts:21` | Orphan threads and associations |
| AI chat lifecycle | `metadata-modules/ai/ai-chat/listeners/agent-chat-thread-lifecycle.listener.ts:20` | n/a for business objects |

No record counter in core fed by events was found. The front's boot does not wait on the event stream (inference: the SSE effects sit beside, not above, `<Outlet />` in `WorkspaceAppProviders.tsx:59-105`).

**Live-update wire format (if another service wants to publish):**

- Pub/sub client: `graphql-redis-subscriptions` `RedisPubSub` on duplicated ioredis connections (`core-modules/redis-client/redis-client.service.ts:55-66`). Payloads are JSON (inference: library default serializer).
- Channel: `EVENT_STREAM_CHANNEL:<workspaceId>:<eventStreamChannelId>` (`engine/subscriptions/subscription.service.ts:24-32,85-100`; enum `SubscriptionChannel` with `EVENT_STREAM_CHANNEL`, `WORKSPACE_EVENTS_CHANNEL`, `AGENT_CHAT_CHANNEL`, `LOGIC_FUNCTION_LOGS_CHANNEL`).
  - `eventStreamChannelId = uuidv5(eventStreamId, '6ba7b810-9dad-11d1-80b4-00c04fd430c8')` (`engine/subscriptions/utils/get-channel-id-from-event-stream-id.ts:3-7`).
  - Whether `REDIS_CACHE_PREFIX` applies to the channel was not checked (see Not determined).
- Payload `EventStreamPayload` (`engine/subscriptions/types/event-stream-payload.type.ts:5-12`): `{ objectRecordEventsWithQueryIds: [{ queryIds: string[], objectRecordEvent }], metadataEvents: [], queueJobEvents?: [] }`.
  - `objectRecordEvent` = `ObjectRecordEvent & { action: 'created'|'updated'|'deleted'|'destroyed'|'restored'|'upserted', objectNameSingular }` (`engine/subscriptions/types/object-record-subscription-event.type.ts:5-8`; `engine/api/graphql/graphql-query-runner/enums/database-event-action.ts`).
  - Base event: `{ recordId, userId?, userWorkspaceId?, workspaceMemberId?, properties: { updatedFields?, before?, after?, diff? } }` (`twenty-shared/src/database-events/object-record.base.event.ts:3-16`). Update events carry all four properties; create events carry `after` only.
- Stream registry: each subscriber is in cache namespace `engine:subscriptions` (`core-modules/cache-storage/types/cache-storage-namespace.enum.ts:15`).
  - Key `eventStream:<workspaceId>:<channelId>` holds `EventStreamData {authContext, workspaceId, queries: Record<queryId, RecordGqlOperationSignature|MetadataGqlOperationSignature>, createdAt}` (`engine/subscriptions/types/event-stream-data.type.ts:12-17`; `engine/subscriptions/event-stream.service.ts:314-319`).
  - Set `workspace:<workspaceId>:activeStreams` (`:321-323`, `setMembers` at `:125-130`). Plus a sorted set used for metrics (`:263-285`).
  - TTL is 30 min (`engine/subscriptions/constants/event-stream-ttl.constant.ts`).
- Node publishes per stream, only to streams that have a query on that object (`object-record-event-publisher.ts:94-112,158-168`).
  - It filters events by the subscriber's read permission through `recordEventPermissionsReadService.filterReadableEvents` (`:185-189`; `engine/permissions/record-event-permissions-read.service.ts`, Enterprise file, not read).
  - It matches query filters (`getMatchingObjectRecordQueryIds`, `:200-205`) and enriches nested relations by reading records (`:219-232,255-`).
  - A publisher that skips the permission filter would leak rows to subscribers.

## 6. File URLs

**Producing the URL on read.**

- FILES fields: `FilesFieldQueryResultGetterHandler` (`engine/api/common/common-result-getters/handlers/field-handlers/files-field-query-result-getter.handler.ts:30-52`) adds `url` to each `{fileId, ...}` element through `FileUrlService.signFileByIdUrl({fileId, workspaceId, fileFolder: 'files-field'})`.
- Workspace-member avatars: `.../workspace-member-query-result-getter.handler.ts:17-33` (folder `CorePicture`).
- Search image identifiers: `search.service.ts:638-700`.
- Attachments: the `attachment` object has a FILES field `file` (`modules/attachment/standard-objects/attachment.workspace-entity.ts:20`) plus a legacy `fullPath` (`:22`).

**Token** (`engine/core-modules/file/file-url/file-url.service.ts:190-213`):

- The payload is `{workspaceId, fileId, sub: workspaceId, type: 'FILE'}`, signed by `JwtWrapperService.signAsyncOrThrow`. That means ES256 with a `kid`, using the current `core.signingKey` private key, which is stored encrypted with `ENCRYPTION_KEY` (doc 01 §3).
- Lifetime is `FILE_TOKEN_EXPIRES_IN`, default 1d (doc 01).
- The URL is `${SERVER_URL}/file/<fileFolder>/<fileId>?token=<jwt>`.

**Route `GET /file/:fileFolder/:id`** (`core-modules/file/controllers/file.controller.ts:240-`, guard `FileByIdGuard`, `core-modules/file/guards/file-by-id.guard.ts:11-27`):

1. `fileFolder` must be one of `SUPPORTED_FILE_FOLDERS`: core-picture, files-field, workflow, agent-chat, email-attachment, email-image, app-tarball, dpa, workspace-data-export.
2. `?token` must verify (`jwtWrapperService.verifyJwtToken`). Expiry is ignored for folders whose config has `ignoreExpirationToken: true`, including `CorePicture` (`file/interfaces/file-folder.interface.ts:29-105`).
3. `payload.fileId` must equal `:id`.
4. The workspace must not be suspended, except for core-picture and workspace-data-export (`file-url.service.ts:101-133,171-188`).
5. The service then loads the **core** `file` row by `id`, `path LIKE '<folder>/%'` and status UPLOADED/REMOTE (`core-modules/file/services/file.service.ts:217-233`). It also loads its application (`:251-265`) and streams the file or redirects to a presigned URL.

The record holds only the `fileId`. The bytes and the `core.file` row belong to Node. Uploads create the `core.file` row (`core-modules/file/files-field/services/files-field.service.ts:60`).

**What a separate service needs** to hand out URLs Node's route accepts:

- A JWT that `verifyJwtToken` accepts, with `type`, `workspaceId` and `fileId` claims.
- Either the ES256 private key of a non-revoked `core.signingKey` row (decrypt `enc:v2` with `ENCRYPTION_KEY`), or (inference, per doc 01) a legacy HS256 token without `kid`, keyed `sha256_hex(APP_SECRET + workspaceId + 'FILE')`.
- The `core.file` row must exist, so files must still be uploaded through Node.

**Can the URL point elsewhere?** The front uses the `url` string it receives as is (inference: not traced in twenty-front).

- Server side, `FileUrlService.resolveSignedFileUrl` accepts only URLs starting with `${SERVER_URL}/file/` (`file-url.service.ts:135-160`). That method is used when Node parses a signed URL back, for example in rich-text handling (`rich-text-field-query-result-getter.handler.ts` imports the signer).
- A URL on another prefix therefore works for display, but would not round-trip through Node code that resolves signed URLs (inference on the exact call sites).

## Objects Node must be able to read

Only objects with evidence above. "Read on which path" lists the paths that break or go wrong when Node cannot see the rows.

| object | why | read on which path | written by Node when |
|---|---|---|---|
| workspaceMember | Identity of a user inside the workspace: token claims, per-request membership, current user, permission and RLS contexts, live-update routing | Token issue (sign-in, renew, impersonation) `access-token.service.ts:82-106`; every request `jwt.auth.strategy.ts:187-206,397-420` via `flatWorkspaceMemberMaps` (built from the table, `workspace-flat-workspace-member-map-cache.service.ts:35-57`); `currentUser` `user.resolver.ts:250-387`; invitations and approved domains; member removal; contact creation; email workflow action; connected-account creation | Workspace activation; invitation, SSO or domain join; `updateWorkspaceMemberSettings`; email change job; member removal (delete) |
| agentChatThread, agentChatThreadParticipant, agentChatThreadTarget, agentTurn, agentMessage, agentMessagePart | AI chat history is stored as records | All `/metadata` AI-chat resolvers (`metadata-modules/ai/ai-chat/resolvers/*`) | Every chat interaction |
| workflowRun | Run state of the workflow engine | Workflow worker jobs and crons; `coreWorkflowRunInsights`, `runSummaries`, `stopWorkflowRun`, `retryWorkflowRun`, `submitFormStep` | Every workflow run |
| timelineActivity | Activity feed | `timeline-activity.repository.ts:100,143,195` (upsert reads its existing rows) | On every record event (queue job) |
| message, messageThread, messageParticipant, messageChannelMessageAssociation, messageChannelMessageAssociationMessageFolder, messageThreadTarget | Mail sync and timeline | Import, cleaner and outbound jobs; `/graphql` timeline threads; application-message `/metadata` resolvers | Mail import (cron/queue), sending, app ingestion |
| calendarEvent, calendarChannelEventAssociation, calendarEventParticipant | Calendar sync and timeline | Import and cleaner jobs; `/graphql` timeline calendar events | Calendar import |
| callRecording | Call recordings, calendar timeline | `call-recording.service.ts:33`, `timeline-calendar-event.service.ts:421` | Call-recording resolver |
| attachment | Mail attachments | Message cleaner and import | Mail import, app message ingestion and send (`application-message-ingestion.service.ts:188`, `application-message-send-attachments.service.ts:232`) |
| blocklist | Filtering imported mail and events | `blocklist.repository.ts` used by both import services | Never by Node outside the record path |
| person, company | Contact creation dedup; participant matching; related-person timeline; campaign audiences | `create-company-and-contact.service.ts:66-99`, `create-company.service.ts:60,201`, `participant-target-reconciliation.service.ts:386`, `related-person-ids.service.ts`, emailing services | Contact creation from mail and calendar; prefill at activation |
| opportunity | Participant target reconciliation | `participant-target-reconciliation.service.ts:401` | Prefill at activation |
| noteTarget, taskTarget | Cascade of note/task delete and restore | Note/task post-query hooks (record path) | Same hooks |
| dashboard | A dashboard record is the user-facing handle of a core page layout | `page-layout.service.ts:555-580`, `dashboard-sync.service.ts`, `dashboard-duplication.service.ts:62`, dashboard AI tools | Prefill at activation; duplication; AI tools |
| messageCampaign, messageList, messageListMember, campaignDelivery, messageSuppression, shortLink | Emailing campaigns and tracking links | `modules/emailing/services/*`, `short-link.service.ts:28,64`, `/emailing/*` controllers | Campaign jobs and `/metadata` emailing mutations |
| any searchable object | Search | `/graphql` `search` | No |
| any object targeted by a record favourite | Favourite label | `/metadata` `navigationMenuItems.targetRecordIdentifier` | No |
| any object used in a chart widget | Chart data | `/metadata` `bar/line/pieChartData` | No |
| any object (export, workspace export, trash cleanup, DB-trigger conditions, live-update enrichment, record-crud for workflows, AI tools and MCP) | Generic engine features | See §1.3 | Workflow record actions, AI tools and MCP write any object; trash cleanup deletes |

## Not determined

1. Whether `REDIS_CACHE_PREFIX` (or an ioredis `keyPrefix`) is applied to pub/sub channel names. `redis-client.service.ts:55-66` was not read beyond `getPubSubClient`.
2. The exact serializer of `RedisPubSub`. The JSON default is a library behaviour, not visible here.
3. Whether the front uses the FILES `url` verbatim everywhere (previews, downloads, rich text). twenty-front was not traced for this.
4. Whether any front gate, such as `MinimalMetadataGate` or the onboarding redirects, waits on the SSE stream or on a `/graphql` record query before the first screen. Only the provider tree was read.
5. `recordEventPermissionsReadService.filterReadableEvents`, `access-group-sync.listener.ts`, `billing-workspace-member.listener.ts` and the permission-table statements for `recordShare` / `accessGroup` are Enterprise files, not read.
6. Whether the legacy HS256 fallback in `JwtWrapperService.verifyJwtToken` accepts a `FILE` token without `kid` in practice. Doc 01 states the fallback in general; it was not re-checked for FILE.
7. Whether the standard-application sync creates the workspace tables itself or leaves that to a later migration step. Its internals were not read.
8. How logic functions reach records. They receive `SERVER_URL` and an optional internal server URL as their API URL (`logic-function-executor.service.ts:589-592`). If the internal URL points at Node directly, their record calls bypass any gateway (inference).
9. The behaviour of the per-object query hooks registered for workspaceMember, workflowRun, workflowVersion, dashboard, blocklist, timelineActivity and `*.createOne/updateOne` (list from `@WorkspaceQueryHook` grep). They belong to the record path, which a replacement record service has to reproduce or drop. They were not read individually.
