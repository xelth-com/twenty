// WP-053: whole orders compared, read-only. For each object, every text field and text part, under each of the four null
// placements: the COMPLETE sequence of ids, page after page (200 a page, `offset`), from the reference and from the gateway's
// native serving - equal, refused by name, or DIFFERENT. Then, per object: text terms through the object's to-one relations, a
// filtered subset, two-term orderings (two text terms; a text term then a date) and the shape that is refused (a text term
// after a non-text one).
//
//   node eck/corpus/tools/order-probe.mjs --key-file <api key file> --store <store dir> [--definitions <file>]
//        [--objects person,company,opportunity,note,task,timelineActivity] [--cache <dir>] [--port 3420]
//        [--report <file.json>] [--per-minute 50] [--only <substring of a case name>] [--leaves <substring>] [--no-relations <objects>] [--show-equal]
//
// Reads only. The reference's answers are kept in --cache (one file per question), so a second run, after a change to the
// gateway, asks the reference nothing it was asked before; delete the cache to ask again (a store that drifted from the
// reference, e.g. the timeline, needs a fresh cache too). At most --per-minute requests a minute reach the reference, counted
// over every process of this machine that uses the same hit file (twin-lib.mjs). The gateway is started here (`ECK_CRM_BIN`
// names its binary), native serving on, `ECK_CRM_UNSERVED=refuse`, the default text order.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { startGateway, REFERENCE_URL } from './lib.mjs';
import { makeServer } from './twin-lib.mjs';
import { whyRefused } from './refusal.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const flag = (name) => args.includes(`--${name}`);
const keyFile = opt('key-file', '');
const store = opt('store', '');
if (!keyFile || !store) throw new Error('usage: order-probe.mjs --key-file <file> --store <dir> [--definitions <file>] [--objects a,b] [--cache <dir>]');
const KEY = fs.readFileSync(keyFile, 'utf8').trim();
const STORE = path.resolve(store);
const DEFS = path.resolve(opt('definitions', path.join(path.dirname(STORE), 'definitions.json')));
const OBJECTS = opt('objects', 'person,company,opportunity,note,task').split(',').map((s) => s.trim()).filter(Boolean);
const CACHE = path.resolve(opt('cache', path.join(path.dirname(STORE), 'order-probe-cache')));
const PORT = opt('port', '3420');
const ONLY = opt('only', '');
const LEAVES = opt('leaves', '');
const NO_RELATIONS = opt('no-relations', '').split(',').filter(Boolean); // objects whose through-relation cases are left out (the largest table: they only repeat 106 pages each)
const PAGE = 200;
const REF = makeServer({ name: 'reference', base: opt('reference', REFERENCE_URL), host: 'localhost:3410', limited: true, perMinute: Number(opt('per-minute', '50')) });
fs.mkdirSync(CACHE, { recursive: true });

const defs = JSON.parse(fs.readFileSync(DEFS, 'utf8'));
const activeObjects = defs.objects.filter((o) => o.isActive);
const objectNamed = (n) => activeObjects.find((o) => o.nameSingular === n || o.namePlural === n);
const fieldsOf = (o) => defs.fields.filter((f) => f.objectMetadataId === o.id && f.isActive);

// the text parts of the composites (the same list the twin-write oracle reads back with)
const TEXT_PARTS = {
  FULL_NAME: ['firstName', 'lastName'],
  EMAILS: ['primaryEmail'],
  PHONES: ['primaryPhoneNumber', 'primaryPhoneCountryCode', 'primaryPhoneCallingCode'],
  LINKS: ['primaryLinkLabel', 'primaryLinkUrl'],
  ADDRESS: ['addressStreet1', 'addressStreet2', 'addressCity', 'addressState', 'addressCountry', 'addressPostcode'],
  CURRENCY: ['currencyCode'],
  ACTOR: ['name'],
  RICH_TEXT: ['markdown'],
};
/** The text leaves of an object: { display, order(dir) -> the orderBy entry, select -> the field selection }. */
const textLeaves = (o) => {
  const out = [];
  for (const f of fieldsOf(o)) {
    if (f.type === 'TEXT') out.push({ display: f.name, order: (d) => ({ [f.name]: d }), select: f.name });
    for (const part of TEXT_PARTS[f.type] ?? []) out.push({ display: `${f.name}.${part}`, order: (d) => ({ [f.name]: { [part]: d } }), select: `${f.name} { ${part} }` });
  }
  return out;
};
const PLACEMENTS = ['AscNullsFirst', 'AscNullsLast', 'DescNullsFirst', 'DescNullsLast'];
const hasField = (o, name, type) => fieldsOf(o).some((f) => f.name === name && (!type || f.type === type));

