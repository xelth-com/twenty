# Identity of our own: `crm-auth` (WP-065a) and the tables, the importer and the gateway (WP-065b)

**A role does not yet do anything.** Native identity says *who* the caller is - a member of the workspace with a role, or one of our API keys. It does not say what the caller may do: permissions are WP-067. Until then **every signed-in caller of the workspace is served alike** - the same records, the same workspace state, the same writes, whatever the role the import found for the member (an "Object-restricted" member reads what an Admin reads). Do not put this gateway in front of data that a role is meant to hide.

Part one of this file (from the next heading) is WP-065a, the pure crate. Part two (`## WP-065b`) is the store, the importer, the local commands, the gateway and the bridge to the reference, with the twin run of the exchange.

## WP-065a: the pure crate `crm-auth`

The pure crate. No I/O, no store, no HTTP, no clock, no random source of its own: time is a `Timestamp` argument, randomness a `SecureRandom`
argument (production passes `RngCoreAdapter(OsRng)`), hashing a `PasswordHasher` argument (production passes `Argon2Hasher::new()`).
The specification is `docs/wp/WP-065-identity.md`; what the reference does is `docs/upstream/12-sign-in-observed.md` (cited below as "doc 12, case N").
Tests are in `crates/crm-auth/src/tests.rs` (44 tests) and in the doc-tests of `lib.rs` (8 `compile_fail` tests, each pinned to its error code).

## The public API

`sign_in`, `exchange_login_token`, `check_request` (and its two halves `presented_credential`, `decide_request`), `renew`, `sign_out`,
`issue_api_key`, `check_api_key`, `revoke_api_key`, `set_password`, `record_attempt`; the ids `UserId`, `WorkspaceId`, `MembershipId`, `SessionId`, `ApiKeyId`, `RoleId`;
the stored values `StoredUser`, `StoredMembership`, `StoredSession`, `StoredLoginToken`, `StoredApiKey` (hashes only); the write values `LoginTokenConsumption`,
`SessionRotation`, `SessionRevocation`, `ApiKeyRevocation`, `PasswordRehash`, `PasswordChange` (each with an `apply_to` that a store, or a test's in-memory store, uses as
a compare-and-set); `Policy::OBSERVED`. Every refusal is an enum of names that carries nothing.

Lookups are the caller's: `SecretHash::from_presented(kind, text)` is the key for the store; the operations take what was found as `Option<&Stored...>`
and compare the found row's hash with the presented one in constant time, so a store that returns the wrong row authenticates nobody.

## Each decision, where it is implemented and tested

