# The first boot with no Node server (WP-066, part E)

**Result: the stock frontend, served by our gateway, signs the demo user in and shows the People table - "All People - 1,200", 80 rows rendered - with no
reference server configured.** Nothing was made to answer in order to get there: twenty refused requests stayed refused. What still stands between a
user and a clean first screen is the list below; none of it stops the People table.

## What was run

- Gateway `wp066-gw.exe` (debug build of this branch) on `127.0.0.1:3480`, public origin `http://127.0.0.1:3480`, **no `ECK_CRM_UPSTREAM`**,
  `ECK_CRM_UNSERVED=refuse`, `ECK_CRM_NATIVE_STATE=on`, `ECK_CRM_NATIVE_IDENTITY=on`, `ECK_CRM_NATIVE_WRITES=on`, `ECK_CRM_STARTUP=on`,
  `ECK_CRM_FRONT_DIR` = the frontend directory copied out of the reference's container (2,343 files).
- Store: a fresh copy of `native-store-062`, then `crm-import --identity` (19 requests: 1,005 users, 1,005 memberships, 9 roles) and
  `crm-import --state-only` (1,934 requests, 2,111 s: 13 of them the parts of `currentWorkspace`; 2 rows created, 5 updated, 1 removed since the 062 import - the
  reference had moved), the four callers' passwords set by `eck-crm user set-password` from standard input.
- `corpus/tools/first-boot.mjs`: a headless browser (the corpus tools' CDP driver) opens the gateway, waits for the sign-in form, signs in as `tim@apple.dev`,
  opens `/objects/people`, waits up to 120 s for rows. Every request of the page is recorded with its answer (the body of each `/graphql` and `/metadata`
  answer is read to classify it), the console's errors are kept, a screenshot is taken at each step.

## The steps (screenshots in `first-boot-without-node/`)

| # | what the browser showed | file |
|---|---|---|
| 1 | the application's page from our files: the sign-in page, "Welcome, Apple." with the e-mail field (the workspace's public data came from the store; 2,287 files were served for the page, none missing) | `01-sign-in-page.png` |
| 2 | the password step | `02-password-step.png` |
| 3 | signed in; the app lands on **Warehouse** (the first item of the stored navigation) - an empty page with a red toast: "Failed to load front component: not served natively: frontComponent(id) is not served ..." | `03-after-sign-in.png` |
| 4 | `/objects/people`: the People table, "All People 1,200", the navigation, the footer's aggregates; no error shown | `04-people.png` |

## The table: every request to `/graphql` and `/metadata`, in the order the browser first made it

Of the 2,352 requests the page made, 2,287 are files (served by `files.rs`), 65 are API requests. Classification is from the answer's body: *native* = answered by the
gateway from the store (`x-eck-served: native`), *answered* = answered by the gateway's identity layer, *refused by name* = `eck_unsupported` with the reason, *error* = another error.

