# Every screen of the stock frontend, on the reference and on ours (WP-089, 2026-12-26)

A walk over every address the frontend of v2.74.0 knows, in one headless browser: what a user sees differently on our gateway, which operation is
the cause, and what was done about it. Ours was walked twice: before anything was changed (stage 1) and after the mends (stage 2); the reference once.
Nothing was changed in the frontend.

| part | where |
|---|---|
| the routes, read from the frontend's sources (never a file marked Enterprise) | `corpus/tools/frontend-routes.mjs` into `contract/v2.74.0/frontend/routes.json`: 152 routes, every one visited |
| what is visited: a table for every object, a record page with its tabs for every kind, each form of a settings page, nine gestures | `corpus/tools/screen-plan.mjs` into `contract/v2.74.0/screens/plan.json`: 284 visits, 15 left out |
| the walk: picture, texts, messages, console errors, every API operation with its outcome, what is still open after 10 s | `corpus/tools/screen-walk.mjs`, on the server by `corpus/round/screens.sh` |
| the comparison | `corpus/tools/screen-compare.mjs` into `screens/admin.json` and `screens/guest.json` beside this file |
| the causes and what is done about each | `screens/decisions.json`; the comparison exits 1 when a difference has none |

**In the round** (`corpus/round/screens.sh round`): ours only, every route once with the tables and record pages that differ in kind (181 visits instead
of 284, both callers one after the other). It compares with nothing: every message, console error, empty page and loader without an end has to be named in
`compat/screens-known.toml` with the package that ends it, or with "reference" where the reference shows the same; else it exits 1
(`screens-known.mjs`). Measured after the mends: 40 minutes beside a build (23 as administrator, 15 as the member), 144 times something named, 0 not named, exit 0. A message says only that something was refused, so each operation refused on that screen has to be named; an entry that named nothing is printed,
so that a finished package takes its own out.

**To run it again in full**, one after the other (30 to 40 minutes each):
`./wt.sh runfree <tree> <label> bash corpus/round/screens.sh ref|ours admin|guest --fresh`, then `screen-compare.mjs` on the two `walk.jsonl`. `ref` is the
disposable reference (3540, or `ECK_SCREENS_REF`): a write a page sends by itself is held back in the browser and named. Never the pinned one (3590), which the walk refuses:
the first walk opened a page of the application Warehouse there, the server generated its SDK client, and a changed row of `core.application` made nine answers of the pinned
replay differ. `ours` is the built gateway (first the engine of wave 1, `db7c5dfe`,
then round 3, `c6b2a436a1`, with the mends) over a filled copy of `stores/records-2740`, which holds the same workspace. Other hosts are closed to the browser on both sides.

Callers: an administrator (`jane.austen`) and a member without rights (`phil.schiler`: the role Guest, no permission flag).

## Counts

| walked as (284 pages) | | states | the same | as another visit | different | without a cause | show something of ours that is broken |
|---|---|---|---|---|---|---|---|
| administrator | before | 410 | 211 | 10 | 189 | 0 | 88 on 76 pages |
| administrator | after | 422 | 218 | 11 | 193 | 0 | 43 on 31 pages |
| member without rights | before | 333 | 128 | 137 | 68 | 0 | 41 on 31 pages |
| member without rights | after | 351 | 155 | 136 | 60 | 0 | 34 on 22 pages |

A state is a page, one of its tabs, or a gesture. "As another visit": the address leads to a page that has a visit of its own and differs there in
the same way (a member without rights is led from nearly every settings page to his profile); it is counted there. Left out by rule: how long ago
something was, clock times, the list of the caller's own sessions, the banner of a mailbox to reconnect (the demo data's accounts; it needs `MyConnectedAccounts`). The menu differs on every page by the parts
hidden with the flags and by the admin panel; each way it differs stands once under `menus`.

The number of different states does not say how good a screen is: a page hidden on purpose is different, and a record that used to fail as a whole now has tabs that
are counted one by one. The last column does: a message, a console error, an empty page or a loader without an end, named in `compat/screens-known.toml`
or not, without those the reference shows too and those that were decided.

## What a user sees

a: answered as the reference answers with nothing there. b: hidden by a value the frontend honours. c: refused until the package comes. d: it stays.

