// The difference between two schema snapshots (WP-071 stage 0): for each endpoint (`graphql`, `metadata`), the root fields added, removed
// and changed (arguments, argument types, defaults, return type), the types added, removed and changed, and the types the changed root
// fields reach. For `graphql` the record roots are also grouped into families (one family per object) and compared by kind (find many,
// find one, group-by, create / update / delete / destroy / restore, one and many, merge), so "the pattern holds for every object" is a count.
//
//   node eck/corpus/tools/schema-diff.mjs [--from eck/contract/v2.59.3/schema] [--to eck/contract/v2.65.1/schema]
//        [--json <file>]        the full report, machine readable (default: not written)
//        [--detail]             print the changed root fields and types one by one (default: counts and the record-root patterns)
//        [--roots a,b,c]        the same for named /metadata root fields (the sign-in operations, for example)
//        [--ops <corpus dir>]   for every operation of that recorded corpus: its root fields, whether they changed, and the changed types they reach
// Reads two directories of `schema-snapshot.mjs` output; no network.
import fs from 'node:fs';
import path from 'node:path';
import { ECK } from './lib.mjs';
import { operationOf, rootFields } from './corpus-lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const FROM = path.resolve(opt('from', path.join(ECK, 'contract', 'v2.59.3', 'schema')));
const TO = path.resolve(opt('to', path.join(ECK, 'contract', 'v2.65.1', 'schema')));
const JSON_OUT = opt('json', '');
const DETAIL = args.includes('--detail');
const OPS = opt('ops', '');
const ROOT_NAMES = opt('roots', '');

const load = (dir, endpoint) => {
  const raw = JSON.parse(fs.readFileSync(path.join(dir, `${endpoint}.json`), 'utf8'));
  return (raw.data ?? raw).__schema;
};

/** `[Person!]!` for a type reference. */
export const sig = (t) => (t.kind === 'NON_NULL' ? `${sig(t.ofType)}!` : t.kind === 'LIST' ? `[${sig(t.ofType)}]` : t.name);
/** The named type at the bottom of a reference. */
export const named = (t) => (t.ofType ? named(t.ofType) : t.name);
const isList = (t) => (t.kind === 'NON_NULL' ? isList(t.ofType) : t.kind === 'LIST');

const fieldSig = (f) => ({
  type: sig(f.type),
  args: Object.fromEntries((f.args ?? []).map((a) => [a.name, `${sig(a.type)}${a.defaultValue != null ? ` = ${a.defaultValue}` : ''}`])),
  deprecated: f.isDeprecated ? (f.deprecationReason ?? true) : false,
});

const diffMaps = (a, b) => {
  const added = Object.keys(b).filter((k) => !(k in a));
  const removed = Object.keys(a).filter((k) => !(k in b));
  const changed = Object.keys(a).filter((k) => k in b && JSON.stringify(a[k]) !== JSON.stringify(b[k]));
  return { added, removed, changed };
};

/** What differs between two root fields: the return type, and the arguments added, removed, changed. */
const diffField = (a, b) => {
  const out = {};
  if (a.type !== b.type) out.type = [a.type, b.type];
  const d = diffMaps(a.args, b.args);
  if (d.added.length) out.argsAdded = Object.fromEntries(d.added.map((k) => [k, b.args[k]]));
  if (d.removed.length) out.argsRemoved = Object.fromEntries(d.removed.map((k) => [k, a.args[k]]));
  if (d.changed.length) out.argsChanged = Object.fromEntries(d.changed.map((k) => [k, [a.args[k], b.args[k]]]));
  if (JSON.stringify(a.deprecated) !== JSON.stringify(b.deprecated)) out.deprecated = [a.deprecated, b.deprecated];
  return out;
};

const typeShape = (t) => ({
  kind: t.kind,
  fields: Object.fromEntries((t.fields ?? []).map((f) => [f.name, fieldSig(f)])),
  inputFields: Object.fromEntries((t.inputFields ?? []).map((f) => [f.name, `${sig(f.type)}${f.defaultValue != null ? ` = ${f.defaultValue}` : ''}`])),
  enumValues: (t.enumValues ?? []).map((v) => v.name),
  possibleTypes: (t.possibleTypes ?? []).map((p) => p.name).sort(),
  interfaces: (t.interfaces ?? []).map((p) => p.name).sort(),
});

