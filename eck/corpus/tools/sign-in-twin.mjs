// WP-065b: the twin run of the sign-in exchange. The same case is sent to the reference (A) and to our gateway
// (B, native identity on) and the two answers are compared after redaction: status, content type, the cookies (names
// and attributes, never values), and the body as text with its key order - tokens, ids, instants and addresses
// replaced by marks that keep their kind (an instant keeps how many minutes ahead it is). The cases are those of
// `docs/upstream/12-sign-in-observed.md`, each named by its recorded case; the verdict of a case is `equal`,
// `by design` (it differs, and the case says why: a decision of the WP-065 review), `by name` (ours refused it as `eck_unsupported`), or `DIFFERENT`.
//
//   node eck/corpus/tools/sign-in-twin.mjs --phase main [--a http://127.0.0.1:3411] [--b http://127.0.0.1:3460]
//        [--key-file <the reference's API key>] [--b-key-file <our API key>] [--scratch <dir>] [--report <file.json>]
//   node eck/corpus/tools/sign-in-twin.mjs --phase late --scratch <dir>     (at least 15.5 minutes after `main`: the login token that was held)
//   node eck/corpus/tools/sign-in-twin.mjs --phase throttle                 (B only: the sign-in throttle)
//
// Limits kept (the reference is shared): at most 30 requests a minute to A, at most TEN failed sign-ins to A in all
// (counted across phases in the scratch directory), at least 21 s apart. Every session this opens at A it signs out
// again. Secrets are never printed or written to the repository: the held tokens of the `late` phase and nothing else go
// to the scratch directory, which the caller deletes.
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { DEMO_EMAIL, DEMO_PASSWORD, sleep, REFERENCE_HOST, REFERENCE_URL } from './lib.mjs';
import { closeSessions, cookieOf, notApplicable, openSession, sidesWithoutRefresh, summaryLine, verdictOf } from './sign-in-twin-lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const PHASE = opt('phase', 'main');
const A_URL = new URL(opt('a', REFERENCE_URL));
const B_URL = new URL(opt('b', 'http://127.0.0.1:3460'));
const SCRATCH = opt('scratch', '');
const REPORT = opt('report', '');
const A_KEY = opt('key-file', '') ? fs.readFileSync(opt('key-file', ''), 'utf8').trim() : '';
const B_KEY = opt('b-key-file', '') ? fs.readFileSync(opt('b-key-file', ''), 'utf8').trim() : '';

// the default reference is reached through a tunnel on another port than the one it was told
const A_HOST = process.env.ECK_REFERENCE_HOST ? REFERENCE_HOST : 'localhost:3410';
const SIDES = {
  A: { name: 'A', url: A_URL, host: A_HOST, origin: `http://${A_HOST}`, paced: true },
  B: { name: 'B', url: B_URL, host: B_URL.host, origin: `http://${B_URL.host}`, paced: false },
};
const OTHER_ORIGIN = { A: `http://other.${A_HOST}`, B: `http://other.localhost:${B_URL.port}` };
const FAKE_SESSION = `sess_${'A'.repeat(43)}`;

// ---- the budget of A -------------------------------------------------------------------------------------------------
const budgetFile = SCRATCH ? path.join(SCRATCH, 'failed-sign-ins.json') : '';
const failed = { count: 0, last: 0 };
if (budgetFile && fs.existsSync(budgetFile)) Object.assign(failed, JSON.parse(fs.readFileSync(budgetFile, 'utf8')));
const MAX_FAILED = 10;
let lastA = 0;
const paceA = async () => { const wait = lastA + 2500 - Date.now(); if (wait > 0) await sleep(wait); lastA = Date.now(); };

