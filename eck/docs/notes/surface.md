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

**What keeps it true.** `tests/it/surface.rs` starts a gateway set up as the product runs and asks it all root fields of the released schema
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
| `not-sent` | the stock frontend never sends it, and serving it was decided against; the reason cites the decision, and a test holds the class to `operations.json` |
| `planned` | the package named will serve it |
| `undecided` | nobody has decided: the question is in the reason |

**native** is an answer to every argument and every selection the schema allows; a read by id is native too, though an id that is not stored
is refused by name where no recording shows the reference's words. **partial** leaves out what its condition names (listed below). A field
refused by a sentence of its own keeps that sentence, unchanged; its class shows only here and in `eck-crm surface`.

## What a refusal says

Since WP-089 every refusal of a GraphQL request says "This part is not available on this server yet." to the user (`extensions.userFriendlyMessage`, in German to a
caller whose language is German; the table is `OWN` in `crm-gateway/src/locale.rs`). The message begins with the same sentence, because the page shows the
message itself in some thirty places (a front component, an upload, an impersonation), and goes on with `(not served natively: <what>)`. No message
names a setting of the server any more. The tools read the reason with `corpus/tools/refusal.mjs`. What follows is WP-085 and quotes the words of then.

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

Refusals with a sentence of their own (`search`, `myConnectedAccounts`, `renewToken` were asked) are the same bytes as before. A `not-sent` field
always has such a sentence, and no field is `undecided`.

`/admin-panel` was answered by the file server; it is one of the server's paths now and refused like the other two endpoints.

## When a package serves a field

1. Remove the field from `compat/surface-decisions.toml`: a served field with a decision fails a test.
2. A field served in part names what it leaves out: where the package lifts a partial condition, or serves a new field in part, change the
   condition where the router's table for it is (`served_in_part` in `startup.rs`, `VIEW_WRITE_CONDITION` and `MENU_WRITE_CONDITION` in `state/write.rs`, `MENU_READ_CONDITION` in `state.rs`; of a state
   read it follows from `compat/workspace-state.json`).
3. Build, run `surface.sh write`, fetch this note back and commit it with the change.

When two branches both changed these files: take both removals, regenerate the tables with `surface.sh write`, never merge the tables by hand.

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

| area | operations | native | partial | enterprise | billing | cloud | outside-service | node-admin | not-sent | planned | undecided | unknown |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| admin panel | 64 |  |  | 11 | 6 | 1 |  | 17 |  | 29 |  |  |
| live updates (event stream) | 3 | 2 | 1 |  |  |  |  |  |  |  |  |  |
| billing and enterprise licence | 31 | 2 |  | 7 | 22 |  |  |  |  |  |  |  |
| current user, start-up and workspace settings | 15 |  | 2 |  |  | 1 | 2 |  |  | 10 |  |  |
| SSO and security | 32 | 2 | 1 | 8 |  | 3 | 1 |  |  | 17 |  |  |
| sign-in and sign-up | 19 | 4 |  |  |  |  | 1 |  |  | 14 |  |  |
| applications and logic functions | 72 | 6 | 8 |  |  | 4 |  |  |  | 54 |  |  |
| API keys and webhooks | 15 |  | 3 |  |  |  |  |  |  | 12 |  |  |
| AI and agents | 54 | 7 |  |  |  |  |  |  |  | 47 |  |  |
| email campaigns and messaging channels out | 15 | 1 |  |  |  |  |  |  |  | 14 |  |  |
| accounts: mail and calendar | 28 |  | 7 |  |  |  |  |  |  | 21 |  |  |
| roles, permissions and record sharing | 16 | 1 | 2 | 5 |  |  |  |  |  | 8 |  |  |
| geo map | 2 |  |  |  |  |  | 2 |  |  |  |  |  |
| domains (custom, public, emailing) | 9 | 3 |  |  |  | 5 | 1 |  |  |  |  |  |
| workflows | 36 |  |  |  |  |  |  |  |  | 36 |  |  |
| members and invitations | 13 | 1 |  |  |  |  |  |  |  | 12 |  |  |
| onboarding and workspace creation | 7 |  |  |  |  |  |  |  |  | 7 |  |  |
| page layouts and dashboards | 16 | 2 | 3 |  |  |  |  |  |  | 11 |  |  |
| views, filters and sorts | 18 |  | 18 |  |  |  |  |  |  |  |  |  |
| favorites and navigation | 5 |  | 5 |  |  |  |  |  |  |  |  |  |
| data model settings (objects, fields, indexes, validation) | 21 | 2 |  | 8 |  |  |  |  |  | 11 |  |  |
| files, attachments, import and export | 3 |  |  |  |  |  |  |  |  | 3 |  |  |
| search, timeline and activities | 4 | 1 | 1 |  |  |  |  |  |  | 2 |  |  |
| lab, feature flags and analytics | 2 | 1 |  |  |  |  |  |  |  | 1 |  |  |
| **total** | 500 | 35 | 51 | 39 | 28 | 14 | 7 | 17 |  | 309 |  |  |

