# The surface: what the gateway answers, and what is decided about the rest (WP-085)

Every operation of the released frontend ends somewhere: served, served in part, refused under a decision, planned in a package, or
undecided with a question. Nothing here is counted by hand.

| part | where |
|---|---|
| the frontend's operations | `corpus/tools/frontend-operations.mjs` reads them from the release's tag (never a file marked Enterprise) into `contract/<release>/frontend/operations.json` |
| what the gateway does with a root field | `eck-crm surface` (JSON): read from the tables the router decides by, in the router's order (`crates/crm-gateway/src/surface.rs`) |
| what is decided about a field that is not served | `compat/surface-decisions.toml`, embedded in the gateway |
| the tables below | `corpus/tools/surface-map.mjs` joins the three |

**To run it again**: `./wt.sh runfree <tree> surface bash corpus/round/surface.sh` after a build (compares; exits 1 when a table changed or an
operation is unknown), with `write` at the end to put the new tables here. After a change of the frontend's release run
`frontend-operations.mjs` first.

**What keeps it true.** `tests/surface.rs` starts a gateway set up as the product runs and asks it all root fields of the released schema
and all listed fields of the other two endpoints: each answer must be what the listing says, the general refusal must end with the
field's decision. A served field with a decision, or a field without either, fails a test of `surface.rs`.

## The classes

| class | meaning |
|---|---|
| `enterprise` | upstream implements it in files marked Enterprise: never read, never served |
| `billing` | the billing of the vendor's cloud |
| `cloud` | the vendor's cloud only: its domains, its marketplace registry, its telemetry |
| `outside-service` | needs a mail, map, enrichment, AI or code-running service a deployment of ours does not have |
| `node-admin` | administration of the Node deployment: its queues, configuration variables, health |
| `planned` | the package named will serve it |
| `undecided` | nobody has decided: the question is in the reason |

**native** is an answer to every argument and every selection the schema allows; a read by id is native too, though an id that is not stored
is refused by name where no recording shows the reference's words. **partial** leaves out what its condition names (listed below). A field
refused by a sentence of its own keeps that sentence, unchanged; its class shows only here and in `eck-crm surface`.

## What a refusal says

The general refusal gained the decision at its end; the code (`eck_unsupported`), the status 200 and the beginning are as before. A
document of several root fields names each decided one, at most five. The words before, in `errors[0].message`:

- a query (**Q**): `not served natively: not served natively, and no reference server is configured to forward it to (ECK_CRM_UPSTREAM is not set)`
- a mutation of `/metadata` (**M**): `not served natively: a forwarded /metadata mutation: <field>; it would be forwarded, and no reference server is configured to forward it to (ECK_CRM_UPSTREAM is not set): nothing is marked`

One field of each class, as a gateway of before and one of WP-085 answered it over copies of one store (2026-12-25, an API key):

| class | asked | before | after |
|---|---|---|---|
| enterprise | `/metadata` `validationRules` | Q | Q and `` ; `validationRules`: enterprise: validation rules on records `` |
| billing | `/metadata` `billingPlans` | Q | Q and `` ; `billingPlans`: billing: subscriptions, plans, credits and payment `` |
| cloud | `/metadata` `syncMarketplaceCatalog` | M | M and `` ; `syncMarketplaceCatalog`: cloud: the marketplace's catalogue is the vendor's registry `` |
| outside-service | `/metadata` `getAutoCompleteAddress` | Q | Q and `` ; `getAutoCompleteAddress`: outside-service: addresses are completed by an outside map service `` |
| node-admin | `/admin-panel` `getConfigVariablesGrouped` | HTTP 404 `Cannot POST /admin-panel` | Q and `` ; `getConfigVariablesGrouped`: node-admin: the configuration variables of the Node server `` |
| planned | `/metadata` `createFileUpload` | M | M and `` ; `createFileUpload`: planned (WP-078): uploads of files, logos and pictures `` |
| planned | `/graphql` `coreWorkflows` | Q | Q and `` ; `coreWorkflows`: planned (WP-091): workflows, their versions, runs and steps `` |
| undecided | `/metadata` `barChartData` | Q | Q and `` ; `barChartData`: undecided: the data of a dashboard's chart, computed over records. WP-075 (page layouts), or a package of its own on the group-by engine? `` |

Refusals with a sentence of their own (`search`, `myConnectedAccounts`, `renewToken` were asked) are the same bytes as before.

