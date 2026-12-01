// Compares two recorded corpora by operation (WP-071 stage 0): which operations the stock frontend sends in one and not the other, which it
// sends in both with a different document or different variables, per session and in all, and the start-up sequence side by side.
//
//   node eck/corpus/tools/corpus-diff.mjs [--a eck/corpus/v2.59.3] [--b eck/corpus/v2.65.1] [--json <file>] [--detail]
//        [--schema-b eck/contract/v2.65.1/schema]   check each root field of B's operations against that schema's roots (exists, arguments)
// Reads the `.jsonl` files of two corpora (eck/corpus/FORMAT.md); no network. An operation is identified by its path and operation name
// (a request with no name is `(anonymous)`; a request that is not a GraphQL body is `METHOD path`).
//   document changed:  the whitespace-normalised text differs from every document A sent for that operation; the printout names the
//                      identifiers added and removed
//   variables changed: the shape of the variables differs (object keys, element shapes of arrays; leaf values are reduced to their type,
//                      because ids, dates and search terms differ between two recordings of the same clicks)
import fs from 'node:fs';
import path from 'node:path';
import { ECK } from './lib.mjs';
import { identifiers, normalise, operationOf, rootFields, shapeOf } from './corpus-lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const A_DIR = path.resolve(opt('a', path.join(ECK, 'corpus', 'v2.59.3')));
const B_DIR = path.resolve(opt('b', path.join(ECK, 'corpus', 'v2.65.1')));
const JSON_OUT = opt('json', '');
const SCHEMA_B = opt('schema-b', '');
const DETAIL = args.includes('--detail');

const load = (dir) => {
  const sessions = {};
  for (const f of fs.readdirSync(dir).filter((x) => x.endsWith('.jsonl')).sort()) {
    const records = fs.readFileSync(path.join(dir, f), 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l));
    sessions[f.replace(/\.jsonl$/, '')] = records.map((r) => ({ seq: r.seq, status: r.response?.status, ...operationOf(r) }));
  }
  return sessions;
};

const index = (requests) => {
  const ops = new Map(); // key -> { count, documents: Set(normalised), shapes: Set(json), first }
  requests.forEach((r, n) => {
    const o = ops.get(r.key) ?? { count: 0, documents: new Map(), shapes: new Set(), first: n };
    o.count++;
    if (r.document != null) {
      const d = normalise(r.document);
      if (!o.documents.has(d)) o.documents.set(d, r.document);
      o.shapes.add(JSON.stringify(shapeOf(r.variables)));
    }
    ops.set(r.key, o);
  });
  return ops;
};

const A = load(A_DIR), B = load(B_DIR);
const sessionNames = [...new Set([...Object.keys(A), ...Object.keys(B)])].sort();

const compareOps = (a, b) => {
  const added = [...b.keys()].filter((k) => !a.has(k)).sort();
  const removed = [...a.keys()].filter((k) => !b.has(k)).sort();
  const docChanged = [], varsChanged = [];
  for (const k of [...a.keys()].filter((x) => b.has(x)).sort()) {
    const oa = a.get(k), ob = b.get(k);
    if (!oa.documents.size && !ob.documents.size) continue;
    const da = new Set(oa.documents.keys()), db = new Set(ob.documents.keys());
    const sameDocs = da.size === db.size && [...da].every((d) => db.has(d));
    if (!sameDocs) {
      const idA = new Set(), idB = new Set();
      for (const d of oa.documents.values()) for (const x of identifiers(d)) idA.add(x);
      for (const d of ob.documents.values()) for (const x of identifiers(d)) idB.add(x);
      docChanged.push({ operation: k, identifiersAdded: [...idB].filter((x) => !idA.has(x)).sort(), identifiersRemoved: [...idA].filter((x) => !idB.has(x)).sort(), documentsBefore: da.size, documentsAfter: db.size });
    }
    const sa = new Set(oa.shapes), sb = new Set(ob.shapes);
    if (!(sa.size === sb.size && [...sa].every((s) => sb.has(s)))) varsChanged.push({ operation: k, shapesOnlyBefore: [...sa].filter((s) => !sb.has(s)).length, shapesOnlyAfter: [...sb].filter((s) => !sa.has(s)).length, example: { before: [...sa].filter((s) => !sb.has(s))[0] ?? null, after: [...sb].filter((s) => !sa.has(s))[0] ?? null } });
  }
  return { added, removed, docChanged, varsChanged, same: a.size - removed.length - docChanged.length };
};

const report = { a: A_DIR, b: B_DIR, sessions: {}, all: null, startUp: {} };
const flat = (S) => Object.values(S).flat();
for (const name of sessionNames) {
  const ra = A[name] ?? [], rb = B[name] ?? [];
  const ia = index(ra), ib = index(rb);
  report.sessions[name] = { requestsBefore: ra.length, requestsAfter: rb.length, distinctBefore: ia.size, distinctAfter: ib.size, ...compareOps(ia, ib) };
}
report.all = { requestsBefore: flat(A).length, requestsAfter: flat(B).length, ...(() => { const ia = index(flat(A)), ib = index(flat(B)); return { distinctBefore: ia.size, distinctAfter: ib.size, ...compareOps(ia, ib) }; })() };

