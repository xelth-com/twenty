// Shared code of the WP-070a observation tool (`groupby-observe.mjs`): the guard that lets only a QUERY out, the callers' sessions, a case
// runner that records every answer in the format of the permission recordings, a parser of the schema recording (SDL), and digests of
// answers for the tables. Sign-in, sign-out, pacing, the retry of load and the scrubbing of secrets are `perm-lib.mjs`'s.
//
// Nothing here writes to the reference: `ask` refuses a GraphQL document that is not a query and a REST call that is not a GET. The only
// mutation the tool's process ever sends is the sign-in / sign-out of a caller (inside perm-lib.mjs, not through `ask`).
import fs from 'node:fs';
import path from 'node:path';
import { CONTRACT_VERSION, ECK } from './lib.mjs';
import * as L from './perm-lib.mjs';

export const OUT_ROOT = path.join(ECK, 'contract', CONTRACT_VERSION, 'group-by');
export const SCHEMA_SDL = path.join(ECK, 'contract', CONTRACT_VERSION, 'schema', 'graphql.graphql');

// ---- the guard -----------------------------------------------------------------------------------------------------------------

/** The document with string literals and comments blanked out, so that words inside them are not mistaken for keywords. */
const blank = (doc) => doc.replace(/"""[\s\S]*?"""/g, '""').replace(/"(?:\\.|[^"\\])*"/g, '""').replace(/#[^\n]*/g, '');

/** Throws unless `doc` is exactly one anonymous selection or one `query` operation and has no `mutation` / `subscription` / `fragment`-free surprises. */
export const assertQuery = (doc) => {
  const d = blank(String(doc)).trim();
  if (!/^(\{|query\b)/.test(d)) throw new Error(`refused: not a query document (starts with "${d.slice(0, 20)}")`);
  if (/\b(mutation|subscription)\b/.test(d)) throw new Error('refused: the document mentions mutation or subscription');
  return doc;
};

const sessions = {};
let KEY = '';
export const openSessions = async (callers, keyFile) => {
  for (const c of callers) {
    if (c === 'key') {
      if (!keyFile) throw new Error('the caller "key" needs --key-file');
      if (!KEY) { KEY = L.keyOf(keyFile); L.registerSecret(KEY); }
      sessions.key = { token: KEY };
      continue;
    }
    if (sessions[c]) continue; // never sign a caller in twice: the first session would be left open
    const s = await L.signIn(L.CALLERS[c].email);
    if (!s.token) throw new Error(`sign-in of ${c} failed: ${s.error}`);
    sessions[c] = s;
  }
};
export const closeSessions = async () => {
  for (const [c, s] of Object.entries(sessions)) {
    if (!s.cookie) continue;
    try { const ok = await L.signOut(s); if (!ok) console.error(`sign-out of ${c}: the server did not say true`); } catch (e) { console.error(`sign-out of ${c} failed: ${e.message}`); }
    delete sessions[c];
  }
};
let closing = false;
const onSignal = async () => { if (closing) return; closing = true; await closeSessions(); process.exit(130); };
process.on('SIGINT', onSignal);
process.on('SIGTERM', onSignal);

/** One GraphQL query (guarded) or one REST GET. */
export const ask = async (caller, { route = '/graphql', doc, vars, rest, operationName }) => {
  const tok = sessions[caller]?.token;
  if (!tok) throw new Error(`no session for ${caller}`);
  if (rest) {
    if (!rest.startsWith('/')) throw new Error('rest route must start with /');
    return L.call({ method: 'GET', route: `/rest${rest}`, token: tok });
  }
  assertQuery(doc);
  return L.gql(tok, doc, vars ?? {}, { route, operationName });
};

// ---- cases ---------------------------------------------------------------------------------------------------------------------

/** A JS value as a GraphQL input literal (keys bare, strings JSON). */
export const lit = (v) => (Array.isArray(v) ? `[${v.map(lit).join(',')}]` : v && typeof v === 'object' ? `{${Object.entries(v).map(([k, x]) => `${k}:${lit(x)}`).join(',')}}` : JSON.stringify(v));
/** An enum value is written bare: wrap it so `lit` does not quote it. */
export class Enum { constructor(v) { this.v = v; } toJSON() { return this.v; } }
export const cap = (s) => s[0].toUpperCase() + s.slice(1);

/** The answer's data part (the first root field). */
export const dataOf = (r) => { const d = r.body?.data; if (!d || typeof d !== 'object') return undefined; return d[Object.keys(d)[0]]; };

/** One line for the tables: what came back. */
export const line = (r) => {
  const d = L.digest(r);
  const data = dataOf(r);
  const parts = [`${d.status}`];
  if (d.errors) parts.push(`${d.code ?? '-'}${d.sub ? '/' + d.sub : ''}: ${String(d.message ?? '').slice(0, 110)}${d.userMessage && d.userMessage !== d.message ? ` | ${String(d.userMessage).slice(0, 80)}` : ''}`);
  if (Array.isArray(data)) {
    parts.push(`${data.length} groups`);
    parts.push(data.slice(0, 4).map((g) => `${JSON.stringify(g.groupByDimensionValues)}${g.totalCount !== undefined ? '#' + g.totalCount : ''}${g.edges ? '[' + g.edges.length + (g.pageInfo?.hasNextPage ? '+' : '') + ']' : ''}`).join(' '));
  } else if (data === null) parts.push('root null');
  else if (r.body && !r.body.data && !d.errors) parts.push(JSON.stringify(r.body).slice(0, 140));
  return parts.join(' | ');
};

/** Paths (JSON-pointer-like) at which two JSON values differ, at most `max`. */
export const diffPaths = (a, b, p = '', out = [], max = 6) => {
  if (out.length >= max) return out;
  if (JSON.stringify(a) === JSON.stringify(b)) return out;
  if (a && b && typeof a === 'object' && typeof b === 'object' && Array.isArray(a) === Array.isArray(b)) {
    for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) diffPaths(a[k], b[k], `${p}/${k}`, out, max);
    return out;
  }
  out.push(p || '/');
  return out;
};