**Root fields, by endpoint** (`/metadata`: all of the released schema; the other two: upstream's resolvers and the frontend's operations).

| endpoint | fields | native | partial | enterprise | billing | cloud | outside-service | node-admin | not-sent | planned | undecided | unknown |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `/metadata` | 500 | 49 | 50 | 32 | 23 | 9 | 9 |  | 19 | 309 |  |  |
| `/graphql` | 55 |  | 4 |  |  | 3 |  |  |  | 48 |  |  |
| `/admin-panel` | 64 |  |  | 11 | 6 | 1 |  | 17 |  | 29 |  |  |
| **total** | 619 | 49 | 54 | 43 | 29 | 13 | 9 | 17 | 19 | 386 |  |  |

Of the 516 fields that are not served, 28 are refused by a sentence of their own, the others by the general one with the decision.

**Planned, by package.**

| package | operations | root fields |
|---|---:|---:|
| WP-076 | 11 | 14 |
| WP-077 | 43 | 44 |
| WP-078 | 4 | 7 |
| WP-079 | 2 | 2 |
| WP-080 |  | records: FindDuplicates, records: MergeMany |
| WP-082 | 16 | 17 |
| WP-084 | 1 | 1 |
| WP-091 | 32 | 33 |
| WP-092 | 31 | 42 |
| WP-093 | 57 | 70 |
| WP-094 | 70 | 103 |
| WP-095 | 29 | 30 |
| WP-098 | 2 | 4 |
| WP-099 | 11 | 19 |

**Record operations** (`/graphql`, every object; the frontend makes 20 documents of them at run time, which are not counted above).

| method | answer |
|---|---|
| FindMany | partial: a filter, an order or a selection the engine does not know is refused by name |
| FindOne | partial: a filter, an order or a selection the engine does not know is refused by name |
| FindDuplicates | refused: the FindDuplicates operation; planned (WP-080): duplicates of a record and their merge |
| GroupBy | partial: a filter, an order or a selection the engine does not know is refused by name |
| CreateOne | partial: the cascades and timeline activities of the write are made with it, its other reactions (search column, webhooks, workflows) are not; a value, a relation or an effect the engine does not know is refused by name |
| CreateMany | partial: the cascades and timeline activities of the write are made with it, its other reactions (search column, webhooks, workflows) are not; a value, a relation or an effect the engine does not know is refused by name |
| UpdateOne | partial: the cascades and timeline activities of the write are made with it, its other reactions (search column, webhooks, workflows) are not; a value, a relation or an effect the engine does not know is refused by name |
| UpdateMany | partial: the cascades and timeline activities of the write are made with it, its other reactions (search column, webhooks, workflows) are not; a value, a relation or an effect the engine does not know is refused by name |
| DeleteOne | partial: the cascades and timeline activities of the write are made with it, its other reactions (search column, webhooks, workflows) are not; a value, a relation or an effect the engine does not know is refused by name |
| DeleteMany | partial: the cascades and timeline activities of the write are made with it, its other reactions (search column, webhooks, workflows) are not; a value, a relation or an effect the engine does not know is refused by name |
| DestroyOne | partial: the cascades and timeline activities of the write are made with it, its other reactions (search column, webhooks, workflows) are not; a value, a relation or an effect the engine does not know is refused by name |
| DestroyMany | partial: the cascades and timeline activities of the write are made with it, its other reactions (search column, webhooks, workflows) are not; a value, a relation or an effect the engine does not know is refused by name |
| RestoreOne | partial: the cascades and timeline activities of the write are made with it, its other reactions (search column, webhooks, workflows) are not; a value, a relation or an effect the engine does not know is refused by name |
| RestoreMany | partial: the cascades and timeline activities of the write are made with it, its other reactions (search column, webhooks, workflows) are not; a value, a relation or an effect the engine does not know is refused by name |
| MergeMany | refused: the MergeMany operation; planned (WP-080): duplicates of a record and their merge |

