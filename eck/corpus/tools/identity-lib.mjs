// WP-077a: shared code of `identity-observe.mjs`. One exchange with a disposable reference as the frontend makes it (session cookie, marker
// header, the frontend's own document), and around it: which database rows changed, what the reads answer differently afterwards, what a second
// session was told on the event stream, which mail was made.
//
// A recording holds no secret and nothing that differs between two runs over the same starting state: a token is a mark that keeps its kind
// and length, an id that did not exist before the run is a name, an instant of the run is its distance from now. So two runs compare with `diff -r`.
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { createRequire } from 'node:module';
import { sleep, CONTRACT_DIR, REFERENCE_URL, REFERENCE_HOST } from './lib.mjs';

export const REFERENCE = new URL(REFERENCE_URL);
export const ORIGIN = `http://${REFERENCE_HOST}`;
export const DOCUMENTS = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'identity-writes', 'documents.json'), 'utf8'));

// ---- names and marks ------------------------------------------------------------------------------------------------------------

const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/gi;
const INSTANT = /\d{4}-\d\d-\d\d[T ]\d\d:\d\d:\d\d(\.\d+)?(Z|[+-]\d\d(:?\d\d)?)?/g;
const secrets = new Map(); // text -> mark
const names = new Map(); // id of the run -> name
let known = new Set(); // ids that existed before the run
let runStart = Date.now();

export const setKnownIds = (list) => { known = new Set(list.map((x) => x.toLowerCase())); };
export const setRunStart = (t) => { runStart = t; };
const seedTimes = new Set();
export const keepTimes = (texts) => { for (const t of texts) seedTimes.add(t); };
export const name = (id, text) => { if (id && !known.has(String(id).toLowerCase())) names.set(String(id).toLowerCase(), text); return id; };
export const secret = (text, kind) => {
  if (typeof text === 'string' && text.length >= 8 && !secrets.has(text)) {
    const alphabet = /^[0-9a-f]+$/.test(text) ? 'hex' : /^[\w-]+$/.test(text) ? 'base64url' : 'other';
    secrets.set(text, `<${kind}: ${text.split('.').length === 3 ? 'jwt' : `${text.length} ${alphabet}`}>`);
  }
  return text;
};

const SECRET_KEY = /^(token|logintoken|personalinvitetoken|value|tokenhash|passwordhash|secret|invitehash|passwordresettoken|emailverificationtoken|workspacepersonalinvitetoken|workspaceinvitehash|textvaluedeprecated|jwt|uri|ssoexchangetoken)$/i;
const PASSWORD_KEY = /^(password|newpassword)$/i;
const CODE_KEY = /^(codes|backupcodes|recoverycode|hashedcode)$/i;

const instantText = (text) => {
  const t = Date.parse(text.includes('T') ? text : text.replace(' ', 'T').replace(/([+-]\d\d)$/, '$1:00'));
  if (!Number.isFinite(t) || t < runStart - 360000 || seedTimes.has(text)) return text; // the seed's own; a case sets a time back by five minutes
  const away = t - Date.now();
  if (away < 45000) return '<now>';
  // The server's lengths are 5, 15 and 60 minutes and whole hours or days, given since the run began. A far date that is none is the seed's own.
  if (away < 60.5 * 60000) return `<now + ${[5, 15, 30, 60].find((n) => away <= (n + 0.5) * 60000)} minutes>`;
  const [unit, length] = away >= 36 * 3600000 ? ['days', 86400000] : ['hours', 3600000];
  const n = Math.ceil(away / length - 0.001);
  return t - n * length < runStart - 60000 ? text : `<now + ${n} ${unit}>`;
};

let caseIds = new Map();
/** Ids without a name are numbered per case, in the order they are met. */
export const newCase = () => { caseIds = new Map(); };
const idText = (id) => {
  const k = id.toLowerCase();
  if (known.has(k)) return id;
  if (names.has(k)) return `<${names.get(k)}>`;
  if (!caseIds.has(k)) caseIds.set(k, `<new id ${caseIds.size + 1}>`);
  return caseIds.get(k);
};