`/admin-panel` was answered by the file server; it is one of the server's paths now and refused like the other two endpoints.

## Against the count by hand

The count by hand of 2026-12-25 and this map agree field by field, but for two fields of `/metadata`:

| | by hand | here | why |
|---|---|---|---|
| `onEventSubscription` | native | partial | only the events of view writes are ever sent |
| `getViewFilterGroup` | unhandled | native | served since WP-085 |

So of `/metadata` 49 are native in both and 41 partial instead of 40; of the operations 35 are native instead of 36 and 38 partial instead
of 37 (the subscription moved; the frontend never asks `getViewFilterGroup`). By hand four more fields counted as refused by name
(`getUsageAnalytics`, `findWorkspaceAiStats`, `getToolIndex`, `objectRecordCounts`): their reasons are in `workspace-state.json`, but the
router gave them the general refusal. The two operations the map does not count are placeholders of the frontend.

## The map

<!-- surface-map: begin -->
Release v2.74.0. The gateway as the product runs it: native records, state, identity, start-up and writes on; no reference server configured.

**Operations of the frontend, by area** (500; 2 more are placeholders that are never answered). An operation counts where its least served root field stands.

| area | operations | native | partial | enterprise | billing | cloud | outside-service | node-admin | planned | undecided | unknown |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| admin panel | 64 |  |  | 11 | 6 | 1 |  | 17 | 29 |  |  |
| live updates (event stream) | 3 | 2 | 1 |  |  |  |  |  |  |  |  |
| billing and enterprise licence | 31 | 2 |  | 7 | 18 |  |  |  |  | 4 |  |
| current user, start-up and workspace settings | 15 |  | 2 |  |  | 1 | 1 |  | 8 | 3 |  |
| SSO and security | 32 | 2 | 1 | 8 |  |  |  |  | 17 | 4 |  |
| sign-in and sign-up | 19 | 4 |  |  |  |  |  |  | 11 | 4 |  |
| applications and logic functions | 72 | 6 | 7 |  |  | 4 |  |  | 53 | 2 |  |
| API keys and webhooks | 15 |  | 3 |  |  |  |  |  | 12 |  |  |
| AI and agents | 54 | 7 |  |  |  |  |  |  | 47 |  |  |
| email campaigns and messaging channels out | 15 | 1 |  |  |  |  |  |  | 11 | 3 |  |
| accounts: mail and calendar | 28 |  |  |  |  |  |  |  | 25 | 3 |  |
| roles, permissions and record sharing | 16 | 1 | 2 | 5 |  |  |  |  | 7 | 1 |  |
| geo map | 2 |  |  |  |  |  | 2 |  |  |  |  |
| domains (custom, public, emailing) | 9 | 3 |  |  |  | 5 | 1 |  |  |  |  |
| workflows | 36 |  |  |  |  |  |  |  | 34 | 2 |  |
| members and invitations | 13 | 1 |  |  |  |  |  |  | 11 | 1 |  |
| onboarding and workspace creation | 7 |  |  |  |  |  |  |  | 7 |  |  |
| page layouts and dashboards | 16 | 2 | 3 |  |  |  |  |  | 8 | 3 |  |
| views, filters and sorts | 18 |  | 18 |  |  |  |  |  |  |  |  |
| favorites and navigation | 5 |  | 1 |  |  |  |  |  | 4 |  |  |
| data model settings (objects, fields, indexes, validation) | 21 | 2 |  | 8 |  |  |  |  | 11 |  |  |
| files, attachments, import and export | 3 |  |  |  |  |  |  |  | 3 |  |  |
| search, timeline and activities | 4 | 1 |  |  |  |  |  |  | 1 | 2 |  |
| lab, feature flags and analytics | 2 | 1 |  |  |  |  |  |  | 1 |  |  |
| **total** | 500 | 35 | 38 | 39 | 24 | 11 | 4 | 17 | 300 | 32 |  |

**Root fields, by endpoint** (`/metadata`: all of the released schema; the other two: upstream's resolvers and the frontend's operations).

| endpoint | fields | native | partial | enterprise | billing | cloud | outside-service | node-admin | planned | undecided | unknown |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `/metadata` | 500 | 49 | 41 | 32 | 19 | 9 | 6 |  | 290 | 54 |  |
| `/graphql` | 55 |  |  |  |  |  |  |  | 50 | 5 |  |
| `/admin-panel` | 64 |  |  | 11 | 6 | 1 |  | 17 | 29 |  |  |
| **total** | 619 | 49 | 41 | 43 | 25 | 10 | 6 | 17 | 369 | 59 |  |

