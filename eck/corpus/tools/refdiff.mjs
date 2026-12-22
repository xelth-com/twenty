// WP-071 stage 1b: the three-way comparison of the pinned pair of reference stacks - READS ONLY.
//
//   node eck/corpus/tools/refdiff.mjs --key-file <API key file> --out <dir> --phase digests-before|run|digests-after|report
//        [--v59 http://127.0.0.1:3431 --v59-host localhost:3430] [--b http://127.0.0.1:3441 --b-host localhost:3440]
//        [--sources corpus-v2.59.3,corpus-<release b>,group-by,permissions,sign-in] [--per-minute 40] [--budget-min 9]
//        [--control-percent 5] [--limit N] [--only <text of the operation or the case>] [--hit-dir <dir>]
//
// The pair: two stacks restored from ONE dump, one left on v2.59.3 and one upgraded to release b (`ECK_RELEASE_B`, default v2.65.1), no worker on either. Every recorded READ
// request of a set of sources is sent, as its recorded caller, to both, and three comparisons are kept apart:
//   (i)   drift: each frozen recording against the live answer of ITS release (a recording of v2.59.3 against v2.59.3, of v2.65.1 against v2.65.1);
//   (ii)  the release's change: v2.59.3 against v2.65.1 on the same input, in the classes
//           EQUAL | SHAPE (keys or types differ) | VALUE (same shape, other values) | SCHEMA-INVALID (the document is invalid on a schema:
//           classed, never counted as a changed answer) | UNANSWERED (no answer after two retries; stays in the denominator) | NONDET
//           (what differs is also different between two answers of the same side);
//   (iii) non-determinism: the two answers of one side to the same request sent twice. A request is sent a second time to both sides when
//         its first answers differ in (ii), and for a fixed share of the others (--control-percent) as a control.
// The comparison rules are those of the corpus (corpus/ignore.toml: ignored paths, normalisers), and a JWT-shaped string is one value; key
// order is not compared. The one rule NOT applied is `/data` (a key-order rule of the Rust comparator; this tool never compares key order, and the
// rule would hide a `data` that is null on one side).
//
// Data: every record object's digest (groupby-verdict.mjs `digestOf`: every row, soft-deleted ones included, every column) is read with the
// API key on both stacks before and after the run (`--phase digests-before` / `digests-after`; each phase appends to digests.jsonl); a chain whose
// digests moved makes the run VOID.
//
// The stacks are asked queries and GETs only: `assertRead` refuses any other document before a byte leaves; the only mutations of the process
// are the sign-in and sign-out of a caller, and every session opened is signed out in a `finally` (also on SIGINT/SIGTERM). A recorded request
// that is a mutation, or has no document to read, is skipped and counted. At most --per-minute requests a minute reach EACH stack (a hit file
// per stack in --hit-dir); at most ten failed sign-ins per stack. The API key is read from its file inside the program and never printed.
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { ECK, sleep, DEMO_PASSWORD } from './lib.mjs';
import { loadIntrospection, digestOf } from './groupby-verdict.mjs';

/** The release of the upgraded stack (`ECK_RELEASE_B`); the other stack is the v2.59.3 one it was upgraded from. */
export const RELEASE_B = process.env.ECK_RELEASE_B ?? 'v2.65.1';

// ---- the document: read or not ---------------------------------------------------------------------------------------------------------

const stripped = (doc) => String(doc).replace(/"""[\s\S]*?"""/g, '""').replace(/"(?:\\.|[^"\\])*"/g, '""').replace(/#[^\n]*/g, '').trim();

/** 'read' for a document with no mutation or subscription (an anonymous selection, a query, fragments), else 'mutation'. */
export const kindOfDocument = (doc) => {
  const d = stripped(doc);
  if (/\b(mutation|subscription)\b/.test(d)) return 'mutation';
  return /^(\{|query\b|fragment\b)/.test(d) ? 'read' : 'mutation'; // what is not clearly a query is never sent
};

/** Throws unless the request is a GET or a POST whose document is a read; `signIn` lets the two sign-in steps and the sign-out through. */
export const assertRead = ({ method, path: route, body }, { signIn = false } = {}) => {
  if (signIn) return;
  if (method === 'GET') {
    const q = new URL(route, 'http://x').searchParams.get('query');
    if (q && kindOfDocument(q) !== 'read') throw new Error('refused: a GET that carries a mutation');
    return;
  }
  if (method !== 'POST' || typeof body?.query !== 'string' || kindOfDocument(body.query) !== 'read') throw new Error(`refused: not a read (${method} ${String(route).slice(0, 40)})`);
};

const OPERATION_FIELD = /^(?:query\s*\w*\s*(?:\([^)]*\))?\s*)?\{\s*(\w+)/;
/** A short name for what a request asks: the operation name, else its first root field, else the REST route without its query string. */
export const operationOf = (input) => {
  if (input.method === 'GET') return `GET ${input.route.split('?')[0]}`;
  const q = input.body?.query;
  if (input.body?.operationName) return input.body.operationName;
  if (typeof q === 'string') { const m = OPERATION_FIELD.exec(stripped(q).replace(/\s+/g, ' ')); if (m) return `{ ${m[1]} }`; const n = /\b(?:query|fragment)\s+(\w+)/.exec(stripped(q)); if (n) return n[1]; }
  return '(anonymous)';
};

// ---- the corpus's comparison rules (corpus/ignore.toml) --------------------------------------------------------------------------------

/** The subset of TOML that ignore.toml uses: [[ignore]] and [[normalize]] tables of `key = "basic"` or `key = 'literal'` strings. */
export const parseIgnoreToml = (text) => {
  const out = { ignores: [], normalizers: [] };
  let cur = null;
  for (const raw of String(text).split('\n')) {
    const line = raw.trim();
    if (!line || line.startsWith('#')) continue;
    if (line === '[[ignore]]') { cur = {}; out.ignores.push(cur); continue; }
    if (line === '[[normalize]]') { cur = {}; out.normalizers.push(cur); continue; }
    const m = /^(\w+)\s*=\s*(.*)$/.exec(line);
    if (!m || !cur) continue;
    const v = m[2].trim();
    if (v.startsWith("'")) cur[m[1]] = v.slice(1, v.lastIndexOf("'"));
    else if (v.startsWith('"')) cur[m[1]] = JSON.parse(v.slice(0, v.lastIndexOf('"') + 1));
  }
  return {
    ignores: out.ignores.map((r) => ({ segments: r.path.split('/'), path: r.path, reason: r.reason })),
    normalizers: out.normalizers.map((r) => ({ regex: new RegExp(r.pattern, 'g'), replace: r.replace, reason: r.reason })),
  };
};
// Rules of this tool, added to the corpus's: a difference that two stacks have by being two stacks, not by being two releases.
const OWN_IGNORES = [
  { path: '/data/currentUserSessions', reason: 'the sessions listed are those signed in on THAT stack (their ids, addresses, times, and how many): two stacks hold different ones' },
  { path: '/data/currentUserSessions/**', reason: 'as above, below the list' },
];
export const loadRules = (file = path.join(ECK, 'corpus', 'ignore.toml')) => {
  const rules = parseIgnoreToml(fs.readFileSync(file, 'utf8'));
  rules.ignores.push(...OWN_IGNORES.map((r) => ({ ...r, segments: r.path.split('/') })));
  // the address a stack was told is its own (the pinned stacks 3430 and 3440, the recorded references 3410 and 3420) is not an answer of the release
  rules.normalizers.push({ regex: /localhost:34[0-9]0/g, replace: 'localhost:<stack>', reason: 'the public address of the stack that answered' });
  return rules;
};

const matchSegments = (pattern, segs) => {
  if (pattern.length === 0) return segs.length === 0;
  const [p, ...rest] = pattern;
  if (p === '**') { for (let n = 1; n <= segs.length; n++) if (segs.slice(0, n).every((s) => s !== '') && matchSegments(rest, segs.slice(n))) return true; return false; }
  if (segs.length === 0) return false;
  return (p === segs[0] || (p === '*' && segs[0] !== '')) && matchSegments(rest, segs.slice(1));
};
/** `*` is one non-empty segment, `**` one or more (the Rust comparator's rule). The `/data` rule is not applied: see the head of this file. */
export const ignored = (rules, p) => rules.ignores.some((r) => r.path !== '/data' && matchSegments(r.segments, p.split('/')));

const JWT = /eyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+/g;
/** Strings with a JWT-shaped part read `[redacted]` (as the recorder wrote them) and the normalisers applied, as the Rust comparator does. */
export const normalise = (value, rules) => {
  if (typeof value === 'string') { let s = value.replace(JWT, '[redacted]'); for (const n of rules.normalizers) s = s.replace(n.regex, n.replace); return s; }
  if (Array.isArray(value)) return value.map((x) => normalise(x, rules));
  if (value && typeof value === 'object') return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, normalise(v, rules)]));
  return value;
};