/** Only the secrets met so far as marks: for the recordings that keep ids and instants (WP-082). */
export const maskSecrets = (text) => {
  let out = String(text);
  for (const s of secretsByLength()) if (out.includes(s)) out = out.split(s).join(secrets.get(s));
  return out;
};
const secretsByLength = () => [...secrets.keys()].sort((a, b) => b.length - a.length);
export const cleanText = (text) => {
  let out = String(text);
  for (const s of secretsByLength()) if (out.includes(s)) out = out.split(s).join(secrets.get(s));
  return out
    .replace(/eyJ[\w-]{5,}(\.[\w-]*){0,2}/g, '<jwt>')
    .replace(/sess_[\w-]{8,}/g, '<session token>')
    .replace(/\b[0-9a-f]{64}\b/g, '<64 hex>')
    .replace(/\$2[aby]\$\d\d\$[./A-Za-z0-9]{53}/g, (m) => `<bcrypt ${m.slice(0, 7)}>`)
    .replace(/::ffff:[\d.]+/g, '<address>')
    .replace(INSTANT, instantText)
    .replace(/\b(wait|in) \d+ (seconds?|minutes?)/g, '$1 <n> $2')
    .replace(UUID, idText)
    .replace(/[\w.+-]+@(?!(?:example\.com|apple\.dev|yourdomain\.com|twenty\.com)\b)([\w-]+(?:\.[\w-]+)+)/gi, '<somebody>@$1')
    .replace(/workspace_[0-9a-z]{20,30}/g, (m) => (known.has(m) ? m : '<schema of the new workspace>'));
};
const HASH_KEY = /^updatedCollectionHash$/;
export const clean = (v, key = '') => {
  if (v === null || v === undefined || typeof v === 'number' || typeof v === 'boolean') return v;
  if (v instanceof Date) return cleanText(v.toISOString());
  if (Buffer.isBuffer(v)) return `<${v.length} bytes>`;
  if (Array.isArray(v)) return v.map((x) => clean(x, key));
  if (typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [cleanText(k), clean(x, k)]));
  if (PASSWORD_KEY.test(key)) return `<password: ${v.length} characters>`;
  if (/^suggestedSubdomains?$|^subdomain$/.test(key) && /^[a-z]+-[a-z]+-[a-z]+(-\d+)?$/.test(v)) return v.replace(/^[a-z]+-[a-z]+-[a-z]+/, '<three random words>');
  if (CODE_KEY.test(key)) return `<code: ${v.length} characters>`;
  if (HASH_KEY.test(key)) return '<hash>';
  if (SECRET_KEY.test(key) && v.length >= 16 && !secrets.has(v)) return `<${key}: ${/^eyJ/.test(v) ? 'jwt' : /^\$2/.test(v) ? `bcrypt ${v.slice(0, 7)}` : `${v.length} characters`}>`;
  return cleanText(v);
};

/** Registers every token of an answer before anything is written. */
const harvest = (v, key = '') => {
  if (Array.isArray(v)) v.forEach((x) => harvest(x, key));
  else if (v && typeof v === 'object') Object.entries(v).forEach(([k, x]) => harvest(x, k));
  else if (typeof v === 'string' && /^(token|logintoken|personalinvitetoken|invitehash|uri|secret)$/i.test(key)) secret(v, key);
};

// ---- requests -------------------------------------------------------------------------------------------------------------------

let perMinute = 600;
let lastHit = 0;
export const setPerMinute = (n) => { perMinute = n; };
export const stats = { requests: 0, retries: 0, waitedMs: 0, versionsMs: 0 };

