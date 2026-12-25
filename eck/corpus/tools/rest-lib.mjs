// Shared by the REST tools (WP-081): one raw HTTP exchange, the sign-ins, and the redaction of what is kept.
import http from 'node:http';

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export const CALLERS = {
  key: { role: 'Admin (an API key)' },
  admin: { email: 'jane.austen@apple.dev', role: 'Admin' },
  member: { email: 'jony.ive@apple.dev', role: 'Member' },
  guest: { email: 'phil.schiler@apple.dev', role: 'Guest' },
  demo: { email: 'tim@apple.dev', role: 'Object-restricted' },
  'impersonate-only': { email: 'scott.forstall@apple.dev', role: 'Impersonate-only' },
  none: { role: 'no credential' },
  bad: { role: 'a bearer value that is no token' },
};

/** A server to ask: `perMinute` 0 means no pacing (our own gateway). A timeout, a 5xx of a proxy and a throttling answer are load, not observations. */
export const makeServer = ({ base, host, perMinute = 0 }) => {
  const url = new URL(base);
  const gap = perMinute > 0 ? 60000 / perMinute : 0;
  let next = 0;
  const once = (method, route, headers, payload) => new Promise((resolve, reject) => {
    const req = http.request({ host: url.hostname, port: url.port, path: route, method, agent: false, timeout: 90000,
      headers: payload === undefined ? headers : { ...headers, 'content-length': Buffer.byteLength(payload) } }, (res) => {
      const chunks = [];
      res.on('data', (c) => chunks.push(c));
      res.on('end', () => resolve({ status: res.statusCode, headers: res.headers, text: Buffer.concat(chunks).toString('utf8') }));
    });
    req.on('timeout', () => req.destroy(new Error('timeout')));
    req.on('error', reject);
    req.end(payload);
  });
  const ask = async ({ method = 'GET', route, token, body, headers = {} }) => {
    const payload = body === undefined ? undefined : typeof body === 'string' ? body : JSON.stringify(body);
    const sent = { host: host ?? url.host, accept: 'application/json', ...(payload !== undefined ? { 'content-type': 'application/json' } : {}), ...(token ? { authorization: `Bearer ${token}` } : {}), ...headers };
    for (let attempt = 0; ; attempt++) {
      const wait = next - Date.now();
      next = Math.max(next, Date.now()) + gap;
      if (wait > 0) await sleep(wait);
      try {
        const r = await once(method, route, sent, payload);
        const throttled = r.status === 429 || /LIMIT_REACHED|Limit reached|Too many requests/i.test(r.text.slice(0, 400));
        if (!throttled && ![502, 503, 504].includes(r.status)) return r;
        if (attempt >= 8) throw new Error(`still load after ${attempt} waits: ${r.status}`);
      } catch (e) {
        if (attempt >= 8) throw e;
      }
      await sleep(5000);
    }
  };
  return { ask, origin: `http://${host ?? url.host}` };
};

export const parsed = (text) => { try { return JSON.parse(text); } catch { return { notJson: text.slice(0, 400) }; } };

/** Signs a member in: the access token and the session's cookie (which a sign-out needs). */
export const signIn = async (server, email, password) => {
  const headers = { origin: server.origin };
  const post = (query, more = {}) => server.ask({ method: 'POST', route: '/metadata', body: { query }, headers: { ...headers, ...more } });
  const a = parsed((await post(`mutation { getLoginTokenFromCredentials(email: ${JSON.stringify(email)}, password: ${JSON.stringify(password)}, origin: ${JSON.stringify(server.origin)}) { loginToken { token } } }`)).text);
  const login = a.data?.getLoginTokenFromCredentials?.loginToken?.token;
  if (!login) throw new Error(`sign-in failed for ${email}: ${a.errors?.[0]?.message ?? 'no login token'}`);
  const r = await post(`mutation { getAuthTokensFromLoginToken(loginToken: ${JSON.stringify(login)}, origin: ${JSON.stringify(server.origin)}) { tokens { accessOrWorkspaceAgnosticToken { token } } } }`, { 'x-twenty-session-cookie': '1' });
  const token = parsed(r.text).data?.getAuthTokensFromLoginToken?.tokens?.accessOrWorkspaceAgnosticToken?.token;
  const cookie = (r.headers['set-cookie'] ?? []).map((l) => l.split(';')[0]).filter((c) => /^(__Host-)?twenty-session=/.test(c)).join('; ');
  if (!token) throw new Error(`sign-in failed for ${email}: no access token`);
  return { token, cookie };
};

export const signOut = (server, session) => server.ask({ method: 'POST', route: '/metadata', headers: { origin: server.origin, cookie: session.cookie, 'x-twenty-session-cookie': '1' }, body: { query: 'mutation SignOut { signOut }' } });

/** The credential of every caller asked for: { token } by caller name; `none` has none, `bad` a value that is no token. */
export const credentials = async (server, callers, { keyText, password }) => {
  const out = {};
  for (const c of callers) {
    if (c === 'none') out[c] = {};
    else if (c === 'bad') out[c] = { token: 'abc' };
    else if (c === 'key') out[c] = { token: keyText };
    else out[c] = await signIn(server, CALLERS[c].email, password);
  }
  return out;
};

const JWT = /eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+/g;
const SESSION = /sess_[A-Za-z0-9_-]{8,}/g;
/** A signed file link carries a token: its place is kept, its value is not. (A record cursor starts with `eyJ` too and has no dots.) */
export const scrub = (text) => text.replace(JWT, '<jwt>').replace(SESSION, '<session>');

/** Where two JSON values differ first, `null` when they are equal (the order of an object's keys does not count here). */
export const firstDiff = (a, b, at = '') => {
  if (a === b) return null;
  if (a === null || b === null || typeof a !== 'object' || typeof b !== 'object' || Array.isArray(a) !== Array.isArray(b)) return { at, reference: a, ours: b };
  if (Array.isArray(a)) {
    if (a.length !== b.length) return { at: `${at}.length`, reference: a.length, ours: b.length };
    for (let i = 0; i < a.length; i++) { const d = firstDiff(a[i], b[i], `${at}[${i}]`); if (d) return d; }
    return null;
  }
  for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
    if (!(k in a)) return { at: `${at}.${k}`, reference: '(absent)', ours: b[k] };
    if (!(k in b)) return { at: `${at}.${k}`, reference: a[k], ours: '(absent)' };
    const d = firstDiff(a[k], b[k], `${at}.${k}`);
    if (d) return d;
  }
  return null;
};