// ---- the difference of two JSON values ---------------------------------------------------------------------------------------------------

const typeOf = (v) => (v === null ? 'null' : Array.isArray(v) ? 'array' : typeof v);
const brief = (v) => { const s = JSON.stringify(v); return s === undefined ? '(absent)' : s.length > 160 ? `${s.slice(0, 157)}...` : s; };
const MAX_DIFFS = 400;

/**
 * Differences of two values as { path, kind, a, b }: `shape` where a key is on one side only or two values of different non-null types meet
 * (an object and an array, a string and a number); `value` for another scalar, a null against a value, or arrays of other lengths. Key order is
 * not compared; array elements are paired by position. At most MAX_DIFFS are kept; `truncated` tells.
 */
export const diffValues = (a, b, p = '', out = [], rules = null) => {
  if (out.length >= MAX_DIFFS) return out;
  if (rules && ignored(rules, p || '/')) return out;
  const ta = typeOf(a); const tb = typeOf(b);
  if (ta === 'object' && tb === 'object') {
    for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
      const inA = Object.prototype.hasOwnProperty.call(a, k); const inB = Object.prototype.hasOwnProperty.call(b, k);
      if (inA && inB) diffValues(a[k], b[k], `${p}/${k}`, out, rules);
      else if (!(rules && ignored(rules, `${p}/${k}`))) out.push({ path: `${p}/${k}`, kind: 'shape', a: inA ? brief(a[k]) : '(absent)', b: inB ? brief(b[k]) : '(absent)' });
    }
    return out;
  }
  if (ta === 'array' && tb === 'array') {
    if (a.length !== b.length) out.push({ path: p || '/', kind: 'value', a: `${a.length} items`, b: `${b.length} items` });
    for (let i = 0; i < Math.min(a.length, b.length); i++) diffValues(a[i], b[i], `${p}/${i}`, out, rules);
    return out;
  }
  if (ta !== tb) out.push({ path: p || '/', kind: ta === 'null' || tb === 'null' ? 'value' : 'shape', a: brief(a), b: brief(b) });
  else if (a !== b) out.push({ path: p || '/', kind: 'value', a: brief(a), b: brief(b) });
  return out;
};

// ---- an answer, and what it says about the schema -----------------------------------------------------------------------------------------

/** A document refused by the schema (GraphQL validation, or a variable that does not coerce): an answer about the document, not the data. */
const VALIDATION_MESSAGE = /^Cannot query field|^Unknown (type|argument|directive|fragment)|^Field "[^"]+" (of type [^ ]+ )?(must have a selection|argument "[^"]+" of type)|is not defined by type|^Variable "\$[^"]+" (of type|got invalid value|of required type)|^Argument "[^"]+" of required type|^Fragment "[^"]+" cannot be spread|^Expected value of type|Syntax Error/;
export const validationFailure = (answer) => {
  const errors = Array.isArray(answer?.body?.errors) ? answer.body.errors : [];
  return errors.length > 0 && errors.some((e) => e?.extensions?.code === 'GRAPHQL_VALIDATION_FAILED' || VALIDATION_MESSAGE.test(String(e?.message ?? '')));
};
/** The answer v2.65.1 gives to a request whose `x-app-version` header is not its own version (a frontend of another release). */
export const isAppVersionMismatch = (answer) => (Array.isArray(answer?.body?.errors) ? answer.body.errors : []).some((e) => e?.extensions?.code === 'APP_VERSION_MISMATCH');
export const isUnanswered = (answer) => !answer || answer.unanswered === true || answer.status === undefined;

const view = (answer, rules) => ({ status: answer.status, body: normalise(answer.body ?? null, rules) });
const diffAnswers = (x, y, rules) => {
  const d = diffValues(view(x, rules).body, view(y, rules).body, '', [], rules);
  if (x.status !== y.status) d.unshift({ path: '(status)', kind: 'shape', a: String(x.status), b: String(y.status) });
  return d;
};
const overlaps = (p, q) => p === q || p.startsWith(`${q}/`) || q.startsWith(`${p}/`);

