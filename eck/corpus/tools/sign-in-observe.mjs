// WP-065a stage 1a: observes the reference's sign-in exchange and writes each case under
// `eck/contract/v2.59.3/sign-in/` with every secret replaced by a mark that keeps its shape (see `sign-in-lib.mjs`).
//
//   node eck/corpus/tools/sign-in-observe.mjs --phase main  [--key-file <api key file>]
//   node eck/corpus/tools/sign-in-observe.mjs --phase long
//
// `main`: the good path, the refusals, renewal, sign-out, API keys (a second key is created with a session, used, revoked).
// `long`: a session left idle - does `lastActiveAt` move, does `expiresAt`; a login token used after its stated expiry; an
// access token used after its own. It runs about 32 minutes at a handful of requests.
//
// The reference is asked at 127.0.0.1:3411 only, at most 10 requests a minute per phase; failed sign-ins are at most
// ten in total and at least 21 s apart. Every session the script opens it signs out at the end. The API key of the file
// is read here and never printed or written; it is only asked one read. Nothing on the reference is changed except
// sessions and the one extra API key, which is revoked.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { DEMO_EMAIL, DEMO_PASSWORD, ECK, sleep, CONTRACT_DIR } from './lib.mjs';
import { ORIGIN, Q, absorb, cookieHeader, failedSignIns, gql, jwtParts, mark, record, send, sessionHeaders, setOutDir } from './sign-in-lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const phase = opt('phase', '');
const keyFile = opt('key-file', '');
const OUT = path.join(CONTRACT_DIR, 'sign-in');
setOutDir(OUT);
const OTHER_ORIGIN = 'http://other.localhost:3410';
const FOREIGN_ORIGIN = 'http://evil.example';

const summary = { phase, started: new Date().toISOString(), lifetimes: {}, sessionsOpened: 0, sessionsClosed: 0, notes: [] };
const live = []; // { label, jar } sessions to sign out at the end
const errorOf = (r) => r.body?.errors?.[0] ?? null;

/** The two sign-in steps as the frontend sends them. Returns the pieces for the callers. */
const login = async (id, { email = DEMO_EMAIL, password = DEMO_PASSWORD, origin = ORIGIN, failed = false, title = 'login token' } = {}) => {
  const r = await gql('/metadata', Q.login, { email, password, origin }, { origin: ORIGIN, 'x-twenty-session-cookie': '1' }, { expectFailedSignIn: failed, operationName: 'GetLoginTokenFromCredentials' });
  record(id, title, r);
  const lt = r.body?.data?.getLoginTokenFromCredentials?.loginToken;
  return { r, loginToken: lt?.token, expiresAt: lt?.expiresAt };
};
const exchange = async (id, jar, loginToken, { origin = ORIGIN, title = 'exchange', label = 'session' } = {}) => {
  const r = await gql('/metadata', Q.exchange, { loginToken, origin }, { origin: ORIGIN, 'x-twenty-session-cookie': '1', ...(Object.keys(jar).length ? { cookie: cookieHeader(jar) } : {}) }, { operationName: 'getAuthTokensFromLoginToken' });
  record(id, title, r);
  const pair = r.body?.data?.getAuthTokensFromLoginToken?.tokens;
  if (pair) { absorb(jar, r); summary.sessionsOpened += 1; live.push({ label, jar }); }
  return { r, access: pair?.accessOrWorkspaceAgnosticToken?.token, refresh: pair?.refreshToken?.token, pair };
};
const seconds = (r, iso) => (new Date(iso).getTime() - new Date(r.date).getTime()) / 1000;
const me = (jar, extra = {}, route = '/metadata') => gql(route, Q.me, {}, sessionHeaders(jar, extra), { operationName: 'GetCurrentUser' });
const signOutAll = async () => {
  for (const s of live.splice(0)) {
    try {
      if (!s.jar || !Object.keys(s.jar).length) continue;
      const r = await gql('/metadata', Q.signOut, {}, sessionHeaders(s.jar), { operationName: 'SignOut' });
      if (r.body?.data?.signOut === true) summary.sessionsClosed += 1;
    } catch (e) { summary.notes.push(`sign-out of ${s.label} failed: ${e.message}`); }
  }
};