| | cause | what a user sees on ours | operations | package | states: admin, guest | before |
|---|---|---|---|---|---|---|
| c | roles | "No roles found" in the list of roles, "This page isn't available." for one role, "No role assigned to this member" for a member who has one, no role beside the names of the team, no default role | `GetRoles` | WP-077 | 21, 0 | 21, 0 |
| c | files | "No Files" beside our sentence on a record that has files; "No Attachment found" over a count of 400; "This page isn't available." for one attachment; a table with a files field empty | `FindManyAttachments`, `FindOneAttachment`, `FindManyEckProbes` | WP-078 | 7, 6 | 5, 4 |
| c | record-mail | a record that has mail or events: "We couldn't load the messages" and our sentence in the tab Messages, our sentence and "No Events" in the tab Calendar; one that has none is answered | `GetTimelineThreadsFromObjectRecord`, `GetTimelineThreadChannelsFromObjectRecord`, `GetTimelineCalendarEventsFromObjectRecord`, `CallRecordingIdForCalendarEvent` | WP-092 | 9, 9 | 9, 9 |
| c | owners-title | the owner of a calendar reads "Not shared" in place of a title of his own event, where the reference shows it to him |  | WP-092 | 0, 1 | 0, 0 |
| b | workflows | no menu item Workflows; its address says "You do not have permission to access workflows."; a run without the name of its workflow | `GetCoreWorkflows`, `GetCoreWorkflow`, `GetCoreWorkflowVersions`, `GetCoreWorkflowVersion` and 1 more | done, until WP-091 | 3, 0 | 3, 0 |
| c | charts | "Error" in the frame of every chart of a dashboard | `PieChartData`, `LineChartData`, `BarChartData` | WP-099 | 5, 5 | 5, 5 |
| c | sums | "Error" in the frame of a sum on a dashboard ("Total Pipeline Value") | `AggregateOpportunities`, `AggregateCompanies` | none yet; the engine of WP-099 needs it | 2, 2 | 2, 2 |
| c | front-components | a red message "Failed to load front component: This part is not available on this server yet." with the reason for the log behind it, several at once, on a dashboard, in an application's tab of a record and on an application's page | `GenerateFrontComponentApplicationTokenPair`, `FindOneFrontComponent` | WP-094 | 6, 5 | 4, 4 |
| a | accounts | the connected accounts of the demo workspace are not there: no list of them, no mailbox to send from (no "Send Email"), "Connect an account" in an empty tab Messages | `MyConnectedAccounts`, `MyMessageChannels`, `MyCalendarChannels` | WP-092 | 37, 7 | 30, 13 |
| b | applications | no pages of applications: their addresses lead to the profile; no application to claim under Developers | `FindOneApplication`, `FindOneApplicationContent`, `FindOneApplicationName`, `FindOneApplicationSummary` and 13 more | done, until WP-094 | 43, 0 | 36, 0 |
| c | keys | an empty page for one API key, two grey bars for one webhook; both lists are shown | `GetApiKey`, `GetWebhook` | WP-077 | 2, 0 | 2, 0 |
| c | invitation | a person who opens an invitation or a link to reset a password is told "You must be authenticated to perform this action."; the reference names the reason ("Workspace does not exist.") | `GetWorkspaceFromInviteHash`, `ValidatePasswordResetToken` | WP-077 | 2, 2 | 2, 2 |
| c | opt-outs | "No unsubscribers found" where the workspace has 15 | `MessageSuppressions` | WP-092 | 1, 0 | 1, 0 |
| c | translations | "No languages found" on the translations of an object and of a field | `MetadataTranslations` | WP-076 | 4, 0 | 4, 0 |
| c | data-model | the list of objects without the number of records of each; no mark at fields that are mostly empty | `ObjectRecordCounts`, `MostlyEmptyFieldMetadataIds` | WP-076 | 2, 0 | 2, 0 |
| b | ai-settings | no settings of the assistant: their addresses lead to the profile | `GetAiSystemPromptPreview`, `GetToolIndex` | done, until WP-093 | 7, 0 | 5, 0 |
| c | two-factor | our sentence when the authenticator app is set up; no section about it at a member. The reference was not asked (its answer is a write) | `initiateOTPProvisioningForAuthenticatedUser`, `twoFactorAuthenticationRecoveryStatus` | WP-095 | 2, 1 | 2, 1 |
| c | agreement | "The Data Processing Agreement could not be loaded."; no page of either server links to it, only its address leads there | `GetDpaAgreements`, `GetDpaPreview` | none: a vendor's text | 3, 0 | 2, 0 |
| b | chat | no chats, no inbox, no agents and no notifications of them; the pages say "Object not shared" or stay grey when their address is typed, and the panel it opens stays open on the next two pages | `OnAgentChatEvent`, `GetChatMessages`, `FindOneAgent`, `GetAgentRunInsights` | done | 17, 5 | 14, 4 |
| b | admin-panel | the not-found page; no menu item |  | done | 22, 22 | 22, 22 |
| b | mcp | the profile page in place of the pages of MCP servers |  | done | 2, 0 | 2, 0 |
| b | lab | no features to try out |  | done | 1, 0 | 1, 0 |
| b | activate | no button "Activate" beside a feature of the paid plan |  | done | 7, 0 | 8, 0 |
| b | invite-link | no link to invite with |  | done | 2, 0 | 2, 0 |
| b | imap | no "IMAP" among the apps and no "Connect via IMAP/SMTP" |  | done | 24, 0 | 1, 0 |
| d | one-workspace | no "Leave workspace" and no second workspace in the menu: a store holds one workspace, and a reference with one shows the same |  |  | 1, 1 | 1, 1 |
| d | relation-order | the records of a relation in another order, of which ten are shown: the reference's order is where the rows lie in Postgres (docs/notes/record-reads-cursors-and-order.md, 3) |  |  | 1, 1 | 1, 1 |

