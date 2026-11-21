# WP-067 - permissions enforced on records

Status: specified 2026-11-21 by the supervisor, from the observation of
WP-067a (`eck/docs/upstream/13-permissions-observed.md`, 2,501 recorded
cases in `eck/contract/v2.59.3/permissions/`). The reference's permission
code is Enterprise-licensed and was never opened; every rule below names
the section of that document it comes from, and **what the observation does
not settle is refused by name, never guessed**.

## Objective

Since WP-066 the engine tells the frontend what a caller's role allows
(`crm-perm::compute`) and enforces nothing: every signed-in caller reads and
writes every record. After this package a record request is answered only
if the caller's role allows it, refused in the reference's own words where
the reference refuses, and shaped where the reference shapes - proved by the
recorded cases offline and by a twin run per caller.

## What exists

- `crm-perm` (pure): `compute(intrinsics, role, objects, catalogue, flags)`
  gives, per object, the five booleans and the unreadable and uneditable
  fields; six of nine roles are computed, three refused by name.
  `eck/compat/permission-intrinsics.json` is its data.
- The gateway knows the caller of every request (`Authenticated`: a session
  or an API key) and, for a session, composes `currentUserWorkspace` from the
  caller's role (`startup.rs`).
- `crm-exec` compiles a record request (validation) and executes it against
  the store; relations are loaded by further reads.
- Document 13, sections 1.1-1.4, 2, 4 (the fourteen rules), 5 (what is
  open), 6 (where the reference enforces less than it tells).

## Decisions

1. **Tell and enforce are two tables.** What the frontend is told stays what
   the reference tells (`GetCurrentUser` stays equal). What is enforced is
   what the reference enforces. Where they differ (doc 13, section 6:
   workflow objects, `workspaceMember`) both are reproduced; nothing is
   "corrected".
2. **One check, one place, before the store.** The order of the reference
   (rule 5): validation, then permission, then the row. A refused request
   performs no read and no write (rule 10) - a test counts the store's calls.
3. **Fail closed.** A caller whose role is not computed; an object the
   request touches that has no enforcement entry; a request shape the
   observation did not run: refused by name (`eck_unsupported`, as today),
   never answered.
4. **The viewer-scoped objects stay refused by name** (`agentChatThread`,
   `agentChatThreadParticipant`): which no-channel threads another caller
   sees is not derived (doc 13, 2.3), and an incomplete row rule is a guess.
5. **GraphQL only.** `/rest` is not served natively; the REST rules of the
   document (2, parts of 8) are evidence for the day it is. Until then
   `/rest` stays refused or forwarded as today, and that is tested.
6. **What this server does not serve is told off** - three stored values
   that only open a door to refused operations are answered off, each a
   named difference: the feature flag `IS_MCP_SERVERS_ENABLED`, the
   entitlement `CUSTOM_ROLES`, and the permission flag `AI` (the chat tab;
   the frontend's path without it is the Guest's recorded start-up). They
   are data (`not_served` in the intrinsics file), not names in code. Every
   other stored value stays as stored (doc 13, section 3).
7. **The permission is computed per request** from the stored state (no
   cache to go stale). If that costs more than 1 ms on the People page's
   requests, say so with the numbers; do not add a cache without the
   supervisor's word.

## Part A - the enforcement table, completed by observation

Document 13 observed one system object per class (three of the read-only
class). The enforcement of the other system objects is not extended from
their class by assumption: run `corpus/tools/permissions-observe.mjs`
(extended as needed) over **every imported system object** - reads and the
five writes, the five callers - and record them beside the others.