Of the 529 fields that are not served, 29 are refused by a sentence of their own, the others by the general one with the decision.

**Planned, by package.**

| package | operations | root fields |
|---|---:|---:|
| WP-074 | 1 | 1 |
| WP-075 | 12 | 23 |
| WP-076 | 10 | 13 |
| WP-077 | 43 | 44 |
| WP-078 | 4 | 7 |
| WP-080 |  | records: FindDuplicates, records: MergeMany |
| WP-082 | 13 | 14 |
| WP-083 | 1 | 1 |
| WP-091 | 32 | 33 |
| WP-092 | 36 | 47 |
| WP-093 | 56 | 69 |
| WP-094 | 63 | 87 |
| WP-095 | 29 | 30 |

**Record operations** (`/graphql`, every object; the frontend makes 20 documents of them at run time, which are not counted above).

| method | answer |
|---|---|
| FindMany | partial: a filter, an order or a selection the engine does not know is refused by name |
| FindOne | partial: a filter, an order or a selection the engine does not know is refused by name |
| FindDuplicates | refused: the FindDuplicates operation; planned (WP-080): duplicates of a record and their merge |
| GroupBy | partial: a filter, an order or a selection the engine does not know is refused by name |
| CreateOne | partial: no side effect of the write besides the record itself (WP-073); a value or a relation the engine does not know is refused by name |
| CreateMany | partial: no side effect of the write besides the record itself (WP-073); a value or a relation the engine does not know is refused by name |
| UpdateOne | partial: no side effect of the write besides the record itself (WP-073); a value or a relation the engine does not know is refused by name |
| UpdateMany | partial: no side effect of the write besides the record itself (WP-073); a value or a relation the engine does not know is refused by name |
| DeleteOne | partial: no side effect of the write besides the record itself (WP-073); a value or a relation the engine does not know is refused by name |
| DeleteMany | partial: no side effect of the write besides the record itself (WP-073); a value or a relation the engine does not know is refused by name |
| DestroyOne | partial: no side effect of the write besides the record itself (WP-073); a value or a relation the engine does not know is refused by name |
| DestroyMany | partial: no side effect of the write besides the record itself (WP-073); a value or a relation the engine does not know is refused by name |
| RestoreOne | partial: no side effect of the write besides the record itself (WP-073); a value or a relation the engine does not know is refused by name |
| RestoreMany | partial: no side effect of the write besides the record itself (WP-073); a value or a relation the engine does not know is refused by name |
| MergeMany | refused: the MergeMany operation; planned (WP-080): duplicates of a record and their merge |

**Served in part: what is refused.**

- `currentWorkspace`: as it was imported, not as `currentUser` composes it; not with ApplicationVariable.isSecret, ApplicationVariable.value, FrontComponent.applicationTokenPair, Role.workspaceMembers, Workspace.databaseSchema selected
- `createView`, `updateView`, `destroyView`, `updateViewField`, `createManyViewFields`, `destroyViewField`, `createViewSort`, `updateViewSort`, `destroyViewSort`, `createViewFilterGroup`, `updateViewFilterGroup`, `destroyViewFilterGroup`, `createViewFilter`, `updateViewFilter`, `destroyViewFilter`, `createManyViewGroups`, `updateManyViewGroups`: in the shapes the reference was recorded in, one per document, on a table or board view of the workspace; anything else is refused by name
- `getViewFieldGroups`: not for a view written on this server
- `findManyApplications`: not with ApplicationVariable.isSecret, ApplicationVariable.value, FrontComponent.applicationTokenPair, Role.workspaceMembers selected
- `frontComponents`, `commandMenuItems`, `commandMenuItem`: not with FrontComponent.applicationTokenPair selected
- `navigationMenuItems`, `navigationMenuItem`: not with NavigationMenuItem.targetRecordIdentifier (unless it is null) selected
- `getRoles`, `getRole`, `apiKeys`, `getApiKeyRoles`: not with Role.workspaceMembers selected
- `webhooks`: not with Role.workspaceMembers, Webhook.secret selected
- `objects`: not with filter; paging: only a page that holds the whole list
- `getPageLayouts`: not with objectMetadataId
- `fields`: not with paging, filter
- `findManyMarketplaceApps`: not with universalIdentifiers
- `getViewSorts`, `getViewFilterGroups`, `getViewFilters`, `getViewGroups`: not with viewId
- `getViews`: one argument at a time
- `onEventSubscription`: the stream carries what view writes change; no record event and no queue job is ever sent (WP-079)
- `currentUser`: to a session only; not with `userWorkspaces`, `workspaces` or the view lists of `currentWorkspace` selected; not for a role whose permissions cannot be computed