/**
 * A copy of an answer with every cursor decoded. A cursor is base64 of a JSON object (it starts `eyJ`), which the recording's secret
 * scrubber (perm-lib.mjs) takes for a token; so it is written as `cursor:<the JSON text>` instead, and the recording says so (`cursorsDecoded`).
 */
export const decodeCursors = (body) => {
  let n = 0;
  const walk = (v, key) => {
    if (Array.isArray(v)) return v.map((x) => walk(x, key));
    if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, walk(x, k)]));
    if (typeof v === 'string' && /^(cursor|startCursor|endCursor)$/.test(key ?? '')) {
      try { const t = Buffer.from(v, 'base64').toString('utf8'); if (t.startsWith('{') && JSON.parse(t)) { n += 1; return `cursor:${t}`; } } catch { /* not a cursor of ours */ }
    }
    return v;
  };
  const out = walk(body, null);
  return { body: out, decoded: n };
};

export const results = [];
let outDir = '';
export const setPartDir = (part) => { outDir = path.join(OUT_ROOT, part); L.setOutDir(outDir); };

/**
 * Runs a list of cases. A case: { id, caller = 'admin', title, doc, vars, rest, route, operationName, note, tags, show }.
 * dry: prints the request and sends nothing. Returns the recorded rows.
 */
export const runCases = async (part, cases, { dry = false, only = '', quiet = false } = {}) => {
  const rows = [];
  setPartDir(part);
  for (const c of cases) {
    if (only && !c.id.includes(only)) continue;
    const caller = c.caller ?? 'admin';
    const asked = c.rest ? { method: 'GET', route: `/rest${c.rest}` } : { method: 'POST', route: c.route ?? '/graphql', ...(c.operationName ? { operationName: c.operationName } : {}), query: c.doc, variables: c.vars ?? {} };
    if (dry) { console.log(`[dry] ${c.id} (${caller}) ${c.rest ? 'GET /rest' + c.rest : String(c.doc).replace(/\s+/g, ' ').slice(0, 220)}${c.vars && Object.keys(c.vars).length ? ' vars=' + JSON.stringify(c.vars).slice(0, 160) : ''}`); if (!c.rest) assertQuery(c.doc); else if (c.method && c.method !== 'GET') throw new Error('refused: REST write'); continue; }
    const r = await ask(caller, c);
    const d = L.digest(r);
    const data = dataOf(r);
    const dec = decodeCursors(r.body);
    const cmp = c.recorded === undefined ? null : (() => { const diff = diffPaths(c.recorded?.data ?? c.recorded, r.body?.data ?? r.body); return { equal: diff.length === 0, differsAt: diff }; })();
    L.record(c.id, caller, c.title ?? c.id, asked, { ...r, body: dec.body }, c.note, { tags: { part, ...(c.tags ?? {}) }, ok: d.errors === 0 && d.status === 200, digest: d, shape: data === undefined ? undefined : L.shapeOf(data), ...(dec.decoded ? { cursorsDecoded: dec.decoded } : {}), ...(cmp ? { corpusComparison: cmp } : {}) });
    const row = { id: c.id, caller, status: r.status, line: line(r) + (cmp ? ` | corpus ${cmp.equal ? 'EQUAL' : `DIFF ${cmp.differsAt.join(',')}`}` : '') };
    rows.push(row); results.push(row);
    if (!quiet) console.log(`${c.id} (${caller}) :: ${row.line}`);
  }
  return rows;
};

// ---- the schema recording (SDL) ------------------------------------------------------------------------------------------------

