# The caller's start-up: `GetCurrentUser`, the other caller operations, the sinks, the frontend's files (WP-066)

This note is about v2.59.3. What v2.74.0 changes: `v2.74.0-permissions.md`.

**What this package's answer to the frontend is, and what it is not.** The permission computation below tells the frontend what
the signed-in caller may do (which buttons to show, which objects to list, which fields to grey out). **It enforces nothing.**
Enforcement of an object's or a field's rule on records and on writes is WP-067, and until then **every signed-in caller can read and write
every record of every served object, whatever `currentUserWorkspace` says** - the Guest, whose answer says "read only", can still send a
mutation, and the demo user, whose answer says the "rocket" object is unreadable, can still read it by asking for it. The same holds for
the viewer-scoped objects (`agentChatThread`, `agentChatThreadParticipant`: refused by name, WP-052), for the records' field-level
withholding (`calendarEvent.title` and others, refused by name), and for the settings flags: a role without `WORKSPACE_MEMBERS` still
reaches the member list's data through the record path. Authentication is real (identity, WP-065); authorisation is not. Nothing here may
be put on anything but a loopback address before WP-067.

Status of this file: sections 1-6 were written in stage 1 (before the gateway side was built; sections 3-6 are the designs, each now built as section 7 says and run: sections 7 and 8, and `first-boot-without-node.md`); the live-update stream is exercised by `corpus/tools/stream-check.mjs` (own stream `true`, another session's and an unknown one `false`, no caller refused by the gate, the ninth stream of a session a named refusal, the stream ended 12 s after its session was signed out).

## 1. Part A - the permission computation (`crates/crm-perm`, pure)

Evidence: the four recorded `GetCurrentUser` answers (`01-navigation` of the demo user "Object-restricted", Admin, Guest, Member; the demo
user's is `corpus/v2.59.3/`, the others `corpus/v2.59.3-callers/{admin,guest,member}/`), the nine roles of `getRoles`
(`contract/v2.59.3/non-record-state/getRoles.session.json`), the flag catalogue (`getPermissionFlags`), and the object list
(`ObjectMetadataItems` of the baseline, 48 objects: 40 of the standard application, 8 later ones). Test: `crates/crm-perm/tests/recorded.rs`
(21 tests: the four answers reproduced exactly - flags, the five booleans and two field lists of every object, in the recorded order - and
one test per clause and per refusal). The table that holds what the stored state cannot say is `compat/permission-intrinsics.json`, derived
by `corpus/tools/derive-permissions.mjs` (offline; `--write` reproduces the committed file byte for byte).

| # | Clause | Shown by |
|---|---|---|
| 1 | `permissionFlags` are the catalogue's flags in the catalogue's order: all 14 `settings` flags if the role has `canUpdateAllSettings`, all 12 `tool` flags if it has `canAccessAllTools` | Admin and the demo user: 26 (14+12), Member: 12 (tools only), Guest: 0. A role that lists flags of its own (`permissionFlags` of the role) is **refused** - the only such role, Impersonate-only, was not a recorded caller |
| 2 | A non-system object follows the role: read, update, soft-delete and destroy are `canRead/Update/SoftDelete/DestroyAllObjectRecords`; **create equals update** | all four callers on the six non-system objects of the standard application. `IS_CREATE_RECORDS_PERMISSION_ENABLED` is off in all four answers; **with it on, the rule is refused** |
| 2b | An object permission of the role replaces the role's values for that object, in the two shapes recorded: "read, nothing else" and "nothing" | the demo user: two object permissions (one read-only, one all-false); any other shape is refused |
| 3 | A system object is the table's, not the role's: `open` (everything), `denied` (nothing), `read-only`, or `gated` by a flag | 17 open, 9 denied, 4 read-only, 4 gated; the same for Admin and Guest in the first three classes. Gates: workflow objects by `WORKFLOWS` (all five answers), the workspace member by `WORKSPACE_MEMBERS` (the four writes; read stays), the agent chat thread by `AI` - **where the answers cannot tell whether `AI` or `canAccessAllAgentChatChannels` is the cause (Guest has neither, Member both), a role in which the two disagree is refused** |
| 4 | `unreadableFields`: the fields of the role's field permissions with `canReadFieldValue` false. `uneditableFields`: the text-search vectors (by type), the table's list for a system object, the fields with `canUpdateFieldValue` false - in the object's field order | the demo user: two field permissions ("cannot update", "cannot read nor update"); other shapes are refused |
| 5 | The objects are the table's 40 in the table's order, then the others by creation time | all four answers have the same order; the 8 later objects are in creation order |

**What the stored state cannot say, and why a table.** I looked for an attribute of an object that explains the class of a system object
(`isUIEditable`, `isUICreatable`, `isAuditLogged`, `isSearchable`, `openRecordIn`, `isSystem`...). None does: of the 9 `denied` objects
all have `isUIEditable` false, but so has one `open` object and one `read-only` object, and the gates are by what a flag allows. The
upstream server decides this in code, so it cannot be read out of the metadata. The table is therefore **data keyed by the
`universalIdentifier`** of the object (never its name; the names in the file are for the reader), and **a system object that is not in it
is refused** ("the workspace has a system object the recorded answers do not show"). No role, object, field or e-mail is named in the code.

**Refused by name** (each has a test): a permission-related feature flag that is on (six are observed false: `IS_CREATE_RECORDS_PERMISSION_ENABLED`,
`IS_ACCESS_GROUPS_ENABLED`, `IS_PRIVATE_RECORDS_ENABLED`, `IS_PERMISSION_TABLES_ENABLED`, `IS_RECORD_LEVEL_SHARING_ENABLED`,
`IS_ROW_LEVEL_PERMISSION_RELATION_HOP_ENABLED`; checked in all four answers); a role with its own flags; a role with row-level permissions;
a role that cannot read all records; a role whose update, soft-delete and destroy settings differ; an object or field permission in a
shape no recorded role has, or on a system object, or naming an object or field the workspace does not have; an inactive or remote object;
a system object the table does not know. A caller whose role is refused cannot enter (`GetCurrentUser` is refused by name, WP-066 part A, 3).

**Which of the nine roles are computable** (test `each_of_the_nine_roles_is_computed_or_refused_by_name...`): six - the four recorded ones and, because every setting they have is one of the recorded shapes, `Standard role` and `Workspace Custom Application`; three are refused by name: `Impersonate-only` (it lists permission flags of its own), `Warehouse role` and `Warehouse default function role` (neither can read all records). A member of a refused role cannot enter: `GetCurrentUser` is refused for them.

## 2. `crm-state` side (stage 1)

`currentWorkspace` is a root of the state (WP-062 did not import it: it is a query to a session, and its full selection is 2,081 fields,
over the server's limit of 2,000). It is asked **in parts** (`currentWorkspace.part-*.graphql`, 13 of the 18 parts the full selection has;
the six view lists are the stored views and are read from there), `compat/workspace-state.json` says which (`parts`), and it is `composed`:
the reader may answer it, but the gateway's state serving does not - its `workspaceUrls` (the request's address) and `workspaceMembersCount`
(the live records) depend on the request. A part carries no `id`, and an embedded value without one cannot be merged with the part that has
it, so the importer sends each part with `id` selected (`crm_state::prune::with_root_identity`; tested) and the normaliser merges the parts
into one `Workspace` entity. Round trip: **104 answers (91 + 13 parts), 56 root fields, 4,686 entities (the workspace is the new one), 92
roots; every full-selection query equals its recorded answer exactly, key order included.** One finding: the applications inside
`currentWorkspace` (`workspaceCustomApplication`, `installedApplications`) disagree with `findManyApplications` in seven fields of three
applications (`applicationRegistrationId`, `defaultRoleId`, `applicationRegistration`: a value on one side, null on the other - the
same kind of resolver difference the roles already show); the reader serves each field only at the paths it was seen at, and the round
trip's list of conflicts names all seven.

## 3. Part A, stage 2 - composition (design)

`GetCurrentUser` is composed from: the user's scalars from the identity tables (`id`, `firstName`/`lastName` from the member's name,
`email`, `hasPassword` = a password is set, `canAccessFullAdminPanel` and `canImpersonate` - **true for all four callers, including Guest**:
a value of the seed, not of the role; there is no source in the store, so they are served only as recorded - see the open question in the
report), `workspaceMember` (the member's record, all 16 fields of the fragment), `workspaceMembers` (1,005 partial members, from records),
`deletedWorkspaceMembers` (the soft-deleted members: 0), `currentWorkspace` (the stored state, composed), `currentUserWorkspace` (section 1),
`availableWorkspaces`, `userVars`. Three things the four recordings show that have **no source in the store**:

- `userVars.ACCOUNTS_TO_RECONNECT_INSUFFICIENT_PERMISSIONS`: the ids of the caller's connected accounts that failed (one per caller). It
  is derived from `connectedAccount` rows the store does not hold (section 4): it is refused, or `{}` only if the operation switch of
  section 4 for connected accounts is on.
- `availableWorkspaces`: the reference lists two workspaces for every caller (Apple and YCombinator, each with a login token) - a
  multi-workspace seed; the identity import has one. **By-design difference, named**: ours lists the one workspace the caller is a member of.
- `supportUserHash` is null in all four; `onboardingStatus` is `COMPLETED`; `previousOnboardingStatus` null; `twoFactorAuthenticationMethodSummary`
  `[]`; `isImpersonating` false. These are stored nowhere; they are served as the constants of a sign-in that is complete and have a test per
  caller against the recording.

**The user-workspace id.** `currentUserWorkspace.id` equals `workspaceMember.userWorkspaceId` in all four recordings; the record's own
`userWorkspaceId` is **null when read with the import key** (checked on the reference for two members), and has no pattern with the user's id
(demo user `...b034` -> `...b035`; Guest `...15264b8` -> `...15264b1`; Member `...a8357` -> `...a8353`; Admin unrelated). It cannot be derived
or imported, so ours is **the membership's id** (the workspace member's id), the same value in `currentUserWorkspace.id`,
`workspaceMember.userWorkspaceId` and `myConnectedAccounts[].userWorkspaceId`. Where the frontend uses it: the navigation menu (an item with a
`userWorkspaceId` is the user's own favourite, one without belongs to the workspace), views added to favourites, the personal-account test
`account.userWorkspaceId === member.userWorkspaceId` in the settings pages of connected accounts and channels, and the usage pages. All
that needs is that the three places agree and that stored items that carry an id carry ours: **today none of the 23 stored navigation items
carries a `userWorkspaceId`** (key and session answers alike), so nothing is orphaned; a favourite created later is created with ours.

## 4. Part B - the other caller operations (design; evidence is the recordings of the four callers)

Recorded per caller (`01-navigation` and `03-record-pages` of each; where several requests of one caller were made their answers are identical):

| operation | what the reference answers | where it would come from | decision |
|---|---|---|---|
| `MyConnectedAccounts` | 5 rows for the demo user and Admin, 4 for Guest and Member (providers `google`, `email_group`, `app`), all different per caller, each with the caller's `userWorkspaceId` | the objects `connectedAccount` etc. are **not** among the imported 39 and not in the object list at all; no root of the state | **not built**: refused by name; the empty answer `[]` behind a per-operation switch that is **off**. The reference does NOT answer empty (3-5 rows), so the empty answer is a deliberate difference, listed |
| `MyMessageChannels` | 5 (demo user), 3 (Admin, Member), the Guest asked it once | same | same |
| `MyCalendarChannels` | 3 (demo user), 1 (Admin, Member) | same | same |
| `GetAgentChatChannels` | 1 channel ("General", `isAccessible` true), the same for every caller that asked (3) | `agentChatChannels`: **key refused** (`FORBIDDEN`), answered to a session; not a stored root | not built: refused; the empty list behind a switch, off. The reference shows the one channel - listed |
| `GetAgentChatChannelSummaries` | counts that depend on the caller (`assignedToMeCount`: 0 for the demo user and Admin, 1 for Member) | agent chat threads: a viewer-scoped object, refused by name since WP-052 | refused by name; no empty answer (it would be a different number) |
| `GetAgentChatOpenThreadsSummary` | counts per caller (15 / 0 / 1 open threads) | same | refused by name |
| `GetRecordPermissions` | per target record `canRead/Update/Delete/SoftDelete`; the same object (`agentChatThread`) asked of different callers gives different values per record (the record's owner) | record-level, viewer-scoped | refused by name (WP-067) |
| `GetAiChatUsage` | both null for whoever holds the tool flag `AI`; for a Guest each is null with "Entity performing the request does not have permission" (`requiredPermissionFlags: [AI]` of `ai-chat-usage.resolver.ts`; seen in the walk of WP-089) | the flags of the caller's role | **served**: null, and the refusal of `compat/state-rights.json` for each without the flag. `startup-twin.mjs` asks it for every caller (a key is refused with "requires a token bound to a user workspace": session only) |
| `CurrentUserSessions` | done (WP-065b) | - | done |
| `FindManyTimelineActivityTypes` | the same list for every caller | `timelineActivityTypes` is a stored root (`serve` true) | already native; confirmed by the first-boot table in stage 2 |
| `GetApplicationSdkClientChecksums` | the same two checksums for every caller | `applicationSdkClientChecksums` is a stored root | already native; confirmed in stage 2 |
| `FindOneFrontComponent` | `frontComponent(id)`: the key is refused, a session is answered (same for every caller) | `frontComponents` (the list) is a stored root; the single form is not | to settle in stage 2 by twin: serve the item of the stored list if every field the frontend asks equals; otherwise refuse |

Rule 3 of the brief applies: no empty answer is switched on by this package.

## 5. Part C - the sinks (design; observed on the reference with `corpus/tools/sse-observe.mjs`, one demo session, signed out afterwards)

- `TrackAnalytics`: the reference answers every distinct request alike; nothing is kept here.
- `AddQueryToEventStream` answers `true` for a stream that exists and **`false` for an id no open stream has** (observed: a fresh UUID gave
  `{"addQueryToEventStream": false}`); `RemoveQueryFromEventStream` answered `true`. So the registry must know the open streams: it is per
  session, in memory, and an unknown stream id answers `false`.
- **The stream.** The frontend opens it first, as a `POST /metadata` with `Accept: text/event-stream` and the body `subscription OnEventSubscription($eventStreamId: String!)`
  (a client-generated UUID); the page marks the stream **ready only on the first `next` message** (`sseEventStreamReadyState`) and registers
  and removes queries around that. The reference answers `200 text/event-stream`, `Cache-Control: no-cache`, chunked, and sends: `:\n\n`
  at once (a comment), **`event: next` with `{"data":{"onEventSubscription":{"eventStreamId":"<id>","objectRecordEventsWithQueryIds":[],"metadataEvents":[],"queueJobEvents":[]}}}`
  right after** (60-110 ms), then a comment every ~12 s. Our stream is the same with no event ever in it. **The specification says the
  stream "stays silent"; the reference's is silent except for that first empty `next`, and the frontend waits for it - the first boot
  will say whether it still works without it (a run, not a reading).**

## 6. Part D - the frontend's files (design; observed with `curl` on the reference)

The reference serves the frontend with Express's static handler and a fallback. Observed (reference, v2.59.3):

- **A file that exists** (`/manifest.json`, `/assets/index-Hh4R1AsF.js`, `/images/icons/ios/192.png`, `/emojibase/en/data.json`, `/mockServiceWorker.js`):
  `200`, `Cache-Control: public, max-age=0`, a weak `ETag`, `Last-Modified`, `Accept-Ranges: bytes`, the content type from the extension
  (`text/javascript; charset=utf-8`, `application/json; charset=utf-8`, `image/png`); `If-None-Match` gives `304`, `Range: bytes=0-99` gives `206`
  and 100 bytes, `HEAD` gives the headers; `?x=1` is ignored.
- **The application page** for every GET or HEAD path that is not a file - `/`, a deep link (`/objects/people`), a missing asset
  (`/assets/nonexistent.js`), `/robots.txt`, `/favicon.ico` (neither is in the directory), a directory (`/assets/`, `/assets`, `/images/`),
  a different case (`/MANIFEST.JSON`), a trailing slash (`/manifest.json/`) - answers `200 text/html; charset=utf-8`, `Cache-Control: no-store` (+ `CDN-Cache-Control`,
  `Cloudflare-CDN-Cache-Control: no-store`), `X-Content-Type-Options: nosniff`, `X-Frame-Options: SAMEORIGIN`, `Permissions-Policy: microphone=(self), camera=(self)`,
  `Content-Security-Policy: frame-ancestors 'self'; object-src 'none'; base-uri 'self'; manifest-src 'self'` and **the same 97,785 bytes**.
  Only when the client accepts HTML (`Accept` absent, `text/html`, `text/*`, `*/*` with any q above 0; `application/json`, `text/plain`,
  `application/*`, or `text/html;q=0` do not): otherwise `404` with `{"message":"Cannot GET /x","error":"Not Found","statusCode":404}`
  (`application/json`). `POST` / `PUT` to a page path: `404` JSON (`Cannot POST /`). API paths (`/graphql`, `/metadata`, `/rest`, `/healthz`,
  `/client-config`) are the server's, not the fallback's.
- **What the reference injects** into `index.html` (95,663 bytes in the directory, 97,785 served - three changes): (1) the block
  `<!-- BEGIN: Twenty Config --> <script id="twenty-env-config">window._env_ = {...}</script>` is replaced by `<script id="twenty-env-config">window._env_ = {};</script>`
  - **empty on this reference**; the frontend's server address is `window._env_?.REACT_APP_SERVER_BASE_URL || window.location.origin`
  (module `config-*.js`), so with an empty `_env_` it is the page's own origin; (2) **`<script id="twenty-client-config" type="application/json">`** + the body of `GET /client-config`
  (2,096 bytes: `appVersion`, `authProviders` (password only), `serverUrl` (`http://localhost:3410` - the reference's own configured URL), `frontDomain`, `defaultSubdomain`,
  `isMultiWorkspaceEnabled` false, `isCookieSessionEnabled` true, the billing, support, sentry, api limits...) before `</head>`; (3) `<script id="twenty-iframe-media-permissions" type="application/json">[]</script>`.
  The frontend fetches `GET {server}/client-config?v=v1` when the script is absent. **So the specification's "inject the server's base URL into
  `window._env_`" is not what the reference does; ours injects the gateway's public origin as `serverUrl` of the client configuration (the
  one value that names an address) and keeps `_env_` as the reference has it; the other fields of the client configuration are the recorded ones, from configuration.**
  `GET /client-config` is served natively with the same body (the page and the frontend both use it).
- **Strictness (ours; the reference is lenient and is not the model)**: the reference resolves `/assets/..%2findex.html` and `/assets/../index.html`
  to the *unrendered* `index.html` (95,663 bytes) - the encoded one stays inside its directory only by luck. Ours refuses every path that is not a plain
  descendant of the directory.

**The escape attempts that become tests** (each one must answer the application page or a 404 and never a byte outside the directory;
a probe file is placed beside the directory): `..`, `/..`, `/assets/../../secret`, `%2e%2e`, `%2e%2e%2f`, `..%2f`, `..%5c`, `%5c..`, a double
encoding (`%252e%252e%252f`), an encoded NUL (`%00`) anywhere, a raw NUL, `//secret`, an absolute path (`/etc/passwd`, `/C:/Windows/win.ini`),
a drive letter (`C:`, `C:\`, `c:/x`), a UNC-looking path (`//host/share`, `\\host\share`), a backslash separator, an alternate data stream
(`index.html::$DATA`, `index.html:stream`), device names (`CON`, `NUL`, `COM1`, `LPT1`, `CON.txt`, `con/x`, with trailing dots and spaces, `PRN `), 8.3 short names (`INDEX~1.HTM`),
trailing dot or space (`index.html.`, `index.html `), a symbolic link or a junction inside the directory pointing out (not followed: the
resolved path is checked against the resolved directory), a path longer than 4 KiB, a segment that is a directory (the page, not a listing),
a case variant, the same with `?` and `#` tails, `HEAD` and `Range` on each, and every method other than GET and HEAD (404 JSON).
The tests run on the real filesystem and on the machine's own rules (Windows names are tested on Windows and by name on every platform).

## 7. Stage 2: what was decided and built (settings, caps, the client configuration)

**Decisions of the supervisor, as built** (2026-11-21).

1. *One rule for every part of an answer that has no source in the store: it says what is true of our server; a recorded value that claims a
   capability we do not have is never copied.* Differences from the reference that follow from it, each **by design**:
   `canAccessFullAdminPanel` and `canImpersonate` are `false` for everybody (the reference says `true` for all four callers, Guest included);
   `currentWorkspace.allowImpersonation` is `false` (the reference: `true`), `isPublicInviteLinkEnabled` is `false` and `inviteHash` null (this
   server makes no invitation links); `isWorkspaceCreator` is `false` (nothing in the store says who made the workspace; the reference says `true` for the demo user);
   `supportUserHash` null, `onboardingStatus` `COMPLETED`, `previousOnboardingStatus` null, `twoFactorAuthenticationMethodSummary` `[]`,
   `isImpersonating` false: constants - there is no onboarding, no support chat, no second factor and no impersonation, and all four recordings
   show exactly these values; `availableWorkspaces` is the one workspace of the caller, with `loginToken` null (**no login token is ever made by a read**) and
   no sign-up workspaces (the reference lists two workspaces with a login token each); `userVars` is `{}` (the store holds no user variables and no
   connected accounts, so nothing needs reconnecting; the reference lists the caller's accounts that failed). `GetCurrentUser` is not refused because of any of these.
2. *Part B stays as designed*: refused by name; the empty answers were off until WP-089. Since then `myConnectedAccounts`, `myMessageChannels`,
   `myCalendarChannels` (until WP-092) and `myApplicationPreferences` (until WP-094) answer `[]`: `ECK_CRM_EMPTY_ANSWERS` names another list, which may hold
   `agentChatChannels`, or `none`; any other name is a start-up error; `GetAiChatUsage` served
   (`null`, `null`); `FindOneFrontComponent` by twin: **refused** - the stored list of front components holds `applicationVariables` as null where the single
   form (session only) answers `{"WMS_ENGINE_URL": ...}`, the one field of five that differs, and the frontend asks for it.
3. *The event stream follows the reference*: the comment, the one empty `next`, a comment every 12 s; an unknown stream id answers `false` (also for
   `removeQueryFromEventStream`: checked on the reference, a fresh UUID gives `false`). Added: only a signed-in caller (the same gate as every request; an API key is
   refused: the reference refuses it too); **caps: 8 open streams per session and 256 in all (`ECK_CRM_STREAMS_PER_SESSION`, `ECK_CRM_STREAMS_TOTAL`), 512
   registered queries per stream (the reference's own sessions register at most 70)**; over a cap is a named refusal (`eck_unsupported`, the message says which);
   a stream id or query id is a plain identifier of at most 128 characters; a stream belongs to the session that opened it - another session's
   registration answers `false` and never learns that the stream exists; an id already open is refused; a stream ends when its session ends
   (checked at every keep-alive tick: signed out, or past its expiry) and when the client goes away (the registry's place is freed with the response body).
4. *The client configuration is ours* (below). `GET /client-config` needs no caller and reveals nothing but these rows.
5. *Files: strict; the directory is a setting* (`ECK_CRM_FRONT_DIR`; with none the gateway serves no files).
6. *The user-workspace id is the membership's id.*
7. *The refusal for a workspace with an inactive object stays* - a **known limit**: a workspace that has one cannot enter (the recorded answers do not show
   whether such an object is listed, and the reference's metadata was not changed to find out).

**Settings of this stage** (all off by default; a gateway with none of them is the gateway it was): `ECK_CRM_STARTUP=on` (needs native identity and native
state; with no `ECK_CRM_UPSTREAM` set **nothing is forwarded**: whatever would be goes to a named refusal - HTTP 200 for `/graphql` and `/metadata`, 404 for another
path - instead of to the default address, where some other service may listen), `ECK_CRM_FRONT_DIR=<dir>` (needs native identity: the public origin), `ECK_CRM_DEV_SIGN_IN_PREFILLED=on`
(development only), `ECK_CRM_EMPTY_ANSWERS`, the two stream caps. Code: `startup.rs` (the operations, `GetCurrentUser`), `stream.rs`, `files.rs`, `clientconfig.rs`.
A `GetCurrentUser` that selects a field this server cannot say (`User.userWorkspaces`, `User.workspaces`, the six view lists of `currentWorkspace`) is refused by
name (`project_held`: an absent key is "not composed", never `null`).

**The client configuration, one row per field** (`crates/crm-gateway/src/clientconfig.rs`; 38 fields in the reference's order, held to
`contract/v2.59.3/client-config.json` by a test; the reference's own value is beside ours). A field that names a capability this server lacks takes the disabled or
absent value even where the reference says otherwise. Open for the supervisor: `api.mutationMaximumAffectedRecords` (a limit, kept at the reference's 100: whether
the executor enforces it), `enterpriseInstanceType` (null: what the frontend does with null is a run, see part E).

| field | ours | the reference | why it is true of this server |
|---|---|---|---|
| `appVersion` | `"v2.59.3"` | `"v2.59.3"` | the contract version this gateway serves (the schema snapshot and data files are of it) |
| `billing` | `{"isBillingEnabled": false, "trialPeriods": []}` | `{"isBillingEnabled":false,"trialPeriods":[{"d...` | no billing and no trial exist in this server; the reference lists two trial periods, which would offer one |
| `aiModels` | `[]` | `[]` | no AI model is wired |
| `aiEvaluationModels` | `[]` | `[{"modelId":"typesafe-ai/jev-latest","label":...` | no AI model is wired (the reference lists one evaluation model) |
| `aiModelTiers` | `[]` | `[]` | no AI model is wired |
| `authProviders` | `{"google": false, "magicLink": false, "password": true, "...` | `{"google":false,"magicLink":false,"password":...` | password sign-in is the only one this server has (WP-065); the same as the reference's |
| `signInPrefilled` | `false (on only by the development setting)` | `false` | false unless the development-only setting ECK_CRM_DEV_SIGN_IN_PREFILLED=on switches it on |
| `isMultiWorkspaceEnabled` | `false` | `false` | one workspace per store |
| `isEmailVerificationRequired` | `false` | `false` | no e-mail is ever sent, so none can be verified |
| `defaultSubdomain` | `"app"` | `"app"` | only read when several workspaces are enabled, which they are not; the reference's value, not a capability |
| `frontDomain` | `the host of the public origin` | `"localhost"` | the host of the configured public origin |
| `serverUrl` | `the public origin` | `"http://localhost:3410"` | the configured public origin (the request's Host header is never used) |
| `publicFunctionDomain` | `null` | `null` | no public functions exist |
| `support` | `{"supportDriver": "NONE"}` | `{"supportDriver":"NONE"}` | no support chat |
| `sentry` | `{"release": "v2.59.3", "tracesSampleRate": 0}` | `{"release":"v2.59.3","tracesSampleRate":0.1}` | no error-reporting DSN and no tracing (the reference samples a tenth of traces) |
| `captcha` | `{}` | `{}` | no captcha provider |
| `api` | `{"mutationMaximumAffectedRecords": 100}` | `{"mutationMaximumAffectedRecords":100}` | a limit, not a capability: the frontend batches by it; the reference's value, and no smaller than what this server accepts (open for the supervisor: whether the executor enforces 100) |
| `onboarding` | `null` | `null` | no onboarding flow |
| `isAttachmentPreviewEnabled` | `false` | `true` | attachment files are not served (the reference says true) |
| `analyticsEnabled` | `false` | `false` | analytics are answered and dropped (TrackAnalytics); nothing is collected |
| `canManageFeatureFlags` | `false` | `false` | feature flags are the stored workspace state; this server has no admin panel to change them |
| `publicFeatureFlags` | `[]` | `[{"key":"IS_REST_METADATA_API_NEW_FORMAT_DIRE...` | the one lab flag of the reference is for the REST metadata API, which this server does not serve |
| `isCookieSessionEnabled` | `true` | `true` | sessions are cookies (WP-065) |
| `isMicrosoftMessagingEnabled` | `false` | `false` | no messaging sync |
| `isMicrosoftCalendarEnabled` | `false` | `false` | no calendar sync |
| `isGoogleMessagingEnabled` | `false` | `false` | no messaging sync |
| `isGoogleCalendarEnabled` | `false` | `false` | no calendar sync |
| `isConfigVariablesInDbEnabled` | `false` | `true` | no admin panel and no configuration kept in the database (the reference says true) |
| `isImapSmtpCaldavEnabled` | `false` | `true` | no connected accounts (the reference says true) |
| `isEmailingDomainInDemoMode` | `false` | `true` | no emailing domains exist (the reference says true) |
| `allowRequestsToTwentyIcons` | `false` | `true` | the page makes no request to an outside icon service (the reference says true) |
| `isBookCallOnboardingStepEnabled` | `false` | `false` | no onboarding |
| `isCompanyEnrichmentEnabled` | `false` | `false` | no enrichment |
| `isCloudflareIntegrationEnabled` | `false` | `false` | no Cloudflare integration |
| `isClickHouseConfigured` | `false` | `false` | no ClickHouse |
| `isWorkspaceSchemaDDLLocked` | `false` | `false` | this server has no workspace schema of that kind to lock |
| `isOnboardingAiChatEnabled` | `false` | `false` | no AI chat |
| `enterpriseInstanceType` | `null` | `"production"` | no enterprise licence of any kind; the reference says `production`, a value this server cannot stand behind (open for the supervisor: what the frontend does with null) |

**Stored workspace values that name a capability this server lacks and are NOT overridden** (the decision's rule is for parts with no source in the store; these
have one, the stored state): the feature flags that are on in the reference (`IS_AI_CHAT_INBOX_ENABLED`, `IS_MCP_SERVERS_ENABLED`, `IS_AGENT_CHAT_DIRECT_MESSAGE_IDENTITY_ENABLED`,
`IS_MESSAGE_ATTACHMENT_ENABLED`, `IS_AI_DATA_POLICY_ENABLED`, `IS_CALENDAR_EVENT_SHARED_ACROSS_CHANNELS_ENABLED`, `IS_INTERNAL_IMPORT_COLUMN_ENABLED`,
`IS_GETTING_STARTED_ENABLED`, `IS_RECORD_GROUP_TABS_ENABLED`), `billingEntitlements` (`CUSTOM_ROLES` true), `workspaceDiscoverability`, the AI settings of the workspace
(`aiChat*`, `aiModelIdByTier`...), `isInternalImportEnabled`. **OPEN QUESTION for the supervisor**: whether the workspace state's flags are overridden too. The permission
computation reads the *stored* flags (it refuses when a permission-related one is on).

## 8. The twin of part A and B, four callers (run 2026-11-21; `corpus/tools/startup-twin.mjs`)

The same person signed in at the reference and at our gateway (native identity, `ECK_CRM_STARTUP=on`), the same operations asked of both with the frontend's own text from
the corpus; every session signed out. Reference slow answers or timeouts were retried, never recorded.

| caller (role) | `GetCurrentUser`, the frontend's query | other operations |
|---|---|---|
| demo user (Object-restricted) | **equal outside the named list** (1,017 differing paths, all by design, see below; 0 other) | `GetAiChatUsage`, `GetApplicationSdkClientChecksums`, `TrackAnalytics`: equal; `availableWorkspaces`, `deletedWorkspaceMembers` parts: equal outside the list; the rest refused by name |
| Admin | the same | the same |
| Guest | the same | the same (it asked no `GetAiChatUsage`) |
| Member | the same | the same |

Total of the run: 14 equal, 8 equal outside the by-design list, 51 refused by name, **0 different**, 0 stopped; 0 failed sign-ins. The permission computation is inside "equal":
`objectRecordsPermissions` of all 48 objects and the flags are equal to the reference's for the four roles (the answers it was derived from) - through the gateway, from the stored roles.

**By design (the named list; each 1,017-path count is the 1,005 members' `userWorkspaceId` plus the caller's own few):** the user-workspace id (`workspaceMember.userWorkspaceId`,
`workspaceMembers[].userWorkspaceId`, `currentUserWorkspace.id`: the membership's id); `canAccessFullAdminPanel`, `canImpersonate`, `currentWorkspace.allowImpersonation` (false);
`isPublicInviteLinkEnabled`, `inviteHash` (false, null); `isWorkspaceCreator` (false); `userVars` (`{}`); `availableWorkspaces` (the one workspace, no login token);
`workspaceUrls.subdomainUrl` (the configured public origin); the order of `workspaceMembers` (the reference lists them in the order the rows were inserted - the four seeded
members first, the 1,000 generated ones by number, one more member last - which this store does not hold; ours is by creation time, then id; the lists are equal as sets).

**Refused by name** (51): the full-selection parts of `currentUser` that ask for fields this server cannot say - `User.isEmailVerified`, `User.userWorkspaces`, `User.workspaces`,
`UserWorkspace.userId`, `Workspace.views` (the six view lists), `WorkspaceMember.roles`, `WorkspaceMember.colorScheme` on the partial members (7 parts x 4 callers); the part-B operations as
designed (`MyConnectedAccounts`, `MyMessageChannels`, `MyCalendarChannels`, `GetAgentChatChannels`, `GetAgentChatChannelSummaries`, `GetAgentChatOpenThreadsSummary`) and
`FindOneFrontComponent` (4). The twin therefore compares the frontend's own query in full and, of the full-selection parts, only `availableWorkspaces` and `deletedWorkspaceMembers`.

**Found on the way** (fixed): the schema validator is for queries (it roots a document at `Query`), so a mutation is checked argument by argument in `startup.rs`; the JSON scalar was
refused as a variable (`TrackAnalytics.properties`), it takes any JSON value now (`crm-state`, tested); a part of `currentWorkspace` must be pruned like the importer prunes it
(`Workspace.databaseSchema` is not imported).

## 9. The three oracles with native identity on, and the checks (run 2026-11-21, `wp066-gw.exe` on 127.0.0.1:3480)

Gateway with native identity, native writes, native state and (for the twin of this package and the first boot) the caller's start-up; the store a copy of `native-store-062`
with the identity import, the state import (parts of `currentWorkspace` included) and, for the record replay, `crm-import --objects workflowRun` (233 created, 376 unchanged: the
reference had moved since the import - WORKPLAN rule 9). The reference was asked at most 28 requests a minute by every tool; slow answers during another session's deploy were waited out.

| oracle | result |
|---|---|
| the workspace-state replay (`native-state-replay.mjs --b-key-file <our key>`) | **93 state reads: equal 93, refused 0, forwarded 0, different 0** |
| the record replay (`native-replay.mjs --identity`, the corpus's 484 record reads, signed in through the gateway) | first run before the re-import: equal 390, unsupported 92, **different 2** - `FindManyWorkflowRuns` and `AggregateWorkflowRuns`, whose `totalCount` the reference had moved; after `--objects workflowRun`: **equal 392, unsupported 92, different 0** |
| the twin-write run (`twin-write.mjs --sets many,seeded --objects person,company,task,note`, a key of ours issued under the name `eck-r1-test`, the member steps signed in at the gateway) | **sent 593, equal 564, refused 29 (by name), different 0; read-backs 261 records, equal 261, different 0; clean-up 16 destroy calls, records left on either side 0** |
| the twin of part A and B (section 8) | **0 different** outside the named list, 4 callers |

Checks: `cargo test -p crm-gateway -p crm-import -p crm-state -p crm-perm --no-fail-fast`: **207 passed, 0 failed** in the full run (and the nine-roles test, added after, passed alone) (of them new: `crm-perm` 23 recorded tests + 1 unit,
`crm-gateway` unit 54 and `tests/frontend.rs` 5 - the escape attempts on the real file system -, `crm-state` the JSON scalar and `with_root_identity`); `cargo fmt --check`, `cargo clippy --all-targets -D warnings`
clean on the four crates; `check-fork-diff.sh` OK; the credential scan over everything committed in this package: no hit.

## The supervisor's review of WP-066 (2026-11-21)

Read by the supervisor: the permission computation (`crm-perm`), the file serving (`files.rs`), the stream registry
(`stream.rs`), the client configuration (`clientconfig.rs`), and how the start-up operations sit behind the gate
(`proxy.rs`; `handle` and `operation` of `startup.rs`). The People screenshot of the first boot was looked at. Accepted
and merged. Two repairs were made in review, each with tests: **a name that begins with a dot is never a file** (a
directory set by mistake to a project root must not hand out `.env` or `.git`; the reference's static handler ignores
dot-files as well), and the device-name rule knows the superscript digits Windows also reserves (`COM¹`).

Decisions on the open questions:

1. **The sign-in page's `TrackAnalytics` before sign-in** is to be let through the gate as a public operation that keeps
   nothing, as the reference answers it. It is done in WP-067, which changes the gate anyway; until then it is refused
   and the page works.
2. **Stored workspace values that claim a capability** (the nine feature flags that are on, the `CUSTOM_ROLES`
   entitlement, the AI settings, `workspaceDiscoverability`, `isInternalImportEnabled`) are not overridden blindly: a
   flag may choose between two implementations of something this server does serve, and switching it off would send
   the frontend down a path no recording covers. WP-067 makes the table - each such value, what the frontend does with
   it, whether this server serves that - and only a value that merely opens a door to something refused is answered
   off, as a named difference.
3. `api.mutationMaximumAffectedRecords` stays 100: the executor accepts more (an update is capped at 200 rows), so what
   the frontend batches by is within what the server takes. `enterpriseInstanceType` stays null.

Known and accepted: after sign-in the page lands on Warehouse (the first stored navigation item, the thin shell's
page) with the toast of the refused `FindOneFrontComponent`; serving it belongs to the application runtime, not here.

Follow-ups, none of them a defect of this package, all before a non-loopback deployment: `Streams::open` answers
"already open" for an id another session holds (ids are random; to be made indistinguishable once streams carry
events); a file is read whole into memory per request (right for the frontend's sizes; to be streamed); the list at the
end of `identity.md` stands.

