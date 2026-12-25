#!/usr/bin/env node
// The surface map (WP-085): every operation of the released frontend (frontend-operations.mjs) with what the gateway answers for its
// root fields and what is decided about the rest (`eck-crm surface`, which embeds compat/surface-decisions.toml).
//
//   node eck/corpus/tools/surface-map.mjs --surface <the JSON eck-crm surface printed> [--write | --check] [--report <file>]
//
// --write puts the tables between the markers of docs/notes/surface.md, --check compares them. Exits 1 when an operation has a root
// field the gateway does not list, or --check differs.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { AREA_NAMES } from './frontend-areas.mjs';

const eck = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const opt = (name) => { const i = process.argv.indexOf(`--${name}`); return i < 0 ? undefined : process.argv[i + 1]; };
const surface = JSON.parse(fs.readFileSync(opt('surface') ?? '/dev/stdin', 'utf8'));
const frontend = JSON.parse(fs.readFileSync(path.join(eck, 'contract', surface.release, 'frontend/operations.json'), 'utf8'));
if (frontend.release !== surface.release) throw new Error(`the operations are of ${frontend.release}, the gateway of ${surface.release}`);

const fields = new Map();
for (const [endpoint, lines] of Object.entries(surface.endpoints)) for (const l of lines) fields.set(`${endpoint} ${l.kind} ${l.field}`, l);
if (!fields.size) throw new Error('the surface lists nothing');

const CLASSES = ['enterprise', 'billing', 'cloud', 'outside-service', 'node-admin', 'not-sent'];
const COLUMNS = ['native', 'partial', ...CLASSES, 'planned', 'undecided', 'unknown'];
// an operation is answered as far as its least served root field is
const RANK = ['unknown', 'undecided', ...CLASSES, 'planned', 'partial', 'native'];
const bucketOf = (l) => (!l ? 'unknown' : l.answer === 'native' || l.answer === 'partial' ? l.answer : l.class ?? 'unknown');

const operations = frontend.operations.map((o) => {
  const listed = o.rootFields.map((f) => ({ field: f, line: fields.get(`${o.endpoint} ${o.kind} ${f}`) }));
  const worst = listed.map((x) => ({ ...x, bucket: bucketOf(x.line) })).sort((a, b) => RANK.indexOf(a.bucket) - RANK.indexOf(b.bucket))[0];
  return { ...o, bucket: o.placeholder ? 'placeholder' : worst?.bucket ?? 'unknown', decidedBy: worst?.field, line: worst?.line };
});
const asked = operations.filter((o) => !o.placeholder);
const placeholders = operations.length - asked.length;
const unknown = asked.filter((o) => o.bucket === 'unknown');

const table = (head, rows) => [`| ${head.join(' | ')} |`, `|${head.map((_, i) => (i ? '---:' : '---')).join('|')}|`, ...rows.map((r) => `| ${r.join(' | ')} |`)].join('\n');
const row = (name, list, bucket) => [name, list.length, ...COLUMNS.map((c) => list.filter((x) => bucket(x) === c).length || '')];
const count = (list, key) => { const m = new Map(); for (const x of list) m.set(key(x), (m.get(key(x)) ?? 0) + 1); return [...m].sort((a, b) => (a[0] < b[0] ? -1 : 1)); };

const areas = AREA_NAMES.filter((a) => asked.some((o) => o.area === a));
for (const o of asked) if (!areas.includes(o.area)) throw new Error(`${o.name}: no area ${o.area}`);
const all = [...fields].map(([key, line]) => ({ endpoint: key.split(' ')[0], line }));
const bucketOfOperation = (o) => o.bucket;
const packages = new Set([...asked.map((o) => o.line?.package), ...all.map((f) => f.line.package), ...surface.records.map((r) => r.package)].filter(Boolean));
const served = (l) => ['native', 'partial'].includes(l.answer);
const partial = all.filter((f) => f.line.answer === 'partial').map((f) => f.line);

