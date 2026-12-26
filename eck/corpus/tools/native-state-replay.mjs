#!/usr/bin/env node
// WP-062 acceptance 3: replays the `/metadata` state reads of the corpus against the reference (A, with the API key,
// queries only) and against the gateway (B, `ECK_CRM_NATIVE_STATE=on`), and prints, per operation: requests, equal,
// refused (eck_unsupported, with the reason), forwarded, different - and, with --startup, which operations of the
// 24-request start-up sequence of a session are answered natively.
//
//   node eck/corpus/tools/native-state-replay.mjs --key-file <file> [--gateway 127.0.0.1:3450] [--reference 127.0.0.1:3411]
//        [--per-minute 30] [--report <file.json>] [--startup] [--time] [--max-diffs 10]
//
// - The state reads are the operations of document 10 (`non-record-inventory.json`) that are queries whose every root field
//   `compat/workspace-state.json` serves. Mutations are never sent: not to A, and not to B (a mutation would be forwarded).
// - B is asked first. A request B refuses by name is counted and not sent to A; one B answers natively is sent to A and the two
//   answers are compared as text (key order included); one B forwarded is counted (it went to the reference, without a credential).
// - The key is read inside this program and sent only in an Authorization header; it is never printed or written.
// - THE SET-COMPARED PATHS (WP-064 stage 2b-4, the supervisor's decision after 2b-3b): when an answer is not equal as text, ONLY these lists are
//   compared as sets of rows by id (each row still as text, key order included; `view-writes-lib.mjs` `alignSets`): a view's children
//   (`viewFields`, `viewFilters`, `viewFilterGroups`, `viewSorts`, `viewGroups`, `viewFieldGroups`) and `FindMinimalMetadata.views`. Every
//   other list is compared in order. The lists compared as sets are counted in the output.
// - COMPARED BY DESIGN (WP-070 stage 3b item 4): `FindMinimalMetadata.collectionHashes`. On the reference it lists what its cache holds at that
//   moment (43, 35 and 20 names were seen), so no state of ours can reproduce it; only its shape is checked (a list of {collectionName, hash}
//   with non-empty strings), see `state-by-design.mjs`. Every other field of the answer is compared as text. Counted in the output.
// - A is paced at --per-minute (default 30, never more than 60; `--limit-raised`: up to 1500, for a clone whose own limit was raised).
// - --locales all|de-DE,fr-FR (WP-083): the same reads in each of these locales (`x-locale` on both sides), each distinct request once, with the
//   full selection of every served root that needs no argument besides (`contract/<release>/schema/full-selection`). One line per locale.
// - --time: ObjectMetadataItems and FindAllViews (FindManyViews from v2.74.0), 5 asks each, the median in ms of B (native) beside A.
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { ECK, sleep, CONTRACT_DIR, CORPUS_DIR, REFERENCE_URL, GATEWAY_URL } from './lib.mjs';
import { alignSets } from './view-writes-lib.mjs';
import { withCollectionHashesByDesign } from './state-by-design.mjs';
import { whyRefused } from './refusal.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const flag = (name) => args.includes(`--${name}`);
const keyFile = opt('key-file');
if (!keyFile) { console.error('usage: native-state-replay.mjs --key-file <file> [--gateway host:port] ...'); process.exit(2); }
const key = fs.readFileSync(keyFile, 'utf8').trim();
// WP-065b: with native identity on, the gateway (B) knows only credentials of its own: `--b-key-file` is a key issued by
// `eck-crm key issue`, sent to B as its Bearer. Without it B is asked with no credential, as before.
const bKey = opt('b-key-file') ? fs.readFileSync(opt('b-key-file'), 'utf8').trim() : '';
const [gwHost, gwPort] = opt('gateway', '127.0.0.1:3450').split(':');
const [refHost, refPort] = opt('reference', new URL(REFERENCE_URL).host).split(':');
const perMinute = Math.min(flag('limit-raised') ? 1500 : 60, Number(opt('per-minute', '30')));
const gap = Math.ceil(60000 / perMinute);
const maxDiffs = Number(opt('max-diffs', '10'));
const HOST = new URL(GATEWAY_URL).host; // the address the reference was told is its own (ECK_GATEWAY_URL)

