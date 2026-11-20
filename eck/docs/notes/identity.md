# `crm-auth`: identity of our own (WP-065a, stage 1b)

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
| 5 | session fields as `CurrentUserSessions`; lifetime and `lastActiveAt`/`expiresAt` as observed; revoked at sign-out; revoked or expired = unknown | `model.rs` `StoredSession`; `policy.rs` `Policy::OBSERVED` (180 d absolute, never moves; touch after `min(5 min, idle/2)`); `request.rs` `decide_request` (`Caller.touch`); `session.rs` `sign_out` | `the_exchange_makes_the_session_with_the_observed_lifetimes`; `last_active_moves_only_after_the_touch_interval` (doc 12 cases 74, 75); `an_expired_a_revoked_an_idle_and_an_unknown_session_are_the_same_refusal`; `sign_out_revokes_the_session_and_every_credential_of_it_is_refused_afterwards`; `sign_out_is_per_session`; `a_short_session_caps_the_tokens_inside_it`; `the_policy_is_what_was_observed` |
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