const diffType = (a, b) => {
  const out = {};
  if (a.kind !== b.kind) out.kind = [a.kind, b.kind];
  const f = diffMaps(a.fields, b.fields);
  const fieldsChanged = Object.fromEntries(f.changed.map((k) => [k, diffField(a.fields[k], b.fields[k])]).filter(([, d]) => Object.keys(d).length));
  if (f.added.length) out.fieldsAdded = f.added;
  if (f.removed.length) out.fieldsRemoved = f.removed;
  if (Object.keys(fieldsChanged).length) out.fieldsChanged = fieldsChanged;
  const i = diffMaps(a.inputFields, b.inputFields);
  if (i.added.length) out.inputFieldsAdded = i.added;
  if (i.removed.length) out.inputFieldsRemoved = i.removed;
  if (i.changed.length) out.inputFieldsChanged = Object.fromEntries(i.changed.map((k) => [k, [a.inputFields[k], b.inputFields[k]]]));
  const ea = new Set(a.enumValues), eb = new Set(b.enumValues);
  const ev = { added: [...eb].filter((x) => !ea.has(x)), removed: [...ea].filter((x) => !eb.has(x)) };
  if (ev.added.length) out.enumValuesAdded = ev.added;
  if (ev.removed.length) out.enumValuesRemoved = ev.removed;
  if (JSON.stringify(a.possibleTypes) !== JSON.stringify(b.possibleTypes)) out.possibleTypes = [a.possibleTypes, b.possibleTypes];
  if (JSON.stringify(a.interfaces) !== JSON.stringify(b.interfaces)) out.interfaces = [a.interfaces, b.interfaces];
  return out;
};

/** Every named type reachable from the given root fields (return types, argument types, then the fields of those types). */
const reachFrom = (schema, rootFieldRefs) => {
  const byName = new Map(schema.types.map((t) => [t.name, t]));
  const seen = new Set();
  const stack = [];
  const push = (n) => { if (n && !seen.has(n)) { seen.add(n); stack.push(n); } };
  for (const f of rootFieldRefs) { push(named(f.type)); for (const a of f.args ?? []) push(named(a.type)); }
  while (stack.length) {
    const t = byName.get(stack.pop());
    if (!t) continue;
    for (const f of t.fields ?? []) { push(named(f.type)); for (const a of f.args ?? []) push(named(a.type)); }
    for (const f of t.inputFields ?? []) push(named(f.type));
    for (const p of t.possibleTypes ?? []) push(p.name);
  }
  return seen;
};

const ROOTS = ['Query', 'Mutation', 'Subscription'];
const rootOf = (schema, which) => {
  const name = schema[`${which.toLowerCase()}Type`]?.name;
  return name ? schema.types.find((t) => t.name === name) : null;
};

// ---- the record roots: one family per object, grouped by kind --------------------------------------------------------------------------
/** The record objects of a schema: the `X` of every Query field that returns `XConnection` and takes a `filter: XFilterInput`. */
const recordObjects = (schema) => {
  const q = rootOf(schema, 'Query');
  const objects = new Map(); // X -> { findMany: field name }
  for (const f of q?.fields ?? []) {
    const n = named(f.type);
    if (!n.endsWith('Connection') || n.endsWith('GroupByConnection')) continue;
    const x = n.slice(0, -'Connection'.length);
    if (f.args.some((a) => named(a.type) === `${x}FilterInput`)) objects.set(x, { findMany: f.name });
  }
  return objects;
};

/** The kind of a root field of the family of object `x`, or null when it is not a record root of that object. */
const kindOf = (rootName, f, x) => {
  const ret = named(f.type);
  const touches = ret === x || ret === `${x}Connection` || ret === `${x}GroupByConnection` || f.args.some((a) => [`${x}FilterInput`, `${x}CreateInput`, `${x}UpdateInput`].includes(named(a.type)));
  if (!touches) return null;
  if (rootName === 'Query') {
    if (ret === `${x}Connection`) return isList(f.type) ? 'findDuplicates' : 'findMany';
    if (ret === x) return 'findOne';
    if (ret === `${x}GroupByConnection`) return 'groupBy';
    return `query:${f.name.replace(/^[a-z]+?(?=[A-Z]|$)/, '')}`; // for example a duplicates finder
  }
  const m = /^(create|update|delete|destroy|restore|merge)/.exec(f.name);
  if (!m) return `mutation:other`;
  return `${m[1]}${isList(f.type) ? 'Many' : 'One'}`;
};