/** One raw request. `failedSignIn`: this is a sign-in expected to fail, counted against A's budget of ten. */
const send = async (side, { method = 'POST', route, headers = {}, body, failedSignIn = false, noOrigin = false }) => {
  if (side.paced) {
    if (failedSignIn) {
      if (failed.count >= MAX_FAILED) throw new Error('the budget of failed sign-ins is spent');
      const wait = failed.last + 21000 - Date.now();
      if (wait > 0) await sleep(wait);
      failed.count += 1; failed.last = Date.now();
      if (budgetFile) fs.writeFileSync(budgetFile, JSON.stringify(failed));
    }
    await paceA();
  }
  const payload = body === undefined ? undefined : JSON.stringify(body);
  const hdrs = {
    host: side.host,
    accept: 'application/graphql-response+json,application/json;q=0.9',
    'x-locale': 'en',
    ...(payload ? { 'content-type': 'application/json', 'content-length': Buffer.byteLength(payload) } : {}),
    ...(noOrigin ? {} : { origin: side.origin }),
    ...headers,
  };
  const sent = Date.now();
  return new Promise((resolve, reject) => {
    const req = http.request({ host: side.url.hostname, port: side.url.port, path: route, method, headers: hdrs, agent: false }, (res) => {
      const chunks = [];
      res.on('data', (c) => chunks.push(c));
      res.on('end', () => {
        const text = Buffer.concat(chunks).toString('utf8');
        let json; try { json = text === '' ? null : JSON.parse(text); } catch { json = { notJson: text.slice(0, 200) }; }
        resolve({ status: res.statusCode, headers: res.headers, json, sent, text });
      });
    });
    req.on('error', reject);
    req.end(payload);
  });
};

// ---- the operations ----------------------------------------------------------------------------------------------------
const Q = {
  publicWorkspace: 'query GetPublicWorkspaceDataByDomain($origin: String!) { getPublicWorkspaceDataByDomain(origin: $origin) { id logo displayName workspaceUrls { subdomainUrl customUrl } authProviders { sso { id name type status issuer } google magicLink password microsoft } authBypassProviders { google password microsoft } } }',
  checkUser: 'query CheckUserExists($email: String!) { checkUserExists(email: $email) { exists availableWorkspacesCount isEmailVerified } }',
  login: 'mutation GetLoginTokenFromCredentials($email: String!, $password: String!, $captchaToken: String, $origin: String!) { getLoginTokenFromCredentials(email: $email, password: $password, captchaToken: $captchaToken, origin: $origin) { loginToken { token expiresAt } } }',
  exchange: 'mutation getAuthTokensFromLoginToken($loginToken: String!, $origin: String!) { getAuthTokensFromLoginToken(loginToken: $loginToken, origin: $origin) { tokens { accessOrWorkspaceAgnosticToken { token expiresAt } refreshToken { token expiresAt } } } }',
  sessions: 'query CurrentUserSessions { currentUserSessions { id workspaceId authProvider isImpersonating userAgent ipAddress country region city createdAt lastActiveAt expiresAt isCurrent } }',
  signOut: 'mutation SignOut($refreshToken: String) { signOut(refreshToken: $refreshToken) }',
  renew: 'mutation RenewToken($appToken: String!) { renewToken(appToken: $appToken) { tokens { accessOrWorkspaceAgnosticToken { token expiresAt } refreshToken { token expiresAt } } } }',
  people: 'query People { people(first: 1) { totalCount } }',
  me: '{ currentUser { email } }',
  getCurrentUser: 'query GetCurrentUser { currentUser { id email } }',
};
const op = (name, query, variables = {}) => ({ operationName: name, query, variables });

const sessionHeaders = (side, cookieValue, extra = {}) => ({ cookie: `twenty-session=${cookieValue}`, 'x-twenty-session-cookie': '1', origin: side.origin, ...extra });

/** login + exchange; returns the session's secrets (in memory only). A session of A is on `openOnA` the moment it has a cookie. */
const signIn = async (side, { email = DEMO_EMAIL, password = DEMO_PASSWORD, origin = side.origin } = {}) => openSession({
  name: side.name,
  login: () => send(side, { route: '/metadata', body: op('GetLoginTokenFromCredentials', Q.login, { email, password, origin }), headers: { 'x-twenty-session-cookie': '1' } }),
  exchange: (loginToken) => send(side, { route: '/metadata', body: op('getAuthTokensFromLoginToken', Q.exchange, { loginToken, origin }), headers: { 'x-twenty-session-cookie': '1' } }),
  onOpen: side.paced ? (session) => openOnA.push(session) : undefined,
});