/**
 * The class of (ii) for one input from its answers: a1/b1 first answers of the v2.59.3 and v2.65.1 stacks, a2/b2 their second answers where
 * there are any. `nondet` lists the paths where one side differs from itself. Order of the decision: UNANSWERED, SCHEMA-INVALID, EQUAL,
 * NONDET (every difference lies where a side differs from itself), SHAPE (any shape difference left), VALUE.
 */
export const classifyPair = ({ a1, b1, a2 = null, b2 = null }, rules) => {
  if (isUnanswered(a1) || isUnanswered(b1)) return { cls: 'UNANSWERED', diffs: [], unansweredSides: [isUnanswered(a1) && 'v2.59.3', isUnanswered(b1) && RELEASE_B].filter(Boolean), nondet: { a: [], b: [] } };
  const nd = (x, y) => (x && y && !isUnanswered(x) && !isUnanswered(y) ? diffAnswers(x, y, rules).map((d) => d.path) : []);
  const nondet = { a: nd(a1, a2), b: nd(b1, b2) };
  const va = validationFailure(a1); const vb = validationFailure(b1);
  const diffs = diffAnswers(a1, b1, rules);
  if (va !== vb) return { cls: 'SCHEMA-INVALID', rejectedBy: va ? 'v2.59.3' : RELEASE_B, diffs, nondet };
  if (diffs.length === 0) return { cls: 'EQUAL', diffs, nondet };
  if (va && vb) return { cls: 'SCHEMA-INVALID', rejectedBy: 'both', diffs, nondet };
  const wobble = [...nondet.a, ...nondet.b];
  const left = diffs.filter((d) => !wobble.some((w) => overlaps(d.path, w)));
  if (wobble.length && left.length === 0) return { cls: 'NONDET', diffs, nondet };
  return { cls: left.some((d) => d.kind === 'shape') ? 'SHAPE' : 'VALUE', diffs: left, nondet, truncated: diffs.length >= MAX_DIFFS };
};

/** Drift (i): a frozen recording { status, body } against the live first answer of its own release. */
export const classifyDrift = (frozen, live, rules) => {
  if (isUnanswered(live)) return { cls: 'UNANSWERED', diffs: [] };
  if (!frozen || frozen.body === undefined) return { cls: 'NO-RECORDING', diffs: [] };
  const diffs = diffAnswers({ status: frozen.status ?? live.status, body: frozen.body }, live, rules);
  if (validationFailure(live) !== validationFailure({ body: frozen.body })) return { cls: 'SCHEMA-INVALID', diffs };
  return { cls: diffs.length === 0 ? 'EQUAL' : diffs.some((d) => d.kind === 'shape') ? 'SHAPE' : 'VALUE', diffs };
};

/** Whether a first-round result is sent a second time to both sides: every difference, and a fixed share of the equal ones as a control. */
export const needsSecond = (cls, id, controlPercent) => (cls === 'SHAPE' || cls === 'VALUE' || cls === 'NONDET' ? true : cls === 'EQUAL' && Number.parseInt(crypto.createHash('sha1').update(id).digest('hex').slice(0, 6), 16) % 100 < controlPercent);

// ---- the recorded requests -------------------------------------------------------------------------------------------------------------

const walk = (dir) => fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.join(dir, e.name)) : [path.join(dir, e.name)]));
const stable = (v) => JSON.stringify(v, (k, x) => (x && typeof x === 'object' && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([p], [q]) => (p < q ? -1 : 1))) : x));
const idOf = (input) => crypto.createHash('sha1').update(stable([input.cred, input.method, input.route, input.body ?? null, input.headers ?? {}])).digest('hex').slice(0, 16);

export const SOURCES = ['corpus-v2.59.3', `corpus-${RELEASE_B}`, 'group-by', 'permissions', 'sign-in'];
const REPLAYED_HEADERS = ['content-type', 'accept', 'x-locale', 'x-app-version', 'x-twenty-session-cookie'];
const CALLERS = { admin: 'jane.austen@apple.dev', member: 'jony.ive@apple.dev', guest: 'phil.schiler@apple.dev', demo: 'tim@apple.dev' };
const callerName = (s) => String(s ?? '').split(' ')[0];

/** Sign-in cases whose credential cannot be made again without a mutation or a wait: the case file prefix -> why. */
const NOT_REPRODUCIBLE = { 64: 'a token past its expiry', 67: 'a key revoked after the recording', 68: 'a key revoked after the recording', 78: 'a token past its expiry' };
const TAMPERED = { 59: 'key-last-char', '59b': 'key-middle-char', '59c': 'key-claims-char', 60: 'garbage', 61: 'alg-none', 62: 'session-as-bearer', 18: 'session-as-bearer' };
const DEAD = { 43: 'dead-cookie', 44: 'dead-bearer', 49: 'dead-bearer' };

/** The credential of a sign-in case, from the placeholders its file keeps in place of the secret. */
const signInCredential = (file, headers) => {
  const prefix = /^(\d+[a-z]?)-/.exec(path.basename(file))?.[1] ?? '';
  const num = String(Number.parseInt(prefix, 10));
  if (NOT_REPRODUCIBLE[num]) return { skip: NOT_REPRODUCIBLE[num] };
  const cookie = headers.cookie; const auth = headers.authorization;
  const cred = {};
  if (cookie) {
    const name = /^([^=]+)=/.exec(cookie)[1];
    cred.cookie = { name, value: DEAD[num] === 'dead-cookie' ? 'dead' : num === '20' ? 'malformed' : num === '21' ? 'unknown' : 'live' };
  }
  if (auth) {
    const kind = DEAD[prefix] === 'dead-bearer' || DEAD[num] === 'dead-bearer' ? 'dead' : TAMPERED[prefix] ?? TAMPERED[num]
      ?? (/<jwt [^>]*claims=\[[^\]]*"userId"/.test(auth) ? 'access' : /<jwt /.test(auth) ? 'key' : 'garbage');
    cred.bearer = kind;
  }
  return cred;
};

const recordedFrozen = (r) => (r && r.body !== undefined ? { status: r.status, body: r.body } : null);

/**
 * The inputs of the sources: [{ id, cred, method, route, headers, body, sources: [{ source, ref, side, frozen }] }] (one per distinct request;
 * the same request in two recordings lists both), the requests that are not sent with a reason, and how many requests each source holds.
 */
