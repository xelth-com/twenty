# The reference's sign-in exchange, observed (WP-065a, stage 1a)

Facts about the reference (Twenty v2.59.3 at `127.0.0.1:3411`, told its address is `http://localhost:3410`), read from runs of
`eck/corpus/tools/sign-in-observe.mjs`, not from source. Every row names its recorded case: a file
`eck/contract/v2.59.3/sign-in/<case>.json`, request and answer, every secret replaced by a mark that keeps its shape (kind, length,
alphabet, number of dot-separated parts; for a JWT its decoded header and the *names* of its claims, never a value or a signature).
Where a row says "source", it is from `docs/upstream/01` or `05` and was not run; those rows are few and marked.

Taken on 2026-11-20. Five runs: `main` (cases 01-51, partly), `long` (70-79, 31 minutes), `rest` (23, 52-69), `tamper` (59b, 59c),
`extra` (80-83). The summaries of the runs are `summary-<phase>.json` in the same directory. The first `main` run could not do
case 23 and the API-key cases (its two queries had no operation name); `rest` did them.

## 1. The exchange, step by step (the good path)

| step | operation | request carries | answer | case |
|---|---|---|---|---|
| 1 | `GetPublicWorkspaceDataByDomain(origin)` | the marker header, no credential | the workspace by origin | `01-public-workspace-data` |
| 2 | `CheckUserExists(email)` | no credential | `exists`, `availableWorkspacesCount`, `isEmailVerified` | `02-check-user-exists-known` |
| 3 | `getLoginTokenFromCredentials(email, password, origin)` | no credential | `loginToken { token, expiresAt }`; **no cookie set**; the password is checked here | `04-login-token` |
| 4 | `getAuthTokensFromLoginToken(loginToken, origin)` | no credential | `tokens { accessOrWorkspaceAgnosticToken, refreshToken }` (each `token`, `expiresAt`) and **`Set-Cookie`: the session**; the session is created here | `05-exchange` |
| 5 | every ordinary request, e.g. `GetCurrentUser` | the cookie, `x-twenty-session-cookie: 1`, `Origin`; **no `Authorization` header** | the caller | `06-current-user-by-cookie` |

