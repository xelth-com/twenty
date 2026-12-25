// Shared code of the WP-067a observation tools (`permissions-observe.mjs`): one paced HTTP exchange with the reference,
// the five callers (Admin, Member, Guest, the demo user "Object-restricted", the import API key), and the recording of a case
// with every secret left out.
//
// - Pacing: at most `--per-minute` (default 45) requests a minute reach the reference, counted over every process that uses the
//   same hit file (`ECK_TWIN_HIT_FILE`, default the one twin-lib.mjs uses), and never closer than one second to the last.
// - A timeout, a connection error or an HTTP 5xx is load, not a finding: it is waited out and the same request is sent again
//   (up to 8 times), and it is never recorded as an answer.
// - Credentials live in memory only: the API key is read from the file inside this module, the callers' passwords are the seed's
//   (`DEMO_PASSWORD` of lib.mjs). A token is never printed, never written; `record` refuses to write a case that holds a
//   JWT-shaped string, the key, a token or a password.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import http from 'node:http';
import { sleep, DEMO_PASSWORD, REFERENCE_URL } from './lib.mjs';

// the address the reference was told is its own; `ECK_PERM_HOST` (host:port) for another server (WP-067: our gateway, whose public origin is `http://127.0.0.1:3480`)
export const HOST = process.env.ECK_PERM_HOST ?? 'localhost:3410';
export const ORIGIN = `http://${HOST}`;
/** True when the target is not the reference: no pacing (the budget is the reference's), and the cases the target does not serve are asked as they are. */
export const LOCAL_TARGET = process.env.ECK_PERM_LOCAL === '1';
export const REFERENCE = new URL(REFERENCE_URL);
if (process.env.ECK_PERM_LOCAL === '1' && !process.env.ECK_REFERENCE) throw new Error('ECK_PERM_LOCAL=1 with the reference as the target: the pacing would be off');

export const CALLERS = {
  admin: { email: 'jane.austen@apple.dev', role: 'Admin' },
  member: { email: 'jony.ive@apple.dev', role: 'Member' },
  guest: { email: 'phil.schiler@apple.dev', role: 'Guest' },
  demo: { email: 'tim@apple.dev', role: 'Object-restricted' },
  key: { email: null, role: 'the import API key' },
};

const HIT_FILE = process.env.ECK_TWIN_HIT_FILE ?? path.join(os.tmpdir(), 'eck-twin-ref-hits.log');
let perMinute = 45;
// a stack whose own limit was raised takes more: `ECK_PERM_MAX_PER_MINUTE`, and no second between two requests above the stock limit
const MAX_PER_MINUTE = Number(process.env.ECK_PERM_MAX_PER_MINUTE ?? 55);
export const setPerMinute = (n) => { perMinute = Math.min(MAX_PER_MINUTE, Math.max(1, n)); };
let lastHit = 0;
export const stats = { requests: 0, failedSignIns: 0, retries: 0 };
export const FAILED_SIGN_IN_MAX = 10;

const pace = async () => {
  if (LOCAL_TARGET) return;
  for (;;) {
    const now = Date.now();
    let hits = [];
    try { hits = fs.readFileSync(HIT_FILE, 'utf8').split('\n').filter(Boolean).map(Number).filter((t) => now - t < 60000); } catch { /* none yet */ }
    const gap = lastHit + (perMinute > 55 ? 60000 / perMinute : 1000) - now;
    if (hits.length < perMinute && gap <= 0) {
      try { fs.writeFileSync(HIT_FILE, [...hits, now].join('\n') + '\n'); } catch { /* another process holds it: counted next time */ }
      lastHit = now;
      return;
    }
    await sleep(perMinute > 55 && gap > 0 ? gap : Math.max(200, gap > 0 ? gap : hits[0] + 60000 - now + 100));
  }
};

/** One request's worth of the shared budget, for a caller that makes its own request (WP-064a: a server-sent-event stream). */
export const paceOnce = pace;

const rawOnce = (method, route, headers, payload) => new Promise((resolve, reject) => {
  const req = http.request({ host: REFERENCE.hostname, port: REFERENCE.port, path: route, method, agent: false, timeout: 90000,
    headers: payload === undefined ? headers : { ...headers, 'content-length': Buffer.byteLength(payload) } }, (res) => {
    const chunks = [];
    res.on('data', (c) => chunks.push(c));
    res.on('end', () => {
      const text = Buffer.concat(chunks).toString('utf8');
      let body;
      try { body = text === '' ? null : JSON.parse(text); } catch { body = { notJson: text.slice(0, 600) }; }
      resolve({ status: res.statusCode, headers: res.headers, body });
    });
  });
  req.on('timeout', () => req.destroy(new Error('timeout')));
  req.on('error', reject);
  req.end(payload);
});

