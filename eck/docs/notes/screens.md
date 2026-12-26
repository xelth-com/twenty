# Every screen of the stock frontend, on the reference and on ours (WP-089 stage 1, 2026-12-26)

A walk over every address the frontend of v2.74.0 knows, in one headless browser: what a user sees differently on our gateway, which operation is
the cause, and what is proposed for it. Nothing was changed for it, neither in the engine nor in the frontend.

| part | where |
|---|---|
| the routes, read from the frontend's sources (never a file marked Enterprise) | `corpus/tools/frontend-routes.mjs` into `contract/v2.74.0/frontend/routes.json`: 152 routes, every one visited |
| what is visited: a table for every object, a record page with its tabs for every kind, each form of a settings page, nine gestures | `corpus/tools/screen-plan.mjs` into `contract/v2.74.0/screens/plan.json`: 284 visits, 15 left out |
| the walk: picture, texts, messages, console errors, every API operation with its outcome, what is still open after 10 s | `corpus/tools/screen-walk.mjs`, on the server by `corpus/round/screens.sh` |
| the comparison | `corpus/tools/screen-compare.mjs` into `screens/admin.json` and `screens/guest.json` beside this file |
| the causes and the proposals | `screens/decisions.json`; the comparison exits 1 when a difference has none |

**In the round** (`corpus/round/screens.sh round`): ours only, every route once with the tables and record pages that differ in kind (181 visits instead
of 284, both callers one after the other). It compares with nothing: every message, console error, empty page and loader without an end has to be named in
`compat/screens-known.toml` with the package that ends it, or with "reference" where the reference shows the same; else it exits 1
(`screens-known.mjs`). A message says only that something was refused, so each operation refused on that screen has to be named; an entry that named nothing is printed,
so that a finished package takes its own out.

**To run it again in full**, one after the other (30 to 40 minutes each):
`./wt.sh runfree <tree> <label> bash corpus/round/screens.sh ref|ours admin|guest --fresh`, then `screen-compare.mjs` on the two `walk.jsonl`. `ref` is the
disposable reference (3540, or `ECK_SCREENS_REF`): a write a page sends by itself is held back in the browser and named. Never the pinned one (3590), which the walk refuses:
the first walk opened a page of the application Warehouse there, the server generated its SDK client, and a changed row of `core.application` made nine answers of the pinned
replay differ. `ours` is the built gateway (here the engine of wave 1,
`db7c5dfe`, without WP-087 and WP-100) over a filled copy of `stores/records-2740`, which holds the same workspace. Other hosts are closed to the browser on both sides.

Callers: an administrator (`jane.austen`) and a member without rights (`phil.schiler`: the role Guest, no permission flag).

## Counts

| walked as | pages | states | the same | as another visit | different | without a cause |
|---|---|---|---|---|---|---|
| administrator | 284 | 410 | 211 | 10 | 189 | 0 |
| member without rights | 284 | 333 | 128 | 137 | 68 | 0 |

A state is a page, one of its tabs, or a gesture. "As another visit": the address leads to a page that has a visit of its own and differs there in
the same way (a member without rights is led from nearly every settings page to his profile); it is counted there. Left out by rule: how long ago
something was, clock times, the list of the caller's own sessions, the banner of a mailbox to reconnect (the demo data's accounts; it needs `MyConnectedAccounts`). The menu differs on every page by the parts
hidden with the flag `AI` and by the admin panel; each way it differs stands once under `menus`.

## What a user sees, and what is proposed

a: answer as the reference does with nothing there. b: hide it by a value the frontend honours. c: the package that will serve it. d: leave it.