| # | decision | implemented | tested |
|---|---|---|---|
| 1 | Argon2id, PHC, 19 MiB / 2 / 1, 16-byte salt from the generator; bcrypt `$2a$ $2b$ $2y$` accepted with "rehash wanted"; password is UTF-8 bytes, unnormalised, 1-1,024 bytes, longer refused before hashing; no hash or password in an error, `Debug` or log; password type without `Debug`/`Display`/`Clone`/`Serialize`, zeroed on drop | `password.rs`: `Password::new`, `Argon2Hasher`, `Verification`, `PasswordHash` (redacted `Debug`); `login.rs`: `PasswordRehash` | `argon2id_round_trip_with_the_production_parameters`; `argon2id_known_answer_vectors` (vectors from Node's OpenSSL `crypto.argon2Sync`, not from the crate; includes composed vs decomposed umlaut); `a_bcrypt_hash_verifies_and_asks_for_a_rehash` (vectors from upstream's `bcrypt` 5.0.0); `a_legacy_hash_verifies_and_the_sign_in_hands_back_an_argon2id_hash`; `a_password_is_one_to_1024_utf8_bytes_unnormalised`; `no_hash_and_no_password_in_a_debug_output_or_an_error`; `set_password_hashes_with_a_fresh_salt`; the `compile_fail,E0277/E0599` doc-tests on `Password` |
| 2 | one verification on every sign-in path, against a fixed dummy hash when there is no user or no password; one error unless the reference tells them apart | `login.rs` `sign_in` (one `hasher.verify` call before any branch; `DUMMY_ARGON2_HASH`) | `the_sign_in_failures_each_run_one_verification` (unknown, deleted, no password, unusable hash, wrong password, right password: each counts exactly one call through `CountingHasher`); `without_a_user_the_verification_is_against_the_fixed_dummy_hash`; `the_dummy_hash_costs_what_a_real_hash_costs_and_matches_nothing`. **The reference tells them apart (doc 12, cases 25, 26), so there are two errors, `UserNotFound` and `WrongPassword`; a missing password is `WrongPassword`** |
| 3 | secrets: 32 bytes from the generator, URL-safe base64 without padding, kind prefix; the store holds the SHA-256; lookup by hash; constant-time compare; a kind cannot be presented as another | `secret.rs`: `issue_secret`, `SecretHash` (`subtle`), `SecretHash::from_presented`, `peek_kind`; `ShownSecret` without `Debug`/`Display`/`Clone`/`Serialize`, zeroed on drop | `a_secret_is_32_random_bytes_behind_a_kind_prefix...`; `secret_hash_known_answers` (text and SHA-256 computed with Python); `a_secret_of_one_kind_presented_as_another_is_refused` (all 5x5); `a_presented_secret_that_is_malformed...`; `hashes_compare_in_constant_time_and_serialise_as_hex`; `a_broken_generator_issues_nothing`; `two_secrets_are_never_equal`; `the_store_side_values_contain_no_secret` (serialises every stored value and searches it for each shown secret, its body and the passwords) |
| 4 | login token: single use, bound to user, workspace and origin; reference lifetime; consumed in the transaction that creates the session | `login.rs`: `exchange_login_token` returns `Exchange { consumption, session, issued }`; `LoginTokenConsumption::apply_to` is the compare-and-set | `a_login_token_is_bound_and_lives_as_long_as_the_reference_says` (900 s); `a_login_token_is_consumed_once_and_the_second_exchange_is_refused`; `a_login_token_for_another_workspace_or_origin_is_refused`; `an_expired_unknown_or_foreign_login_token_is_refused` |
| 5 | session fields as `CurrentUserSessions`; lifetime and `lastActiveAt`/`expiresAt` as observed; revoked at sign-out; revoked or expired = unknown | `model.rs` `StoredSession`; `policy.rs` `Policy::OBSERVED` (180 d absolute, never moves; touch after `min(5 min, idle/2)`); `request.rs` `decide_request` (`Caller.touch`); `session.rs` `sign_out` | `the_exchange_makes_the_session_with_the_observed_lifetimes`; `last_active_moves_only_after_the_touch_interval` (doc 12 cases 74, 75); `an_expired_a_revoked_an_idle_and_an_unknown_session_are_the_same_refusal`; `sign_out_revokes_the_session_and_every_credential_of_it_is_refused_afterwards`; `sign_out_is_per_session`; `a_short_session_caps_the_tokens_inside_it`; `the_policy_is_what_was_observed`. Of requests that come together only one writes `lastActiveAt` (`Touches` in `crm-gateway/src/identity.rs`): 25 reads of one page at the moment it is due took 11.5 to 15.2 s when each wrote, 0.5 to 0.65 s since (2026-12-26, the shared server) |
| 6 | access tokens: opaque if the frontend reads no claim | the frontend reads none (doc 12 section 8), so access tokens are opaque secrets: `SecretKind::AccessToken`, stored hashed on the session (`access_hash`, `access_expires_at`); **no JWT, no `hmac`** | `a_secret_...` tests above; the request table rows "61 a JWT" and "61 a JWT with alg none" (refused as `UnknownCredential`), `the_references_own_keys_and_every_wrong_key_are_refused_as_unknown`; `an_expired_access_token_is_its_own_refusal_and_the_cookie_session_lives_on` (doc 12 cases 78, 79). The branch "a JWT with `alg: none` is refused" does not arise; the test shows that a JWT-shaped credential, of any algorithm, authenticates nothing |
| 7 | the request check, one pure function, marker and origin rules exactly as recorded | `request.rs`: `check_request` = `presented_credential` (rules that need no store) + `lookup` + `decide_request` | `the_request_check_table` (one row per recorded refusal and acceptance of doc 12 section 4: cases 06, 08, 09, 10, 11, 12, 13, 14, 15, 16, 17, 18, 20, 21, 22, 60, 61 and the wrong-kind rows); `rules_that_need_no_store_do_not_ask_the_store`; after sign-out: case 43 and, where the reference differs, 44/49/45 |
| 8 | API keys: rule of decision 3, workspace, role, revocable; the reference's keys refused | `apikey.rs`: `issue_api_key`, `check_api_key`, `revoke_api_key`; prefix `key_` | `an_api_key_belongs_to_a_workspace_has_a_role_and_is_held_only_as_a_hash`; `an_api_key_can_be_revoked_and_can_expire`; `the_references_own_keys_and_every_wrong_key_are_refused_as_unknown`; `an_api_key_request_is_checked_before_a_key_is_made` |
| 9 | throttling outside; the crate offers a pure counter, per account and per address in a window, limits as arguments | `throttle.rs`: `record_attempt`, `ThrottleLimits`, `AttemptCounter` | `the_counter_counts_per_account_and_per_address_in_a_window`; `the_counter_handles_a_clock_that_went_back_and_a_full_counter` |

Controls (the check run on a known-broken input): six one-line mutations of the code were each caught by a named test - sign-in skipping the verification for an unknown user, the
login token reusable, the origin rule removed, the access-token expiry removed, `revoked_at` ignored, the secret kind not checked. Each failed the test(s) shown above and the code was restored.

## Dependencies

