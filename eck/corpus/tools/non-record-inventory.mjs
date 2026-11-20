// The non-record surface of the recorded corpus (WP-060): everything the stock frontend asks that is not a record
// operation, computed from the recorded traffic. No network, no cargo; local files only. Deterministic.
//
//   node eck/corpus/tools/non-record-inventory.mjs --definitions <definitions.json> [--corpus eck/corpus/v2.59.3]
//        [--ignore eck/corpus/ignore.toml] [--upstream <twenty checkout>] [--out <json>] [--md <markdown tables>]
//
// What it computes (the document is eck/docs/upstream/10-non-record-surface-observed.md):
//   - which requests are record operations, by the rules of crates/crm-core/src/classify.rs, mirrored here from the
//     definitions (the gateway classifies only `POST /graphql`; everything else it forwards); everything else is the subject;
//   - (a) every distinct non-record operation: counts per session, kind, root fields, size of its answer;
//   - (b) whether its answer changes: groups of requests with the same query text and variables, and their answers compared
//     byte for byte, then after the rules of corpus/ignore.toml (the difftest's: its normalisers and its ignored paths);
//   - (c) evidence for where an answer comes from: a comparison of every answer with definitions.json (which leaf paths are
//     found there, which are not), the caller's ids found in answers, the ids written by the corpus's mutations found in
//     answers; the reading itself (the class of each operation) is the READING table below, marked as such in the output;
//   - (d) the start-up sequence of each session; (e) the mutations; (f) with --upstream, where upstream implements each root
//     field (paths only; a file listed in docs/enterprise-files.txt or carrying an Enterprise licence header is never read).
//
// `rootFields` is a copy of the one in inventory.mjs (that file prints its inventory on import, so it cannot be imported).
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { ECK } from './lib.mjs';

const args = process.argv.slice(2);
const flag = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const CORPUS = path.resolve(flag('corpus', path.join(ECK, 'corpus', 'v2.59.3')));
const IGNORE = path.resolve(flag('ignore', path.join(ECK, 'corpus', 'ignore.toml')));
const DEFS = flag('definitions', process.env.ECK_DEFINITIONS);
const UPSTREAM = flag('upstream');
const OUT = flag('out');
const MD = flag('md');
if (!DEFS) { console.error('--definitions <definitions.json> is required (the object and field definitions as imported)'); process.exit(2); }

const sha = (s) => crypto.createHash('sha256').update(s).digest('hex');
const rel = (p) => path.relative(path.join(ECK, '..'), p).split(path.sep).join('/');

// ---------------------------------------------------------------- GraphQL root fields (copy of inventory.mjs)
const rootFields = (query) => {
  const src = query.replace(/#[^\n]*/g, '');
  const m = /(^|\s)(query|mutation|subscription)\b|^\s*\{/.exec(src);
  const type = m && m[2] ? m[2] : 'query';
  let i = src.indexOf('{', m ? m.index : 0);
  const head = src.slice(0, i);
  if ((head.match(/\(/g) || []).length !== (head.match(/\)/g) || []).length) {
    let depth = 0;
    for (let j = m ? m.index : 0; j < src.length; j++) {
      if (src[j] === '(') depth++;
      else if (src[j] === ')') { depth--; if (depth === 0) { i = src.indexOf('{', j); break; } }
    }
  }
  const fields = [];
  let brace = 0; let paren = 0; let token = ''; let afterColon = false; let rootSpread = false;
  const flush = () => {
    if (token) {
      if (brace === 1 && paren === 0) {
        if (token.startsWith('...')) rootSpread = true;
        else if (afterColon) { fields[fields.length - 1] = token; afterColon = false; } else fields.push(token);
      }
      token = '';
    }
  };
  for (let j = i; j < src.length; j++) {
    const c = src[j];
    if (c === '{') { flush(); brace++; } else if (c === '}') { flush(); brace--; if (brace === 0) break; } else if (c === '(') { flush(); paren++; } else if (c === ')') { flush(); paren--; } else if (paren > 0) continue;
    else if (c === ':' && brace === 1) { flush(); afterColon = true; } else if (/[A-Za-z0-9_.]/.test(c)) token += c;
    else flush();
  }
  return { type, fields: fields.filter((f) => f !== '__typename'), rootSpread };
};

// ---------------------------------------------------------------- the corpus
const files = fs.readdirSync(CORPUS).filter((f) => f.endsWith('.jsonl')).sort();
const sessions = files.map((f) => f.replace(/\.jsonl$/, ''));
const requests = [];
let rawMismatch = 0;
files.forEach((f, session) => {
  for (const line of fs.readFileSync(path.join(CORPUS, f), 'utf8').split('\n').filter(Boolean)) {
    const rec = JSON.parse(line);
    const at = line.lastIndexOf(',"response":');
    const rawResponse = line.slice(at + 12, line.length - 1); // {"status":..,"body":..} exactly as recorded
    const rawBody = rawResponse.slice(rawResponse.indexOf('"body":') + 7, rawResponse.length - 1);
    if (JSON.stringify(rec.response) !== rawResponse) rawMismatch++;
    const body = rec.request.body;
    const isGql = body && typeof body.query === 'string';
    const rf = isGql ? rootFields(body.query) : null;
    const opName = isGql ? (body.operationName || '(anonymous)') : `${rec.request.method} ${rec.request.path}`;
    const endpoint = rec.request.path.startsWith('/rest/') ? '/rest/*' : rec.request.path;
    requests.push({
      session, seq: rec.seq, rec, rawResponse, rawBody, isGql, rf, opName, endpoint,
      method: rec.request.method, path: rec.request.path, query: body?.query ?? null, variables: body?.variables ?? null,
      cookieHeader: rec.request.headers['x-twenty-session-cookie'] === '1',
      bytes: Buffer.byteLength(rawBody),
    });
  }
});

// ---------------------------------------------------------------- definitions, and the classifier of classify.rs
const defsText = fs.readFileSync(DEFS, 'utf8');
const defs = JSON.parse(defsText);
const plainCamel = (s) => /^[a-z]+([0-9]*[A-Z][a-z]+)*[0-9]*$/.test(s);
const up = (s) => s.charAt(0).toUpperCase() + s.slice(1);
const METHODS = [
  ['FindMany', (s, p) => p, true], ['FindOne', (s) => s, true], ['FindDuplicates', (s) => `${s}Duplicates`, true], ['GroupBy', (s, p) => `${p}GroupBy`, true],
  ['CreateOne', (s) => `create${up(s)}`, false], ['CreateMany', (s, p) => `create${up(p)}`, false], ['UpdateOne', (s) => `update${up(s)}`, false],
  ['UpdateMany', (s, p) => `update${up(p)}`, false], ['DeleteOne', (s) => `delete${up(s)}`, false], ['DeleteMany', (s, p) => `delete${up(p)}`, false],
  ['DestroyOne', (s) => `destroy${up(s)}`, false], ['DestroyMany', (s, p) => `destroy${up(p)}`, false], ['RestoreOne', (s) => `restore${up(s)}`, false],
  ['RestoreMany', (s, p) => `restore${up(p)}`, false], ['MergeMany', (s, p) => `merge${up(p)}`, false],
];
const registered = new Map(); // operation name -> { object, method, read }
const clash = (n) => n.replace(/[^A-Za-z0-9]/g, '').toLowerCase();
const clashKeys = new Set();
for (const o of defs.objects) {
  if (!o.isActive || !plainCamel(o.nameSingular) || !plainCamel(o.namePlural)) continue;
  for (const [method, name, read] of METHODS) { const n = name(o.nameSingular, o.namePlural); registered.set(n, { object: o.nameSingular, method, read }); clashKeys.add(clash(n)); }
}
const RECORD_DERIVED_STATIC = new Set(['search']); // crm-gateway/src/native.rs RECORD_DERIVED_STATIC_FIELDS
const lookup = (name) => (registered.has(name) ? { found: registered.get(name) } : clashKeys.has(clash(name)) ? { refused: true } : { none: true });

/** Mirrors classify(): 'records' | 'forward' | 'refuse:<reason>'. Only `POST /graphql` is classified; the rest is forwarded. */
const classify = (r) => {
  if (r.endpoint !== '/graphql' || r.method !== 'POST') return { cls: 'forward', why: 'not POST /graphql (the gateway forwards it)' };
  if (!r.isGql) return { cls: 'forward', why: 'no query' };
  const { type, fields, rootSpread } = r.rf;
  if (rootSpread) return { cls: 'unknown', why: 'root spread' };
  const recordish = fields.some((f) => RECORD_DERIVED_STATIC.has(f) || lookup(f).found || lookup(f).refused);
  if (!recordish) return { cls: 'forward', why: 'no root field is a record operation' };
  if (/@/.test(r.query.replace(/"(?:[^"\\]|\\.)*"/g, '""'))) return { cls: 'unknown', why: 'directive' };
  if (fields.length > 20) return { cls: 'refuse', why: 'too_many_root_fields' };
  const seen = new Set();
  const methods = [];
  for (const f of fields) {
    const l = lookup(f);
    if (l.none) return { cls: 'refuse', why: RECORD_DERIVED_STATIC.has(f) ? `record_derived_static_field (${f})` : `mixed_root_fields (${f})` };
    if (l.refused) return { cls: 'refuse', why: `unsupported_operation (${f})` };
    if (l.found.read !== (type === 'query')) return { cls: 'refuse', why: `method_kind_mismatch (${f})` };
    if (seen.has(f)) return { cls: 'refuse', why: `duplicate_root_field (${f})` };
    seen.add(f); methods.push(l.found.method);
  }
  return { cls: 'records', methods, objects: fields.map((f) => registered.get(f).object) };
};
for (const r of requests) r.cl = classify(r);
const unknown = requests.filter((r) => r.cl.cls === 'unknown').length;
const isRecord = (r) => r.cl.cls === 'records';

// ---------------------------------------------------------------- ignore.toml (the difftest's rules, crm-difftest/src/ignore.rs)
const parseToml = (text) => {
  const ignores = []; const normalizers = []; let cur = null;
  for (const raw of text.split('\n')) {
    const line = raw.trim();
    if (!line || line.startsWith('#')) continue;
    if (line === '[[ignore]]') { cur = {}; ignores.push(cur); continue; }
    if (line === '[[normalize]]') { cur = {}; normalizers.push(cur); continue; }
    const m = /^(\w+)\s*=\s*(?:"((?:[^"\\]|\\.)*)"|'([^']*)')\s*$/.exec(line);
    if (m && cur) cur[m[1]] = m[2] !== undefined ? m[2].replace(/\\(.)/g, '$1') : m[3];
  }
  return { ignores, normalizers: normalizers.map((n) => ({ re: new RegExp(n.pattern, 'g'), replace: n.replace, reason: n.reason })) };
};
const ignoreText = fs.readFileSync(IGNORE, 'utf8');
const RULES = parseToml(ignoreText);
const matchSegs = (pat, p) => {
  if (!pat.length) return p.length === 0;
  const [h, ...rest] = pat;
  if (h === '**') { for (let n = 1; n <= p.length; n++) if (p.slice(0, n).every((s) => s !== '') && matchSegs(rest, p.slice(n))) return true; return false; }
  return p.length > 0 && (h === p[0] || (h === '*' && p[0] !== '')) && matchSegs(rest, p.slice(1));
};
const ignoredBy = (p) => RULES.ignores.find((rule) => matchSegs(rule.path.split('/'), p.split('/')));
const normalise = (v) => {
  if (typeof v === 'string') return RULES.normalizers.reduce((s, n) => s.replace(n.re, n.replace), v);
  if (Array.isArray(v)) return v.map(normalise);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, normalise(x)]));
  return v;
};