| # | operation (times) | answer | what the browser did after |
|--:|---|---|---|
| 1 | GetPublicWorkspaceDataByDomain (2) | answered (identity) | showed the sign-in page |
| 2 | TrackAnalytics (4) | the first one, **before sign-in**: error "Missing authentication token" (the gate: no caller); the three after sign-in: native | continued |
| 3-5 | CheckUserExists, GetLoginTokenFromCredentials, getAuthTokensFromLoginToken | answered (identity) | signed in |
| 6 | GetCurrentUser (2) | **native** (part A) | continued: the app shell |
| 7 | GetAgentChatChannels (2) | refused by name: "agentChatChannels is not built ..." | continued, no visible effect |
| 8 | GetAgentChatChannelSummaries (3) | refused by name: counts of viewer-scoped threads | continued, no visible effect |
| 9 | MyConnectedAccounts (4) | refused by name: "not built ..." | continued, no visible effect (the settings pages for accounts were not opened) |
| 10-21 | FindMinimalMetadata (2), FindManyApplications (2), ObjectMetadataItems, FindAllViews, FindFieldsWidgetViews, FindTableWidgetViews, FindAllRecordPageLayouts, FindAllRecordFormPageLayouts, FindManyLogicFunctions, FindManyNavigationMenuItems, FindManyCommandMenuItems, FindManyFrontComponents | native (workspace state, WP-062) | continued |
| 22 | FindManyAgentChatThreads (3) | refused by name: "records of `agentChatThread` depend on who asks; sessions are not built yet" | continued; **3 errors in the console** (`CombinedGraphQLErrors`), nothing on screen |
| 23 | OnEventSubscription (2) | the live-update stream, open (comment, empty `next`, keep-alive) | continued; the page registered its queries |
| 24 | FindOnePageLayoutType | native | continued |
| 25 | GetAgentChatOpenThreadsSummary (2) | refused by name | continued, no visible effect |
| 26 | AddQueryToEventStream (7) | native, `true` | continued |
| 27-28 | MyMessageChannels (2), MyCalendarChannels (2) | refused by name: "not built" | continued, no visible effect |
| 29 | FindOnePageLayout | native | continued |
| 30 | **FindOneFrontComponent** | refused by name: "frontComponent(id) is not served: the stored list does not hold `applicationVariables`" | **showed an error**: the red toast and an empty Warehouse page (the landing page); the rest of the app works |
| 31-32 | AggregatePeople (7), FindManyPeople | **native** (records, WP-036) | **the People table** |
| 33 | FindOneWorkspaceMember | refused by name: the relation `agentChatThreadParticipants` (viewer-scoped) | continued, no visible effect |
| 34 | signOut | answered (identity) | session ended |

Totals: native 36, answered by identity 6, refused by name 20, error 1 (the gate, before sign-in), stream 2; **stopped: 0**. The console held 5 messages: two React Router
warnings ("No `HydrateFallback` element provided") and three `CombinedGraphQLErrors` from the refused agent chat threads.

## What still stops the first screen, ordered by what the browser did

Nothing **stops** it. In order of what the user sees:

1. **Showed an error** - `FindOneFrontComponent` (the Warehouse page, which is the first page after sign-in because it is the first stored navigation item): a red toast and an
   empty page. The stored list of front components holds `applicationVariables` as null where the single form answers `{"WMS_ENGINE_URL": ...}`, and the importer leaves
   `ApplicationVariable.value` out (it may hold a secret). To serve it: decide where an application's variables come from in this engine (the application runtime, R3).
2. **Continued, an error in the console** - `FindManyAgentChatThreads` (3) and `FindOneWorkspaceMember` (the relation `agentChatThreadParticipants`): viewer-scoped objects, refused
   since WP-052; WP-067 (the viewer-scoped objects served per caller).
3. **Continued, nothing visible on these screens** - `GetAgentChatChannels`, `GetAgentChatChannelSummaries`, `GetAgentChatOpenThreadsSummary` (the agent chat inbox and its counts: WP-067,
   and the channels object is not imported - the key is refused), `MyConnectedAccounts`, `MyMessageChannels`, `MyCalendarChannels` (connected accounts and channels: not built; the
   settings pages that list them were not opened in this run and will show their refusals). Each has the supervisor's switch for the empty answer (off).
4. **Before sign-in** - the sign-in page's own `TrackAnalytics` (a page view) is refused by the gate ("Missing authentication token"): the reference answers it with `success: true` to anyone
   (recorded: both page views of the sign-in page, status 200). Nothing is kept either way. **OPEN QUESTION for the supervisor**: whether the gate lets this one operation through without a
   caller (it is the one public mutation of the reference's start-up); I did not touch the gate.

Not exercised: any page other than Warehouse and People; the record page of a person, search, the timelines, view editing, the settings pages. The first screen of those is the next
package's list.

## Known limit

A workspace with an inactive object cannot sign in: `GetCurrentUser` is refused for it (decision 6; the reference's metadata was not changed to find out whether an inactive object is listed).