export const loadInputs = (eck = ECK, names = SOURCES) => {
  const inputs = new Map(); const skipped = []; const held = {};
  const add = (source, ref, side, input, frozen) => {
    held[source] = (held[source] ?? 0) + 1;
    const kind = input.method === 'GET' ? 'read' : typeof input.body?.query === 'string' ? kindOfDocument(input.body.query) : 'no-document';
    if (kind !== 'read') { skipped.push({ source, ref, reason: kind === 'mutation' ? 'mutation' : 'no document to read (a REST write or a note)' }); return; }
    input.id = idOf(input);
    const e = inputs.get(input.id) ?? { ...input, sources: [] };
    e.sources.push({ source, ref, side, frozen });
    inputs.set(input.id, e);
  };
  for (const name of names) {
    if (name.startsWith('corpus-')) {
      const rel = name.slice('corpus-'.length);
      const dir = path.join(eck, 'corpus', rel);
      for (const f of fs.readdirSync(dir).filter((x) => x.endsWith('.jsonl')).sort()) {
        for (const line of fs.readFileSync(path.join(dir, f), 'utf8').split('\n').filter(Boolean)) {
          const rec = JSON.parse(line); const r = rec.request;
          const headers = Object.fromEntries(REPLAYED_HEADERS.filter((h) => r.headers?.[h] !== undefined).map((h) => [h, r.headers[h]]));
          const route = r.query ? `${r.path}?${r.query}` : r.path;
          const body = r.method === 'GET' ? undefined : r.body ?? undefined;
          add(name, `${f}#${rec.seq}`, rel === 'v2.59.3' ? 'v2.59.3' : RELEASE_B, { cred: { cookie: { name: 'twenty-session', value: 'live' } }, method: r.method, route, headers, body }, recordedFrozen(rec.response));
        }
      }
    } else if (name === 'group-by' || name === 'permissions') {
      const base = path.join(eck, 'contract', 'v2.59.3', name);
      const dirs = name === 'group-by' ? fs.readdirSync(base, { withFileTypes: true }).filter((e) => e.isDirectory() && e.name !== 'schema').map((e) => e.name) : ['A-fields', 'A-records', 'A-relations', 'A-system', 'B-viewer-scoped', 'check'];
      for (const d of dirs) {
        for (const f of fs.readdirSync(path.join(base, d)).filter((x) => x.endsWith('.json')).sort()) {
          const j = JSON.parse(fs.readFileSync(path.join(base, d, f), 'utf8'));
          const r = j.request;
          if (!r) continue;
          const ref = `${name}/${d}/${f}`;
          const cookieControl = d === 'check';
          if (cookieControl && !/^check\.cookie-control\./.test(j.case ?? '')) continue; // the other check files are notes derived from the recordings, not requests
          const caller = callerName(j.caller);
          const cred = cookieControl ? { cookie: { name: 'twenty-session', value: 'live' } } : { bearer: caller === 'key' ? 'key' : 'session', caller };
          const route = r.route ?? '/graphql';
          const headers = cookieControl ? { 'x-twenty-session-cookie': '1' } : {};
          const frozen = recordedFrozen(j.response);
          if (r.method === 'GET') add(name === 'permissions' ? `permissions/${d}` : name, ref, 'v2.59.3', { cred, method: 'GET', route, headers }, frozen);
          else if (typeof r.query === 'string') add(name === 'permissions' ? `permissions/${d}` : name, ref, 'v2.59.3', { cred, method: 'POST', route, headers, body: { query: r.query, variables: r.variables ?? {}, ...(r.operationName ? { operationName: r.operationName } : {}) } }, frozen);
          else add(name === 'permissions' ? `permissions/${d}` : name, ref, 'v2.59.3', { cred, method: r.method, route, headers, body: r.body ?? null }, frozen);
        }
      }
    } else if (name === 'sign-in') {
      const base = path.join(eck, 'contract', 'v2.59.3', 'sign-in');
      for (const f of fs.readdirSync(base).filter((x) => x.endsWith('.json') && !x.startsWith('summary')).sort()) {
        const j = JSON.parse(fs.readFileSync(path.join(base, f), 'utf8'));
        const r = j.request;
        if (!r) continue;
        const h = r.headers ?? {};
        const cred = signInCredential(f, h);
        const ref = `sign-in/${f}`;
        const headers = Object.fromEntries(Object.entries(h).filter(([k]) => !['cookie', 'authorization', 'host', 'content-length'].includes(k)));
        const input = { method: r.method, route: r.route, headers, body: r.method === 'GET' ? undefined : r.body };
        if (cred.skip) { held['sign-in'] = (held['sign-in'] ?? 0) + 1; skipped.push({ source: 'sign-in', ref, reason: `credential not reproducible without a mutation or a wait: ${cred.skip}` }); continue; }
        add('sign-in', ref, 'v2.59.3', { ...input, faithful: true, cred }, recordedFrozen(j.response));
      }
    }
  }
  return { inputs: [...inputs.values()], skipped, held };
};

// ---- the stacks ------------------------------------------------------------------------------------------------------------------------

const hitPace = ({ file, perMinute }) => {
  let last = 0;
  const gap = Math.ceil(60000 / perMinute);
  return async () => {
    for (;;) {
      const now = Date.now();
      let hits = [];
      try { hits = fs.readFileSync(file, 'utf8').split('\n').filter(Boolean).map(Number).filter((t) => now - t < 60000); } catch { /* none yet */ }
      const wait = last + gap - now;
      if (hits.length < perMinute && wait <= 0) { try { fs.writeFileSync(file, [...hits, now].join('\n') + '\n'); } catch { /* counted next time */ } last = now; return; }
      await sleep(Math.max(100, wait > 0 ? wait : hits[0] + 60000 - now + 100));
    }
  };
};

const once = (url, host, method, route, headers, payload) => new Promise((resolve, reject) => {
  const req = http.request({ host: url.hostname, port: url.port, path: route, method, agent: false, timeout: 120000,
    headers: { host, ...headers, ...(payload === undefined ? {} : { 'content-length': Buffer.byteLength(payload) }) } }, (res) => {
    const chunks = [];
    res.on('data', (c) => chunks.push(c));
    res.on('end', () => {
      const text = Buffer.concat(chunks).toString('utf8');
      let body; try { body = text === '' ? null : JSON.parse(text); } catch { body = { __notJson: text.slice(0, 600) }; }
      resolve({ status: res.statusCode, headers: res.headers, body });
    });
  });
  req.on('timeout', () => req.destroy(new Error('timeout')));
  req.on('error', reject);
  req.end(payload);
});