// ---------------------------------------------------------------- compare (crm-difftest/src/compare.rs)
const isObj = (v) => v && typeof v === 'object' && !Array.isArray(v);
const deepEq = (a, b) => JSON.stringify(sortKeys(a)) === JSON.stringify(sortKeys(b));
function sortKeys(v) { if (Array.isArray(v)) return v.map(sortKeys); if (isObj(v)) return Object.fromEntries(Object.keys(v).sort().map((k) => [k, sortKeys(v[k])])); return v; }
const compare = (a, b) => {
  const out = [];
  const walk = (x, y, p) => {
    if (isObj(x) && isObj(y)) {
      for (const k of Object.keys(x)) { if (k in y) walk(x[k], y[k], `${p}/${k}`); else out.push({ cls: 'value', path: `${p}/${k}` }); }
      for (const k of Object.keys(y)) if (!(k in x)) out.push({ cls: 'value', path: `${p}/${k}` });
      const kx = Object.keys(x); const ky = Object.keys(y);
      if (kx.length === ky.length && deepEq(x, y) && kx.join('\0') !== ky.join('\0')) out.push({ cls: 'key_order', path: p || '/' });
    } else if (Array.isArray(x) && Array.isArray(y)) {
      if (x.length !== y.length) out.push({ cls: 'value', path: p || '/' });
      for (let i = 0; i < Math.min(x.length, y.length); i++) walk(x[i], y[i], `${p}/${i}`);
    } else if (!deepEq(x, y)) out.push({ cls: 'value', path: p || '/' });
  };
  walk(a, b, '');
  return out;
};
const shapeOf = (p) => p.replace(/\/\d+(?=\/|$)/g, '/*');
/** Differences between two recorded answers after the difftest's rules: { value: [...paths], keyOrder: [...paths], ignored: n }. */
const compareAfterRules = (a, b) => { // a, b: recorded responses { status, body }; the difftest compares bodies, paths start at /data
  const diffs = [...(a.status !== b.status ? [{ cls: 'value', path: '/status' }] : []), ...compare(normalise(a.body), normalise(b.body))];
  const kept = diffs.filter((d) => !ignoredBy(d.path));
  return { value: kept.filter((d) => d.cls === 'value').map((d) => d.path), keyOrder: kept.filter((d) => d.cls === 'key_order').map((d) => d.path), ignored: diffs.length - kept.length };
};

// ---------------------------------------------------------------- the operations
const nonRecord = requests.filter((r) => !isRecord(r));
const records = requests.filter(isRecord);
const kindOf = (r) => (r.isGql ? r.rf.type : 'other');
const opKey = (r) => `${r.endpoint} ${r.opName}`;
const ops = new Map();
for (const r of nonRecord) {
  const k = opKey(r);
  if (!ops.has(k)) ops.set(k, { key: k, endpoint: r.endpoint, name: r.opName, method: r.method, reqs: [] });
  ops.get(k).reqs.push(r);
}
const sum = (a) => a.reduce((x, y) => x + y, 0);
const median = (a) => { const s = [...a].sort((x, y) => x - y); return s[Math.floor(s.length / 2)]; };
const canon = (v) => JSON.stringify(sortKeys(v));