const out = [
  `Release ${surface.release}. The gateway as the product runs it: ${surface.configuration}.`,
  '',
  `**Operations of the frontend, by area** (${asked.length}; ${placeholders} more are placeholders that are never answered). An operation counts where its least served root field stands.`,
  '',
  table(['area', 'operations', ...COLUMNS], [...areas.map((a) => row(a, asked.filter((o) => o.area === a), bucketOfOperation)), row('**total**', asked, bucketOfOperation)]),
  '',
  `**Root fields, by endpoint** (\`/metadata\`: all of the released schema; the other two: upstream's resolvers and the frontend's operations).`,
  '',
  table(['endpoint', 'fields', ...COLUMNS], [...Object.keys(surface.endpoints).map((e) => row(`\`${e}\``, all.filter((f) => f.endpoint === e), (f) => bucketOf(f.line))), row('**total**', all, (f) => bucketOf(f.line))]),
  '',
  `Of the ${all.filter((f) => !served(f.line)).length} fields that are not served, ${all.filter((f) => f.line.answer === 'refused').length} are refused by a sentence of their own, the others by the general one with the decision.`,
  '',
  '**Planned, by package.**',
  '',
  table(['package', 'operations', 'root fields'], [...packages].sort().map((p) => [
    p, asked.filter((o) => o.bucket === 'planned' && o.line.package === p).length || '',
    all.filter((f) => f.line.package === p).length || surface.records.filter((r) => r.package === p).map((r) => `records: ${r.method}`).join(', ')])),
  '',
  `**Record operations** (\`/graphql\`, every object; the frontend makes ${frontend.runtime.length} documents of them at run time, which are not counted above).`,
  '',
  table(['method', 'answer'], surface.records.map((r) => [r.method, r.condition ? `${r.answer}: ${r.condition}` : `${r.answer}: ${r.refusal}; ${r.class} (${r.package}): ${r.reason}`])).replace('|---|---:|', '|---|---|'),
  '',
  '**Served in part: what is refused.**',
  '',
  ...count(partial, (l) => l.condition).map(([condition]) => `- ${partial.filter((l) => l.condition === condition).map((l) => `\`${l.field}\``).join(', ')}: ${condition}`),
  '',
  '**Undecided: the questions.**',
  '',
  ...(all.some((f) => f.line.class === 'undecided') ? [] : ['None.']),
  ...count(all.filter((f) => f.line.class === 'undecided'), (f) => `${f.endpoint} ${f.line.reason}`).map(([key, n]) => {
    const list = all.filter((f) => f.line.class === 'undecided' && `${f.endpoint} ${f.line.reason}` === key);
    const operationsOf = asked.filter((o) => o.bucket === 'undecided' && list.some((f) => f.line === o.line)).length;
    return `- ${list.map((f) => `\`${f.line.field}\``).join(', ')} (${n} field${n > 1 ? 's' : ''}, ${operationsOf} operation${operationsOf === 1 ? '' : 's'}): ${list[0].line.reason}`;
  }),
].join('\n');

console.log(out);
if (opt('report')) fs.writeFileSync(opt('report'), JSON.stringify({ release: surface.release, operations: asked.map(({ name, kind, endpoint, area, bucket, decidedBy, line }) => ({ name, kind, endpoint, area, bucket, decidedBy, package: line?.package, reason: line?.reason ?? line?.condition })) }, null, 1));

let failed = false;
if (unknown.length) { console.error(`\nunknown: ${unknown.map((o) => `${o.name} (${o.endpoint} ${o.rootFields.join(', ')})`).join('; ')}`); failed = true; }
const BEGIN = '<!-- surface-map: begin -->';
const END = '<!-- surface-map: end -->';
if (process.argv.includes('--write') || process.argv.includes('--check')) {
  const note = path.join(eck, 'docs/notes/surface.md');
  const text = fs.readFileSync(note, 'utf8').replace(/\r\n/g, '\n');
  const [from, to] = [text.indexOf(BEGIN), text.indexOf(END)];
  if (from < 0 || to < from) throw new Error(`${note} has no markers`);
  const next = `${text.slice(0, from + BEGIN.length)}\n${out}\n${text.slice(to)}`;
  if (process.argv.includes('--write')) fs.writeFileSync(note, next);
  else if (next !== text) { console.error('\ndocs/notes/surface.md does not hold this table: run with --write'); failed = true; }
}
console.error(`\noperations ${asked.length}, unknown ${unknown.length}`);
process.exit(failed ? 1 : 0);