let last = 0;
let locale = 'en';
const post = (host, port, body, { auth, paced } = {}) => new Promise(async (resolve, reject) => {
  if (paced) { const wait = last + gap - Date.now(); if (wait > 0) await sleep(wait); last = Date.now(); }
  const started = process.hrtime.bigint();
  const req = http.request({ host, port, path: '/metadata', method: 'POST', headers: { 'content-type': 'application/json', 'x-locale': locale, host: HOST, origin: `http://${HOST}`, ...(auth ? { authorization: `Bearer ${key}` } : (host === gwHost && port === gwPort && bKey ? { authorization: `Bearer ${bKey}` } : {})) } }, (res) => {
    const chunks = [];
    res.on('data', (c) => chunks.push(c));
    res.on('end', () => {
      const text = Buffer.concat(chunks).toString('utf8');
      let json; try { json = JSON.parse(text); } catch { json = { notJson: text.slice(0, 200) }; }
      resolve({ status: res.statusCode, native: res.headers['x-eck-served'] === 'native', json, text, ms: Number(process.hrtime.bigint() - started) / 1e6 });
    });
  });
  req.on('error', reject);
  req.end(JSON.stringify(body));
});

const inventory = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'non-record-inventory.json'), 'utf8'));
const config = JSON.parse(fs.readFileSync(path.join(ECK, 'compat/workspace-state.json'), 'utf8'));
const served = new Set(config.roots.filter((r) => r.serve).map((r) => r.field));
const opInfo = new Map(inventory.operations.filter((o) => o.endpoint === '/metadata').map((o) => [o.name, o]));
const isStateRead = (name) => { const o = opInfo.get(name); return o && o.kind === 'query' && o.root_fields.length > 0 && o.root_fields.every((f) => served.has(f)); };

const corpus = CORPUS_DIR;
const sessions = fs.readdirSync(corpus).filter((f) => f.endsWith('.jsonl')).sort();
const requests = [];
for (const file of sessions) {
  for (const line of fs.readFileSync(path.join(corpus, file), 'utf8').split('\n').filter(Boolean)) {
    const rec = JSON.parse(line);
    if (rec.request.path !== '/metadata' || !rec.request.body?.query) continue;
    requests.push({ session: file.replace('.jsonl', ''), seq: rec.seq, name: rec.request.body.operationName ?? '(anonymous)', body: rec.request.body });
  }
}
const reads = requests.filter((r) => isStateRead(r.name));

let stats = new Map();
const byDesign = new Map(); // name -> answers equal only once collectionHashes was compared by design
const setCompared = {}; // name -> { lists, rows }: the lists compared as sets (answers that were not equal as text)
const get = (name) => { if (!stats.has(name)) stats.set(name, { requests: 0, equal: 0, refused: new Map(), forwarded: 0, different: [], equalIgnoringOrder: 0 }); return stats.get(name); };
const diffPath = (a, b, p = '') => {
  if (JSON.stringify(a) === JSON.stringify(b)) return null;
  if (a && b && typeof a === 'object' && typeof b === 'object' && Array.isArray(a) === Array.isArray(b)) {
    const keys = new Set([...Object.keys(a), ...Object.keys(b)]);
    for (const k of keys) { const d = diffPath(a[k], b[k], `${p}/${k}`); if (d) return d; }
    return `${p}: key order`;
  }
  return `${p}: ${JSON.stringify(a)?.slice(0, 60)} against ${JSON.stringify(b)?.slice(0, 60)}`;
};
const sortedText = (v) => JSON.stringify(v, (k, x) => (x && typeof x === 'object' && !Array.isArray(x) ? Object.fromEntries(Object.keys(x).sort().map((y) => [y, x[y]])) : x));