const operations = [...ops.values()].map((op) => {
  const rs = op.reqs;
  const perSession = sessions.map((_, s) => rs.filter((r) => r.session === s).length);
  const kinds = [...new Set(rs.map(kindOf))];
  const texts = [...new Set(rs.map((r) => r.query).filter(Boolean))];
  const roots = [...new Set(rs.flatMap((r) => r.rf?.fields ?? []))];
  const withErrors = rs.filter((r) => r.rec.response.body?.errors).length;
  const classes = [...new Set(rs.map((r) => r.cl.cls + (r.cl.cls === 'refuse' ? `: ${r.cl.why.replace(/ \(.*/, '')}` : '')))];
  // (b) groups: same method, path+query string, query text and variables
  const groups = new Map();
  for (const r of rs) {
    const gk = sha([r.method, r.rec.request.path, r.rec.request.query, r.query ?? '', canon(r.variables)].join('\0'));
    if (!groups.has(gk)) groups.set(gk, []);
    groups.get(gk).push(r);
  }
  const grp = { total: groups.size, single: 0, identical: 0, identical_after_rules: 0, key_order_only: 0, different: 0 };
  const diffPaths = new Map(); const ignoredPaths = new Map(); const clusters = [];
  let differsWithinSession = false;
  for (const members of groups.values()) {
    if (members.length < 2) { grp.single++; continue; }
    if (members.every((m) => m.rawResponse === members[0].rawResponse)) { grp.identical++; continue; }
    let worst = 'identical_after_rules';
    const here = new Set();
    for (const m of members.slice(1)) {
      if (m.rawResponse === members[0].rawResponse) continue;
      const d = compareAfterRules(members[0].rec.response, m.rec.response);
      for (const p of d.value) here.add(shapeOf(p));
      if (d.value.length) worst = 'different'; else if (d.keyOrder.length && worst !== 'different') worst = 'key_order_only';
      const raw = compare(normalise(members[0].rec.response.body), normalise(m.rec.response.body)).filter((x) => ignoredBy(x.path));
      for (const x of raw) ignoredPaths.set(shapeOf(x.path), (ignoredPaths.get(shapeOf(x.path)) ?? 0) + 1);
    }
    // any two members of one session with different answers?
    for (let s = 0; s < sessions.length; s++) {
      const inS = members.filter((m) => m.session === s);
      for (const m of inS.slice(1)) if (m.rawResponse !== inS[0].rawResponse && compareAfterRules(inS[0].rec.response, m.rec.response).value.length) differsWithinSession = true;
    }
    grp[worst]++;
    if (worst === 'different') { const byAnswer = new Map(); for (const m of members) { if (!byAnswer.has(m.rawResponse)) byAnswer.set(m.rawResponse, []); byAnswer.get(m.rawResponse).push(sessions[m.session].slice(0, 2)); } clusters.push([...byAnswer.values()].map((x) => [...new Set(x)].join(','))); }
    for (const p of here) diffPaths.set(p, (diffPaths.get(p) ?? 0) + 1);
  }
  // distinct answers over the whole operation, whatever the variables
  const reps = [];
  for (const r of rs) {
    const hit = reps.find((x) => x.raw === r.rawResponse || !compareAfterRules(x.value, r.rec.response).value.length);
    if (hit) hit.n++; else reps.push({ raw: r.rawResponse, value: r.rec.response, n: 1 });
  }
  const rawDistinct = new Set(rs.map((r) => r.rawResponse)).size;
  return {
    operation: op.key, endpoint: op.endpoint, name: op.name, method: op.method, kind: kinds.join('+'),
    root_fields: roots, query_texts: texts.length, per_session: perSession, total: rs.length,
    classifier: classes,
    answer_bytes: { min: Math.min(...rs.map((r) => r.bytes)), median: median(rs.map((r) => r.bytes)), max: Math.max(...rs.map((r) => r.bytes)) },
    answered_with_errors: withErrors,
    session_header_share: `${rs.filter((r) => r.cookieHeader).length}/${rs.length}`,
    answers_change: {
      request_identities: grp.total, asked_once: grp.single, ...grp,
      differs_within_a_session: differsWithinSession,
      different_paths: Object.fromEntries([...diffPaths].sort()),
      sessions_sharing_an_answer_in_a_group_that_differs: clusters,
      ignored_paths_seen: Object.fromEntries([...ignoredPaths].sort()),
      distinct_answers_raw: rawDistinct, distinct_answers_after_rules: reps.length,
    },
  };
}).sort((a, b) => b.total - a.total || a.operation.localeCompare(b.operation));

// ---------------------------------------------------------------- (c1) the answers against definitions.json
const defIndex = new Map();
for (const o of defs.objects) defIndex.set(o.id, { kind: 'object', rec: o });
for (const f of defs.fields) defIndex.set(f.id, { kind: 'field', rec: f });
for (const a of defs.applications) defIndex.set(a.id, { kind: 'application', rec: a });
const isLeaf = (v) => v === null || typeof v !== 'object' || (Array.isArray(v) ? v.length === 0 : Object.keys(v).length === 0);
const countLeaves = (v) => (isLeaf(v) ? 1 : (Array.isArray(v) ? v : Object.values(v)).reduce((n, x) => n + countLeaves(x), 0));
const coverageOf = (opReqs) => {
  const shapes = new Map(); // shape -> { equal, differs, missing_key, no_definition }
  let typenames = 0;
  const bump = (shape, what, n = 1) => { if (!shapes.has(shape)) shapes.set(shape, { equal: 0, differs: 0, missing_key: 0, no_definition: 0 }); shapes.get(shape)[what] += n; };
  // ctx is what the node is compared with: a definitions entry (found by the node's id, or the same place in the parent's entry),
  // MISSING when the parent's entry has no such key, null when there is no entry at all.
  const MISSING = Symbol('missing');
  const walk = (v, p, ctx) => {
    if (isLeaf(v)) {
      if (ctx === null) bump(shapeOf(p), 'no_definition');
      else if (ctx === MISSING) bump(shapeOf(p), 'missing_key');
      else if (deepEq(v, ctx)) bump(shapeOf(p), 'equal'); else bump(shapeOf(p), 'differs');
      return;
    }
    if (Array.isArray(v)) { v.forEach((x, i) => walk(x, `${p}/${i}`, ctx === MISSING ? MISSING : Array.isArray(ctx) && i < ctx.length ? ctx[i] : ctx === null ? null : MISSING)); return; }
    const own = typeof v.id === 'string' ? defIndex.get(v.id) : null;
    const base = own ? own.rec : isObj(ctx) ? ctx : null;
    for (const [k, x] of Object.entries(v)) {
      if (k === '__typename') { typenames++; continue; }
      const kp = `${p}/${k}`;
      if (base && k in base) {
        if (deepEq(x, base[k])) bump(shapeOf(kp), 'equal', countLeaves(x)); else walk(x, kp, base[k]);
      } else walk(x, kp, base || ctx === MISSING ? MISSING : null);
    }
  };
  const seenBodies = new Set(); // each distinct recorded answer once: repeated identical answers do not multiply the counts
  for (const r of opReqs) { if (seenBodies.has(r.rawBody)) continue; seenBodies.add(r.rawBody); walk(r.rec.response.body, '', null); }
  const rows = [...shapes].sort((a, b) => a[0].localeCompare(b[0])).map(([shape, c]) => ({ shape, ...c }));
  const total = (k) => sum(rows.map((x) => x[k]));
  return {
    distinct_answers_counted: seenBodies.size, leaf_instances: total('equal') + total('differs') + total('missing_key') + total('no_definition'), typename_leaves_left_out: typenames,
    equal: total('equal'), differs: total('differs'), missing_key: total('missing_key'), no_definition: total('no_definition'),
    shapes_found_equal: rows.filter((x) => x.equal && !x.differs && !x.missing_key && !x.no_definition).map((x) => x.shape),
    shapes_not_found: rows.filter((x) => x.differs || x.missing_key || x.no_definition).map((x) => ({ shape: x.shape, differs: x.differs, missing_key: x.missing_key, no_definition: x.no_definition })),
    fully_derivable: rows.every((x) => !x.differs && !x.missing_key && !x.no_definition) && rows.length > 0,
  };
};
for (const op of operations) op.against_definitions = coverageOf(ops.get(op.operation).reqs);

// ---------------------------------------------------------------- (c2, c4) the caller's ids, and the ids the corpus writes
const callerIds = new Map();
for (const r of requests.filter((x) => x.opName === 'GetCurrentUser')) {
  const u = r.rec.response.body?.data?.currentUser;
  if (!u) continue;
  const add = (label, id) => id && callerIds.set(id, label);
  add('user id', u.id); add('workspace member id', u.workspaceMember?.id); add('user-workspace id', u.currentUserWorkspace?.id); add('workspace id', u.currentWorkspace?.id);
}
const contains = (r, s) => r.rawBody.includes(s) || JSON.stringify(r.variables ?? {}).includes(s);
const uuidRe = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g;
const mutationOps = operations.filter((o) => o.kind.includes('mutation'));
for (const op of operations) {
  const rs = ops.get(op.operation).reqs;
  const hits = {};
  for (const [id, label] of callerIds) { const n = rs.filter((r) => contains(r, id)).length; if (n) hits[label] = n; }
  op.caller_ids_found_in = hits; // number of requests of the operation whose request variables or answer hold the id
}
const writes = []; // the ids a corpus mutation writes (UpdateView, UpdateViewField), and the answers that hold them
for (const op of mutationOps.filter((o) => /^Update/.test(o.name))) {
  const ids = new Set();
  for (const r of ops.get(op.operation).reqs) ids.add(op.name === 'UpdateView' ? r.variables.id : r.variables.input.id); // the id of the view / view field written
  const found = {};
  for (const [k, o] of ops) { if (k === op.operation) continue; const n = o.reqs.filter((r) => [...ids].some((id) => r.rawBody.includes(`"id":"${id}"`))).length; if (n) found[k] = `${n}/${o.reqs.length}`; }
  writes.push({ mutation: op.operation, ids_written: ids.size, answers_holding_a_written_id_as_an_id: found });
}