const mainPhase = async () => {
  const jar1 = {};
  // -- 1. the good path ----------------------------------------------------------------------------------------------
  record('01-public-workspace-data', 'step 1: the sign-in page asks which workspace this origin is (no credential)',
    await gql('/metadata', Q.publicWorkspace, { origin: ORIGIN }, { origin: ORIGIN, 'x-twenty-session-cookie': '1' }, { operationName: 'GetPublicWorkspaceDataByDomain' }));
  record('02-check-user-exists-known', 'step 2: CheckUserExists, a seeded member',
    await gql('/metadata', Q.checkUser, { email: DEMO_EMAIL }, { origin: ORIGIN, 'x-twenty-session-cookie': '1' }, { operationName: 'CheckUserExists' }));
  record('03-check-user-exists-unknown', 'CheckUserExists, an e-mail that is not a member: tells existence apart',
    await gql('/metadata', Q.checkUser, { email: 'nobody.wp065a@apple.dev' }, { origin: ORIGIN, 'x-twenty-session-cookie': '1' }, { operationName: 'CheckUserExists' }));
  const l1 = await login('04-login-token', { title: 'step 3: GetLoginTokenFromCredentials (the password is checked here)' });
  summary.lifetimes.loginToken = { expiresInSeconds: l1.expiresAt ? seconds(l1.r, l1.expiresAt) : null, setCookies: l1.r.setCookies.map((c) => c.name) };
  const ex1 = await exchange('05-exchange', jar1, l1.loginToken, { title: 'step 4: getAuthTokensFromLoginToken (session created, cookie set)', label: 'S1' });
  summary.lifetimes.access = ex1.pair ? seconds(ex1.r, ex1.pair.accessOrWorkspaceAgnosticToken.expiresAt) : null;
  summary.lifetimes.refresh = ex1.pair ? seconds(ex1.r, ex1.pair.refreshToken.expiresAt) : null;
  summary.lifetimes.accessJwt = jwtParts(ex1.access) ? { expMinusIat: jwtParts(ex1.access).claims.exp - jwtParts(ex1.access).claims.iat } : null;
  summary.lifetimes.refreshJwt = jwtParts(ex1.refresh) ? { expMinusIat: jwtParts(ex1.refresh).claims.exp - jwtParts(ex1.refresh).claims.iat } : null;
  summary.lifetimes.loginJwt = jwtParts(l1.loginToken) ? { expMinusIat: jwtParts(l1.loginToken).claims.exp - jwtParts(l1.loginToken).claims.iat } : null;
  if (!ex1.access) throw new Error('no session: the good path failed');
  const sess1 = await me(jar1);
  record('06-current-user-by-cookie', 'step 5: an ordinary request - cookie, the marker header, the origin; no authorization header', sess1);
  const list1 = await gql('/metadata', Q.sessions, {}, sessionHeaders(jar1), { operationName: 'CurrentUserSessions' });
  record('07-current-user-sessions-first', 'CurrentUserSessions right after the exchange and one request', list1);
  summary.sessionsFirst = list1.body?.data?.currentUserSessions?.map((s) => ({ isCurrent: s.isCurrent, createdAt: s.createdAt, lastActiveAt: s.lastActiveAt, expiresAt: s.expiresAt })) ?? null;
  record('08-bearer-access-token-only', 'the access token as a Bearer, no cookie, no marker header',
    await gql('/metadata', Q.me, {}, { authorization: `Bearer ${ex1.access}`, origin: ORIGIN }, { operationName: 'GetCurrentUser' }));
  record('09-bearer-and-cookie', 'a Bearer and the cookie together',
    await gql('/metadata', Q.me, {}, sessionHeaders(jar1, { authorization: `Bearer ${ex1.access}` }), { operationName: 'GetCurrentUser' }));
  record('10-cookie-without-marker', 'the cookie, a POST, no marker header, the right origin',
    await gql('/metadata', Q.me, {}, { cookie: cookieHeader(jar1), origin: ORIGIN }, { operationName: 'GetCurrentUser' }));
  record('11-cookie-without-marker-navigate', 'the cookie, no marker header, Sec-Fetch-Mode: navigate',
    await gql('/metadata', Q.me, {}, { cookie: cookieHeader(jar1), origin: ORIGIN, 'sec-fetch-mode': 'navigate' }, { operationName: 'GetCurrentUser' }));
  record('12-post-foreign-origin', 'a POST with the cookie and the marker, a foreign Origin',
    await me(jar1, { origin: FOREIGN_ORIGIN }));
  const noOrigin = sessionHeaders(jar1); delete noOrigin.origin;
  record('13-post-no-origin', 'a POST with the cookie and the marker, no Origin header',
    await gql('/metadata', Q.me, {}, noOrigin, { operationName: 'GetCurrentUser' }));
  record('14-post-origin-upper-case', 'a POST with the cookie and the marker, the right Origin in capitals',
    await me(jar1, { origin: ORIGIN.toUpperCase() }));
  record('15-post-origin-null', 'a POST with the cookie and the marker, Origin: null',
    await me(jar1, { origin: 'null' }));
  record('16-post-foreign-origin-bearer', 'a POST with a Bearer and a foreign Origin (no cookie)',
    await gql('/metadata', Q.me, {}, { authorization: `Bearer ${ex1.access}`, origin: FOREIGN_ORIGIN }, { operationName: 'GetCurrentUser' }));
  record('17-get-foreign-origin', 'a GET with the cookie, the marker and a foreign Origin',
    await send({ method: 'GET', route: `/metadata?query=${encodeURIComponent(Q.me)}`, headers: sessionHeaders(jar1, { origin: FOREIGN_ORIGIN }) }));
  const sessName = Object.keys(jar1)[0];
  record('18-session-token-as-bearer', 'the session cookie value presented as a Bearer',
    await gql('/metadata', Q.me, {}, { authorization: `Bearer ${jar1[sessName]}`, origin: ORIGIN }, { operationName: 'GetCurrentUser' }));
  record('19-host-prefixed-cookie-name', 'the same session value under the name __Host-twenty-session',
    await gql('/metadata', Q.me, {}, { cookie: `__Host-twenty-session=${jar1[sessName]}`, 'x-twenty-session-cookie': '1', origin: ORIGIN }, { operationName: 'GetCurrentUser' }));
  record('20-cookie-malformed', 'a cookie whose value is not a session token (no sess_ prefix)',
    await gql('/metadata', Q.me, {}, { cookie: `${sessName}=not-a-session-token-wp065a`, 'x-twenty-session-cookie': '1', origin: ORIGIN }, { operationName: 'GetCurrentUser' }));
  const fake = `sess_${Buffer.from(Array.from({ length: 32 }, (_, i) => (i * 37 + 11) % 256)).toString('base64url')}`;
  record('21-cookie-unknown-session', 'a well-formed session token that no session has',
    await gql('/metadata', Q.me, {}, { cookie: `${sessName}=${fake}`, 'x-twenty-session-cookie': '1', origin: ORIGIN }, { operationName: 'GetCurrentUser' }));
  record('22-no-credential', 'no cookie, no authorization',
    await gql('/metadata', Q.me, {}, { origin: ORIGIN, 'x-twenty-session-cookie': '1' }, { operationName: 'GetCurrentUser' }));
  record('23-graphql-by-cookie', 'the records endpoint (/graphql) by the cookie',
    await gql('/graphql', Q.people, {}, sessionHeaders(jar1), { operationName: 'People' }));

  // -- 2. the refusals of the exchange ---------------------------------------------------------------------------
  const again = await exchange('24-login-token-second-use', {}, l1.loginToken, { title: 'the same login token exchanged a second time', label: 'S-unexpected-1' });
  const wrong = await login('25-wrong-password', { password: 'wrong-password-wp065a', failed: true, title: 'wrong password (failed sign-in 1)' });
  const unknown = await login('26-unknown-email', { email: 'nobody.wp065a@apple.dev', password: 'wrong-password-wp065a', failed: true, title: 'unknown e-mail (failed sign-in 2)' });
  summary.refusal = { secondUse: !!again.access, wrong: errorOf(wrong.r)?.message, unknown: errorOf(unknown.r)?.message };
  const l2 = await login('27-login-token-for-origin-test', { title: 'a login token issued for the right origin (used with another one next)' });
  const bad2 = await exchange('28-exchange-other-origin', {}, l2.loginToken, { origin: OTHER_ORIGIN, title: 'that login token exchanged with another origin', label: 'S-unexpected-2' });
  const good2 = await exchange('29-exchange-after-origin-refusal', {}, l2.loginToken, { title: 'the same login token exchanged with the right origin after that refusal', label: 'S-origin-retry' });
  summary.originTest = { otherOriginAccepted: !!bad2.access, retryAfterRefusalAccepted: !!good2.access };
  await login('30-login-unknown-origin', { origin: OTHER_ORIGIN, failed: true, title: 'right credentials, an origin that is no workspace of the server (failed sign-in 3)' });

  // -- 3. renewal ---------------------------------------------------------------------------------------------------
  const jarR = {};
  const lr = await login('31-login-token-for-renewal', { title: 'login token for the renewal session' });
  const exR = await exchange('32-exchange-for-renewal', jarR, lr.loginToken, { title: 'exchange for the renewal session', label: 'S-renew' });
  const renew = await gql('/metadata', Q.renew, { appToken: exR.refresh }, { origin: ORIGIN, 'x-twenty-session-cookie': '1' }, { operationName: 'RenewToken' });
  record('33-renew-token', 'renewToken with the refresh token, no cookie, no authorization', renew);
  absorb(jarR, renew);
  const renewed = renew.body?.data?.renewToken?.tokens;
  record('34-renew-token-old-refresh-again', 'renewToken with the same (old) refresh token a second time, within the reuse grace',
    await gql('/metadata', Q.renew, { appToken: exR.refresh }, { origin: ORIGIN, 'x-twenty-session-cookie': '1' }, { operationName: 'RenewToken' }));
  record('35-renew-token-with-access-token', 'renewToken given an ACCESS token instead of a refresh token',
    await gql('/metadata', Q.renew, { appToken: exR.access }, { origin: ORIGIN, 'x-twenty-session-cookie': '1' }, { operationName: 'RenewToken' }));
  record('36-sessions-after-renew', 'CurrentUserSessions of the renewal session after renewToken',
    await gql('/metadata', Q.sessions, {}, sessionHeaders(jarR), { operationName: 'CurrentUserSessions' }));
  summary.renew = { gotPair: !!renewed, setCookies: renew.setCookies.map((c) => c.name), newRefreshEqualsOld: renewed?.refreshToken?.token === exR.refresh };

  // -- 4. sign-out: two sessions, one signed out -----------------------------------------------------------------------
  const jarA = {}; const jarB = {};
  const la = await login('37-login-token-A', { title: 'login token for session A' });
  const exA = await exchange('38-exchange-A', jarA, la.loginToken, { title: 'session A', label: 'S-A' });
  const lb = await login('39-login-token-B', { title: 'login token for session B' });
  const exB = await exchange('40-exchange-B', jarB, lb.loginToken, { title: 'session B (the same user, a second session)', label: 'S-B' });
  record('41-sessions-two-open', 'CurrentUserSessions as A while A and B (and the earlier sessions) are open',
    await gql('/metadata', Q.sessions, {}, sessionHeaders(jarA), { operationName: 'CurrentUserSessions' }));
  const out = await gql('/metadata', Q.signOut, {}, sessionHeaders(jarA), { operationName: 'SignOut' });
  record('42-sign-out-by-cookie', 'signOut as the frontend sends it: the cookie, no refresh token argument', out);
  const oldCookieA = { ...jarA };
  absorb(jarA, out);
  if (out.body?.data?.signOut === true) summary.sessionsClosed += 1;
  summary.signOut = { answer: out.body?.data?.signOut, setCookies: out.setCookies.map((c) => ({ name: c.name, attributes: c.attributes })) };
  record('43-cookie-after-sign-out', 'the old cookie of A after A signed out', await me(oldCookieA));
  record('44-bearer-after-sign-out', 'the old access token of A as a Bearer after A signed out',
    await gql('/metadata', Q.me, {}, { authorization: `Bearer ${exA.access}`, origin: ORIGIN }, { operationName: 'GetCurrentUser' }));
  record('45-renew-after-sign-out', 'renewToken with the refresh token of A after A signed out',
    await gql('/metadata', Q.renew, { appToken: exA.refresh }, { origin: ORIGIN, 'x-twenty-session-cookie': '1' }, { operationName: 'RenewToken' }));
  record('46-sign-out-twice', 'signOut again with the dead cookie', await gql('/metadata', Q.signOut, {}, sessionHeaders(oldCookieA), { operationName: 'SignOut' }));
  record('47-other-session-after-sign-out', 'session B after A signed out (is sign-out per session?)', await me(jarB));
  const outB = await gql('/metadata', Q.signOut, { refreshToken: exB.refresh }, sessionHeaders(jarB), { operationName: 'SignOut' });
  record('48-sign-out-with-refresh-token', 'signOut of B with its refresh token as the argument and the cookie', outB);
  absorb(jarB, outB);
  if (outB.body?.data?.signOut === true) summary.sessionsClosed += 1;
  record('49-bearer-after-sign-out-B', 'the old access token of B as a Bearer after B signed out',
    await gql('/metadata', Q.me, {}, { authorization: `Bearer ${exB.access}`, origin: ORIGIN }, { operationName: 'GetCurrentUser' }));

  // -- 5. API keys -------------------------------------------------------------------------------------------------
  await apiKeyPhase();
  summary.failedSignIns = failedSignIns.count;
  await signOutAll();
};