const replay = async (asked) => { for (const r of asked) {
  const s = get(r.name);
  s.requests += 1;
  const b = await post(gwHost, gwPort, r.body);
  if (b.json?.errors?.[0]?.extensions?.code === 'eck_unsupported') {
    const why = whyRefused(b.json.errors[0].message).slice(0, 200);
    s.refused.set(why, (s.refused.get(why) ?? 0) + 1);
    continue;
  }
  if (!b.native) { s.forwarded += 1; continue; }
  const a = await post(refHost, refPort, r.body, { auth: true, paced: true });
  if (a.text === b.text) { s.equal += 1; s.equalIgnoringOrder += 1; continue; }
  // the lists whose order is not contract are compared as sets of rows by id (see the header): ours is put in the reference's order, then as text
  const bSet = a.json && b.json ? structuredClone(b.json) : b.json;
  if (a.json && bSet) alignSets(bSet, a.json, setCompared);
  if (JSON.stringify(a.json) === JSON.stringify(bSet)) { s.equal += 1; s.equalIgnoringOrder += 1; continue; }
  const aD = withCollectionHashesByDesign(a.json); const bD = withCollectionHashesByDesign(bSet);
  if (aD.problems.length || bD.problems.length) { s.different.push(`${r.session} #${r.seq}: ${[...aD.problems.map((p) => `reference ${p}`), ...bD.problems.map((p) => `ours ${p}`)].join('; ')}`); continue; }
  if (aD.replaced > 0 && JSON.stringify(aD.json) === JSON.stringify(bD.json)) { s.equal += 1; s.equalIgnoringOrder += 1; byDesign.set(r.name, (byDesign.get(r.name) ?? 0) + 1); continue; }
  if (sortedText(a.json) === sortedText(b.json)) { s.equalIgnoringOrder += 1; }
  s.different.push(`${r.session} #${r.seq}: ${diffPath(a.json, bSet)}`);
} };
const totalOf = () => { const t = { requests: 0, equal: 0, refused: 0, forwarded: 0, different: 0 }; for (const s of stats.values()) { t.requests += s.requests; t.equal += s.equal; t.refused += [...s.refused.values()].reduce((x, y) => x + y, 0); t.forwarded += s.forwarded; t.different += s.different.length; } return t; };

if (opt('locales')) {
  const once = [...new Map(reads.map((r) => [JSON.stringify(r.body), r])).values()];
  const dir = path.join(CONTRACT_DIR, 'schema/full-selection');
  for (const field of served) {
    const file = [field, ...fs.readdirSync(dir).filter((f) => f.startsWith(`${field}.part-`)).map((f) => f.slice(0, -8))].map((f) => path.join(dir, `${f}.graphql`)).filter((f) => fs.existsSync(f));
    for (const f of file) { const query = fs.readFileSync(f, 'utf8'); if (!query.includes('$')) once.push({ session: 'full', seq: 0, name: `full:${path.basename(f, '.graphql')}`, body: { query } }); }
  }
  const locales = opt('locales') === 'all' ? config.locales.known : opt('locales').split(',');
  const rows = {}; const refusals = new Map(); let different = 0;
  for (locale of locales) {
    stats = new Map();
    await replay(once);
    const t = totalOf(); rows[locale] = t; different += t.different;
    console.log(`${locale}\trequests ${t.requests}\tequal ${t.equal}\trefused ${t.refused}\tforwarded ${t.forwarded}\tdifferent ${t.different}`);
    for (const [name, s] of stats) {
      for (const why of s.refused.keys()) refusals.set(`${name}: ${why}`, [...(refusals.get(`${name}: ${why}`) ?? []), locale]);
      for (const d of s.different.slice(0, maxDiffs)) console.log(`    DIFFERENT ${name} ${d}`);
    }
  }
  for (const [why, where] of refusals) console.log(`refused in ${where.length} locales: ${why}`);
  if (opt('report')) fs.writeFileSync(opt('report'), `${JSON.stringify({ locales: rows, refused: Object.fromEntries([...refusals].map(([w, l]) => [w, l.length === locales.length ? 'every locale' : l])) }, null, 1)}\n`);
  console.log(`TOTAL ${locales.length} locales, different ${different}`);
  process.exit(different === 0 ? 0 : 1);
}
await replay(reads);

