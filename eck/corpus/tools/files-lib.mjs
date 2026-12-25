// Shared code of `files-observe.mjs` and `files-browser.mjs` (WP-078): one HTTP exchange with bytes in and out, the generated
// files, the look at the `file` rows and the storage folder, and the recording of a case with every token left out.
//
// The tool runs in a container that reaches neither the database nor the storage. It leaves a request in `<out>/.ask`, and
// `round/files.sh` answers it with read-only SQL or a listing. Only the kinds `sql`, `disk` and `sha` exist.
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import zlib from 'node:zlib';
import { sleep, DEMO_PASSWORD, REFERENCE_URL, GATEWAY_URL } from './lib.mjs';

export const ORIGIN = new URL(GATEWAY_URL).origin;
const HOST = new URL(GATEWAY_URL).host;
const TARGET = new URL(REFERENCE_URL);
export const APPLE = '20202020-1c25-4d02-bf25-6aeccf7ea419';
export const YC = '3b8e6458-5fc1-4e63-8563-008ccddaa6db';
export const SCHEMA = 'workspace_1wgvd1injqtife6y4rvfbu3h5';
export const PREFIX = 'eck-files';

export const CALLERS = {
  admin: { email: 'jane.austen@apple.dev', role: 'Admin' },
  member: { email: 'jony.ive@apple.dev', role: 'Member' },
  guest: { email: 'phil.schiler@apple.dev', role: 'Guest' },
  demo: { email: 'tim@apple.dev', role: 'Object-restricted' },
  impersonate: { email: 'scott.forstall@apple.dev', role: 'Impersonate-only' },
  key: { email: null, role: 'the API key' },
};

// ---- the exchange ------------------------------------------------------------------------------------------------------------

const once = ({ method, route, headers, payload, timeout }) => new Promise((resolve, reject) => {
  const req = http.request({ host: TARGET.hostname, port: TARGET.port, path: route, method, agent: false, timeout,
    headers: { ...headers, ...(payload === undefined || headers['content-length'] !== undefined || headers['transfer-encoding'] !== undefined ? {} : { 'content-length': payload.length }) } }, (res) => {
    const chunks = [];
    res.on('data', (c) => chunks.push(c));
    res.on('error', reject);
    res.on('end', () => resolve({ status: res.statusCode, headers: res.headers, bytes: Buffer.concat(chunks) }));
  });
  req.on('timeout', () => req.destroy(Object.assign(new Error('timeout'), { code: 'ETIMEDOUT' })));
  req.on('error', reject);
  req.end(payload);
});

let last = 0;
/** One exchange. A refused connection, 429, 502, 503 and 504 are load: waited out and sent again. A timeout is not repeated, since the write may have happened. */
export const exchange = async ({ method = 'GET', route, headers = {}, payload, timeout = 180000 }) => {
  for (let attempt = 0; ; attempt++) {
    const gap = last + 60 - Date.now();
    if (gap > 0) await sleep(gap);
    last = Date.now();
    try {
      const r = await once({ method, route, headers: { host: HOST, ...headers }, payload, timeout });
      if ([429, 502, 503, 504].includes(r.status) && attempt < 20) { await sleep(10000); continue; }
      return r;
    } catch (e) {
      if (e.code !== 'ECONNREFUSED' || attempt >= 20) throw e;
      await sleep(10000);
    }
  }
};

/** A GraphQL request; an answer that only says the database was too slow is load, waited out like the others and never recorded. */
export const exchangeGql = async (request) => {
  for (let attempt = 0; ; attempt++) {
    const r = await exchange(request);
    const slow = r.bytes.length < 4000 && /"message":"(Query read timeout|timeout exceeded when trying to connect|Connection terminated[^"]*)"/.test(r.bytes.toString('utf8'));
    if (!slow || attempt >= 12) return r;
    console.log('  (the database was too slow, asked again)');
    await sleep(15000);
  }
};

const parse = (r) => { try { return JSON.parse(r.bytes.toString('utf8')); } catch { return undefined; } };

// ---- secrets -----------------------------------------------------------------------------------------------------------------