const once = (route, method, headers, payload) => new Promise((resolve, reject) => {
  const req = http.request({ host: REFERENCE.hostname, port: REFERENCE.port, path: route, method, agent: false, timeout: 1800000,
    headers: payload === undefined ? headers : { ...headers, 'content-length': Buffer.byteLength(payload) } }, (res) => {
    const chunks = [];
    res.on('data', (c) => chunks.push(c));
    res.on('end', () => {
      const text = Buffer.concat(chunks).toString('utf8');
      let body; try { body = text === '' ? null : JSON.parse(text); } catch { body = { notJson: text.slice(0, 400) }; }
      resolve({ status: res.statusCode, headers: res.headers, body });
    });
  });
  req.on('timeout', () => req.destroy(new Error('timeout')));
  req.on('error', reject);
  req.end(payload);
});

/** One request. A server that is not there (refused, reset, 502 to 504) or whose database is too slow is waited for, never an observation. */
const TOO_SLOW = /^(Query read timeout|timeout exceeded when trying to connect|canceling statement due to statement timeout)/;
export const send = async ({ route = '/metadata', method = 'POST', headers = {}, body }) => {
  const payload = body === undefined ? undefined : JSON.stringify(body);
  const all = { host: REFERENCE_HOST, accept: 'application/graphql-response+json,application/json;q=0.9', 'x-locale': 'en', ...(payload ? { 'content-type': 'application/json' } : {}), ...headers };
  for (let attempt = 0; ; attempt++) {
    const wait = lastHit + 60000 / perMinute - Date.now();
    if (wait > 0) await sleep(wait);
    lastHit = Date.now();
    stats.requests += 1;
    let r; let failure;
    const sentAt = Date.now();
    try { r = await once(route, method, all, payload); } catch (e) { failure = e; }
    stats.waitedMs += Date.now() - sentAt;
    if (r && ![502, 503, 504].includes(r.status) && !r.body?.errors?.some((e) => TOO_SLOW.test(e.message))) { harvest(r.body); return r; }
    if (attempt >= 120 || (failure && !/ECONNREFUSED|ECONNRESET|hang up/.test(failure.message))) throw failure ?? new Error(`HTTP ${r.status} ${r.body?.errors?.[0]?.message ?? ''}`);
    stats.retries += 1;
    await sleep(10000);
  }
};

const setCookieOf = (r) => (r.headers['set-cookie'] ?? []).map((line) => {
  const [first, ...rest] = line.split(';').map((s) => s.trim());
  const i = first.indexOf('=');
  return { name: first.slice(0, i), value: first.slice(i + 1), attributes: rest.map((a) => a.replace(/^(Expires=)(.+)$/, (whole, k, v) => (instantText(new Date(v).toISOString()).startsWith('<') ? k + instantText(new Date(v).toISOString()) : whole))) };
});

/** A browser: a cookie jar and the headers the frontend sends. `bearer` makes it a program with a key instead. */
export class Client {
  constructor(label, { bearer, origin = ORIGIN } = {}) { this.label = label; this.jar = {}; this.bearer = bearer; this.origin = origin; }
  headers() {
    if (this.bearer) return { authorization: `Bearer ${this.bearer}` };
    const cookie = Object.entries(this.jar).map(([k, v]) => `${k}=${v}`).join('; ');
    return { origin: this.origin, 'x-twenty-session-cookie': '1', ...(cookie ? { cookie } : {}) };
  }
  async post(operationName, variables = {}, { route = '/metadata', query } = {}) {
    const text = query ?? DOCUMENTS[operationName]?.query;
    if (!text) throw new Error(`no document of ${operationName}`);
    const r = await send({ route, headers: this.headers(), body: { operationName, query: text, variables } });
    r.cookies = setCookieOf(r);
    for (const c of r.cookies) {
      if (c.value === '') delete this.jar[c.name]; else { this.jar[c.name] = c.value; secret(c.value, 'session cookie'); }
    }
    return r;
  }
  async signIn(email, password) {
    const a = await this.post('GetLoginTokenFromCredentials', { email, password, origin: this.origin });
    const loginToken = a.body?.data?.getLoginTokenFromCredentials?.loginToken?.token;
    if (!loginToken) return { login: a };
    return { login: a, exchange: await this.post('getAuthTokensFromLoginToken', { loginToken, origin: this.origin }) };
  }
}