// ---- redaction and comparison --------------------------------------------------------------------------------------
const ISO = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/;
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const JWT = /^[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]*$/;
const kindOfToken = (s) => (/^sess_/.test(s) ? 'session' : /^lgn_/.test(s) ? 'login' : /^acc_/.test(s) ? 'access' : /^ref_/.test(s) ? 'refresh' : /^key_/.test(s) ? 'key' : JWT.test(s) ? 'jwt' : null);
/** Moves an instant to "minutes ahead of the request" so that two servers' clocks and TTLs compare. */
const minutesAhead = (iso, sent) => `<instant ${Math.round((Date.parse(iso) - sent) / 60000)} min>`;
const TOKENISH = new Set(['token', 'loginToken', 'refreshToken', 'accessToken']);
const redactValue = (key, v, sent, side) => {
  if (v === null || typeof v === 'boolean' || typeof v === 'number') return v;
  if (Array.isArray(v)) return v.map((x) => redactValue(key, x, sent, side));
  if (typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, redactValue(k, x, sent, side)]));
  if (typeof v === 'string') {
    if (key === 'expiresAt' || key === 'createdAt' || key === 'lastActiveAt') return ISO.test(v) ? (key === 'expiresAt' ? minutesAhead(v, sent) : '<instant>') : v;
    if (TOKENISH.has(key)) return '<token>';
    if (key === 'ipAddress') return '<address>';
    if (key === 'subdomainUrl') return '<url>';
    if (UUID.test(v)) return '<uuid>';
    if (ISO.test(v)) return '<instant>';
    if (side && v.includes(side.origin)) return v.split(side.origin).join('<origin>');
    return v;
  }
  return v;
};
const cookieShape = (line, sent) => {
  const [first, ...attrs] = line.split(';').map((s) => s.trim());
  const name = first.slice(0, first.indexOf('='));
  const value = first.slice(first.indexOf('=') + 1);
  const out = { name, value: value === '' ? '<empty>' : `<${kindOfToken(value) ?? 'value'}>` };
  for (const a of attrs) {
    const j = a.indexOf('=');
    const k = (j < 0 ? a : a.slice(0, j)).toLowerCase();
    const v = j < 0 ? true : a.slice(j + 1);
    out[k] = k === 'expires' ? (Date.parse(v) < sent ? 'epoch' : `+${Math.round((Date.parse(v) - sent) / 86400000)} days`) : v;
  }
  return out;
};
const normalise = (r, side) => ({
  status: r.status,
  'content-type': r.headers['content-type'] ?? null,
  cookies: [r.headers['set-cookie'] ?? []].flat().map((c) => cookieShape(c, r.sent)),
  body: r.json === null ? null : redactValue('', r.json, r.sent, side),
});
const originRule = (r) => ({ acao: r.headers['access-control-allow-origin'] ?? null, acac: r.headers['access-control-allow-credentials'] ?? null });
const text = (x) => JSON.stringify(x);
const firstDiff = (a, b, p = '') => {
  if (text(a) === text(b)) return null;
  if (a && b && typeof a === 'object' && typeof b === 'object' && Array.isArray(a) === Array.isArray(b)) {
    const keys = Array.isArray(a) ? [...Array(Math.max(a.length, b.length)).keys()] : [...new Set([...Object.keys(a), ...Object.keys(b)])];
    for (const k of keys) { const d = firstDiff(a[k], b[k], `${p}/${k}`); if (d) return d; }
    return { path: p || '/', a: 'key order', b: 'key order' };
  }
  return { path: p || '/', a: text(a)?.slice(0, 160), b: text(b)?.slice(0, 160) };
};

const results = [];
/** `byDesign`: why the two are expected to differ (a named decision), or '' when they must be equal. */
const compare = (id, title, ra, rb, { byDesign = '', note = '' } = {}) => {
  const a = normalise(ra, SIDES.A);
  const b = normalise(rb, SIDES.B);
  if (note === 'first-entry') {
    // a session list is compared by the sessions that are current in it: the reference's list is longer (it holds every session its user ever opened)
    for (const x of [a, b]) {
      const list = x.body?.data?.currentUserSessions;
      if (Array.isArray(list)) x.body.data.currentUserSessions = list.filter((e) => e.isCurrent === true);
    }
  }
  const d = firstDiff(a, b);
  const verdict = verdictOf({ different: d !== null, byDesign, ours: rb.json });
  results.push({ id, title, verdict, diff: d, byDesign, note, a: { status: ra.status, cookies: a.cookies.map((c) => c.name) }, b: { status: rb.status, cookies: b.cookies.map((c) => c.name) }, origin_rule: { A: originRule(ra), B: originRule(rb) } });
  console.log(`${verdict.padEnd(8)} ${id.padEnd(5)} ${title}${d ? `  [${d.path}: A ${d.a} | B ${d.b}]` : ''}${byDesign && d ? `  (${byDesign})` : ''}`);
};
/** The same request to A and to B (`make(side)` builds it, with the side's own origin, host and credentials). */
const twin = async (id, title, make, opts) => {
  const [ra, rb] = [await send(SIDES.A, await make(SIDES.A, 'A')), await send(SIDES.B, await make(SIDES.B, 'B'))];
  compare(id, title, ra, rb, opts);
  return [ra, rb];
};