What the frontend sends on an ordinary request (cases 05, 06 and `ApolloFactory.ts`, read in the frontend's source): `credentials: 'include'`,
the marker header `x-twenty-session-cookie: 1`, `x-locale`, `X-App-Version`, and (browser) `Origin`. It sends no authorization header. The tokens
of step 4 are not stored or sent by the frontend.

Tokens the exchange returns (all JWTs, header `alg: ES256`, `typ: JWT`, a `kid`):

| token | claim names | cases |
|---|---|---|
| login token | `type, sub, workspaceId, authProvider, jti, iat, exp` | `04-login-token` |
| access token | `sub, userId, workspaceId, workspaceMemberId, userWorkspaceId, type, authProvider, isImpersonating, iat, exp` | `05-exchange` |
| refresh token | `userId, workspaceId, authProvider, targetedTokenType, sub, type, iat, exp, jti` | `05-exchange` |
| API-key token | `sub, type, workspaceId, iat, exp, jti` | `54-generate-api-key-token`, `63-reference-key-reads` (the reference's own key has the same header and claim names) |

The session cookie's value is **not** a JWT: `sess_` followed by 43 base64url characters (48 in all), i.e. 32 random bytes (case 05).

## 2. The cookie

| attribute | value | case |
|---|---|---|
| name | `twenty-session` (plain HTTP deployment). The server also accepts the same value under `__Host-twenty-session` (case 19) and clears both names when it clears | `05-exchange`, `19-host-prefixed-cookie-name`, `42-sign-out-by-cookie` |
| value | `sess_` + 43 base64url characters | `05-exchange` |
| `Path` | `/` | `05-exchange` |
| `Expires` | 180 days after the exchange (no `Max-Age`) | `05-exchange` |
| `HttpOnly` | yes | `05-exchange` |
| `Secure` | no (the deployment is `http`) | `05-exchange` (source: `Secure`/`__Host-` on https deployments, not run) |
| `SameSite` | `Lax` | `05-exchange` |
| `Domain` | none | `05-exchange` |
| cleared | same name, empty value, `Expires=Thu, 01 Jan 1970 00:00:00 GMT`, `Path=/`, `HttpOnly`, `SameSite=Lax` - for **both** names | `42-sign-out-by-cookie`, `21-cookie-unknown-session` |

The answer to a request with a dead session (unknown, signed out) also carries the clearing cookies (cases 21, 43, 46). `renewToken` sets a fresh session cookie (cases 33, 34, 45).

## 3. Lifetimes

| what | observed | case |
|---|---|---|
| login token | 900 s (`expiresAt` 15 minutes after issue; JWT `exp - iat` = 900) | `04-login-token`, `73-long-login-token-held`; used after expiry: refused (`77`) |
| access token | 1800 s | `05-exchange`; used 30 s after: refused (`78`) while the cookie session lives (`79`) |
| refresh token | 5,184,000 s = 60 days | `05-exchange` |
| session `expiresAt` | 180 days after creation; **never moves** | `07-current-user-sessions-first`, `72` to `79` |
| session `lastActiveAt` | set to the creation time; **unchanged by a request 2 minutes later** (`74`); **moved by a request 5 min 15 s after the last move** (`75`: 06:28:15 to 06:33:30); moved again at 10 min 30 s (`76`) and after 30 minutes (`79`) | `72`, `74`, `75`, `76`, `79` |
| session idle timeout | 30 days - **source only, not run** (`docs/upstream/05` section 5: a touch is due after `min(5 min, idle/2)`; the observed 2-min / 5-min behaviour agrees) | - |

`CurrentUserSessions` fields (case 07): `id` (UUID), `workspaceId`, `authProvider` (`password`), `isImpersonating`, `userAgent` (null: the scripts send none), `ipAddress`
(`::ffff:172.19.0.1`: the tunnel's peer), `country`, `region`, `city` (null), `createdAt`, `lastActiveAt`, `expiresAt`, `isCurrent`.

## 4. The refusals

All GraphQL refusals are HTTP 200 with an `errors` array (and `data: null` or absent); the CSRF refusal is a plain 403. "code" is
`extensions.code`, "sub" is `extensions.subCode`.

| case | what was sent | status | code / sub | message | recorded |
|---|---|---|---|---|---|
| wrong password | `getLoginTokenFromCredentials`, member exists | 200 | `FORBIDDEN` / `FORBIDDEN_EXCEPTION` | `Wrong password` | `25-wrong-password` |
| unknown e-mail | `getLoginTokenFromCredentials` | 200 | `UNAUTHENTICATED` / `USER_NOT_FOUND` | `User not found` | `26-unknown-email` |
| login token used twice | `getAuthTokensFromLoginToken`, same token | 200 | `UNAUTHENTICATED` / `UNAUTHENTICATED` | `Login token has already been used` | `24-login-token-second-use` |
| login token after its expiry (900 s + 30 s) | idem | 200 | `UNAUTHENTICATED` / `UNAUTHENTICATED` | `Token has expired.` | `77-login-token-expired` |
| garbage as login token | idem | 200 | `UNAUTHENTICATED` / `UNAUTHENTICATED` | `Token invalid.` | `82-exchange-garbage-login-token` |
| access token as login token | idem | 200 | `FORBIDDEN` / `INVALID_JWT_TOKEN_TYPE` | `Expected a login token` | `83-exchange-access-token-as-login-token` |
| login token exchanged with **another origin** | idem, `origin` = another host | 200 | **accepted**: a session is created | - | `28-exchange-other-origin` (the token was then spent: `29`) |
| right credentials, an origin that is no workspace | `getLoginTokenFromCredentials` | 200 | **accepted**: a login token is issued | - | `30-login-unknown-origin` |
| cookie, no marker header | POST, own origin | 200 | `UNAUTHENTICATED` | `Missing authentication token` | `10-cookie-without-marker` |
| cookie, no marker, `Sec-Fetch-Mode: navigate` | POST, own origin | 200 | accepted: the cookie is read | - | `11-cookie-without-marker-navigate` |
| POST, foreign `Origin` | cookie + marker | **403** | `error: CSRF_ORIGIN_MISMATCH` | `Request origin is not allowed for cookie-authenticated requests` | `12-post-foreign-origin` |
| POST, no `Origin` | cookie + marker | **403** | `CSRF_ORIGIN_MISMATCH` | idem | `13-post-no-origin` |
| POST, `Origin: null` | cookie + marker | **403** | `CSRF_ORIGIN_MISMATCH` | idem | `15-post-origin-null` |
| POST, own origin in capitals | cookie + marker | 200 | accepted (compared as origins, lower-cased) | - | `14-post-origin-upper-case` |
| POST, foreign `Origin`, Bearer | no cookie | 200 | accepted (no CSRF check for a Bearer) | - | `16-post-foreign-origin-bearer` |
| GET, foreign `Origin` | cookie + marker | 200 | accepted (no CSRF check for GET) | - | `17-get-foreign-origin` |
| Bearer and cookie together | | 200 | accepted | - | `09-bearer-and-cookie` |
| session token as Bearer | `Authorization: Bearer sess_...` | 200 | `UNAUTHENTICATED` / `UNAUTHENTICATED` | `Session tokens are only accepted from the session cookie` | `18-session-token-as-bearer`, `62-key-session-token-as-key` |
| cookie value that is not a session token | no `sess_` prefix | 200 | `UNAUTHENTICATED` | `Missing authentication token` | `20-cookie-malformed` |
| well-formed, unknown session | cookie `sess_` + 43 chars | 200 | `UNAUTHENTICATED` / `UNAUTHENTICATED` | `Session is invalid or has expired.` + clearing cookies | `21-cookie-unknown-session` |
| no credential | | 200 | `UNAUTHENTICATED` | `Missing authentication token` | `22-no-credential` |
| after sign-out: the old cookie | | 200 | `UNAUTHENTICATED` | `Session is invalid or has expired.` + clearing cookies | `43-cookie-after-sign-out` |
| after sign-out: the old **access token** as Bearer | | 200 | **accepted** (the JWT is checked by signature and `exp` alone) | - | `44-bearer-after-sign-out`, `49-bearer-after-sign-out-B` |
| after sign-out: the old **refresh token** to `renewToken` | | 200 | **accepted**, and a **new session** is opened | - | `45-renew-after-sign-out` |
| sign-out twice | the dead cookie | 200 | `UNAUTHENTICATED` | `Session is invalid or has expired.` | `46-sign-out-twice` |
| expired access token as Bearer | 30 s past `expiresAt`, session alive | 200 | `UNAUTHENTICATED` | `Token has expired.` | `78-access-token-expired-bearer` |
| the same session by cookie after that | | 200 | accepted | - | `79-long-after-access-expiry-request` |
| `/graphql` by cookie | `People` | 200 | works | - | `23-graphql-by-cookie` |

Throttling: none seen. Two failed sign-ins were sent (cases 25 and 26; a third sign-in, case 30, was counted against the budget of ten but succeeded). Every answer came at the first try; nothing was locked; no `Retry-After`; no rate-limit error.

## 5. Renewal

The stock frontend **never renews**: `RENEW_TOKEN` is defined in `modules/auth/graphql/mutations/renewToken.ts` and used nowhere else in `packages/twenty-front/src` (a search for `RENEW_TOKEN`, `RenewTokenDocument`, `useRenewTokenMutation` finds only the definition and the generated document). It authenticates by the cookie, so an expired access token is not something it meets. What the schema offers is `renewToken(appToken: String!): AuthTokens!`; its behaviour (not used by the frontend):

| what | observed | case |
|---|---|---|
| `renewToken(refresh token)` | answers a new pair **and sets a new session cookie**; the session list gains a **new session** (a new `id`, `createdAt` now) | `33-renew-token`, `36-sessions-after-renew` |
| the same (old) refresh token again, immediately | accepted again, a third session | `34-renew-token-old-refresh-again` |
| an access token offered as `appToken` | refused: `FORBIDDEN` / `INVALID_JWT_TOKEN_TYPE`, `Expected a refresh token` | `35-renew-token-with-access-token` |
| the refresh token of a signed-out session | accepted, a new session | `45-renew-after-sign-out` |

(Three sessions this created were revoked by id at the end of the `rest` run: `69-revoke-user-session`.)

## 6. Sign-out

The frontend calls `signOut` with no argument (`mutation SignOut($refreshToken: String)` in `signOut.ts`; `useAuth.ts` `handleSignOut` calls `signOutMutation()`), the cookie and marker header carrying the session.

| what | observed | case |
|---|---|---|
| `signOut` by cookie | `{"signOut": true}` and the clearing cookies (both names) | `42-sign-out-by-cookie` |
| the old cookie | refused as an unknown session | `43-cookie-after-sign-out` |
| another session of the same user | unaffected: sign-out is per session | `47-other-session-after-sign-out` |
| `signOut` with a `refreshToken` argument and the cookie | `true`, clearing cookies | `48-sign-out-with-refresh-token` |
| the old access token (Bearer) | **still accepted** | `44`, `49` |
| the old refresh token | **still accepted by `renewToken`** | `45` |
| `signOut` again with the dead cookie | refused | `46-sign-out-twice` |

## 7. API keys

| what | observed | case |
|---|---|---|
| create | `createApiKey(input: { name, expiresAt, roleId })` with the demo session worked (the demo user's role is "Object-restricted"; it may create keys); answer `id, name, expiresAt, revokedAt, role` | `53-create-api-key` |
| the token | `generateApiKeyToken(apiKeyId, expiresAt)` returns `{ token }`, a JWT (header `ES256`, `typ: JWT`, `kid`; claims `sub, type, workspaceId, iat, exp, jti`); the token's own `expiresAt` is an argument, separate from the key's | `54-generate-api-key-token` |
| how it authenticates | `Authorization: Bearer <token>`; no cookie, no marker header, no `Origin` needed | `55-key-works-on-graphql`, `57-key-no-origin`, `58-key-on-rest` (`/rest/people`) |
| on `/metadata` | refused: `FORBIDDEN`, `This endpoint is not available to this caller` | `56-key-on-metadata` |
| the reference's own key | same header and claim names; reads | `63-reference-key-reads` |
| wrong: garbage | `UNAUTHENTICATED`, `Token invalid.` | `60-key-garbage` |
| wrong: one character in the **middle of the signature** changed | `UNAUTHENTICATED`, `Token invalid.` | `59b-key-wrong-signature-middle` |
| wrong: the **last character** of the signature changed | **accepted** - this changes only padding bits (86 characters carry 512 bits in 516), so it is no change; the reference's decoder ignores them. Kept as a recorded case, it shows nothing else | `59-key-wrong-signature` |
| wrong: one character of the claims changed | `INTERNAL_SERVER_ERROR`, `Internal Server Error` (still a refusal) | `59c-key-changed-claims` |
| `alg: none`, empty signature | `INTERNAL_SERVER_ERROR`, `Internal Server Error` (a refusal) | `61-key-alg-none` |
| token past its own `exp` (key valid) | `UNAUTHENTICATED`, `Token has expired.` | `64-key-token-expired` |
| revoke | `revokeApiKey(input: { id })` answers `revokedAt` | `66-revoke-api-key` |
| after revoke, GraphQL | `FORBIDDEN` / `FORBIDDEN_EXCEPTION`, `This API Key is revoked` | `67-revoked-key-token` |
| after revoke, REST | HTTP 403, `error: FORBIDDEN_EXCEPTION`, `This API Key is revoked` | `68-revoked-key-token-rest` |

A second token of the same key, made before the revoke, worked until it (`65`) and was refused after it (`67`): a key's token is checked against the key's state on every request.

## 8. What the frontend reads inside a token

**Nothing.** Searched `packages/twenty-front/src` (not the files of `docs/enterprise-files.txt`, nor any file with an Enterprise header; none of the files read was one):
for `jwt-decode`, `jwtDecode`, `jose`, `atob(`, `decodeJwt`, `parseJwt`, `decodeToken`, `JwtPayload`, `getTokenPair`, `tokenPairState`, `split('.')`,
`Buffer.from` in the auth, apollo and developer-settings modules - no decoding of an access, refresh or login token anywhere (the only
`Buffer.from` is the cursor encoder); and no JWT library in `packages/twenty-front/package.json` or `packages/twenty-shared/package.json`.
The files that mention a token (`useAuth.ts`, `useVerifyLogin.ts`, `VerifyLoginTokenEffect.tsx`, `loginTokenState.ts`, `ApiKeyInput.tsx`, the front-component token-pair
hooks) hold it as an opaque string: a login token is carried in a URL parameter to the target workspace and passed to the exchange; an API-key token is shown to be copied; the
front-component hooks read the answer's `expiresAt` field and pass the string on. The sign-in itself needs only the cookie. **Our tokens may be opaque**
(decision 6, first branch); no claim has to be put in them for the stock frontend. (Other callers of the API - the SDK, scripts - were not searched.)

## 9. How much was asked

Failed sign-ins sent: **2** (`25-wrong-password`, `26-unknown-email`); a third sign-in with right credentials and a foreign origin was accepted (`30`). Requests: 91 recorded cases plus the unrecorded sign-outs and lists, at most
10 a minute per run. Nothing throttled, locked or slowed. Sessions opened 6 + 1 + 2 + 1 (`main`, `long`, `rest`, `extra`), every one signed out by the scripts; three
more were opened by `renewToken` calls and revoked by id (`rest`, case 69). One API key created (`53`), revoked (`66`, and again in a `finally`). The reference's own key was
read once (`63`) and in memory for the tamper cases; never changed.

## 10. What contradicts the specification (`docs/wp/WP-065-identity.md`)

1. **Decision 2** says one error for unknown user and wrong password *unless the reference tells them apart in its answer*. It does (`25`, `26`; also `CheckUserExists` says whether an address is a member, `03`). The crate therefore has two variants, with one verification on every path.
2. **Decision 4** binds a login token to the origin it was issued for. The reference does not: another origin was accepted (`28`) and so was an origin that is no workspace of the server (`30`) - a single-workspace deployment, where the origin plays no part. Binding is kept as the specification says; it is not observable here.
3. **Decision 6/7** (a valid signature never authenticates alone): the reference authenticates a stateless access token for its remaining lifetime after sign-out (`44`, `49`), and a refresh token still renews after sign-out, opening a new session each time (`33`, `34`, `45`). The crate follows the specification, not the reference, on both.
4. The specification's request check lists (method, origin, request origin, marker, cookie/bearer, now); the reference also reads the cookie when `Sec-Fetch-Mode: navigate` (`11`), so that field was added.
5. `getLoginTokenFromCredentials` does not set a cookie and `getAuthTokensFromLoginToken` does; the specification's "consumed in the same transaction that creates the session" matches that.
