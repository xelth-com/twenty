# WP-065  Identity of our own: users, memberships, sessions, the sign-in exchange

Phase: 3    Depends on: WP-060, WP-061    Executor: Sonnet worker; **security code - every decision is in this file, and the supervisor reads the whole diff**

Two stages, two packages. **WP-065a** (this file's stage 1) is the contract
observed and the pure crate; it touches neither the store nor the gateway.
**WP-065b** (stage 2, started only after the supervisor has reviewed 065a)
is the tables, the gateway and the twin runs.

## Objective

A caller signs in to our service and is known to it without the Node server:
the stock frontend's sign-in exchange, sessions and their renewal, sign-out,
and API keys - each answering as the reference does, with every secret
handled by the rules below.

## What is known

- ARCHITECTURE section 6; `eck/docs/upstream/01-surface-auth-permissions-cache.md`
  section 3 and `05-execution-gate-sessions-cursors.md` section 5 (how
  upstream does it; read both, they were written from the source of v2.60 -
  the reference runs v2.59.3 and decides).
- The exchange as recorded, five times in the corpus and ten in
  `eck/corpus/v2.59.3-callers/`: `GetPublicWorkspaceDataByDomain`,
  `CheckUserExists`, `GetLoginTokenFromCredentials`,
  `getAuthTokensFromLoginToken`, then `GetCurrentUser`;
  `CurrentUserSessions` shows a session's fields. The recorder keeps no
  credential: tokens, cookies and the authorization header are not in the
  recordings.
- `eck/docs/upstream/11-schema-and-callers.md`: the schema (the auth
  mutations with their arguments and return types are in section 4), the
  roles, and that every seeded member signs in with the demo password.
- Role definitions (`getRoles`) arrive in our store with the workspace state
  (WP-062). This package does not define roles and does not enforce
  permissions (WP-067); it says **who** the caller is.

## Stage 1a - the contract, observed (requests to the reference; no Rust)

Record under `eck/contract/v2.59.3/sign-in/`, each case as request and
answer with **every secret replaced by a mark that keeps its shape** (length,
alphabet, the number of dot-separated parts, and for a JWT its decoded
header and the *names* of its claims - never a claim's value, never the
signature):

1. The good path, step by step, with all response headers: which cookies are
   set, with which attributes (name, `HttpOnly`, `Secure`, `SameSite`,
   `Path`, `Max-Age` / `Expires`, `Domain`); what the frontend then sends on
   an ordinary request (cookie, the session marker header, an authorization
   header or none).
2. The lifetimes: of the login token, of the session, of each token the
   exchange returns; what `CurrentUserSessions` shows before and after a
   request (does `lastActiveAt` move, does `expiresAt`).
3. The refusals, each once or twice, never in a loop: wrong password;
   unknown e-mail; the login token used twice; the login token after its
   stated expiry (only if the expiry is short enough to wait for; otherwise
   say so); a request with the cookie but without the marker header; a
   non-GET request with a foreign `Origin`, with none; a request after
   sign-out; a malformed and an unknown session. For each: status, error
   code, message.
4. Renewal: what the frontend calls when an access token expires (find it in
   the frontend's source and in the schema), its request and answer.
5. Sign-out: what is called, what it invalidates (ask again with the old
   session).
6. An API key: how the reference's key authenticates (the header), what the
   decoded token's header and claim names are, what a wrong and a revoked
   key answer (do not revoke the working key: create a second one through
   the API with the demo session, use it, revoke it).
7. Does the frontend read inside a token? Search `packages/twenty-front/src`
   (check each file against the Enterprise list first) for decoding of the
   access or refresh token; list the claims it reads. This decides whether
   our tokens must be JWTs with those claims or may be opaque.

At most ten failed sign-ins in total, spaced out; if the reference starts
to throttle, record that answer and stop provoking it. Everything else here
is read-only apart from the sessions and the one extra API key you create
and revoke.

The result is `eck/docs/upstream/12-sign-in-observed.md`: the exchange as a
sequence table, the cookie table, the lifetimes, the refusal table, the
claims the frontend reads - every row naming its recorded case.

## Stage 1b - the pure crate `crm-auth`

No I/O, no store, no HTTP, no clock of its own (time is an argument), no
random source of its own (randomness is an argument behind a small trait, so
that tests are deterministic and production passes the operating system's
generator). Dependencies only from well-known, maintained crates, each named
with its reason in the notes: `argon2`, `bcrypt`, `sha2`, `hmac`,
`subtle`, `base64`, `rand_core`, `serde`, `serde_json`, `thiserror`, and a
JWT crate only if point 7 above requires JWTs.

### Decisions (not to be changed by the worker; a problem with one is reported)

1. **Passwords.** Stored as an Argon2id hash in PHC string form, memory 19
   MiB, 2 passes, 1 lane, a 16-byte salt from the generator per password.
   Verification also accepts a bcrypt hash (`$2a$`, `$2b$`, `$2y$`) - a store
   may one day be filled from an upstream database - and then reports
   "verified, rehash wanted" so the caller can store Argon2id. A password is
   taken as bytes of its UTF-8 form, unnormalised; length 1 to 1,024 bytes,
   longer refused before any hashing. No hash, no password and no part of
   either appears in an error, a `Debug` output or a log; the password type
   has no `Debug`, `Display`, `Clone` or `Serialize`, and is zeroed when
   dropped.
2. **Verifying an unknown user costs the same as a known one**: the sign-in
   function always runs one Argon2id verification (against a fixed dummy
   hash when there is no user or no password set), and returns one error for
   "unknown user", "no password set" and "wrong password" - unless stage 1a
   shows the reference telling them apart *in its answer*; then the answer
   follows the reference and the cost stays equal.
3. **Secrets we issue** (session ids, login tokens, refresh tokens, API-key
   secrets): 32 bytes from the generator, shown once in URL-safe base64
   without padding. **The store never holds one**: it holds the SHA-256 of
   it. Looking one up is by that hash; comparing two hashes is in constant
   time (`subtle`). Each secret carries a kind prefix in its shown form so
   that one kind can never be presented as another.
4. **Login token**: single use, bound to the user, the workspace and the
   origin it was issued for; lifetime as the reference's; consumed in the
   same transaction that creates the session (the crate expresses this as
   one "exchange" operation returning both the consumption and the new
   session, for the store to apply atomically).
5. **Session**: created at the exchange; fields as `CurrentUserSessions`
   shows them; lifetime and the movement of `lastActiveAt` / `expiresAt` as
   observed; revoked at sign-out; a revoked or expired session is the same
   refusal as an unknown one.
6. **Access tokens.** If the frontend reads no claim: opaque secrets as in
   point 3. If it does: a JWT signed with HMAC-SHA-256 under a key of ours
   of at least 32 bytes, carrying exactly the claims the frontend reads plus
   `exp`, `iat`, a token id and the token kind; verification checks the
   algorithm is the one we sign with (never taken from the token's header),
   the signature, `exp` and the kind, and then still looks the session up -
   a valid signature alone never authenticates.
7. **The request check**, as one pure function from (method, origin header,
   the request's own origin, marker header, cookie value or bearer value,
   now) plus a lookup result to "this caller" or one named refusal: the
   marker header and origin rules exactly as stage 1a recorded them.
8. **API keys**: issued by us with the same rule as point 3; a key belongs
   to a workspace and has a role; revocable; the reference's own keys are
   not ours and are refused.
9. **Throttling** is decided outside this crate (stage 2); the crate offers
   only a pure counter - attempts per account and per address in a window -
   with the limits as arguments.

### The types and operations

`UserId`, `WorkspaceId`, `MembershipId` (the user in a workspace - the
reference's user-workspace), `SessionId`; `StoredUser`, `StoredMembership`,
`StoredSession`, `StoredLoginToken`, `StoredApiKey` (what the store will
hold - hashes only); `sign_in`, `exchange_login_token`, `check_request`,
`renew`, `sign_out`, `issue_api_key`, `check_api_key`, `set_password`. Each
takes what it needs as arguments and returns what the store must write, as
values. Errors are an enum whose variants name the refusal and carry
nothing secret.

## Acceptance (065a)

- `eck/docs/upstream/12-sign-in-observed.md` and the recorded cases; a
  pattern search over everything committed finds no token, no cookie value,
  no password, no API key (run it, say what it searched and found).
- From `eck/`, with a target directory of the package's own:
  `cargo test -p crm-auth`, `cargo fmt -p crm-auth -- --check`,
  `cargo clippy -p crm-auth --all-targets -- -D warnings`;
  `cargo tree -p crm-auth` shows neither `surrealdb` nor `tokio` nor an HTTP
  crate; `bash eck/scripts/check-fork-diff.sh`.
- Tests, at least: Argon2id round trip and a known-answer vector; a bcrypt
  hash verifies and asks for a rehash; the three sign-in failures are one
  error and each runs a verification (count the calls through the test's
  hasher); a login token is consumed once - the second exchange is refused;
  a login token for another workspace or origin is refused; an expired
  session, a revoked one and an unknown one are the same refusal; a secret
  of one kind presented as another is refused; the store-side values contain
  no secret (search the serialised stored values for the shown secret); the
  request check's table - one test row per recorded refusal of stage 1a; a
  JWT with `alg: none` or another algorithm is refused (if JWTs are used);
  password and secret types cannot be formatted (a compile-fail note in the
  tests or a doc-test).
- `eck/docs/notes/identity.md`: each decision above with where it is
  implemented and tested; each dependency with its version and reason;
  anything the observation showed that contradicts this file.

## Out of scope (065a)

The store's tables, the gateway, cookies on the wire, throttling's state,
`GetCurrentUser`, permissions, single sign-on, two-factor authentication,
invitations, password reset by e-mail, impersonation, the WMS's users.

## Stage 2 (WP-065b): decisions added after the review of 065a (2026-11-20)

The supervisor read `crm-auth` line by line and merged it. What the review
and the observation (`eck/docs/upstream/12-sign-in-observed.md`) add for the
gateway and the store:

1. **No mutation ever runs on a GET.** The reference reads the session
   cookie on a top-level navigation (`Sec-Fetch-Mode: navigate`) without the
   marker header, and `crm-auth` follows it; a navigation is a GET, and the
   cross-site check covers only the other methods. So the gateway executes a
   GraphQL mutation only on POST, whatever the reference does with a
   mutation sent by GET (ask once and record it; if it differs, ours is the
   stricter one by design and is listed as such).
2. **The request's own origin comes from configuration**, not from the
   `Host` header: the workspace's public origins are a configured list, the
   `Origin` header of a non-GET cookie request must equal one of them, and
   cross-origin answers carry no credentials permission for any other
   origin.
3. **`renewToken` is not served** (refused by name): the stock frontend
   never calls it, and the reference's own behaviour - a new session on
   every call, a refresh token that still works after sign-out - is not
   something to reproduce. `crm-auth::renew` stays in the crate, unused,
   until a client needs it; when it is switched on it first gains reuse
   detection (a refresh token presented after it was rotated out revokes the
   session).
4. **Stricter than the reference, on purpose, and listed in the notes as
   such**: an access token stops working at sign-out (the reference keeps
   accepting it); a login token is bound to the origin it was issued for
   (the reference does not bind it).
5. The store applies the three compare-and-set writes (`LoginTokenConsumption`,
   `SessionRotation`, `SessionRevocation`) inside one transaction with what
   they accompany; a test races two exchanges of one login token against the
   real store and exactly one wins.
6. Passwords enter our store only through `set_password`, from a local
   command that reads the password from standard input (never an argument,
   never an environment variable, never a file in the repository). The
   import creates users without passwords.

## Stage 2 (WP-065b): what is built

Read `eck/docs/upstream/12-sign-in-observed.md` and `eck/docs/notes/identity.md`
first; the pure crate is not changed by this stage except where a decision
above says so (a change to `crm-auth` is listed in the report with its
reason).

### The store

Tables of our own, written only through one new interface of `crm-store`
(an `AuthStore` trait beside `Store`): users (the e-mail lower-cased and
unique; the password hash; no password is a valid state), memberships (user,
workspace, the reference's user-workspace id, the workspace-member record's
id, the role's id), sessions, login tokens, API keys, attempt counters.
Lookups are by the secret's hash. Each of `crm-auth`'s write values is
applied in one transaction with what it accompanies, the compare-and-set
ones as compare-and-set (decision 5 of the review). Nothing secret is ever
in a table, a log line or an error.

### The import

`crm-import --identity`: users and memberships from what the API key can
read - the workspace-member records, and the roles with their members
(`getRoles`; find in `eck/contract/v2.59.3/non-record-state/` which fields
carry the user's id, the user-workspace id and the role). No password is
imported; `--verify` compares the counts and every member's role with the
reference. The import mark says the identity was imported.

### The local commands

The gateway's binary gains subcommands, each working on a store directory
and never over the network: `user set-password` (the password from standard
input, read without echo when it is a terminal), `user list` (e-mails and
whether a password is set - never a hash), `key issue` (prints the secret
once), `key revoke`, `session revoke-all` for a user.

### The gateway: `ECK_CRM_NATIVE_IDENTITY=on`

Needs `ECK_CRM_PUBLIC_ORIGINS` (decision 2); start-up fails without it, and
on a store whose mark has no identity.

1. **Answered natively**: `getPublicWorkspaceDataByDomain` and
   `checkUserExists` (from the workspace state of WP-062 and the user
   table), `getLoginTokenFromCredentials`, `getAuthTokensFromLoginToken`,
   `signOut`, `currentUserSessions`; `renewToken` is refused by name
   (decision 3). Each answers what the reference answers in the recorded
   case of document 12 - status, code, message, the cookies with their
   attributes (`Secure` exactly when the public origin is https), the
   clearing cookies.
2. **Every natively served request passes `check_request`** - records,
   workspace state, everything. No caller, no answer: the refusal is the
   reference's for that case. The caller's member is what `createdBy` and
   `updatedBy` are made from; the development-mode module that asked the
   reference who the caller is (`caller.rs`) is not used when native
   identity is on.
3. **Throttling** of sign-in: counters per account and per address in the
   store, limits configurable (defaults: 10 failures per account and 50 per
   address in 15 minutes). The reference was never seen to throttle, so the
   refusal is ours: a GraphQL error with `extensions.code`
   `eck_throttled`, the message "Too many attempts. Try again later.", and
   a `Retry-After` header. A throttled attempt runs no password check and
   is itself counted.
4. **The bridge to the reference, development mode only.** While operations
   are still forwarded (until WP-066 and after), a forwarded request must
   reach the reference as the same person. So when native identity is on
   and an upstream is configured: at a successful native exchange the
   gateway performs the reference's exchange with the same credentials and
   keeps the reference's session cookie **in memory only**, keyed by the
   hash of our session; a forwarded request carries that cookie in place of
   ours (our cookie and our tokens are never sent to the reference); at our
   sign-out the reference's session is signed out too. After a restart the
   bridge is empty: a forwarded request then gets the reference's own
   "session invalid" answer and the user signs in again. This lives in one
   module, says it is development-only, and is refused at start-up unless
   the gateway listens on a loopback address.
5. Mutations only on POST (decision 1); cross-origin answers carry no
   credentials permission for an origin that is not configured.

### Proof

- Unit and executed tests for every table operation; the race of two
  exchanges of one login token on the real store - exactly one session.
- **The twin run of the exchange**: every case of document 12's refusal
  table and the good path, sent to the reference and to us, compared after
  redaction - status, code, message, cookie names and attributes. The
  by-design differences are a short list in the notes (decisions 1, 3, 4
  and the throttle); everything else `different 0`. At most ten failed
  sign-ins against the reference in total.
- With native identity on and a session signed in **through our gateway**:
  the record replay, the workspace-state replay and the twin-write run of
  WP-037 are still `different 0` (the tools sign in through the gateway;
  the bridge carries the forwarded part).
- A request without the cookie, with a foreign origin, after sign-out: each
  refused before any store read of records (a test that counts the reads).
- `fmt`; `clippy -D warnings`; `check-fork-diff.sh`; a pattern search for
  secrets over everything committed.

### Notes

`eck/docs/notes/identity.md` continued: the tables; the twin table per
case; the by-design differences; the bridge and its limits; what a role
does **not** yet do (permissions are WP-067: until then every signed-in
caller of the workspace is served alike, which the notes must say in their
first paragraph).

### Out of scope

`GetCurrentUser` and the other caller operations (WP-066). Permissions
(WP-067). Single sign-on, two-factor, invitations, password reset by
e-mail, impersonation. The WMS's users.