// ---- the database ---------------------------------------------------------------------------------------------------------------

let pg;
export const connect = async (url) => {
  const { Client: Pg } = createRequire('/app/package.json')('pg');
  pg = new Pg({ connectionString: url });
  await pg.connect();
};
export const sql = async (text, values) => (await pg.query(text, values)).rows;
export const disconnect = () => pg.end();

const NOISE = new Set(['core.signingKey', 'core.pendingWakeUp', 'core._typeorm_migrations', 'core.upgradeMigration']);
let background = /^$/;
export const setBackgroundTables = (pattern) => { background = pattern; };
const versions = new Map(); // table -> Map(id -> xmin): what is known of every row of `core` and of the workspace schemas
let since = 0; // rows of older transactions are known
let journal = new Map(); // table -> { inserted, updated, deleted }
const journalOf = (table) => { if (!journal.has(table)) journal.set(table, { inserted: new Set(), updated: new Set(), deleted: new Set() }); return journal.get(table); };

/** Reads which rows changed since the last call into the journal and returns their number. A table is read whole only when rows of it are gone. */
export const refreshRows = async () => {
  const startedAt = Date.now();
  let found = 0;
  const [{ next }] = await sql('select (pg_snapshot_xmin(pg_current_snapshot())::text::bigint % 4294967296)::text as next');
  const tables = (await sql(`select n.nspname s, c.relname t from pg_class c join pg_namespace n on n.oid = c.relnamespace join pg_attribute a on a.attrelid = c.oid and a.attname = 'id' and not a.attisdropped
    where c.relkind = 'r' and (n.nspname = 'core' or n.nspname like 'workspace\\_%') order by 1, 2`)).map((x) => `${x.s}.${x.t}`).filter((t) => !NOISE.has(t) && !background.test(t));
  const quoted = (t) => t.split('.').map((x) => `"${x}"`).join('.');
  const { rows } = await pg.query({ text: tables.map((t, i) => `select ${i}::int, count(*)::int, array_agg(id::text || ' ' || xmin::text) filter (where xmin::text::bigint >= ${since}) from ${quoted(t)}`).join(' union all '), rowMode: 'array' });
  for (const [i, count, recent] of rows) {
    const table = tables[i];
    if (!versions.has(table)) versions.set(table, new Map());
    const known_ = versions.get(table);
    for (const line of recent ?? []) {
      const at = line.lastIndexOf(' '); const id = line.slice(0, at); const v = line.slice(at + 1);
      if (known_.get(id) === v) continue;
      found += 1;
      const j = journalOf(table);
      if (j.deleted.delete(id) || known_.has(id)) { if (!j.inserted.has(id)) j.updated.add(id); } else j.inserted.add(id);
      known_.set(id, v);
    }
    if (known_.size !== count) {
      const present = new Set((await sql(`select id::text from ${quoted(table)}`)).map((x) => x.id));
      for (const id of [...known_.keys()]) {
        if (present.has(id)) continue;
        found += 1;
        known_.delete(id);
        const j = journalOf(table);
        j.updated.delete(id);
        if (!j.inserted.delete(id)) j.deleted.add(id);
      }
    }
  }
  for (const table of [...versions.keys()]) if (!tables.includes(table) && versions.get(table).size) { found += 1; versions.get(table).forEach((_, id) => journalOf(table).deleted.add(id)); versions.delete(table); }
  since = Number(next);
  stats.versionsMs += Date.now() - startedAt;
  return found;
};
export const newJournal = () => { journal = new Map(); };

