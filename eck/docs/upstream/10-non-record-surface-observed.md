# The non-record surface of the stock frontend, as recorded (WP-060)

What the stock Twenty v2.59.3 frontend asks for besides records, taken from the five recorded sessions
(`eck/corpus/v2.59.3/`, 1,078 requests). It is an inventory: no design, no recommendation of what to build.
Everything below is a count or a comparison produced by `eck/corpus/tools/non-record-inventory.mjs` (output committed as
`eck/contract/v2.59.3/non-record-inventory.json`), or a path I opened; where it is my reading, it says "my reading".
The tables in this document are pasted from the script's `--md` output, so they and the JSON cannot disagree.

How to reproduce (no network, no cargo; about 3 seconds; the output is byte-identical on a second run):

```
node eck/corpus/tools/non-record-inventory.mjs --definitions <native-store>/definitions.json \
     --upstream <twenty checkout> --out eck/contract/v2.59.3/non-record-inventory.json --md <tables.md>
```

Inputs, with their hashes (in the JSON, `inputs`): the five corpus files; `definitions.json` of the native store
(`sha256 fb14c61a9fef8dad88f23c40cbbde2e360f46f6f36ae344887479f1ca9c370b7`: 48 objects, 926 fields, 3 applications; it
lives outside the repository, so the script takes its path as an argument); `eck/corpus/ignore.toml`; and, for
section 6 only, the upstream checkout (v2.60 sources; the reference runs v2.59.3) and `eck/docs/enterprise-files.txt`.

Credentials: the corpus holds no bearer token. The recorder keeps only five request headers and the only
session header, `x-twenty-session-cookie`, always has the value `1`; a pattern search of the five files (JWT-shaped strings,
`Bearer`, `"authorization"`, `twenty-session=`) found 0 hits, and the sign-in answers carry `[redacted]` where a token was.
Nothing secret was copied into this document or the JSON.

## 0. What counts as "non-record", and the totals

A record operation is what `crates/crm-core/src/classify.rs` calls `Records`: a `POST /graphql` whose every root field is a
generated record operation of an object in the definitions (`people`, `person`, `peopleGroupBy`, `createPerson`, ...). The
script mirrors that classifier from `definitions.json` (all 48 objects active; the 15 methods per object; the only
record-derived static field `search`, as in `crm-gateway/src/native.rs`); no request of the corpus has a directive or a root
fragment, so the mirror had nothing it could not decide (`classifier_unknown` is 0). The gateway classifies only
`POST /graphql`; `/metadata`, `/rest/*` and every GET are forwarded to Node without a look at their content
(`crm-gateway/src/app.rs` routes only `/graphql` through the classifier). Everything the classifier does not call `Records`
is the subject of this document.

| what the classifier of `classify.rs` says (mirrored) | requests |
|---|--:|
| forward | 569 |
| records | 502 |
| refuse (record_derived_static_field) | 7 |
| **all recorded requests** | **1078** |

- **1,078 recorded requests = 502 record operations + 576 non-record requests.** The 576 are the total used by every
  table below; each table states its own sum and it equals 576.
- The 502 include 5 `FindManyAgentChatThreads`, a list of a viewer-scoped object that the executor refuses by name today
  (`viewer-scope-and-empty-text.md`); the classifier calls them records, so they are not counted here.
- The 7 refused are `Search`, the one non-record operation the gateway refuses instead of forwarding.
- Non-record requests by endpoint and kind:

| endpoint | operations | requests |
|---|--:|--:|
| /graphql | 6 | 28 |
| /manifest.json | 1 | 5 |
| /metadata | 39 | 540 |
| /rest/* | 1 | 3 |
| **all** | **47** | **576** |

| kind | operations | requests |
|---|--:|--:|
| mutation | 8 | 271 |
| other | 2 | 8 |
| query | 37 | 297 |
| **all** | **47** | **576** |

The 271 mutations equal the "skipped: mutation 271" of the replays in `first-corpus-observed.md` section 1d (807 replayed =
1,078 - 271): the difftest replayed 305 non-record requests (297 queries and 8 others), and the gateway forwarded every one
of them, so for those 305 "equal" compared the Node server with itself.

## 1. (a) Every distinct non-record operation

47 distinct operations (an operation is an endpoint plus an operation name; `(anonymous)` is a `/metadata` document without
a name; the two non-GraphQL ones are named by method and path). Columns 01-05 are the session files
(01-navigation, 02-table-views, 03-record-pages, 04-search-and-filters, 05-kanban-and-groups). "Answer bytes" is the length
of the recorded answer body in bytes, min / median / max over the operation's requests. "Root fields" are those of the
query text; an operation with several query texts shows the union.

| operation | endpoint | kind | root fields | 01 | 02 | 03 | 04 | 05 | total | answer bytes min / median / max | with errors |
|---|---|---|---|--:|--:|--:|--:|--:|--:|---|--:|
| AddQueryToEventStream | /metadata | mutation | addQueryToEventStream | 31 | 7 | 52 | 6 | 8 | 104 | 39 / 39 / 39 |  |
| RemoveQueryFromEventStream | /metadata | mutation | removeQueryFromEventStream | 29 | 3 | 48 | 2 | 4 | 86 | 44 / 44 / 44 |  |
| TrackAnalytics | /metadata | mutation | trackAnalytics | 23 | 5 | 17 | 4 | 6 | 55 | 69 / 69 / 69 |  |
| MyConnectedAccounts | /metadata | query | myConnectedAccounts | 9 | 3 | 22 | 3 | 3 | 40 | 2,794 / 2,794 / 2,794 |  |
| MyCalendarChannels | /metadata | query | myCalendarChannels | 8 | 2 | 21 | 2 | 2 | 35 | 1,571 / 1,571 / 1,571 |  |
| MyMessageChannels | /metadata | query | myMessageChannels | 8 | 2 | 21 | 2 | 2 | 35 | 4,233 / 4,233 / 4,233 |  |
| GetAgentChatChannelSummaries | /metadata | query | agentChatChannelSummaries | 3 | 3 | 3 | 3 | 3 | 15 | 297 / 297 / 297 |  |
| FindManyTimelineActivityTypes | /metadata | query | timelineActivityTypes |  |  | 12 |  |  | 12 | 7,251 / 7,251 / 7,251 |  |
| GetAgentChatOpenThreadsSummary | /metadata | query | agentChatOpenThreadsSummary | 2 | 2 | 2 | 2 | 2 | 10 | 350 / 350 / 350 |  |
| FindOneFrontComponent | /metadata | query | frontComponent | 1 | 1 | 4 | 1 | 1 | 8 | 540 / 540 / 541 |  |
| GetApplicationSdkClientChecksums | /metadata | query | applicationSdkClientChecksums | 1 | 1 | 4 | 1 | 1 | 8 | 230 / 230 / 230 |  |
| UpdateViewField | /metadata | mutation | updateViewField |  | 8 |  |  |  | 8 | 425 / 426 / 439 |  |
| Search | /graphql | query | search |  |  |  | 7 |  | 7 | 783 / 12,572 / 12,572 |  |
| GetTimelineCalendarEventsFromObjectRecord | /graphql | query | getTimelineCalendarEventsFromObjectRecord |  |  | 6 |  |  | 6 | 223 / 2,238 / 5,339 |  |
| GetTimelineThreadChannelsFromObjectRecord | /graphql | query | getTimelineThreadChannelsFromObjectRecord |  |  | 6 |  |  | 6 | 151 / 151 / 151 |  |
| GetTimelineThreadsFromObjectRecord | /graphql | query | getTimelineThreadsFromObjectRecord |  |  | 6 |  |  | 6 | 1,680 / 29,401 / 29,635 |  |
| (anonymous) | /metadata | query | currentUser | 1 | 1 | 2 | 1 | 1 | 6 | 181 / 181 / 181 |  |
| FindOnePageLayout | /metadata | query | getPageLayout | 2 | 1 | 1 | 1 | 1 | 6 | 1,832 / 1,888 / 1,888 |  |
| FindOnePageLayoutType | /metadata | query | getPageLayout | 2 | 1 | 1 | 1 | 1 | 6 | 123 / 123 / 123 |  |
| GET /manifest.json | /manifest.json | other | - | 1 | 1 | 1 | 1 | 1 | 5 | 9,017 / 9,017 / 9,017 |  |
| CheckUserExists | /metadata | query | checkUserExists | 1 | 1 | 1 | 1 | 1 | 5 | 126 / 126 / 126 |  |
| FindAllRecordFormPageLayouts | /metadata | query | getPageLayouts | 1 | 1 | 1 | 1 | 1 | 5 | 147,282 / 147,282 / 147,282 |  |
| FindAllRecordPageLayouts | /metadata | query | getPageLayouts | 1 | 1 | 1 | 1 | 1 | 5 | 168,255 / 168,255 / 168,255 |  |
| FindAllViews | /metadata | query | getViews | 1 | 1 | 1 | 1 | 1 | 5 | 197,920 / 197,920 / 197,920 |  |
| FindFieldsWidgetViews | /metadata | query | getViews | 1 | 1 | 1 | 1 | 1 | 5 | 229,104 / 229,104 / 229,104 |  |
| FindManyApplications | /metadata | query | findManyApplications | 1 | 1 | 1 | 1 | 1 | 5 | 1,595 / 1,595 / 1,595 |  |
| FindManyCommandMenuItems | /metadata | query | commandMenuItems | 1 | 1 | 1 | 1 | 1 | 5 | 109,062 / 109,062 / 109,062 |  |
| FindManyFrontComponents | /metadata | query | frontComponents | 1 | 1 | 1 | 1 | 1 | 5 | 3,916 / 3,916 / 3,916 |  |
| FindManyLogicFunctions | /metadata | query | findManyLogicFunctions | 1 | 1 | 1 | 1 | 1 | 5 | 38 / 38 / 38 |  |
| FindManyNavigationMenuItems | /metadata | query | navigationMenuItems | 1 | 1 | 1 | 1 | 1 | 5 | 13,154 / 13,154 / 13,154 |  |
| FindMinimalMetadata | /metadata | query | minimalMetadata | 1 | 1 | 1 | 1 | 1 | 5 | 31,229 / 31,229 / 31,229 |  |
| FindTableWidgetViews | /metadata | query | getViews | 1 | 1 | 1 | 1 | 1 | 5 | 2,587 / 2,587 / 2,587 |  |
| GenerateFrontComponentApplicationTokenPair | /metadata | mutation | generateFrontComponentApplicationTokenPair | 1 | 1 | 1 | 1 | 1 | 5 | 318 / 318 / 318 |  |
| GetAgentChatChannels | /metadata | query | agentChatChannels | 1 | 1 | 1 | 1 | 1 | 5 | 263 / 263 / 263 |  |
| getAuthTokensFromLoginToken | /metadata | mutation | getAuthTokensFromLoginToken | 1 | 1 | 1 | 1 | 1 | 5 | 330 / 330 / 330 |  |
| GetCurrentUser | /metadata | query | currentUser | 1 | 1 | 1 | 1 | 1 | 5 | 342,875 / 342,875 / 342,875 |  |
| GetLoginTokenFromCredentials | /metadata | mutation | getLoginTokenFromCredentials | 1 | 1 | 1 | 1 | 1 | 5 | 169 / 169 / 169 |  |
| GetPublicWorkspaceDataByDomain | /metadata | query | getPublicWorkspaceDataByDomain | 1 | 1 | 1 | 1 | 1 | 5 | 507 / 507 / 507 |  |
| GetRecordPermissions | /metadata | query | recordPermissions | 1 | 1 | 1 | 1 | 1 | 5 | 4,918 / 4,918 / 4,918 |  |
| ObjectMetadataItems | /metadata | query | objects | 1 | 1 | 1 | 1 | 1 | 5 | 903,305 / 903,305 / 903,305 |  |
| UpdateView | /metadata | mutation | updateView |  |  |  |  | 3 | 3 | 3,589 / 3,589 / 4,664 |  |
| GET /rest/devices | /rest/* | other | - |  |  | 3 |  |  | 3 | 131 / 131 / 131 |  |
| GetCoreWorkflow | /graphql | query | coreWorkflowById | 2 |  |  |  |  | 2 | 442 / 444 / 444 |  |
| GetCoreWorkflows | /graphql | query | coreWorkflows | 1 |  |  |  |  | 1 | 3,003 / 3,003 / 3,003 |  |
| CurrentUserSessions | /metadata | query | currentUserSessions | 1 |  |  |  |  | 1 | 29,666 / 29,666 / 29,666 |  |
| GetAiChatUsage | /metadata | query | aiChatUsage, aiChatUserCreditsUsage | 1 |  |  |  |  | 1 | 59 / 59 / 59 |  |
| GetIframeWidgetMediaPermissions | /metadata | query | getPageLayoutWidget | 1 |  |  |  |  | 1 | 240 / 240 / 240 |  |
| **all 47 operations** | | | | 147 | 61 | 252 | 57 | 59 | **576** | | 0 |

Notes:

- Six operations (28 requests) are on `/graphql` and are not record operations: `GetCoreWorkflows`, `GetCoreWorkflow`, the three
  `GetTimeline...FromObjectRecord`, and `Search`. The other 41 operations (548 requests) are `/metadata` (39 operations, 540 requests),
  `GET /manifest.json` and `GET /rest/devices`.
- No non-record request was answered with a GraphQL error (the "with errors" column is 0); the one error of the corpus,
  `AggregateOpportunities`, is a record request.
- 14 of the 1,078 requests carry no `x-twenty-session-cookie` header: all of them are non-record: `GET /manifest.json` (5),
  the anonymous `currentUser` query of the Warehouse front component (6; `Accept: */*`) and `GET /rest/devices` (3). The
  `Authorization` header is never recorded, so what authenticated the last two is not established.
- **Not in the corpus, so not in these numbers** (the recorder skips them by its rules; counts from `first-corpus-observed.md`
  1b, the gateway's debug log, not recomputed here): the event-stream subscription `POST /metadata` `OnEventSubscription`
  (`text/event-stream`, 5, one per session), `GET /rest/sdk-client/...` JavaScript (5 + 5), `GET /rest/front-components/<id>`
  JavaScript (6), `GET /file/*` (2), and the HTML shell, the assets and the images. The non-record surface is larger than
  576 requests; the 576 are what is recorded in JSON.

## 2. (b) Does the answer change?

For each operation the requests are grouped by identical query text and identical variables (a "request identity"). Within a
group the recorded answers are compared (1) as text, byte for byte (the answer text is cut from the recorded line), and, when
they are not byte-identical, (2) after the rules of `eck/corpus/ignore.toml` - the difftest's normalisers and ignored paths,
with the path matching of `crm-difftest/src/ignore.rs` (`*` one segment, `**` one or more) reimplemented in the script - and (3) a difference that survives the
rules is listed by path (array positions written `*`). The columns "repeated" count groups with at least two requests;
a group asked once cannot be compared. "Distinct answers" is over the whole operation whatever the variables.

| operation | requests | request identities (asked once) | repeated: identical / equal after rules / key order only / different | distinct answers (bytes / after rules) | differs inside one session | paths that differ (array positions as `*`) |
|---|--:|--:|---|---|---|---|
| AddQueryToEventStream | 104 | 90 (85) | 5 / 0 / 0 / 0 | 1 / 1 | - |  |
| RemoveQueryFromEventStream | 86 | 74 (69) | 5 / 0 / 0 / 0 | 1 / 1 | - |  |
| TrackAnalytics | 55 | 49 (47) | 2 / 0 / 0 / 0 | 1 / 1 | - |  |
| MyConnectedAccounts | 40 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| MyCalendarChannels | 35 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| MyMessageChannels | 35 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| GetAgentChatChannelSummaries | 15 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| FindManyTimelineActivityTypes | 12 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| GetAgentChatOpenThreadsSummary | 10 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| FindOneFrontComponent | 8 | 2 (0) | 2 / 0 / 0 / 0 | 2 / 2 | - |  |
| GetApplicationSdkClientChecksums | 8 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| UpdateViewField | 8 | 8 (8) | 0 / 0 / 0 / 0 | 8 / 8 | - |  |
| Search | 7 | 4 (3) | 1 / 0 / 0 / 0 | 4 / 4 | - |  |
| GetTimelineCalendarEventsFromObjectRecord | 6 | 6 (6) | 0 / 0 / 0 / 0 | 6 / 6 | - |  |
| GetTimelineThreadChannelsFromObjectRecord | 6 | 6 (6) | 0 / 0 / 0 / 0 | 1 / 1 | - |  |
| GetTimelineThreadsFromObjectRecord | 6 | 6 (6) | 0 / 0 / 0 / 0 | 6 / 6 | - |  |
| (anonymous) | 6 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| FindOnePageLayout | 6 | 2 (1) | 1 / 0 / 0 / 0 | 2 / 2 | - |  |
| FindOnePageLayoutType | 6 | 2 (1) | 1 / 0 / 0 / 0 | 2 / 2 | - |  |
| GET /manifest.json | 5 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| CheckUserExists | 5 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| FindAllRecordFormPageLayouts | 5 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| FindAllRecordPageLayouts | 5 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| FindAllViews | 5 | 1 (0) | 0 / 0 / 0 / 1 | 2 / 2 | no | `/data/getViews/*/viewFields/*/updatedAt` |
| FindFieldsWidgetViews | 5 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| FindManyApplications | 5 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| FindManyCommandMenuItems | 5 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| FindManyFrontComponents | 5 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| FindManyLogicFunctions | 5 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| FindManyNavigationMenuItems | 5 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| FindMinimalMetadata | 5 | 1 (0) | 0 / 0 / 0 / 1 | 2 / 2 | no | `/data/minimalMetadata/collectionHashes/*/hash` |
| FindTableWidgetViews | 5 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| GenerateFrontComponentApplicationTokenPair | 5 | 1 (0) | 0 / 0 / 0 / 1 | 5 / 5 | no | `/data/generateFrontComponentApplicationTokenPair/applicationAccessToken/expiresAt`<br>`/data/generateFrontComponentApplicationTokenPair/applicationRefreshToken/expiresAt` |
| GetAgentChatChannels | 5 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| getAuthTokensFromLoginToken | 5 | 1 (0) | 0 / 0 / 0 / 1 | 5 / 5 | no | `/data/getAuthTokensFromLoginToken/tokens/accessOrWorkspaceAgnosticToken/expiresAt`<br>`/data/getAuthTokensFromLoginToken/tokens/refreshToken/expiresAt` |
| GetCurrentUser | 5 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| GetLoginTokenFromCredentials | 5 | 1 (0) | 0 / 0 / 0 / 1 | 5 / 5 | no | `/data/getLoginTokenFromCredentials/loginToken/expiresAt` |
| GetPublicWorkspaceDataByDomain | 5 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| GetRecordPermissions | 5 | 5 (5) | 0 / 0 / 0 / 0 | 5 / 5 | - |  |
| ObjectMetadataItems | 5 | 1 (0) | 1 / 0 / 0 / 0 | 1 / 1 | - |  |
| UpdateView | 3 | 3 (3) | 0 / 0 / 0 / 0 | 3 / 3 | - |  |
| GET /rest/devices | 3 | 3 (3) | 0 / 0 / 0 / 0 | 1 / 1 | - |  |
| GetCoreWorkflow | 2 | 2 (2) | 0 / 0 / 0 / 0 | 2 / 2 | - |  |
| GetCoreWorkflows | 1 | 1 (1) | 0 / 0 / 0 / 0 | 1 / 1 | - |  |
| CurrentUserSessions | 1 | 1 (1) | 0 / 0 / 0 / 0 | 1 / 1 | - |  |
| GetAiChatUsage | 1 | 1 (1) | 0 / 0 / 0 / 0 | 1 / 1 | - |  |
| GetIframeWidgetMediaPermissions | 1 | 1 (1) | 0 / 0 / 0 / 0 | 1 / 1 | - |  |
| **all** | **576** | | | | | |

By outcome (the requests add up to 576):

| outcome | operations | requests | operations |
|---|--:|--:|---|
| repeated requests identical; others asked once | 6 | 264 | AddQueryToEventStream, RemoveQueryFromEventStream, TrackAnalytics, Search, FindOnePageLayout, FindOnePageLayoutType |
| every repeated request got byte-identical answers | 24 | 244 | MyConnectedAccounts, MyCalendarChannels, MyMessageChannels, GetAgentChatChannelSummaries, FindManyTimelineActivityTypes, GetAgentChatOpenThreadsSummary, FindOneFrontComponent, GetApplicationSdkClientChecksums, (anonymous), GET /manifest.json, CheckUserExists, FindAllRecordFormPageLayouts, FindAllRecordPageLayouts, FindFieldsWidgetViews, FindManyApplications, FindManyCommandMenuItems, FindManyFrontComponents, FindManyLogicFunctions, FindManyNavigationMenuItems, FindTableWidgetViews, GetAgentChatChannels, GetCurrentUser, GetPublicWorkspaceDataByDomain, ObjectMetadataItems |
| no request was repeated: not comparable | 12 | 43 | UpdateViewField, GetTimelineCalendarEventsFromObjectRecord, GetTimelineThreadChannelsFromObjectRecord, GetTimelineThreadsFromObjectRecord, GetRecordPermissions, UpdateView, GET /rest/devices, GetCoreWorkflow, GetCoreWorkflows, CurrentUserSessions, GetAiChatUsage, GetIframeWidgetMediaPermissions |
| some repeated request got different answers | 5 | 25 | FindAllViews, FindMinimalMetadata, GenerateFrontComponentApplicationTokenPair, getAuthTokensFromLoginToken, GetLoginTokenFromCredentials |
| **all** | **47** | **576** | |

What the computation found:

- **Nothing was found different that the ignore rules would hide**: no answer to a non-record request differs only in what
  `ignore.toml` ignores or normalises, and none differs in key order only. (The one rule that concerns a non-record answer is the
  `loginToken` of `GetCurrentUser`; in the recorded text it is `[redacted]`, so it cannot show up as a difference here.)
- **Five operations got different answers to the same request**:
  - `GetLoginTokenFromCredentials`, `getAuthTokensFromLoginToken`, `GenerateFrontComponentApplicationTokenPair`: they differ
    in `expiresAt` only (the token strings are `[redacted]` in the files), all five answers different, one per session.
  - `FindAllViews` (at `viewFields/*/updatedAt`) and `FindMinimalMetadata` (at `collectionHashes/*/hash`): two answers each,
    shared by sessions `01,02` and `03,04,05`. Session 02 is the one with the 8 `UpdateViewField` writes; the answers asked in
    sessions 03-05 are the ones that come after them. Of the 43 collection hashes of `FindMinimalMetadata`, exactly one differs:
    `viewField` (`9569d0aa` in sessions 01 and 02, `58e49d5a` in 03, 04 and 05). No pair of answers inside one session differed.
- **24 operations (244 requests) got byte-identical answers every time they were repeated**, across five sessions on one stack
  within one day: that is evidence that nothing in them moves with time or with the session on this stack, not that they never move.
- **6 operations (264 requests) had some requests repeated, all the repeated ones byte-identical**; the rest of their requests were asked
  once (distinct variables: a stream id, a pathname, a search term).
- **12 operations (43 requests) cannot be compared**: every request of theirs differs in its variables (a record id, a page,
  a search term) or the operation was asked once.

## 3. (c) Where would the answer come from?

The class of each operation is **my reading** and is marked so in the JSON (`reading.basis`); next to it stands what the
corpus and the definitions show, computed. Classes: **1** derivable from `definitions.json` (1p: in part; the paths not found
are listed); **2** about the caller (current user, member, roles, permissions, connected accounts, sessions);
**3** server or workspace configuration; **4** state the frontend also writes (views, view fields, filters, sorts,
favourites, page layouts, command-menu items, workflows, channels); **5** something else, named in the reading; **mixed**: parts of
the answer belong to different classes.

| class | meaning | operations | requests |
|---|---|--:|--:|
| 1p | derivable from definitions.json in part | 2 | 10 |
| 2 | about the caller | 10 | 138 |
| 3 | server or workspace configuration | 2 | 10 |
| 4 | state the frontend also writes | 15 | 67 |
| 5 | something else (named in the reading) | 16 | 341 |
| mixed | parts of the answer belong to different classes | 2 | 10 |
| **all** | | **47** | **576** |

- class 2 (10): MyConnectedAccounts, MyCalendarChannels, MyMessageChannels, (anonymous), CheckUserExists, getAuthTokensFromLoginToken, GetLoginTokenFromCredentials, GetRecordPermissions, CurrentUserSessions, GetAiChatUsage
- class 3 (2): GET /manifest.json, GetPublicWorkspaceDataByDomain
- class 4 (15): UpdateViewField, FindOnePageLayout, FindOnePageLayoutType, FindAllRecordFormPageLayouts, FindAllRecordPageLayouts, FindAllViews, FindFieldsWidgetViews, FindManyCommandMenuItems, FindManyNavigationMenuItems, FindTableWidgetViews, GetAgentChatChannels, UpdateView, GetCoreWorkflow, GetCoreWorkflows, GetIframeWidgetMediaPermissions
- class 5 (16): AddQueryToEventStream, RemoveQueryFromEventStream, TrackAnalytics, GetAgentChatChannelSummaries, FindManyTimelineActivityTypes, GetAgentChatOpenThreadsSummary, FindOneFrontComponent, GetApplicationSdkClientChecksums, Search, GetTimelineCalendarEventsFromObjectRecord, GetTimelineThreadChannelsFromObjectRecord, GetTimelineThreadsFromObjectRecord, FindManyFrontComponents, FindManyLogicFunctions, GenerateFrontComponentApplicationTokenPair, GET /rest/devices
- class 1p (2): FindManyApplications, ObjectMetadataItems
- class mixed (2): FindMinimalMetadata, GetCurrentUser

- **Fully derivable from `definitions.json`: 0 operations.** Derivable in part: 2 (`ObjectMetadataItems`,
  `FindManyApplications`); `FindMinimalMetadata` has a derivable part (objects) next to two that are not.
- **About the caller (class 2): 10 operations, 138 requests**, plus the caller's part of `GetCurrentUser`.
- **State the frontend also writes (class 4): 15 operations, 67 requests.** The corpus writes only two of the kinds: views and view
  fields (`UpdateView`, `UpdateViewField`, section 5). For favourites (`FindManyNavigationMenuItems`), command-menu items, page layouts,
  workflows and agent-chat channels **no mutation of the corpus writes them**; that they are class 4 rests on the resolver
  file that serves each query also holding mutations for it (the last column below, from section 6), which says upstream can write it,
  not that this frontend did in these sessions. What would establish it: a recorded session in which the user adds a favourite, moves a
  navigation item, edits a page layout, a command-menu item, a workflow or a channel.

The last column, "by comparison" (added by WP-061; `eck/corpus/tools/doc10-by-comparison.mjs`), is what the comparison of the recorded sessions 01 and 03 of several callers found (`eck/docs/upstream/11-schema-and-callers.md`, `eck/contract/v2.59.3/callers/compare.json`): the answers of an operation are compared between callers of different roles; "only where the control differs too" marks a difference that also appears between two recordings of the same caller, so it is not about who asks.

| operation | class | reading (mine) | evidence computed from the corpus | by comparison |
|---|---|---|---|---|
| AddQueryToEventStream | 5 | registration of a watched query on the live-update stream (one open event-stream connection); not workspace data | holds the caller's workspace member id (5/104 requests) | not comparable (no request with the same identity at another caller); distinct answers equal |
| RemoveQueryFromEventStream | 5 | the same registry: unregisters a watched query from the event stream | - | not comparable (no request with the same identity at another caller); distinct answers equal |
| TrackAnalytics | 5 | analytics sink: the server takes the page view; the answer is `success: true`, nothing is read back | - | not comparable (no request with the same identity at another caller); distinct answers equal |
| MyConnectedAccounts | 2 | the caller's connected accounts (rows carry the caller's user-workspace id) | holds the caller's user-workspace id (40/40 requests) | differs (by caller): 9 paths, e.g. `/data/myConnectedAccounts/*/handle`, `/data/myConnectedAccounts/*/id`, `/data/myConnectedAccounts/*/provider` |
| MyCalendarChannels | 2 | the caller's calendar channels (each points at one of the caller's connected accounts) | - | differs (by caller): 7 paths, e.g. `/data/myCalendarChannels`, `/data/myCalendarChannels/*/connectedAccountId`, `/data/myCalendarChannels/*/handle` |
| MyMessageChannels | 2 | the caller's message channels (each points at one of the caller's connected accounts) | - | differs (by caller): 8 paths, e.g. `/data/myMessageChannels`, `/data/myMessageChannels/*/connectedAccount/handle`, `/data/myMessageChannels/*/connectedAccount/id` |
| GetAgentChatChannelSummaries | 5 | counts computed from agent-chat thread records (a viewer-scoped object), per caller | - | differs (by caller): 1 paths, e.g. `/data/agentChatChannelSummaries/*/assignedToMeCount` |
| FindManyTimelineActivityTypes | 5 | declarations by applications (timeline activity types); not in definitions.json; whether the frontend edits them: not established | - | same for all callers that asked it |
| GetAgentChatOpenThreadsSummary | 5 | counts computed from agent-chat thread records (a viewer-scoped object), per caller | - | differs (by caller): 7 paths, e.g. `/data/agentChatOpenThreadsSummary/hasUnreadOpenThread`, `/data/agentChatOpenThreadsSummary/needsInputThreadCount`, `/data/agentChatOpenThreadsSummary/openThreadCount` |
| FindOneFrontComponent | 5 | application registry: one front component with its application's variables and permissions | - | same for all callers that asked it |
| GetApplicationSdkClientChecksums | 5 | application registry: checksums of an application's generated SDK clients | - | same for all callers that asked it |
| UpdateViewField | 4 | writes a view field (a column's visibility, position, size, aggregate) | writes ids found as an `id` in the answers of: FindAllViews (5/5); the resolver file also has mutations: createManyViewFields, createViewField, deleteViewField, destroyViewField, updateViewField | not in the compared sessions (01, 03) |
| Search | 5 | computed from records (search over the object tables); refused by the gateway today as record-derived | - | not in the compared sessions (01, 03) |
| GetTimelineCalendarEventsFromObjectRecord | 5 | computed from records (calendar events of a record's related people) | - | differs (control did not ask it): 3 paths, e.g. `/data/getTimelineCalendarEventsFromObjectRecord/timelineCalendarEvents/*/description`, `/data/getTimelineCalendarEventsFromObjectRecord/timelineCalendarEvents/*/title`, `/data/getTimelineCalendarEventsFromObjectRecord/timelineCalendarEvents/*/visibility` |
| GetTimelineThreadChannelsFromObjectRecord | 5 | computed from records (message channels of a record's message threads) | - | same for all callers that asked it |
| GetTimelineThreadsFromObjectRecord | 5 | computed from records (message threads of a record's related people) | holds the caller's workspace member id (6/6 requests) | same for all callers that asked it |
| (anonymous) | 2 | current user, id / e-mail / workspace name: the caller (sent by the Warehouse front component) | holds the caller's user id (6/6 requests), workspace id (6/6 requests) | asked by the baseline only (object-restricted) |
| FindOnePageLayout | 4 | one page layout by id; the resolver file also holds mutations | the resolver file also has mutations: createPageLayout, destroyPageLayout, resetPageLayoutTabToDefault, resetPageLayoutToDefault, resetPageLayoutWidgetToDefault, updatePageLayout, updatePageLayoutWithTabsAndWidgets | same for all callers that asked it |
| FindOnePageLayoutType | 4 | the type of one page layout by id; the resolver file also holds mutations | the resolver file also has mutations: createPageLayout, destroyPageLayout, resetPageLayoutTabToDefault, resetPageLayoutToDefault, resetPageLayoutWidgetToDefault, updatePageLayout, updatePageLayoutWithTabsAndWidgets | same for all callers that asked it |
| GET /manifest.json | 3 | a static file of the frontend build (the web-app manifest) | - | same for all callers that asked it |
| CheckUserExists | 2 | identity lookup of the e-mail asked about (the user table), before sign-in | - | not comparable (no request with the same identity at another caller); distinct answers equal |
| FindAllRecordFormPageLayouts | 4 | page layouts of the record forms; the resolver file also holds mutations | the resolver file also has mutations: createPageLayout, destroyPageLayout, resetPageLayoutTabToDefault, resetPageLayoutToDefault, resetPageLayoutWidgetToDefault, updatePageLayout, updatePageLayoutWithTabsAndWidgets | same for all callers that asked it |
| FindAllRecordPageLayouts | 4 | page layouts of the record pages (tabs and widgets); the resolver file also holds mutations | the resolver file also has mutations: createPageLayout, destroyPageLayout, resetPageLayoutTabToDefault, resetPageLayoutToDefault, resetPageLayoutWidgetToDefault, updatePageLayout, updatePageLayoutWithTabsAndWidgets | same for all callers that asked it |
| FindAllViews | 4 | views of tables, boards, calendars and lists; written by UpdateView and UpdateViewField | holds an id written by UpdateViewField, UpdateView (5/5, 5/5 requests); answers differ between sessions (T2); the resolver file also has mutations: createView, deleteView, destroyView, updateView, upsertViewWidget | differs (only where the control differs too): 4 paths, e.g. `/data/getViews/*/viewGroups/*/createdAt`, `/data/getViews/*/viewGroups/*/id`, `/data/getViews/*/viewGroups/*/updatedAt` |
| FindFieldsWidgetViews | 4 | views of the fields widget; the same family as FindAllViews | the resolver file also has mutations: createView, deleteView, destroyView, updateView, upsertViewWidget | same for all callers that asked it |
| FindManyApplications | 1p | installed applications: id, name and universal identifier are in definitions.json, the other keys are not | 9 of 34 leaves equal to definitions.json | same for all callers that asked it |
| FindManyCommandMenuItems | 4 | the command menu's items; the resolver file also holds mutations | the resolver file also has mutations: createCommandMenuItem, deleteCommandMenuItem, resetCommandMenuItem, updateCommandMenuItem | same for all callers that asked it |
| FindManyFrontComponents | 5 | application registry: the front components of installed applications | - | same for all callers that asked it |
| FindManyLogicFunctions | 5 | application registry: logic functions (none in this workspace) | - | same for all callers that asked it |
| FindManyNavigationMenuItems | 4 | the left navigation (favourites, folders, links); the resolver file also holds mutations | the resolver file also has mutations: createManyNavigationMenuItems, createNavigationMenuItem, deleteManyNavigationMenuItems, deleteNavigationMenuItem, updateManyNavigationMenuItems, updateNavigationMenuItem | same for all callers that asked it |
| FindMinimalMetadata | mixed | objects (class 1, in part), views (class 4), per-collection cache hashes (class 5) | holds an id written by UpdateView (5/5 requests); 576 of 1,668 leaves equal to definitions.json; answers differ between sessions (T2) | differs (only where the control differs too): 1 paths, e.g. `/data/minimalMetadata/collectionHashes/*/hash` |
| FindTableWidgetViews | 4 | views of the widget types; the same family as FindAllViews | the resolver file also has mutations: createView, deleteView, destroyView, updateView, upsertViewWidget | same for all callers that asked it |
| GenerateFrontComponentApplicationTokenPair | 5 | application runtime: mints an access and a refresh token for an application (`expiresAt` differs per call) | answers differ between sessions (T2) | differs (only where the control differs too): 2 paths, e.g. `/data/generateFrontComponentApplicationTokenPair/applicationAccessToken/expiresAt`, `/data/generateFrontComponentApplicationTokenPair/applicationRefreshToken/expiresAt` |
| GetAgentChatChannels | 4 | agent-chat channels (workspace rows; `isAccessible` depends on the caller's roles); the resolver file also holds mutations | the resolver file also has mutations: createAgentChatChannel, deleteAgentChatChannel, markAgentChatThreadAsDoneInChannel, moveAgentChatThreadToChannel, reopenAgentChatThreadInChannel, snoozeAgentChatThreadInChannel, updateAgentChatChannel | same for all callers that asked it |
| getAuthTokensFromLoginToken | 2 | sign-in step 2: exchanges the login token for the session tokens (`expiresAt` differs per call) | answers differ between sessions (T2) | not comparable (no request with the same identity at another caller); distinct answers differ |
| GetCurrentUser | mixed | the caller (user, member, permissions, sign-in options), the workspace's configuration, and the workspace-member records | holds the caller's user id (5/5 requests), workspace member id (5/5 requests), user-workspace id (5/5 requests), workspace id (5/5 requests); 10 of 7,819 leaves equal to definitions.json | differs (by caller): 23 paths, e.g. `/data/currentUser/currentUserWorkspace/objectRecordsPermissions/*/canCreateAllRecords`, `/data/currentUser/currentUserWorkspace/objectRecordsPermissions/*/canDestroyAllRecords`, `/data/currentUser/currentUserWorkspace/objectRecordsPermissions/*/canSoftDeleteAllRecords` |
| GetLoginTokenFromCredentials | 2 | sign-in step 1: checks the password, mints a login token (`expiresAt` differs per call) | answers differ between sessions (T2) | not comparable (no request with the same identity at another caller); distinct answers differ |
| GetPublicWorkspaceDataByDomain | 3 | workspace public data and sign-in options for the requested origin | holds the caller's workspace id (5/5 requests) | not comparable (no request with the same identity at another caller); distinct answers equal |
| GetRecordPermissions | 2 | the caller's permissions on the records asked about | - | not comparable (no request with the same identity at another caller); distinct answers differ |
| ObjectMetadataItems | 1p | the object and field definitions: in definitions.json in part; the paths not found are listed | 15,640 of 28,329 leaves equal to definitions.json | same for all callers that asked it |
| UpdateView | 4 | writes a view (here: the board's grouping field) | writes ids found as an `id` in the answers of: FindMinimalMetadata (5/5), FindAllViews (5/5); the resolver file also has mutations: createView, deleteView, destroyView, updateView, upsertViewWidget | not in the compared sessions (01, 03) |
| GET /rest/devices | 5 | a record read through the REST record API (the `device` object), not through GraphQL | - | same for all callers that asked it |
| GetCoreWorkflow | 4 | one workflow by id; the resolver file also holds mutations | the resolver file also has mutations: createCoreWorkflow, deleteCoreWorkflows, discardCoreWorkflowDraft, duplicateCoreWorkflow, updateCoreWorkflow, updateCoreWorkflowVisibility | not comparable (no request with the same identity at another caller); distinct answers differ |
| GetCoreWorkflows | 4 | workflows (the workflow editor writes them); the resolver file also holds mutations | the resolver file also has mutations: createCoreWorkflow, deleteCoreWorkflows, discardCoreWorkflowDraft, duplicateCoreWorkflow, updateCoreWorkflow, updateCoreWorkflowVisibility | differs (only where the control differs too): 2 paths, e.g. `/data/coreWorkflows/runSummaries/*/recentRuns`, `/data/coreWorkflows/runSummaries/*/runCountLast14Days` |
| CurrentUserSessions | 2 | the caller's sessions; one more is written at each sign-in | holds the caller's workspace id (1/1 requests) | differs (only where the control differs too): 6 paths, e.g. `/data/currentUserSessions/*/createdAt`, `/data/currentUserSessions/*/expiresAt`, `/data/currentUserSessions/*/id` |
| GetAiChatUsage | 2 | the caller's AI chat usage (both values null in the corpus) | - | same for all callers that asked it |
| GetIframeWidgetMediaPermissions | 4 | a page-layout widget by id (with its application's iframe permissions); the resolver file also holds mutations | the resolver file also has mutations: createPageLayoutWidget, destroyPageLayoutWidget, updatePageLayoutWidget | same for all callers that asked it |

Operations whose answer holds parts of different classes, with the number of leaves of one answer in each part
(`__typename` left out):

| operation | top-level part | leaves in one answer | class (my reading) |
|---|---|--:|---|
| GetCurrentUser | id | 1 | 2 |
| GetCurrentUser | firstName | 1 | 2 |
| GetCurrentUser | lastName | 1 | 2 |
| GetCurrentUser | email | 1 | 2 |
| GetCurrentUser | hasPassword | 1 | 2 |
| GetCurrentUser | canAccessFullAdminPanel | 1 | 2 |
| GetCurrentUser | canImpersonate | 1 | 2 |
| GetCurrentUser | supportUserHash | 1 | 2 |
| GetCurrentUser | onboardingStatus | 1 | 2 |
| GetCurrentUser | previousOnboardingStatus | 1 | 2 |
| GetCurrentUser | isWorkspaceCreator | 1 | 2 |
| GetCurrentUser | workspaceMember | 16 | 2 |
| GetCurrentUser | workspaceMembers | 7035 | 5 (workspace-member records) |
| GetCurrentUser | deletedWorkspaceMembers | 1 | 5 (workspace-member records) |
| GetCurrentUser | currentUserWorkspace | 596 | 2 |
| GetCurrentUser | currentWorkspace | 140 | 3 |
| GetCurrentUser | availableWorkspaces | 19 | 2 |
| GetCurrentUser | userVars | 1 | 2 |
| FindMinimalMetadata | objectMetadataItems | 432 | 1p |
| FindMinimalMetadata | views | 316 | 4 |
| FindMinimalMetadata | collectionHashes | 86 | 5 (cache hashes of the metadata collections) |

Class 5 is the largest class by requests (341 of 576): 245 of them are the live-update registrations (190) and the page-view
analytics (55), which carry no data; the rest are the computed-from-records operations (`Search`, the timelines, the agent-chat
counts, the REST device list), the application registry, and the application token minting.

### 3.1 The comparison with `definitions.json` (class 1)

For every operation, every distinct recorded answer was walked and each leaf compared with `definitions.json`: the node is matched
to an entry by its `id` (an object, a field or an application), or, where a node has no `id` of its own, to the same place in the
entry of its parent; a leaf counts as **equal** if the entry has that key with that value, **same key, different value**, **key not in
the entry** (the entry exists, the key does not), or **no entry found**. `__typename` leaves are GraphQL type names, derived from the
query and not data, and are left out (their number is shown). An operation is "all leaves equal" only if every leaf is.

| operation | distinct answers counted | leaves | equal to definitions.json | same key, different value | key not in the entry | no entry found | `__typename` left out | all leaves equal |
|---|--:|--:|--:|--:|--:|--:|--:|---|
| AddQueryToEventStream | 1 | 1 | 0 | 0 | 0 | 1 | 0 | no |
| RemoveQueryFromEventStream | 1 | 1 | 0 | 0 | 0 | 1 | 0 | no |
| TrackAnalytics | 1 | 1 | 0 | 0 | 0 | 1 | 1 | no |
| MyConnectedAccounts | 1 | 90 | 0 | 0 | 0 | 90 | 5 | no |
| MyCalendarChannels | 1 | 39 | 0 | 0 | 0 | 39 | 3 | no |
| MyMessageChannels | 1 | 105 | 0 | 0 | 0 | 105 | 10 | no |
| GetAgentChatChannelSummaries | 1 | 10 | 0 | 0 | 0 | 10 | 1 | no |
| FindManyTimelineActivityTypes | 1 | 160 | 0 | 0 | 0 | 160 | 32 | no |
| GetAgentChatOpenThreadsSummary | 1 | 10 | 0 | 0 | 0 | 10 | 1 | no |
| FindOneFrontComponent | 2 | 22 | 0 | 0 | 0 | 22 | 2 | no |
| GetApplicationSdkClientChecksums | 1 | 2 | 0 | 0 | 0 | 2 | 1 | no |
| UpdateViewField | 8 | 104 | 0 | 0 | 0 | 104 | 8 | no |
| Search | 4 | 624 | 0 | 0 | 0 | 624 | 162 | no |
| GetTimelineCalendarEventsFromObjectRecord | 6 | 391 | 0 | 0 | 0 | 391 | 56 | no |
| GetTimelineThreadChannelsFromObjectRecord | 1 | 3 | 0 | 0 | 0 | 3 | 1 | no |
| GetTimelineThreadsFromObjectRecord | 6 | 1,786 | 0 | 0 | 0 | 1,786 | 268 | no |
| (anonymous) | 1 | 4 | 0 | 0 | 0 | 4 | 0 | no |
| FindOnePageLayout | 2 | 95 | 0 | 0 | 0 | 95 | 12 | no |
| FindOnePageLayoutType | 2 | 4 | 0 | 0 | 0 | 4 | 2 | no |
| GET /manifest.json | 1 | 230 | 0 | 0 | 0 | 230 | 0 | no |
| CheckUserExists | 1 | 3 | 0 | 0 | 0 | 3 | 1 | no |
| FindAllRecordFormPageLayouts | 1 | 3,734 | 0 | 0 | 0 | 3,734 | 548 | no |
| FindAllRecordPageLayouts | 1 | 4,317 | 0 | 0 | 0 | 4,317 | 604 | no |
| FindAllViews | 2 | 12,994 | 0 | 0 | 0 | 12,994 | 884 | no |
| FindFieldsWidgetViews | 1 | 7,061 | 0 | 0 | 0 | 7,061 | 523 | no |
| FindManyApplications | 1 | 34 | 9 | 0 | 25 | 0 | 5 | no |
| FindManyCommandMenuItems | 1 | 3,051 | 0 | 0 | 0 | 3,051 | 153 | no |
| FindManyFrontComponents | 1 | 76 | 0 | 0 | 0 | 76 | 6 | no |
| FindManyLogicFunctions | 1 | 1 | 0 | 0 | 0 | 1 | 0 | no |
| FindManyNavigationMenuItems | 1 | 483 | 0 | 0 | 0 | 483 | 23 | no |
| FindMinimalMetadata | 2 | 1,668 | 576 | 0 | 288 | 804 | 342 | no |
| FindTableWidgetViews | 1 | 79 | 0 | 0 | 0 | 79 | 5 | no |
| GenerateFrontComponentApplicationTokenPair | 5 | 20 | 0 | 0 | 0 | 20 | 15 | no |
| GetAgentChatChannels | 1 | 8 | 0 | 0 | 0 | 8 | 1 | no |
| getAuthTokensFromLoginToken | 5 | 20 | 0 | 0 | 0 | 20 | 20 | no |
| GetCurrentUser | 1 | 7,819 | 10 | 0 | 9 | 7,800 | 2,102 | no |
| GetLoginTokenFromCredentials | 5 | 10 | 0 | 0 | 0 | 10 | 10 | no |
| GetPublicWorkspaceDataByDomain | 1 | 13 | 0 | 0 | 0 | 13 | 4 | no |
| GetRecordPermissions | 5 | 540 | 0 | 0 | 0 | 540 | 180 | no |
| ObjectMetadataItems | 1 | 28,329 | 15,640 | 80 | 12,605 | 4 | 2,670 | no |
| UpdateView | 3 | 374 | 0 | 0 | 0 | 374 | 28 | no |
| GET /rest/devices | 1 | 6 | 0 | 0 | 0 | 6 | 0 | no |
| GetCoreWorkflow | 2 | 20 | 0 | 0 | 0 | 20 | 2 | no |
| GetCoreWorkflows | 1 | 59 | 0 | 0 | 0 | 59 | 16 | no |
| CurrentUserSessions | 1 | 793 | 0 | 0 | 0 | 793 | 61 | no |
| GetAiChatUsage | 1 | 2 | 0 | 0 | 0 | 2 | 0 | no |
| GetIframeWidgetMediaPermissions | 1 | 4 | 0 | 0 | 0 | 4 | 1 | no |

No operation is fully derivable. The three that have anything in common with the definitions, exactly:

#### FindManyApplications

Found (same path, same value, on the entry with the same id):

```
/data/findManyApplications/*/id
/data/findManyApplications/*/name
/data/findManyApplications/*/universalIdentifier
```

Not found (path; leaves with a different value / key not in the entry / no entry):

```
/data/findManyApplications/*/applicationRegistration  0 / 1 / 0
/data/findManyApplications/*/applicationRegistration/id  0 / 2 / 0
/data/findManyApplications/*/applicationRegistration/latestAvailableVersion  0 / 2 / 0
/data/findManyApplications/*/applicationRegistration/sourceType  0 / 2 / 0
/data/findManyApplications/*/applicationRegistrationId  0 / 3 / 0
/data/findManyApplications/*/defaultRoleId  0 / 3 / 0
/data/findManyApplications/*/description  0 / 3 / 0
/data/findManyApplications/*/grantRoleId  0 / 3 / 0
/data/findManyApplications/*/logoUrl  0 / 3 / 0
/data/findManyApplications/*/version  0 / 3 / 0
```

#### FindMinimalMetadata

Found (same path, same value, on the entry with the same id):

```
/data/minimalMetadata/objectMetadataItems/*/id
/data/minimalMetadata/objectMetadataItems/*/isActive
/data/minimalMetadata/objectMetadataItems/*/isRemote
/data/minimalMetadata/objectMetadataItems/*/isSystem
/data/minimalMetadata/objectMetadataItems/*/namePlural
/data/minimalMetadata/objectMetadataItems/*/nameSingular
```

Not found (path; leaves with a different value / key not in the entry / no entry):

```
/data/minimalMetadata/collectionHashes/*/collectionName  0 / 0 / 86
/data/minimalMetadata/collectionHashes/*/hash  0 / 0 / 86
/data/minimalMetadata/objectMetadataItems/*/icon  0 / 96 / 0
/data/minimalMetadata/objectMetadataItems/*/labelPlural  0 / 96 / 0
/data/minimalMetadata/objectMetadataItems/*/labelSingular  0 / 96 / 0
/data/minimalMetadata/views/*/id  0 / 0 / 158
/data/minimalMetadata/views/*/key  0 / 0 / 158
/data/minimalMetadata/views/*/objectMetadataId  0 / 0 / 158
/data/minimalMetadata/views/*/type  0 / 0 / 158
```

#### ObjectMetadataItems

Found (same path, same value, on the entry with the same id):

```
/data/objects/edges/*/node/applicationId
/data/objects/edges/*/node/fieldsList/*/defaultValue
/data/objects/edges/*/node/fieldsList/*/id
/data/objects/edges/*/node/fieldsList/*/isActive
/data/objects/edges/*/node/fieldsList/*/isNullable
/data/objects/edges/*/node/fieldsList/*/isSystem
/data/objects/edges/*/node/fieldsList/*/isUnique
/data/objects/edges/*/node/fieldsList/*/morphId
/data/objects/edges/*/node/fieldsList/*/morphRelations
/data/objects/edges/*/node/fieldsList/*/morphRelations/*/sourceFieldMetadata/id
/data/objects/edges/*/node/fieldsList/*/morphRelations/*/sourceObjectMetadata/id
/data/objects/edges/*/node/fieldsList/*/morphRelations/*/sourceObjectMetadata/namePlural
/data/objects/edges/*/node/fieldsList/*/morphRelations/*/sourceObjectMetadata/nameSingular
/data/objects/edges/*/node/fieldsList/*/morphRelations/*/targetFieldMetadata/id
/data/objects/edges/*/node/fieldsList/*/morphRelations/*/targetFieldMetadata/name
/data/objects/edges/*/node/fieldsList/*/morphRelations/*/targetObjectMetadata/id
/data/objects/edges/*/node/fieldsList/*/morphRelations/*/targetObjectMetadata/namePlural
/data/objects/edges/*/node/fieldsList/*/morphRelations/*/targetObjectMetadata/nameSingular
/data/objects/edges/*/node/fieldsList/*/morphRelations/*/type
/data/objects/edges/*/node/fieldsList/*/name
/data/objects/edges/*/node/fieldsList/*/options
/data/objects/edges/*/node/fieldsList/*/relation
/data/objects/edges/*/node/fieldsList/*/relation/sourceFieldMetadata/id
/data/objects/edges/*/node/fieldsList/*/relation/sourceFieldMetadata/name
/data/objects/edges/*/node/fieldsList/*/relation/sourceObjectMetadata/id
/data/objects/edges/*/node/fieldsList/*/relation/sourceObjectMetadata/namePlural
/data/objects/edges/*/node/fieldsList/*/relation/sourceObjectMetadata/nameSingular
/data/objects/edges/*/node/fieldsList/*/relation/targetFieldMetadata/id
/data/objects/edges/*/node/fieldsList/*/relation/targetFieldMetadata/name
/data/objects/edges/*/node/fieldsList/*/relation/targetObjectMetadata/id
/data/objects/edges/*/node/fieldsList/*/relation/targetObjectMetadata/namePlural
/data/objects/edges/*/node/fieldsList/*/relation/targetObjectMetadata/nameSingular
/data/objects/edges/*/node/fieldsList/*/relation/type
/data/objects/edges/*/node/fieldsList/*/settings
/data/objects/edges/*/node/fieldsList/*/type
/data/objects/edges/*/node/fieldsList/*/universalIdentifier
/data/objects/edges/*/node/id
/data/objects/edges/*/node/isActive
/data/objects/edges/*/node/isRemote
/data/objects/edges/*/node/isSystem
/data/objects/edges/*/node/namePlural
/data/objects/edges/*/node/nameSingular
/data/objects/edges/*/node/universalIdentifier
```

Not found (path; leaves with a different value / key not in the entry / no entry):

```
/data/objects/edges/*/node/color  0 / 48 / 0
/data/objects/edges/*/node/createdAt  0 / 48 / 0
/data/objects/edges/*/node/description  0 / 48 / 0
/data/objects/edges/*/node/duplicateCriteria  0 / 46 / 0
/data/objects/edges/*/node/duplicateCriteria/*/*  0 / 6 / 0
/data/objects/edges/*/node/fieldsList/*/applicationId  0 / 846 / 0
/data/objects/edges/*/node/fieldsList/*/createdAt  0 / 846 / 0
/data/objects/edges/*/node/fieldsList/*/description  0 / 846 / 0
/data/objects/edges/*/node/fieldsList/*/icon  0 / 846 / 0
/data/objects/edges/*/node/fieldsList/*/isLabelSyncedWithName  0 / 846 / 0
/data/objects/edges/*/node/fieldsList/*/isSearchable  0 / 846 / 0
/data/objects/edges/*/node/fieldsList/*/isSystemSideEffect  0 / 846 / 0
/data/objects/edges/*/node/fieldsList/*/isUIEditable  0 / 846 / 0
/data/objects/edges/*/node/fieldsList/*/label  0 / 846 / 0
/data/objects/edges/*/node/fieldsList/*/morphRelations/*/sourceFieldMetadata/name  80 / 0 / 0
/data/objects/edges/*/node/fieldsList/*/updatedAt  0 / 846 / 0
/data/objects/edges/*/node/icon  0 / 48 / 0
/data/objects/edges/*/node/imageIdentifierFieldMetadataId  0 / 48 / 0
/data/objects/edges/*/node/indexMetadataList  0 / 1 / 0
/data/objects/edges/*/node/indexMetadataList/*/applicationId  0 / 191 / 0
/data/objects/edges/*/node/indexMetadataList/*/createdAt  0 / 191 / 0
/data/objects/edges/*/node/indexMetadataList/*/id  0 / 191 / 0
/data/objects/edges/*/node/indexMetadataList/*/indexFieldMetadataList/*/createdAt  0 / 224 / 0
/data/objects/edges/*/node/indexMetadataList/*/indexFieldMetadataList/*/fieldMetadataId  0 / 224 / 0
/data/objects/edges/*/node/indexMetadataList/*/indexFieldMetadataList/*/id  0 / 224 / 0
/data/objects/edges/*/node/indexMetadataList/*/indexFieldMetadataList/*/order  0 / 224 / 0
/data/objects/edges/*/node/indexMetadataList/*/indexFieldMetadataList/*/subFieldName  0 / 224 / 0
/data/objects/edges/*/node/indexMetadataList/*/indexFieldMetadataList/*/updatedAt  0 / 224 / 0
/data/objects/edges/*/node/indexMetadataList/*/indexType  0 / 191 / 0
/data/objects/edges/*/node/indexMetadataList/*/indexWhereClause  0 / 191 / 0
/data/objects/edges/*/node/indexMetadataList/*/isSystemSideEffect  0 / 191 / 0
/data/objects/edges/*/node/indexMetadataList/*/isUnique  0 / 191 / 0
/data/objects/edges/*/node/indexMetadataList/*/name  0 / 191 / 0
/data/objects/edges/*/node/indexMetadataList/*/updatedAt  0 / 191 / 0
/data/objects/edges/*/node/isAuditLogged  0 / 48 / 0
/data/objects/edges/*/node/isLabelSyncedWithName  0 / 48 / 0
/data/objects/edges/*/node/isSearchable  0 / 48 / 0
/data/objects/edges/*/node/isUICreatable  0 / 48 / 0
/data/objects/edges/*/node/isUIEditable  0 / 48 / 0
/data/objects/edges/*/node/labelIdentifierFieldMetadataId  0 / 48 / 0
/data/objects/edges/*/node/labelPlural  0 / 48 / 0
/data/objects/edges/*/node/labelSingular  0 / 48 / 0
/data/objects/edges/*/node/openRecordIn  0 / 48 / 0
/data/objects/edges/*/node/searchFieldMetadataList  0 / 15 / 0
/data/objects/edges/*/node/searchFieldMetadataList/*/createdAt  0 / 41 / 0
/data/objects/edges/*/node/searchFieldMetadataList/*/fieldMetadataId  0 / 41 / 0
/data/objects/edges/*/node/searchFieldMetadataList/*/id  0 / 41 / 0
/data/objects/edges/*/node/searchFieldMetadataList/*/position  0 / 41 / 0
/data/objects/edges/*/node/searchFieldMetadataList/*/tsVectorFieldMetadataId  0 / 41 / 0
/data/objects/edges/*/node/searchFieldMetadataList/*/updatedAt  0 / 41 / 0
/data/objects/edges/*/node/shortcut  0 / 48 / 0
/data/objects/edges/*/node/updatedAt  0 / 48 / 0
/data/objects/pageInfo/endCursor  0 / 0 / 1
/data/objects/pageInfo/hasNextPage  0 / 0 / 1
/data/objects/pageInfo/hasPreviousPage  0 / 0 / 1
/data/objects/pageInfo/startCursor  0 / 0 / 1
```

#### GetCurrentUser

Found (same path, same value, on the entry with the same id):

```
/data/currentUser/currentWorkspace/installedApplications/*/id
/data/currentUser/currentWorkspace/installedApplications/*/name
/data/currentUser/currentWorkspace/installedApplications/*/universalIdentifier
/data/currentUser/currentWorkspace/workspaceCustomApplication/id
```

Not found: 134 path shapes, 7,809 leaves; the full list is in the JSON (`operations[].against_definitions.shapes_not_found`).


`GetCurrentUser` shares 10 leaves (the 3 applications' `id`, `name`, `universalIdentifier`, and the custom application's id).

Two more computed facts about the match: all 48 objects and all 846 fields of `ObjectMetadataItems` have their `id` in
`definitions.json` (48/48, 846/846), so the *set* of objects and fields is the definitions'; and the 48 `objectRecordsPermissions`
rows of `GetCurrentUser` name exactly the objects of the definitions (48/48), the 3 `installedApplications` are the definitions'
3 applications.

### 3.2 Other computed evidence for the reading

- **The caller's ids.** `GetCurrentUser` holds the caller's user id, workspace-member id, user-workspace id and workspace id in all 5
  answers; `MyConnectedAccounts` holds the user-workspace id in 40 of 40; the anonymous `currentUser` holds the user id and workspace
  id in 6 of 6 (the last column of the table above lists the rest). Only one caller was recorded, so the corpus cannot tell what
  differs *between* callers; every "about the caller" is a reading from the content and the names.
- **The channels belong to the connected accounts.** In all 5 sessions every one of the 3 calendar channels and 5 message channels points at
  one of the 5 connected accounts of `MyConnectedAccounts`.
- **The agent-chat counts follow thread rows.** In all 5 sessions the 17 thread rows of the record answer `FindManyAgentChatThreads` contain
  3 in the one channel, of which 2 have an assignee and 1 has none; `GetAgentChatChannelSummaries` says `openCount` 3, `assignedCount` 2,
  `unassignedCount` 1. `GetAgentChatOpenThreadsSummary` says `openThreadCount` 15 and `unassignedThreadCount` 15 against the same 17 rows:
  the rule that gives 15 is **not established** (what would establish it: asking the reference for the same threads with one
  more state changed, or reading the resolver).
- **Written ids.** The id of every view field that `UpdateViewField` wrote is found as an `id` in `FindAllViews` (5 of 5 requests); the
  id of the view that `UpdateView` wrote is found in `FindAllViews` and in `FindMinimalMetadata` (5 of 5 each). No other operation
  holds an id the corpus wrote. This is the computed basis for class 4 of the views; the other class-4 operations rest on the
  resolver evidence above.
- **`GetCurrentUser` is mostly records.** 7,035 of its 7,819 leaves (90%; the answer is 343 KB) are the 1,005 listed workspace members
  (`workspaceMembers`, the same number as `workspaceMembersCount`, and as the 1,005 `workspaceMember` records of `import-observed.md`).
- **`CurrentUserSessions` lists 61 sessions** while the corpus signs in 5 times; one is `isCurrent`. Sessions are state the server writes
  at each sign-in (`getAuthTokensFromLoginToken`); the other 56 come from earlier work on the stack.

## 4. (d) The start-up sequence

The corpus has no separate cold load of the People table: `coldload.mjs` throws its recording away (its header says so), and
the files are written in the order **responses complete**, not the order requests were sent (FORMAT.md). So three views, each
labelled:

**(1) The first 24 requests of every session are non-record, and are the same 24 operations in every session.** Each session starts with
the sign-in page and the load of the app after it; the first record request of every session, as the 25th, is `FindManyAgentChatThreads`.
The 24 are the same multiset of operations in all five sessions, in five different orders (parallel requests complete in
different orders); session 02's order is the table below.

| session | requests before the first record request | the first record request | requests before the first `FindManyPeople` (non-record + record) |
|---|--:|---|---|
| 01-navigation | 24 (all non-record) | #25 FindManyAgentChatThreads | #65: 54 + 10 |
| 02-table-views | 24 (all non-record) | #25 FindManyAgentChatThreads | #48: 45 + 2 |
| 03-record-pages | 24 (all non-record) | #25 FindManyAgentChatThreads | #47: 44 + 2 |
| 04-search-and-filters | 24 (all non-record) | #25 FindManyAgentChatThreads | #63: 53 + 9 |
| 05-kanban-and-groups | 24 (all non-record) | #25 FindManyAgentChatThreads | #76: 52 + 23 |

**(2) Session 02, in full, up to the first `FindManyPeople`** (People is the first thing session 02 opens after signing in): 45
non-record requests and 2 record requests (`FindManyAgentChatThreads` at 25 and `AggregatePeople`, a count, at 46; the list
`FindManyPeople` is the 48th request). Classes are the readings of section 3; "record operation" rows are the
2 record requests. Row 47, an `AddQueryToEventStream`, is the People table registering its live query.

| # | seq | operation | endpoint | class (my reading) |
|--:|--:|---|---|---|
| 1 | 1 | GET /manifest.json | /manifest.json | 3 |
| 2 | 2 | GetPublicWorkspaceDataByDomain | /metadata | 3 |
| 3 | 3 | CheckUserExists | /metadata | 2 |
| 4 | 4 | TrackAnalytics | /metadata | 5 |
| 5 | 5 | GetLoginTokenFromCredentials | /metadata | 2 |
| 6 | 6 | getAuthTokensFromLoginToken | /metadata | 2 |
| 7 | 7 | GetCurrentUser | /metadata | mixed |
| 8 | 8 | GetAgentChatChannels | /metadata | 4 |
| 9 | 9 | GetAgentChatChannelSummaries | /metadata | 5 |
| 10 | 10 | MyConnectedAccounts | /metadata | 2 |
| 11 | 11 | FindMinimalMetadata | /metadata | mixed |
| 12 | 12 | FindManyApplications | /metadata | 1p |
| 13 | 13 | ObjectMetadataItems | /metadata | 1p |
| 14 | 14 | FindAllViews | /metadata | 4 |
| 15 | 15 | FindTableWidgetViews | /metadata | 4 |
| 16 | 16 | FindAllRecordFormPageLayouts | /metadata | 4 |
| 17 | 17 | FindAllRecordPageLayouts | /metadata | 4 |
| 18 | 18 | FindFieldsWidgetViews | /metadata | 4 |
| 19 | 19 | FindManyLogicFunctions | /metadata | 5 |
| 20 | 20 | FindManyNavigationMenuItems | /metadata | 4 |
| 21 | 21 | FindManyFrontComponents | /metadata | 5 |
| 22 | 22 | FindManyCommandMenuItems | /metadata | 4 |
| 23 | 23 | TrackAnalytics | /metadata | 5 |
| 24 | 24 | GetAgentChatChannelSummaries | /metadata | 5 |
| 25 | 25 | FindManyAgentChatThreads | /graphql | record operation |
| 26 | 26 | GetAgentChatOpenThreadsSummary | /metadata | 5 |
| 27 | 27 | FindOnePageLayoutType | /metadata | 4 |
| 28 | 28 | GetRecordPermissions | /metadata | 2 |
| 29 | 29 | AddQueryToEventStream | /metadata | 5 |
| 30 | 30 | GetAgentChatOpenThreadsSummary | /metadata | 5 |
| 31 | 31 | AddQueryToEventStream | /metadata | 5 |
| 32 | 32 | TrackAnalytics | /metadata | 5 |
| 33 | 33 | MyConnectedAccounts | /metadata | 2 |
| 34 | 34 | MyCalendarChannels | /metadata | 2 |
| 35 | 35 | MyMessageChannels | /metadata | 2 |
| 36 | 36 | FindOnePageLayout | /metadata | 4 |
| 37 | 37 | FindOneFrontComponent | /metadata | 5 |
| 38 | 38 | AddQueryToEventStream | /metadata | 5 |
| 39 | 39 | GetAgentChatChannelSummaries | /metadata | 5 |
| 40 | 40 | GetApplicationSdkClientChecksums | /metadata | 5 |
| 41 | 41 | GenerateFrontComponentApplicationTokenPair | /metadata | 5 |
| 42 | 42 | (anonymous) | /metadata | 2 |
| 43 | 43 | MyConnectedAccounts | /metadata | 2 |
| 44 | 44 | MyMessageChannels | /metadata | 2 |
| 45 | 45 | MyCalendarChannels | /metadata | 2 |
| 46 | 46 | AggregatePeople | /graphql | record operation |
| 47 | 47 | AddQueryToEventStream | /metadata | 5 |

Requests 1-6 are the sign-in (the page's `GetPublicWorkspaceDataByDomain`, `CheckUserExists`, a page view for `/welcome`, the two
sign-in mutations); 7-24 are the app's start-up queries; 25-45 are the first page after sign-in (my reading: the Warehouse
page - it asks for a page layout, the front component, and mints the application token pair - then the People navigation,
whose own requests are 46 onwards); the page view `TrackAnalytics` of request 32 has the pathname of a `/page/<id>` page and
the one of request 49 (after the list) is `/objects/people`.

**(3) The browser's cold load of `/objects/people`**, from `first-corpus-observed.md` section 1c (browser order, copied from that
note, not computed from the corpus; the subscription is in it and not in the corpus), with the same classes:

| # in section 1c (browser order; not from the corpus) | operation | class (my reading) |
|--:|---|---|
| 2 | GET /manifest.json | 3 |
| 3 | OnEventSubscription (the live-update stream; subscription, not recorded) | 5 |
| 4 | GetCurrentUser | mixed |
| 5 | FindMinimalMetadata | mixed |
| 6 | GetPublicWorkspaceDataByDomain | 3 |
| 7 | FindManyApplications | 1p |
| 8 | MyConnectedAccounts | 2 |
| 9 | FindManyAgentChatThreads [record operation] | record |
| 10 | GetAgentChatChannels | 4 |
| 11 | GetAgentChatChannelSummaries | 5 |
| 12 | GetAgentChatOpenThreadsSummary | 5 |
| 13 | TrackAnalytics | 5 |
| 14 | AddQueryToEventStream | 5 |
| 15 | MyMessageChannels | 2 |
| 16 | MyCalendarChannels | 2 |
| 17 | AggregatePeople [record operation] | record |
| 18 | FindManyPeople [record operation: the first People list] | record |

In that order 14 non-record requests come before the first People list (the HTML shell, a non-JSON request, is a 15th), with the 2
record requests `FindManyAgentChatThreads` and `AggregatePeople` between them. The heavy metadata (`ObjectMetadataItems`, `FindAllViews`,
the page layouts, the command menu) is not in a reload and is in a first sign-in (the first view above); why the frontend can skip it is
not established here (see 7.5).

## 5. (e) The mutations

8 mutation operations, 271 requests (all on `/metadata`; no `/graphql` mutation was recorded - no record was created, edited
or deleted).

| mutation | requests | sessions (01 02 03 04 05) | answered |
|---|--:|---|---|
| AddQueryToEventStream | 104 | 31 7 52 6 8 | {"addQueryToEventStream":true} |
| RemoveQueryFromEventStream | 86 | 29 3 48 2 4 | {"removeQueryFromEventStream":true} |
| TrackAnalytics | 55 | 23 5 17 4 6 | {"trackAnalytics":"{...}"} |
| UpdateViewField | 8 | 0 8 0 0 0 | {"updateViewField":"{...}"} |
| GenerateFrontComponentApplicationTokenPair | 5 | 1 1 1 1 1 | {"generateFrontComponentApplicationTokenPair":"{...}"} |
| getAuthTokensFromLoginToken | 5 | 1 1 1 1 1 | {"getAuthTokensFromLoginToken":"{...}"} |
| GetLoginTokenFromCredentials | 5 | 1 1 1 1 1 | {"getLoginTokenFromCredentials":"{...}"} |
| UpdateView | 3 | 0 0 0 0 3 | {"updateView":"{...}"} |
| **all 8 mutations** | **271** | | |

**Which user action caused each** (the session scripts are `eck/corpus/tools/sessions/`, the step lists are in
`eck/corpus/v2.59.3/README.md`; the mapping is my reading, checked against the computed sequences below):

- `GetLoginTokenFromCredentials`, `getAuthTokensFromLoginToken` (5 each): step 1 of every session, the sign-in (e-mail, Enter, password,
  Enter). The first checks the password and mints a login token; the second exchanges it for the session. Each differs only in
  `expiresAt` (section 2).
- `UpdateViewField` (8, all in session 02): steps 6-8 for People and 13-15 for Companies. Each table shows four writes: hide a visible
  column, show a hidden one, hide it again, show the first again (the view is left as found). The computed sequence is exactly that:
  `isVisible` false, true, false, true for People, and again for Companies; the position, size and aggregate of a column are the same in its
  two writes, so **the one value that changes is `isVisible`** (the payload also carries `position`, `size` and `aggregateOperation`).

| session | seq | field of the view | isVisible | position | size | aggregateOperation |
|---|--:|---|---|--:|--:|---|
| 02-table-views | 84 | person.linkedinLink | false | 7 | 150 | null |
| 02-table-views | 86 | person.intro | true | 8 | 100 | null |
| 02-table-views | 87 | person.intro | false | 8 | 100 | null |
| 02-table-views | 88 | person.linkedinLink | true | 7 | 150 | null |
| 02-table-views | 124 | company.address | false | 6 | 170 | COUNT_NOT_EMPTY |
| 02-table-views | 126 | company.employees | true | 7 | 100 | null |
| 02-table-views | 127 | company.employees | false | 7 | 100 | null |
| 02-table-views | 129 | company.address | true | 6 | 170 | COUNT_NOT_EMPTY |

- `UpdateView` (3, all in session 05): steps 4-6, Options > Group > Group by > Owner, Point of Contact, Stage (back). Each changes one
  field, `mainGroupByFieldMetadataId`, of the view "By Stage" of `opportunity`; the answer is the whole view (6,367 bytes).

| session | seq | view | object | changes | grouping field set |
|---|--:|---|---|---|---|
| 05-kanban-and-groups | 57 | By Stage | opportunity | mainGroupByFieldMetadataId | owner |
| 05-kanban-and-groups | 63 | By Stage | opportunity | mainGroupByFieldMetadataId | pointOfContact |
| 05-kanban-and-groups | 68 | By Stage | opportunity | mainGroupByFieldMetadataId | stage |

- `TrackAnalytics` (55): my reading: one page view per route change; `type` is always `PAGEVIEW`:

| type and name | requests |
|---|--:|
| PAGEVIEW: Profile - Settings | 1 |
| PAGEVIEW: Sign in or Create an account | 5 |
| PAGEVIEW: Twenty | 49 |

  Pathnames and how often (ids replaced): `/` 5, `/chat` 1, `/object/company/<uuid>` 3, `/object/person/<uuid>` 3, `/objects/companies` 7, `/objects/dashboards` 1, `/objects/devices` 1, `/objects/eckProbeReqs` 1, `/objects/eckProbes` 1, `/objects/employmentHistories` 1, `/objects/messageCampaigns` 1, `/objects/messageLists` 1, `/objects/notes` 1, `/objects/opportunities` 2, `/objects/people` 8, `/objects/petCareAgreements` 1, `/objects/pets` 1, `/objects/surveyResults` 1, `/objects/tasks` 1, `/objects/workflowRuns` 1, `/page/<uuid>` 6, `/settings/profile` 1, `/welcome` 5, `/workflows` 1. The 5 `/welcome` ones are the sign-in page, one per session; the
  answer is always `{"success":true}`. What it changes on the server is not visible in the corpus (class 5, an analytics sink).
- `AddQueryToEventStream` (104) and `RemoveQueryFromEventStream` (86): the frontend registers the live query of a component with the
  event stream when the component appears (a table, a record page, a timeline, the agent chat, the Warehouse component) and removes it
  when it goes away (my reading). 18 more were added than removed: the two `agent-chat-thread-*` queries added once per session (5 + 5, never
  removed in a session) and 4 + 4 table queries added and not removed. The answer is always `true`; the `eventStreamId` differs per session.

| queryId family | AddQueryToEventStream | RemoveQueryFromEventStream |
|---|--:|--:|
| agent-chat-thread-participant-* | 5 | 0 |
| agent-chat-thread-record-* | 5 | 0 |
| calendar-* | 6 | 6 |
| chat-threads-for-record-company-* | 3 | 3 |
| chat-threads-for-record-person-* | 3 | 3 |
| core-workflows-run-events-* | 1 | 1 |
| emails-* | 6 | 6 |
| front-component-updated-* | 8 | 8 |
| record-board-* | 3 | 3 |
| record-list-* | 1 | 1 |
| record-show-* | 6 | 6 |
| record-table-empty-* | 26 | 22 |
| record-table-virtualized-* | 25 | 21 |
| timeline-activities-company-* | 3 | 3 |
| timeline-activities-person-* | 3 | 3 |
| **all** | **104** | **86** |

- `GenerateFrontComponentApplicationTokenPair` (5, one per session): when the Warehouse front component's page loads (request 41 in session 02);
  it mints an access and a refresh token for the application (differs only in `expiresAt`).

Of the 271 mutation requests **11 write workspace state** (the views); 260 are sign-in (10), token minting (5), analytics (55) and the
event-stream registry (190).

## 6. (f) Where upstream implements each operation

Paths only, under `packages/twenty-server/src/` (v2.60 checkout; the reference is v2.59.3, so line numbers are of v2.60). Found by
scanning every `@Query`, `@Mutation` and `@Subscription` of the non-Enterprise `*.resolver.ts` and `*.controller.ts` files of
`packages/twenty-server/src` for the root field name (or the `name:` option of the decorator).

| operation | root field | where upstream implements it |
|---|---|---|
| AddQueryToEventStream | addQueryToEventStream | `engine/subscriptions/event-stream.resolver.ts:217` |
| RemoveQueryFromEventStream | removeQueryFromEventStream | `engine/subscriptions/event-stream.resolver.ts:264` |
| TrackAnalytics | trackAnalytics | `engine/core-modules/event-logs/emit/event-log-emitter.resolver.ts:86` |
| MyConnectedAccounts | myConnectedAccounts | `engine/metadata-modules/connected-account/resolvers/connected-account.resolver.ts:49` |
| MyCalendarChannels | myCalendarChannels | `engine/metadata-modules/calendar-channel/resolvers/calendar-channel.resolver.ts:46` |
| MyMessageChannels | myMessageChannels | `engine/metadata-modules/message-channel/resolvers/message-channel.resolver.ts:159` |
| GetAgentChatChannelSummaries | agentChatChannelSummaries | `engine/metadata-modules/ai/ai-chat/resolvers/agent-chat-channel.resolver.ts:132` |
| FindManyTimelineActivityTypes | timelineActivityTypes | `engine/metadata-modules/timeline-activity-type/timeline-activity-type.resolver.ts:91` |
| GetAgentChatOpenThreadsSummary | agentChatOpenThreadsSummary | `engine/metadata-modules/ai/ai-chat/resolvers/agent-chat-thread-participant.resolver.ts:52` |
| FindOneFrontComponent | frontComponent | `engine/metadata-modules/front-component/front-component.resolver.ts:183` |
| GetApplicationSdkClientChecksums | applicationSdkClientChecksums | `engine/core-modules/application/application.resolver.ts:71` |
| UpdateViewField | updateViewField | `engine/metadata-modules/view-field/resolvers/view-field.resolver.ts:55` |
| Search | search | `engine/core-modules/search/search.resolver.ts:54` |
| GetTimelineCalendarEventsFromObjectRecord | getTimelineCalendarEventsFromObjectRecord | `engine/core-modules/calendar/timeline-calendar-event.resolver.ts:115` |
| GetTimelineThreadChannelsFromObjectRecord | getTimelineThreadChannelsFromObjectRecord | `engine/core-modules/messaging/timeline-messaging.resolver.ts:174` |
| GetTimelineThreadsFromObjectRecord | getTimelineThreadsFromObjectRecord | `engine/core-modules/messaging/timeline-messaging.resolver.ts:146` |
| (anonymous) | currentUser | `engine/core-modules/user/user.resolver.ts:146` |
| FindOnePageLayout | getPageLayout | `engine/metadata-modules/page-layout/resolvers/page-layout.resolver.ts:102` |
| FindOnePageLayoutType | getPageLayout | `engine/metadata-modules/page-layout/resolvers/page-layout.resolver.ts:102` |
| GET /manifest.json | - | `packages/twenty-front/public/manifest.json`, `packages/twenty-server/src/engine/core-modules/frontend/frontend.module.ts` |
| CheckUserExists | checkUserExists | `engine/core-modules/auth/auth.resolver.ts:204` |
| FindAllRecordFormPageLayouts | getPageLayouts | `engine/metadata-modules/page-layout/resolvers/page-layout.resolver.ts:79` |
| FindAllRecordPageLayouts | getPageLayouts | `engine/metadata-modules/page-layout/resolvers/page-layout.resolver.ts:79` |
| FindAllViews | getViews | `engine/metadata-modules/view/resolvers/view.resolver.ts:140` |
| FindFieldsWidgetViews | getViews | `engine/metadata-modules/view/resolvers/view.resolver.ts:140` |
| FindManyApplications | findManyApplications | `engine/core-modules/application/application-install/application-install.resolver.ts:95` |
| FindManyCommandMenuItems | commandMenuItems | `engine/metadata-modules/command-menu-item/command-menu-item.resolver.ts:143` |
| FindManyFrontComponents | frontComponents | `engine/metadata-modules/front-component/front-component.resolver.ts:161` |
| FindManyLogicFunctions | findManyLogicFunctions | `engine/metadata-modules/logic-function/logic-function.resolver.ts:159` |
| FindManyNavigationMenuItems | navigationMenuItems | `engine/metadata-modules/navigation-menu-item/navigation-menu-item.resolver.ts:78` |
| FindMinimalMetadata | minimalMetadata | `engine/metadata-modules/minimal-metadata/minimal-metadata.resolver.ts:36` |
| FindTableWidgetViews | getViews | `engine/metadata-modules/view/resolvers/view.resolver.ts:140` |
| GenerateFrontComponentApplicationTokenPair | generateFrontComponentApplicationTokenPair | `engine/metadata-modules/front-component/front-component.resolver.ts:225` |
| GetAgentChatChannels | agentChatChannels | `engine/metadata-modules/ai/ai-chat/resolvers/agent-chat-channel.resolver.ts:140` |
| getAuthTokensFromLoginToken | getAuthTokensFromLoginToken | `engine/core-modules/auth/auth.resolver.ts:854` |
| GetCurrentUser | currentUser | `engine/core-modules/user/user.resolver.ts:146` |
| GetLoginTokenFromCredentials | getLoginTokenFromCredentials | `engine/core-modules/auth/auth.resolver.ts:245` |
| GetPublicWorkspaceDataByDomain | getPublicWorkspaceDataByDomain | `engine/core-modules/workspace/workspace.resolver.ts:528` |
| GetRecordPermissions | recordPermissions | `engine/permissions/record-permissions/record-permissions.resolver.ts:48` |
| ObjectMetadataItems | objects | `engine/metadata-modules/object-metadata/object-metadata.resolver.ts:98` |
| UpdateView | updateView | `engine/metadata-modules/view/resolvers/view.resolver.ts:205` |
| GET /rest/devices | - | `packages/twenty-server/src/engine/api/rest/core/controllers/rest-api-core.controller.ts` |
| GetCoreWorkflow | coreWorkflowById | `engine/core-modules/workflow/resolvers/core-workflow.resolver.ts:262` |
| GetCoreWorkflows | coreWorkflows | `engine/core-modules/workflow/resolvers/core-workflow.resolver.ts:242` |
| CurrentUserSessions | currentUserSessions | `engine/core-modules/user-session/user-session.resolver.ts:45` |
| GetAiChatUsage | aiChatUsage | `engine/metadata-modules/ai/ai-chat/resolvers/ai-chat-usage.resolver.ts:42` |
| GetAiChatUsage | aiChatUserCreditsUsage | `engine/metadata-modules/ai/ai-chat/resolvers/ai-chat-usage.resolver.ts:50` |
| GetIframeWidgetMediaPermissions | getPageLayoutWidget | `engine/metadata-modules/page-layout-widget/resolvers/page-layout-widget.resolver.ts:125` |

- **Operations implemented in an Enterprise file: none found.** Every root field was found in a resolver that is neither listed in
  `eck/docs/enterprise-files.txt` nor carries an Enterprise licence header. Of the 200 `*.resolver.ts` and `*.controller.ts` files
  under `packages/twenty-server/src`, 15 are in the Enterprise list (billing, sso, enterprise, event-logs, usage and usage limits, cloudflare
  dns, the admin panel's AI provider, `related-record-path`, `validation-rule`; the JSON lists them) and were **not opened**; 185 were
  opened, and none of those carried an Enterprise header in its first 2 KB. Because the 15 were not opened, "none" means "every
  operation was found elsewhere", not that those 15 were read to see that they hold nothing of these.
  (`trackAnalytics` is in `engine/core-modules/event-logs/emit/`, a different file from the listed `event-logs/event-logs.resolver.ts`.)
- `GET /manifest.json` is a static file of the frontend build (`packages/twenty-front/public/manifest.json`), served by the
  static-file middleware of the frontend module; `GET /rest/devices` goes through the generic REST record controller (`@Get('*path')`).
  Neither is a GraphQL resolver.
- Operations whose implementation shares a resolver file: `FindAllViews`, `FindTableWidgetViews`, `FindFieldsWidgetViews` (`getViews`),
  `UpdateView`: one `view.resolver.ts`; `FindOnePageLayout`, `FindOnePageLayoutType` (`getPageLayout`), `FindAllRecordPageLayouts`,
  `FindAllRecordFormPageLayouts` (`getPageLayouts`): one `page-layout.resolver.ts`; the sign-in and `CheckUserExists`: one
  `auth.resolver.ts`; both event-stream mutations: one `event-stream.resolver.ts`; `GetCurrentUser` and the anonymous query: the
  same `currentUser` resolver.

## 7. (g) Facts that surprised me, or that contradict earlier documents

1. **The first record request of every session, and the source of several non-record answers, is a viewer-scoped object.**
   `FindManyAgentChatThreads` is request 25 of every session; the classifier calls it a record operation, the executor refuses it by
   name (`agentChatThread` depends on who asks: 17 rows for the session of the demo user, 6 for the API key). The non-record counts of
   `GetAgentChatChannelSummaries` agree with those rows (3 / 2 / 1 in all five sessions); the 15 of `GetAgentChatOpenThreadsSummary` is not
   explained by them (3.2). The first record request of the app and two of its non-record answers therefore depend on the same
   caller-scoped rows.
2. **16 of the 47 operations, 341 of the 576 requests (59%), are class 5.** 245 are the event-stream registry and analytics, which carry
   no data; the data-carrying ones are computed from records: `Search`, the three timeline operations, the agent-chat counts, `GET
   /rest/devices` - and part of `GetCurrentUser`. `ARCHITECTURE.md` section 5 says that in development mode `/metadata` is forwarded
   "except root fields computed from records, which are refused", and 5a that such fields are refused; the gateway has no classification for `/metadata`
   at all (`app.rs` routes only `/graphql` through the classifier), and the corpus has `/metadata` answers computed from records
   (the agent-chat counts, `currentUser.workspaceMembers`) that are forwarded, so they come from Node's own tables today.
3. **The definitions that were imported cannot answer `ObjectMetadataItems`.** `ARCHITECTURE.md` section 7 says object, field and view
   definitions are exported from the reference and imported, and that the metadata API is implemented from them. Against `definitions.json`
   the answer has 15,640 leaves equal, 12,605 whose key the entry lacks (an object's `labelSingular`, `labelPlural`, `icon`, `color`,
   `description`, `createdAt`, `updatedAt`, `shortcut`, `openRecordIn`, `duplicateCriteria`, five flags (`isAuditLogged`, `isSearchable`,
   `isUICreatable`, `isUIEditable`, `isLabelSyncedWithName`), the label-identifier and image-identifier field ids, its
   `searchFieldMetadataList` and its `indexMetadataList`; a field's `label`, `description`, `icon`, `applicationId`, `createdAt`,
   `updatedAt` and four flags), 80 whose value differs (item 6) and 4 with no entry (the `pageInfo`). The set of objects and fields is
   complete (48/48, 846/846); the labels, icons and indexes are not there.
4. **Views are in no imported file.** `definitions.json` has objects, fields and applications; the 79 views of `FindMinimalMetadata`
   (48 `TABLE`, 27 `FIELDS_WIDGET`, 2 `KANBAN`, 1 `LIST`, 1 `TABLE_WIDGET`), the 51 of `FindAllViews` with their 378 view fields, and the
   views' filters, sorts and groups have no entry in it, although section 7 lists views among
   the definitions that are "ours, in our store". They are also the only metadata the corpus writes (class 4, 11 requests).
5. **`FindMinimalMetadata` carries 43 collection hashes, and one changed when view fields were written.** That is the frontend's
   probable cache key for the metadata it keeps between loads (my reading: this is why the heavy metadata is missing from a reload in
   `first-corpus-observed.md` 1c; not tested): after the 8 `UpdateViewField` writes of session 02 the hash of `viewField` differs
   (`9569d0aa` -> `58e49d5a`), no other collection's did. A node that answers it has to produce a hash per collection that moves when the collection is written.
6. **A morph relation's names disagree with the definitions in all 80 cases.** In `ObjectMetadataItems` each `morphRelations[*].sourceFieldMetadata`
   has the id of a concrete per-target field and carries the *morph's* name (`fMorphRelation`); the entry with that id in `definitions.json`
   is named with the target (`fMorphRelationCompany`). 80 of 80 entries differ; in all 80 the source field's id is not the morph field's own id.
7. **Field-level permissions are already in the answer.** `GetCurrentUser` carries, for the admin caller, `uneditableFields` on 47 of the 48
   object rows (182 field ids) and `unreadableFields` on 1; `ARCHITECTURE.md` section 6 says field-level permissions "come after" (a role that needs
   them is refused until then). The frontend asks for the lists at every start whether or not they are used here.
8. **The mutations that matter are few.** 11 of 271 mutation requests write state a user would call data (views). `first-corpus-observed.md` 1b
   calls the `/metadata` mutations "the frontend's own bookkeeping"; that holds for 260 of them, not for `UpdateView` and `UpdateViewField`.
9. **305 of the 807 replayed requests are non-record and non-mutation**, and the gateway forwards every one of them: a replay of those against
   the gateway compares Node with Node through the proxy and says nothing about a native answer. (`first-corpus-observed.md` 1d gives the 807
   without that split.)
10. **`ignore.toml`'s rule for `loginToken` cannot be seen in the corpus text**: the recorder redacts the token, so the recorded answers compare equal
    where a live replay differs. The three token-minting mutations differ in `expiresAt`, which `ignore.toml` does not list; they are skipped by
    the replay as mutations, so no rule is needed today.
11. **`ARCHITECTURE.md` 5a names two files that are not in the tree**: `eck/compat/node-owned-objects.toml` and
    `eck/compat/record-derived-fields.toml`; `eck/compat/` holds `capabilities.toml` only (the work plan lists WP-044, "development mode: the two boundary
    lists", as drafting). Today the importer marks no object Node-owned (`crm-core/src/metadata/api_json.rs` sets `node_owned: false`), so the
    classifier treats `workspaceMember` as a served record object: the 41 `FindOneWorkspaceMember` requests are counted as records here.
12. **`GetCurrentUser` is asked once per start and is 343 KB**, 90% of it a list of every workspace member (about 0.34 KB per member in this
    answer); the recorder drops an answer over 1 MiB, so at about 3,000 members this answer would no longer be recorded (arithmetic on the recorded
    answer, not a measurement).
13. **Not every request carries the session header.** `ARCHITECTURE.md` section 6 says the frontend marks its requests with
    `x-twenty-session-cookie`; 14 of 1,078 do not, all non-record: `GET /manifest.json` (5), the Warehouse front component's anonymous
    `currentUser` (6, which was nevertheless answered with the demo user's id, e-mail and workspace) and `GET /rest/devices` (3). The
    recorder never writes `Authorization` and `Cookie`, so what identified the caller of those last two is not established; what would establish
    it is a recording that keeps an `authorization` marker (not its value) for each request.

## 8. Limits of this inventory

- One caller, one workspace, one stack, five sessions on one day: "about the caller" and "configuration" cannot be told apart by
  comparison; they are readings.
- The recorder skips the event-stream subscription, JavaScript, file bytes, HTML and anything over 1 MiB (section 1); the largest non-record answer
  recorded is 903,305 bytes.
- Answers are compared as recorded, with tokens redacted; two answers that differ only in a token compare equal.
- The class of each operation (section 3) is my reading; the evidence beside it is computed. The upstream scan (section 6) reads decorators, not
  behaviour; it does not say what an operation does.
- The mirror of `classify.rs` is a reimplementation in JavaScript; its 502 / 576 split agrees with the corpus's own numbers (271 skipped mutations,
  807 replayed) but was not run against the Rust classifier.