The result is a new section of `eck/compat/permission-intrinsics.json`,
keyed by `universalIdentifier` like the rest: per system object and per
operation kind one of `role` (the role's boolean), `flag:<KEY>`, `open`,
`denied` (the "not readable / not writable through the API" answer),
`not-allowed` ("Method not allowed."), or a fixed bad-request answer (the
`workspaceMember` soft-delete) - derived by a script from the recordings, as
`derive-permissions.mjs` derives the told table; a test holds file and
recordings together. A system object with no entry is refused.

## Part B - the rule (`crm-perm`, pure)

`enforce(computed, enforcement, access) -> Decision`, no I/O, no engine:

- `access` describes one compiled request: the operation kind; the root
  object; every object read with the fields read on it (selected, in the
  answer of a mutation, filtered, ordered, aggregated, grouped - also
  through relations); the fields written; the relations a filter crosses.
- `Decision`: `Allow`; `Refuse` with the reference's exact answer (rule 1:
  the object form, the field form with the field and object named, the
  `denied` and `not-allowed` forms; `search` has its own envelope); or
  `MatchNothing` (rule 8: a filter that reaches a forbidden object through a
  relation - only in the forms observed, a plain predicate or one under
  `and`; under `or` or `not` it is refused by name).
- The mapping of operation kinds to the role's booleans (rules 3, 4): every
  read kind, the dry-run merge and the duplicates read need read; create,
  update and upsert need update (the create flag is off, and a role with it
  on is not computed); soft-delete and restore need soft-delete; destroy
  needs destroy; the real merge needs update and destroy. The last three
  cannot be told apart by any computed role (their booleans are equal in
  all of them): say so in the notes.
- Fields (rules 6, 7, 9): an unreadable field anywhere in the read set
  refuses the whole request, naming the first such field in the order the
  reference names it (take the order from the recordings; if two unreadable
  fields in one request were never recorded, refuse by name); a written
  field that is uneditable refuses the whole write; a foreign-key column is
  an ordinary field; a write that points at a forbidden object is allowed
  when the written object allows it.
- A relation selected to a forbidden object refuses the whole request.

Tests: every clause from a recording, and **the recorded cases themselves as
a table** - for each case of parts A of the contract directory the test
builds the access (from the recorded request, through the executor's
compile step if that is pure, otherwise by hand for a covering sample -
say which) and the decision must equal the recorded outcome's class and its
error entry byte for byte.

## Part C - the executor and the gateway

- The executor produces the `access` of a request from its compiled form
  and asks `enforce` before the first store call; relation loads are in the
  access, so no later read can reach an object or field that was not
  checked. `MatchNothing` yields the empty answer the reference gives
  (`totalCount` 0, no rows), without a store read.
- The gateway gives the executor the caller's computed permissions: a
  session's role as `startup.rs` finds it; **an API key's role** - find what
  WP-065b stored for a key; if a key carries no role, `key issue` takes one
  from now on and a key without a role is refused for record requests (say
  what you found before changing the store's shape).
- A caller whose role is refused by `compute` gets that refusal for every
  record request.
- The engine's own writes (the event of a change, the timeline) are not a
  caller's and are not checked.
- `not_served` (decision 6) is applied where the three values are answered:
  the workspace's feature flags and entitlements, and the role's flags in
  `crm-perm` (with `AI` off the gated chat object is all-false for
  everybody, which matches its refusal).
- The sign-in page's `TrackAnalytics` before sign-in is let through the gate
  as a public operation that keeps nothing (WP-066 review, decision 1): only
  a document whose single root field is `trackAnalytics`, with the body
  limit and the per-address throttle of the other public operations.

## Acceptance

1. The offline table of Part B: every recorded case, 0 different.
2. **Twin per caller** with enforcement on: the cases of the observation
   tool run against our gateway and the reference for Admin, Member, Guest,
   the demo user and a key - outcome class and error entry equal, 0
   different outside a named by-design list; everything created is removed
   on both sides and the counts prove it.
3. The three oracles as WP-066 ran them, with enforcement on: state replay,
   record replay (its caller is the demo user, whose role is restricted:
   report how many of the 92 refusals become equal answers), twin writes;
   and the first boot (`first-boot.mjs`) for the demo user and for Guest.
4. A refused request makes no store call (test); a request touching an
   object without an entry is refused (test); `/rest` is not served (test).
5. Tests, fmt, clippy `-D warnings`, the fork guard, the secret search.

## Out of scope

The viewer-scoped objects; `recordPermissions`; REST; row-level, private
and shared records (their flags are off, and a workspace with one on is
refused by `compute`); roles that `compute` refuses; role and permission
editing; a non-loopback deployment (the follow-ups at the end of
`notes/identity.md` and `notes/current-user.md` still stand).