// ---- asking -----------------------------------------------------------------------------------------------------------------
const cacheFile = (query, variables) => path.join(CACHE, `${crypto.createHash('sha256').update(JSON.stringify([query, variables])).digest('hex').slice(0, 40)}.json`);
let refRequests = 0;
let cacheHits = 0;
const askReference = async (query, variables) => {
  const file = cacheFile(query, variables);
  if (fs.existsSync(file)) { cacheHits++; return JSON.parse(fs.readFileSync(file, 'utf8')); }
  refRequests++;
  const res = await REF.gql(query, variables, KEY);
  if (res.status !== 200 || res.json?.errors) throw new Error(`the reference answered ${res.status} ${JSON.stringify(res.json?.errors ?? res.json).slice(0, 300)} to ${query.slice(0, 120)} ${JSON.stringify(variables).slice(0, 200)}`);
  fs.writeFileSync(file, JSON.stringify(res.json));
  return res.json;
};
const askGateway = async (query, variables) => {
  for (let attempt = 0; ; attempt++) {
    try {
      const res = await fetch(`http://127.0.0.1:${PORT}/graphql`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ query, variables }) });
      return { status: res.status, served: res.headers.get('x-eck-served'), json: await res.json() };
    } catch (e) {
      if (attempt >= 3) throw e;
      await new Promise((r) => setTimeout(r, 1000));
    }
  }
};
const queryOf = (o, select) => `query Q($orderBy: [${upper(o.nameSingular)}OrderByInput], $filter: ${upper(o.nameSingular)}FilterInput, $first: Int, $offset: Int) { ${o.namePlural}(orderBy: $orderBy, filter: $filter, first: $first, offset: $offset) { totalCount edges { node { id ${select} } } pageInfo { hasNextPage } } }`;
const upper = (s) => s[0].toUpperCase() + s.slice(1);

/** The whole sequence of one ordering from both sides: { outcome: equal | refused | different, ... }. */
const compareWhole = async (o, orderBy, filter, select) => {
  const query = queryOf(o, select);
  const mine = [];
  const theirs = [];
  let total = null;
  for (let offset = 0; ; offset += PAGE) {
    const variables = { orderBy, ...(filter ? { filter } : {}), first: PAGE, offset };
    const b = await askGateway(query, variables);
    const code = b.json?.errors?.[0]?.extensions?.code;
    if (code === 'eck_unsupported') return { outcome: 'refused', reason: whyRefused(b.json.errors[0].message) };
    if (b.json?.errors || b.served !== 'native') return { outcome: 'different', detail: `the gateway answered ${b.status} served=${b.served} ${JSON.stringify(b.json?.errors ?? b.json).slice(0, 300)}` };
    const a = await askReference(query, variables);
    const ea = a.data[o.namePlural];
    const eb = b.json.data[o.namePlural];
    if (ea.totalCount !== eb.totalCount) return { outcome: 'different', detail: `totalCount ${ea.totalCount} on the reference, ${eb.totalCount} here (offset ${offset})`, drift: true };
    if (ea.pageInfo.hasNextPage !== eb.pageInfo.hasNextPage) return { outcome: 'different', detail: `hasNextPage differs at offset ${offset}` };
    total = ea.totalCount;
    for (const e of ea.edges) theirs.push(e.node);
    for (const e of eb.edges) mine.push(e.node);
    if (!ea.pageInfo.hasNextPage || ea.edges.length === 0) break;
  }
  if (theirs.length !== mine.length) return { outcome: 'different', detail: `${theirs.length} ids on the reference, ${mine.length} here` };
  for (let i = 0; i < theirs.length; i++) {
    if (theirs[i].id !== mine[i].id) {
      return { outcome: 'different', detail: `first difference at position ${i} of ${total}: the reference has ${JSON.stringify(theirs.slice(Math.max(0, i - 1), i + 2))}, here ${JSON.stringify(mine.slice(Math.max(0, i - 1), i + 2))}` };
    }
  }
  return { outcome: 'equal', records: total };
};