const secrets = new Set();
export const registerSecret = (s) => { if (typeof s === 'string' && s.length >= 8) secrets.add(s); };
const JWT = /eyJ[A-Za-z0-9_-]+\.eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+/g;
const scrubText = (text) => {
  let out = text;
  for (const s of secrets) out = out.split(s).join('[redacted]');
  return out.replace(JWT, (t) => `<redacted:jwt:${t.length} characters>`).replace(/sess_[A-Za-z0-9_-]{8,}/g, '[redacted]');
};
export const scrub = (v) => {
  if (typeof v === 'string') return scrubText(v);
  if (Array.isArray(v)) return v.map(scrub);
  if (v !== null && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [scrubText(k), scrub(x)]));
  return v;
};

/** What a token says about itself, without the token: which claims it has, what it is bound to and how long it lives. */
export const claimsOf = (token) => {
  const [head, payload] = token.split('.').slice(0, 2).map((p) => JSON.parse(Buffer.from(p, 'base64url').toString('utf8')));
  const { iat, exp, ...rest } = payload;
  return { length: token.length, alg: head.alg, ...rest, livesSeconds: exp === undefined ? null : exp - iat, hasIssuedAt: iat !== undefined };
};
export const tokenOf = (address) => new URL(address, ORIGIN).searchParams.get('token');

// ---- the side channel ----------------------------------------------------------------------------------------------------------