const contents = new Map(); // `${table}` -> Map(id -> row), of the small tables: what a row was before
export const loadContents = async (tables) => {
  for (const t of tables) { const [s, n] = t.split('.'); const rows = await sql(`select * from "${s}"."${n}"`); contents.set(t, new Map(rows.map((r) => [String(r.id), r]))); if (t === 'core.role') for (const r of rows) if (r.isSystemSideEffect) hiddenRoles.add(r.id); }
};

const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const shortTable = (t) => t.replace(/^workspace_[0-9a-z]+\./, 'workspace.');
// Behind every membership the worker keeps a hidden role ("Individual role of ...", `isSystemSideEffect`) for the rules of mail, calendar and
// inbox, and writes it minutes after the request that caused it. Those rows are not the answer to a request: they are left out here and in the frames.
export const ACCESS_TABLES = ['role', 'roleTarget', 'objectPermission', 'fieldPermission', 'rolePermissionFlag', 'rowLevelPermissionRule', 'rowLevelPermissionPredicate', 'rowLevelPermissionPredicateGroup'].map((t) => `core.${t}`);
const hiddenRoles = new Set();
export const isHiddenAccess = (row) => Boolean(row && (row.isSystemSideEffect === true && !row.nameSingular || hiddenRoles.has(row.roleId)));
const byContent = (a, b) => JSON.stringify(sortable(a)).localeCompare(JSON.stringify(sortable(b)));

const byName = (x) => `${known.has(x.id) ? x.id : names.get(x.id) ?? ''} ${JSON.stringify(sortable(x.set ?? x.row))}`;

/** The journal with the content of its rows. More than `limit` rows of a table are only counted. */
export const rowChanges = async ({ limit = 12 } = {}) => {
  const out = {};
  for (const [table, j] of [...journal].sort(([a], [b]) => (b === 'core.role') - (a === 'core.role') || a.localeCompare(b))) {
    const [s, t] = table.split('.');
    const cache = contents.get(table);
    const isAccess = ACCESS_TABLES.includes(table);
    const changed = [...j.inserted, ...j.updated];
    const rows = cache || changed.length <= 2 * limit ? new Map((await sql(`select * from "${s}"."${t}" where id::text = any($1)`, [changed])).map((r) => [String(r.id), r])) : new Map();
    if (table === 'core.role') for (const [id, r] of rows) if (r.isSystemSideEffect) hiddenRoles.add(id);
    const told = (id) => !isAccess || !isHiddenAccess(rows.get(id) ?? cache?.get(id));
    const inserted = [...j.inserted].filter(told); const updated = [...j.updated].filter(told); const deleted = [...j.deleted].filter(told);
    const entry = {};
    if (inserted.length > limit) entry.inserted = inserted.length;
    else if (inserted.length) entry.inserted = inserted.map((id) => rows.get(id) ?? { id }).sort(byContent);
    if (updated.length > limit) entry.updated = updated.length;
    else if (updated.length) {
      entry.updated = updated.filter((id) => rows.has(id)).map((id) => {
        const r = rows.get(id); const old = cache?.get(id);
        const set = Object.fromEntries(Object.entries(r).filter(([k, v]) => !old || !same(v, old[k])).map(([k, v]) => [k, old ? { from: old[k], to: v } : v]));
        if (Object.keys(set).length > 1) delete set.updatedAt; // now and then the server leaves it as it was
        return { id, ...(old ? { set } : { row: r }) };
      }).filter((u) => !(u.set && Object.keys(u.set).every((k) => k === 'lastActiveAt' || k === 'updatedAt') && t === 'userSession') && !(u.set && Object.keys(u.set).length === 0)).sort((a, b) => byName(a).localeCompare(byName(b)));
      if (!entry.updated.length) delete entry.updated;
    }
    if (deleted.length > limit) entry.deleted = deleted.length;
    else if (deleted.length) entry.deleted = deleted.map((id) => cache?.get(id) ?? { id }).sort(byContent);
    if (cache) {
      for (const [id, r] of rows) cache.set(id, r);
      for (const id of j.deleted) cache.delete(id);
    }
    if (Object.keys(entry).length) out[shortTable(table)] = entry;
  }
  return Object.fromEntries(Object.entries(out).sort(([a], [b]) => a.localeCompare(b)));
};
const sortable = (r) => Object.fromEntries(Object.entries(r).filter(([k, v]) => !(v instanceof Date) && !UUID_ONLY.test(String(v)) && !/hash|value|secret/i.test(k)));
const UUID_ONLY = /^[0-9a-f]{8}-[0-9a-f]{4}-/i;

