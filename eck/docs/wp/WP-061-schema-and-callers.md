# WP-061  What phases 3 and 4 are specified from: the schema, and two more callers

Phase: 3-4    Depends on: WP-060    Executor: Sonnet worker (no Rust, no cargo)

## Objective

Two bodies of fact that the packages after this one are written from:

- **the schema** of the reference's two GraphQL endpoints, and for every root
  query field what it answers when asked for everything - to a key and to a
  session;
- **the same recorded sessions for two more callers**, so that "about the
  caller" and "the workspace's configuration" are separated by comparison
  and not by reading (the open question of WP-060).

## Read first

`eck/docs/upstream/10-non-record-surface-observed.md` (the inventory this
continues); `eck/corpus/FORMAT.md`, `eck/corpus/v2.59.3/README.md`;
`eck/corpus/tools/` - `record.mjs`, `cdp.mjs`, `ui.mjs`, `sessions/`,
`lib.mjs`, `non-record-inventory.mjs`, `viewer-scope.mjs` (how a session of
the demo user is signed in from a script).

## Part A - the schema snapshot

1. Send the standard introspection query to `/metadata` and to `/graphql`,
   once with the API key and once with a session of the demo user. Commit
   the answers under `eck/contract/v2.59.3/schema/` (`metadata.json`,
   `graphql.json`, and an SDL rendering of each for reading). If the key's
   and the session's schemas differ, keep both and list the differences. If
   introspection is refused, record the exact answer and say so in the
   report - do not reconstruct the schema from the frontend's source.
2. From the `/metadata` schema, for **every root query field** (those the
   corpus uses and those it does not): its arguments, its return type, and a
   generated **full-selection query** - every scalar leaf, objects and lists
   followed, a type not entered twice on one path. Commit the generator
   (`eck/corpus/tools/full-selection.mjs`) and its output
   (`schema/full-selection/<field>.graphql`).
3. Run each full-selection query **that needs no argument** once with the key
   and once with the session. Record every answer under
   `eck/contract/v2.59.3/non-record-state/<field>.<key|session>.json`.
   Fields that need an argument are listed with the argument, not run -
   except where the argument is an id that an earlier answer supplies (a page
   layout's id, a view's id): then run it for the first three ids.
   Queries only: **no mutation is sent in this package.**
4. The table that the import (WP-062) is designed from, in
   `eck/docs/upstream/11-schema-and-callers.md`: per root query field -
   answered to the key? to the session? (the error code and message if not);
   the number of items and of leaves; equal between key and session, or the
   paths that differ; whether the corpus uses it.
5. For the root **mutation** fields: the list only, with arguments and
   return types, grouped by the resolver family the inventory names. Not run.

## Part B - two more callers

1. The workspace has other seeded members. Find two whose **role differs**
   from the demo user's and from each other's (the `GetCurrentUser` answer of
   the demo session lists members; roles come from the schema's role
   queries, with the demo session) and who can sign in with the seed's
   password convention. If fewer than two can sign in, record with those who
   can and say who could not and what the server answered. **Create no user,
   send no invitation, change no role, change no password.**
2. For each of them record sessions `01-navigation` and `03-record-pages`
   exactly as the corpus was recorded, through a gateway in record mode:
   the existing binary `C:\Users\Dmytro\twenty-crm-wt\demo\eck-crm-052.exe`
   (do not build), listening on `127.0.0.1:3440`, upstream
   `http://127.0.0.1:3411`, plain proxy (no native store), with
   `ECK_CRM_RECORD_DIR` and `ECK_CRM_RECORD_PRINCIPAL` set. Commit the
   recordings under `eck/corpus/v2.59.3-callers/<label>/`, the label being
   the role's name, not the person's e-mail. A session script that changes
   data (the corpus's scripts edit a view) is run as it is; say in the report
   what each run changed on the reference.
3. Compare, by script (`eck/corpus/tools/caller-compare.mjs`, output
   committed): for every non-record operation, between the three callers -
   the answers equal; or the paths that differ, with both values where they
   are short. And for the **record** operations of those two sessions: which
   requests are answered differently to different callers (an object list
   shorter, a field missing, an error) - that is the evidence for the
   permissions package.
4. In `11-schema-and-callers.md`: the split of the non-record operations into
   "same for every caller" and "depends on the caller", with the paths; what
   a role changes in record answers; and section 3 of document `10` gets one
   added column, "by comparison", beside the reading.

## Limits

- The reference is asked through `http://127.0.0.1:3411` only; no other
  access to that server. At most 60 requests a minute with the API key;
  another worker is using the same key at the same time.
- Read-only apart from what the two recorded session scripts do by
  themselves. Seeded records are not changed by anything you write.
- No credential in any committed file: no token, no key, no password. The
  recorder does not keep the authorization header; check your own outputs
  with a pattern search before each commit and say that you did.

## Acceptance

- The four committed bodies: `schema/`, `non-record-state/`,
  `v2.59.3-callers/`, the two scripts' outputs; `11-schema-and-callers.md`
  with its tables' sums stated and adding up; `check-fork-diff.sh`.
- Every statement in the document is a count or a comparison a committed
  script produced, or an answer recorded in the tree with its path.

## Out of scope

Rust. The import, the serving, sign-in of our own. Any design: what to build
from these facts is cut by the supervisor.
