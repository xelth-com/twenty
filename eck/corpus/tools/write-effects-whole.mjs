// The whole effect of every write of a twin run, table by table (WP-073):
//
//   node eck/corpus/tools/write-effects-whole.mjs --whole <steps.jsonl of write-effects.mjs --box> --events <events --dump of our store>
//        --definitions <definitions.json> [--report <file>]
//
// Per step: the rows of any table the reference made, changed or removed (its database, after its queues were empty) against those our
// store's event log says we did. Net changes: a row left as it was is none. Rows are paired by what they say, never by an id a server
// made: ids of the scene are its labels, other ids of rows made in the scene the name of their table, instants the step they fall in.
//
// Named rules, each counted where it applies:
//   workflow-run   a workflow run the reference's own workflows made for the write (out of scope, WP-091)
//   no-store       a column of the reference's table that no field of the definitions stands for; listed when it holds anything
//   empty-list     the store keeps an empty list as null (WP-031)
import fs from 'node:fs';
import path from 'node:path';
import { firstDiff } from './twin-lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const lines = (file) => fs.readFileSync(file, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l));
const definitions = JSON.parse(fs.readFileSync(path.resolve(opt('definitions', '')), 'utf8'));
const standard = new Set(definitions.applications.filter((a) => a.universalIdentifier === '20202020-64aa-4b6f-b003-9c74b97cee20').map((a) => a.id));
const objects = new Map(definitions.objects.map((o) => [o.id, o]));
const tableOf = (o) => (standard.has(o.applicationId) ? o.nameSingular : `_${o.nameSingular}`);
const upper = (s) => s[0].toUpperCase() + s.slice(1);
const COMPOSITE = new Set(['ACTOR', 'ADDRESS', 'CURRENCY', 'EMAILS', 'FULL_NAME', 'LINKS', 'PHONES', 'RICH_TEXT']);
const compositesOf = new Map([...objects.values()].map((o) => [o.id, new Set(definitions.fields.filter((f) => f.objectMetadataId === o.id && COMPOSITE.has(f.type)).map((f) => f.name))]));

/** A stored document in the columns of the reference's table. */
const inColumns = (object, doc) => {
  const out = {};
  for (const [key, value] of Object.entries(doc)) {
    if (compositesOf.get(object).has(key)) for (const [part, v] of Object.entries(value ?? {})) out[`${key}${upper(part)}`] = v;
    else out[key] = value;
  }
  return out;
};
const INSTANT = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|\+00:00)$/;
const used = {};
const use = (rule) => { used[rule] = (used[rule] ?? 0) + 1; };
const words = (value, side) => {
  if (typeof value === 'string') {
    if (INSTANT.test(value)) {
      const t = Date.parse(value);
      const at = side.windows.findIndex(([from, to]) => t >= from && t <= (to ?? Infinity));
      return at >= 0 ? `<instant of step ${at}>` : new Date(t).toISOString();
    }
    if (side.labels[value] !== undefined) return side.labels[value];
    if (side.made.has(value)) return `<a ${side.made.get(value)}>`;
    const token = Object.keys(side.labels).find((k) => k.length === 8 && value.includes(k));
    return token ? value.split(token).join('§SIDE§') : value;
  }
  if (Array.isArray(value)) { if (!value.length) { use('empty-list'); return null; } return value.map((v) => words(v, side)); }
  if (value && typeof value === 'object') return Object.fromEntries(Object.keys(value).sort().map((k) => [k, words(value[k], side)]));
  return value;
};
// columns the reference fills and the definitions have no field for: only these are known, any other fails the run
const KNOWN_UNHELD = new Set(['attachment._accessGroupIds']);
const unheld = {};
const rowInWords = (row, side, columns, table, made) => {
  const out = {};
  for (const key of Object.keys(row).sort()) {
    if (columns && !columns.has(key)) { if (row[key] !== null && row[key] !== false) { const k = `${table}.${key}`; unheld[k] = (unheld[k] ?? 0) + 1; } use('no-store'); continue; }
    out[key] = words(row[key], side);
  }
  // a row neither side was given an id for: its place among the others is the server's
  if (side.made.has(row.id) && made) out.position = '<made by the server>';
  return out;
};