const roleOrdinary = (roles) => {
  const ok = roles.filter((r) => r.canBeAssignedToApiKeys);
  return ok.find((r) => r.canReadAllObjectRecords && !r.canUpdateAllSettings) ?? ok.find((r) => !r.canUpdateAllSettings) ?? ok[0] ?? null;
};

const apiKeyPhase = async () => {
  const jar = {};
  const l = await login('50-login-token-api-keys', { title: 'login token for the API-key session' });
  const ex = await exchange('51-exchange-api-keys', jar, l.loginToken, { title: 'the demo session that creates the second API key', label: 'S-key' });
  if (!ex.access) throw new Error('no session for the API-key phase');
  const roles = await gql('/metadata', 'query GetRoles { getRoles { id label canUpdateAllSettings canBeAssignedToApiKeys canReadAllObjectRecords } }', {}, sessionHeaders(jar), { operationName: 'GetRoles' });
  record('52-get-roles', 'getRoles, to choose the role of the second key', roles);
  const list = roles.body?.data?.getRoles ?? [];
  const role = list.length ? roleOrdinary(list) : null;
  const expiresAt = new Date(Date.now() + 24 * 3600 * 1000).toISOString();
  const created = role
    ? await gql('/metadata', 'mutation CreateApiKey($input: CreateApiKeyInput!) { createApiKey(input: $input) { id name expiresAt revokedAt role { id label } } }', { input: { name: 'wp065a-observe', expiresAt, roleId: role.id } }, sessionHeaders(jar), { operationName: 'CreateApiKey' })
    : null;
  if (created) record('53-create-api-key', 'createApiKey with the demo session', created);
  const keyId = created?.body?.data?.createApiKey?.id;
  if (!keyId) { summary.notes.push('no API key could be created with the demo session'); return; }
  try {
    const short = new Date(Date.now() + 100 * 1000).toISOString();
    const gen = await gql('/metadata', 'mutation GenerateApiKeyToken($apiKeyId: UUID!, $expiresAt: String!) { generateApiKeyToken(apiKeyId: $apiKeyId, expiresAt: $expiresAt) { token } }', { apiKeyId: keyId, expiresAt: short }, sessionHeaders(jar), { operationName: 'GenerateApiKeyToken' });
    record('54-generate-api-key-token', 'generateApiKeyToken for the key, a token that lives 100 s', gen);
    const K = gen.body?.data?.generateApiKeyToken?.token;
    if (!K) throw new Error('no key token');
    const parts = K.split('.');
    const flip = (s) => (s.endsWith('A') ? `${s.slice(0, -1)}B` : `${s.slice(0, -1)}A`);
    const tampered = [parts[0], parts[1], flip(parts[2])].join('.');
    const none = [Buffer.from(JSON.stringify({ alg: 'none', typ: 'JWT' })).toString('base64url'), parts[1], ''].join('.');
    record('55-key-works-on-graphql', 'the key as a Bearer on /graphql', await gql('/graphql', Q.people, {}, { authorization: `Bearer ${K}`, origin: ORIGIN }, { operationName: 'People' }));
    record('56-key-on-metadata', 'the key as a Bearer on /metadata (currentUser)', await gql('/metadata', Q.me, {}, { authorization: `Bearer ${K}`, origin: ORIGIN }, { operationName: 'GetCurrentUser' }));
    record('57-key-no-origin', 'the key as a Bearer, no Origin header at all',
      await gql('/graphql', Q.people, {}, { authorization: `Bearer ${K}` }, { operationName: 'People' }));
    record('58-key-on-rest', 'the key as a Bearer on the REST API (GET /rest/people?limit=1)',
      await send({ method: 'GET', route: '/rest/people?limit=1', headers: { authorization: `Bearer ${K}` } }));
    record('59-key-wrong-signature', 'the key with the last character of its signature changed',
      await gql('/graphql', Q.people, {}, { authorization: `Bearer ${tampered}`, origin: ORIGIN }, { operationName: 'People' }));
    record('60-key-garbage', 'a Bearer that is not a JWT at all',
      await gql('/graphql', Q.people, {}, { authorization: 'Bearer not-a-token-wp065a', origin: ORIGIN }, { operationName: 'People' }));
    record('61-key-alg-none', 'the key\'s header and claims re-signed with alg none (empty signature)',
      await gql('/graphql', Q.people, {}, { authorization: `Bearer ${none}`, origin: ORIGIN }, { operationName: 'People' }));
    record('62-key-session-token-as-key', 'a session token (sess_...) as the Bearer on /graphql',
      await gql('/graphql', Q.people, {}, { authorization: `Bearer ${jar[Object.keys(jar)[0]]}`, origin: ORIGIN }, { operationName: 'People' }));
    if (keyFile) {
      const refKey = fs.readFileSync(keyFile, 'utf8').trim();
      mark(refKey, 'token');
      const j = jwtParts(refKey);
      summary.referenceKey = j ? { header: { alg: j.header.alg, typ: j.header.typ, hasKid: 'kid' in j.header }, claimNames: Object.keys(j.claims) } : { shape: 'not a JWT' };
      record('63-reference-key-reads', 'the reference\'s own API key (from its file) as a Bearer: one read of /graphql',
        await gql('/graphql', Q.people, {}, { authorization: `Bearer ${refKey}`, origin: ORIGIN }, { operationName: 'People' }));
    }
    const long = new Date(Date.now() + 3600 * 1000).toISOString();
    const gen2 = await gql('/metadata', 'mutation GenerateApiKeyToken($apiKeyId: UUID!, $expiresAt: String!) { generateApiKeyToken(apiKeyId: $apiKeyId, expiresAt: $expiresAt) { token } }', { apiKeyId: keyId, expiresAt: long }, sessionHeaders(jar), { operationName: 'GenerateApiKeyToken' });
    const K2 = gen2.body?.data?.generateApiKeyToken?.token;
    // the first token must run out: wait until 100 s after it was issued
    const waitMs = new Date(short).getTime() - Date.now() + 6000;
    if (waitMs > 0) await sleep(waitMs);
    record('64-key-token-expired', 'the 100 s token after its expiry (the key itself is still valid)',
      await gql('/graphql', Q.people, {}, { authorization: `Bearer ${K}`, origin: ORIGIN }, { operationName: 'People' }));
    record('65-second-token-still-works', 'a second token of the same key before the key is revoked',
      await gql('/graphql', Q.people, {}, { authorization: `Bearer ${K2}`, origin: ORIGIN }, { operationName: 'People' }));
    const rev = await gql('/metadata', 'mutation RevokeApiKey($input: RevokeApiKeyInput!) { revokeApiKey(input: $input) { id revokedAt } }', { input: { id: keyId } }, sessionHeaders(jar), { operationName: 'RevokeApiKey' });
    record('66-revoke-api-key', 'revokeApiKey with the demo session', rev);
    summary.keyRevoked = !!rev.body?.data?.revokeApiKey?.revokedAt;
    record('67-revoked-key-token', 'the second token after its key was revoked',
      await gql('/graphql', Q.people, {}, { authorization: `Bearer ${K2}`, origin: ORIGIN }, { operationName: 'People' }));
    record('68-revoked-key-token-rest', 'the same revoked-key token on the REST API',
      await send({ method: 'GET', route: '/rest/people?limit=1', headers: { authorization: `Bearer ${K2}` } }));
  } finally {
    // belt and braces: the key must not stay live whatever happened above
    try {
      const r = await gql('/metadata', 'mutation RevokeApiKey($input: RevokeApiKeyInput!) { revokeApiKey(input: $input) { id revokedAt } }', { input: { id: keyId } }, sessionHeaders(jar), { operationName: 'RevokeApiKey' });
      summary.keyRevokedFinally = !!r.body?.data?.revokeApiKey?.revokedAt;
    } catch (e) { summary.notes.push(`final revoke failed: ${e.message}`); }
  }
};