let out = '/out';
let asked = 0;
const ask = async (kind, text) => {
  const base = path.join(out, '.ask', `${process.pid}-${Date.now()}-${++asked}`);
  fs.mkdirSync(path.dirname(base), { recursive: true });
  fs.writeFileSync(`${base}.tmp`, text);
  fs.renameSync(`${base}.tmp`, `${base}.${kind}`);
  for (let i = 0; i < 1200; i++) {
    if (fs.existsSync(`${base}.ok`)) {
      const answer = fs.readFileSync(`${base}.res`, 'utf8');
      const ok = fs.readFileSync(`${base}.ok`, 'utf8').trim() === '0';
      for (const end of ['res', 'ok']) fs.rmSync(`${base}.${end}`, { force: true });
      if (!ok) throw new Error(`${kind} was not answered: ${answer.slice(0, 400)}`);
      return answer;
    }
    await sleep(100);
  }
  throw new Error(`nobody answered a ${kind} request: is the tool started through round/files.sh?`);
};
/** Rows of a SELECT, read only. */
export const sql = async (query) => JSON.parse((await ask('sql', `select coalesce(json_agg(t), '[]'::json) from (${query}) t;`)).trim());
/** Every file and every empty folder below the two workspaces' `files-field` and `core-picture` folders: path -> size (null for a folder). */
export const disk = async () => Object.fromEntries((await ask('disk', '')).split('\n').filter(Boolean).map((l) => { const [kind, size, name] = l.split('|'); return [name.replace(/^.*\.local-storage\//, ''), kind === 'directory' ? null : Number(size)]; }));
export const shaOnDisk = async (name) => (await ask('sha', name)).trim().split(/\s+/)[0];

const FILE_ROWS = `select id, path, size, "mimeType", status, settings, "isStaticAsset", "applicationId", "workspaceId", "contentSha256", "deletedAt" is not null as "isDeleted", "remoteOrigin" from core.file where "workspaceId" in ('${APPLE}','${YC}') and path not like 'source/%' and path not like 'dependencies/%'`;
const snapshot = async (stored) => {
  const rows = Object.fromEntries((await sql(FILE_ROWS)).map((r) => [r.id, r]));
  const files = await disk();
  const values = {};
  for (const [name, query] of Object.entries(stored)) values[name] = await sql(typeof query === 'function' ? query() : query);
  return { rows, files, values };
};
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const compare = (a, b) => {
  const rows = { added: [], changed: [], removed: [] };
  for (const [id, r] of Object.entries(b.rows)) {
    if (!a.rows[id]) rows.added.push(r);
    else if (!same(a.rows[id], r)) rows.changed.push({ id, path: r.path, changes: Object.fromEntries(Object.keys(r).filter((k) => !same(r[k], a.rows[id][k])).map((k) => [k, { before: a.rows[id][k], after: r[k] }])) });
  }
  for (const id of Object.keys(a.rows)) if (!b.rows[id]) rows.removed.push({ id, path: a.rows[id].path });
  const entry = (files) => (name) => (files[name] === null ? `${name}/ (empty folder)` : `${name} (${files[name]} bytes)`);
  const storage = {
    added: Object.keys(b.files).filter((n) => !(n in a.files) || a.files[n] !== b.files[n]).map(entry(b.files)),
    removed: Object.keys(a.files).filter((n) => !(n in b.files) || a.files[n] !== b.files[n]).map(entry(a.files)),
  };
  const stored = Object.fromEntries(Object.keys(b.values).map((k) => [k, same(a.values[k], b.values[k]) ? { unchanged: b.values[k] } : { before: a.values[k] ?? null, after: b.values[k] }]));
  return { fileRows: rows, storage, ...(Object.keys(stored).length > 0 ? { stored } : {}) };
};

// ---- generated files -----------------------------------------------------------------------------------------------------------

const CRC = Array.from({ length: 256 }, (_, n) => { let c = n; for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1; return c >>> 0; });
const crc32 = (b) => { let c = 0xffffffff; for (const x of b) c = CRC[(c ^ x) & 255] ^ (c >>> 8); return (c ^ 0xffffffff) >>> 0; };
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32BE(n); return b; };
/** A real PNG, `side` pixels square, whose colours follow `seed`; `pad` more bytes go into a text chunk. */
export const png = (seed = 1, side = 24, pad = 0) => {
  const raw = Buffer.concat(Array.from({ length: side }, (_, y) => Buffer.concat([Buffer.from([0]), Buffer.from(Array.from({ length: side * 3 }, (_v, x) => (seed * 37 + x * y * 5 + x) & 255))])));
  const chunk = (type, data) => { const body = Buffer.concat([Buffer.from(type, 'latin1'), data]); return Buffer.concat([u32(data.length), body, u32(crc32(body))]); };
  const head = Buffer.concat([u32(side), u32(side), Buffer.from([8, 2, 0, 0, 0])]);
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', head), ...(pad > 0 ? [chunk('tEXt', Buffer.concat([Buffer.from('Comment\0', 'latin1'), Buffer.alloc(pad, 97)]))] : []), chunk('IDAT', zlib.deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
};
export const text = (n = 1, lines = 40) => Buffer.from(Array.from({ length: lines }, (_, i) => `generated text ${n}, line ${i + 1}\n`).join(''));
export const pdf = (n = 1) => Buffer.from(`%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Kids [] /Count 0 >>\nendobj\n% generated ${n}\ntrailer\n<< /Root 1 0 R >>\n%%EOF\n`);
export const zip = () => {
  const name = Buffer.from('a.txt'); const data = Buffer.from('generated\n');
  const le = (n, size) => { const b = Buffer.alloc(size); b.writeUIntLE(n, 0, size); return b; };
  const common = Buffer.concat([le(20, 2), le(0, 2), le(0, 2), le(0, 2), le(33, 2), le(crc32(data), 4), le(data.length, 4), le(data.length, 4), le(name.length, 2), le(0, 2)]);
  const local = Buffer.concat([le(0x04034b50, 4), common, name, data]);
  const central = Buffer.concat([le(0x02014b50, 4), le(20, 2), common, le(0, 2), le(0, 2), le(0, 2), le(0, 4), le(0, 4), name]);
  return Buffer.concat([local, central, le(0x06054b50, 4), le(0, 4), le(1, 2), le(1, 2), le(central.length, 4), le(local.length, 4), le(0, 2)]);
};
export const svg = (inner = '') => Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="red"/>${inner}</svg>`);
export const sha = (b) => crypto.createHash('sha256').update(b).digest('hex');

// ---- callers -------------------------------------------------------------------------------------------------------------------

const sessions = {};
export const setKey = (file) => { const k = fs.readFileSync(file, 'utf8').trim(); registerSecret(k); sessions.key = { bearer: k, at: Infinity }; };
const rawGql = async (query, variables, headers = {}) => { const r = await exchangeGql({ method: 'POST', route: '/metadata', headers: { 'content-type': 'application/json', origin: ORIGIN, ...headers }, payload: Buffer.from(JSON.stringify({ query, variables })) }); return { ...r, body: parse(r) }; };
export const openSession = async (email, origin = ORIGIN, password = DEMO_PASSWORD) => {
  const a = await rawGql('mutation ($email: String!, $password: String!, $origin: String!) { getLoginTokenFromCredentials(email: $email, password: $password, origin: $origin) { loginToken { token } } }', { email, password, origin });
  const login = a.body?.data?.getLoginTokenFromCredentials?.loginToken?.token;
  if (!login) throw new Error(`sign-in of ${email}: ${a.status} ${a.body?.errors?.[0]?.message}`);
  return sessionFromLoginToken(login, origin);
};
export const sessionFromLoginToken = async (login, origin = ORIGIN) => {
  const b = await rawGql('mutation ($loginToken: String!, $origin: String!) { getAuthTokensFromLoginToken(loginToken: $loginToken, origin: $origin) { tokens { accessOrWorkspaceAgnosticToken { token } } } }', { loginToken: login, origin }, { 'x-twenty-session-cookie': '1' });
  const bearer = b.body?.data?.getAuthTokensFromLoginToken?.tokens?.accessOrWorkspaceAgnosticToken?.token;
  if (!bearer) return { refused: b.body?.errors?.[0]?.message ?? String(b.status) };
  const cookie = (b.headers['set-cookie'] ?? []).map((l) => l.split(';')[0]).filter((c) => /^(__Host-)?twenty-session=/.test(c)).join('; ');
  registerSecret(bearer); registerSecret(cookie.split('=').slice(1).join('='));
  return { bearer, cookie, at: Date.now() };
};
export const closeSession = async (s) => { if (s?.cookie) await rawGql('mutation SignOut($refreshToken: String) { signOut(refreshToken: $refreshToken) }', {}, { cookie: s.cookie, 'x-twenty-session-cookie': '1' }); };
/** The session of a caller, opened when first needed and again before its access token (30 minutes) runs out. */
export const as = async (caller) => {
  const s = sessions[caller];
  if (s && Date.now() - s.at < 20 * 60000 || s?.at === Infinity) return s;
  await closeSession(s);
  sessions[caller] = await openSession(CALLERS[caller].email);
  return sessions[caller];
};
export const closeAll = async () => { for (const [k, s] of Object.entries(sessions)) if (k !== 'key') { await closeSession(s); delete sessions[k]; } };

// ---- a case --------------------------------------------------------------------------------------------------------------------

let part = '';
export const setOut = (dir) => { out = dir; fs.mkdirSync(path.join(out, '.ask'), { recursive: true }); };
export const setPart = (p) => { part = p; fs.mkdirSync(path.join(out, p), { recursive: true }); };
const names = new Map();
export const nameId = (id, name) => { if (id) names.set(id, name); return id; };

const HIDDEN = /^(set-cookie|date|connection|keep-alive|x-ratelimit.*|ratelimit.*)$/i;
const headersKept = (h) => Object.fromEntries(Object.entries(h).filter(([k]) => !HIDDEN.test(k)));
const describe = (b, sent) => ({ bytes: b.length, sha256: sha(b), ...(sent ? { isTheUploadedFile: sha(b) === sha(sent) } : {}), ...(b.length <= 700 && !b.includes(0) ? { text: b.toString('utf8') } : {}) });

/**
 * Runs `body(c)` and writes `<part>/<id>.json`. `c.gql`, `c.rest`, `c.http` and `c.put` each add a step. With `effect` the file rows and the
 * storage are compared before and after; `worker: seconds` also waits that long for what a job of the worker changes later.
 */
export const kase = async (id, title, body, { note, effect = false, stored = {}, worker = 0 } = {}) => {
  const steps = []; const tokens = [];
  const seeTokens = (v) => { for (const t of JSON.stringify(v ?? '').match(JWT) ?? []) tokens.push(claimsOf(t)); };
  const c = {
    stored: (name, query) => { stored = { ...stored, [name]: query }; },
    note: (n) => { note = note ? `${note} ${n}` : n; },
    http: async (label, { caller, method = 'GET', route, headers = {}, payload, payloadSays, sent, quiet }) => {
      const session = caller ? await as(caller) : null;
      const url = route.startsWith('http') ? route.slice(ORIGIN.length) : route;
      const r = await exchange({ method, route: url, headers: { ...headers, ...(session ? { authorization: `Bearer ${session.bearer}` } : {}) }, payload });
      const json = /json/.test(r.headers['content-type'] ?? '') ? parse(r) : undefined;
      seeTokens(url); seeTokens(json);
      if (!quiet) steps.push({ step: label, as: caller ? `${caller} (${CALLERS[caller].role})` : 'nobody', request: { method, path: url, headers: Object.fromEntries(Object.entries(headers).map(([k, v]) => [k, /^cookie$/i.test(k) ? undefined : v])), ...(payload === undefined ? {} : { body: payloadSays ?? describe(payload) }) }, response: { status: r.status, headers: headersKept(r.headers), body: json ?? describe(r.bytes, sent) } });
      return { ...r, json };
    },
    gql: async (label, caller, query, variables, { route = '/metadata' } = {}) => {
      const session = caller ? await as(caller) : null;
      const operationName = /^\s*(?:query|mutation)\s+(\w+)/.exec(query)?.[1];
      const r = await exchangeGql({ method: 'POST', route, headers: { 'content-type': 'application/json', accept: 'application/json', origin: ORIGIN, 'x-locale': 'en', ...(session ? { authorization: `Bearer ${session.bearer}` } : {}) }, payload: Buffer.from(JSON.stringify({ operationName, query, variables })) });
      const json = parse(r);
      seeTokens(json);
      steps.push({ step: label, as: caller ? `${caller} (${CALLERS[caller].role})` : 'nobody', request: { method: 'POST', path: route, body: { operationName, query: query.replace(/\s+/g, ' ').trim(), variables } }, response: { status: r.status, body: json ?? describe(r.bytes) } });
      return { status: r.status, data: json?.data, errors: json?.errors, json };
    },
    say: (label, value) => steps.push({ step: label, observed: value }),
  };
  const before = effect ? await snapshot(stored) : null;
  const result = await body(c);
  const record = { case: `${part}/${id}`, title, ...(note ? { note } : {}), steps };
  if (effect) {
    const after = await snapshot(stored);
    record.effect = compare(before, after);
    if (worker > 0) {
      const t0 = Date.now(); let state = after; let changedAt = null;
      while (Date.now() - t0 < worker * 1000) {
        await sleep(2000);
        const next = await snapshot(stored);
        if (!same(next, state)) { state = next; changedAt = Date.now() - t0; } else if (changedAt !== null && Date.now() - t0 - changedAt > 6000) break;
      }
      record.effectLater = changedAt === null ? { nothingMoreWithinSeconds: worker } : { afterSeconds: Math.ceil(changedAt / 1000), ...compare(after, state) };
    }
  }
  if (tokens.length > 0) record.tokens = [...new Set(tokens.map((t) => JSON.stringify(t)))].slice(0, 12).map((t) => JSON.parse(t));
  const whole = JSON.stringify(record);
  const used = [...names].filter(([k]) => whole.includes(k));
  if (used.length > 0) record.names = Object.fromEntries(used);
  const written = `${JSON.stringify(scrub(record), null, 2)}\n`;
  for (const s of secrets) if (written.includes(s)) throw new Error(`${part}/${id}: a secret is still in the text`);
  if (/eyJ[A-Za-z0-9_-]+\.eyJ/.test(written)) throw new Error(`${part}/${id}: a token is still in the text`);
  fs.writeFileSync(path.join(out, part, `${id}.json`), written);
  const statuses = steps.filter((s) => s.response).map((s) => `${s.response.status}${s.response.body?.errors ? `!${s.response.body.errors[0].extensions?.subCode ?? s.response.body.errors[0].extensions?.code ?? ''}` : ''}`).join(' ');
  console.log(`  ${part}/${id}: ${statuses}`);
  return result;
};