// ---------------------------------------------------------------- (d) start-up sequence per session
const startup = sessions.map((name, s) => {
  const rs = requests.filter((r) => r.session === s);
  const firstRecord = rs.findIndex(isRecord);
  // a list, not a count: `people { totalCount }` is also a find-many root, so the selection must ask for `edges`
  const firstPeople = rs.findIndex((r) => isRecord(r) && r.cl.methods.includes('FindMany') && r.cl.objects.includes('person') && /\bedges\b/.test(r.query));
  const row = (r, i) => ({ n: i + 1, seq: r.seq, op: r.opName, endpoint: r.endpoint, record: isRecord(r) });
  return {
    session: name, requests_in_session: rs.length,
    first_record_request_index: firstRecord + 1, first_record_request: rs[firstRecord]?.opName,
    non_record_before_first_record_request: rs.slice(0, firstRecord).map(row),
    first_people_list_index: firstPeople + 1, first_people_list: firstPeople >= 0 ? rs[firstPeople].opName : null,
    before_first_people_list: firstPeople >= 0 ? rs.slice(0, firstPeople).map(row) : null,
  };
});
const opsOf = (rows) => rows.map((x) => x.op);
const startupCompare = {
  same_multiset_of_non_record_operations_before_the_first_record_request: startup.every((x) => JSON.stringify(opsOf(x.non_record_before_first_record_request).sort()) === JSON.stringify(opsOf(startup[0].non_record_before_first_record_request).sort())),
  same_order_in_every_session: startup.every((x) => JSON.stringify(opsOf(x.non_record_before_first_record_request)) === JSON.stringify(opsOf(startup[0].non_record_before_first_record_request))),
  distinct_orders: new Set(startup.map((x) => JSON.stringify(opsOf(x.non_record_before_first_record_request)))).size,
};

// ---------------------------------------------------------------- (e) the mutations
const fieldById = new Map(defs.fields.map((f) => [f.id, f]));
const objById = new Map(defs.objects.map((o) => [o.id, o]));
const mutations = [];
for (const op of mutationOps) {
  const rs = ops.get(op.operation).reqs;
  const entry = { operation: op.operation, total: op.total, per_session: op.per_session, calls: [] };
  if (op.name === 'UpdateViewField') {
    for (const r of rs) {
      const f = fieldById.get(r.rec.response.body?.data?.updateViewField?.fieldMetadataId);
      entry.calls.push({ session: sessions[r.session], seq: r.seq, field: f ? `${objById.get(f.objectMetadataId)?.nameSingular}.${f.name}` : null, update: r.variables.input.update });
    }
  } else if (op.name === 'UpdateView') {
    for (const r of rs) {
      const a = r.rec.response.body?.data?.updateView;
      const f = fieldById.get(r.variables.input.mainGroupByFieldMetadataId);
      entry.calls.push({ session: sessions[r.session], seq: r.seq, view: a?.name, object: objById.get(a?.objectMetadataId)?.nameSingular, input: Object.keys(r.variables.input), group_by_field: f ? f.name : null });
    }
  } else if (op.name === 'TrackAnalytics') {
    const by = new Map();
    for (const r of rs) { const k = `${r.variables.type}: ${r.variables.name}`; by.set(k, (by.get(k) ?? 0) + 1); }
    entry.by_type_and_name = Object.fromEntries([...by].sort());
    const pathnames = rs.map((r) => String(r.variables.properties?.pathname ?? '')).map((p) => p.replace(uuidRe, '<uuid>'));
    entry.distinct_pathnames = Object.fromEntries([...new Set(pathnames)].sort().map((p) => [p, pathnames.filter((x) => x === p).length]));
  } else if (/EventStream$/.test(op.name)) {
    const by = new Map();
    for (const r of rs) { const q = String(r.variables.input.queryId).replace(uuidRe, '<uuid>'); by.set(q, (by.get(q) ?? 0) + 1); }
    entry.by_query_id_pattern = Object.fromEntries([...by].sort());
    entry.answers = [...new Set(rs.map((r) => JSON.stringify(r.rec.response.body)))];
  }
  mutations.push(entry);
}