| crate | version | reason |
|---|---|---|
| `argon2` | 0.5 (0.5.3 in the lock; features `alloc`, `password-hash`, `zeroize`; no `rand`) | Argon2id hash and verify in PHC form. No random source is pulled in; the salt comes from our `SecureRandom` |
| `bcrypt` | 0.18 (`alloc`, `zeroize`) | verifying bcrypt hashes of an upstream database (`verify` only; it truncates at 72 bytes as upstream's `bcrypt` does). The cost of a stored hash is bounded to 4..=14 before it is run |
| `sha2` | 0.10 (workspace) | SHA-256 of a secret |
| `subtle` | 2.6 | constant-time comparison of hashes |
| `base64` | 0.22 (workspace) | URL-safe, no padding, for shown secrets |
| `rand_core` | 0.6 (no default features) | only the traits `RngCore` + `CryptoRng`, for `RngCoreAdapter`; the crate never creates a generator |
| `serde` | 1 (workspace) | stored values |
| `thiserror` | 2 (workspace) | the error enums |
| `zeroize` | 1 | zeroing passwords and shown secrets on drop. **Not on the specification's list**; it is what "zeroed when dropped" needs |
| `serde_json` | 1 (workspace; dev-dependency only) | tests: serialising stored values, doc-tests |

Not used: `hmac` and a JWT crate (decision 6 is the opaque branch: the frontend reads no claim). `cargo tree -p crm-auth` shows no `surrealdb`, `tokio`, `hyper`, `reqwest`, `axum`, `tower`
or `h2`.

## Choices where the specification left room

- **Roles of tokens.** Access token and refresh token are two more secrets of decision 3, held as hashes on the session (not separate rows). Prefixes: `sess_` (the reference's own), `lgn_`, `acc_`, `ref_`, `key_`.
- **`renew`.** The specification names it and gives no rule. Here a refresh token belongs to one session, is used once (compare-and-set on its hash) and replaces the access and refresh token of that same session; a refresh token of a revoked, expired or idle session is refused. This differs from the reference, which opens a new session on every call and accepts a refresh token after sign-out (doc 12 section 5). The frontend never calls it.
- **A session always has a workspace.** The reference also has workspace-agnostic sessions (from `signIn`); not in scope.
- **Idle timeout** (30 days) is from the reference's configuration as read in `docs/upstream/05`, not observed; the 5-minute touch is observed.
- **`ClientInfo`** strings are cut to 512 bytes. **Origins** are compared as scheme, host and port, case-insensitively, a default port being none; anything that is not an origin (`null`, a path, credentials in the authority) is never equal.
- **Hostile stored hashes** (Argon2 memory above 256 MiB, above 10 passes or 4 lanes, another variant; bcrypt cost outside 4..=14) verify as a mismatch without being run.
- **A broken generator** that returns all zeros is refused (`RandomError`) rather than issuing a secret.
- **A deleted user or membership** (`deleted_at`) cannot sign in or exchange; fields `deleted_at` on `StoredUser` and `StoredMembership` are an addition.
- **Password policy.** Only the length limits of decision 1 exist (1 to 1,024 bytes). A minimum strength is not decided; flagged for the supervisor.

## What the observation showed that contradicts the specification

See doc 12 section 10: (1) the reference tells unknown user from wrong password apart - followed (decision 2's own clause); (2) the reference does not bind a login token to its origin (single-workspace deployment) - binding kept; (3) the reference's access token survives sign-out and its refresh token still renews and opens a new session each time - the crate follows the specification, not the reference; (4) `Sec-Fetch-Mode: navigate` opts the cookie in (field added to `RequestParts`).

## WP-065b: the tables, the importer, the local commands, the gateway, the bridge

Specification: `docs/wp/WP-065-identity.md`, stage 2. Everything below was run on 2026-11-20 against the reference (Twenty v2.59.3, demo data) and a copy
of the verified import (`wp065b-store`, a copy of `native-store-052`, mark format 2), with debug builds of `wp065b-gw.exe` (the gateway, port 3460),
`wp065b-import.exe` and `wp065b-difftest.exe`, each a copy made right after its build was seen to finish. As in part one, the pure crate is not
changed by this stage (**no change to `crm-auth`**).

### The store: `AuthStore` and its tables

One interface beside `Store` (`crates/crm-store/src/auth.rs`), implemented by `StandaloneStore` in `src/standalone/auth.rs`; the tables are in `schema.rs`
(applied at every open, `IF NOT EXISTS`, so an existing store gains them empty; the schema version is unchanged). A row holds the serialised `crm-auth`
value in `data` (the crate's own types: a round trip cannot drift from them) and, beside it, only the columns a lookup or a constraint needs; both come
from one function per kind. Table names and statement text are fixed; every value (ids, e-mails, hashes) is a binding.

| table | key | columns | constraint |
|---|---|---|---|
| `crm_auth_user` | user id | `email`, `email_key` (the lower-cased e-mail while the user is live, null once deleted), `data` = `StoredUser` | `email_key` UNIQUE |
| `crm_auth_membership` | membership id (= the workspace member's id, see below) | `user_id`, `workspace_id`, `member_id`, `live_key` (user and workspace while live), `data` = membership, user-workspace id (null), member id, role id | `live_key` UNIQUE |
| `crm_auth_session` | session id | `token_hash`, `access_hash`, `refresh_hash`, `user_id`, `workspace_id`, `created_at`, `revoked`, `data` = `StoredSession` | each hash UNIQUE |
| `crm_auth_login_token` | the token's SHA-256 (hex) | `user_id`, `data` = `StoredLoginToken` | the key |
| `crm_auth_api_key` | key id | `secret_hash`, `created_at`, `data` = `StoredApiKey` | `secret_hash` UNIQUE |
| `crm_auth_attempt` | `account/<sha256 of the lower-cased e-mail>` or `address/<sha256 of the peer address>` | `window_start` (indexed), `count`, `refused` | - |
| `crm_auth_mark` | `current` | the identity mark (below) | - |

Operations (`AuthStore`): `replace_identity`, `read_identity_mark`; users: `user_by_email`, `user_by_id`, `list_users`, `set_password`, `rehash_password`; memberships:
`membership`, `membership_by_id`, `memberships_of_user`, `memberships_of_workspace`; `issue_login_token`, `login_token`, `apply_exchange`, `session_by`
(token, access or refresh hash), `sessions_of_user`, `touch_session`, `rotate_session`, `revoke_session`, `revoke_user_sessions`; `insert_api_key`, `api_key`,
`api_key_by_id`, `list_api_keys`, `revoke_api_key`; `throttle_attempt`, `throttle_success`, `throttle_refused`.

- **Each write is one transaction with what it accompanies, under one lock** held from `begin` to `commit` (`auth_lock`, separate from `apply`'s). The three
  compare-and-set writes of `crm-auth` (`LoginTokenConsumption`, `SessionRotation`, `SessionRevocation`) and the key's revocation are applied with the crate's own
  `apply_to` to the row **as this transaction read it**; `apply_exchange` consumes the token and inserts the session in one transaction, `Ok(false)` writes
  nothing. A session id that already exists fails the whole exchange and leaves the token unconsumed (tested).
- **The race** (`crates/crm-store/tests/auth.rs`, `two_exchanges_of_one_login_token_race_and_exactly_one_session_is_made`): four concurrent `apply_exchange` of one login token,
  six rounds, on the real engine: exactly one wins every round, and the number of sessions is the number of rounds. The same over HTTP through the gateway (three rounds of four
  concurrent exchanges: one tokens answer, three "Login token has already been used"; `tests/identity.rs`).
- **A rehash never overwrites a newer password**: `rehash_password` takes the hash that was verified and applies only if the user still has it (`PasswordRehash` itself
  carries no expectation; the check is the store's).
- **Nothing secret is stored**: a test dumps every row of every table after a full sign-in, a key and a login token, and searches the dump for each shown secret and its
  body (`no_shown_secret_is_in_any_table`): none; what is stored is the hash.
- `PasswordChange.changed_at` is not stored (`StoredUser` has no field for it); a password change does **not** revoke the user's sessions (use `session revoke-all`).

### The import: `crm-import --identity`

`--identity [--verify]` (its own run, like `--state-only`): reads the `workspaceMember` records (`/graphql`: `id`, `userId`, `userEmail`), `getRoles` (the members of each
role) and `getPublicWorkspaceDataByDomain` (the login page's public data), and writes, in one transaction, one user per distinct `userId` (the e-mail lower-cased, **no
password**), one membership per member record with its role, the sign-in page's public data and the identity mark. Facts from `eck/contract/v2.59.3/non-record-state/` and from the run:

- the user's id and e-mail are on the member record (`userId`, `userEmail`) and in `getRoles`; the role is the role whose `workspaceMembers` lists the member.
- **`userWorkspaceId` is null in every member of `getRoles`, and `currentUser.userWorkspaces` is refused to a key** (`FORBIDDEN`): the reference's user-workspace id cannot be
  read with the key. The membership keeps it only where a role shows it (never, here); **a membership's id is its workspace member's id**. (WP-066 will need the
  user-workspace id for `GetCurrentUser`; the only source is a session of that user - the bridge could learn it at sign-in - and that was not decided here.)
- the run (`wp065b-import.exe --identity`): 19 requests (17 pages of members, `getRoles`, the public data), **1,005 workspace members, 1,005 users, 9 roles**, none skipped, none
  without a role; written: 1,005 users, 1,005 memberships; again: 1,005 / 1,005 unchanged. **`--identity --verify`: 1,005 users and 1,005 memberships compared, every member's role
  compared (1,005), 0 differences.**
- **the identity mark is a row of its own** (`crm_auth_mark:current`: workspace, reference, source, time, counts, the public data), **not a field of the import mark** - the way the
  state has its own mark (WP-062): a later record import rewrites the import mark and would lose it. The specification says "the import mark says the identity was imported"; this is the
  deviation, and it is the mark the gateway checks at start-up.
- a user the import no longer lists is soft-deleted and its sessions are revoked in the same transaction (tested); a password survives an import.

### The local commands

`eck-crm user set-password --store <dir> --email <e>` (the password from **standard input**: without echo and twice from a terminal - `rpassword` 7, a well-known crate; otherwise the first line piped in;
never an argument, never an environment variable, never a file; hashed with Argon2id by `crm_auth::set_password`; the store receives the hash), `user list` (e-mail, whether a password is set, live or deleted, id - never a hash),
`key issue --name <n> --role <role id> [--expires-days n]` (prints `id` and the secret once), `key revoke --id`, `key list`, `session revoke-all --email`. Each opens a store that exists (`open_existing`; none creates one) and
cannot run while a gateway holds it. Tested on a directory (`tests/commands.rs`): a password through standard input is stored as an Argon2id hash of the production parameters and verifies the password and nothing else; nothing
printed holds a hash or the password; a `--password` argument is refused as unknown; no store is created for a path that has none.

### The gateway: `ECK_CRM_NATIVE_IDENTITY=on`

Needs `ECK_CRM_PUBLIC_ORIGINS` (start-up fails without it, naming it) and a store whose identity mark is of the definitions' workspace (fails with the command to run). Throttling:
`ECK_CRM_THROTTLE_PER_ACCOUNT` (10), `ECK_CRM_THROTTLE_PER_ADDRESS` (50), `ECK_CRM_THROTTLE_WINDOW_SECONDS` (900). Code: `identity.rs` (configuration, the credential check, the gate, forwarding), `identity/ops.rs` (the operations),
`identity/reply.rs` (the bodies, cookies and origin rule), `identity/project.rs` (a selection over a value, by the metadata schema), `bridge.rs`.

- **Answered natively**: `getPublicWorkspaceDataByDomain`, `checkUserExists`, `getLoginTokenFromCredentials`, `getAuthTokensFromLoginToken`, `signOut`, `currentUserSessions` (selection, `__typename` and order as asked; queries validated with `crm-state`'s validator;
  a form this layer does not serve - an alias, a directive, two root fields, a missing argument - is refused by name, `eck_unsupported`, **never forwarded**); `renewToken` is refused by name.
- **Every other POST to `/graphql` and `/metadata` first passes the credential check** (`crm_auth::presented_credential` + the store's lookup + `decide_request`; a `key_` Bearer through `check_api_key`) and has no answer without a caller; the
  refusal is the reference's for that case (`reply.rs`). The request's own origin is the configured origin the `Origin` header names, else the primary one - **never the `Host` header**. A caller's member is what `createdBy` / `updatedBy` are made from
  (the member's `workspaceMember` record gives the name; a key gives its name); `caller.rs` is not used with identity on and native writes do not ask the reference.
  The check **reads no record**: tested with a store that counts its reads (`a_request_without_a_caller_is_refused_before_any_store_read_of_records`): no cookie, no origin, a foreign origin, a dead session, the access token of a dead session, garbage,
  an unknown key, a reference JWT, a mutation without credentials - every one refused with **0 reads**, while the control (a good session) reads.
- **Only the two exact paths are doors**: another spelling (`/metadata/`, `/GRAPHQL`, `//metadata`) is answered 404 and not forwarded (it would reach the reference without the check).
- **No mutation on a GET**: a GET to `/graphql` or `/metadata` whose document is a mutation is answered 405 `Can only perform a mutation operation from a POST request.` (`Allow: POST`) - the reference answers the same on `/metadata`, and on `/graphql` with a session
  (twin cases G1-G4; the session was alive afterwards): **ours is not stricter there**. An identity query over GET is refused by name; any other GET query is forwarded.
- **Origins**: only an origin on the configured list is echoed in `Access-Control-Allow-Origin` (with `Access-Control-Allow-Credentials: true`); any other gets no `Access-Control-*` header, on our answers and on forwarded ones (the reference's `*` with credentials, which
  it sends on some refusals, never reaches a client). `Secure` on the session cookie and on the clearing cookies exactly when the origin the cookie is set for is https (tested). The cookie is `twenty-session`; both names are read and cleared, `__Host-` first when both are sent.
- **Throttling** (`throttle_attempt` before the password is looked at): per account (the lower-cased e-mail, hashed) and per address (the TCP peer; `X-Forwarded-For` is not trusted); a refusal is a GraphQL error with `extensions.code` `eck_throttled`, the message "Too many attempts. Try again later.", HTTP 200 (as every
  GraphQL refusal of the reference; a 429 would reach the frontend as a network error) and `Retry-After`; **a throttled attempt runs no check** (the right password is throttled too) **and is itself counted** (`refused` on both rows). `crm_auth::record_attempt` counts *attempts*, the specification speaks of *failures*:
  a successful sign-in takes its attempt back (`throttle_success`), so three successful sign-ins in a row are not throttled and ten failures are (tested; on the live gateway: ten failures answered "User not found", the 11th and 12th `eck_throttled` with `Retry-After: 899`).
- **Lifetimes** are `Policy::OBSERVED`; with a test clock: unmoved `lastActiveAt` at 2 minutes, moved at 5 minutes 15 seconds, `expiresAt` never moves; an access token is `Token has expired.` at 31 minutes while the cookie lives; a session idle for 31 days and one past 180 days are the same refusal as an unknown one.

### The twin run of the exchange

`corpus/tools/sign-in-twin.mjs`: the same request to the reference (A) and to the gateway (B), compared after redaction (status, content type, cookies - names and attributes, never values - and the body as text with its key order; tokens, ids, addresses and instants - an instant keeps how many minutes ahead it is - become marks). At most 30
requests a minute to A, every session opened there signed out again. **Last run, on the final binary (`wp065b-gw2.exe`; the three earlier runs, on `wp065b-gw.exe`, gave the same table): 53 cases, 43 equal, 10 by design, 0 different.** Failed sign-ins sent to the reference: 2 per run (cases 25 and 26), **8 in the four runs** (limit 10); nothing was throttled, locked or slowed; the throttle of B was exercised separately (above). Per case (`*` = equal although the case allows a difference):

| case | what was sent | verdict |
|---|---|---|
| 01 | GetPublicWorkspaceDataByDomain | equal |
| 02 | CheckUserExists, a member | by design |
| 03 | CheckUserExists, no such member | equal |
| 04 | getLoginTokenFromCredentials | equal |
| 05 | getAuthTokensFromLoginToken (the cookie, the tokens, their lifetimes) | equal |
| 07 | currentUserSessions by the cookie | equal |
| 08 | access token as Bearer | by design |
| 09 | Bearer and cookie together | equal * |
| 10 | cookie, no marker header | equal |
| 11 | cookie, no marker, Sec-Fetch-Mode navigate | equal |
| 12 | POST, foreign Origin | equal |
| 13 | POST, no Origin | equal |
| 14 | POST, own origin in capitals | equal |
| 15 | POST, Origin: null | equal |
| 16 | POST, foreign Origin, Bearer | by design |
| 17 | GET, foreign Origin, cookie and marker (a query the proxy forwards) | equal |
| 18 | session token as Bearer | equal |
| 19 | the same cookie under the __Host- name | equal |
| 20 | cookie value that is not a session token | equal |
| 21 | well-formed, unknown session | equal |
| 22 | no credential | equal |
| 23 | /graphql by the cookie (records) | by design |
| P1 | a public operation with an unknown session | equal |
| P2 | a public operation, unknown session, foreign Origin | equal |
| P3 | a public operation, garbage Bearer | equal |
| P4 | a public operation, cookie that is not a session token | equal |
| P5 | signOut with no credential at all | equal |
| P6 | /graphql, no credential | equal |
| P7 | /metadata, an operation that is not public, no credential | equal |
| G1 | a mutation sent by GET to /metadata | equal |
| G2 | a mutation sent by GET to /metadata, with the session | equal |
| G3 | a mutation sent by GET to /graphql, with the session | equal |
| G4 | the session is alive after the mutations sent by GET | equal |
| 24 | a login token used twice | equal |
| 82 | a garbage login token | equal |
| 83 | an access token as a login token | equal |
| 25 | a wrong password | equal |
| 26 | an unknown e-mail | equal |
| 28 | a login token exchanged with another origin | by design |
| 30 | right credentials, an origin that is no workspace | equal |
| 33 | renewToken | by design |
| 42 | signOut by the cookie | equal |
| 43 | the cookie after sign-out | equal |
| 44 | the access token after sign-out, as Bearer | by design |
| 46 | signOut twice | equal |
| 47 | another session of the user after that sign-out | equal |
| 48 | signOut with a refreshToken argument and the cookie | equal |
| 55 | an API key on /graphql | by design |
| 57 | an API key, no Origin | by design |
| 60 | a garbage Bearer | equal |
| 62 | a session token as an API key | equal |
| 61 | a JWT with alg none as a Bearer | by design |
| 42b | signOut by the cookie, the good path | equal |
| 77 | a login token after its expiry (900 s + the wait) | equal |

**The by-design list** (everything not listed is `equal`):

| case | what differs | why |
|---|---|---|
| 02 | `availableWorkspacesCount` 2 (reference) against 1 | the reference counts both workspaces its server holds for this user; the store holds one, and the importing key cannot see the other. Not made up. `isEmailVerified` is `true` for every user we hold (no verification flow here) |
| 08, 16 | which session is `isCurrent` behind a Bearer: none on the reference, ours says | not observed on the reference; harmless |
| 23, 55, 57 | `Content-Type` of a native record answer: `application/json; charset=utf-8` against `application/json` | WP-036's answers, not this package's; the bodies are equal |
| 28 | a login token exchanged with another origin: accepted by the reference, refused by us (`Token invalid.`) | decision 4: a login token is bound to the origin it was issued for |
| 33 | `renewToken`: a new session on the reference, `eck_unsupported` here | decision 3 |
| 44 | the access token after sign-out: accepted by the reference, refused by us (`Session is invalid or has expired.`) | decision 4 |
| 61 | a JWT with `alg: none` as a Bearer: the reference's `Invalid token type` (a refusal), ours `Token invalid.` | nothing that is not one of our secrets authenticates |
| T1 | the sign-in throttle | ours; the reference was never seen to throttle |

Cases the reference was asked and the specification did not list, probed in this run: **a presented credential is checked before any operation, public ones included** (P1-P4: a public operation with an unknown session is `Session is invalid or has expired.` with the clearing cookies; with a foreign `Origin` and a cookie, 403; with a
garbage Bearer, `Token invalid.`; with a cookie that is not a session token, answered normally); **`signOut` with no credential is `{"data": {"signOut": true}}`** (P5; ours the same, nothing happens); `/graphql` with no credential is `Authentication required` (a guard error), `/metadata` with no credential for an operation that is not public is `Missing authentication token` (a resolver error) (P6, P7).
Not twinned live, covered by the executed tests: the `Secure` attribute (https), a revoked key (case 67: the recorded body is asserted), an expired key, the clock cases above, the race, the throttle's window.

The login token after its expiry (case 77) needs 15 minutes of waiting: the `main` phase holds a login token for each side and the `late` phase uses them 15.5 minutes or more later - equal (`Token has expired.` on both). The throttle (T1) is B only.

### The proofs with native identity on

The oracles of WP-037, WP-053 and WP-062, run with the gateway's native identity on, a session (or a key) **signed in through the gateway**, and the bridge carrying what is still forwarded.
Binaries: `wp065b-gw.exe` (SHA-256 begins `ddd648b21f426e1d`) for the twin run, the record replay and the twin-write run; `wp065b-gw2.exe` (`6466f4114b38cee0`, the final build: the same code, `rustfmt`, and `Authenticated::Session` holding a boxed session) for the state replay and the last twin run. The reference was asked at most 30 requests a minute by every tool (`--a-gap-ms 2500`, `--per-minute 28`, `--rate 28`).

- **The record replay** (`native-replay.mjs --identity`: the corpus's 484 record reads; B is the gateway with identity on, signed in through it with the demo member's password set by `eck-crm user set-password` from standard input; A the reference with its own session): `replayed 484, equal 390, unsupported 92, different 2`. The two differences were `FindManyWorkflowRuns` and `AggregateWorkflowRuns`: **the reference had moved on** (503 workflow runs against the import's 376, made by the other workers' runs - WORKPLAN rule 9). After `crm-import --objects workflowRun` (127 created, 376 unchanged, mark rewritten, 45,070 records) those two are equal: **`equal 392, unsupported 92, different 0`**. The 92 refusals are the known ones (agent-chat threads, files with a signed URL, `calendarEvent.title`, a to-many order).
- **The twin-write run** (`twin-write.mjs --sets many,seeded --objects person,company,task,note --b-key-file <our key> --b-origin <ours>`; B is asked with a key issued by `eck-crm key issue` under the **name of the reference's key**, and its member steps sign the demo member in **at the gateway**; the member's `createdBy` / `updatedBy` come out equal on both sides, `workspaceMemberId` included): **`answers: sent 593, equal 564, refused 29 (by name), different 0; read-backs: 261 records, equal 261, different 0`**; clean-up: 16 destroy calls, **records left on either side: 0**. **The set `recorded` (980 steps replaying the recorded one-record mutations) was not run again**: it exercises the field validators, which this package does not touch, and at 28 requests a minute it is about an hour of the reference's time; the member and key steps - the ones identity changes - are in `many` and `seeded`.
- **After the twin-write run the reference was checked** (1,200 people, 599 companies, 1,800 tasks, 1,800 notes, 325 `eckProbe`; no company named `twin-w037*`): the run left nothing. (Midway through the run - after 45 people and 41 companies had been created and before the tool's clean-up, which runs at the end - the totals were 1,245 and 640; that is the run in progress, not a leak.)
- **The workspace-state replay** (`native-state-replay.mjs --b-key-file <our key>`, gateway with `ECK_CRM_NATIVE_STATE=on` and identity on; the state was imported into the copy by `crm-import --state-only`: 1,921 requests, 4,113 s, 5,680 rows created): **93 state reads, equal 93, refused 0, forwarded 0, different 0**; of the 24-request start-up sequence 12 are answered natively and equal, as before.

**Controls** (the check run on a deliberately broken input; each mutation was made in the source, the executed tests run, and the source restored byte for byte): (A) the request's own origin taken from the `Origin` header instead of the configuration - three tests fail (`the_sign_in_exchange_answers_what_the_reference_answers_in_each_recorded_case`, `a_request_without_a_caller_is_refused_before_any_store_read_of_records`, `only_a_configured_origin_is_told_it_may_send_credentials_and_a_cookie_is_secure_on_https`); (B) the compare-and-set of the login token ignored in `apply_exchange` - `two_exchanges_of_one_login_token_over_http_make_exactly_one_session` fails; (C) the gateway not removing the client's `Authorization` header from a forwarded request - `the_bridge_carries_the_reference_session_and_never_ours_...` and `after_a_restart_the_bridge_is_empty_...` fail; (D) the gate not run before records - `a_request_without_a_caller_is_refused_before_any_store_read_of_records` and `a_mutation_is_made_by_the_member_or_the_key_...` fail.

**Tests, `fmt`, `clippy`, fork check** (`CARGO_TARGET_DIR` the worker's own): `cargo test -p crm-store -p crm-gateway -p crm-import -p crm-difftest`: **249 passed, 0 failed** (of them new: `crm-store` `tests/auth.rs` 14, `crm-gateway` `tests/identity.rs` 13 and `tests/commands.rs` 1, `crm-gateway` unit 4 (`reply.rs`) + 3 (`bridge.rs`), `crm-import` unit 3); `cargo test -p crm-auth`: 44 and 8 doc-tests, unchanged; `cargo fmt -p ... -- --check` clean; `cargo clippy -p ... --all-targets -- -D warnings` clean; `bash eck/scripts/check-fork-diff.sh` OK. (`crm-store`'s old test `reopen` is timing-sensitive on a busy machine - it reopens a directory 200 ms after dropping the engine - and failed once in a run that shared the machine with a release build; it passed in the next runs. The new tests that reopen a directory sleep 300 ms.)
`[profile.dev.package.argon2]` and `blake2` are optimised (`eck/Cargo.toml`): without it a sign-in costs seconds in a debug build.


### The development-mode bridge (`bridge.rs`)

What it does: at our `getLoginTokenFromCredentials`, once our own sign-in has succeeded, the same credentials are signed in at the reference and its login token is kept **in memory** under the hash of ours; at our exchange the reference's exchange is done with that token and the
reference's session cookie is kept **in memory**, keyed by our session's id; a forwarded request carries that cookie in place of ours; at our sign-out the reference's session is signed out too. Our `Authorization` header and our session cookie (under both names) are removed from **every** forwarded request - also those of callers
with no bridge entry - and a `Set-Cookie` that sets the reference's session never reaches a client (tested with a stub that tries both; the stub's record of everything it saw holds none of our cookie, access token or refresh token). A forwarded request of a session with no entry (after a restart) carries
a well-formed session the reference does not know and gets the reference's own `Session is invalid or has expired.` with its clearing cookies, which sign the browser out. A request with no valid caller is never forwarded from `/graphql` or `/metadata`; one to another path is forwarded with no credential.

Limits: development only, on one machine - it is built only when `ECK_CRM_UPSTREAM` was set explicitly and **refused at start-up unless the gateway listens on a loopback address** (tested for `0.0.0.0`, a LAN address and `[::]`); the sign-in at the reference needs the same password there (the demo's is the same on both sides) and a failure leaves the session without an entry (logged by name,
never with a value); the maps are in memory, capped at 1,024 entries, and gone at a restart; the reference's session is never refreshed by us (it lives as long as the reference says); `Native::open`'s existing loopback fence still applies to the whole native layer. **Unauthenticated forwarded requests to paths other than the two doors are the reference's own public surface** (static files, `/client-config`, `/rest/...` which it authenticates itself, and the reference's other public routes): the bridge adds nothing to them and removes nothing but our credentials.

### Where the specification was wrong, unclear or contradicted

1. The reference's user-workspace id is not readable by a key (above); the membership's id is the workspace member's id.
2. The identity mark is its own row, not a field of the import mark (above).
3. `getPublicWorkspaceDataByDomain` is not in the WP-062 state (it is not a state root; `workspaceUrls` and the sign-in providers are not there); the importer reads it and the mark keeps it. `workspaceUrls.subdomainUrl` is this gateway's primary public origin.
4. `crm_auth::record_attempt` counts attempts and does not count a refused attempt; the specification wants failures counted per window and the throttled attempt counted: a success takes its attempt back and the refusals have a counter of their own.
5. `check_request` knows no API key (`key_` is `WrongCredentialKind` there); the gateway routes a `key_` Bearer to `check_api_key` first. The crate was not changed.
6. "Needs ... an upstream configured": `Config::upstream` always has a default, so "configured" is read as "`ECK_CRM_UPSTREAM` is set".
7. The specification's decision 1 says to ask what the reference does with a mutation by GET: it refuses (405 on `/metadata`, and on `/graphql` with a session), so there is no difference to list.

## The supervisor's review of WP-065b (2026-11-20)

Read by the supervisor: the gate and the credential check (`identity.rs`), the operations (`ops.rs`), the
cookies and the cross-origin rule (`reply.rs`), the bridge (`bridge.rs`), and how the store applies the
writes (`standalone/auth.rs`). Accepted and merged. What stays open, none of it a defect of this package,
all of it to be closed before the gateway is put on anything but a loopback address:

1. **The per-account limit can lock a person out.** Ten wrong passwords for an e-mail from anywhere block
   that account for the window, and whoever repeats them keeps it blocked. Before a non-loopback
   deployment the counters become per account-and-address pair, with a much higher ceiling per account
   alone.
2. **The address is the TCP peer.** Behind a reverse proxy every caller is one address. A configured list of
   trusted proxies, and only then a forwarded address, belongs to the deployment package.
3. **Under https the session cookie should carry the `__Host-` name** (a cookie of that name cannot be set
   from a sibling domain). The reference clears that name, so it presumably sets it under https; it was only
   observed over http. Ask an https reference before deciding.
4. **A request body that is a JSON array (a batch) is not looked into by the gate.** It needs a caller like
   any other request and is then forwarded; with no reference configured it is refused. Native serving of
   batches, if ever wanted, must gate each element.
5. **The store's lock is one process.** Two processes on one store rely on the database's transactions alone;
   the race test must be repeated across processes when a second node serves identity.
6. **The user-workspace id of the reference is not readable by a key.** A membership's id is the workspace
   member's id. Where the frontend sends that id back is established in WP-066.