Gone since the first walk:

| cause | what a user saw | states: admin, guest |
|---|---|---|
| withheld-title | "This page isn't available." in place of a whole person, company or opportunity with an event whose title the import key was not shown; "No records found" in the tables of events | 14, 14 |
| app-preferences | "Your installed apps could not be loaded. Check your connection and try again." | 26, 0 |
| timeline | "No activity yet" beside "An error occurred." | 4, 4 |
| morph-many | "This page isn't available." for every pet | 2, 2 |
| list-members | an empty table of the members of a mailing list and three times "An error occurred." | 1, 1 |
| state-rights | a member without rights saw the list of agents and the topics of a campaign, which the reference refuses him (WP-100) | 0, 2 |
| old-address | letters for the pictures of applications in the marketplace: hidden with its page; the state still has the addresses of the server it was imported from (WP-094) | 1, 0 |

Each has more in `decisions.json`: the answer and when it is the truth (a), the code of the frontend that reads the value (b), what
could be done until the package comes (c).

Six pairs of pictures from the first walk, the reference on the left: [a person](screens/record-person.jpg), [a role](screens/settings-role-detail-admin.jpg),
[messages of a company](screens/record-company-2--messages.jpg), [app preferences](screens/settings-app-preferences.jpg),
[workflows](screens/pages-workflow-index-page.jpg), [a dashboard](screens/record-dashboard.jpg).

**The three questions of the start.** `MyConnectedAccounts`, `MyMessageChannels` and `MyCalendarChannels` are asked by the banner of every page and
cannot be hidden: `useMyConnectedAccounts` has no condition. Refused, they show nothing, except on the page of app preferences, where they
are one of the two red lines. A workspace of the reference with nothing connected answers `[]` three times (`fresh/birth-1/calls.json`), and that
is the truth of every store of ours until WP-092: accounts are not among the imported objects and nothing can make one. `ECK_CRM_EMPTY_ANSWERS`
says so and is on; `none` turns it off, a list names others.

**The words of a refusal.** The frontend shows `extensions.userFriendlyMessage` of an error and else "An error occurred."
(`utils/get-error-message-from-apollo-error.util.ts`), so our refusals told a user nothing; and the front components show the message itself, so
there he read "... no reference server is configured to forward it to (ECK_CRM_UPSTREAM is not set)". Now a refusal carries
a `userFriendlyMessage` ("This part is not available on this server yet."), and its message begins with the sentence, for the front components, which do not read it;
the reason follows in brackets for the log.

## What was mended (stage 2)

- **A value withheld from the import** is answered as the reference's placeholder (`record-reads-cursors-and-order.md`, 2), a filter through a
  one-to-many relation is served (there, 4), and `FindOnePet` finds the members of its morph relations.
- **A refusal** carries the sentence, in German to a German caller, and its message begins with it.
- **Nothing connected**: the three questions of the start and `MyApplicationPreferences` answer `[]` unless `ECK_CRM_EMPTY_ANSWERS` says otherwise. True while
  the store holds no connected account and nothing can make one (WP-092), and while no installed application has a menu item, a variable, a
  connection or a health check of the user's own (WP-094). The packages take the answers out.
- **The mail and the events of a record** (`getTimelineThreadsFromObjectRecord`, `getTimelineThreadChannelsFromObjectRecord`,
  `getTimelineCalendarEventsFromObjectRecord`): a total of 0 with the people of the record, whose mail the page subscribes to, where the store holds no live
  `messageThreadTarget` or `calendarEventTarget` of the record and no `messageParticipant` or `calendarEventParticipant` of its people. Both are looked at although
  the reference looks at the targets only for a person, a company and an opportunity: participants without a target would be mail it has not linked yet.
  The people are found as it finds them (`crm-core/src/people.rs`): over at most three plain relations, system objects not passed through, deleted records left
  out, the caller's rights not asked; it states no order, so they are compared as a set. A record that has some stays refused (WP-092), and so do an API
  key and a filter by channel. `callRecordingIdForCalendarEvent` is null for an event the store holds no recording of, to a caller who may read recordings.
  Recordings: `contract/v2.74.0/record-mail`, asked again by `corpus/tools/record-mail.mjs`: of 396 questions 284 equal, 95 refused where the reference has some, 17 refused
  where it shows none (targets or participants it does not count, and one name that is no object), 0 different.
  Each question scans the targets and the participants, which have no index, as no relation read here has one: 0.12 to 0.4 s in a debug build over 1,776 to 3,647 rows of each, 0.6 s for a member of the
  workspace, 0.02 s where nobody hangs on the record. No index was made for it: a table is scanned within 100 ms up to about 10,000 rows (`table-per-object-measured.md`,
  "Small objects", an optimised build), and WP-092 replaces the question. It will want one on `personId` of the participants and on the target columns.
