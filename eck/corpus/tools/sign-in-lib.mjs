// Shared code of the WP-065a observation scripts (`sign-in-observe.mjs`): one raw HTTP exchange with the reference,
// recorded as a case file with every secret replaced by a mark that keeps its shape.
//
// What a mark keeps: the kind, the length, the alphabet, the number of dot-separated parts; for a JWT also its decoded
// header (the `kid` value is itself replaced) and the NAMES of its claims. Never a claim's value, never a signature,
// never a cookie value, never a password. Two occurrences of one secret carry the same `id`, so "the same token came
// back" stays visible. A secret is registered in memory the moment it is seen; before a case file is written, its text
// is searched for every registered secret and for the usual shapes, and the script stops if one is left.
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { CONTRACT_VERSION, REFERENCE as REFERENCE_ORIGIN, REFERENCE_HOST, sleep } from './lib.mjs';

export const HOST = REFERENCE_HOST; // the address the reference was told is its own
export const ORIGIN = `http://${HOST}`;
export const REFERENCE = new URL(REFERENCE_ORIGIN);
const APP_VERSION = CONTRACT_VERSION;

const SECRET_KEYS = /^(password|token|logintoken|accesstoken|refreshtoken|apptoken|apikey|secret|authorization|cookie|set-cookie)$/i;
const JWT_SHAPE = /^[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]*$/;
const JWT_IN_TEXT = /eyJ[A-Za-z0-9_-]{5,}(\.[A-Za-z0-9_-]*){0,2}/g;
const SESS_IN_TEXT = /sess_[A-Za-z0-9_-]{8,}/g;

const registry = new Map(); // secret text -> id
let nextId = 1;
const b64urlJson = (s) => { try { return JSON.parse(Buffer.from(s, 'base64url').toString('utf8')); } catch { return null; } };

const alphabetOf = (s) => {
  if (/^[0-9a-f]+$/.test(s)) return 'hex-lower';
  if (/^[A-Za-z0-9_-]+$/.test(s)) return 'base64url';
  if (/^[A-Za-z0-9+/=]+$/.test(s)) return 'base64';
  return 'other';
};

/** Registers a secret and returns its mark. */
export const mark = (secret, kind = 'secret') => {
  if (typeof secret !== 'string' || secret === '') return secret;
  if (!registry.has(secret)) registry.set(secret, nextId++);
  const id = registry.get(secret);
  const parts = secret.split('.');
  if (parts.length === 3 && JWT_SHAPE.test(secret)) {
    const header = b64urlJson(parts[0]);
    const claims = b64urlJson(parts[1]);
    if (header && typeof header === 'object' && claims && typeof claims === 'object') {
      const h = { ...header };
      if (typeof h.kid === 'string') h.kid = '<kid>';
      return `<jwt id=${id} len=${secret.length} parts=3 alphabet=base64url header=${JSON.stringify(h)} claims=${JSON.stringify(Object.keys(claims))}>`;
    }
  }
  const prefix = /^[a-z]+_/.exec(secret)?.[0];
  return `<${kind} id=${id} len=${secret.length} alphabet=${alphabetOf(prefix ? secret.slice(prefix.length) : secret)} parts=${parts.length}${prefix ? ` prefix="${prefix}"` : ''}>`;
};

/** Decoded view of a JWT held in memory, for the scripts' own use (never written): { header, claims } or null. */
export const jwtParts = (token) => {
  const parts = String(token).split('.');
  if (parts.length !== 3) return null;
  const header = b64urlJson(parts[0]);
  const claims = b64urlJson(parts[1]);
  return header && claims ? { header, claims } : null;
};

const scrubText = (text) => {
  let out = String(text);
  for (const s of [...registry.keys()].sort((a, b) => b.length - a.length)) if (s.length >= 8) out = out.split(s).join(mark(s));
  out = out.replace(JWT_IN_TEXT, (m) => mark(m, 'jwt'));
  out = out.replace(SESS_IN_TEXT, (m) => mark(m, 'opaque'));
  return out;
};

const redactValue = (key, value) => {
  if (value === null || value === undefined) return value;
  if (Array.isArray(value)) return value.map((v) => redactValue(key, v));
  if (typeof value === 'object') return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, redactValue(k, v)]));
  if (typeof value === 'string') {
    if (/^password$/i.test(key)) return '<password>';
    if (SECRET_KEYS.test(key) && !/^(authorization|cookie|set-cookie)$/i.test(key)) return mark(value, /token/i.test(key) ? 'token' : 'secret');
    return scrubText(value);
  }
  return value;
};