| | cause | what a user sees on ours | operations | package | states: admin, guest |
|---|---|---|---|---|---|
| c | withheld-title | "This page isn't available." in place of the whole record, for every person, company and opportunity with a calendar event whose title the import key was not shown; the side panel too; the tables of calendar events say "No records found" | `FindOnePerson`, `FindOneCompany`, `FindOneOpportunity`, `FindOneCalendarEvent` and 5 more | WP-092 | 14, 14 |
| c | roles | "No roles found" in the list of roles, "This page isn't available." for one role, "No role assigned to this member" for a member who has one, no role beside the names of the team, no default role | `GetRoles` | WP-077 | 21, 0 |
| c | files | "No Files" beside "An error occurred." on a record that has files; "No Attachment found" over a count of 400; "This page isn't available." for one attachment; a table with a files field empty | `FindManyAttachments`, `FindOneAttachment`, `FindManyEckProbes` | WP-078 | 5, 4 |
| a | record-mail | on every person, company and opportunity: "We couldn't load the messages" and "An error occurred." in the tab Messages, "An error occurred." in the tab Calendar | `GetTimelineThreadsFromObjectRecord`, `GetTimelineThreadChannelsFromObjectRecord`, `GetTimelineCalendarEventsFromObjectRecord`, `CallRecordingIdForCalendarEvent` | WP-092 | 9, 9 |
| c | timeline | the timeline says "No activity yet" beside the message "An error occurred."; the record has activities | `FindManyTimelineActivities` | WP-092 | 4, 4 |
| b | workflows | the menu item Workflows leads to "Something went wrong. We could not load your Workflows."; a run without the name of its workflow | `GetCoreWorkflows`, `GetCoreWorkflow`, `GetCoreWorkflowVersions`, `GetCoreWorkflowVersion`, `GetCoreWorkflowRunInsights` | WP-091 | 3, 0 |
| c | charts | "Error" in the frame of every chart of a dashboard | `PieChartData`, `LineChartData`, `BarChartData` | WP-099 | 5, 5 |
| c | sums | "Error" in the frame of a sum on a dashboard ("Total Pipeline Value") | `AggregateOpportunities`, `AggregateCompanies` | none yet; the engine of WP-099 needs it | 2, 2 |
| c | front-components | a red message with our own text in it: "Failed to load front component: not served natively: ... (ECK_CRM_UPSTREAM is not set)", several at once, on a dashboard, in an application's tab of a record and on an application's page | `GenerateFrontComponentApplicationTokenPair`, `FindOneFrontComponent` | WP-094 | 4, 4 |
| c | list-members | an empty table of the members of a mailing list and three times "An error occurred." | `FindManyPeople` | none yet | 1, 1 |
| c | morph-many | "This page isn't available." for every record of an object that a many-sided relation of another object points at (Pets) | `FindOnePet` | none yet | 2, 2 |
| a | app-preferences | "Your installed apps could not be loaded. Check your connection and try again."; the page of one app "This application could not be loaded." | `MyApplicationPreferences` | WP-094 | 26, 0 |
| a | accounts | asked on every page and refused without a message; on the page of app preferences "Your connections could not be loaded. Check your connection and try again." | `MyConnectedAccounts`, `MyMessageChannels`, `MyCalendarChannels` | WP-092 | 30, 13 |
| b | applications | "This application could not be loaded. Check your connection and try again." for each application, installed or in the marketplace; the lists are shown; a registration says "Unclaimed" and offers to install what is installed | `FindOneApplication`, `FindOneApplicationContent`, `FindOneApplicationName`, `FindOneApplicationSummary` and 13 more | WP-094 | 36, 0 |
| c | keys | an empty page for one API key, two grey bars for one webhook; both lists are shown | `GetApiKey`, `GetWebhook` | WP-077 | 2, 0 |
| c | invitation | a person who opens an invitation or a link to reset a password is told "You must be authenticated to perform this action."; the reference names the reason ("Workspace does not exist.") | `GetWorkspaceFromInviteHash`, `ValidatePasswordResetToken` | WP-077 | 2, 2 |
| c | opt-outs | "No unsubscribers found" where the workspace has 15 | `MessageSuppressions` | WP-092 | 1, 0 |
| c | translations | "No languages found" on the translations of an object and of a field | `MetadataTranslations` | WP-076 | 4, 0 |
| c | data-model | the list of objects without the number of records of each; no mark at fields that are mostly empty | `ObjectRecordCounts`, `MostlyEmptyFieldMetadataIds` | WP-076 | 2, 0 |
| b | ai-settings | the settings of an assistant that is not there: no system prompt, an empty table of tools | `GetAiSystemPromptPreview`, `GetToolIndex` | WP-093 | 5, 0 |
| c | two-factor | "An error occurred." when the authenticator app is set up; no section about it at a member. The reference was not asked (its answer is a write) | `initiateOTPProvisioningForAuthenticatedUser`, `twoFactorAuthenticationRecoveryStatus` | WP-095 | 2, 1 |
| c | old-address | the pictures of applications in the marketplace are letters: their addresses in the stored state name the server they were imported from |  | WP-094 | 1, 0 |
| c | agreement | "The Data Processing Agreement could not be loaded."; no page of either server links to it, only its address leads there | `GetDpaAgreements`, `GetDpaPreview` | none: a vendor's text | 2, 0 |
| c | state-rights | a member without rights sees the list of agents, where the reference says "Something went wrong. We could not load your Agents."; and the topics of a campaign |  | WP-100 | 0, 2 |
| b | chat | no chats, no inbox, no agents and no notifications of them; the pages say "Object not shared" or stay grey when their address is typed | `OnAgentChatEvent`, `GetChatMessages`, `FindOneAgent`, `GetAgentRunInsights` | hidden already | 14, 4 |
| b | admin-panel | the not-found page; no menu item |  | hidden already | 22, 22 |
| b | mcp | the profile page in place of the pages of MCP servers |  | hidden already | 2, 0 |
| b | lab | no features to try out |  | hidden already | 1, 0 |
| b | activate | no button "Activate" beside a feature of the paid plan |  | hidden already | 8, 0 |
| b | invite-link | no link to invite with |  | hidden already | 2, 0 |
| b | imap | no "Connect via IMAP/SMTP" |  | hidden already | 1, 0 |
| d | one-workspace | no "Leave workspace" and no second workspace in the menu: a store holds one workspace, and a reference with one shows the same |  |  | 1, 1 |
| d | relation-order | the records of a relation in another order, of which ten are shown: the reference's order is where the rows lie in Postgres (docs/notes/record-reads-cursors-and-order.md, 3) |  |  | 1, 1 |