// `rest`: what the first `main` run could not do (its two queries had no operation name): the records endpoint by the cookie,
// the API-key cases, and the sessions that `renewToken` created (it opens a new session on every call) revoked by id.
const LEFT_BY_RENEW = (process.env.OBSERVE_REVOKE_SESSIONS ?? '').split(',').filter(Boolean);
const restPhase = async () => {
  const jar = {};
  const l = await login('23a-login-token-for-records', { title: 'login token for the records-endpoint case' });
  const ex = await exchange('23b-exchange-for-records', jar, l.loginToken, { title: 'the session that asks /graphql by the cookie', label: 'S-records' });
  if (!ex.access) throw new Error('no session');
  record('23-graphql-by-cookie', 'the records endpoint (/graphql) by the cookie',
    await gql('/graphql', Q.people, {}, sessionHeaders(jar), { operationName: 'People' }));
  await apiKeyPhase();
  let n = 0;
  for (const id of LEFT_BY_RENEW) {
    const r = await gql('/metadata', 'mutation RevokeUserSession($userSessionId: UUID!) { revokeUserSession(userSessionId: $userSessionId) }', { userSessionId: id }, sessionHeaders(jar), { operationName: 'RevokeUserSession' });
    if (n === 0) record('69-revoke-user-session', 'revokeUserSession by id, from another session of the same user', r);
    if (r.body?.data?.revokeUserSession === true) summary.revokedByIdAfterRenew = (summary.revokedByIdAfterRenew ?? 0) + 1;
    n += 1;
  }
  summary.failedSignIns = failedSignIns.count;
  await signOutAll();
};