- **The timeline** of a record is shown whole: an entry about a message or an event says what the reference shows to a stranger of its channel, by the row and not by the
  placeholder (`v2.74.0-permissions.md`, "The timeline").
- **What is not built is not offered**: `GetCurrentUser` leaves `WORKFLOWS`, `APPLICATIONS` and `AI_SETTINGS` out of the caller's flags (`permissions-enforced.md`,
  `hidden_permission_flags`), so the menu item Workflows, the settings of applications and of the assistant and their pages are gone until WP-091, WP-094 and
  WP-093. The rights themselves stay: a run of a workflow opens at its address. The walk shows it: no menu item Workflows, 32 more addresses of settings lead to the profile, and the run it opens says what it says
  on the reference. Two things stay visible: the page of a run has the button "See Workflow", which leads to "You do not have permission to access workflows.", and the table of runs
  leaves the name of the workflow empty.
- **What the assistant was used for** (`aiChatUsage`, `aiChatUserCreditsUsage`) is null for whoever holds the tool `AI`; a Guest is refused as the reference refuses him.

**Refused, and nothing is seen**: `UpdateWorkspace` (the page of general settings sends it by itself when it opens), `GetUsageAnalytics`,
`FindManyValidationRules`, `FindValidationRulesReadingField` (files of the paid plan upstream), `GetConnectedImapSmtpCaldavAccount`,
`FindApplicationRegistrationVariables`, `BillingPartnerCode`, `GetMessageThreadChannel`.

## Not visited

- The record page of 15 objects. The reference refuses its API the records of seven, by name: agentTurn, campaignDelivery, messageSuppression, shortLink,
  inboxMessage, inboxMessagePart, inboxMessageReaction. It holds no record of seven more: blocklist, callRecording,
  messageChannelMessageAssociationMessageFolder, eckProbeReq, call, callParticipant, callTarget. The records of inboxThreadTarget could not be asked for
  in the walk's way (no `position`). Their tables were visited.
- What stands behind a click that writes: the forms were opened, nothing was saved. The two-factor page asks for its secret by a write, which the walk
  did not let through on the reference.
- 14 names of the frontend's own list of addresses that no router uses (`routes.json`, last key).
- An address with a made-up id (an application's upgrade job, a billing limit) shows what the frontend does with an unknown one, on both sides.

## A page that stays empty

On the reference 3 of 97 full loads of a page lost their files with `net::ERR_NETWORK_CHANGED`: Chromium in `--network host` drops what it is loading when
an interface of the host comes or goes, as at the start and end of another container (not traced to one here). The page then stays empty for good, and nothing is in the
page's console (the browser's own log has it). The walk loads such a page again and writes it down. The second way to the same picture is
too little shared memory (`net::ERR_INSUFFICIENT_RESOURCES`): one load takes up to 2.7 GB of it, `br.sh` gives 4 GB to two sessions.

`v2.74.0-browser.md` explains the empty `/objects/tasks` of 2026-12-25 20:39 UTC by the code of an idle gateway pushed out of memory; that makes an answer
late by up to 26 s, while the page stayed empty for two minutes, which a lost file explains better. Neither is proven for that run: `standstill`
listed requests without an end, and a failed one has an end. Since then the browser checks count failed files, load again once and say so, as the walk does.

## What is not certain

- One walk of the reference per caller, on the pinned stack before the walk refused it; both walks of ours are compared with it. A page whose picture depended on the moment, or that a chat opened before had spoiled, was walked again (on the
  reference 27 visits of the administrator and 12 of the guest, on ours 17 and 12 in the first walk, none in the second).
- The hidden flags take something away that worked: the lists of applications and the page to claim one. The table of workflow runs stays, in the menu too.
- How many records of this store have mail or events and stay refused was not counted: of the six record pages walked that have such tabs, four.
- The walk looks for messages, errors, empty pages and loaders. A list that is wrongly empty without a word ("No roles found", "No languages found", "No unsubscribers found") is found by the comparison
  with the reference only, not by the walk of the round.
- The demo workspace has features a new one has not (`IS_AI_CHAT_INBOX_ENABLED`, `IS_AI_DATA_POLICY_ENABLED`): on a new workspace less differs. That was not walked.