**Undecided: the questions.**

- `testWorkflowCodeStep`, `workflowCodeStepAvailablePackages` (2 fields, 2 operations): runs code a user wrote. An outside service, or the runtime of WP-094?
- `generateSignedDpa`, `dpaAgreements`, `dpaPreview` (3 fields, 3 operations): the data processing agreement with the vendor. Cloud (refused), or an answer that there is none?
- `githubClaimAuthorizationUrl`, `installMarketplaceApp` (2 fields, 1 operation): an application installed from the vendor's marketplace, or claimed through GitHub. Cloud (the vendor's registry), or WP-094?
- `applicationConnectedAccounts`, `appMessageChannels`, `appMessageFolders`, `createAppMessageChannel`, `updateAppMessageChannel`, `deleteAppMessageChannel`, `syncAppMessageFolders`, `ingestAppMessages`, `markAppChannelThreadAsRead`, `sendAppChannelMessage`, `startAppChannelConversation` (11 fields, 4 operations): an application's own message channels, for example a chat service. WP-092 (channels) or WP-094 (applications)?
- `createObjectEvent` (1 field, 0 operations): an event an application or a page reports into the event log, whose reading is an Enterprise file. Enterprise, or WP-094?
- `createCommandMenuItem`, `updateCommandMenuItem`, `resetCommandMenuItem`, `deleteCommandMenuItem` (4 fields, 2 operations): command menu items are read, not written. WP-075 (with navigation), or WP-094 (applications bring them)?
- `usageQuotaScopeConsumption`, `createUsageLimit`, `updateUsageLimit`, `deleteUsageLimit` (4 fields, 4 operations): limits on the use of AI and workflow credits: their settings are not Enterprise files upstream, their enforcement is. Written with WP-093, or refused as billing?
- `upsertWebPushSubscription`, `updateInboxNotificationSettings` (2 fields, 2 operations): notifications pushed to a browser go through the browser vendor's service. An outside service, or WP-093 (the inbox)?
- `deleteView`, `createViewField`, `deleteViewField`, `updateViewFieldGroup`, `createViewFieldGroup`, `createManyViewFieldGroups`, `deleteViewFieldGroup`, `destroyViewFieldGroup`, `deleteViewSort`, `deleteViewFilterGroup`, `deleteViewFilter`, `createViewGroup`, `updateViewGroup`, `deleteViewGroup`, `destroyViewGroup` (15 fields, 0 operations): refused by name since WP-064 (decision 1): a soft delete that the API can never finish, a view field group, or a mutation the stock frontend does not send. Is that decision a class of its own, or does WP-075 serve them?
- `renewToken` (1 field, 0 operations): refused by name since WP-065 (decision 3): the stock frontend never sends it. Is that decision a class of its own?
- `signIn`, `verifyEmailAndGetWorkspaceAgnosticToken`, `generateTransientToken`, `getAuthTokensFromSSOExchangeToken` (4 fields, 4 operations): sign-in to no workspace yet (one address for many workspaces, or an outside identity provider). Cloud only, or WP-082?
- `updateTimelineActivityType`, `resetTimelineActivityType` (2 fields, 2 operations): switching a type of timeline activity on and off. WP-073 (timeline activities), or WP-076 (the settings of the data model)?
- `recordPermissions` (1 field, 1 operation): the caller's permission on a single record: the service behind it is an Enterprise file upstream, yet the frontend asks it in every workspace. Refused as enterprise, or answered from what the reference is observed to say (WP-084)?
- `pieChartData`, `lineChartData`, `barChartData` (3 fields, 3 operations): the data of a dashboard's chart, computed over records. WP-075 (page layouts), or a package of its own on the group-by engine?
- `callRecordingIdForCalendarEvent`, `callRecordingIdForCall` (2 fields, 2 operations): the recording of a call or a calendar event: the look-up is a record read, making recordings needs an outside service. WP-092?
- `onlineWorkspaceMemberIds`, `updateTabPresence` (2 fields, 2 operations): who is online needs presence kept by this server, which no package has. WP-079 (live updates), or refused?
<!-- surface-map: end -->