let total = { requests: 0, equal: 0, refused: 0, forwarded: 0, different: 0 };
console.log('operation\trequests\tequal\trefused\tforwarded\tdifferent');
for (const [name, s] of [...stats].sort(([x], [y]) => x.localeCompare(y))) {
  const refused = [...s.refused.values()].reduce((x, y) => x + y, 0);
  console.log(`${name}\t${s.requests}\t${s.equal}\t${refused}\t${s.forwarded}\t${s.different.length}`);
  for (const [why, n] of s.refused) console.log(`    refused x${n}: ${why}`);
  for (const d of s.different.slice(0, maxDiffs)) console.log(`    DIFFERENT ${d}`);
  total = { requests: total.requests + s.requests, equal: total.equal + s.equal, refused: total.refused + refused, forwarded: total.forwarded + s.forwarded, different: total.different + s.different.length };
}
console.log(`compared as sets of rows by id (answers equal as text need none): ${Object.entries(setCompared).map(([k, v]) => `${k} ${v.lists} lists / ${v.rows} rows`).join('; ') || 'none'}`);
console.log(`compared by design (collectionHashes: its shape, not its content): ${[...byDesign].map(([k, v]) => `${k} ${v}`).join('; ') || 'none'}`);
console.log(`TOTAL requests ${total.requests}, equal ${total.equal}, refused ${total.refused}, forwarded ${total.forwarded}, different ${total.different}`);

if (flag('startup')) {
  // the first 24 requests of session 02: which are state reads, and what the gateway did with each
  const first = [];
  for (const line of fs.readFileSync(path.join(corpus, '02-table-views.jsonl'), 'utf8').split('\n').filter(Boolean)) {
    const rec = JSON.parse(line);
    first.push({ name: rec.request.body?.operationName ?? `${rec.request.method} ${rec.request.path}`, path: rec.request.path, op: rec.request.path === '/metadata' ? opInfo.get(rec.request.body?.operationName ?? '(anonymous)') : null });
    if (first.length === 24) break;
  }
  console.log('\nthe 24-request start-up sequence (session 02):');
  first.forEach((f, i) => {
    const s = stats.get(f.name);
    let verdict;
    if (!f.op) verdict = 'not /metadata';
    else if (f.op.kind !== 'query') verdict = `${f.op.kind}: forwarded`;
    else if (!isStateRead(f.name)) verdict = `not workspace state (${f.op.root_fields.join(',')})`;
    else if (s && s.equal === s.requests) verdict = 'ANSWERED NATIVELY, equal';
    else if (s) verdict = `state read: ${s.equal} of ${s.requests} native and equal, ${[...s.refused.values()].reduce((x, y) => x + y, 0)} refused`;
    else verdict = 'state read';
    console.log(`${String(i + 1).padStart(2)} ${f.name}\t${verdict}`);
  });
}

if (flag('time')) {
  console.log('\ntimings (median of 5, ms):');
  for (const name of ['ObjectMetadataItems', 'FindAllViews', 'FindManyViews']) {
    const r = reads.find((x) => x.name === name);
    if (!r) continue;
    const gwTimes = [], refTimes = [];
    for (let i = 0; i < 5; i++) {
      gwTimes.push((await post(gwHost, gwPort, r.body)).ms);
      refTimes.push((await post(refHost, refPort, r.body, { auth: true, paced: true })).ms);
    }
    const med = (xs) => xs.sort((a, b) => a - b)[2].toFixed(1);
    console.log(`${name}: gateway ${med(gwTimes)} ms, reference ${med(refTimes)} ms`);
  }
}

if (opt('report')) fs.writeFileSync(opt('report'), JSON.stringify({ total, operations: Object.fromEntries([...stats].map(([n, s]) => [n, { requests: s.requests, equal: s.equal, refused: Object.fromEntries(s.refused), forwarded: s.forwarded, different: s.different }])) }, null, 1));
process.exit(total.different === 0 ? 0 : 1);