// `tamper`: case 59 of `rest` changed only the last character of an ES256 signature (86 characters = 516 bits for 512 bits of
// signature, so the last character's low bits are padding and the decoded signature did not change). Here a character in the
// middle of the signature and one in the claims are changed, on the reference's own key (in memory only; the key is not touched).
const tamperPhase = async () => {
  if (!keyFile) throw new Error('--key-file is needed');
  const refKey = fs.readFileSync(keyFile, 'utf8').trim();
  mark(refKey, 'token');
  const [h, c, sg] = refKey.split('.');
  const swap = (str, i) => `${str.slice(0, i)}${str[i] === 'A' ? 'B' : 'A'}${str.slice(i + 1)}`;
  record('59b-key-wrong-signature-middle', 'the reference key with one character in the middle of its signature changed',
    await gql('/graphql', Q.people, {}, { authorization: `Bearer ${[h, c, swap(sg, 20)].join('.')}`, origin: ORIGIN }, { operationName: 'People' }));
  record('59c-key-changed-claims', 'the reference key with one character of its claims changed (the signature as it was)',
    await gql('/graphql', Q.people, {}, { authorization: `Bearer ${[h, swap(c, 20), sg].join('.')}`, origin: ORIGIN }, { operationName: 'People' }));
};

// `extra`: two refusals of the exchange that the other phases did not ask: a login token that is not one, and an ACCESS token
// offered as a login token.
const extraPhase = async () => {
  const jar = {};
  const l = await login('80-login-token-for-extra', { title: 'login token for the extra session' });
  const ex = await exchange('81-exchange-for-extra', jar, l.loginToken, { title: 'the session whose access token is offered as a login token', label: 'S-extra' });
  if (!ex.access) throw new Error('no session');
  const g = await exchange('82-exchange-garbage-login-token', {}, 'not-a-login-token-wp065a', { title: 'a login token that is not a token', label: 'S-unexpected-g' });
  const a = await exchange('83-exchange-access-token-as-login-token', {}, ex.access, { title: 'an access token offered as a login token', label: 'S-unexpected-a' });
  summary.extra = { garbageAccepted: !!g.access, accessAsLoginAccepted: !!a.access };
  await signOutAll();
};