/** A root field with the object's name made generic, so two objects' roots can be compared. */
const generic = (f, x) => {
  const g = (t) => sig(t).replace(new RegExp(`\\b${x}`, 'g'), '<Obj>');
  return JSON.stringify({ type: g(f.type), args: Object.fromEntries((f.args ?? []).map((a) => [a.name, `${g(a.type)}${a.defaultValue != null ? ` = ${a.defaultValue}` : ''}`])) });
};

const families = (schema) => {
  const out = new Map(); // X -> kind -> { field, shape }
  const objects = recordObjects(schema);
  const roots = ['Query', 'Mutation'].map((r) => [r, rootOf(schema, r)]);
  for (const x of objects.keys()) {
    const fam = {};
    for (const [rootName, root] of roots) {
      for (const f of root?.fields ?? []) {
        const kind = kindOf(rootName, f, x);
        if (!kind) continue;
        (fam[kind] ??= []).push({ field: f.name, shape: generic(f, x), full: fieldSig(f) });
      }
    }
    out.set(x, fam);
  }
  return out;
};

const compareFamilies = (from, to) => {
  const fa = families(from), fb = families(to);
  const objectsAdded = [...fb.keys()].filter((x) => !fa.has(x));
  const objectsRemoved = [...fa.keys()].filter((x) => !fb.has(x));
  const both = [...fa.keys()].filter((x) => fb.has(x));
  const kinds = new Set();
  for (const x of both) for (const k of [...Object.keys(fa.get(x)), ...Object.keys(fb.get(x))]) kinds.add(k);
  const perKind = {};
  for (const kind of [...kinds].sort()) {
    const counts = new Map(); // "before => after" signature pair -> objects
    for (const x of both) {
      const a = fa.get(x)[kind]?.map((e) => e.shape).sort().join(' | ') ?? '(absent)';
      const b = fb.get(x)[kind]?.map((e) => e.shape).sort().join(' | ') ?? '(absent)';
      const key = JSON.stringify([a, b]);
      if (!counts.has(key)) counts.set(key, []);
      counts.get(key).push(x);
    }
    perKind[kind] = [...counts.entries()].map(([key, objs]) => { const [before, after] = JSON.parse(key); return { objects: objs.length, before, after, same: before === after, examples: objs.slice(0, 6), ...(objs.length <= 12 ? { all: objs } : {}) }; })
      .sort((p, q) => q.objects - p.objects);
  }
  return { objects: { before: fa.size, after: fb.size, both: both.length, added: objectsAdded, removed: objectsRemoved }, perKind, famA: fa, famB: fb };
};

