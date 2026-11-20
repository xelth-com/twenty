# The schema of the reference, what its root queries answer, and more callers (WP-061)

Facts the packages after WP-060 are specified from: the GraphQL schema of the reference (Twenty v2.59.3, demo data only), what every
root query of `/metadata` answers when asked for everything, and the recorded sessions `01-navigation` and `03-record-pages` of more than
one caller. It is data: no design and no recommendation of what to build. Every number below is read by `eck/corpus/tools/build-doc11.mjs`
from a committed file, and the tables are pasted from the scripts' own output; where a sentence is my reading, it says so.

Paths are under `eck/`. The scripts (all in `corpus/tools/`, none sends a mutation: the one write of the scripts that talk to the reference is the
sign-in of a member, which `viewer-scope.mjs` and the corpus recorder also do):

| step | script | output |
|---|---|---|
| sign-in check of the candidate callers | `caller-signin-check.mjs` | `corpus/v2.59.3-callers/sign-in-check.json` |
| introspection of both endpoints, key and session | `schema-snapshot.mjs` | `contract/v2.59.3/schema/` (`metadata.json`, `graphql.json`, `*.graphql` SDL, `introspection.json`) |
| full-selection queries (offline) | `full-selection.mjs` | `contract/v2.59.3/schema/full-selection/` (`<field>.graphql`, `index.json`) |
| runs of those queries, key and session | `non-record-state.mjs` | `contract/v2.59.3/non-record-state/` (`<field>.<key\|session>.json`, `runs.json`) |
| the table of section 3 | `state-table.mjs` | `contract/v2.59.3/non-record-state/table.json`, `table.md` |
| the mutation fields grouped by resolver file (offline; reads upstream's resolvers, never an Enterprise file) | `mutation-list.mjs` | `contract/v2.59.3/schema/mutations.json`, `mutations.md` |
| recording a session as another member | `record-caller.mjs` | `corpus/v2.59.3-callers/<role>/` |
| the writes of the recorded sessions | `caller-writes.mjs` | `contract/v2.59.3/callers/writes.json` |
| the comparison of the callers | `caller-compare.mjs` | `contract/v2.59.3/callers/compare.json`, `compare.md` |
| the added column of section 3 of document 10 | `doc10-by-comparison.mjs` | `docs/upstream/10-non-record-surface-observed.md` |
| a pattern search for credentials over what is committed | `credential-scan.mjs` | (prints counts only) |

## 1. The schema (A.1)

| endpoint | asked with | introspection | types | root query fields | root mutation fields | root subscription fields |
|---|---|---|---|---|---|---|
| /metadata | key | allowed (HTTP 200) | 728 | 161 | 307 | 5 |
| /metadata | session | allowed (HTTP 200) | 728 | 161 | 307 | 5 |
| /graphql | key | allowed (HTTP 200) | 842 | 146 | 528 | 0 |
| /graphql | session | allowed (HTTP 200) | 842 | 146 | 528 | 0 |

- The standard introspection query was **allowed on both endpoints, to the key and to the session** (the answer of each is kept as read; `introspection.json` holds the counts).
- **The key's schema and the session's schema are identical** on `/metadata` (differ: false) and on `/graphql` (differ: false): compared type by type, field by field (arguments and return types), enum value by enum value (`schema-snapshot.mjs`, `diffSchemas`). So one file per endpoint is committed (`metadata.json`, `graphql.json`, from the key's answer) with an SDL rendering (`metadata.graphql`, `graphql.graphql`).
- `/metadata`: 728 types, **161 root query fields, 307 root mutation fields**, 5 subscription fields. `/graphql` (the generated record API of the workspace): 842 types, 146 root query fields, 528 root mutation fields.

## 2. The full-selection queries (A.2)

`full-selection.mjs` generated, for **every one of the 161 root query fields** of `/metadata`, a query that selects every scalar and enum leaf, follows objects and lists, takes a union or interface as `__typename` plus one inline fragment per possible type, and does not enter a type twice on one path (`schema/full-selection/<field>.graphql`; the head of each file lists the arguments, the return type and what was left out). `index.json` has, per field, the arguments (with which are required), the return type, the size of the query and the number of selected leaves.

- Needing no argument: **81**; needing at least one required argument: **80**; together 161 = 161.
- Selected leaves, summed over the 161 queries: 13133. A nested field with a required argument that had to be left out: 0 fields have one.
- **The reference refuses a query of more than 2000 fields** (`BAD_USER_INPUT: Query too complex - Too many fields requested: N - Maximum allowed fields: 2000`; the answers are in `non-record-state/currentUser.*.json` and `currentWorkspace.*.json`). 3 full selections are over it: `findWorkspaceFromInviteHash` (2081 fields by the script's count), `currentUser` (2601 fields by the script's count; the server counted 2597 in its refusal), `currentWorkspace` (2081 fields by the script's count; the server counted 2077 in its refusal). For those, the generator also writes `<field>.part-<child>.graphql`: the root type's scalar leaves and one query per object-typed child, each under the limit unless `index.json` says `over_server_limit`. This is an addition to the specification (it asks for the full selection only); it is what made `currentUser` and `currentWorkspace` answerable at all.

## 3. What the root query fields answer (A.3, A.4)

Every full-selection query that needs no argument was run once with the API key and once with a session of the demo user (the role "Object-restricted"); a field whose only required argument is an id that an earlier answer supplies (a page layout's, a view's, a role's, ...) was run for the first three ids, for both askers. Queries only. `non-record-state/runs.json` lists all 338 runs (54 of them are parts of an over-limit field) and the 4 fields whose id list was empty. Definitions of the columns: `state-table.mjs`.

The answers are kept as the server sent them, with the two redactions the corpus recorder also makes (`non-record-state.mjs`): a JWT-shaped string and the value of a key named password, secret, token, accessToken or refreshToken become a mark. 8 values in 4 answers were redacted (`frontComponent`, `currentUser`; `runs.json`, `redactions`).

|  | run without arguments | run with an id from an earlier answer | not run (argument needed) | all |
|---|---|---|---|---|
| answered to both the key and the session | 39 | 19 | - | 58 |
| answered only to the session | 18 | 2 | - | 20 |
| answered only to the key | 0 | 0 | - | 0 |
| answered to neither | 24 | 0 | - | 24 |
| not run | - | - | 59 | 59 |
| **all root query fields** | **81** | **21** | **59** | **161** |

- "Answered" means no `errors` and a non-null `data.<field>`. Among the 81 fields run without arguments, **51 answer the same to the key and the session and 30 differ** (the differing paths are in the table; a field refused to the key and answered to the session differs at `/errors` and `/data`). Sum: 51 + 30 = 81.
- **Refused to both (24 fields) and the codes**: 4 x key FORBIDDEN / session null (no errors); 6 x key INTERNAL_SERVER_ERROR / session INTERNAL_SERVER_ERROR; 1 x key FORBIDDEN / session INTERNAL_SERVER_ERROR; 7 x key FORBIDDEN / session FORBIDDEN; 4 x key BAD_USER_INPUT / session BAD_USER_INPUT; 2 x key FORBIDDEN / session BAD_USER_INPUT. These include the 2 over-limit fields (asked in full; their parts are in the table), the billing fields (`No metadata for "Billing...Entity" was found`: billing is not set up in this reference), fields that need a token of an application (`This endpoint requires an APPLICATION_ACCESS token`), and fields with all-optional arguments that nevertheless need one of them (`BAD_USER_INPUT`).
- **Answered only to the session** (20 fields; the key is refused with `FORBIDDEN: This endpoint is not available to this caller` or `... requires a token bound to a user workspace`): `currentUserSessions`, `enterpriseCheckoutSession`, `getInviteSuggestions`, `myConnectedAccounts`, `applicationConnectedAccounts`, `frontComponent`, `getToolIndex`, `myMessageChannels`, `myMessageFolders`, `myCalendarChannels`, `myApplicationPreferences`, `getAiSystemPromptPreview`, `agentChatChannelSummaries`, `agentChatChannels`, `agentChatChannelRoles`, `agentChatOpenThreadsSummary`, `getWorkspaceCreationDefaults`, `twoFactorAuthenticationBackupCodeStatus`, `currentUserApplicationAuthorizations`, `workspaceApplicationAuthorizations`. **Answered only to the key: 0.**
- The corpus uses 27 of the 161 root query fields (as a root field of a `/metadata` operation of the five recorded sessions, `non-record-inventory.json`); 25 of those were run here, the others need an argument.
- `getUsageAnalytics` differs between the key's and the session's answer only at `periodStart` and `periodEnd` (timestamps of the two asks, two seconds apart: `non-record-state/getUsageAnalytics.*.json`).
- `getRoles` (session) lists the roles of the workspace and, for each, its members and its permissions: Admin (1 members), Standard role (0 members), Guest (1 members), Object-restricted (1 members), Impersonate-only (1 members), Workspace Custom Application (0 members), Member (1001 members), Warehouse default function role (0 members), Warehouse role (0 members); the answer carries the role's own definition (`non-record-state/getRoles.session.json`).

#### Run without arguments: 81

| field | key | session | items (key / session) | leaves (key / session) | key = session | corpus uses it |
|---|---|---|--:|--:|---|---|
| getPageLayouts | answered | answered | 84 | 10138 | equal | yes (FindAllRecordFormPageLayouts, FindAllRecordPageLayouts) |
| getViews | answered | answered | 79 | 18942 | equal | yes (FindAllViews, FindFieldsWidgetViews, FindTableWidgetViews) |
| apiKeys | answered | answered | 2 | 102 | equal | no |
| getApiKeyRoles | answered | answered | 3 | 119 | equal | no |
| currentUserSessions | FORBIDDEN: This endpoint is not available to this caller | answered | - / 143 | - / 1859 | differs: `/errors` | yes (CurrentUserSessions) |
| enterprisePortalSession | FORBIDDEN: This endpoint is not available to this caller | null | - | - | differs: `/errors` | no |
| enterpriseCheckoutSession | FORBIDDEN: This endpoint is not available to this caller | answered | - / 1 | - / 1 | differs: `/errors`, `/data/enterpriseCheckoutSession` | no |
| enterpriseSubscriptionStatus | FORBIDDEN: This endpoint is not available to this caller | null | - | - | differs: `/errors` | no |
| getUsageAnalytics | answered | answered | 1 | 96 | differs: `/data/getUsageAnalytics/periodStart`, `/data/getUsageAnalytics/periodEnd` | no |
| billingPortalSession | INTERNAL_SERVER_ERROR: No metadata for "BillingSubscriptionEntity" was found. | INTERNAL_SERVER_ERROR: No metadata for "BillingSubscriptionEntity" was found. | - | - | equal | no |
| billingPartnerCode | FORBIDDEN: This endpoint is not available to this caller | INTERNAL_SERVER_ERROR: No metadata for "BillingCustomerEntity" was found. | - | - | differs: `/errors/*/message`, `/errors/*/extensions/code`, `/errors/*/extensions/userFriendlyMessage` | no |
| billingPlans | INTERNAL_SERVER_ERROR: No metadata for "BillingProductEntity" was found. | INTERNAL_SERVER_ERROR: No metadata for "BillingProductEntity" was found. | - | - | equal | no |
| listPlans (deprecated) | INTERNAL_SERVER_ERROR: No metadata for "BillingProductEntity" was found. | INTERNAL_SERVER_ERROR: No metadata for "BillingProductEntity" was found. | - | - | equal | no |
| getResourceCreditUsage | INTERNAL_SERVER_ERROR: No metadata for "BillingSubscriptionEntity" was found. | INTERNAL_SERVER_ERROR: No metadata for "BillingSubscriptionEntity" was found. | - | - | equal | no |
| usageLimits | answered | answered | 0 | 0 | equal | no |
| usageQuotasWithConsumption | answered | answered | 0 | 0 | equal | no |
| usageQuotaDefinitions | answered | answered | 1 | 57 | equal | no |
| getViewFilterGroups | answered | answered | 0 | 0 | equal | no |
| getViewFilters | answered | answered | 2 | 26 | equal | no |
| getInviteSuggestions | FORBIDDEN: This endpoint is not available to this caller | answered | - / 0 | - / 0 | differs: `/errors` | no |
| findWorkspaceInvitations | answered | answered | 0 | 0 | equal | no |
| gettingStartedProgress | FORBIDDEN: This endpoint is not available to this caller | FORBIDDEN: Forbidden resource | - | - | differs: `/errors/*/message`, `/errors/*/extensions/userFriendlyMessage` | no |
| findManyMarketplaceApps | answered | answered | 43 | 387 | equal | no |
| publicMarketplaceApps | answered | answered | 1 | 9 | equal | no |
| findManyApplicationRegistrations | answered | answered | 2 | 28 | equal | no |
| findClaimableApplicationRegistration | BAD_USER_INPUT: Provide exactly one of sourcePackage or universalIdentifier | BAD_USER_INPUT: Provide exactly one of sourcePackage or universalIdentifier | - | - | equal | no |
| myConnectedAccounts | FORBIDDEN: This endpoint requires a token bound to a user workspace. | answered | - / 5 | - / 95 | differs: `/errors` | yes (MyConnectedAccounts) |
| getApprovedAccessDomains | answered | answered | 0 | 0 | equal | no |
| frontComponents | answered | answered | 5 | 87 | equal | yes (FindManyFrontComponents) |
| myUserApplicationVariables | FORBIDDEN: This endpoint requires an APPLICATION_ACCESS token. | FORBIDDEN: This endpoint requires an APPLICATION_ACCESS token. | - | - | equal | no |
| navigationMenuItems | answered | answered | 23 | 483 | equal | yes (FindManyNavigationMenuItems) |
| findManyAgents | answered | answered | 2 | 35 | equal | no |
| commandMenuItems | answered | answered | 132 | 3371 | equal | yes (FindManyCommandMenuItems) |
| getToolIndex | FORBIDDEN: This endpoint requires a token bound to a user workspace. | answered | - / 382 | - / 3438 | differs: `/errors` | no |
| unsubscribeTopics | answered | answered | 3 | 18 | equal | no |
| myMessageChannels | FORBIDDEN: This endpoint requires a token bound to a user workspace. | answered | - / 5 | - / 215 | differs: `/errors` | yes (MyMessageChannels) |
| appMessageChannels | FORBIDDEN: This endpoint is not available to this caller | FORBIDDEN: This endpoint is not available to this caller | - | - | equal | no |
| appMessageFolders | FORBIDDEN: This endpoint is not available to this caller | FORBIDDEN: This endpoint is not available to this caller | - | - | equal | no |
| getEmailingDomains | answered | answered | 2 | 41 | equal | no |
| fields | answered | answered | 1 | 2824 | equal | no |
| getViewGroups | answered | answered | 12 | 108 | equal | no |
| objects | answered | answered | 1 | 10642 | equal | yes (ObjectMetadataItems) |
| objectRecordCounts | answered | answered | 48 | 96 | equal | no |
| getRoles | answered | answered | 9 | 16298 | equal | no |
| accessGroupPropagationProgress | answered | answered | 1 | 3 | equal | no |
| webhooks | answered | answered | 0 | 0 | equal | no |
| getViewSorts | answered | answered | 0 | 0 | equal | no |
| skills | answered | answered | 16 | 192 | equal | no |
| findManyLogicFunctions | answered | answered | 0 | 0 | equal | yes (FindManyLogicFunctions) |
| myMessageFolders | FORBIDDEN: This endpoint requires a token bound to a user workspace. | answered | - / 1 | - / 10 | differs: `/errors` | no |
| myCalendarChannels | FORBIDDEN: This endpoint requires a token bound to a user workspace. | answered | - / 3 | - / 45 | differs: `/errors` | yes (MyCalendarChannels) |
| mcpServers | answered | answered | 0 | 0 | equal | no |
| getPermissionFlags | answered | answered | 26 | 260 | equal | no |
| minimalMetadata | answered | answered | 1 | 882 | equal | yes (FindMinimalMetadata) |
| myApplicationPreferences | FORBIDDEN: This endpoint is not available to this caller | answered | - / 0 | - / 0 | differs: `/errors` | no |
| appConnections | FORBIDDEN: This endpoint is not available to this caller | FORBIDDEN: This endpoint is not available to this caller | - | - | equal | no |
| findWorkspaceAiStats | answered | answered | 1 | 3 | differs: `/data/findWorkspaceAiStats/toolsCount` | no |
| aiChatUsage | FORBIDDEN: This endpoint requires a token bound to a user workspace. | null | - | - | differs: `/errors` | yes (GetAiChatUsage) |
| aiChatUserCreditsUsage | FORBIDDEN: This endpoint requires a token bound to a user workspace. | null | - | - | differs: `/errors` | yes (GetAiChatUsage) |
| getAiSystemPromptPreview | FORBIDDEN: This endpoint is not available to this caller | answered | - / 1 | - / 28 | differs: `/errors` | no |
| chatMessages | FORBIDDEN: This endpoint is not available to this caller | BAD_USER_INPUT: Pass either threadId, or agentUniversalIdentifier and threadKey with an application access token | - | - | differs: `/errors/*/message`, `/errors/*/extensions/code`, `/errors/*/extensions/userFriendlyMessage` ... | no |
| chatStreamCatchupChunks | FORBIDDEN: This endpoint is not available to this caller | BAD_USER_INPUT: Pass either threadId, or agentUniversalIdentifier and threadKey with an application access token | - | - | differs: `/errors/*/message`, `/errors/*/extensions/code`, `/errors/*/extensions/userFriendlyMessage` ... | no |
| agentChatChannelSummaries | FORBIDDEN: This endpoint is not available to this caller | answered | - / 1 | - / 11 | differs: `/errors` | yes (GetAgentChatChannelSummaries) |
| agentChatChannels | FORBIDDEN: This endpoint is not available to this caller | answered | - / 1 | - / 8 | differs: `/errors` | yes (GetAgentChatChannels) |
| agentChatChannelRoles | FORBIDDEN: This endpoint is not available to this caller | answered | - / 5 | - / 20 | differs: `/errors` | no |
| agentChatOpenThreadsSummary | FORBIDDEN: This endpoint is not available to this caller | answered | - / 1 | - / 10 | differs: `/errors` | yes (GetAgentChatOpenThreadsSummary) |
| agentRunSummaries | answered | answered | 2 | 10 | equal | no |
| relatedRecordPaths | FORBIDDEN: This endpoint is not available to this caller | FORBIDDEN: Feature flag "IS_RELATED_RECORD_PATHS_ENABLED" is not enabled for this workspace | - | - | differs: `/errors/*/message`, `/errors/*/extensions/userFriendlyMessage` | no |
| timelineActivityTypes | answered | answered | 16 | 276 | equal | yes (FindManyTimelineActivityTypes) |
| getWorkspaceCreationDefaults | FORBIDDEN: This endpoint is not available to this caller | answered | - / 1 | - / 2 | differs: `/errors` | no |
| twoFactorAuthenticationBackupCodeStatus | FORBIDDEN: This endpoint is not available to this caller | answered | - / 1 | - / 1 | differs: `/errors` | no |
| currentUser | BAD_USER_INPUT: Query too complex - Too many fields requested: 2597 - Maximum allowed fields: 2000 | BAD_USER_INPUT: Query too complex - Too many fields requested: 2597 - Maximum allowed fields: 2000 | - | - | equal | yes ((anonymous), GetCurrentUser) |
| &nbsp;&nbsp;part `scalars` | FORBIDDEN: This endpoint is not available to this caller | answered | - | - / 17 | differs: `/errors` | |
| &nbsp;&nbsp;part `workspaceMember` | FORBIDDEN: This endpoint is not available to this caller | answered | - | - / 36 | differs: `/errors` | |
| &nbsp;&nbsp;part `userWorkspaces` | FORBIDDEN: This endpoint is not available to this caller | answered | - | - / 20 | differs: `/errors` | |
| &nbsp;&nbsp;part `currentUserWorkspace` | FORBIDDEN: This endpoint is not available to this caller | answered | - | - / 916 | differs: `/errors` | |
| &nbsp;&nbsp;part `workspaceMembers` | FORBIDDEN: This endpoint is not available to this caller | answered | - | - / 36191 | differs: `/errors` | |
| &nbsp;&nbsp;part `deletedWorkspaceMembers` | FORBIDDEN: This endpoint is not available to this caller | answered | - | - / 0 | differs: `/errors` | |
| &nbsp;&nbsp;part `workspaces` | FORBIDDEN: This endpoint is not available to this caller | answered | - | - / 20 | differs: `/errors` | |
| &nbsp;&nbsp;part `availableWorkspaces` | FORBIDDEN: This endpoint is not available to this caller | answered | - | - / 16 | differs: `/errors` | |
| &nbsp;&nbsp;parts over the limit, not run: currentWorkspace | | | | | | |
| currentWorkspace | BAD_USER_INPUT: Query too complex - Too many fields requested: 2077 - Maximum allowed fields: 2000 | BAD_USER_INPUT: Query too complex - Too many fields requested: 2077 - Maximum allowed fields: 2000 | - | - | equal | no |
| &nbsp;&nbsp;part `scalars` | answered | answered | - | 46 | equal | |
| &nbsp;&nbsp;part `views` | answered | answered | - | 18942 | equal | |
| &nbsp;&nbsp;part `viewFields` | answered | answered | - | 1 | equal | |
| &nbsp;&nbsp;part `viewFilters` | answered | answered | - | 1 | equal | |
| &nbsp;&nbsp;part `viewFilterGroups` | answered | answered | - | 1 | equal | |
| &nbsp;&nbsp;part `viewGroups` | answered | answered | - | 1 | equal | |
| &nbsp;&nbsp;part `viewSorts` | answered | answered | - | 1 | equal | |
| &nbsp;&nbsp;part `iframeMediaPermissions` | answered | answered | - | 0 | equal | |
| &nbsp;&nbsp;part `defaultRole` | answered | answered | - | 16033 | equal | |
| &nbsp;&nbsp;part `aiChatAssistantProfile` | answered | answered | - | 5 | equal | |
| &nbsp;&nbsp;part `workspaceCustomApplication` | answered | answered | - | 11179 | equal | |
| &nbsp;&nbsp;part `featureFlags` | answered | answered | - | 36 | equal | |
| &nbsp;&nbsp;part `aiDataPolicy` | answered | answered | - | 3 | equal | |
| &nbsp;&nbsp;part `billingSubscriptions` | answered | answered | - | 0 | equal | |
| &nbsp;&nbsp;part `installedApplications` | answered | answered | - | 59241 | equal | |
| &nbsp;&nbsp;part `currentBillingSubscription` | answered | answered | - | 1 | equal | |
| &nbsp;&nbsp;part `billingCustomer` | answered | answered | - | 1 | equal | |
| &nbsp;&nbsp;part `billingEntitlements` | answered | answered | - | 16 | equal | |
| &nbsp;&nbsp;part `workspaceUrls` | answered | answered | - | 2 | equal | |
| getPublicWorkspaceDataByDomain | INTERNAL_SERVER_ERROR: Invalid UUID: 'default-workspace' | INTERNAL_SERVER_ERROR: Invalid UUID: 'default-workspace' | - | - | equal | yes (GetPublicWorkspaceDataByDomain) |
| findManyApplications | answered | answered | 3 | 59247 | equal | yes (FindManyApplications) |
| findOneApplication | BAD_USER_INPUT: applicationId or applicationUniversalIdentifier is required unless the caller is an application | BAD_USER_INPUT: applicationId or applicationUniversalIdentifier is required unless the caller is an application | - | - | equal | no |
| getSSOIdentityProviders | INTERNAL_SERVER_ERROR: Cannot read properties of undefined (reading 'headers') | INTERNAL_SERVER_ERROR: Cannot read properties of undefined (reading 'headers') | - | - | equal | no |
| gettingStartedWorkflowPreviews | FORBIDDEN: This endpoint is not available to this caller | FORBIDDEN: Forbidden resource | - | - | differs: `/errors/*/message`, `/errors/*/extensions/userFriendlyMessage` | no |
| findManyPublicDomains | answered | answered | 0 | 0 | equal | no |
| currentUserApplicationAuthorizations | FORBIDDEN: This endpoint is not available to this caller | answered | - / 0 | - / 0 | differs: `/errors` | no |
| workspaceApplicationAuthorizations | FORBIDDEN: This endpoint is not available to this caller | answered | - / 0 | - / 0 | differs: `/errors` | no |

#### Run with an id that an earlier answer supplies: 21

| field | argument | key (answered / ids) | session (answered / ids) | items (key / session), per id | key = session, per id | corpus uses it |
|---|---|---|---|---|---|---|
| applicationSdkClientChecksums | applicationId: UUID! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | yes (GetApplicationSdkClientChecksums) |
| getPageLayoutWidgets | pageLayoutTabId: String! (required) | 3/3 | 3/3 | 1, 1, 0 | equal, equal, equal | no |
| getPageLayoutWidget | id: String! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | yes (GetIframeWidgetMediaPermissions) |
| getPageLayoutTabs | pageLayoutId: String! (required) | 3/3 | 3/3 | 2, 1, 1 | equal, equal, equal | no |
| getPageLayoutTab | id: String! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| getPageLayout | id: String! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | yes (FindOnePageLayout, FindOnePageLayoutType) |
| getView | id: String! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| getViewFields | viewId: String! (required) | 3/3 | 3/3 | 6, 13, 8 | equal, equal, equal | no |
| getViewField | id: String! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| getViewFieldGroups | viewId: String! (required) | 3/3 | 3/3 | 0, 2, 0 | equal, equal, equal | no |
| getViewFieldGroup | id: String! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| getViewFilter | id: String! (required) | 2/2 | 2/2 | 1, 1 | equal, equal | no |
| applicationConnectionProviders | applicationId: UUID! (required) | 3/3 | 3/3 | 0, 0, 0 | equal, equal, equal | no |
| findOneApplicationRegistration | id: String! (required) | 2/2 | 2/2 | 1, 1 | equal, equal | no |
| applicationConnectedAccounts | applicationId: UUID! (required) | 0/3 (FORBIDDEN: This endpoint requires a token bound to a user workspace.) | 3/3 | - / 0, - / 0, - / 0 | differs, differs, differs | no |
| frontComponent | id: UUID! (required) | 0/3 (FORBIDDEN: This endpoint is not available to this caller) | 3/3 | - / 1, - / 1, - / 1 | differs, differs, differs | yes (FindOneFrontComponent) |
| navigationMenuItem | id: UUID! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| commandMenuItem | id: UUID! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| getViewGroup | id: String! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| getRole | id: UUID! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |
| skill | id: UUID! (required) | 3/3 | 3/3 | 1, 1, 1 | equal, equal, equal | no |

#### Not run, the arguments listed: 59

| field | arguments | returns | corpus uses it |
|---|---|---|---|
| isApplicationStopped | applicationUniversalIdentifier: String! (required) | Boolean! | no |
| recordSharing | target: RecordTargetInput! (required) | RecordSharingDTO! | no |
| apiKey | input: GetApiKeyInput! (required) | ApiKey | no |
| usageQuotaScopeConsumption | input: UsageQuotaScopeInput! (required) | UsageQuotaScopeConsumption | no |
| getViewFilterGroup | id: String! (required) | ViewFilterGroup | no |
| findMarketplaceAppDetail | universalIdentifier: String! (required) | MarketplaceAppDetail! | no |
| publicMarketplaceAppDetail | universalIdentifier: String! (required) | MarketplaceAppDetail! | no |
| findApplicationRegistrationByUniversalIdentifier | universalIdentifier: String! (required) | ApplicationRegistration | no |
| findApplicationRegistrationStats | id: String! (required), periodStart: DateTime, periodEnd: DateTime | ApplicationRegistrationStats! | no |
| findApplicationRegistrationVariables | applicationRegistrationId: String! (required) | [ApplicationRegistrationVariable!]! | no |
| applicationRegistrationTarballUrl | id: String! (required) | String | no |
| githubClaimAuthorizationUrl | applicationRegistrationId: String! (required) | String! | no |
| findOneAgent | input: AgentIdInput! (required) | Agent! | no |
| getToolInputSchema | toolName: String! (required) | JSON | no |
| previewMessageCampaignAudience | input: PreviewMessageCampaignAudienceInput! (required) | CampaignAudiencePreviewDTO! | no |
| previewMessageCampaignSend | input: PreviewMessageCampaignSendInput! (required) | PreviewMessageCampaignSendOutputDTO! | no |
| messageSuppressions | input: FindMessageSuppressionsInput! (required) | MessageSuppressionList! | no |
| validationRules | objectMetadataId: UUID! (required) | [ValidationRule!]! | no |
| validationRulesReadingField | fieldMetadataId: UUID! (required) | [ValidationRule!]! | no |
| field | id: UUID! (required) | Field! | no |
| object | id: UUID! (required) | Object! | no |
| mostlyEmptyFieldMetadataIds | objectMetadataId: UUID! (required) | [UUID!]! | no |
| webhook | id: UUID! (required) | Webhook | no |
| getViewSort | id: String! (required) | ViewSort | no |
| findOneLogicFunction | input: LogicFunctionIdInput! (required) | LogicFunction! | no |
| getAvailablePackages | input: LogicFunctionIdInput! (required) | JSON! | no |
| getLogicFunctionSourceCode | input: LogicFunctionIdInput! (required) | String | no |
| mcpServer | id: UUID! (required) | McpServer | no |
| appKeyValue | key: String! (required), scope: AppKeyValueScope | AppKeyValue | no |
| getJobs | jobIds: [String!]! (required) | [JobStatus!]! | no |
| appConnection | id: ID! (required) | AppConnection! | no |
| chatThread | id: UUID! (required) | AgentChatThread! | no |
| agentChatChannelThreadIds | channelId: UUID! (required), status: AgentChatChannelThreadStatus, assignment: AgentChatChannelAssignmentFilter, filter: AgentChatChannelThreadFilter, first: Int, after: String | AgentChatChannelThreadIds! | no |
| agentRuns | agentId: UUID! (required), limit: Int! | [AgentRun!]! | no |
| agentRunInsights | agentId: UUID! (required), timeZone: String! (required) | AgentRunInsights! | no |
| metadataTranslations | input: MetadataTranslationsInput! (required) | [MetadataTranslation!]! | no |
| recordPermissions | targets: [RecordTargetInput!]! (required) | [RecordPermissionsResult!]! | yes (GetRecordPermissions) |
| checkUserExists | email: String! (required), captchaToken: String | CheckUserExist! | yes (CheckUserExists) |
| checkWorkspaceInviteHashIsValid | inviteHash: String! (required) | WorkspaceInviteHashValid! | no |
| findWorkspaceFromInviteHash | inviteHash: String! (required) | Workspace! | no |
| checkWorkspaceSubdomainAvailability | subdomain: String! (required) | SubdomainAvailabilityDTO! | no |
| validatePasswordResetToken | passwordResetToken: String! (required) | ValidatePasswordResetToken! | no |
| findApplicationRegistrationByClientId | clientId: String! (required) | PublicApplicationRegistration | no |
| twoFactorAuthenticationRecoveryStatus | userId: UUID! (required) | TwoFactorAuthenticationRecoveryStatus! | no |
| getPublicWorkspaceDataById | id: UUID! (required) | PublicWorkspaceDataSummary! | no |
| findUpgradeApplicationJobStatus | universalIdentifier: String! (required), jobId: String | JobStatus | no |
| findInstallApplicationJobStatus | universalIdentifier: String! (required), jobId: String | JobStatus | no |
| findUninstallApplicationJobStatus | universalIdentifier: String! (required), jobId: String | JobStatus | no |
| eventLogs | input: EventLogQueryInput! (required) | EventLogQueryResult! | no |
| getConnectedImapSmtpCaldavAccount | id: UUID! (required) | ConnectedImapSmtpCaldavAccount! | no |
| getAutoCompleteAddress | address: String! (required), token: String! (required), country: String, isFieldCity: Boolean | [AutocompleteResult!]! | no |
| getAddressDetails | placeId: String! (required), token: String! (required) | PlaceDetailsResult! | no |
| exportApplication | universalIdentifier: UUID! (required), shouldIncludeDependencies: Boolean, shouldIncludeSourceFiles: Boolean, shouldIncludePublicAssets: Boolean | ApplicationExport! | no |
| applicationCoreGraphqlSchema | applicationUniversalIdentifier: String! (required) | String! | no |
| findApplicationRegistrationMonitoring | id: String! (required), periodStart: DateTime, periodEnd: DateTime | ApplicationMonitoring! | no |
| pieChartData | input: PieChartDataInput! (required) | PieChartData! | no |
| lineChartData | input: LineChartDataInput! (required) | LineChartData! | no |
| barChartData | input: BarChartDataInput! (required) | BarChartData! | no |
| callRecordingIdForCalendarEvent | calendarEventId: UUID! (required) | UUID | no |

## 4. The root mutation fields (A.5): the list only

**307 root mutation fields** of `/metadata`, none run. They are grouped by the resolver file of upstream that holds them (the grouping section 6 of document 10 uses); `mutation-list.mjs` reads the 185 resolver and controller files of the v2.60 checkout that are neither in `docs/enterprise-files.txt` nor carry an Enterprise header; the 15 listed Enterprise files were not opened, so the fields of the group "not found in a non-Enterprise resolver file" (26) may be in them or may be absent from v2.60 (the reference is v2.59.3). The arguments and return type of every field are in `schema/mutations.md` (and `mutations.json`). 93 groups; sum 307 = 307:

| resolver family (file) | mutation fields |
|---|---|
| admin-panel (`engine/core-modules/admin-panel/admin-panel.resolver.ts`) | 1 |
| api-key (`engine/core-modules/api-key/api-key.resolver.ts`) | 4 |
| application-authorization (`engine/core-modules/application/application-authorization/application-authorization.resolver.ts`) | 1 |
| workspace-application-authorization (`engine/core-modules/application/application-authorization/workspace-application-authorization.resolver.ts`) | 1 |
| application-development (`engine/core-modules/application/application-development/application-development.resolver.ts`) | 5 |
| application-health (`engine/core-modules/application/application-health/application-health.resolver.ts`) | 1 |
| application-capability (`engine/core-modules/application/application-install/application-capability.resolver.ts`) | 1 |
| application-iframe-media-permission (`engine/core-modules/application/application-install/application-iframe-media-permission.resolver.ts`) | 1 |
| application-install (`engine/core-modules/application/application-install/application-install.resolver.ts`) | 8 |
| application-job (`engine/core-modules/application/application-job/application-job.resolver.ts`) | 2 |
| application-key-value (`engine/core-modules/application/application-key-value/application-key-value.resolver.ts`) | 2 |
| application-oauth (`engine/core-modules/application/application-oauth/application-oauth.resolver.ts`) | 1 |
| application-preferences (`engine/core-modules/application/application-preferences/application-preferences.resolver.ts`) | 1 |
| application-registration (`engine/core-modules/application/application-registration/application-registration.resolver.ts`) | 9 |
| application-upgrade (`engine/core-modules/application/application-upgrade/application-upgrade.resolver.ts`) | 1 |
| application-variable (`engine/core-modules/application/application-variable/application-variable.resolver.ts`) | 1 |
| user-application-variable-value (`engine/core-modules/application/application-variable/user-application-variable-value.resolver.ts`) | 1 |
| connection-provider-api-key (`engine/core-modules/application/connection-provider/connection-provider-api-key.resolver.ts`) | 1 |
| application-connections (`engine/core-modules/application/connection-provider/connections/application-connections.resolver.ts`) | 1 |
| approved-access-domain (`engine/core-modules/approved-access-domain/approved-access-domain.resolver.ts`) | 3 |
| auth (`engine/core-modules/auth/auth.resolver.ts`) | 23 |
| company-enrichment (`engine/core-modules/company-enrichment/resolvers/company-enrichment.resolver.ts`) | 1 |
| email-verification (`engine/core-modules/email-verification/email-verification.resolver.ts`) | 1 |
| emailing-domain (`engine/core-modules/emailing-domain/emailing-domain.resolver.ts`) | 3 |
| event-log-emitter (`engine/core-modules/event-logs/emit/event-log-emitter.resolver.ts`) | 2 |
| file-core-picture (`engine/core-modules/file/file-core-picture/resolvers/file-core-picture.resolver.ts`) | 4 |
| file-upload (`engine/core-modules/file/file-upload/resolvers/file-upload.resolver.ts`) | 2 |
| files-field (`engine/core-modules/file/files-field/resolvers/files-field.resolver.ts`) | 1 |
| getting-started-workflow (`engine/core-modules/getting-started/getting-started-workflow.resolver.ts`) | 1 |
| getting-started (`engine/core-modules/getting-started/getting-started.resolver.ts`) | 1 |
| imap-smtp-caldav-connection (`engine/core-modules/imap-smtp-caldav-connection/imap-smtp-caldav-connection.resolver.ts`) | 1 |
| impersonation (`engine/core-modules/impersonation/impersonation.resolver.ts`) | 2 |
| lab (`engine/core-modules/lab/lab.resolver.ts`) | 1 |
| onboarding (`engine/core-modules/onboarding/onboarding.resolver.ts`) | 3 |
| public-domain (`engine/core-modules/public-domain/public-domain.resolver.ts`) | 3 |
| two-factor-authentication (`engine/core-modules/two-factor-authentication/two-factor-authentication.resolver.ts`) | 7 |
| usage-limit (`engine/core-modules/usage-limit/usage-limit.resolver.ts`) | 3 |
| user-session (`engine/core-modules/user-session/user-session.resolver.ts`) | 2 |
| user (`engine/core-modules/user/user.resolver.ts`) | 4 |
| workspace-invitation (`engine/core-modules/workspace-invitation/workspace-invitation.resolver.ts`) | 3 |
| workspace-assistant-profile (`engine/core-modules/workspace/workspace-assistant-profile.resolver.ts`) | 1 |
| workspace (`engine/core-modules/workspace/workspace.resolver.ts`) | 6 |
| agent-run (`engine/metadata-modules/ai/ai-agent-execution/resolvers/agent-run.resolver.ts`) | 3 |
| agent (`engine/metadata-modules/ai/ai-agent/agent.resolver.ts`) | 3 |
| agent-chat-channel (`engine/metadata-modules/ai/ai-chat/resolvers/agent-chat-channel.resolver.ts`) | 7 |
| agent-chat-message-reaction (`engine/metadata-modules/ai/ai-chat/resolvers/agent-chat-message-reaction.resolver.ts`) | 2 |
| agent-chat-thread-participant (`engine/metadata-modules/ai/ai-chat/resolvers/agent-chat-thread-participant.resolver.ts`) | 2 |
| agent-chat (`engine/metadata-modules/ai/ai-chat/resolvers/agent-chat.resolver.ts`) | 6 |
| agent-inbox-thread (`engine/metadata-modules/ai/ai-chat/resolvers/agent-inbox-thread.resolver.ts`) | 2 |
| agent-inbox (`engine/metadata-modules/ai/ai-chat/resolvers/agent-inbox.resolver.ts`) | 2 |
| workspace-setup-chat (`engine/metadata-modules/ai/ai-chat/resolvers/workspace-setup-chat.resolver.ts`) | 1 |
| calendar-channel (`engine/metadata-modules/calendar-channel/resolvers/calendar-channel.resolver.ts`) | 1 |
| command-menu-item (`engine/metadata-modules/command-menu-item/command-menu-item.resolver.ts`) | 4 |
| connected-account (`engine/metadata-modules/connected-account/resolvers/connected-account.resolver.ts`) | 2 |
| field-metadata (`engine/metadata-modules/field-metadata/field-metadata.resolver.ts`) | 3 |
| front-component (`engine/metadata-modules/front-component/front-component.resolver.ts`) | 4 |
| index-metadata (`engine/metadata-modules/index-metadata/index-metadata.resolver.ts`) | 2 |
| logic-function (`engine/metadata-modules/logic-function/logic-function.resolver.ts`) | 4 |
| mcp-server (`engine/metadata-modules/mcp-server/mcp-server.resolver.ts`) | 4 |
| application-message-channels (`engine/metadata-modules/message-channel/resolvers/application-message-channels.resolver.ts`) | 3 |
| application-message-folders (`engine/metadata-modules/message-channel/resolvers/application-message-folders.resolver.ts`) | 1 |
| application-message-ingestion (`engine/metadata-modules/message-channel/resolvers/application-message-ingestion.resolver.ts`) | 1 |
| application-message-read (`engine/metadata-modules/message-channel/resolvers/application-message-read.resolver.ts`) | 1 |
| application-message-send (`engine/metadata-modules/message-channel/resolvers/application-message-send.resolver.ts`) | 1 |
| message-channel (`engine/metadata-modules/message-channel/resolvers/message-channel.resolver.ts`) | 4 |
| message-folder (`engine/metadata-modules/message-folder/resolvers/message-folder.resolver.ts`) | 2 |
| navigation-menu-item (`engine/metadata-modules/navigation-menu-item/navigation-menu-item.resolver.ts`) | 6 |
| object-metadata (`engine/metadata-modules/object-metadata/object-metadata.resolver.ts`) | 4 |
| page-layout-tab (`engine/metadata-modules/page-layout-tab/resolvers/page-layout-tab.resolver.ts`) | 3 |
| page-layout-widget (`engine/metadata-modules/page-layout-widget/resolvers/page-layout-widget.resolver.ts`) | 3 |
| page-layout (`engine/metadata-modules/page-layout/resolvers/page-layout.resolver.ts`) | 7 |
| role (`engine/metadata-modules/role/role.resolver.ts`) | 9 |
| skill (`engine/metadata-modules/skill/skill.resolver.ts`) | 5 |
| timeline-activity-type (`engine/metadata-modules/timeline-activity-type/timeline-activity-type.resolver.ts`) | 2 |
| view-field-group (`engine/metadata-modules/view-field-group/resolvers/view-field-group.resolver.ts`) | 6 |
| view-field (`engine/metadata-modules/view-field/resolvers/view-field.resolver.ts`) | 5 |
| view-filter-group (`engine/metadata-modules/view-filter-group/resolvers/view-filter-group.resolver.ts`) | 4 |
| view-filter (`engine/metadata-modules/view-filter/resolvers/view-filter.resolver.ts`) | 4 |
| view-group (`engine/metadata-modules/view-group/resolvers/view-group.resolver.ts`) | 6 |
| view-sort (`engine/metadata-modules/view-sort/resolvers/view-sort.resolver.ts`) | 4 |
| view (`engine/metadata-modules/view/resolvers/view.resolver.ts`) | 5 |
| webhook (`engine/metadata-modules/webhook/webhook.resolver.ts`) | 3 |
| record-sharing (`engine/permissions/record-share/resolvers/record-sharing.resolver.ts`) | 3 |
| event-stream (`engine/subscriptions/event-stream.resolver.ts`) | 2 |
| create-calendar-event (`modules/calendar/calendar-event-creation-manager/resolvers/create-calendar-event.resolver.ts`) | 1 |
| channel-sync (`modules/connected-account/channel-sync/channel-sync.resolver.ts`) | 1 |
| dashboard (`modules/dashboard/resolvers/dashboard.resolver.ts`) | 1 |
| emailing-send (`modules/emailing/resolvers/emailing-send.resolver.ts`) | 3 |
| message-list (`modules/emailing/resolvers/message-list.resolver.ts`) | 2 |
| message-suppression (`modules/emailing/resolvers/message-suppression.resolver.ts`) | 2 |
| unsubscribe-topic (`modules/emailing/resolvers/unsubscribe-topic.resolver.ts`) | 3 |
| send-email (`modules/messaging/message-outbound-manager/resolvers/send-email.resolver.ts`) | 1 |
| (not found in a non-Enterprise resolver file of the checkout) | 26 |
| **all** | **307** |

## 5. The callers (B.1, B.2)

The roles come from `getRoles` of the demo session (section 3). **The demo user's role is "Object-restricted"**, not Admin; it is the baseline of the comparison (label `object-restricted`; its corpus is `corpus/v2.59.3/`). Members of other roles were asked to sign in (`caller-signin-check.mjs`): admin: signed in; guest: signed in; impersonate-only: signed in; member: signed in. **Every seeded member signs in with the same password as the demo user** (the seed's), not with a password equal to the member's own e-mail; the check is one sign-in per member (4 members; each succeeded at the first attempt, with the demo user's password, so the member's own e-mail as a password was not tried).

Recorded (`record-caller.mjs`: the corpus's own session scripts, the existing gateway binary `eck-crm-052` as a plain recording proxy on 127.0.0.1:3440 against the reference; the recording's `principal` is the role's name):

| label | role | session | state | requests | why it stopped (the session script's own error) |
|---|---|---|---|---|---|
| object-restricted | Object-restricted (the corpus) | 01-navigation | completed | 209 | - |
| object-restricted | Object-restricted (the corpus) | 03-record-pages | completed | 431 | - |
| admin | Admin | 01-navigation | completed | 208 | - |
| admin | Admin | 03-record-pages | completed | 432 | - |
| guest | Guest | 01-navigation | stopped part-way | 71 | click: no visible element with the text "Workflows" |
| guest | Guest | 03-record-pages | stopped part-way | 58 | click: no visible element with the text "Tasks" |
| member | Member | 01-navigation | stopped part-way | 105 | click: no visible element with the text "Workflows" |
| member | Member | 03-record-pages | completed | 435 | - |
| object-restricted-rerun | Object-restricted (the demo user again: the control) | 01-navigation | completed | 178 | - |
| object-restricted-rerun | Object-restricted (the demo user again: the control) | 03-record-pages | stopped part-way | 65 | click: no visible element with the text "Tasks" |

- The two callers asked for were **Admin** and **Guest** (roles that differ from the demo user's and from each other's). **Member** was added because both Guest sessions stopped part-way; **the control** (the demo user recorded again, now) was added to tell a difference between roles from a difference between two moments: the reference is not static (workflow runs, sessions, views' timestamps change), and the baseline corpus is older than the new recordings.
- A session that stops keeps the requests recorded until then; its recording is a prefix of the session, not the whole. The scripts stop on a recipe that cannot find what it clicks: Guest and Member do not see the navigation item "Workflows" (the answer of `FindManyNavigationMenuItems` is the same to every caller who asked it, section 6, so the item is hidden by the browser, not left out of the answer: my reading); on the record page of a person the tab bar sits at another height when the page has no banner "Sync lost with mailbox ... Please reconnect" above it (Guest and the demo user now: their screenshots at the stop show the tab bar at the top and no banner, while the Member People page has it, and the Admin session ran to the end - my reading from those screenshots), and the recipe clicks tabs by position (`ui.mjs`, `minY: 90, maxY: 130`); one Member run stopped because `FindManyPeople` had not answered 30 seconds after the click (seen in the network log of the browser of an earlier Member run, which is not kept; the reference was busy, and the Member run repeated later completed 03). Screenshots of the stop are not committed.

**What the runs changed on the reference.** No record and no view was written by any of the recorded sessions: the only mutations in the recordings are the ones the stock frontend sends by itself, per recording (`contract/v2.59.3/callers/writes.json`):

| recording | session | requests | mutations | by operation |
|---|---|---|---|---|
| object-restricted | 01-navigation | 209 | 86 | AddQueryToEventStream 31, GenerateFrontComponentApplicationTokenPair 1, GetLoginTokenFromCredentials 1, RemoveQueryFromEventStream 29, TrackAnalytics 23, getAuthTokensFromLoginToken 1 |
| object-restricted | 03-record-pages | 431 | 120 | AddQueryToEventStream 52, GenerateFrontComponentApplicationTokenPair 1, GetLoginTokenFromCredentials 1, RemoveQueryFromEventStream 48, TrackAnalytics 17, getAuthTokensFromLoginToken 1 |
| admin | 01-navigation | 208 | 86 | AddQueryToEventStream 31, GenerateFrontComponentApplicationTokenPair 1, GetLoginTokenFromCredentials 1, RemoveQueryFromEventStream 29, TrackAnalytics 23, getAuthTokensFromLoginToken 1 |
| admin | 03-record-pages | 432 | 120 | AddQueryToEventStream 52, GenerateFrontComponentApplicationTokenPair 1, GetLoginTokenFromCredentials 1, RemoveQueryFromEventStream 48, TrackAnalytics 17, getAuthTokensFromLoginToken 1 |
| guest | 01-navigation | 71 | 27 | AddQueryToEventStream 9, GenerateFrontComponentApplicationTokenPair 1, GetLoginTokenFromCredentials 1, RemoveQueryFromEventStream 5, TrackAnalytics 10, getAuthTokensFromLoginToken 1 |
| guest | 03-record-pages | 58 | 15 | AddQueryToEventStream 5, GenerateFrontComponentApplicationTokenPair 1, GetLoginTokenFromCredentials 1, RemoveQueryFromEventStream 2, TrackAnalytics 5, getAuthTokensFromLoginToken 1 |
| member | 01-navigation | 105 | 37 | AddQueryToEventStream 14, GenerateFrontComponentApplicationTokenPair 1, GetLoginTokenFromCredentials 1, RemoveQueryFromEventStream 10, TrackAnalytics 10, getAuthTokensFromLoginToken 1 |
| member | 03-record-pages | 435 | 120 | AddQueryToEventStream 52, GenerateFrontComponentApplicationTokenPair 1, GetLoginTokenFromCredentials 1, RemoveQueryFromEventStream 48, TrackAnalytics 17, getAuthTokensFromLoginToken 1 |
| object-restricted-rerun | 01-navigation | 178 | 76 | AddQueryToEventStream 26, GenerateFrontComponentApplicationTokenPair 1, GetLoginTokenFromCredentials 1, RemoveQueryFromEventStream 24, TrackAnalytics 23, getAuthTokensFromLoginToken 1 |
| object-restricted-rerun | 03-record-pages | 65 | 13 | AddQueryToEventStream 5, GenerateFrontComponentApplicationTokenPair 1, GetLoginTokenFromCredentials 1, RemoveQueryFromEventStream 1, TrackAnalytics 4, getAuthTokensFromLoginToken 1 |

In words: each recording signed one member in (`GetLoginTokenFromCredentials`, `getAuthTokensFromLoginToken`: a session and its tokens, which the reference keeps), minted one front-component token pair, registered and unregistered watched queries on the live-update stream, and sent analytics page views. The scripts of this package that are not recordings signed in once per run (the demo user; the four candidate members once each in the sign-in check) and sent queries only.

## 6. The comparison (B.3, B.4)

`caller-compare.mjs` compares the sessions 01 and 03 of 5 recordings: baseline `object-restricted`, `admin`, `guest`, `member`, and `object-restricted-rerun` as the **control** (it takes part in no verdict; it marks, for each differing path of the others, whether the control differs from the baseline at the same path too). A request is identified by endpoint, operation name, query text and variables; answers of two callers with the same identity are compared occurrence by occurrence, after the rules of `corpus/ignore.toml`. The non-record operations are the 47 of `non-record-inventory.json`; of them 44 occur in sessions 01 and 03 (the other 3 are `UpdateView`, `UpdateViewField` and `Search`, which sessions 01 and 03 do not send).

|  | object-restricted | admin | guest | member | object-restricted-rerun |
|---|---|---|---|---|---|
| all recorded requests (sessions 01 + 03) | 640 | 640 | 129 | 540 | 243 |
| non-record requests | 399 | 391 | 86 | 318 | 185 |
| record requests | 241 | 249 | 43 | 222 | 58 |

### 6.1 Non-record operations: the same for every caller, and depends on the caller

Verdict over the callers that asked the operation (`same`: every caller that asked it has at least one request with the same identity as the baseline's and all such pairs are equal; `differs`: some pair differs; `not comparable`: some caller has no request with the same identity as any of the baseline's - the operations that carry a per-session value, such as the sign-in mutations and the event-stream registrations - then the sets of distinct answers are compared and reported). Sum: same 22 + differs 12 + not comparable 9 + asked by the baseline only 1 + not asked by the baseline 0 = 44.

|  | operations asked by the baseline and this caller | same | differs | not comparable |
|---|---|---|---|---|
| baseline vs admin | 43 | 23 | 11 | 9 |
| baseline vs guest | 29 | 15 | 7 | 7 |
| baseline vs member | 37 | 19 | 10 | 8 |

**Asked by every caller (baseline, admin, guest, member): 29 operations - same 15, differs 7, not comparable 7** (29). Guest's and Member's sessions stopped early, so this is the number for the operations all four reached.

**Same for every caller that asked it (22):** GetTimelineThreadChannelsFromObjectRecord (3 callers), GetTimelineThreadsFromObjectRecord (3 callers), GET /manifest.json (4 callers), FindAllRecordFormPageLayouts (4 callers), FindAllRecordPageLayouts (4 callers), FindFieldsWidgetViews (4 callers), FindManyApplications (2 callers), FindManyCommandMenuItems (4 callers), FindManyFrontComponents (4 callers), FindManyLogicFunctions (4 callers), FindManyNavigationMenuItems (4 callers), FindManyTimelineActivityTypes (4 callers), FindOneFrontComponent (4 callers), FindOnePageLayout (4 callers), FindOnePageLayoutType (4 callers), FindTableWidgetViews (4 callers), GetAgentChatChannels (3 callers), GetAiChatUsage (2 callers), GetApplicationSdkClientChecksums (4 callers), GetIframeWidgetMediaPermissions (2 callers), ObjectMetadataItems (4 callers), GET /rest/devices (3 callers).

**Depends on the caller (12 operations differ: 6 by caller - some differing path is not a path where the control differs - 5 only where the control differs too, i.e. not about who asks, 1 the control did not ask).** The paths (array positions as `*`), with the baseline's value and the other's where short:

| operation | class | differing paths (caller: path, count of differing answers, kind; values) |
|---|---|---|
| GetCoreWorkflows | only where the control differs too | admin: `coreWorkflows/runSummaries/*/recentRuns` [control too] x1 (list length; 0 / 10)<br>admin: `coreWorkflows/runSummaries/*/runCountLast14Days` [control too] x1 (value; 0 / 379) |
| GetTimelineCalendarEventsFromObjectRecord | control did not ask it | admin: `getTimelineCalendarEventsFromObjectRecord/timelineCalendarEvents/*/description` x4 (value; "Regular one-on-one check-in to discuss performance and career development." / "FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED")<br>admin: `getTimelineCalendarEventsFromObjectRecord/timelineCalendarEvents/*/title` x4 (value; "One-on-One Meeting" / "FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED")<br>admin: `getTimelineCalendarEventsFromObjectRecord/timelineCalendarEvents/*/visibility` x4 (value; "SHARE_EVERYTHING" / "METADATA")<br>member: `getTimelineCalendarEventsFromObjectRecord/timelineCalendarEvents/*/description` x4 (value; "Regular one-on-one check-in to discuss performance and career development." / "FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED")<br>member: `getTimelineCalendarEventsFromObjectRecord/timelineCalendarEvents/*/title` x4 (value; "One-on-One Meeting" / "FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED")<br>member: `getTimelineCalendarEventsFromObjectRecord/timelineCalendarEvents/*/visibility` x4 (value; "SHARE_EVERYTHING" / "METADATA") |
| CurrentUserSessions | only where the control differs too | admin: `currentUserSessions/*/createdAt` [control too] x2 (value; "2026-11-19T10:07:39.566Z" / "2026-11-20T05:08:31.290Z")<br>admin: `currentUserSessions/*/expiresAt` [control too] x2 (value; "2027-05-18T10:07:39.565Z" / "2027-05-19T05:08:31.289Z")<br>admin: `currentUserSessions/*/id` [control too] x2 (value; "e87882ca-8f99-4adf-86ba-ef07a9a223d8" / "1de6b48d-66a2-4eac-bf31-cfb9a62db7fc")<br>admin: `currentUserSessions/*/lastActiveAt` [control too] x2 (value; "2026-11-19T10:07:39.565Z" / "2026-11-20T05:08:31.289Z")<br>admin: `currentUserSessions` [control too] x1 (list length; 61 / 2)<br>admin: `currentUserSessions/*/userAgent` [control too] x1 (value; "(121 bytes)" / null) |
| FindAllViews | only where the control differs too | admin: `getViews/*/viewGroups/*/createdAt` [control too] x10 (value; "2026-11-19T09:44:23.279Z" / "2026-11-19T10:27:56.758Z")<br>admin: `getViews/*/viewGroups/*/id` [control too] x10 (value; "87d73b69-b105-421f-8dc8-f12639bdfe0b" / "c87df33a-f462-4bb5-9dfd-ddfb427043a4")<br>admin: `getViews/*/viewGroups/*/updatedAt` [control too] x10 (value; "2026-11-19T09:44:23.279Z" / "2026-11-19T10:27:56.758Z")<br>admin: `getViews/*/viewFields/*/updatedAt` [control too] x8 (value; "2026-11-19T09:34:29.925Z" / "2026-11-19T10:21:55.290Z")<br>guest: `getViews/*/viewGroups/*/createdAt` [control too] x10 (value; "2026-11-19T09:44:23.279Z" / "2026-11-19T10:27:56.758Z")<br>guest: `getViews/*/viewGroups/*/id` [control too] x10 (value; "87d73b69-b105-421f-8dc8-f12639bdfe0b" / "c87df33a-f462-4bb5-9dfd-ddfb427043a4")<br>guest: `getViews/*/viewGroups/*/updatedAt` [control too] x10 (value; "2026-11-19T09:44:23.279Z" / "2026-11-19T10:27:56.758Z")<br>guest: `getViews/*/viewFields/*/updatedAt` [control too] x8 (value; "2026-11-19T09:34:29.925Z" / "2026-11-19T10:21:55.290Z")<br>member: `getViews/*/viewGroups/*/createdAt` [control too] x10 (value; "2026-11-19T09:44:23.279Z" / "2026-11-19T10:27:56.758Z")<br>member: `getViews/*/viewGroups/*/id` [control too] x10 (value; "87d73b69-b105-421f-8dc8-f12639bdfe0b" / "c87df33a-f462-4bb5-9dfd-ddfb427043a4")<br>member: `getViews/*/viewGroups/*/updatedAt` [control too] x10 (value; "2026-11-19T09:44:23.279Z" / "2026-11-19T10:27:56.758Z")<br>member: `getViews/*/viewFields/*/updatedAt` [control too] x8 (value; "2026-11-19T09:34:29.925Z" / "2026-11-19T10:21:55.290Z") |
| FindMinimalMetadata | only where the control differs too | admin: `minimalMetadata/collectionHashes/*/hash` [control too] x6 (value; "7ee44a00-da76-410e-b490-99f49327b096" / "4c1fca05-6342-4a98-84db-6a52565a8b68")<br>guest: `minimalMetadata/collectionHashes/*/hash` [control too] x6 (value; "7ee44a00-da76-410e-b490-99f49327b096" / "4c1fca05-6342-4a98-84db-6a52565a8b68")<br>member: `minimalMetadata/collectionHashes/*/hash` [control too] x6 (value; "7ee44a00-da76-410e-b490-99f49327b096" / "4c1fca05-6342-4a98-84db-6a52565a8b68") |
| GenerateFrontComponentApplicationTokenPair | only where the control differs too | admin: `generateFrontComponentApplicationTokenPair/applicationAccessToken/expiresAt` [control too] x2 (value; "2026-11-19T10:37:44.187Z" / "2026-11-20T05:38:42.767Z")<br>admin: `generateFrontComponentApplicationTokenPair/applicationRefreshToken/expiresAt` [control too] x2 (value; "2027-01-18T10:07:44.187Z" / "2027-01-19T05:08:42.767Z")<br>guest: `generateFrontComponentApplicationTokenPair/applicationAccessToken/expiresAt` [control too] x2 (value; "2026-11-19T10:37:44.187Z" / "2026-11-20T05:45:25.152Z")<br>guest: `generateFrontComponentApplicationTokenPair/applicationRefreshToken/expiresAt` [control too] x2 (value; "2027-01-18T10:07:44.187Z" / "2027-01-19T05:15:25.152Z")<br>member: `generateFrontComponentApplicationTokenPair/applicationAccessToken/expiresAt` [control too] x2 (value; "2026-11-19T10:37:44.187Z" / "2026-11-20T05:51:47.933Z")<br>member: `generateFrontComponentApplicationTokenPair/applicationRefreshToken/expiresAt` [control too] x2 (value; "2027-01-18T10:07:44.187Z" / "2027-01-19T05:21:47.933Z") |
| GetAgentChatChannelSummaries | by caller | member: `agentChatChannelSummaries/*/assignedToMeCount` [not in control] x6 (value; 0 / 1) |
| GetAgentChatOpenThreadsSummary | by caller | admin: `agentChatOpenThreadsSummary/hasUnreadOpenThread` [not in control] x4 (value; true / false)<br>admin: `agentChatOpenThreadsSummary/needsInputThreadCount` [not in control] x4 (value; 7 / 0)<br>admin: `agentChatOpenThreadsSummary/openThreadCount` [not in control] x4 (value; 15 / 0)<br>admin: `agentChatOpenThreadsSummary/unassignedThreadCount` [not in control] x4 (value; 15 / 0)<br>admin: `agentChatOpenThreadsSummary/unreadOpenThreadCount` [not in control] x4 (value; 1 / 0)<br>member: `agentChatOpenThreadsSummary/assignedThreadCount` [not in control] x4 (value; 0 / 1)<br>member: `agentChatOpenThreadsSummary/assignedToMeThreadCount` [not in control] x4 (value; 0 / 1)<br>member: `agentChatOpenThreadsSummary/hasUnreadOpenThread` [not in control] x4 (value; true / false)<br>member: `agentChatOpenThreadsSummary/needsInputThreadCount` [not in control] x4 (value; 7 / 0)<br>member: `agentChatOpenThreadsSummary/openThreadCount` [not in control] x4 (value; 15 / 1)<br>member: `agentChatOpenThreadsSummary/unassignedThreadCount` [not in control] x4 (value; 15 / 0)<br>member: `agentChatOpenThreadsSummary/unreadOpenThreadCount` [not in control] x4 (value; 1 / 0) |
| GetCurrentUser | by caller | admin: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/canCreateAllRecords` [not in control] x4 (value; false / true)<br>admin: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/canDestroyAllRecords` [not in control] x4 (value; false / true)<br>admin: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/canSoftDeleteAllRecords` [not in control] x4 (value; false / true)<br>admin: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/canUpdateAllRecords` [not in control] x4 (value; false / true)<br>admin: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/uneditableFields` [not in control] x4 (list length; 2 / 1)<br>admin: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/uneditableFields/*` [not in control] x4 (value; "a0474805-365e-4695-9eb4-1561a89493da" / "d3fdc671-7e33-4434-b7da-fc7922245831")<br>admin: `currentUser/currentUserWorkspace/id` [not in control] x2 (value; "20202020-9e3b-46d4-a556-88b9ddc2b035" / "20202020-1e7c-43d9-a5db-685b5069d816")<br>admin: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/canReadAllRecords` [not in control] x2 (value; false / true)<br>guest: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/canCreateAllRecords` [not in control] x32 (value; true / false)<br>guest: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/canDestroyAllRecords` [not in control] x32 (value; true / false)<br>guest: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/canSoftDeleteAllRecords` [not in control] x32 (value; true / false)<br>guest: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/canUpdateAllRecords` [not in control] x32 (value; true / false)<br>guest: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/canReadAllRecords` [not in control] x8 (value; true / false)<br>guest: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/uneditableFields` [not in control] x4 (list length; 2 / 1)<br>guest: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/uneditableFields/*` [not in control] x4 (value; "a0474805-365e-4695-9eb4-1561a89493da" / "d3fdc671-7e33-4434-b7da-fc7922245831")<br>guest: `currentUser/currentUserWorkspace/id` [not in control] x2 (value; "20202020-9e3b-46d4-a556-88b9ddc2b035" / "20202020-7169-42cf-bc47-1cfef15264b1")<br>member: `currentUser/currentUserWorkspace/permissionFlags/*` [not in control] x24 (value; "API_KEYS_AND_WEBHOOKS" / "AI")<br>member: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/canCreateAllRecords` [not in control] x10 (value; true / false)<br>member: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/canDestroyAllRecords` [not in control] x10 (value; true / false)<br>member: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/canSoftDeleteAllRecords` [not in control] x10 (value; true / false)<br>member: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/canUpdateAllRecords` [not in control] x10 (value; true / false)<br>member: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/canReadAllRecords` [not in control] x6 (value; true / false)<br>member: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/uneditableFields` [not in control] x4 (list length; 2 / 1)<br>member: `currentUser/currentUserWorkspace/objectRecordsPermissions/*/uneditableFields/*` [not in control] x4 (value; "a0474805-365e-4695-9eb4-1561a89493da" / "d3fdc671-7e33-4434-b7da-fc7922245831") |
| MyCalendarChannels | by caller | admin: `myCalendarChannels` [not in control] x28 (list length; 3 / 1)<br>admin: `myCalendarChannels/*/connectedAccountId` [not in control] x28 (value; "20202020-9ac0-4390-9a1a-ab4d2c4e1bb7" / "20202020-b5c7-46f0-bf5c-3f4e4b3f7c1a")<br>admin: `myCalendarChannels/*/handle` [not in control] x28 (value; "<e-mail>" / "<e-mail>")<br>admin: `myCalendarChannels/*/id` [not in control] x28 (value; "20202020-a40f-4faf-bb9f-c6f9945b8203" / "20202020-a40f-4faf-bb9f-c6f9945b8208")<br>admin: `myCalendarChannels/*/syncStageStartedAt` [not in control] x28 (value; "2026-11-18T17:10:00.256Z" / "2026-11-18T17:10:00.715Z")<br>admin: `myCalendarChannels/*/updatedAt` [not in control] x28 (value; "2026-11-18T17:10:00.280Z" / "2026-11-18T17:10:00.725Z")<br>admin: `myCalendarChannels/*/visibility` [not in control] x28 (value; "METADATA" / "SHARE_EVERYTHING")<br>guest: `myCalendarChannels` [not in control] x1 (list length; 3 / 1)<br>guest: `myCalendarChannels/*/connectedAccountId` [not in control] x1 (value; "20202020-9ac0-4390-9a1a-ab4d2c4e1bb7" / "20202020-cafc-4323-908d-e5b42ad69fdf")<br>guest: `myCalendarChannels/*/handle` [not in control] x1 (value; "<e-mail>" / "<e-mail>")<br>guest: `myCalendarChannels/*/id` [not in control] x1 (value; "20202020-a40f-4faf-bb9f-c6f9945b8203" / "20202020-a40f-4faf-bb9f-c6f9945b8205")<br>guest: `myCalendarChannels/*/syncStageStartedAt` [not in control] x1 (value; "2026-11-18T17:10:00.256Z" / "2026-11-18T17:10:00.573Z")<br>guest: `myCalendarChannels/*/updatedAt` [not in control] x1 (value; "2026-11-18T17:10:00.280Z" / "2026-11-18T17:10:00.607Z")<br>member: `myCalendarChannels` [not in control] x23 (list length; 3 / 1)<br>member: `myCalendarChannels/*/connectedAccountId` [not in control] x23 (value; "20202020-9ac0-4390-9a1a-ab4d2c4e1bb7" / "20202020-0cc8-4d60-a3a4-803245698908")<br>member: `myCalendarChannels/*/handle` [not in control] x23 (value; "<e-mail>" / "<e-mail>")<br>member: `myCalendarChannels/*/id` [not in control] x23 (value; "20202020-a40f-4faf-bb9f-c6f9945b8203" / "20202020-a40f-4faf-bb9f-c6f9945b8204")<br>member: `myCalendarChannels/*/syncStageStartedAt` [not in control] x23 (value; "2026-11-18T17:10:00.256Z" / "2026-11-18T17:10:00.430Z")<br>member: `myCalendarChannels/*/updatedAt` [not in control] x23 (value; "2026-11-18T17:10:00.280Z" / "2026-11-18T17:10:00.448Z")<br>member: `myCalendarChannels/*/visibility` [not in control] x23 (value; "METADATA" / "SHARE_EVERYTHING") |
| MyConnectedAccounts | by caller | admin: `myConnectedAccounts/*/handle` [not in control] x120 (value; "<e-mail>" / "<e-mail>")<br>admin: `myConnectedAccounts/*/id` [not in control] x120 (value; "20202020-5a1e-4b2c-9d3e-100000000001" / "20202020-b5c7-46f0-bf5c-3f4e4b3f7c1a")<br>admin: `myConnectedAccounts/*/provider` [not in control] x120 (value; "email_group" / "google")<br>admin: `myConnectedAccounts/*/scope` [not in control] x90 (value; "WORKSPACE" / "USER")<br>admin: `myConnectedAccounts/*/authFailedAt` [not in control] x60 (value; null / "2026-11-18T17:10:00.729Z")<br>admin: `myConnectedAccounts/*/updatedAt` [not in control] x60 (value; "2026-11-18T17:05:39.843Z" / "2026-11-18T17:10:00.730Z")<br>admin: `myConnectedAccounts/*/userWorkspaceId` [not in control] x60 (value; "20202020-9e3b-46d4-a556-88b9ddc2b035" / "20202020-1e7c-43d9-a5db-685b5069d816")<br>admin: `myConnectedAccounts/*/archivedAt` [not in control] x30 (value; "2026-11-18T17:05:40.450Z" / null)<br>guest: `myConnectedAccounts/*/handle` [not in control] x12 (value; "<e-mail>" / "<e-mail>")<br>guest: `myConnectedAccounts/*/id` [not in control] x12 (value; "20202020-5a1e-4b2c-9d3e-100000000001" / "20202020-cafc-4323-908d-e5b42ad69fdf")<br>guest: `myConnectedAccounts/*/authFailedAt` [not in control] x6 (value; null / "2026-11-18T17:10:00.627Z")<br>guest: `myConnectedAccounts/*/provider` [not in control] x6 (value; "email_group" / "google")<br>guest: `myConnectedAccounts/*/scope` [not in control] x6 (value; "WORKSPACE" / "USER")<br>guest: `myConnectedAccounts/*/updatedAt` [not in control] x6 (value; "2026-11-18T17:05:39.843Z" / "2026-11-18T17:10:00.627Z")<br>guest: `myConnectedAccounts/*/userWorkspaceId` [not in control] x6 (value; "20202020-9e3b-46d4-a556-88b9ddc2b035" / "20202020-7169-42cf-bc47-1cfef15264b1")<br>guest: `myConnectedAccounts` [not in control] x3 (list length; 5 / 4)<br>member: `myConnectedAccounts/*/handle` [not in control] x100 (value; "<e-mail>" / "<e-mail>")<br>member: `myConnectedAccounts/*/id` [not in control] x100 (value; "20202020-5a1e-4b2c-9d3e-100000000001" / "20202020-0cc8-4d60-a3a4-803245698908")<br>member: `myConnectedAccounts/*/provider` [not in control] x100 (value; "email_group" / "google")<br>member: `myConnectedAccounts/*/authFailedAt` [not in control] x50 (value; null / "2026-11-18T17:10:00.452Z")<br>member: `myConnectedAccounts/*/scope` [not in control] x50 (value; "WORKSPACE" / "USER")<br>member: `myConnectedAccounts/*/updatedAt` [not in control] x50 (value; "2026-11-18T17:05:39.843Z" / "2026-11-18T17:10:00.453Z")<br>member: `myConnectedAccounts/*/userWorkspaceId` [not in control] x50 (value; "20202020-9e3b-46d4-a556-88b9ddc2b035" / "20202020-3957-4908-9c36-2929a23f8353")<br>member: `myConnectedAccounts` [not in control] x25 (list length; 5 / 4) |
| MyMessageChannels | by caller | admin: `myMessageChannels` [not in control] x28 (list length; 5 / 3)<br>admin: `myMessageChannels/*/connectedAccount/handle` [not in control] x28 (value; "<e-mail>" / "<e-mail>")<br>admin: `myMessageChannels/*/connectedAccount/id` [not in control] x28 (value; "20202020-9ac0-4390-9a1a-ab4d2c4e1bb7" / "20202020-b5c7-46f0-bf5c-3f4e4b3f7c1a")<br>admin: `myMessageChannels/*/connectedAccountId` [not in control] x28 (value; "20202020-9ac0-4390-9a1a-ab4d2c4e1bb7" / "20202020-b5c7-46f0-bf5c-3f4e4b3f7c1a")<br>admin: `myMessageChannels/*/handle` [not in control] x28 (value; "<e-mail>" / "<e-mail>")<br>admin: `myMessageChannels/*/id` [not in control] x28 (value; "20202020-9b80-4c2c-a597-383db48de1d6" / "20202020-8c4d-4e71-a672-2e6a8c9f1b3d")<br>admin: `myMessageChannels/*/syncStageStartedAt` [not in control] x28 (value; "2026-11-18T17:07:00.111Z" / "2026-11-18T17:07:00.456Z")<br>admin: `myMessageChannels/*/updatedAt` [not in control] x28 (value; "2026-11-18T17:07:00.143Z" / "2026-11-18T17:07:00.487Z")<br>guest: `myMessageChannels` [not in control] x1 (list length; 5 / 3)<br>guest: `myMessageChannels/*/connectedAccount/handle` [not in control] x1 (value; "<e-mail>" / "<e-mail>")<br>guest: `myMessageChannels/*/connectedAccount/id` [not in control] x1 (value; "20202020-9ac0-4390-9a1a-ab4d2c4e1bb7" / "20202020-cafc-4323-908d-e5b42ad69fdf")<br>guest: `myMessageChannels/*/connectedAccountId` [not in control] x1 (value; "20202020-9ac0-4390-9a1a-ab4d2c4e1bb7" / "20202020-cafc-4323-908d-e5b42ad69fdf")<br>guest: `myMessageChannels/*/handle` [not in control] x1 (value; "<e-mail>" / "<e-mail>")<br>guest: `myMessageChannels/*/id` [not in control] x1 (value; "20202020-9b80-4c2c-a597-383db48de1d6" / "20202020-e2f1-49b5-85d2-5d3a3386990c")<br>guest: `myMessageChannels/*/syncStageStartedAt` [not in control] x1 (value; "2026-11-18T17:07:00.111Z" / "2026-11-18T17:07:00.334Z")<br>guest: `myMessageChannels/*/updatedAt` [not in control] x1 (value; "2026-11-18T17:07:00.143Z" / "2026-11-18T17:07:00.367Z")<br>member: `myMessageChannels` [not in control] x23 (list length; 5 / 3)<br>member: `myMessageChannels/*/connectedAccount/handle` [not in control] x23 (value; "<e-mail>" / "<e-mail>")<br>member: `myMessageChannels/*/connectedAccount/id` [not in control] x23 (value; "20202020-9ac0-4390-9a1a-ab4d2c4e1bb7" / "20202020-0cc8-4d60-a3a4-803245698908")<br>member: `myMessageChannels/*/connectedAccountId` [not in control] x23 (value; "20202020-9ac0-4390-9a1a-ab4d2c4e1bb7" / "20202020-0cc8-4d60-a3a4-803245698908")<br>member: `myMessageChannels/*/handle` [not in control] x23 (value; "<e-mail>" / "<e-mail>")<br>member: `myMessageChannels/*/id` [not in control] x23 (value; "20202020-9b80-4c2c-a597-383db48de1d6" / "20202020-5ffe-4b32-814a-983d5e4911cd")<br>member: `myMessageChannels/*/syncStageStartedAt` [not in control] x23 (value; "2026-11-18T17:07:00.111Z" / "2026-11-18T17:07:00.252Z")<br>member: `myMessageChannels/*/updatedAt` [not in control] x23 (value; "2026-11-18T17:07:00.143Z" / "2026-11-18T17:07:00.275Z") |

**Not comparable (9):** GetCoreWorkflow (distinct answers differ), AddQueryToEventStream (distinct answers equal), CheckUserExists (distinct answers equal), getAuthTokensFromLoginToken (distinct answers differ), GetLoginTokenFromCredentials (distinct answers differ), GetPublicWorkspaceDataByDomain (distinct answers equal), GetRecordPermissions (distinct answers differ), RemoveQueryFromEventStream (distinct answers equal), TrackAnalytics (distinct answers equal). **Asked by the baseline only:** (anonymous).

### 6.2 Record operations: what a caller changes in the answers

Record operations are every other `POST /graphql` of the two sessions: baseline 241, admin 249, guest 43, member 222, control 58 requests. Per other caller, against the baseline (a "pair" is two requests with the same identity; a request with no counterpart is not a difference: the other caller did not ask it, or asked it with other variables, for example its own member id or another row of a list):

| caller | pairs | equal | differing | an error in one answer only | requests with no counterpart (other / baseline) | difference kinds (paths x answers) | differing paths: also in the control / not in the control / the control did not ask |
|---|---|---|---|---|---|---|---|
| admin | 178 | 165 | 13 | 0 | 71 / 63 | {"value":134,"list length":13} | 11 / 17 / 2 (of 30) |
| guest | 34 | 34 | 0 | 0 | 9 / 207 | {} | 0 / 0 / 0 (of 0) |
| member | 160 | 149 | 11 | 0 | 62 / 81 | {"value":143,"list length":12} | 0 / 23 / 2 (of 25) |
| object-restricted-rerun | 58 | 56 | 2 | 0 | 0 / 183 | {"value":17,"list length":1} | (is the control) |

The record operations whose answers differ, per caller (paths with array positions as `*`):

| record operation | caller | pairs (equal / total) | differing paths |
|---|---|---|---|
| AggregateWorkflowRuns | admin | 0/1 | `workflowRuns/totalCount` [control too] x1 (value; 2 / 381) |
| AggregateWorkflowRuns | object-restricted-rerun | 0/1 | `workflowRuns/totalCount` x1 (value; 2 / 381) |
| CombinedFindManyRecords | admin | 5/6 | `calendarEvents/edges/*/node/title` x1 (value; "Code Review Session" / "FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED") |
| CombinedFindManyRecords | member | 5/6 | `calendarEvents/edges/*/node/title` x1 (value; "Code Review Session" / "FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED") |
| FindManyAgentChatThreads | admin | 0/2 | `agentChatThreads/edges/*/node/createdAt` [not in control] x12 (value; "2026-11-18T17:06:37.511Z" / "2026-11-18T17:06:37.027Z")<br>`agentChatThreads/edges/*/node/id` [not in control] x12 (value; "3316a66e-9a33-5afa-a712-6c3713ee4b11" / "20202020-0000-4000-8000-000000000023")<br>`agentChatThreads/edges/*/node/lastActivityAt` [not in control] x12 (value; "2026-11-18T17:06:37.613Z" / "2026-11-18T17:06:37.087Z")<br>`agentChatThreads/edges/*/node/lastMessageText` [not in control] x12 (value; "Qualify the lead" / "(111 bytes)")<br>`agentChatThreads/edges/*/node/title` [not in control] x12 (value; "Qualify the lead" / "October newsletter")<br>`agentChatThreads/edges/*/node/updatedAt` [not in control] x12 (value; "2026-11-18T17:06:37.611Z" / "2026-11-18T17:06:37.027Z") |
| FindManyAgentChatThreads | member | 0/2 | `agentChatThreads/edges/*/node/createdAt` [not in control] x14 (value; "2026-11-18T17:06:37.511Z" / "2026-11-18T17:06:37.027Z")<br>`agentChatThreads/edges/*/node/id` [not in control] x14 (value; "3316a66e-9a33-5afa-a712-6c3713ee4b11" / "20202020-0000-4000-8000-000000000023")<br>`agentChatThreads/edges/*/node/lastActivityAt` [not in control] x14 (value; "2026-11-18T17:06:37.613Z" / "2026-11-18T17:06:37.087Z")<br>`agentChatThreads/edges/*/node/lastMessageText` [not in control] x14 (value; "Qualify the lead" / "(111 bytes)")<br>`agentChatThreads/edges/*/node/title` [not in control] x14 (value; "Qualify the lead" / "October newsletter")<br>`agentChatThreads/edges/*/node/updatedAt` [not in control] x14 (value; "2026-11-18T17:06:37.611Z" / "2026-11-18T17:06:37.027Z") |
| FindManyWorkflowRuns | admin | 0/1 | `workflowRuns/edges/*/node/coreWorkflowId` [control too] x2 (value; "9e9259d6-6528-5544-999f-326cd8981c96" / "3b53a227-5094-5eef-a0d8-4dadd513e6c4")<br>`workflowRuns/edges/*/node/createdAt` [control too] x2 (value; "2026-11-18T17:06:37.709Z" / "2026-11-20T04:37:54.552Z")<br>`workflowRuns/edges/*/node/id` [control too] x2 (value; "c1720a63-562a-576c-9798-ef20916b2bf3" / "7ca7f444-5294-4332-943e-f7a527dacc57")<br>`workflowRuns/edges/*/node/name` [control too] x2 (value; "#1 - Draft renewal reminder" / "#379 - Create company when adding a new person")<br>`workflowRuns/edges/*/node/position` [control too] x2 (value; 0 / -379)<br>`workflowRuns/edges/*/node/status` [control too] x2 (value; "RUNNING" / "FAILED") |
| FindManyWorkflowRuns | object-restricted-rerun | 0/1 | `workflowRuns/edges/*/node/coreWorkflowId` x2 (value; "9e9259d6-6528-5544-999f-326cd8981c96" / "3b53a227-5094-5eef-a0d8-4dadd513e6c4")<br>`workflowRuns/edges/*/node/createdAt` x2 (value; "2026-11-18T17:06:37.709Z" / "2026-11-20T04:37:54.552Z")<br>`workflowRuns/edges/*/node/id` x2 (value; "c1720a63-562a-576c-9798-ef20916b2bf3" / "7ca7f444-5294-4332-943e-f7a527dacc57")<br>`workflowRuns/edges/*/node/name` x2 (value; "#1 - Draft renewal reminder" / "#379 - Create company when adding a new person")<br>`workflowRuns/edges/*/node/position` x2 (value; 0 / -379)<br>`workflowRuns/edges/*/node/status` x2 (value; "RUNNING" / "FAILED") |
| FindOneOpportunity | admin | 5/9 | `opportunity/calendarEventTargets/edges/*/node/calendarEvent/title` x4 (value; "One-on-One Meeting" / "FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED") |
| FindOneOpportunity | member | 5/9 | `opportunity/calendarEventTargets/edges/*/node/calendarEvent/title` x4 (value; "One-on-One Meeting" / "FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED") |
| FindOnePerson | admin | 24/28 | `person/calendarEventParticipants/edges/*/node/calendarEvent/title` [not in control] x4 (value; "One-on-One Meeting" / "FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED")<br>`person/calendarEventTargets/edges/*/node/calendarEvent/title` [not in control] x4 (value; "One-on-One Meeting" / "FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED") |
| FindOnePerson | member | 25/29 | `person/calendarEventParticipants/edges/*/node/calendarEvent/title` [not in control] x4 (value; "One-on-One Meeting" / "FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED")<br>`person/calendarEventTargets/edges/*/node/calendarEvent/title` [not in control] x4 (value; "One-on-One Meeting" / "FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED") |

Reading the table (my reading): a list of people, companies or opportunities, an aggregate over them, and a single record that the caller can read, are equal between the roles in every pair that exists; what differs is (a) the object `agentChatThread`, whose list is the caller's own (viewer-scoped, as `viewer-scope.json` says), (b) the title and description of a calendar event, which the answers of Admin and Member carry as the string `FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED` where the baseline's carry the text (the non-record answer `GetTimelineCalendarEventsFromObjectRecord` shows the event's `visibility` as `SHARE_EVERYTHING` in the baseline's answer and `METADATA` in theirs), and (c) values that also differ between two recordings of the same caller (workflow runs, ids and timestamps). **No answer of a record operation differed by an error in one of the two and not in the other (the pairs with an error in one only: 0); the only list whose length differs between callers and not between two recordings of the same caller is `agentChatThreads` (17 in the baseline's, 6 in admin's, 7 in member's).** Guest's recording stopped too early to carry most record lists that exist in the baseline (its pairs, 34, are all equal).

## 7. Where the specification was not what the reference does

- The specification expects the seeded members to sign in with "the seed's password convention", read as the member's own e-mail (the demo user's password is its e-mail). The reference accepts the **demo user's password for every seeded member I tried** (section 5).
- The demo user's role is "Object-restricted", not an Admin role; "roles that differ from the demo user's" are therefore Admin, Guest, Member, Impersonate-only (and "Standard role", with no member).
- The reference limits a query to 2000 fields; a full selection of `currentUser` and `currentWorkspace` is refused (section 2). The parts are an addition.
- The two session scripts do not run to the end for every role (section 5): the recipes assume the navigation and the tab-bar height of the demo user. The recordings of Guest and the control's `03-record-pages` are prefixes.
- Callers are named by role. E-mail addresses in the example values of the tables above are shown as `<e-mail>`; the recorded answers and recordings hold them (the reference holds demo data only).

## 8. Limits

- The reference was asked at `http://127.0.0.1:3411` only, with at most 30 requests a minute per script (another worker used the same key). The time of the introspection is in `introspection.json` (`taken`); time-dependent answers differ between the key's and the session's ask for that reason alone (`getUsageAnalytics`).
- "Same" is a comparison of two recordings of two to five sessions, not a proof: an operation that the sessions ask with one set of variables is compared with those only.
- Upstream was read only by `mutation-list.mjs`, which never opens a file listed in `docs/enterprise-files.txt` or carrying an Enterprise licence header.