const signedOut = new Set(); // sessions of A still open, to be signed out at the end
/** True when the exchange of both sides gave a refresh token; otherwise the case is reported "not applicable to this release". */
const needsRefreshToken = (id, title, sessions) => {
  const without = sidesWithoutRefresh(sessions);
  if (without.length === 0) return true;
  const result = notApplicable(id, title, `the exchange gave no refresh token on ${without.join(' and ')}`);
  results.push(result);
  console.log(`n/a      ${id.padEnd(5)} ${title}  [${result.note}]`);
  return false;
};
const openOnA = [];
const closeAll = () => closeSessions(openOnA, (session) => send(SIDES.A, { route: '/metadata', headers: sessionHeaders(SIDES.A, session.cookie), body: op('SignOut', Q.signOut) }));

// ---- the main phase ----------------------------------------------------------------------------------------------------------
const main = async () => {
  const S = { A: null, B: null }; // the sessions of the good path
  // 01 / 02 / 03: the public questions
  await twin('01', 'GetPublicWorkspaceDataByDomain', (s) => ({ route: '/metadata', headers: { 'x-twenty-session-cookie': '1' }, body: op('GetPublicWorkspaceDataByDomain', Q.publicWorkspace, { origin: s.origin }) }));
  await twin('02', 'CheckUserExists, a member', (s) => ({ route: '/metadata', headers: { 'x-twenty-session-cookie': '1' }, body: op('CheckUserExists', Q.checkUser, { email: DEMO_EMAIL }) }),
    { byDesign: 'the reference counts the two workspaces its server holds for this user (2); our store holds one (1): the importing key cannot see the other, and the answer is never made up' });
  await twin('03', 'CheckUserExists, no such member', (s) => ({ route: '/metadata', headers: { 'x-twenty-session-cookie': '1' }, body: op('CheckUserExists', Q.checkUser, { email: 'nobody.wp065b@apple.dev' }) }));
  // 04 / 05: the good path
  for (const side of [SIDES.A, SIDES.B]) S[side.name] = await signIn(side);
  compare('04', 'getLoginTokenFromCredentials', S.A.login, S.B.login);
  compare('05', 'getAuthTokensFromLoginToken (the cookie, the tokens, their lifetimes)', S.A.exchange, S.B.exchange);
  const cookieFor = (side) => S[side.name].cookie;
  // 07: the session list
  await twin('07', 'currentUserSessions by the cookie', (s) => ({ route: '/metadata', headers: sessionHeaders(s, cookieFor(s)), body: op('CurrentUserSessions', Q.sessions) }),
    { note: 'first-entry' });
  // 08: Bearer
  await twin('08', 'access token as Bearer', (s) => ({ route: '/metadata', headers: { authorization: `Bearer ${S[s.name].access}` }, body: op('CurrentUserSessions', Q.sessions) }),
    { byDesign: 'which session is current behind a Bearer is not observed on the reference (isCurrent), ours names it', note: 'first-entry' });
  // 09: Bearer and cookie
  await twin('09', 'Bearer and cookie together', (s) => ({ route: '/metadata', headers: sessionHeaders(s, cookieFor(s), { authorization: `Bearer ${S[s.name].access}` }), body: op('CurrentUserSessions', Q.sessions) }),
    { byDesign: 'which session is current behind a Bearer is not observed on the reference (isCurrent), ours names it', note: 'first-entry' });
  // 10 .. 20: the request check
  await twin('10', 'cookie, no marker header', (s) => ({ route: '/metadata', headers: { cookie: `twenty-session=${cookieFor(s)}`, origin: s.origin }, body: op('GetCurrentUser', Q.getCurrentUser) }));
  await twin('11', 'cookie, no marker, Sec-Fetch-Mode navigate', (s) => ({ route: '/metadata', headers: { cookie: `twenty-session=${cookieFor(s)}`, origin: s.origin, 'sec-fetch-mode': 'navigate' }, body: op('CurrentUserSessions', Q.sessions) }),
    { note: 'first-entry' });
  await twin('12', 'POST, foreign Origin', (s) => ({ route: '/metadata', headers: sessionHeaders(s, cookieFor(s), { origin: 'http://evil.example' }), body: op('CurrentUserSessions', Q.sessions) }));
  await twin('13', 'POST, no Origin', (s) => ({ route: '/metadata', noOrigin: true, headers: { cookie: `twenty-session=${cookieFor(s)}`, 'x-twenty-session-cookie': '1' }, body: op('CurrentUserSessions', Q.sessions) }));
  await twin('14', 'POST, own origin in capitals', (s) => ({ route: '/metadata', headers: sessionHeaders(s, cookieFor(s), { origin: s.origin.toUpperCase() }), body: op('CurrentUserSessions', Q.sessions) }),
    { note: 'first-entry' });
  await twin('15', 'POST, Origin: null', (s) => ({ route: '/metadata', headers: sessionHeaders(s, cookieFor(s), { origin: 'null' }), body: op('CurrentUserSessions', Q.sessions) }));
  await twin('16', 'POST, foreign Origin, Bearer', (s) => ({ route: '/metadata', headers: { authorization: `Bearer ${S[s.name].access}`, origin: 'http://evil.example' }, body: op('CurrentUserSessions', Q.sessions) }),
    { byDesign: 'which session is current behind a Bearer is not observed on the reference (isCurrent), ours names it', note: 'first-entry' });
  await twin('17', 'GET, foreign Origin, cookie and marker (a query the proxy forwards)', (s) => ({ method: 'GET', route: `/metadata?query=${encodeURIComponent(Q.me)}`, headers: sessionHeaders(s, cookieFor(s), { origin: 'http://evil.example' }) }),
    { note: 'bridge' });
  await twin('18', 'session token as Bearer', (s) => ({ route: '/metadata', headers: { authorization: `Bearer ${cookieFor(s)}`, origin: s.origin }, body: op('GetCurrentUser', Q.getCurrentUser) }));
  await twin('19', 'the same cookie under the __Host- name', (s) => ({ route: '/metadata', headers: { cookie: `__Host-twenty-session=${cookieFor(s)}`, 'x-twenty-session-cookie': '1', origin: s.origin }, body: op('CurrentUserSessions', Q.sessions) }),
    { note: 'first-entry' });
  await twin('20', 'cookie value that is not a session token', (s) => ({ route: '/metadata', headers: { cookie: 'twenty-session=zzzzzzzzzzzzzzzzzzzzzzzzzz', 'x-twenty-session-cookie': '1', origin: s.origin }, body: op('GetCurrentUser', Q.getCurrentUser) }));
  await twin('21', 'well-formed, unknown session', (s) => ({ route: '/metadata', headers: sessionHeaders(s, FAKE_SESSION), body: op('GetCurrentUser', Q.getCurrentUser) }));
  await twin('22', 'no credential', (s) => ({ route: '/metadata', headers: { 'x-twenty-session-cookie': '1', origin: s.origin }, body: op('CurrentUserSessions', Q.sessions) }));
  await twin('23', '/graphql by the cookie (records)', (s) => ({ route: '/graphql', headers: sessionHeaders(s, cookieFor(s)), body: op('People', Q.people) }),
    { byDesign: 'native record answers (WP-036) carry `; charset=utf-8` on their content type, the reference answers /graphql without it: not part of this package, not changed' });
  // the extra cases of this package: what a public operation does with a credential, and the endpoints with none
  await twin('P1', 'a public operation with an unknown session', (s) => ({ route: '/metadata', headers: sessionHeaders(s, FAKE_SESSION), body: op('GetPublicWorkspaceDataByDomain', Q.publicWorkspace, { origin: s.origin }) }));
  await twin('P2', 'a public operation, unknown session, foreign Origin', (s) => ({ route: '/metadata', headers: sessionHeaders(s, FAKE_SESSION, { origin: 'http://evil.example' }), body: op('GetPublicWorkspaceDataByDomain', Q.publicWorkspace, { origin: s.origin }) }));
  await twin('P3', 'a public operation, garbage Bearer', (s) => ({ route: '/metadata', headers: { authorization: 'Bearer garbage', origin: s.origin }, body: op('GetPublicWorkspaceDataByDomain', Q.publicWorkspace, { origin: s.origin }) }));
  await twin('P4', 'a public operation, cookie that is not a session token', (s) => ({ route: '/metadata', headers: { cookie: 'twenty-session=zzz', 'x-twenty-session-cookie': '1', origin: s.origin }, body: op('GetPublicWorkspaceDataByDomain', Q.publicWorkspace, { origin: s.origin }) }));
  await twin('P5', 'signOut with no credential at all', (s) => ({ route: '/metadata', headers: { 'x-twenty-session-cookie': '1', origin: s.origin }, body: op('SignOut', Q.signOut) }));
  await twin('P6', '/graphql, no credential', (s) => ({ route: '/graphql', headers: { 'x-twenty-session-cookie': '1', origin: s.origin }, body: op('People', Q.people) }));
  await twin('P7', '/metadata, an operation that is not public, no credential', (s) => ({ route: '/metadata', headers: { 'x-twenty-session-cookie': '1', origin: s.origin }, body: op('FindManyApplications', 'query FindManyApplications { findManyApplications { id } }') }));
  await twin('G1', 'a mutation sent by GET to /metadata', (s) => ({ method: 'GET', route: `/metadata?query=${encodeURIComponent('mutation { signOut }')}`, headers: { origin: s.origin } }));
  // GET with the session: a mutation must not run, so the session lives on
  await twin('G2', 'a mutation sent by GET to /metadata, with the session', (s) => ({ method: 'GET', route: `/metadata?query=${encodeURIComponent('mutation { signOut }')}`, headers: sessionHeaders(s, cookieFor(s)) }));
  await twin('G3', 'a mutation sent by GET to /graphql, with the session', (s) => ({ method: 'GET', route: `/graphql?query=${encodeURIComponent('mutation { signOut }')}`, headers: sessionHeaders(s, cookieFor(s)) }),
    { note: 'probe' });
  await twin('G4', 'the session is alive after the mutations sent by GET', (s) => ({ route: '/metadata', headers: sessionHeaders(s, cookieFor(s)), body: op('CurrentUserSessions', Q.sessions) }),
    { note: 'first-entry' });
  // 24: a login token used twice
  const second = {};
  for (const side of [SIDES.A, SIDES.B]) second[side.name] = await signIn(side);
  await twin('24', 'a login token used twice', (s) => ({ route: '/metadata', headers: { 'x-twenty-session-cookie': '1' }, body: op('getAuthTokensFromLoginToken', Q.exchange, { loginToken: second[s.name].loginToken, origin: s.origin }) }));
  // 82 / 83: garbage as a login token, an access token as a login token
  await twin('82', 'a garbage login token', (s) => ({ route: '/metadata', headers: { 'x-twenty-session-cookie': '1' }, body: op('getAuthTokensFromLoginToken', Q.exchange, { loginToken: 'garbage-login-token-xxxx', origin: s.origin }) }));
  await twin('83', 'an access token as a login token', (s) => ({ route: '/metadata', headers: { 'x-twenty-session-cookie': '1' }, body: op('getAuthTokensFromLoginToken', Q.exchange, { loginToken: S[s.name].access, origin: s.origin }) }));
  // 25 / 26: the two failed sign-ins
  await twin('25', 'a wrong password', (s) => ({ route: '/metadata', failedSignIn: s.paced, headers: { 'x-twenty-session-cookie': '1' }, body: op('GetLoginTokenFromCredentials', Q.login, { email: DEMO_EMAIL, password: 'definitely-not-the-password', origin: s.origin }) }));
  await twin('26', 'an unknown e-mail', (s) => ({ route: '/metadata', failedSignIn: s.paced, headers: { 'x-twenty-session-cookie': '1' }, body: op('GetLoginTokenFromCredentials', Q.login, { email: 'nobody.wp065b@apple.dev', password: 'whatever-wp065b', origin: s.origin }) }));
  // 28 / 29 / 30: origins
  const third = {};
  for (const side of [SIDES.A, SIDES.B]) {
    const a = await send(side, { route: '/metadata', headers: { 'x-twenty-session-cookie': '1' }, body: op('GetLoginTokenFromCredentials', Q.login, { email: DEMO_EMAIL, password: DEMO_PASSWORD, origin: side.origin }) });
    third[side.name] = a.json?.data?.getLoginTokenFromCredentials?.loginToken?.token;
  }
  const [r28a, r28b] = await twin('28', 'a login token exchanged with another origin', (s) => ({ route: '/metadata', headers: { 'x-twenty-session-cookie': '1' }, body: op('getAuthTokensFromLoginToken', Q.exchange, { loginToken: third[s.name], origin: OTHER_ORIGIN[s.name] }) }),
    { byDesign: 'decision 4 of the review: a login token is bound to the origin it was issued for; the reference accepts any origin (a single-workspace server)' });
  const stray = cookieOf(r28a);
  if (stray) openOnA.push({ cookie: stray });
  const r28bCookie = cookieOf(r28b);
  if (r28bCookie) throw new Error('B accepted a login token for another origin');
  await twin('30', 'right credentials, an origin that is no workspace', (s) => ({ route: '/metadata', headers: { 'x-twenty-session-cookie': '1' }, body: op('GetLoginTokenFromCredentials', Q.login, { email: DEMO_EMAIL, password: DEMO_PASSWORD, origin: OTHER_ORIGIN[s.name] }) }));
  // the long run is held for the `late` phase: a login token each, to be used after its expiry
  if (SCRATCH) {
    const held = {};
    for (const side of [SIDES.A, SIDES.B]) {
      const a = await send(side, { route: '/metadata', headers: { 'x-twenty-session-cookie': '1' }, body: op('GetLoginTokenFromCredentials', Q.login, { email: DEMO_EMAIL, password: DEMO_PASSWORD, origin: side.origin }) });
      held[side.name] = { token: a.json?.data?.getLoginTokenFromCredentials?.loginToken?.token, at: Date.now() };
    }
    fs.writeFileSync(path.join(SCRATCH, 'held-login-tokens.json'), JSON.stringify(held));
  }
  // renewToken: the reference opens a new session (and keeps accepting a refresh token after sign-out); we do not serve it
  if (needsRefreshToken('33', 'renewToken', S)) {
    const [r33a] = await twin('33', 'renewToken', (s) => ({ route: '/metadata', headers: sessionHeaders(s, cookieFor(s)), body: op('RenewToken', Q.renew, { appToken: S[s.name].refresh }) }),
      { byDesign: 'decision 3 of the review: renewToken is not served (refused by name); the reference opens a new session on every call' });
    const renewed = cookieOf(r33a);
    if (renewed) openOnA.push({ cookie: renewed });
  }
  // 42 .. 49: sign-out, per session
  await twin('42', 'signOut by the cookie', (s) => ({ route: '/metadata', headers: sessionHeaders(s, second[s.name].cookie), body: op('SignOut', Q.signOut) }));
  await twin('43', 'the cookie after sign-out', (s) => ({ route: '/metadata', headers: sessionHeaders(s, second[s.name].cookie), body: op('GetCurrentUser', Q.getCurrentUser) }));
  await twin('44', 'the access token after sign-out, as Bearer', (s) => ({ route: '/metadata', headers: { authorization: `Bearer ${second[s.name].access}` }, body: op('CurrentUserSessions', Q.sessions) }),
    { byDesign: 'decision 4 of the review: an access token stops working at sign-out; the reference keeps accepting it for its remaining lifetime' });
  await twin('46', 'signOut twice', (s) => ({ route: '/metadata', headers: sessionHeaders(s, second[s.name].cookie), body: op('SignOut', Q.signOut) }));
  await twin('47', 'another session of the user after that sign-out', (s) => ({ route: '/metadata', headers: sessionHeaders(s, cookieFor(s)), body: op('CurrentUserSessions', Q.sessions) }),
    { note: 'first-entry' });
  const fourth = {};
  for (const side of [SIDES.A, SIDES.B]) fourth[side.name] = await signIn(side);
  if (needsRefreshToken('48', 'signOut with a refreshToken argument and the cookie', fourth)) {
    await twin('48', 'signOut with a refreshToken argument and the cookie', (s) => ({ route: '/metadata', headers: sessionHeaders(s, fourth[s.name].cookie), body: op('SignOut', Q.signOut, { refreshToken: fourth[s.name].refresh }) }));
  } else {
    // the case is not run, the session it would have closed still is (A's by closeAll)
    await send(SIDES.B, { route: '/metadata', headers: sessionHeaders(SIDES.B, fourth.B.cookie), body: op('SignOut', Q.signOut) });
  }
  // API keys: the reference's own key against one of ours (the key is the file's; ours was issued by `eck-crm key issue`)
  if (A_KEY && B_KEY) {
    await twin('55', 'an API key on /graphql', (s) => ({ route: '/graphql', headers: { authorization: `Bearer ${s.name === 'A' ? A_KEY : B_KEY}`, origin: s.origin }, body: op('People', Q.people) }),
      { byDesign: 'native record answers (WP-036) carry `; charset=utf-8` on their content type, the reference answers /graphql without it: not part of this package, not changed' });
    await twin('57', 'an API key, no Origin', (s) => ({ route: '/graphql', noOrigin: true, headers: { authorization: `Bearer ${s.name === 'A' ? A_KEY : B_KEY}` }, body: op('People', Q.people) }),
      { byDesign: 'native record answers (WP-036) carry `; charset=utf-8` on their content type, the reference answers /graphql without it: not part of this package, not changed' });
  }
  await twin('60', 'a garbage Bearer', (s) => ({ route: '/graphql', headers: { authorization: 'Bearer garbage-key-xxxx', origin: s.origin }, body: op('People', Q.people) }));
  await twin('62', 'a session token as an API key', (s) => ({ route: '/graphql', headers: { authorization: `Bearer ${cookieFor(s)}`, origin: s.origin }, body: op('People', Q.people) }));
  await twin('61', 'a JWT with alg none as a Bearer', (s) => {
    const b64 = (v) => Buffer.from(JSON.stringify(v)).toString('base64url');
    return { route: '/graphql', headers: { authorization: `Bearer ${b64({ alg: 'none', typ: 'JWT' })}.${b64({ type: 'API_KEY', sub: 'x', jti: 'x' })}.`, origin: s.origin }, body: op('People', Q.people) };
  }, { byDesign: 'the reference answers INTERNAL_SERVER_ERROR (still a refusal); ours is `Token invalid.` - nothing that is not one of our secrets authenticates' });
  // the last: sign the good-path sessions out (A's are signed out by closeAll)
  await twin('42b', 'signOut by the cookie, the good path', (s) => ({ route: '/metadata', headers: sessionHeaders(s, cookieFor(s)), body: op('SignOut', Q.signOut) }));
  openOnA.splice(openOnA.indexOf(S.A), 1);
};