const EXPIRED = /Token has expired|jwt expired/i;
const sessionExpired = (r) => (Array.isArray(r?.body?.errors) ? r.body.errors : []).some((e) => EXPIRED.test(String(e?.message ?? '')));
const SESSION_RENEW_MS = 20 * 60 * 1000;
const GARBAGE_BEARER = 'x3Kq9ZpLm0Wd2RtYa7'; // 18 characters, not a token (sign-in case 60)

/** One stack: paced calls, sessions of the seed's callers, the key. `signedOut` counts the sessions closed. */
export const makeStack = ({ name, url, host, key, perMinute, hitFile }) => {
  const base = new URL(url);
  const origin = `http://${host}`;
  const pace = hitFile ? hitPace({ file: hitFile, perMinute }) : async () => {};
  const stats = { requests: 0, retries: 0, failedSignIns: 0, signIns: 0, signOuts: 0 };
  const sessions = {};
  const dead = {};
  const call = async ({ method = 'POST', route, headers = {}, body, rawPayload, signIn = false }) => {
    const payload = rawPayload !== undefined ? rawPayload : body === undefined ? undefined : JSON.stringify(body);
    assertRead({ method, path: route, body }, { signIn });
    const hdrs = Object.fromEntries(Object.entries({ ...(payload !== undefined ? { 'content-type': 'application/json' } : {}), ...headers }).filter(([, v]) => v !== undefined));
    let last;
    for (let attempt = 0; attempt < 3; attempt++) { // the first try and two retries
      await pace();
      stats.requests += 1;
      try {
        const r = await once(base, host, method, route, hdrs, payload);
        if (r.status >= 500 || r.status === 429) { last = { status: r.status, body: r.body, unanswered: true, why: `HTTP ${r.status}` }; if (attempt < 2) { stats.retries += 1; await sleep(attempt === 0 ? 8000 : 20000); continue; } return last; }
        return r;
      } catch (e) {
        last = { unanswered: true, why: String(e.cause?.code ?? e.message).slice(0, 80) };
        if (attempt < 2) { stats.retries += 1; await sleep(attempt === 0 ? 8000 : 20000); }
      }
    }
    return last;
  };
  const gqlHeaders = (extra = {}) => ({ origin, accept: 'application/json', 'x-locale': 'en', ...extra });
  const signIn = async (email) => {
    if (stats.failedSignIns >= 10) throw new Error(`${name}: the budget of failed sign-ins is spent`);
    const a = await call({ route: '/metadata', headers: gqlHeaders(), signIn: true, body: { query: `mutation { getLoginTokenFromCredentials(email: ${JSON.stringify(email)}, password: ${JSON.stringify(DEMO_PASSWORD)}, origin: ${JSON.stringify(origin)}) { loginToken { token } } }`, variables: {} } });
    const lt = a.body?.data?.getLoginTokenFromCredentials?.loginToken?.token;
    if (!lt) { stats.failedSignIns += 1; throw new Error(`${name}: sign-in of ${email} failed: ${a.body?.errors?.[0]?.extensions?.code ?? a.status}`); }
    const b = await call({ route: '/metadata', headers: gqlHeaders({ 'x-twenty-session-cookie': '1' }), signIn: true, body: { query: `mutation { getAuthTokensFromLoginToken(loginToken: ${JSON.stringify(lt)}, origin: ${JSON.stringify(origin)}) { tokens { accessOrWorkspaceAgnosticToken { token } } } }`, variables: {} } });
    const token = b.body?.data?.getAuthTokensFromLoginToken?.tokens?.accessOrWorkspaceAgnosticToken?.token;
    const cookies = (b.headers?.['set-cookie'] ?? []).map((l) => l.split(';')[0]).filter((c) => /^(__Host-)?twenty-session=/.test(c));
    if (!token || cookies.length === 0) { stats.failedSignIns += 1; throw new Error(`${name}: sign-in of ${email}: the exchange failed`); }
    stats.signIns += 1;
    return { token, cookie: cookies.join('; '), cookieValue: cookies[0].slice(cookies[0].indexOf('=') + 1), at: Date.now() };
  };
  const signOut = async (s) => {
    const r = await call({ route: '/metadata', headers: gqlHeaders({ cookie: s.cookie, 'x-twenty-session-cookie': '1' }), signIn: true, body: { query: 'mutation SignOut($refreshToken: String) { signOut(refreshToken: $refreshToken) }', variables: {} } });
    if (r.body?.data?.signOut === true) stats.signOuts += 1;
    return r.body?.data?.signOut === true;
  };
  const session = async (caller, { renew = false } = {}) => {
    const s = sessions[caller];
    if (s && !renew && Date.now() - s.at < SESSION_RENEW_MS) return s;
    if (s) { try { await signOut(s); } catch (e) { console.error(`${name}: sign-out of ${caller} failed: ${e.message}`); } delete sessions[caller]; }
    sessions[caller] = await signIn(CALLERS[caller]);
    return sessions[caller];
  };
  /** A session that was signed out at once: its cookie and token are well-formed and no longer accepted. */
  const deadSession = async () => {
    if (!dead.s) { const s = await signIn(CALLERS.demo); await signOut(s); dead.s = s; }
    return dead.s;
  };
  const signOutAll = async () => {
    for (const [caller, s] of Object.entries(sessions)) {
      try { if (!(await signOut(s))) console.error(`${name}: sign-out of ${caller}: the server did not say true`); } catch (e) { console.error(`${name}: sign-out of ${caller} failed: ${e.message}`); }
      delete sessions[caller];
    }
  };
  /** The headers and the route of an input as this stack is sent it: its own host and origin, the credential made from the input's `cred`. */
  const prepare = async (input, { renew = false } = {}) => {
    const swap = (v) => String(v).replace(/localhost:3410/gi, (m) => (m === m.toUpperCase() ? host.toUpperCase() : host));
    const headers = {};
    for (const [k, v] of Object.entries(input.headers ?? {})) headers[k] = k === 'origin' ? swap(v) : v;
    const cred = input.cred ?? {};
    if (!input.faithful) { // a sign-in case keeps its recorded headers whole (some have no Origin on purpose)
      headers.origin = origin;
      if (!('accept' in headers)) headers.accept = 'application/json';
      if (!('x-locale' in headers)) headers['x-locale'] = 'en';
    }
    const bearer = cred.bearer;
    const caller = cred.caller ?? 'demo';
    if (cred.cookie) {
      const s = cred.cookie.value === 'dead' ? await deadSession() : await session(cred.cookie.caller ?? 'demo', { renew });
      const v = cred.cookie.value === 'live' || cred.cookie.value === 'dead' ? s.cookieValue : cred.cookie.value === 'malformed' ? 'Zm9vYmFyYmF6cXV4MTIzNDU2' : `sess_${'A'.repeat(43)}`;
      headers.cookie = `${cred.cookie.name}=${v}`;
    }
    if (bearer) {
      let t;
      if (bearer === 'session') t = (await session(caller, { renew })).token;
      else if (bearer === 'key') t = key;
      else if (bearer === 'access') t = (await session('demo', { renew })).token;
      else if (bearer === 'dead') t = (await deadSession()).token;
      else if (bearer === 'session-as-bearer') t = (await session('demo', { renew })).cookieValue;
      else if (bearer === 'garbage') t = GARBAGE_BEARER;
      else if (bearer === 'key-last-char') t = key.slice(0, -1) + (key.endsWith('A') ? 'B' : 'A');
      else if (bearer === 'key-middle-char') { const i = key.lastIndexOf('.') + 10; t = key.slice(0, i) + (key[i] === 'A' ? 'B' : 'A') + key.slice(i + 1); }
      else if (bearer === 'key-claims-char') { const i = key.indexOf('.') + 20; t = key.slice(0, i) + (key[i] === 'A' ? 'B' : 'A') + key.slice(i + 1); }
      else if (bearer === 'alg-none') { const [, p] = key.split('.'); t = `${Buffer.from('{"alg":"none","typ":"JWT"}').toString('base64url')}.${p}.`; }
      else throw new Error(`unknown credential ${bearer}`);
      headers.authorization = `Bearer ${t}`;
    }
    return headers;
  };
  /** One recorded request. A session that the server says has expired is renewed once. */
  const ask = async (input, { ownVersion = false } = {}) => {
    const send = async (renew) => {
      const headers = await prepare(input, { renew });
      if (ownVersion && 'x-app-version' in headers) headers['x-app-version'] = name; // as the frontend of THIS release would send it
      return call({ method: input.method, route: input.route, headers, body: input.method === 'GET' ? undefined : input.body });
    };
    let r = await send(false);
    const live = !!(input.cred?.cookie?.value === 'live' || input.cred?.bearer === 'session' || input.cred?.bearer === 'access');
    if (live && sessionExpired(r)) r = await send(true);
    return r.unanswered ? { unanswered: true, status: r.status, why: r.why } : { status: r.status, body: r.body };
  };
  const readPage = (query, variables) => call({ route: '/graphql', headers: gqlHeaders({ authorization: `Bearer ${key}` }), body: { query, variables } });
  return { name, url, host, origin, stats, call, ask, signOutAll, readPage, sessions };
};