// ---- what the reads answer differently ------------------------------------------------------------------------------------------

/** The differences of two answers: lists of objects are matched by `id`, others by place. */
export const differences = (a, b, at = '', out = []) => {
  if (same(a, b)) return out;
  const isObject = (x) => x !== null && typeof x === 'object' && !Array.isArray(x);
  if (Array.isArray(a) && Array.isArray(b)) {
    const keyed = [...a, ...b].every((x) => isObject(x) && (x.id || x.key || x.objectMetadataId));
    const keyOf = (x) => x.id ?? x.key ?? x.objectMetadataId;
    if (keyed && new Set(a.map(keyOf)).size === a.length && new Set(b.map(keyOf)).size === b.length) {
      const bs = new Map(b.map((x) => [keyOf(x), x])); const as = new Map(a.map((x) => [keyOf(x), x]));
      for (const [k, x] of as) if (bs.has(k)) differences(x, bs.get(k), `${at}[${k}]`, out); else out.push({ at: `${at}[${k}]`, gone: x });
      for (const [k, x] of bs) if (!as.has(k)) out.push({ at: `${at}[${k}]`, place: b.indexOf(x), new: x });
    } else if (a.every((x) => !isObject(x)) && b.every((x) => !isObject(x))) out.push({ at, from: a, to: b });
    else for (let i = 0; i < Math.max(a.length, b.length); i++) differences(a[i], b[i], `${at}[${i}]`, out);
    return out;
  }
  if (isObject(a) && isObject(b)) {
    for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) differences(a[k], b[k], at ? `${at}.${k}` : k, out);
    return out;
  }
  out.push({ at, from: a, to: b });
  return out;
};

// ---- the event stream of a second session -----------------------------------------------------------------------------------------

export class Stream {
  constructor(client) { this.client = client; this.frames = []; this.id = crypto.randomUUID(); this.lastAt = 0; }
  async open(signatures) {
    const body = JSON.stringify({ operationName: 'OnEventSubscription', query: DOCUMENTS.OnEventSubscription.query, variables: { eventStreamId: this.id } });
    await new Promise((resolve, reject) => {
      this.request = http.request({ host: REFERENCE.hostname, port: REFERENCE.port, path: '/metadata', method: 'POST',
        headers: { host: REFERENCE_HOST, 'content-type': 'application/json', accept: 'text/event-stream', 'x-locale': 'en', ...this.client.headers(), 'content-length': Buffer.byteLength(body) } }, (res) => {
        if (res.statusCode !== 200) { reject(new Error(`stream: HTTP ${res.statusCode}`)); return; }
        res.setEncoding('utf8');
        let text = '';
        res.on('data', (c) => {
          text += c;
          for (let i = text.indexOf('\n\n'); i >= 0; i = text.indexOf('\n\n')) {
            const block = text.slice(0, i); text = text.slice(i + 2);
            const data = block.split('\n').filter((l) => l.startsWith('data:')).map((l) => l.slice(5).trim()).join('\n');
            if (!data) continue;
            this.lastAt = Date.now();
            let parsed; try { parsed = JSON.parse(data); } catch { parsed = { notJson: data }; }
            const e = parsed?.data?.onEventSubscription;
            if (parsed.errors) this.frames.push({ errors: parsed.errors });
            for (const x of e?.objectRecordEventsWithQueryIds ?? []) this.frames.push({ record: x.objectRecordEvent });
            for (const x of e?.metadataEvents ?? []) this.frames.push({ metadata: x });
          }
        });
        res.on('end', () => { this.ended = true; this.frames.push({ ended: 'the server closed the stream' }); });
        res.on('error', () => { this.ended = true; });
        resolve();
      });
      this.request.on('error', (e) => { this.ended = true; reject(e); });
      this.request.end(body);
    });
    await sleep(1500);
    for (const [i, operationSignature] of signatures.entries()) {
      const r = await this.client.post('AddQueryToEventStream', { input: { eventStreamId: this.id, queryId: `watch-${i}`, operationSignature } });
      if (r.body?.data?.addQueryToEventStream !== true) throw new Error(`the stream did not take a query: ${JSON.stringify(r.body).slice(0, 300)}`);
    }
  }
  take() { const f = this.frames; this.frames = []; return f; }
  close() { this.request?.destroy(); }
}