/** Registers every secret-looking string of a response body (token fields) before the body is redacted. */
const harvest = (value, key = '') => {
  if (Array.isArray(value)) value.forEach((v) => harvest(v, key));
  else if (value && typeof value === 'object') Object.entries(value).forEach(([k, v]) => harvest(v, k));
  else if (typeof value === 'string' && /^(token|logintoken|accesstoken|refreshtoken)$/i.test(key) && value.length >= 8) mark(value);
};

const redactCookieHeader = (value) => value.split(';').map((p) => {
  const i = p.indexOf('=');
  return i < 0 ? p.trim() : `${p.slice(0, i).trim()}=${mark(p.slice(i + 1).trim(), 'cookie')}`;
}).join('; ');

const parseSetCookie = (line) => {
  const [first, ...attrs] = line.split(';').map((s) => s.trim());
  const i = first.indexOf('=');
  const name = first.slice(0, i);
  const value = first.slice(i + 1);
  const a = {};
  for (const x of attrs) { const j = x.indexOf('='); if (j < 0) a[x.toLowerCase()] = true; else a[x.slice(0, j).toLowerCase()] = x.slice(j + 1); }
  return { name, value, attributes: a, raw: line };
};

const redactHeaders = (headers) => Object.fromEntries(Object.entries(headers).map(([k, v]) => {
  const lk = k.toLowerCase();
  if (lk === 'cookie') return [k, redactCookieHeader(String(v))];
  if (lk === 'authorization') return [k, String(v).replace(/^(\S+)\s+(.*)$/, (_, scheme, rest) => `${scheme} ${mark(rest, 'token')}`)];
  if (lk === 'set-cookie') return [k, (Array.isArray(v) ? v : [v]).map((line) => {
    const c = parseSetCookie(line);
    return [`${c.name}=${mark(c.value, 'cookie')}`, ...line.split(';').slice(1).map((s) => s.trim())].join('; ');
  })];
  return [k, scrubText(Array.isArray(v) ? v.join(', ') : String(v))];
}));

const rateGap = (Number(process.env.OBSERVE_GAP_MS) || 6000);
let lastRequest = 0;
let lastFailedSignIn = 0;
const recent = [];

/** The scripts' own pacing: one request per `rateGap` ms, never more than 12 in a minute. */
const pace = async () => {
  const wait = lastRequest + rateGap - Date.now();
  if (wait > 0) await sleep(wait);
  const now = Date.now();
  while (recent.length && now - recent[0] > 60000) recent.shift();
  if (recent.length >= 12) await sleep(60000 - (now - recent[0]) + 50);
  lastRequest = Date.now();
  recent.push(lastRequest);
};

export const failedSignIns = { count: 0, max: 10 };

/**
 * One request, raw. `headers` are the caller's own (cookie, authorization, origin ...); `host` is forced.
 * Returns { status, headers, setCookies: [{name, value, attributes}], body (parsed JSON or { notJson: text }), date }.
 */
export const send = async ({ method = 'POST', route, headers = {}, body, noDefaultHeaders = false, expectFailedSignIn = false }) => {
  if (expectFailedSignIn) {
    if (failedSignIns.count >= failedSignIns.max) throw new Error('the budget of failed sign-ins is spent');
    const wait = lastFailedSignIn + 21000 - Date.now();
    if (wait > 0) await sleep(wait);
    failedSignIns.count += 1;
    lastFailedSignIn = Date.now();
  }
  await pace();
  const hdrs = noDefaultHeaders ? { host: HOST, ...headers } : {
    host: HOST,
    accept: 'application/graphql-response+json,application/json;q=0.9',
    'x-locale': 'en',
    'x-app-version': APP_VERSION,
    ...(body !== undefined ? { 'content-type': 'application/json' } : {}),
    ...headers,
  };
  const payload = body === undefined ? undefined : JSON.stringify(body);
  const sent = new Date().toISOString();
  return new Promise((resolve, reject) => {
    const req = http.request({ host: REFERENCE.hostname, port: REFERENCE.port, path: route, method, headers: payload ? { ...hdrs, 'content-length': Buffer.byteLength(payload) } : hdrs, agent: false }, (res) => {
      const chunks = [];
      res.on('data', (c) => chunks.push(c));
      res.on('end', () => {
        const text = Buffer.concat(chunks).toString('utf8');
        let parsed;
        try { parsed = text === '' ? null : JSON.parse(text); } catch { parsed = { notJson: text.slice(0, 400) }; }
        const raw = res.headers['set-cookie'] ?? [];
        const setCookies = raw.map(parseSetCookie);
        for (const c of setCookies) if (c.value.length >= 8) mark(c.value, 'cookie');
        harvest(parsed);
        resolve({ status: res.statusCode, headers: res.headers, setCookies, body: parsed, date: res.headers.date, sent, request: { method, route, headers: hdrs, body } });
      });
    });
    req.on('error', reject);
    req.end(payload);
  });
};