const late = async () => {
  const held = JSON.parse(fs.readFileSync(path.join(SCRATCH, 'held-login-tokens.json'), 'utf8'));
  const age = (Date.now() - Math.min(held.A.at, held.B.at)) / 60000;
  if (age < 15.5) throw new Error(`the held login tokens are only ${age.toFixed(1)} minutes old: wait until 15.5`);
  await twin('77', 'a login token after its expiry (900 s + the wait)', (s) => ({ route: '/metadata', headers: { 'x-twenty-session-cookie': '1' }, body: op('getAuthTokensFromLoginToken', Q.exchange, { loginToken: held[s.name].token, origin: s.origin }) }));
};

/** B only: the sign-in throttle (ours: the reference was never seen to throttle). */
const throttle = async () => {
  const side = SIDES.B;
  const email = `throttle.${Date.now()}@apple.dev`;
  const seen = [];
  for (let i = 0; i < 12; i++) {
    const r = await send(side, { route: '/metadata', headers: { 'x-twenty-session-cookie': '1' }, body: op('GetLoginTokenFromCredentials', Q.login, { email, password: 'wrong-password-wp065b', origin: side.origin }) });
    seen.push({ i: i + 1, code: r.json?.errors?.[0]?.extensions?.code, retryAfter: r.headers['retry-after'] ?? null, message: r.json?.errors?.[0]?.message });
  }
  for (const s of seen) console.log(`attempt ${String(s.i).padStart(2)}: ${s.code} ${s.message}${s.retryAfter ? ` (Retry-After ${s.retryAfter})` : ''}`);
  const throttled = seen.filter((s) => s.code === 'eck_throttled');
  const ok = seen.slice(0, 10).every((s) => s.code === 'UNAUTHENTICATED') && throttled.length === 2 && throttled.every((s) => s.retryAfter && s.message === 'Too many attempts. Try again later.');
  // a throttled attempt runs no check: the right password for a member is throttled too, once its own account is
  console.log(ok ? 'throttle: 10 failures answered as failures, the 11th and 12th throttled with Retry-After' : 'throttle: UNEXPECTED');
  results.push({ id: 'T1', title: 'the sign-in throttle (B only)', verdict: ok ? 'by design' : 'DIFFERENT', byDesign: 'ours: the reference was never seen to throttle', attempts: seen });
};

try {
  if (PHASE === 'main') await main();
  else if (PHASE === 'late') await late();
  else if (PHASE === 'throttle') await throttle();
  else throw new Error(`unknown phase ${PHASE}`);
} finally {
  if (PHASE === 'main') await closeAll();
}

const count = (v) => results.filter((r) => r.verdict.startsWith(v)).length;
console.log(`\n${summaryLine(results, failed.count)}`);
if (REPORT) fs.writeFileSync(REPORT, `${JSON.stringify({ phase: PHASE, results, failedSignInsToA: failed.count }, null, 2)}\n`);
process.exit(count('DIFFERENT') ? 1 : 0);
