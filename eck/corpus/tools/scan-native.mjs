// Every record of every imported object, read from the reference (A) and from the gateway's native serving (B), compared
// (WP-051). The corpus covers what the frontend asked; the probe covers crafted questions; this covers the data: each
// object is read whole - every stored field, every part of every composite, relation ids, soft-deleted records too -
// 200 records a page, ordered by id, and the answers are compared page by page.
//
//   node eck/corpus/tools/scan-native.mjs --key-file <api key file> --store <store dir> [--definitions <file>]
//        [--objects person,company] [--page 200] [--port 3410]
//
// The API key is for the reference only (at most one request a second). The gateway is started here, native serving on
// (every object in the import mark), `ECK_CRM_UNSERVED=refuse`. When the gateway refuses an object for a field it names
// (a files field that holds a value, a field the importing key was not allowed to see), that field is left out of the
// selection and the object is read again, and the left-out fields are reported; any other refusal is reported as it is.
// Cursors are left out of the comparison.
import fs from 'node:fs';
import path from 'node:path';
import { startGateway, sleep } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const keyFile = opt('key-file', '');
const store = opt('store', '');
if (!keyFile || !store) throw new Error('usage: scan-native.mjs --key-file <file> --store <dir> [--definitions <file>] [--objects a,b] [--page 200] [--port 3410]');
const KEY = fs.readFileSync(keyFile, 'utf8').trim();
const PAGE = Number(opt('page', '200'));
const PORT = opt('port', '3410');
const only = opt('objects', '').split(',').map((x) => x.trim()).filter(Boolean);
const REF = 'http://127.0.0.1:3411';
const GW = `http://127.0.0.1:${PORT}`;
const definitionsFile = path.resolve(opt('definitions', path.join(path.dirname(path.resolve(store)), 'definitions.json')));
const defs = JSON.parse(fs.readFileSync(definitionsFile, 'utf8'));

let lastRef = 0;
const ask = async (base, query, variables) => {
  if (base === REF) { const wait = lastRef + 1100 - Date.now(); if (wait > 0) await sleep(wait); lastRef = Date.now(); }
  const res = await fetch(`${base}/graphql`, {
    method: 'POST',
    headers: { 'content-type': 'application/json', ...(base === REF ? { authorization: `Bearer ${KEY}` } : {}) },
    body: JSON.stringify({ query, variables }),
  });
  return { status: res.status, served: res.headers.get('x-eck-served'), body: await res.json() };
};
const dropCursors = (v) => {
  if (Array.isArray(v)) return v.map(dropCursors);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).filter(([k]) => !['cursor', 'startCursor', 'endCursor'].includes(k)).map(([k, x]) => [k, dropCursors(x)]));
  return v;
};
const firstDiff = (a, b, p = '') => {
  if (JSON.stringify(a) === JSON.stringify(b)) return null;
  if (a && b && typeof a === 'object' && typeof b === 'object' && Array.isArray(a) === Array.isArray(b)) {
    const keys = Array.isArray(a) ? [...Array(Math.max(a.length, b.length)).keys()] : [...new Set([...Object.keys(a), ...Object.keys(b)])];
    for (const k of keys) { const d = firstDiff(a[k], b[k], `${p}/${k}`); if (d) return d; }
  }
  return { path: p || '/', a: JSON.stringify(a)?.slice(0, 200), b: JSON.stringify(b)?.slice(0, 200) };
};

// ---- the selection of one object: every stored key, as the importer asks for it ---------------------------------------------
const COMPOSITES = {
  FULL_NAME: 'firstName lastName',
  EMAILS: 'primaryEmail additionalEmails',
  PHONES: 'primaryPhoneNumber primaryPhoneCountryCode primaryPhoneCallingCode additionalPhones { number callingCode countryCode }',
  LINKS: 'primaryLinkLabel primaryLinkUrl secondaryLinks { label url }',
  ADDRESS: 'addressStreet1 addressStreet2 addressCity addressState addressCountry addressPostcode addressLat addressLng',
  CURRENCY: 'amountMicros currencyCode',
  ACTOR: 'source workspaceMemberId name context { provider applicationId workflowId }',
  RICH_TEXT: 'markdown tiptap',
};
const fieldsOf = (object) => defs.fields.filter((f) => f.objectMetadataId === object.id && f.isActive);
/** [{ name, text }] - the selectable stored keys of an object. */
const keysOf = (object) => {
  const out = [];
  for (const f of fieldsOf(object)) {
    if (f.type === 'RELATION' || f.type === 'MORPH_RELATION') {
      const manyToOne = (f.settings?.relationType ?? f.relation?.type) === 'MANY_TO_ONE';
      const morphHead = f.morphId && f.morphId === f.universalIdentifier;
      if (!manyToOne || morphHead) continue;
      out.push({ name: `${f.name}Id`, text: `${f.name}Id` });
    } else if (COMPOSITES[f.type]) out.push({ name: f.name, text: `${f.name} { ${COMPOSITES[f.type]} }` });
    else if (f.type === 'TS_VECTOR') continue;
    else if (f.type === 'FILES') out.push({ name: f.name, text: `${f.name} { fileId label extension }` });
    else out.push({ name: f.name, text: f.name });
  }
  return out;
};