**Served in part: what is refused.**

- `search`: alone in its document; more than 50000 records in its scope, a signed picture or a filter the engine does not know is refused by name
- `myApplicationPreferences`: an empty list, while no installed application has a setting of the user's own (WP-094)
- `myConnectedAccounts`, `myMessageChannels`, `myCalendarChannels`: an empty list, while nothing here can connect an account (WP-092)
- `currentWorkspace`: as it was imported, not as `currentUser` composes it; not with ApplicationVariable.isSecret, ApplicationVariable.value, FrontComponent.applicationTokenPair, Role.workspaceMembers, Workspace.databaseSchema selected
- `getTimelineThreadsFromObjectRecord`, `getTimelineThreadChannelsFromObjectRecord`, `getTimelineCalendarEventsFromObjectRecord`: for a signed-in member and a record without any messages or calendar events; one that has some, a page of more than 50 and a filter by channel are refused by name
- `createManyNavigationMenuItems`, `updateManyNavigationMenuItems`, `deleteManyNavigationMenuItems`, `resetNavigationMenuHomeToDefault`: in the documents the reference was recorded with; an inbox channel, a workflow or an agent as the target, and links and conditions the recordings do not show, are refused by name
- `createView`, `updateView`, `destroyView`, `updateViewField`, `createManyViewFields`, `destroyViewField`, `createViewSort`, `updateViewSort`, `destroyViewSort`, `createViewFilterGroup`, `updateViewFilterGroup`, `destroyViewFilterGroup`, `createViewFilter`, `updateViewFilter`, `destroyViewFilter`, `createManyViewGroups`, `updateManyViewGroups`: in the shapes the reference was recorded in, one per document, on a table or board view of the workspace; anything else is refused by name
- `getViewFieldGroups`: not for a view written on this server
- `navigationMenuItem`: not for a view written on this server; not when `targetRecordIdentifier` is asked of an item that points at a calendar event, an inbox thread or a record with a stored picture
- `navigationMenuItems`: not when `targetRecordIdentifier` is asked of an item that points at a calendar event, an inbox thread or a record with a stored picture
- `findManyApplications`: not with ApplicationVariable.isSecret, ApplicationVariable.value, FrontComponent.applicationTokenPair, Role.workspaceMembers selected
- `frontComponents`, `commandMenuItems`, `commandMenuItem`: not with FrontComponent.applicationTokenPair selected
- `getRoles`, `getRole`, `apiKeys`, `getApiKeyRoles`: not with Role.workspaceMembers selected
- `webhooks`: not with Role.workspaceMembers, Webhook.secret selected
- `objects`: not with filter; paging: only a page that holds the whole list
- `getPageLayouts`: not with objectMetadataId
- `fields`: not with paging, filter
- `findManyMarketplaceApps`: not with universalIdentifiers
- `getViewSorts`, `getViewFilterGroups`, `getViewFilters`, `getViewGroups`: not with viewId
- `getViews`: one argument at a time
- `onEventSubscription`: the stream carries what writes of views and of the navigation menu change; no record event and no queue job is ever sent (WP-079)
- `currentUser`: to a session only; not with `userWorkspaces`, `workspaces` or the view lists of `currentWorkspace` selected; not for a role whose permissions cannot be computed
- `callRecordingIdForCalendarEvent`: to a session that may read recordings, for an event without one; the recording of an event that has one is refused by name (WP-092)

**Undecided: the questions.**

None.
<!-- surface-map: end -->