// ---------------------------------------------------------------- (f) where upstream implements each root field
let upstream = null;
if (UPSTREAM) {
  const root = path.resolve(UPSTREAM);
  const enterprise = new Set(fs.readFileSync(path.join(ECK, 'docs', 'enterprise-files.txt'), 'utf8').split('\n').map((l) => l.trim().replace(/\\/g, '/')).filter(Boolean));
  const walkDir = (d, out = []) => { for (const e of fs.readdirSync(d, { withFileTypes: true })) { if (e.name === 'node_modules' || e.name.startsWith('.')) continue; const p = path.join(d, e.name); if (e.isDirectory()) walkDir(p, out); else if (/\.(resolver|controller)\.ts$/.test(e.name)) out.push(p); } return out; };
  const all = walkDir(path.join(root, 'packages', 'twenty-server', 'src')).map((p) => ({ abs: p, rel: path.relative(root, p).split(path.sep).join('/') })).sort((a, b) => a.rel.localeCompare(b.rel));
  const enterpriseListed = all.filter((f) => enterprise.has(f.rel));
  const candidates = all.filter((f) => !enterprise.has(f.rel));
  const head = (abs) => { const fd = fs.openSync(abs, 'r'); const b = Buffer.alloc(2048); const n = fs.readSync(fd, b, 0, 2048, 0); fs.closeSync(fd); return b.toString('utf8', 0, n); };
  const enterpriseHeader = candidates.filter((f) => /@license\s+Enterprise/i.test(head(f.abs)));
  const hdr = new Set(enterpriseHeader.map((f) => f.rel));
  const open = candidates.filter((f) => !hdr.has(f.rel));
  const index = new Map(); // field name -> [{ file, line, decorator }]
  const siblingMutations = new Map(); // file -> [mutation method names]
  /** Index of the ')' closing the '(' at text[i], skipping strings; -1 when unbalanced. */
  const closeParen = (t, i) => {
    let depth = 0;
    for (let j = i; j < t.length; j++) {
      const c = t[j];
      if (c === "'" || c === '"' || c === '`') { const q = c; j++; while (j < t.length && t[j] !== q) { if (t[j] === '\\') j++; j++; } } else if (c === '(') depth++; else if (c === ')') { depth--; if (depth === 0) return j; }
    }
    return -1;
  };
  for (const f of open) {
    const text = fs.readFileSync(f.abs, 'utf8');
    for (const dec of text.matchAll(/@(Query|Mutation|Subscription)\(/g)) {
      const open0 = dec.index + dec[0].length - 1;
      const close = closeParen(text, open0);
      if (close < 0) continue;
      const named = /\bname:\s*'([A-Za-z0-9_]+)'/.exec(text.slice(open0, close + 1));
      // after the decorator: further decorators, then [async] methodName(
      let j = close + 1;
      for (;;) {
        while (/\s/.test(text[j])) j++;
        if (text[j] !== '@') break;
        j++; while (/[A-Za-z0-9_.]/.test(text[j])) j++;
        if (text[j] === '(') { const c2 = closeParen(text, j); if (c2 < 0) break; j = c2 + 1; }
      }
      const m = /^(?:(?:public|private|protected|async)\s+)*([A-Za-z0-9_]+)\s*\(/.exec(text.slice(j, j + 200));
      const name = named ? named[1] : m ? m[1] : null;
      if (!name) continue;
      const line = text.slice(0, dec.index).split('\n').length;
      if (!index.has(name)) index.set(name, []);
      index.get(name).push({ file: f.rel, line, decorator: dec[1] });
      if (dec[1] === 'Mutation') { if (!siblingMutations.has(f.rel)) siblingMutations.set(f.rel, []); siblingMutations.get(f.rel).push(name); }
    }
  }
  upstream = {
    resolver_and_controller_files: all.length, listed_enterprise: enterpriseListed.length, enterprise_header_found_outside_the_list: enterpriseHeader.map((f) => f.rel), opened_for_search: open.length,
    enterprise_listed_resolver_files: enterpriseListed.map((f) => f.rel),
    by_root_field: Object.fromEntries([...new Set(operations.flatMap((o) => o.root_fields))].sort().map((f) => [f, (index.get(f) ?? []).map((h) => ({ ...h, mutations_in_the_same_file: [...new Set(siblingMutations.get(h.file) ?? [])].sort() }))])),
  };
}

// ---------------------------------------------------------------- (c) checks that serve as evidence for the reading below
const countTypenames = (v) => (v === null || typeof v !== 'object' ? 0 : (Array.isArray(v) ? v : Object.entries(v)).reduce((n, x) => n + (Array.isArray(v) ? countTypenames(x) : (x[0] === '__typename' ? 1 : countTypenames(x[1]))), 0));
const firstOf = (name, session = null) => requests.find((r) => r.opName === name && (session === null || r.session === session));
const evidence = {};
{
  // the caller's channels point at the caller's connected accounts
  const link = [];
  for (let s = 0; s < sessions.length; s++) {
    const acc = firstOf('MyConnectedAccounts', s)?.rec.response.body?.data?.myConnectedAccounts?.map((a) => a.id);
    const cal = firstOf('MyCalendarChannels', s)?.rec.response.body?.data?.myCalendarChannels;
    const msg = firstOf('MyMessageChannels', s)?.rec.response.body?.data?.myMessageChannels;
    if (acc && cal && msg) link.push({ session: sessions[s], connected_accounts: acc.length, calendar_channels: cal.length, message_channels: msg.length, every_channel_points_at_a_connected_account: [...cal, ...msg].every((c) => acc.includes(c.connectedAccountId)) });
  }
  evidence.channels_point_at_connected_accounts = link;
  // the channel summary against the thread rows (a record operation, FindManyAgentChatThreads) of the same session
  const chk = [];
  for (let s = 0; s < sessions.length; s++) {
    const sum1 = firstOf('GetAgentChatChannelSummaries', s)?.rec.response.body?.data?.agentChatChannelSummaries;
    const th = firstOf('FindManyAgentChatThreads', s)?.rec.response.body?.data?.agentChatThreads?.edges?.map((e) => e.node);
    if (!sum1 || !th) continue;
    for (const c of sum1) {
      const own = th.filter((t) => t.channelId === c.channelId);
      chk.push({ session: sessions[s], threads_in_the_record_answer: th.length, channel_threads: own.length, summary_openCount: c.openCount, assigned_threads: own.filter((t) => t.assigneeId).length, summary_assignedCount: c.assignedCount, unassigned_threads: own.filter((t) => !t.assigneeId).length, summary_unassignedCount: c.unassignedCount });
    }
  }
  evidence.channel_summary_against_thread_rows = chk;
  const op = firstOf('GetAgentChatOpenThreadsSummary')?.rec.response.body?.data?.agentChatOpenThreadsSummary;
  evidence.open_threads_summary_first_answer = op ? { openThreadCount: op.openThreadCount, unassignedThreadCount: op.unassignedThreadCount, assignedThreadCount: op.assignedThreadCount } : null;
  // GetCurrentUser: where its leaves sit
  const cu = firstOf('GetCurrentUser')?.rec.response.body?.data?.currentUser;
  if (cu) {
    const leaves = (v) => (isLeaf(v) ? 1 : (Array.isArray(v) ? v : Object.entries(v).filter(([k]) => k !== '__typename').map(([, x]) => x)).reduce((n, x) => n + leaves(x), 0));
    evidence.current_user_leaves_by_top_level_key = Object.fromEntries(Object.entries(cu).filter(([k]) => k !== '__typename').map(([k, v]) => [k, leaves(v)]));
    evidence.current_user_workspace_leaves_by_key = Object.fromEntries(Object.entries(cu.currentWorkspace).filter(([k]) => k !== '__typename').map(([k, v]) => [k, leaves(v)]));
    evidence.current_user_workspace_members_listed = cu.workspaceMembers.length;
    evidence.current_user_workspace_members_count_field = cu.currentWorkspace.workspaceMembersCount;
    evidence.current_user_object_permission_rows = cu.currentUserWorkspace.objectRecordsPermissions.length;
    evidence.current_user_object_permission_rows_match_definition_objects = cu.currentUserWorkspace.objectRecordsPermissions.every((p) => objById.has(p.objectMetadataId));
    evidence.current_user_object_permission_rows_with_uneditable_fields = cu.currentUserWorkspace.objectRecordsPermissions.filter((x) => x.uneditableFields.length).length;
    evidence.current_user_uneditable_field_entries = sum(cu.currentUserWorkspace.objectRecordsPermissions.map((x) => x.uneditableFields.length));
    evidence.current_user_object_permission_rows_with_unreadable_fields = cu.currentUserWorkspace.objectRecordsPermissions.filter((x) => x.unreadableFields.length).length;
    evidence.current_user_permission_flags = cu.currentUserWorkspace.permissionFlags.length;
    evidence.current_user_installed_applications_match_definitions = cu.currentWorkspace.installedApplications.every((a) => defIndex.get(a.id)?.kind === 'application');
  }
  const ses = firstOf('CurrentUserSessions')?.rec.response.body?.data?.currentUserSessions;
  if (ses) evidence.current_user_sessions = { listed: ses.length, is_current: ses.filter((x) => x.isCurrent).length, sign_ins_in_the_corpus: requests.filter((r) => r.opName === 'getAuthTokensFromLoginToken').length };
  const mm = firstOf('FindMinimalMetadata')?.rec.response.body?.data?.minimalMetadata;
  if (mm) evidence.minimal_metadata = { objects: mm.objectMetadataItems.length, views: mm.views.length, collection_hashes: mm.collectionHashes.length, collection_names: mm.collectionHashes.map((c) => c.collectionName), leaves_by_key: Object.fromEntries(Object.entries(mm).filter(([k]) => k !== '__typename').map(([k, v]) => [k, countLeaves(v) - countTypenames(v)])) };
  {
    const per = sessions.map((_, s) => Object.fromEntries((firstOf('FindMinimalMetadata', s)?.rec.response.body?.data?.minimalMetadata?.collectionHashes ?? []).map((c) => [c.collectionName, c.hash])));
    evidence.collection_hashes_that_differ_between_sessions = Object.fromEntries(Object.keys(per[0]).filter((k) => new Set(per.map((h) => h[k])).size > 1).map((k) => [k, per.map((h) => (h[k] ?? '').slice(0, 8))]));
  }
  const objs = firstOf('ObjectMetadataItems')?.rec.response.body?.data?.objects?.edges?.map((e) => e.node) ?? [];
  const morph = objs.flatMap((o) => o.fieldsList.flatMap((f) => (f.morphRelations ?? []).map((m) => ({ f, m }))));
  evidence.morph_relations_in_object_metadata = { entries: morph.length, source_field_name_differs_from_the_name_in_definitions: morph.filter(({ m }) => fieldById.get(m.sourceFieldMetadata.id)?.name !== m.sourceFieldMetadata.name).length, source_field_id_differs_from_the_morph_field_id: morph.filter(({ f, m }) => m.sourceFieldMetadata.id !== f.id).length };
  evidence.object_metadata_object_ids_found_in_definitions = `${objs.filter((o) => objById.has(o.id)).length}/${objs.length}`;
  evidence.object_metadata_fields_found_in_definitions = `${objs.flatMap((o) => o.fieldsList).filter((f) => fieldById.has(f.id)).length}/${objs.flatMap((o) => o.fieldsList).length}`;
}

// ---------------------------------------------------------------- (c) the reading: where each answer would come from (my reading; the evidence is computed above)
// Classes: 1 = derivable from definitions.json (1p: in part - the paths not found are listed); 2 = about the caller; 3 = server or workspace
// configuration; 4 = state the frontend also writes; 5 = something else (named); 'mixed' = parts of the answer belong to different classes.
const READING = {
  'AddQueryToEventStream': ['5', 'registration of a watched query on the live-update stream (one open event-stream connection); not workspace data'],
  'RemoveQueryFromEventStream': ['5', 'the same registry: unregisters a watched query from the event stream'],
  'TrackAnalytics': ['5', 'analytics sink: the server takes the page view; the answer is `success: true`, nothing is read back'],
  'MyConnectedAccounts': ['2', 'the caller\'s connected accounts (rows carry the caller\'s user-workspace id)'],
  'MyCalendarChannels': ['2', 'the caller\'s calendar channels (each points at one of the caller\'s connected accounts)'],
  'MyMessageChannels': ['2', 'the caller\'s message channels (each points at one of the caller\'s connected accounts)'],
  'GetAgentChatChannelSummaries': ['5', 'counts computed from agent-chat thread records (a viewer-scoped object), per caller'],
  'GetAgentChatOpenThreadsSummary': ['5', 'counts computed from agent-chat thread records (a viewer-scoped object), per caller'],
  'GetAgentChatChannels': ['4', 'agent-chat channels (workspace rows; `isAccessible` depends on the caller\'s roles); the resolver file also holds mutations'],
  'GetCurrentUser': ['mixed', 'the caller (user, member, permissions, sign-in options), the workspace\'s configuration, and the workspace-member records'],
  '(anonymous)': ['2', 'current user, id / e-mail / workspace name: the caller (sent by the Warehouse front component)'],
  'GetPublicWorkspaceDataByDomain': ['3', 'workspace public data and sign-in options for the requested origin'],
  'CheckUserExists': ['2', 'identity lookup of the e-mail asked about (the user table), before sign-in'],
  'GetLoginTokenFromCredentials': ['2', 'sign-in step 1: checks the password, mints a login token (`expiresAt` differs per call)'],
  'getAuthTokensFromLoginToken': ['2', 'sign-in step 2: exchanges the login token for the session tokens (`expiresAt` differs per call)'],
  'FindMinimalMetadata': ['mixed', 'objects (class 1, in part), views (class 4), per-collection cache hashes (class 5)'],
  'ObjectMetadataItems': ['1p', 'the object and field definitions: in definitions.json in part; the paths not found are listed'],
  'FindManyApplications': ['1p', 'installed applications: id, name and universal identifier are in definitions.json, the other keys are not'],
  'FindAllViews': ['4', 'views of tables, boards, calendars and lists; written by UpdateView and UpdateViewField'],
  'FindTableWidgetViews': ['4', 'views of the widget types; the same family as FindAllViews'],
  'FindFieldsWidgetViews': ['4', 'views of the fields widget; the same family as FindAllViews'],
  'UpdateView': ['4', 'writes a view (here: the board\'s grouping field)'],
  'UpdateViewField': ['4', 'writes a view field (a column\'s visibility, position, size, aggregate)'],
  'FindAllRecordPageLayouts': ['4', 'page layouts of the record pages (tabs and widgets); the resolver file also holds mutations'],
  'FindAllRecordFormPageLayouts': ['4', 'page layouts of the record forms; the resolver file also holds mutations'],
  'FindOnePageLayout': ['4', 'one page layout by id; the resolver file also holds mutations'],
  'FindOnePageLayoutType': ['4', 'the type of one page layout by id; the resolver file also holds mutations'],
  'GetIframeWidgetMediaPermissions': ['4', 'a page-layout widget by id (with its application\'s iframe permissions); the resolver file also holds mutations'],
  'FindManyNavigationMenuItems': ['4', 'the left navigation (favourites, folders, links); the resolver file also holds mutations'],
  'FindManyCommandMenuItems': ['4', 'the command menu\'s items; the resolver file also holds mutations'],
  'FindManyFrontComponents': ['5', 'application registry: the front components of installed applications'],
  'FindOneFrontComponent': ['5', 'application registry: one front component with its application\'s variables and permissions'],
  'GetApplicationSdkClientChecksums': ['5', 'application registry: checksums of an application\'s generated SDK clients'],
  'GenerateFrontComponentApplicationTokenPair': ['5', 'application runtime: mints an access and a refresh token for an application (`expiresAt` differs per call)'],
  'FindManyLogicFunctions': ['5', 'application registry: logic functions (none in this workspace)'],
  'GetRecordPermissions': ['2', 'the caller\'s permissions on the records asked about'],
  'FindManyTimelineActivityTypes': ['5', 'declarations by applications (timeline activity types); not in definitions.json; whether the frontend edits them: not established'],
  'GetAiChatUsage': ['2', 'the caller\'s AI chat usage (both values null in the corpus)'],
  'CurrentUserSessions': ['2', 'the caller\'s sessions; one more is written at each sign-in'],
  'Search': ['5', 'computed from records (search over the object tables); refused by the gateway today as record-derived'],
  'GetTimelineThreadsFromObjectRecord': ['5', 'computed from records (message threads of a record\'s related people)'],
  'GetTimelineThreadChannelsFromObjectRecord': ['5', 'computed from records (message channels of a record\'s message threads)'],
  'GetTimelineCalendarEventsFromObjectRecord': ['5', 'computed from records (calendar events of a record\'s related people)'],
  'GetCoreWorkflows': ['4', 'workflows (the workflow editor writes them); the resolver file also holds mutations'],
  'GetCoreWorkflow': ['4', 'one workflow by id; the resolver file also holds mutations'],
  'GET /manifest.json': ['3', 'a static file of the frontend build (the web-app manifest)'],
  'GET /rest/devices': ['5', 'a record read through the REST record API (the `device` object), not through GraphQL'],
};
const PARTS = {
  GetCurrentUser: { id: '2', firstName: '2', lastName: '2', email: '2', hasPassword: '2', canAccessFullAdminPanel: '2', canImpersonate: '2', supportUserHash: '2', onboardingStatus: '2', previousOnboardingStatus: '2', isWorkspaceCreator: '2', workspaceMember: '2', workspaceMembers: '5 (workspace-member records)', deletedWorkspaceMembers: '5 (workspace-member records)', currentUserWorkspace: '2', currentWorkspace: '3', availableWorkspaces: '2', userVars: '2' },
  FindMinimalMetadata: { objectMetadataItems: '1p', views: '4', collectionHashes: '5 (cache hashes of the metadata collections)' },
};
for (const op of operations) {
  const r = READING[op.name];
  op.reading = r ? { class: r[0], note: r[1], basis: 'my reading' } : { class: 'ns', note: 'not read', basis: 'none' };
  if (PARTS[op.name]) op.reading.parts = PARTS[op.name];
  if (upstream) { const files = [...new Set(op.root_fields.flatMap((f) => (upstream.by_root_field[f] ?? []).map((h) => h.file)))]; op.upstream = { files, root_fields: Object.fromEntries(op.root_fields.map((f) => [f, (upstream.by_root_field[f] ?? []).map((h) => `${h.file}:${h.line}`)])) }; }
}
const missingReading = operations.filter((o) => o.reading.class === 'ns').map((o) => o.name);
const classSummary = {};
for (const o of operations) { const c = classSummary[o.reading.class] ??= { operations: 0, requests: 0 }; c.operations++; c.requests += o.total; }

// non-GraphQL surface: where upstream serves it (paths found by reading; checked to exist and not to be listed as Enterprise)
let nonGraphql = null;
if (UPSTREAM) {
  const enterprise = new Set(fs.readFileSync(path.join(ECK, 'docs', 'enterprise-files.txt'), 'utf8').split('\n').map((l) => l.trim()).filter(Boolean));
  const table = {
    'GET /manifest.json': ['packages/twenty-front/public/manifest.json', 'packages/twenty-server/src/engine/core-modules/frontend/frontend.module.ts'],
    'GET /rest/devices': ['packages/twenty-server/src/engine/api/rest/core/controllers/rest-api-core.controller.ts'],
  };
  nonGraphql = Object.fromEntries(Object.entries(table).map(([k, files]) => [k, files.map((f) => ({ file: f, exists: fs.existsSync(path.join(path.resolve(UPSTREAM), f)), listed_as_enterprise: enterprise.has(f) }))]));
}

// ---------------------------------------------------------------- output
const byClass = {};
for (const r of requests) { const k = r.cl.cls === 'refuse' ? `refuse (${r.cl.why.replace(/ \(.*/, '')})` : r.cl.cls; byClass[k] = (byClass[k] ?? 0) + 1; }
const result = {
  tool: 'eck/corpus/tools/non-record-inventory.mjs (WP-060)',
  inputs: {
    corpus: rel(CORPUS), corpus_files: files.map((f) => ({ file: f, requests: requests.filter((r) => r.session === files.indexOf(f)).length, sha256: sha(fs.readFileSync(path.join(CORPUS, f), 'utf8')) })),
    definitions_json_sha256: sha(defsText), definitions_objects: defs.objects.length, definitions_fields: defs.fields.length, definitions_applications: defs.applications.length,
    ignore_toml: rel(IGNORE), ignore_toml_sha256: sha(ignoreText), upstream_searched: UPSTREAM ? true : false,
  },
  population: {
    requests: requests.length, record_operations: records.length, non_record: nonRecord.length, classifier_unknown: unknown,
    by_classification: Object.fromEntries(Object.entries(byClass).sort()),
    by_endpoint_non_record: Object.fromEntries([...new Set(nonRecord.map((r) => r.endpoint))].sort().map((e) => [e, nonRecord.filter((r) => r.endpoint === e).length])),
    recorded_lines_whose_response_does_not_reserialise_to_the_same_text: rawMismatch,
    requests_with_a_directive_or_root_fragment_the_mirror_cannot_classify: unknown,
  },
  distinct_operations: operations.length,
  class_summary_by_reading: Object.fromEntries(Object.entries(classSummary).sort()),
  operations_without_a_reading: missingReading,
  operations,
  evidence,
  caller_ids_looked_for: [...new Set(callerIds.values())].sort(),
  written_ids_found_in_answers: writes,
  startup: { sessions: startup, ...startupCompare },
  mutations,
  upstream,
  upstream_non_graphql: nonGraphql,
};
const json = JSON.stringify(result, null, 2) + '\n';
if (OUT) fs.writeFileSync(OUT, json); else process.stdout.write(json);

// ---------------------------------------------------------------- the tables of the document (Markdown), one block per table
if (MD) {
  const B = {};
  const fmt = (n) => n.toLocaleString('en-US');
  const sumOf = (f) => sum(operations.map(f));
  const cls = (name) => READING[name]?.[0] ?? 'ns';
  // T1
  {
    const L = ['| operation | endpoint | kind | root fields | ' + sessions.map((s) => s.slice(0, 2)).join(' | ') + ' | total | answer bytes min / median / max | with errors |', '|---|---|---|---|' + sessions.map(() => '--:').join('|') + '|--:|---|--:|'];
    for (const o of operations) L.push(`| ${o.name} | ${o.endpoint} | ${o.kind} | ${o.root_fields.join(', ') || '-'} | ${o.per_session.map((n) => n || '').join(' | ')} | ${o.total} | ${fmt(o.answer_bytes.min)} / ${fmt(o.answer_bytes.median)} / ${fmt(o.answer_bytes.max)} | ${o.answered_with_errors || ''} |`);
    L.push(`| **all ${operations.length} operations** | | | | ${sessions.map((_, s) => sumOf((o) => o.per_session[s])).join(' | ')} | **${sumOf((o) => o.total)}** | | ${sumOf((o) => o.answered_with_errors)} |`);
    B.T1 = L.join('\n');
    const kinds = {};
    for (const o of operations) { const k = kinds[o.kind] ??= { operations: 0, requests: 0 }; k.operations++; k.requests += o.total; }
    const L2 = ['| kind | operations | requests |', '|---|--:|--:|', ...Object.entries(kinds).sort().map(([k, v]) => `| ${k} | ${v.operations} | ${v.requests} |`), `| **all** | **${operations.length}** | **${sum(Object.values(kinds).map((v) => v.requests))}** |`];
    B.T1_kinds = L2.join('\n');
    const eps = {};
    for (const o of operations) { const k = eps[o.endpoint] ??= { operations: 0, requests: 0 }; k.operations++; k.requests += o.total; }
    B.T1_endpoints = ['| endpoint | operations | requests |', '|---|--:|--:|', ...Object.entries(eps).sort().map(([k, v]) => `| ${k} | ${v.operations} | ${v.requests} |`), `| **all** | **${operations.length}** | **${sum(Object.values(eps).map((v) => v.requests))}** |`].join('\n');
    const cl = {};
    for (const [k, v] of Object.entries(result.population.by_classification)) cl[k] = v;
    B.T0 = ['| what the classifier of `classify.rs` says (mirrored) | requests |', '|---|--:|', ...Object.entries(cl).map(([k, v]) => `| ${k} | ${v} |`), `| **all recorded requests** | **${requests.length}** |`].join('\n');
  }
  // T2
  {
    const L = ['| operation | requests | request identities (asked once) | repeated: identical / equal after rules / key order only / different | distinct answers (bytes / after rules) | differs inside one session | paths that differ (array positions as `*`) |', '|---|--:|--:|---|---|---|---|'];
    for (const o of operations) {
      const a = o.answers_change;
      const paths = Object.keys(a.different_paths);
      L.push(`| ${o.name} | ${o.total} | ${a.request_identities} (${a.asked_once}) | ${a.identical} / ${a.identical_after_rules} / ${a.key_order_only} / ${a.different} | ${a.distinct_answers_raw} / ${a.distinct_answers_after_rules} | ${a.different ? (a.differs_within_a_session ? 'yes' : 'no') : '-'} | ${paths.length ? paths.map((p) => `\`${p}\``).join('<br>') : ''} |`);
    }
    L.push(`| **all** | **${sumOf((o) => o.total)}** | | | | | |`);
    B.T2 = L.join('\n');
    // by category, so the requests add up
    const cat = (o) => { const a = o.answers_change; const rep = a.request_identities - a.asked_once; if (a.different) return 'some repeated request got different answers'; if (!rep) return 'no request was repeated: not comparable'; if (a.asked_once) return 'repeated requests identical; others asked once'; return 'every repeated request got byte-identical answers'; };
    const g = {};
    for (const o of operations) { const k = g[cat(o)] ??= { operations: 0, requests: 0, names: [] }; k.operations++; k.requests += o.total; k.names.push(o.name); }
    B.T2_categories = ['| outcome | operations | requests | operations |', '|---|--:|--:|---|', ...Object.entries(g).map(([k, v]) => `| ${k} | ${v.operations} | ${v.requests} | ${v.names.join(', ')} |`), `| **all** | **${sum(Object.values(g).map((v) => v.operations))}** | **${sum(Object.values(g).map((v) => v.requests))}** | |`].join('\n');
  }
  // T3
  {
    const L = ['| operation | class | reading (mine) | evidence computed from the corpus |', '|---|---|---|---|'];
    for (const o of operations) {
      const ev = [];
      if (Object.keys(o.caller_ids_found_in).length) ev.push('holds the caller\'s ' + Object.entries(o.caller_ids_found_in).map(([k, n]) => `${k} (${n}/${o.total} requests)`).join(', '));
      const w = writes.find((x) => x.mutation === o.operation);
      if (w) ev.push(`writes ids found as an \`id\` in the answers of: ${Object.entries(w.answers_holding_a_written_id_as_an_id).map(([k, n]) => `${k.replace(/^\/\w+ /, '')} (${n})`).join(', ')}`);
      const written = writes.filter((x) => x.answers_holding_a_written_id_as_an_id[o.operation]);
      if (written.length) ev.push(`holds an id written by ${written.map((x) => x.mutation.replace(/^\/\w+ /, '')).join(', ')} (${written.map((x) => x.answers_holding_a_written_id_as_an_id[o.operation]).join(', ')} requests)`);
      const d = o.against_definitions;
      if (d.equal) ev.push(`${fmt(d.equal)} of ${fmt(d.leaf_instances)} leaves equal to definitions.json`);
      if (o.answers_change.different) ev.push('answers differ between sessions (T2)');
      if (o.upstream && ['4'].includes(o.reading.class)) { const mut = [...new Set(o.root_fields.flatMap((f) => (upstream.by_root_field[f] ?? []).flatMap((h) => h.mutations_in_the_same_file)))]; if (mut.length) ev.push(`the resolver file also has mutations: ${mut.slice(0, 8).join(', ')}${mut.length > 8 ? `, ... (${mut.length})` : ''}`); }
      L.push(`| ${o.name} | ${o.reading.class} | ${o.reading.note} | ${ev.join('; ') || '-'} |`);
    }
    B.T3 = L.join('\n');
    const names = { 1: 'derivable from definitions.json', '1p': 'derivable from definitions.json in part', 2: 'about the caller', 3: 'server or workspace configuration', 4: 'state the frontend also writes', 5: 'something else (named in the reading)', mixed: 'parts of the answer belong to different classes', ns: 'not read' };
    B.T3_summary = ['| class | meaning | operations | requests |', '|---|---|--:|--:|', ...Object.entries(classSummary).sort().map(([k, v]) => `| ${k} | ${names[k]} | ${v.operations} | ${v.requests} |`), `| **all** | | **${sum(Object.values(classSummary).map((v) => v.operations))}** | **${sum(Object.values(classSummary).map((v) => v.requests))}** |`].join('\n');
    const ex = { 1: [], '1p': [], 2: [], 3: [], 4: [], 5: [], mixed: [] };
    for (const o of operations) (ex[o.reading.class] ??= []).push(o.name);
    B.T3_lists = Object.entries(ex).filter(([, v]) => v.length).map(([k, v]) => `- class ${k} (${v.length}): ${v.join(', ')}`).join('\n');
    B.T3_parts = ['| operation | top-level part | leaves in one answer | class (my reading) |', '|---|---|--:|---|', ...Object.entries(evidence.current_user_leaves_by_top_level_key ?? {}).map(([k, n]) => `| GetCurrentUser | ${k} | ${n} | ${PARTS.GetCurrentUser[k] ?? '?'} |`), ...Object.entries(evidence.minimal_metadata?.leaves_by_key ?? {}).map(([k, n]) => `| FindMinimalMetadata | ${k} | ${n} | ${PARTS.FindMinimalMetadata[k] ?? '?'} |`)].join('\n');
  }
  // T4: against definitions.json
  {
    const L = ['| operation | distinct answers counted | leaves | equal to definitions.json | same key, different value | key not in the entry | no entry found | `__typename` left out | all leaves equal |', '|---|--:|--:|--:|--:|--:|--:|--:|---|'];
    for (const o of operations) { const d = o.against_definitions; L.push(`| ${o.name} | ${d.distinct_answers_counted} | ${fmt(d.leaf_instances)} | ${fmt(d.equal)} | ${d.differs} | ${fmt(d.missing_key)} | ${fmt(d.no_definition)} | ${fmt(d.typename_leaves_left_out)} | ${d.fully_derivable ? 'yes' : 'no'} |`); }
    B.T4 = L.join('\n');
    const lists = [];
    for (const name of ['FindManyApplications', 'FindMinimalMetadata', 'ObjectMetadataItems', 'GetCurrentUser']) {
      const o = operations.find((x) => x.name === name); const d = o.against_definitions;
      lists.push(`#### ${name}\n\nFound (same path, same value, on the entry with the same id):\n\n\`\`\`\n${d.shapes_found_equal.join('\n') || 'none'}\n\`\`\`\n`);
      if (name === 'GetCurrentUser') { lists.push(`Not found: ${d.shapes_not_found.length} path shapes, ${fmt(d.missing_key + d.no_definition + d.differs)} leaves; the full list is in the JSON (\`operations[].against_definitions.shapes_not_found\`).\n`); continue; }
      lists.push('Not found (path; leaves with a different value / key not in the entry / no entry):\n');
      lists.push('```');
      for (const x of d.shapes_not_found) lists.push(`${x.shape}  ${x.differs} / ${x.missing_key} / ${x.no_definition}`);
      lists.push('```\n');
    }
    B.T4_lists = lists.join('\n');
  }
  // T5: the start-up
  {
    const s2 = startup[1];
    const L = ['| # | seq | operation | endpoint | class (my reading) |', '|--:|--:|---|---|---|'];
    for (const x of s2.before_first_people_list) L.push(`| ${x.n} | ${x.seq} | ${x.op} | ${x.endpoint} | ${x.record ? 'record operation' : cls(x.op)} |`);
    B.T5_session02 = L.join('\n');
    B.T5_summary = ['| session | requests before the first record request | the first record request | requests before the first `FindManyPeople` (non-record + record) |', '|---|--:|---|---|', ...startup.map((s) => `| ${s.session} | ${s.non_record_before_first_record_request.length} (all non-record) | #${s.first_record_request_index} ${s.first_record_request} | ${s.before_first_people_list ? `#${s.first_people_list_index}: ${s.before_first_people_list.filter((x) => !x.record).length} + ${s.before_first_people_list.filter((x) => x.record).length}` : 'none'} |`)].join('\n');
    // section 1c of eck/docs/notes/first-corpus-observed.md (a cold load of /objects/people, browser order); copied, not computed from the corpus
    const COLD = [[2, 'GET /manifest.json'], [3, 'OnEventSubscription (the live-update stream; subscription, not recorded)'], [4, 'GetCurrentUser'], [5, 'FindMinimalMetadata'], [6, 'GetPublicWorkspaceDataByDomain'], [7, 'FindManyApplications'], [8, 'MyConnectedAccounts'], [9, 'FindManyAgentChatThreads [record operation]'], [10, 'GetAgentChatChannels'], [11, 'GetAgentChatChannelSummaries'], [12, 'GetAgentChatOpenThreadsSummary'], [13, 'TrackAnalytics'], [14, 'AddQueryToEventStream'], [15, 'MyMessageChannels'], [16, 'MyCalendarChannels'], [17, 'AggregatePeople [record operation]'], [18, 'FindManyPeople [record operation: the first People list]']];
    B.T5_cold = ['| # in section 1c (browser order; not from the corpus) | operation | class (my reading) |', '|--:|---|---|', ...COLD.map(([n, name]) => `| ${n} | ${name} | ${/record operation/.test(name) ? 'record' : /^OnEventSubscription/.test(name) ? '5' : cls(name)} |`)].join('\n');
  }
  // T6: mutations
  {
    const m = (name) => mutations.find((x) => x.operation.endsWith(` ${name}`));
    const uvf = m('UpdateViewField');
    B.T6_viewfields = ['| session | seq | field of the view | isVisible | position | size | aggregateOperation |', '|---|--:|---|---|--:|--:|---|', ...uvf.calls.map((c) => `| ${c.session} | ${c.seq} | ${c.field} | ${c.update.isVisible} | ${c.update.position} | ${c.update.size} | ${c.update.aggregateOperation ?? 'null'} |`)].join('\n');
    const uv = m('UpdateView');
    B.T6_views = ['| session | seq | view | object | changes | grouping field set |', '|---|--:|---|---|---|---|', ...uv.calls.map((c) => `| ${c.session} | ${c.seq} | ${c.view} | ${c.object} | ${c.input.join(', ')} | ${c.group_by_field} |`)].join('\n');
    const ta = m('TrackAnalytics');
    B.T6_track = ['| type and name | requests |', '|---|--:|', ...Object.entries(ta.by_type_and_name).map(([k, v]) => `| ${k} | ${v} |`)].join('\n');
    B.T6_track_paths = Object.entries(ta.distinct_pathnames).map(([k, v]) => `\`${k}\` ${v}`).join(', ');
    const grp = (by) => { const g = {}; for (const [k, v] of Object.entries(by)) { const c = k.replace(/-(?:<uuid>|[A-Za-z]+)$/, '-*').replace(/^(record-table-(?:empty|virtualized))-.*/, '$1-*').replace(/^record-(show|board|list)-.*/, 'record-$1-*'); g[c] = (g[c] ?? 0) + v; } return g; };
    const add = grp(m('AddQueryToEventStream').by_query_id_pattern); const rem = grp(m('RemoveQueryFromEventStream').by_query_id_pattern);
    const keys = [...new Set([...Object.keys(add), ...Object.keys(rem)])].sort();
    B.T6_events = ['| queryId family | AddQueryToEventStream | RemoveQueryFromEventStream |', '|---|--:|--:|', ...keys.map((k) => `| ${k} | ${add[k] ?? 0} | ${rem[k] ?? 0} |`), `| **all** | **${sum(Object.values(add))}** | **${sum(Object.values(rem))}** |`].join('\n');
    const L = ['| mutation | requests | sessions (01 02 03 04 05) | answered |', '|---|--:|---|---|'];
    for (const x of mutations) { const o = operations.find((y) => y.operation === x.operation); L.push(`| ${o.name} | ${o.total} | ${o.per_session.join(' ')} | ${[...new Set(ops.get(o.operation).reqs.map((r) => JSON.stringify(r.rec.response.body?.data ? Object.fromEntries(Object.entries(r.rec.response.body.data).map(([k, v]) => [k, typeof v === 'object' && v ? '{...}' : v])) : null)))].join(' ')} |`); }
    L.push(`| **all ${mutations.length} mutations** | **${sum(mutations.map((x) => x.total))}** | | |`);
    B.T6_all = L.join('\n');
  }
  // T7: upstream
  if (upstream) {
    const L = ['| operation | root field | where upstream implements it |', '|---|---|---|'];
    for (const o of operations) {
      if (o.name === 'GET /manifest.json' || o.name === 'GET /rest/devices') { L.push(`| ${o.name} | - | ${nonGraphql[o.name].map((f) => `\`${f.file}\``).join(', ')} |`); continue; }
      for (const f of o.root_fields) L.push(`| ${o.name} | ${f} | ${(upstream.by_root_field[f] ?? []).map((h) => `\`${h.file.replace('packages/twenty-server/src/', '')}:${h.line}\``).join(', ') || 'not found'} |`);
    }
    B.T7 = L.join('\n');
  }
  fs.writeFileSync(MD, Object.entries(B).map(([k, v]) => `<<<${k}\n${v}\n>>>`).join('\n') + '\n');
}