/** One paced request; load (timeout, 5xx, connection error) is waited out and repeated. Resolves { status, headers, body, ms }. */
export const call = async ({ method = 'POST', route, token, body, headers = {} }) => {
  const hdrs = { host: HOST, origin: ORIGIN, accept: 'application/json', 'x-locale': 'en', ...(body !== undefined ? { 'content-type': 'application/json' } : {}), ...(token ? { authorization: `Bearer ${token}` } : {}), ...headers };
  const payload = body === undefined ? undefined : JSON.stringify(body);
  for (let attempt = 0; ; attempt++) {
    await pace();
    stats.requests += 1;
    const t0 = Date.now();
    try {
      const r = await rawOnce(method, route, hdrs, payload);
      r.ms = Date.now() - t0;
      if (r.status >= 500 && attempt < 8) { stats.retries += 1; await sleep(15000); continue; }
      // an access token lives 30 minutes: past that every answer is this one and says nothing about permission
      if (/"Token has expired/.test(JSON.stringify(r.body?.errors ?? r.body?.messages ?? ''))) throw Object.assign(new Error('the access token has expired: run the part in smaller chunks (--objects)'), { fatal: true });
      return r;
    } catch (e) {
      if (attempt >= 8 || e.fatal) throw e;
      stats.retries += 1;
      await sleep(15000);
    }
  }
};

export const gql = (token, query, variables, { route = '/graphql', operationName, headers } = {}) => call({ route, token, headers, body: { query, variables: variables ?? {}, ...(operationName ? { operationName } : {}) } });
export const rest = (token, method, route, body) => call({ method, route: `/rest${route}`, token, body });

export const keyOf = (file) => fs.readFileSync(file, 'utf8').trim();

/** Signs a member in; resolves { token } or { error }. Counts a failed sign-in against the budget of ten. */
export const signIn = async (email, password = DEMO_PASSWORD) => {
  if (stats.failedSignIns >= FAILED_SIGN_IN_MAX) throw new Error('the budget of failed sign-ins is spent');
  const a = await gql(null, `mutation { getLoginTokenFromCredentials(email: ${JSON.stringify(email)}, password: ${JSON.stringify(password)}, origin: ${JSON.stringify(ORIGIN)}) { loginToken { token } } }`, {}, { route: '/metadata' });
  const lt = a.body?.data?.getLoginTokenFromCredentials?.loginToken?.token;
  if (!lt) { stats.failedSignIns += 1; return { error: `${a.body?.errors?.[0]?.extensions?.code ?? a.status}: ${String(a.body?.errors?.[0]?.message ?? '').slice(0, 160)}` }; }
  const b = await gql(null, `mutation { getAuthTokensFromLoginToken(loginToken: ${JSON.stringify(lt)}, origin: ${JSON.stringify(ORIGIN)}) { tokens { accessOrWorkspaceAgnosticToken { token } } } }`, {}, { route: '/metadata', headers: { 'x-twenty-session-cookie': '1' } });
  const token = b.body?.data?.getAuthTokensFromLoginToken?.tokens?.accessOrWorkspaceAgnosticToken?.token;
  // the exchange also sets the session cookie: it is what a sign-out needs (a bearer token alone leaves the session open)
  const cookie = (b.headers['set-cookie'] ?? []).map((l) => l.split(';')[0]).filter((c) => new RegExp('^(__Host-)?twenty-session' + '=').test(c)).join('; ');
  if (!token || !cookie) return { error: `${b.body?.errors?.[0]?.extensions?.code ?? b.status}: exchange failed` };
  registerSecret(token);
  registerSecret(cookie.split('=').slice(1).join('='));
  return { token, cookie };
};

/** Signs a session out the way the frontend does (by its cookie); resolves true when the server said so. */
export const signOut = async (session) => {
  const r = await call({ route: '/metadata', headers: { cookie: session.cookie, 'x-twenty-session-cookie': '1' },
    body: { query: 'mutation SignOut($refreshToken: String) { signOut(refreshToken: $refreshToken) }', variables: {} } });
  return r.body?.data?.signOut === true;
};

// ---- recording ---------------------------------------------------------------------------------------------------------------

const JWT_IN_TEXT = /eyJ[A-Za-z0-9_-]{5,}(\.[A-Za-z0-9_-]*){0,2}/g;
const SESS_IN_TEXT = /sess_[A-Za-z0-9_-]{8,}/g;
const secrets = new Set();
export const registerSecret = (s) => { if (typeof s === 'string' && s.length >= 8) secrets.add(s); };

const scrub = (text) => {
  let out = String(text);
  for (const s of secrets) out = out.split(s).join('<secret>');
  return out.replace(JWT_IN_TEXT, '<jwt>').replace(SESS_IN_TEXT, '<session>');
};
const scrubDeep = (v) => {
  if (v === null || v === undefined) return v;
  if (typeof v === 'string') return scrub(v);
  if (Array.isArray(v)) return v.map(scrubDeep);
  if (typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, /^(password|token|authorization|cookie|set-cookie|apikey)$/i.test(k) && typeof x === 'string' ? '<secret>' : scrubDeep(x)]));
  return v;
};