// ---- one endpoint ---------------------------------------------------------------------------------------------------------------------
const diffEndpoint = (endpoint) => {
  const from = load(FROM, endpoint), to = load(TO, endpoint);
  const out = { endpoint, types: { before: from.types.length, after: to.types.length }, roots: {} };
  const fromTypes = Object.fromEntries(from.types.map((t) => [t.name, typeShape(t)]));
  const toTypes = Object.fromEntries(to.types.map((t) => [t.name, typeShape(t)]));
  const td = diffMaps(fromTypes, toTypes);
  const typesChanged = Object.fromEntries(td.changed.map((k) => [k, diffType(fromTypes[k], toTypes[k])]).filter(([, d]) => Object.keys(d).length));
  out.typeDiff = { added: td.added, removed: td.removed, changed: typesChanged };
  const reachedRefs = [];
  for (const which of ROOTS) {
    const a = rootOf(from, which), b = rootOf(to, which);
    const fa = Object.fromEntries((a?.fields ?? []).map((f) => [f.name, fieldSig(f)]));
    const fb = Object.fromEntries((b?.fields ?? []).map((f) => [f.name, fieldSig(f)]));
    const d = diffMaps(fa, fb);
    const changed = Object.fromEntries(d.changed.map((k) => [k, diffField(fa[k], fb[k])]).filter(([, x]) => Object.keys(x).length));
    out.roots[which] = { before: Object.keys(fa).length, after: Object.keys(fb).length, added: d.added, removed: d.removed, changed };
    for (const f of b?.fields ?? []) if (d.added.includes(f.name) || f.name in changed) reachedRefs.push(f);
  }
  const reached = reachFrom(to, reachedRefs);
  Object.defineProperty(out, '_to', { value: to, enumerable: false });
  out.reached = {
    byChangedOrAddedRootFields: reached.size,
    ofWhichAddedTypes: td.added.filter((n) => reached.has(n)).length,
    ofWhichChangedTypes: Object.keys(typesChanged).filter((n) => reached.has(n)).length,
    changedTypesNotReached: Object.keys(typesChanged).filter((n) => !reached.has(n)),
  };
  const dirA = new Set(from.directives.map((x) => x.name)), dirB = new Set(to.directives.map((x) => x.name));
  out.directives = { added: [...dirB].filter((n) => !dirA.has(n)), removed: [...dirA].filter((n) => !dirB.has(n)) };
  if (endpoint === 'graphql') {
    // the changed and removed types of the record API, grouped by the record object they belong to (the longest object name that prefixes them)
    const names = [...new Set([...recordObjects(from).keys(), ...recordObjects(to).keys()])].sort((p, q) => q.length - p.length);
    const owner = (n) => names.find((x) => n.startsWith(x)) ?? '(not an object)';
    const byObject = {};
    for (const [n, d] of Object.entries(typesChanged)) {
      const o = (byObject[owner(n)] ??= { changedTypes: 0, fieldsAdded: new Set(), fieldsRemoved: new Set(), enumValuesRemoved: new Set(), enumValuesAdded: new Set() });
      o.changedTypes += 1;
      for (const k of [...(d.fieldsAdded ?? []), ...(d.inputFieldsAdded ?? [])]) o.fieldsAdded.add(k);
      for (const k of [...(d.fieldsRemoved ?? []), ...(d.inputFieldsRemoved ?? [])]) o.fieldsRemoved.add(k);
      for (const k of d.enumValuesRemoved ?? []) o.enumValuesRemoved.add(k);
      for (const k of d.enumValuesAdded ?? []) o.enumValuesAdded.add(k);
    }
    out.changedByObject = Object.fromEntries(Object.entries(byObject).map(([k, o]) => [k, { changedTypes: o.changedTypes, fieldsAdded: [...o.fieldsAdded], fieldsRemoved: [...o.fieldsRemoved], enumValuesRemoved: [...o.enumValuesRemoved], enumValuesAdded: [...o.enumValuesAdded] }]));
    out.typesRemovedByObject = Object.fromEntries([...new Set(td.removed.map(owner))].map((k) => [k, td.removed.filter((n) => owner(n) === k).length]));
    const f = compareFamilies(from, to);
    out.families = { objects: f.objects, perKind: f.perKind };
  }
  return out;
};

const report = { from: FROM, to: TO, endpoints: {} };
const mark = (o) => o;
for (const endpoint of ['graphql', 'metadata']) report.endpoints[endpoint] = mark(diffEndpoint(endpoint));