const longPhase = async () => {
  const jar = {};
  const l = await login('70-long-login-token', { title: 'login token of the idle session' });
  const ex = await exchange('71-long-exchange', jar, l.loginToken, { title: 'the idle session', label: 'S-long' });
  if (!ex.access) throw new Error('no session');
  const t0 = Date.now();
  const sess0 = await gql('/metadata', Q.sessions, {}, sessionHeaders(jar), { operationName: 'CurrentUserSessions' });
  record('72-long-sessions-t0', 'CurrentUserSessions at once after the exchange', sess0);
  const l3 = await login('73-long-login-token-held', { title: 'a login token issued now and exchanged after its stated lifetime' });
  const expiryAt = new Date(l3.expiresAt).getTime();
  summary.lifetimes.heldLoginTokenExpiresInSeconds = seconds(l3.r, l3.expiresAt);
  const at = async (ms) => { const w = t0 + ms - Date.now(); if (w > 0) await sleep(w); };
  const snap = async (id, title) => {
    const m = await me(jar);
    record(`${id}-request`, `${title}: a request (GetCurrentUser)`, m);
    const s = await gql('/metadata', Q.sessions, {}, sessionHeaders(jar), { operationName: 'CurrentUserSessions' });
    record(`${id}-sessions`, `${title}: CurrentUserSessions`, s);
    return s.body?.data?.currentUserSessions?.find((x) => x.isCurrent) ?? null;
  };
  summary.session = { t0: sess0.body?.data?.currentUserSessions?.find((x) => x.isCurrent) ?? null };
  await at(2 * 60 * 1000);
  summary.session.t2min = await snap('74-long-2min', 'after 2 minutes');
  await at(5 * 60 * 1000 + 15 * 1000);
  summary.session.t5min = await snap('75-long-5min', 'after 5 minutes 15 seconds');
  await at(10 * 60 * 1000 + 30 * 1000);
  summary.session.t10min = await snap('76-long-10min', 'after 10 minutes 30 seconds');
  // the login token, after its stated expiry
  const waitExpiry = expiryAt + 30 * 1000 - Date.now();
  if (waitExpiry > 0) await sleep(waitExpiry);
  const late = await exchange('77-login-token-expired', {}, l3.loginToken, { title: 'the held login token exchanged 30 s after its stated expiry', label: 'S-unexpected-late' });
  summary.lateExchangeAccepted = !!late.access;
  // the access token, after its own expiry (the session is still alive)
  const accessExpires = new Date(ex.pair.accessOrWorkspaceAgnosticToken.expiresAt).getTime();
  const waitAccess = accessExpires + 30 * 1000 - Date.now();
  if (waitAccess > 0) await sleep(waitAccess);
  record('78-access-token-expired-bearer', 'the access token as a Bearer 30 s after its stated expiry',
    await gql('/metadata', Q.me, {}, { authorization: `Bearer ${ex.access}`, origin: ORIGIN }, { operationName: 'GetCurrentUser' }));
  summary.session.afterAccessExpiry = await snap('79-long-after-access-expiry', 'after the access token expired (cookie session)');
  await signOutAll();
};

try {
  if (phase === 'main') await mainPhase();
  else if (phase === 'long') await longPhase();
  else if (phase === 'rest') await restPhase();
  else if (phase === 'tamper') await tamperPhase();
  else if (phase === 'extra') await extraPhase();
  else throw new Error('usage: sign-in-observe.mjs --phase main|long|rest [--key-file <file>]');
} catch (e) {
  summary.error = e.message;
  console.error(`stopped: ${e.message}`);
} finally {
  try { await signOutAll(); } catch (e) { summary.notes.push(`final sign-out failed: ${e.message}`); }
  summary.finished = new Date().toISOString();
  summary.failedSignIns = failedSignIns.count;
  summary.sessionsLeftBehind = summary.sessionsOpened - summary.sessionsClosed;
  fs.writeFileSync(path.join(OUT, `summary-${phase}.json`), `${JSON.stringify(summary, null, 2)}\n`);
  console.log(`done: phase ${phase}; sessions opened ${summary.sessionsOpened}, signed out ${summary.sessionsClosed}; failed sign-ins ${failedSignIns.count}${summary.error ? `; ERROR ${summary.error}` : ''}`);
}