let outDir = '';
export const setOutDir = (d) => { fs.mkdirSync(d, { recursive: true }); outDir = d; };
export const cases = [];

/** Writes the case file of a finished exchange: the request and the answer, every secret a mark. Stops if one is left. */
export const record = (id, title, r, note = '') => {
  const body = {
    case: id,
    title,
    taken: r.sent,
    note: note || undefined,
    request: { method: r.request.method, route: r.request.route, headers: redactHeaders(r.request.headers), body: redactValue('', r.request.body) },
    response: { status: r.status, headers: redactHeaders(r.headers), body: redactValue('', r.body) },
  };
  const text = `${JSON.stringify(body, null, 2)}\n`;
  for (const s of registry.keys()) if (s.length >= 8 && text.includes(s)) throw new Error(`case ${id}: a registered secret is still in the text`);
  if (/eyJ[A-Za-z0-9_-]{5,}/.test(text) || /sess_[A-Za-z0-9_-]{8,}/.test(text) || /Bearer\s+[A-Za-z0-9_-]{16,}/.test(text)) throw new Error(`case ${id}: a secret-shaped string is still in the text`);
  const walk = (v, k = '') => {
    if (Array.isArray(v)) v.forEach((x) => walk(x, k));
    else if (v && typeof v === 'object') Object.entries(v).forEach(([kk, x]) => walk(x, kk));
    else if (typeof v === 'string' && /password/i.test(k) && !v.startsWith('<')) throw new Error(`case ${id}: a password-named field is not a mark`);
  };
  walk(body);
  const file = path.join(outDir, `${id}.json`);
  fs.writeFileSync(file, text);
  cases.push({ id, title, status: r.status });
  return body;
};

/** A graphql POST with the options of a browser session of the frontend: the cookie jar, the marker header and the origin. */
export const gql = (route, query, variables, headers, opts = {}) => send({ route, headers, body: { operationName: opts.operationName, query, variables: variables ?? {} }, ...opts });

export const cookieHeader = (jar) => Object.entries(jar).map(([k, v]) => `${k}=${v}`).join('; ');
export const absorb = (jar, r) => {
  for (const c of r.setCookies) {
    if (c.attributes['max-age'] === '0' || (c.attributes.expires && new Date(c.attributes.expires).getTime() < Date.now()) || c.value === '') delete jar[c.name];
    else jar[c.name] = c.value;
  }
};
export const sessionHeaders = (jar, extra = {}) => ({ cookie: cookieHeader(jar), 'x-twenty-session-cookie': '1', origin: ORIGIN, ...extra });

export const Q = {
  publicWorkspace: 'query GetPublicWorkspaceDataByDomain($origin: String!) { getPublicWorkspaceDataByDomain(origin: $origin) { id displayName authProviders { password } } }',
  checkUser: 'query CheckUserExists($email: String!) { checkUserExists(email: $email) { exists availableWorkspacesCount isEmailVerified } }',
  login: 'mutation GetLoginTokenFromCredentials($email: String!, $password: String!, $captchaToken: String, $origin: String!) { getLoginTokenFromCredentials(email: $email, password: $password, captchaToken: $captchaToken, origin: $origin) { loginToken { token expiresAt } } }',
  exchange: 'mutation getAuthTokensFromLoginToken($loginToken: String!, $origin: String!) { getAuthTokensFromLoginToken(loginToken: $loginToken, origin: $origin) { tokens { accessOrWorkspaceAgnosticToken { token expiresAt } refreshToken { token expiresAt } } } }',
  me: 'query GetCurrentUser { currentUser { id email } }',
  sessions: 'query CurrentUserSessions { currentUserSessions { id workspaceId authProvider isImpersonating userAgent ipAddress country region city createdAt lastActiveAt expiresAt isCurrent } }',
  renew: 'mutation RenewToken($appToken: String!) { renewToken(appToken: $appToken) { tokens { accessOrWorkspaceAgnosticToken { token expiresAt } refreshToken { token expiresAt } } } }',
  signOut: 'mutation SignOut($refreshToken: String) { signOut(refreshToken: $refreshToken) }',
  people: 'query People { people(first: 1) { totalCount } }',
};