// the start-up sequence: the requests before the first list (FindMany... of a record object on /graphql) and before the first FindManyPeople
const startUp = (requests) => {
  const firstRecord = requests.findIndex((r) => r.key.startsWith('/graphql '));
  const firstPeople = requests.findIndex((r) => r.key === '/graphql FindManyPeople');
  const names = (n) => requests.slice(0, n).map((r) => r.key.replace(/^\/(graphql|metadata) /, (m, p) => (p === 'graphql' ? 'G ' : 'M ')));
  return { firstRecord, firstPeople, beforeFirstRecord: names(firstRecord < 0 ? requests.length : firstRecord), beforeFirstPeople: names(firstPeople < 0 ? requests.length : firstPeople) };
};
const multiset = (list) => { const m = new Map(); for (const x of list) m.set(x, (m.get(x) ?? 0) + 1); return m; };
for (const name of sessionNames) {
  const a = startUp(A[name] ?? []), b = startUp(B[name] ?? []);
  const ma = multiset(a.beforeFirstRecord), mb = multiset(b.beforeFirstRecord);
  const keys = [...new Set([...ma.keys(), ...mb.keys()])].sort();
  report.startUp[name] = { before: { firstRecordAt: a.firstRecord + 1, beforeFirstPeople: a.beforeFirstPeople.length }, after: { firstRecordAt: b.firstRecord + 1, beforeFirstPeople: b.beforeFirstPeople.length }, orderBefore: a.beforeFirstRecord, orderAfter: b.beforeFirstRecord, multiset: keys.map((k) => ({ operation: k, before: ma.get(k) ?? 0, after: mb.get(k) ?? 0 })).filter((x) => x.before !== x.after || DETAIL) };
}

// B's root fields against a schema (the one B was recorded on)
if (SCHEMA_B) {
  const sch = {};
  for (const endpoint of ['graphql', 'metadata']) {
    const raw = JSON.parse(fs.readFileSync(path.join(path.resolve(SCHEMA_B), `${endpoint}.json`), 'utf8'));
    const s = (raw.data ?? raw).__schema;
    const roots = {};
    for (const which of ['queryType', 'mutationType', 'subscriptionType']) {
      const t = s[which] && s.types.find((x) => x.name === s[which].name);
      for (const f of t?.fields ?? []) roots[f.name] = { which, args: f.args.map((a) => a.name) };
    }
    sch[endpoint] = roots;
  }
  const problems = [];
  const seen = new Set();
  for (const r of flat(B)) {
    if (r.document == null || seen.has(r.key)) continue;
    seen.add(r.key);
    const endpoint = r.key.startsWith('/graphql') ? 'graphql' : 'metadata';
    for (const f of rootFields(r.document)) if (!(f in sch[endpoint])) problems.push({ operation: r.key, rootField: f, problem: 'not a root field of the schema' });
  }
  report.rootFieldCheck = { operationsChecked: seen.size, problems };
}

// ---- print ---------------------------------------------------------------------------------------------------------------------------
const say = (s = '') => console.log(s);
const list = (a, n = 30) => (a.length <= n ? a.join(', ') : `${a.slice(0, n).join(', ')}, ... (+${a.length - n})`);
say(`requests: ${report.all.requestsBefore} -> ${report.all.requestsAfter}; distinct operations: ${report.all.distinctBefore} -> ${report.all.distinctAfter}; in both and the same: ${report.all.same}`);
say(`added ${report.all.added.length}, removed ${report.all.removed.length}, document changed ${report.all.docChanged.length}, variables changed ${report.all.varsChanged.length}`);
say();
say('| session | requests before | after | distinct before | after | added | removed | document changed | variables changed |');
say('|---|--:|--:|--:|--:|--:|--:|--:|--:|');
for (const [name, s] of Object.entries(report.sessions)) say(`| ${name} | ${s.requestsBefore} | ${s.requestsAfter} | ${s.distinctBefore} | ${s.distinctAfter} | ${s.added.length} | ${s.removed.length} | ${s.docChanged.length} | ${s.varsChanged.length} |`);
say();
say(`added: ${list(report.all.added, 200)}`);
say(`removed: ${list(report.all.removed, 200)}`);
say('document changed:');
for (const d of report.all.docChanged) say(`  ${d.operation}: documents ${d.documentsBefore} -> ${d.documentsAfter}; + ${list(d.identifiersAdded, 25)}; - ${list(d.identifiersRemoved, 25)}`);
say('variables changed:');
for (const d of report.all.varsChanged) say(`  ${d.operation}: ${d.example.before ?? '-'} => ${d.example.after ?? '-'}`.slice(0, 600));
say();
for (const [name, s] of Object.entries(report.startUp)) {
  say(`start-up ${name}: first record request at #${s.before.firstRecordAt} -> #${s.after.firstRecordAt}; before the first FindManyPeople ${s.before.beforeFirstPeople} -> ${s.after.beforeFirstPeople} requests`);
  for (const m of s.multiset) say(`    ${m.operation}: ${m.before} -> ${m.after}`);
}
if (report.rootFieldCheck) { say(); say(`root fields of B's operations against ${SCHEMA_B}: ${report.rootFieldCheck.operationsChecked} operations; problems ${report.rootFieldCheck.problems.length}`); for (const p of report.rootFieldCheck.problems) say(`  ${p.operation}: ${p.rootField}`); }
if (JSON_OUT) { fs.writeFileSync(path.resolve(JSON_OUT), JSON.stringify(report, null, 1)); say(`wrote ${path.resolve(JSON_OUT)}`); }