Each proposal has more in `decisions.json`: the answer and when it is the truth (a), the code of the frontend that reads the value (b), what
could be done until the package comes (c).

Six pairs of pictures, the reference on the left: [a person](screens/record-person.jpg), [a role](screens/settings-role-detail-admin.jpg),
[messages of a company](screens/record-company-2--messages.jpg), [app preferences](screens/settings-app-preferences.jpg),
[workflows](screens/pages-workflow-index-page.jpg), [a dashboard](screens/record-dashboard.jpg).

**The three questions of the start.** `MyConnectedAccounts`, `MyMessageChannels` and `MyCalendarChannels` are asked by the banner of every page and
cannot be hidden: `useMyConnectedAccounts` has no condition. Refused, they show nothing, except on the page of app preferences, where they
are one of the two red lines. A workspace of the reference with nothing connected answers `[]` three times (`fresh/birth-1/calls.json`), and that
is the truth of every store of ours until WP-092: accounts are not among the imported objects and nothing can make one. `ECK_CRM_EMPTY_ANSWERS`
can already say so; it is off. Proposed: on.

**The words of a refusal.** The frontend shows `extensions.userFriendlyMessage` of an error and else "An error occurred."
(`utils/get-error-message-from-apollo-error.util.ts`), so our refusals tell a user nothing; and the front components show the message itself, so
there he reads "... no reference server is configured to forward it to (ECK_CRM_UPSTREAM is not set)". Proposed for all of c at once: a refusal carries
a `userFriendlyMessage` ("This part is not available on this server yet."), the message stays for the log. For the front components, which do not
read it, the message itself would have to begin with a sentence for people.

## What was mended (stage 2)

The counts and the list above are the walk before it.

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
  WP-093. The rights themselves stay: a run of a workflow opens at its address. Read from the frontend; the walk has to show it.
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

- One walk per side and caller; a page whose picture depended on the moment, or that a chat opened before had spoiled, was walked again (on the
  reference 27 visits of the administrator and 12 of the guest, on ours 17 and 12).
- That `WORKFLOWS` and `APPLICATIONS` can be held by nobody without another effect was read from the frontend, not tried on a gateway. Both take something
  away that works today: the table of runs, the lists of applications.
- The answer for a record without mail (a) needs a look into the participants and targets of messages and events of the record's people. How
  many records of this store that leaves with c was not counted.
- The demo workspace has features a new one has not (`IS_AI_CHAT_INBOX_ENABLED`, `IS_AI_DATA_POLICY_ENABLED`): on a new workspace less differs. That was not walked.