// ---- mail -----------------------------------------------------------------------------------------------------------------------

/** The mail driver of this stack writes each mail to the worker's log: the file is that log, followed by the script that runs the tool. */
export class Mail {
  constructor(file) { this.file = file; this.at = fs.statSync(file).size; }
  take() {
    const size = fs.statSync(this.file).size;
    if (size === this.at) return [];
    const fd = fs.openSync(this.file, 'r');
    const buffer = Buffer.alloc(size - this.at);
    fs.readSync(fd, buffer, 0, buffer.length, this.at);
    fs.closeSync(fd);
    // eslint-disable-next-line no-control-regex
    const text = buffer.toString('utf8').replace(/\u001b\[[0-9;]*m/g, '');
    const out = [];
    for (const m of text.matchAll(/Sent email to: (.*)\nFrom: (.*)\nSubject: (.*)\nContent Text: ([\s\S]*?)\nContent HTML: ([\s\S]*?)(?=\n\[Nest\]|\n*$)/g)) {
      for (const h of m[0].matchAll(/(?:[?&;](?:\w*[tT]oken)=|\/reset-password\/)([\w.%-]{16,})/g)) secret(h[1], 'token of the mail');
      out.push({ to: m[1], from: m[2], subject: m[3], text: m[4], html: m[5].trim() });
    }
    if (out.length || !/Sent email to: /.test(text)) this.at = size;
    return out;
  }
  // The worker of a stack with little memory dies of a full heap now and then and needs minutes to come back; its work waits in the queue for it.
  async workerUp(seconds = 900) {
    for (let i = 0; i < seconds; i++) {
      const text = fs.readFileSync(this.file, 'utf8');
      const down = text.lastIndexOf('FATAL ERROR'); const up = text.lastIndexOf('Starting Nest application');
      if (down < 0 || up > down) { if (this.wasDown) { await sleep(15000); this.wasDown = false; } return; }
      if (!this.wasDown) { this.wasDown = true; stats.workerDeaths = (stats.workerDeaths ?? 0) + 1; }
      await sleep(1000);
    }
    throw new Error('the worker does not come back');
  }
  async wait(count = 1, seconds = 600) {
    const out = [];
    for (let i = 0; i < seconds * 2 && out.length < count; i++) { out.push(...this.take()); if (out.length < count) await sleep(500); }
    return out;
  }
}

/** Refuses to let anything secret-shaped out. */
export const assertClean = (text, where) => {
  for (const s of secrets.keys()) if (text.includes(s)) throw new Error(`${where}: a registered secret is still in the text`);
  if (/eyJ[\w-]{5,}/.test(text) || /sess_[\w-]{8,}/.test(text) || /Bearer\s+[\w-]{16,}/.test(text) || /\b[0-9a-f]{64}\b/.test(text) || /\$2[aby]\$\d\d\$[./A-Za-z0-9]{20,}/.test(text)) throw new Error(`${where}: a secret-shaped string is still in the text`);
};