// ---- digests ---------------------------------------------------------------------------------------------------------------------------

/** The digests of every record object a schema has, read with the key: { plural: { ok, rows, sha256 } | { ok: false, error } }. */
export const digestAll = async ({ stack, introFile, only = null, maxPages = 400 }) => {
  const intro = loadIntrospection(introFile);
  const out = {};
  for (const plural of [...intro.typeOfPlural.keys()].sort()) {
    if (only && !only.includes(plural)) continue;
    out[plural] = await digestOf({ plural, intro, readPage: (q, v) => stack.readPage(q, v), maxPages });
  }
  return out;
};

/** The chain of digests of one side: which objects moved between two neighbouring entries, which could not be read whole. */
export const digestChain = (entries) => {
  const moved = new Set(); const unread = new Set();
  for (const e of entries) for (const [p, d] of Object.entries(e.digests)) if (!d.ok) unread.add(p);
  for (let i = 1; i < entries.length; i++) {
    for (const [p, d] of Object.entries(entries[i].digests)) {
      const b = entries[i - 1].digests[p];
      if (d.ok && b?.ok && (b.sha256 !== d.sha256 || b.rows !== d.rows)) moved.add(p);
    }
  }
  return { moved: [...moved].sort(), unread: [...unread].sort() };
};

// ---- the report ------------------------------------------------------------------------------------------------------------------------

const CLASSES = ['EQUAL', 'SHAPE', 'VALUE', 'SCHEMA-INVALID', 'UNANSWERED', 'NONDET'];
const typeName = (v) => (v === '(absent)' ? 'absent' : v === 'null' ? 'null' : v.startsWith('"') ? 'string' : v.startsWith('{') ? 'object' : v.startsWith('[') ? 'array' : v === 'true' || v === 'false' ? 'boolean' : 'number');
const wild = (p) => p.replace(/\/\d+(?=\/|$)/g, '/*');

/**
 * What a finished run says, from the per-input results ({ cls, sources, op, diffs, drift, ... }). Per source: the count of every class of (ii) and of
 * drift (i); the SHAPE/VALUE differences grouped by operation, wild-carded path and the pair of values; the SCHEMA-INVALID operations; (iii).
 */