const events = lines(opt('events', ''));
const per = {}; const differences = []; const unexplained = []; let steps = 0; let jobs = 0; let empty = 0; const later = [];
const tally = (table) => (per[table] ??= { equal: 0, made: 0, changed: 0, removed: 0, different: 0 });
let state = null; let cursor = 0;
for (const step of lines(opt('whole', ''))) {
  steps++;
  if (state?.scene !== step.scene) state = { scene: step.scene, madeA: new Map(), madeB: new Map() };
  const A = { labels: step.labels.reference, windows: step.windows.reference, made: state.madeA };
  const B = { labels: step.labels.gateway, windows: step.windows.gateway, made: state.madeB };
  // our side: the net change of every row between the step's start and the next
  const net = new Map();
  while (cursor < events.length && Date.parse(events[cursor].at) < step.from - 5) cursor++;
  for (; cursor < events.length && Date.parse(events[cursor].at) <= step.to; cursor++) {
    const e = events[cursor];
    const known = net.get(e.id);
    net.set(e.id, { object: e.object, before: known ? known.before : e.before, after: e.after });
  }
  const ours = [];
  for (const [id, { object, before, after }] of net) {
    if (JSON.stringify(before) === JSON.stringify(after)) continue;
    const table = tableOf(objects.get(object));
    const kind = !before ? 'made' : !after ? 'removed' : 'changed';
    if (B.labels[id] === undefined && kind === 'made') B.made.set(id, table);
    ours.push({ table, kind, row: inColumns(object, after ?? before) });
  }
  const theirs = [];
  for (const kind of ['made', 'changed', 'removed']) for (const { table, row } of step.reference[kind]) {
    if (table === 'workflowRun') { use('workflow-run'); continue; }
    if (A.labels[row.id] === undefined && kind === 'made') A.made.set(row.id, table);
    theirs.push({ table, kind, row });
  }
  jobs += step.reference.jobs; if (step.reference.delayed > 0) later.push(`${step.scene} / ${step.step}: ${step.reference.delayed}`);
  if (!theirs.length && !ours.length) empty++;
  for (const [table, n] of Object.entries(step.reference.unexplained)) unexplained.push({ scene: step.scene, step: step.step, table, n });
  for (const table of new Set([...ours, ...theirs].map((r) => r.table))) {
    const of = (list, side, columns) => list.filter((r) => r.table === table).map((r) => ({ kind: r.kind, text: rowInWords(r.row, side, columns, table, true) }));
    const object = [...objects.values()].find((o) => tableOf(o) === table);
    const columns = object && new Set([...definitions.fields.filter((f) => f.objectMetadataId === object.id).flatMap((f) => (COMPOSITE.has(f.type) ? Object.keys(ours.find((r) => r.table === table)?.row ?? {}).filter((k) => k.startsWith(f.name)) : [f.settings?.joinColumnName ?? f.name]))]);
    const mine = of(ours, B, null); const refs = of(theirs, A, columns);
    const left = [];
    for (const r of refs) {
      const i = mine.findIndex((m) => m.kind === r.kind && JSON.stringify(m.text) === JSON.stringify(r.text));
      if (i < 0) { left.push(r); continue; }
      mine.splice(i, 1); tally(table).equal++; tally(table)[r.kind]++;
    }
    for (const r of left) {
      // the nearest of ours, to say where the two part
      const score = (m) => Object.keys(r.text).filter((k) => JSON.stringify(m.text[k]) === JSON.stringify(r.text[k])).length + (m.kind === r.kind ? 1 : -100);
      const best = mine.length ? mine.reduce((a, b) => (score(b) > score(a) ? b : a)) : null;
      if (best && best.kind === r.kind) mine.splice(mine.indexOf(best), 1);
      tally(table).different++;
      differences.push({ scene: step.scene, step: step.step, table, kind: r.kind, ...(best && best.kind === r.kind ? firstDiff(r.text, best.text) : { path: 'only the reference has', a: JSON.stringify(r.text).slice(0, 600), b: '' }) });
    }
    for (const m of mine) { tally(table).different++; differences.push({ scene: step.scene, step: step.step, table, kind: m.kind, path: 'only we have', a: '', b: JSON.stringify(m.text).slice(0, 600) }); }
  }
}
console.log(`steps ${steps} (nothing written on either side: ${empty}); jobs the reference worked off: ${jobs}; tables of the reference looked at after every step: all of the workspace's schema`);
for (const table of Object.keys(per).sort()) console.log(`  ${table.padEnd(20)} equal ${String(per[table].equal).padStart(5)} (made ${per[table].made}, changed ${per[table].changed}, removed ${per[table].removed}), different ${per[table].different}`);
console.log(`rules: ${JSON.stringify(used)}`);
console.log(`columns of the reference with a value and no field in the definitions: ${JSON.stringify(unheld)}`);
console.log(`row counts that moved without a row this run knows: ${unexplained.length} ${JSON.stringify(unexplained.slice(0, 10))}`);
console.log(`steps after which more jobs waited for later than before: ${later.length} ${JSON.stringify(later.slice(0, 5))}`);
console.log(`different: ${differences.length}`);
for (const d of differences.slice(0, Number(opt('max-diffs', '25')))) console.log(`DIFFERENT ${d.scene} / ${d.step}: ${d.table} ${d.kind}\n  at ${d.path}\n  A ${d.a}\n  B ${d.b}`);
if (opt('report', '')) fs.writeFileSync(opt('report', ''), JSON.stringify({ steps, per, used, unheld, unexplained, later, differences }, null, 1));
const unknown = Object.keys(unheld).filter((k) => !KNOWN_UNHELD.has(k));
if (unknown.length) console.log(`columns of the reference nobody has named: ${unknown.join(', ')}`);
const equal = Object.values(per).reduce((n, t) => n + t.equal, 0);
if (!equal || !jobs) console.log('nothing was compared: the run is no evidence');
process.exit(differences.length || unexplained.length || unknown.length || !equal || !jobs ? 1 : 0);