let outDir = '';
export const setOutDir = (d) => { fs.mkdirSync(d, { recursive: true }); outDir = d; };
export const recorded = [];

/**
 * Writes the case file `<id>.json`: the caller by name, what was asked, what came back (status, the headers that matter, the whole
 * body), no credential. `note` says what the case is for. Stops if a secret-shaped string is left in the text.
 */
export const record = (id, caller, title, asked, r, note, extra = {}) => {
  const body = {
    case: id,
    caller: `${caller} (${CALLERS[caller]?.role ?? caller})`,
    title,
    ...(note ? { note } : {}),
    ...extra,
    request: scrubDeep(asked),
    response: { status: r.status, contentType: r.headers?.['content-type'] ?? null, body: scrubDeep(r.body) },
  };
  const text = `${JSON.stringify(body, null, 2)}\n`;
  for (const s of secrets) if (text.includes(s)) throw new Error(`case ${id}: a registered secret is still in the text`);
  if (/eyJ[A-Za-z0-9_-]{5,}/.test(text) || /sess_[A-Za-z0-9_-]{8,}/.test(text) || /Bearer\s+[A-Za-z0-9_-]{16,}/.test(text)) throw new Error(`case ${id}: a secret-shaped string is still in the text`);
  fs.writeFileSync(path.join(outDir, `${id}.json`), text);
  recorded.push({ id, caller, status: r.status });
  return body;
};

/** The first error entry of an answer, whole (message, extensions, path, locations), or null. */
export const firstError = (r) => r.body?.errors?.[0] ?? null;
/** A one-line digest of an answer for the tables: HTTP status, code / subCode, message head, and what `data` is. */
export const digest = (r) => {
  const e = firstError(r);
  const d = r.body?.data;
  const dataKind = d === undefined ? 'absent' : d === null ? 'null' : 'present';
  return { status: r.status, code: e?.extensions?.code ?? r.body?.error ?? null, sub: e?.extensions?.subCode ?? null, message: e?.message ?? r.body?.message ?? null, userMessage: e?.extensions?.userFriendlyMessage ?? null, data: dataKind, errors: r.body?.errors?.length ?? 0 };
};

/** A compact picture of an answer's data, for the tables: objects keep their keys, lists become [n], a null stays null, long text is cut. */
export const shapeOf = (v, depth = 0) => {
  if (v === null || v === undefined) return v === null ? 'null' : 'absent';
  if (Array.isArray(v)) return v.length === 0 ? '[]' : `[${v.length}]`;
  if (typeof v === 'object') {
    if (depth >= 4) return '{..}';
    const entries = Object.entries(v);
    // a connection: say how many nodes and the total
    if (Array.isArray(v.edges)) {
      const rest = entries.filter(([k]) => !['edges', 'totalCount', 'pageInfo'].includes(k)).map(([k, x]) => `, ${k}:${shapeOf(x, depth + 1)}`).join('');
      return `{total:${v.totalCount ?? '-'}, nodes:${v.edges.length}${rest}}`;
    }
    return `{${entries.map(([k, x]) => `${k}:${shapeOf(x, depth + 1)}`).join(', ')}}`;
  }
  if (typeof v === 'string') return v.length > 24 ? JSON.stringify(`${v.slice(0, 22)}..`) : JSON.stringify(v);
  return String(v);
};