export const summarize = (results, { skipped = [], held = {}, digests = null } = {}) => {
  const bySource = {}; const driftBySource = {};
  const slot = (o, s) => (o[s] ??= {});
  for (const r of results) {
    for (const s of r.sources) {
      slot(bySource, s.source)[r.cls] = (bySource[s.source][r.cls] ?? 0) + 1;
      const d = r.drift?.find((x) => x.ref === s.ref);
      if (d) slot(driftBySource, s.source)[d.cls] = (driftBySource[s.source][d.cls] ?? 0) + 1;
    }
  }
  const versionRefused = {};
  for (const r of results) for (const [side, refused] of Object.entries(r.appVersionMismatch ?? {})) if (refused) for (const src of new Set(r.sources.map((x) => x.source))) { versionRefused[src] ??= {}; versionRefused[src][side] = (versionRefused[src][side] ?? 0) + 1; }
  const byClass = Object.fromEntries(CLASSES.map((c) => [c, results.filter((r) => r.cls === c).length]));
  const causes = new Map();
  for (const r of results.filter((x) => x.cls === 'SHAPE' || x.cls === 'VALUE')) {
    for (const d of r.diffs) {
      const key = [d.kind, r.op, wild(d.path), d.kind === 'shape' ? `${typeName(d.a)} | ${typeName(d.b)}` : ''].join(' ~ ');
      const c = causes.get(key) ?? { kind: d.kind, op: r.op, path: wild(d.path), requests: new Set(), count: 0, pairs: new Map() };
      c.requests.add(r.id); c.count += 1; causes.set(key, c);
      c.pairs.set(`${d.a} | ${d.b}`, (c.pairs.get(`${d.a} | ${d.b}`) ?? 0) + 1);
    }
  }
  const schemaInvalid = {};
  for (const r of results.filter((x) => x.cls === 'SCHEMA-INVALID')) { const k = `${r.op} | rejected by ${r.rejectedBy}`; schemaInvalid[k] = (schemaInvalid[k] ?? 0) + 1; }
  const resent = results.filter((r) => r.resent);
  const nondet = {
    resent: resent.length,
    controls: resent.filter((r) => r.control).length,
    sideDiffers: resent.filter((r) => r.nondet.a.length || r.nondet.b.length).length,
    v59Differs: resent.filter((r) => r.nondet.a.length).length,
    v65Differs: resent.filter((r) => r.nondet.b.length).length,
    controlsDiffering: resent.filter((r) => r.control && (r.nondet.a.length || r.nondet.b.length)).length,
  };
  const skippedBy = {};
  for (const s of skipped) { skippedBy[s.source] ??= {}; skippedBy[s.source][s.reason] = (skippedBy[s.source][s.reason] ?? 0) + 1; }
  return { inputs: results.length, appVersionRefused: versionRefused, held, skipped: skippedBy, byClass, bySource, driftBySource, nondet, schemaInvalid, causes: [...causes.values()].map((c) => ({ kind: c.kind, op: c.op, path: c.path, count: c.count, requests: c.requests.size, distinctPairs: c.pairs.size, examples: [...c.pairs].sort((p, q) => q[1] - p[1]).slice(0, 3).map(([k, n]) => ({ ab: k, n })) })).sort((p, q) => q.requests - p.requests), digests };
};

// ---- the run -----------------------------------------------------------------------------------------------------------------------------

/** The stored answers by id; a later line of the same id (the `versioned` answers) adds to the earlier one. */
const loadAnswers = (file) => { const m = new Map(); for (const l of readJsonl(file)) m.set(l.id, { ...(m.get(l.id) ?? {}), ...l }); return m; };
const readJsonl = (file) => (fs.existsSync(file) ? fs.readFileSync(file, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)) : []);

/** The result of one input from its stored answers. */
export const resultOf = (input, answers, rules) => {
  const mismatch = { 'v2.59.3': isAppVersionMismatch(answers.a[0]), [RELEASE_B]: isAppVersionMismatch(answers.b[0]) };
  const used = answers.versioned ?? answers; // a request a stack refused for its version header is judged on its answer to the request with that stack's own version
  const [a1, a2] = used.a; const [b1, b2] = used.b;
  const pair = classifyPair({ a1, b1, a2, b2 }, rules);
  const firstCls = classifyPair({ a1, b1 }, rules).cls;
  const resent = !!(a2 && b2);
  const drift = [];
  for (const s of input.sources) {
    const live = s.side === 'v2.59.3' ? a1 : b1;
    const d = classifyDrift(s.frozen, live, rules);
    drift.push({ ref: s.ref, source: s.source, side: s.side, cls: d.cls, nDiffs: d.diffs.length, diffs: d.diffs.slice(0, 6) });
  }
  return {
    id: input.id, op: operationOf(input), sources: input.sources.map((s) => ({ source: s.source, ref: s.ref, side: s.side })), caller: input.cred?.caller ?? (input.cred?.cookie ? 'demo (cookie)' : input.cred?.bearer ?? 'none'),
    cls: pair.cls, rejectedBy: pair.rejectedBy, unansweredSides: pair.unansweredSides, diffs: pair.diffs.slice(0, 40), nDiffs: pair.diffs.length, truncated: !!pair.truncated,
    appVersionMismatch: mismatch, ownVersion: !!answers.versioned,
    nondet: { a: pair.nondet.a.slice(0, 10), b: pair.nondet.b.slice(0, 10) }, resent, control: resent && firstCls === 'EQUAL', drift,
    ...(pair.cls === 'UNANSWERED' ? { why: { a: a1?.why ?? a1?.status, b: b1?.why ?? b1?.status } } : {}),
  };
};

const arg = (argv, n, d) => { const i = argv.indexOf(`--${n}`); return i >= 0 ? argv[i + 1] : d; };