// ---- print ----------------------------------------------------------------------------------------------------------------------------
const say = (s = '') => console.log(s);
const short = (a, n = 12) => (a.length <= n ? a.join(', ') : `${a.slice(0, n).join(', ')}, ... (+${a.length - n})`);
for (const [endpoint, e] of Object.entries(report.endpoints)) {
  say(`## ${endpoint}: types ${e.types.before} -> ${e.types.after} (added ${e.typeDiff.added.length}, removed ${e.typeDiff.removed.length}, changed ${Object.keys(e.typeDiff.changed).length})`);
  for (const which of ROOTS) {
    const r = e.roots[which];
    if (!r.before && !r.after) continue;
    say(`- ${which}: ${r.before} -> ${r.after} root fields; added ${r.added.length}, removed ${r.removed.length}, changed ${Object.keys(r.changed).length}`);
    if (DETAIL) {
      if (r.added.length) say(`    added: ${r.added.join(', ')}`);
      if (r.removed.length) say(`    removed: ${r.removed.join(', ')}`);
      for (const [k, d] of Object.entries(r.changed)) say(`    changed ${k}: ${JSON.stringify(d)}`);
    }
  }
  say(`- types reached by the added or changed root fields: ${e.reached.byChangedOrAddedRootFields} (added ${e.reached.ofWhichAddedTypes}, changed ${e.reached.ofWhichChangedTypes}); changed types no changed root reaches: ${e.reached.changedTypesNotReached.length}`);
  say(`- directives: added ${short(e.directives.added) || 'none'}, removed ${short(e.directives.removed) || 'none'}`);
  if (DETAIL) {
    say(`  types added: ${short(e.typeDiff.added, 400)}`);
    say(`  types removed: ${short(e.typeDiff.removed, 400)}`);
    for (const [k, d] of Object.entries(e.typeDiff.changed)) say(`  type changed ${k}: ${JSON.stringify(d)}`);
  }
  if (e.families) {
    const o = e.families.objects;
    say(`- record objects (a Query field returning XConnection with a filter): ${o.before} -> ${o.after}; in both ${o.both}; added ${short(o.added) || 'none'}; removed ${short(o.removed) || 'none'}`);
    for (const [object, o2] of Object.entries(e.changedByObject)) say(`  - changed ${object}: ${o2.changedTypes} types; fields added [${o2.fieldsAdded.join(', ')}], removed [${o2.fieldsRemoved.join(', ')}]${o2.enumValuesRemoved.length ? `, enum values removed [${o2.enumValuesRemoved.join(', ')}]` : ''}${o2.enumValuesAdded.length ? `, enum values added [${o2.enumValuesAdded.join(', ')}]` : ''}`);
    say(`  - removed types by object: ${JSON.stringify(e.typesRemovedByObject)}`);
    for (const [kind, rows] of Object.entries(e.families.perKind)) {
      for (const row of rows) {
        if (row.same && row.after === '(absent)') continue; // a root kind that no object has
        say(`  - ${kind}: ${row.objects} objects, ${row.same ? `unchanged${row.objects <= 6 ? ` (${row.examples.join(', ')}; ${row.after})` : ''}` : 'CHANGED'}${row.same ? '' : `\n      before ${row.before}\n      after  ${row.after}`}${row.same ? '' : `\n      objects: ${(row.all ?? row.examples).join(', ')}${row.all ? '' : ', ...'}`}`);
      }
    }
  }
  say();
}
if (OPS || ROOT_NAMES) {
  const seen = new Map();
  for (const name of ROOT_NAMES.split(',').filter(Boolean)) seen.set('/metadata (root) ' + name, '{ ' + name + ' }');
  if (OPS) for (const f of fs.readdirSync(path.resolve(OPS)).filter((x) => x.endsWith('.jsonl')).sort()) {
    for (const line of fs.readFileSync(path.join(path.resolve(OPS), f), 'utf8').split(String.fromCharCode(10)).filter(Boolean)) {
      const op = operationOf(JSON.parse(line));
      if (op.document != null && !seen.has(op.key)) seen.set(op.key, op.document);
    }
  }
  report.operations = [];
  for (const [key, document] of seen) {
    const endpoint = key.startsWith('/metadata') ? 'metadata' : 'graphql';
    const e = report.endpoints[endpoint];
    const row = { operation: key, roots: [] };
    for (const field of rootFields(document)) {
      let found = null;
      for (const which of ROOTS) { const t = rootOf(e._to, which); const ref = t?.fields.find((x) => x.name === field); if (ref) found = { which, ref }; }
      if (!found) { row.roots.push({ field, status: 'not a root field of the schema' }); continue; }
      const reached = reachFrom(e._to, [found.ref]);
      const rootDiff = e.roots[found.which];
      row.roots.push({ field, status: field in rootDiff.changed ? 'root changed' : 'root unchanged', reachesChangedTypes: Object.keys(e.typeDiff.changed).filter((n) => reached.has(n)), reachesAddedTypes: e.typeDiff.added.filter((n) => reached.has(n)) });
    }
    report.operations.push(row);
  }
  say('## operations of the corpus against the diff');
  for (const row of report.operations) {
    const record = row.operation.startsWith('/graphql'); // a record root reaches most of the schema through its relations: only the count
    const parts = row.roots.map((r) => `${r.field} (${r.status}${r.reachesChangedTypes?.length ? (record ? `; changed types reached through relations: ${r.reachesChangedTypes.length}` : `; changed types reached: ${short(r.reachesChangedTypes, 8)}`) : ''}${r.reachesAddedTypes?.length ? `; added types reached: ${short(r.reachesAddedTypes, 4)}` : ''})`);
    if (DETAIL || row.roots.some((r) => r.status !== 'root unchanged' || r.reachesChangedTypes?.length || r.reachesAddedTypes?.length)) say(`- ${row.operation}: ${parts.join('; ')}`);
  }
  say(`(${report.operations.length} operations; the ones whose roots and reached types are unchanged are listed with --detail)`);
}
if (JSON_OUT) { fs.writeFileSync(path.resolve(JSON_OUT), JSON.stringify(report, null, 1)); say(`wrote ${path.resolve(JSON_OUT)}`); }
