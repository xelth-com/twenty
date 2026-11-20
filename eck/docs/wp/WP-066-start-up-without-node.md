# WP-066  The rest of start-up: the current user, the frontend's files, the sinks - and the first boot without Node

Phase: 3    Depends on: WP-062, WP-065b    Executor: Sonnet worker; the supervisor reads the diff (the parts that decide what a caller may see, line by line)

## Objective

The stock frontend, served by our gateway, signs in and reaches its first
screen **with no reference server configured**. Of the 24 requests every
session starts with, 12 are native (workspace state) and 4 are native (the
sign-in exchange). This package does the rest of them, serves the
frontend's own files, and then runs the experiment that says what still
stops the first screen.

## What exists

- `eck/docs/upstream/10-non-record-surface-observed.md` section 4: the
  start-up sequence, request by request.
- `eck/docs/upstream/11-schema-and-callers.md`: the schema; section 6.1
  shows `GetCurrentUser` for four callers of four roles and where they
  differ; the recordings are in `eck/corpus/v2.59.3-callers/` and the
  corpus.
- The workspace state in the store (WP-062): `currentWorkspace` and its
  parts, the roles with their permission settings (`getRoles`), feature
  flags; `eck/docs/notes/workspace-state.md`.
- Identity (WP-065): users, memberships with the role, sessions; the
  gateway's gate; the development-mode bridge;
  `eck/docs/notes/identity.md`.
- The workspace-member records (imported like any record).
- The frontend as the reference serves it, copied out of the reference's
  own container: `C:\Users\Dmytro\twenty-crm-wt\front-2.59.3` (2,343 files;
  not in the repository).

## Part A - `GetCurrentUser`, natively

One answer composed from four sources, each part from where it lives:

| Part of the answer | From |
|---|---|
| the user's own scalars, `workspaceMember`, `userVars`, `availableWorkspaces` | the identity tables and the member's record |
| `workspaceMembers`, `deletedWorkspaceMembers` | the workspace-member records |
| `currentWorkspace` | the stored workspace state |
| `currentUserWorkspace`: permission flags, `objectsPermissions` (per object: read, update, soft-delete, destroy, restricted fields), settings permissions | **computed** from the caller's role as the stored state holds it |

1. **The computation is found, not assumed.** The reference shows the
   result for four roles (the four recorded callers) and the role
   definitions for all nine (`getRoles`). Derive the rule that turns a
   role's definition into `currentUserWorkspace`; it must reproduce all four
   recorded answers exactly. Where the four do not determine a rule (a
   setting none of them exercises), that case is refused by name for a role
   that has it - never guessed. Record the rule in the notes, each clause
   with the caller and path that shows it.
2. **Proof by twin**: sign in through our gateway as each of the four
   seeded members (the bridge signs the same person in at the reference),
   ask `GetCurrentUser` with the frontend's own query text and with the
   full-selection parts, of both: equal, per caller. Differences that are
   ours by design are a short named list: the user-workspace id (the
   reference's internal id is not readable by a key; ours is the
   membership's - say where the frontend uses it), session-dependent
   instants.
3. A caller whose role's computed permissions cannot be made exact gets
   `GetCurrentUser` refused by name, and so cannot enter - that is the
   honest state until WP-067.
4. This answer **tells the frontend** what the caller may do; it enforces
   nothing. Enforcement on records is WP-067. The notes say so in their
   first paragraph, with the list of what is therefore still open to every
   signed-in caller.

## Part B - the other caller operations of start-up

For each of `MyConnectedAccounts`, `MyMessageChannels`,
`MyCalendarChannels`, `GetAgentChatChannels`,
`GetAgentChatChannelSummaries`, `GetAgentChatOpenThreadsSummary`,
`GetRecordPermissions`, `GetAiChatUsage`, `CurrentUserSessions` (done),
`FindManyTimelineActivityTypes`, `GetApplicationSdkClientChecksums`,
`FindOneFrontComponent`: establish where its answer would come from and
whether our store holds that - by reading the recordings of the four
callers and the import's list of objects. Then one of:

- **served**, equal to the reference by twin for the four callers;
- **served as the empty answer of a feature this engine does not have** -
  only where the store verifiably holds nothing of that kind and nothing
  can create it (for example a connected mail account), the object is not
  among the imported ones, and the notes list it as "not built", with what
  the reference answers for the same caller beside it. This is the one
  place where an answer may differ from the reference's on purpose; each
  such operation needs the supervisor's line in the report before it is
  switched on (default: refused by name);
- **refused by name**.

## Part C - sinks and registries

`TrackAnalytics`: answered as the reference answers, nothing kept.
`AddQueryToEventStream` / `RemoveQueryFromEventStream`: find how the
frontend opens the event stream (the request, the protocol) and what it does
when the stream never delivers; answer the two registrations as the
reference does and keep the registry in memory per session; the stream
itself is accepted and stays silent. Live updates are a later package.

## Part D - the frontend's files

`ECK_CRM_FRONT_DIR`: the gateway serves the directory as the reference
serves its frontend - the files, their content types and cache headers, and
the application's page for every path that is not a file or an API path
(compare the reference's answers for `/`, a deep link, an asset, a missing
asset, `/manifest.json`). The page carries settings the reference injects
when it starts (`window._env_`): find what is injected, and inject ours from
configuration (the server's base URL is the gateway's public origin).
Path handling is strict: no path leaves the directory (`..`, encoded
separators, absolute paths, drive letters, alternate data streams, device
names), each with a test.

## Part E - the first boot without Node

A gateway with native records, writes, state and identity on, the frontend
directory set, **no upstream configured and `ECK_CRM_UNSERVED=refuse`**, on
a copy of the store with the demo user's password set. A headless browser
(the corpus tools drive one) opens it, signs in as the demo user, and waits
for the People table.

- Record every request and its answer with the recorder. The result is a
  table: request, answered natively / refused by name (with the reason) /
  failed.
- Screenshots of what the browser shows at each step, and the console's
  errors.
- **This part succeeds whatever it shows**: the deliverable is the exact
  list of what still stops the first screen, ordered by what the browser
  did after each refusal (continued, showed an error, stopped). Do not make
  a refused operation answer in order to get further; the supervisor cuts
  the next packages from this list.

## Acceptance

- Unit and executed tests for the composition and the permission
  computation (one test per clause of the rule, from the recorded answers
  as fixtures); the path-handling tests of part D; `fmt`;
  `clippy -D warnings`; `check-fork-diff.sh`; a pattern search for secrets
  over everything committed.
- The twin of part A for the four callers: `different 0` outside the named
  list.
- With native identity on and the bridge: the record replay, the state
  replay and the twin-write run still `different 0`.
- Part E's table, screenshots and list, in
  `eck/docs/notes/first-boot-without-node.md`.

## Out of scope

Enforcing permissions on records (WP-067). Serving the viewer-scoped
objects (WP-067). Live updates' content. View editing (WP-064). Search,
timelines. Building the frontend from source.