let sdlCache = null;
/** Parses the SDL of `graphql.graphql` into Map(name -> { kind, fields: [{ name, type, args }], values }). Only `type`, `input`, `enum`. */
export const parseSdl = () => {
  if (sdlCache) return sdlCache;
  const text = fs.readFileSync(SCHEMA_SDL, 'utf8').replace(/"""[\s\S]*?"""/g, '');
  const map = new Map();
  const re = /^(type|input|enum|interface)\s+(\w+)[^{]*\{([\s\S]*?)^\}/gm;
  let m;
  while ((m = re.exec(text))) {
    const [, kind, name, body] = m;
    if (kind === 'enum') { map.set(name, { kind, values: body.split('\n').map((s) => s.trim()).filter(Boolean) }); continue; }
    const fields = [];
    for (const l of body.split('\n')) {
      const s = l.trim(); if (!s) continue;
      const fm = /^(\w+)(?:\(([^)]*)\))?:\s*(.+)$/.exec(s);
      if (fm) fields.push({ name: fm[1], args: fm[2] ?? null, type: fm[3].replace(/\s*=.*$/, '') });
    }
    map.set(name, { kind, fields });
  }
  sdlCache = map;
  return map;
};

/** Every `<plural>GroupBy` root field of the schema: { plural, field, args, connection, input, orderByInput }. */
export const groupByRoots = () => {
  const q = parseSdl().get('Query');
  return q.fields.filter((f) => /GroupBy$/.test(f.name)).map((f) => {
    const connection = /\[(\w+)!\]/.exec(f.type)?.[1];
    const input = /groupBy:\s*\[(\w+)!\]/.exec(f.args)?.[1];
    const orderByInput = /orderBy:\s*\[(\w+)\]/.exec(f.args)?.[1];
    const singular = connection.replace(/GroupByConnection$/, '');
    return { field: f.name, plural: f.name.replace(/GroupBy$/, ''), singular: singular[0].toLowerCase() + singular.slice(1), args: f.args, connection, input, orderByInput };
  });
};

/** The grouping inputs of one object as a flat list of cases of "what can be written": [{ path:[f] | [f,sub], kind:'bool'|'date' }]. */
export const groupByPaths = (inputName) => {
  const sdl = parseSdl();
  const out = [];
  for (const f of sdl.get(inputName).fields) {
    const t = f.type.replace(/[![\]]/g, '');
    if (t === 'Boolean') { out.push({ path: [f.name], kind: 'bool' }); continue; }
    if (t === 'GroupByDateGranularityInput') { out.push({ path: [f.name], kind: 'date' }); continue; }
    const sub = sdl.get(t);
    if (!sub || sub.kind !== 'input') { out.push({ path: [f.name], kind: `other:${t}` }); continue; }
    for (const g of sub.fields) {
      const gt = g.type.replace(/[![\]]/g, '');
      if (gt === 'Boolean') out.push({ path: [f.name, g.name], kind: 'bool' });
      else if (gt === 'GroupByDateGranularityInput') out.push({ path: [f.name, g.name], kind: 'date' });
      else out.push({ path: [f.name, g.name], kind: `nested:${gt}` }); // a relation's own relation or composite: asked separately
    }
  }
  return out;
};

/** `{ path: ['a','b'], kind }` as the groupBy object the frontend would send. */
export const groupByObject = (p, { granularity = 'DAY', timeZone = 'UTC', weekStartDay } = {}) => {
  const leaf = p.kind === 'date' ? { granularity: new Enum(granularity), ...(timeZone ? { timeZone } : {}), ...(weekStartDay ? { weekStartDay: new Enum(weekStartDay) } : {}) } : true;
  return p.path.length === 1 ? { [p.path[0]]: leaf } : { [p.path[0]]: { [p.path[1]]: leaf } };
};

/** Same as `lit` but writes `Enum` bare. */
export const gqlLit = (v) => {
  if (v instanceof Enum) return v.v;
  if (Array.isArray(v)) return `[${v.map(gqlLit).join(',')}]`;
  if (v && typeof v === 'object') return `{${Object.entries(v).map(([k, x]) => `${k}:${gqlLit(x)}`).join(',')}}`;
  return JSON.stringify(v);
};

/** `{ <plural>GroupBy(<args>) { <selection> } }` */
export const gbDoc = (plural, args, selection = 'totalCount groupByDimensionValues') => `{ ${plural}GroupBy(${Object.entries(args).map(([k, v]) => `${k}:${gqlLit(v)}`).join(', ')}) { ${selection} } }`;

export const writeJson = (rel, value) => {
  const p = path.join(OUT_ROOT, rel);
  fs.mkdirSync(path.dirname(p), { recursive: true });
  fs.writeFileSync(p, `${JSON.stringify(value, null, 2)}\n`);
  return p;
};