const main = async (argv) => {
  const out = path.resolve(arg(argv, 'out', ''));
  const keyFile = arg(argv, 'key-file', '');
  const phase = arg(argv, 'phase', '');
  if (!arg(argv, 'out', '') || !phase) throw new Error('usage: refdiff.mjs --key-file <file> --out <dir> --phase digests-before|run|digests-after|report [--budget-min 9] [--per-minute 40]');
  fs.mkdirSync(out, { recursive: true });
  const perMinute = Math.min(40, Math.max(1, Number(arg(argv, 'per-minute', '40'))));
  const names = arg(argv, 'sources', SOURCES.join(',')).split(',');
  const controlPercent = Number(arg(argv, 'control-percent', '5'));
  const hitDir = path.resolve(arg(argv, 'hit-dir', out));
  const rules = loadRules();
  const answersFile = path.join(out, 'answers.jsonl');
  const only = arg(argv, 'only', ''); const limit = Number(arg(argv, 'limit', '0'));
  const loaded = loadInputs(ECK, names);
  let inputs = loaded.inputs.filter((i) => !only || operationOf(i).includes(only) || i.sources.some((s) => s.ref.includes(only)));
  if (limit) inputs = inputs.slice(0, limit);

  if (phase === 'report') {
    const answered = loadAnswers(answersFile);
    const results = inputs.filter((i) => answered.has(i.id)).map((i) => resultOf(i, answered.get(i.id), rules));
    const digestEntries = readJsonl(path.join(out, 'digests.jsonl'));
    const chains = { v2_59_3: digestChain(digestEntries.filter((e) => e.side === 'v2.59.3')), upgraded: digestChain(digestEntries.filter((e) => e.side === RELEASE_B)) };
    const summary = summarize(results, { skipped: loaded.skipped, held: loaded.held, digests: { entries: digestEntries.map((e) => ({ side: e.side, phase: e.phase, at: e.at })), chains, void: chains.v2_59_3.moved.length + chains.upgraded.moved.length > 0 } });
    summary.notRun = inputs.length - results.length;
    fs.writeFileSync(path.join(out, 'results.jsonl'), results.map((r) => JSON.stringify(r)).join('\n') + '\n');
    fs.writeFileSync(path.join(out, 'summary.json'), `${JSON.stringify(summary, null, 2)}\n`);
    console.log(JSON.stringify({ inputs: summary.inputs, notRun: summary.notRun, byClass: summary.byClass, void: summary.digests.void, moved: chains }, null, 1));
    return;
  }

  if (!keyFile) throw new Error('--key-file is required');
  const key = fs.readFileSync(keyFile, 'utf8').trim();
  const mk = (name, url, host) => makeStack({ name, url, host, key, perMinute, hitFile: path.join(hitDir, `hits-${name}.log`) });
  const s59 = mk('v2.59.3', arg(argv, 'v59', 'http://127.0.0.1:3431'), arg(argv, 'v59-host', 'localhost:3430'));
  const s65 = mk(RELEASE_B, arg(argv, 'b', 'http://127.0.0.1:3441'), arg(argv, 'b-host', 'localhost:3440'));
  let stopping = false;
  const closeAll = async () => { await Promise.all([s59.signOutAll(), s65.signOutAll()]); };
  for (const sig of ['SIGINT', 'SIGTERM']) process.on(sig, async () => { if (stopping) return; stopping = true; await closeAll(); process.exit(130); });
  try {
    if (phase === 'digests-before' || phase === 'digests-after') {
      const at = new Date().toISOString();
      const tag = phase === 'digests-before' ? 'before' : 'after';
      const [d59, d65] = await Promise.all([
        digestAll({ stack: s59, introFile: path.join(ECK, 'contract', 'v2.59.3', 'schema', 'graphql.json') }),
        digestAll({ stack: s65, introFile: path.join(ECK, 'contract', RELEASE_B, 'schema', 'graphql.json') }),
      ]);
      fs.appendFileSync(path.join(out, 'digests.jsonl'), `${JSON.stringify({ side: 'v2.59.3', phase: tag, at, digests: d59 })}\n${JSON.stringify({ side: RELEASE_B, phase: tag, at, digests: d65 })}\n`);
      const bad = (d) => Object.entries(d).filter(([, v]) => !v.ok).map(([p, v]) => `${p}: ${v.error}`);
      console.log(`digests ${tag}: v2.59.3 ${Object.keys(d59).length} objects (${bad(d59).length} unread), ${RELEASE_B} ${Object.keys(d65).length} objects (${bad(d65).length} unread)`);
      for (const b of [...bad(d59).map((x) => `v2.59.3 ${x}`), ...bad(d65).map((x) => `${RELEASE_B} ${x}`)].slice(0, 12)) console.log(`  unread: ${b}`);
      return;
    }
    if (phase === 'versioned') {
      // the inputs a stack refused for the version in their header are asked again, both sides, with each stack's own version in it
      const answered = loadAnswers(answersFile);
      const todo = inputs.filter((i) => { const a = answered.get(i.id); return a && !a.versioned && (isAppVersionMismatch(a.a[0]) || isAppVersionMismatch(a.b[0])); });
      const deadline = Date.now() + Number(arg(argv, 'budget-min', '9')) * 60000;
      console.log(`${todo.length} inputs were refused for their version header`);
      let n = 0;
      for (const input of todo) {
        if (Date.now() > deadline) { console.log('time budget spent: stopping cleanly'); break; }
        const [a1, b1] = await Promise.all([s59.ask(input, { ownVersion: true }), s65.ask(input, { ownVersion: true })]);
        let a2 = null; let b2 = null;
        if (needsSecond(classifyPair({ a1, b1 }, rules).cls, input.id, controlPercent)) [a2, b2] = await Promise.all([s59.ask(input, { ownVersion: true }), s65.ask(input, { ownVersion: true })]);
        fs.appendFileSync(answersFile, `${JSON.stringify({ id: input.id, versioned: { a: [a1, a2], b: [b1, b2] } })}\n`);
        n += 1;
      }
      console.log(`this chunk: ${n} inputs asked again; requests v2.59.3 ${s59.stats.requests}, ${RELEASE_B} ${s65.stats.requests}`);
      return;
    }
    if (phase !== 'run') throw new Error(`unknown phase ${phase}`);
    const done = new Set(readJsonl(answersFile).map((a) => a.id));
    const todo = inputs.filter((i) => !done.has(i.id));
    const deadline = Date.now() + Number(arg(argv, 'budget-min', '9')) * 60000;
    console.log(`${inputs.length} inputs, ${done.size} already answered, ${todo.length} to go; skipped ${loaded.skipped.length}`);
    let n = 0; const t0 = Date.now(); const tally = {};
    for (const input of todo) {
      if (Date.now() > deadline) { console.log('time budget spent: stopping cleanly'); break; }
      const [a1, b1] = await Promise.all([s59.ask(input), s65.ask(input)]);
      const first = classifyPair({ a1, b1 }, rules);
      let a2 = null; let b2 = null;
      if (needsSecond(first.cls, input.id, controlPercent)) [a2, b2] = await Promise.all([s59.ask(input), s65.ask(input)]);
      fs.appendFileSync(answersFile, `${JSON.stringify({ id: input.id, a: [a1, a2], b: [b1, b2] })}\n`);
      const r = resultOf(input, { a: [a1, a2], b: [b1, b2] }, rules);
      tally[r.cls] = (tally[r.cls] ?? 0) + 1;
      if (++n % 50 === 0) console.log(`${n}/${todo.length} ${JSON.stringify(tally)} ${Math.round((Date.now() - t0) / 60000)} min; requests ${s59.stats.requests}/${s65.stats.requests}`);
    }
    console.log(`this chunk: ${n} inputs ${JSON.stringify(tally)}; requests v2.59.3 ${s59.stats.requests}, ${RELEASE_B} ${s65.stats.requests}; retries ${s59.stats.retries}/${s65.stats.retries}; sign-ins ${s59.stats.signIns}/${s65.stats.signIns}; failed sign-ins ${s59.stats.failedSignIns}/${s65.stats.failedSignIns}`);
  } finally {
    await closeAll();
    console.log(`sessions signed out: v2.59.3 ${s59.stats.signOuts} of ${s59.stats.signIns}, ${RELEASE_B} ${s65.stats.signOuts} of ${s65.stats.signIns}`);
  }
};

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) await main(process.argv.slice(2));