// ---- the cases --------------------------------------------------------------------------------------------------------------
const tally = new Map(); // object -> group -> { equal, refused, different, records }
const refusals = new Map(); // reason -> count
const failures = [];
const record = (objectName, group, name, result) => {
  const g = tally.get(objectName) ?? new Map();
  const t = g.get(group) ?? { cases: 0, equal: 0, refused: 0, different: 0, records: 0 };
  t.cases++; t[result.outcome]++; t.records += result.records ?? 0;
  g.set(group, t); tally.set(objectName, g);
  if (result.outcome === 'refused') {
    const key = `${objectName}.${group}: ${result.reason}`;
    refusals.set(key, (refusals.get(key) ?? 0) + 1);
    console.log(`refused    ${objectName}  ${name}: ${result.reason}`);
  } else if (result.outcome === 'different') {
    failures.push({ object: objectName, group, name, ...result });
    console.log(`DIFFERENT  ${objectName}  ${name}: ${result.detail}`);
  } else if (flag('show-equal')) console.log(`equal      ${objectName}  ${name} (${result.records} records)`);
};
const wanted = (name) => !ONLY || name.includes(ONLY);

const gateway = await startGateway({
  recordDir: '', listen: `127.0.0.1:${PORT}`, logFile: path.join(path.dirname(STORE), 'order-probe-gateway.log'), noRecord: true,
  env: { ECK_CRM_NATIVE_STORE: STORE, ECK_CRM_NATIVE_DEFINITIONS: DEFS, ECK_CRM_UNSERVED: 'refuse' },
});
const started = Date.now();
try {
  for (const name of OBJECTS) {
    const o = objectNamed(name);
    if (!o) { console.log(`(no object ${name})`); continue; }
    const leaves = textLeaves(o).filter((l) => !LEAVES || l.display.includes(LEAVES));
    console.log(`\n== ${o.nameSingular}: ${leaves.length} text leaves: ${leaves.map((l) => l.display).join(', ')}`);
    // A. every text leaf under every placement, the whole sequence
    for (const leaf of leaves) {
      for (const dir of PLACEMENTS) {
        const label = `${leaf.display} ${dir}`;
        if (!wanted(label)) continue;
        record(o.nameSingular, 'single', label, await compareWhole(o, [leaf.order(dir)], null, leaf.select));
      }
    }
    // B. a text term through each to-one relation: the target's `name`
    for (const f of fieldsOf(o).filter((x) => !NO_RELATIONS.includes(o.nameSingular) && x.type === 'RELATION' && (x.settings?.relationType ?? x.relation?.type) === 'MANY_TO_ONE')) {
      const target = defs.objects.find((x) => x.id === f.relation?.targetObjectMetadata?.id && x.isActive);
      if (!target) continue;
      const nameField = fieldsOf(target).find((x) => x.name === 'name' && (x.type === 'TEXT' || x.type === 'FULL_NAME'));
      if (!nameField) continue;
      const part = nameField.type === 'FULL_NAME' ? 'lastName' : null;
      for (const dir of ['AscNullsLast', 'DescNullsFirst']) {
        const label = `${f.name}.${nameField.name}${part ? `.${part}` : ''} ${dir}`;
        if (!wanted(label)) continue;
        const entry = { [f.name]: part ? { name: { [part]: dir } } : { name: dir } };
        record(o.nameSingular, 'through-relation', label, await compareWhole(o, [entry], null, ''));
      }
    }
    // the combined cases use leaves the gateway can serve (rich text is refused, and counted by the single cases above)
    const plain = leaves.filter((l) => !l.display.endsWith('.markdown'));
    if (plain.length === 0) continue;
    const [one, two] = [plain[0], plain[1] ?? plain[0]];
    const sel = [one.select, two.select].join(' ');
    // C. two text terms, mixed directions
    for (const [d1, d2] of [['AscNullsLast', 'DescNullsFirst'], ['DescNullsLast', 'AscNullsFirst']]) {
      const label = `${one.display} ${d1}, ${two.display} ${d2}`;
      if (wanted(label)) record(o.nameSingular, 'two-text', label, await compareWhole(o, [one.order(d1), two.order(d2)], null, sel));
    }
    // D. a text term then a date
    if (hasField(o, 'createdAt')) {
      for (const [d1, d2] of [['AscNullsFirst', 'DescNullsLast'], ['DescNullsLast', 'AscNullsFirst']]) {
        const label = `${one.display} ${d1}, createdAt ${d2}`;
        if (wanted(label)) record(o.nameSingular, 'text-then-date', label, await compareWhole(o, [one.order(d1), { createdAt: d2 }], null, one.select));
      }
      // E. the shape that is refused: a text term after a date
      const label = `createdAt AscNullsFirst, ${one.display} AscNullsLast`;
      if (wanted(label)) record(o.nameSingular, 'text-after-date', label, await compareWhole(o, [{ createdAt: 'AscNullsFirst' }, one.order('AscNullsLast')], null, one.select));
    }
    // F. a filtered subset: a text leaf and a needle that select some of the records but not all (found by asking the gateway's own
    // counts, which cost the reference nothing), ordered by the first leaf; a case that selects no record says so (`records 0`)
    const total = (await askGateway(`{ ${o.namePlural} { totalCount } }`, {})).json?.data?.[o.namePlural]?.totalCount ?? 0;
    let chosen = null;
    for (const leaf of plain) {
      for (const needle of ['%a%', '%e%', '%o%', '%n%', '%1%', '%t%', '%s%']) {
        const path = leaf.display.split('.');
        const f = path.length === 1 ? { [path[0]]: { ilike: needle } } : { [path[0]]: { [path[1]]: { ilike: needle } } };
        const n = (await askGateway(`query($f: ${upper(o.nameSingular)}FilterInput) { ${o.namePlural}(filter: $f) { totalCount } }`, { f })).json?.data?.[o.namePlural]?.totalCount ?? 0;
        if (n > total * 0.1 && n < total * 0.9) { chosen = { leaf, needle, f, n }; break; }
      }
      if (chosen) break;
    }
    if (!chosen) { console.log(`(no text leaf of ${o.nameSingular} selects between 10% and 90% of its ${total} records: no filtered case)`); continue; }
    for (const dir of ['AscNullsLast', 'DescNullsFirst']) {
      const label = `filter ${chosen.leaf.display} ilike ${chosen.needle} (${chosen.n} of ${total}), ${one.display} ${dir}`;
      if (wanted(label)) record(o.nameSingular, 'filtered', label, await compareWhole(o, [one.order(dir)], chosen.f, one.select));
    }
  }
} finally {
  await gateway.stop();
}