const nativeEnv = { ECK_CRM_NATIVE_STORE: path.resolve(store), ECK_CRM_NATIVE_DEFINITIONS: definitionsFile, ECK_CRM_UNSERVED: 'refuse' };
const logFile = path.resolve(opt('log', path.join(path.dirname(path.resolve(store)), 'scan-gateway.log')));
const gateway = await startGateway({ recordDir: '', listen: `127.0.0.1:${PORT}`, logFile, noRecord: true, env: nativeEnv });
const rows = [];
let different = 0;
try {
  const objects = defs.objects.filter((o) => o.isActive && (only.length === 0 || only.includes(o.nameSingular) || only.includes(o.namePlural)));
  for (const object of objects) {
    const dropped = [];
    let keys = keysOf(object);
    const hasDeletedAt = fieldsOf(object).some((f) => f.name === 'deletedAt');
    const filter = hasDeletedAt ? ', filter: {or: [{deletedAt: {is: NULL}}, {deletedAt: {is: NOT_NULL}}]}' : '';
    const query = () => `query($o: Int) { ${object.namePlural}(first: ${PAGE}, offset: $o, orderBy: [{id: AscNullsFirst}]${filter}) { totalCount pageInfo { hasNextPage } edges { node { ${keys.map((k) => k.text).join(' ')} } } } }`;
    const row = { object: object.nameSingular, records: 0, pages: 0, outcome: 'equal', dropped, detail: '' };
    rows.push(row);
    for (let offset = 0; ; offset += PAGE) {
      let a; let b;
      for (let attempt = 0; attempt < 8; attempt++) {
        b = await ask(GW, query(), { o: offset });
        const message = b.body?.errors?.[0]?.extensions?.code === 'eck_unsupported' ? b.body.errors[0].message : null;
        if (!message) break;
        const named = /the files field `(\w+)`/.exec(message)?.[1] ?? /^not served natively: `(\w+)` of `\w+`: the key that imported it/.exec(message)?.[1];
        const key = named && keys.find((k) => k.name === named);
        if (!key) { row.outcome = 'refused'; row.detail = message.replace(/^not served natively: /, ''); break; }
        dropped.push(named);
        keys = keys.filter((k) => k !== key);
        offset = 0; row.pages = 0; row.records = 0; // read the object again from its start
      }
      if (row.outcome === 'refused') break;
      a = await ask(REF, query(), { o: offset });
      row.pages++;
      const d = firstDiff(dropCursors(a.body), dropCursors(b.body));
      if (d || b.served !== 'native') {
        row.outcome = 'DIFFERENT';
        row.detail = d ? `page at offset ${offset}: ${d.path}: reference ${d.a}; native ${d.b}` : `not served natively (status ${b.status})`;
        different++;
        break;
      }
      const connection = b.body.data[object.namePlural];
      row.records += connection.edges.length;
      if (!connection.pageInfo.hasNextPage || connection.edges.length === 0) break;
    }
    console.log(`${row.outcome.padEnd(9)} ${object.nameSingular.padEnd(34)} ${String(row.records).padStart(6)} records in ${row.pages} pages${dropped.length ? `; left out: ${[...new Set(dropped)].join(', ')}` : ''}${row.detail ? `\n    ${row.detail}` : ''}`);
  }
} finally {
  await gateway.stop();
}
const sum = (f) => rows.filter(f).reduce((n, r) => n + r.records, 0);
console.log(`\nscan: ${rows.length} objects; equal ${rows.filter((r) => r.outcome === 'equal').length} (${sum((r) => r.outcome === 'equal')} records), refused ${rows.filter((r) => r.outcome === 'refused').length}, different ${different}`);
process.exit(different ? 1 : 0);