// ---- the table --------------------------------------------------------------------------------------------------------------
console.log('\nobject / group: cases, equal, refused, different (records compared in the equal ones)');
let all = { cases: 0, equal: 0, refused: 0, different: 0, records: 0 };
for (const [objectName, groups] of tally) {
  for (const [group, t] of groups) {
    console.log(`${objectName.padEnd(18)} ${group.padEnd(17)} ${String(t.cases).padStart(4)} ${String(t.equal).padStart(4)} ${String(t.refused).padStart(4)} ${String(t.different).padStart(4)}   ${t.records}`);
    for (const k of Object.keys(all)) all[k] += t[k];
  }
}
console.log(`\nrefusals by reason:`);
for (const [reason, n] of [...refusals].sort((a, b) => b[1] - a[1])) console.log(`  ${n}\t${reason}`);
console.log(`\nprobe: cases ${all.cases}, equal ${all.equal}, refused ${all.refused}, different ${all.different}; ${all.records} records in the equal sequences; reference requests ${refRequests}, from the cache ${cacheHits}; ${((Date.now() - started) / 60000).toFixed(1)} min`);
const reportFile = opt('report', '');
if (reportFile) fs.writeFileSync(path.resolve(reportFile), JSON.stringify({ all, tally: [...tally].map(([o, g]) => [o, [...g]]), refusals: [...refusals], failures }, null, 2));
process.exit(all.different ? 1 : 0);
