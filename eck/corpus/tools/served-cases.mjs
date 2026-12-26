// WP-071 stage 7: which cases the engine served on the old release and refuses by name on the new one. Each oracle has its own report; a case
// is served when our gateway did not refuse it as `eck_unsupported`. A lost case, and one the new run did not ask, needs a reason in `--reasons`
// (a JSON object: a regular expression over the case id -> why); one without a reason fails the run.
//
//   node eck/corpus/tools/served-cases.mjs --kind group-by|views|records|writes|permissions --old <file|dir> --new <file|dir>
//        [--reasons <file>] [--report <file>]
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { whyRefused } from './refusal.mjs';

const read = (file) => JSON.parse(fs.readFileSync(file, 'utf8'));

/** The cases of a report: id -> served. The same id twice (a repeated case) gets a number. */
const numbered = (rows) => {
  const seen = new Map(); const cases = new Map();
  for (const [id, served] of rows) { const n = (seen.get(id) ?? 0) + 1; seen.set(id, n); cases.set(n === 1 ? id : `${id}#${n}`, served); }
  return cases;
};
/** The front ends of two releases send different requests under one operation name, so a repeat has no counterpart: two cases per operation. */
export const servedShares = (rows) => {
  const cases = new Map();
  for (const [id, served] of rows) {
    cases.set(`${id}: every request`, (cases.get(`${id}: every request`) ?? true) && served);
    cases.set(`${id}: some request`, (cases.get(`${id}: some request`) ?? false) || served);
  }
  return cases;
};
/** What was refused, per caller, operation and reason (its beginning: the reports cut it): `servedShares` cannot see one more refused request of an operation. */
export const refusalsOf = (rows) => {
  const refusals = new Map();
  for (const r of rows) if (r.kind === 'refused-by-name') { const key = `${r.caller} ${r.name}: ${whyRefused(r.why).slice(0, 120)}`; refusals.set(key, (refusals.get(key) ?? 0) + 1); }
  return refusals;
};
const requestsOf = (rows) => {
  const all = new Map();
  for (const r of rows) { const key = `${r.caller} ${r.name}`; all.set(key, (all.get(key) ?? 0) + 1); }
  return all;
};
/** The refusals only the new release gives, and those that take a larger share of an operation's requests than before. */
export const moreRefused = (before, after) => {
  const [old, now, oldAll, nowAll] = [refusalsOf(before), refusalsOf(after), requestsOf(before), requestsOf(after)];
  return [...now].map(([key, requests]) => {
    const operation = key.slice(0, key.indexOf(':'));
    return { key, requests, of: nowAll.get(operation), before: old.get(key) ?? 0, beforeOf: oldAll.get(operation) ?? 0 };
  }).filter((r) => !r.before || r.requests / r.of > r.before / r.beforeOf);
};
const unsupported = (body) => body?.errors?.[0]?.extensions?.code === 'eck_unsupported';
export const READERS = {
  'group-by': (file) => { const { results, equal } = read(file); return numbered(results ? results.map((r) => [r.case, r.outcome === 'equal']) : equal.map((id) => [id, true])); },
  views: (file) => numbered(read(file).map((c) => [c.case, c.class !== 'byName'])),
  records: (file) => servedShares(read(file).results.filter((r) => r.kind !== 'STOPPED' && r.name !== 'session').map((r) => [`${r.caller} ${r.name}`, r.kind !== 'refused-by-name'])),
  writes: (file) => numbered(read(file).results.map((r) => [[r.source, r.tag, r.file, r.kind, r.object, r.caller].filter(Boolean).join(' '), r.outcome !== 'refused'])),
  permissions: (dir) => numbered(['A-records', 'A-fields', 'A-relations', 'A-system'].flatMap((part) => fs.readdirSync(path.join(dir, part)).filter((f) => f.endsWith('.json')).map((f) => [f.slice(0, -5), !unsupported(read(path.join(dir, part, f)).response?.body)]))),
};

/** `reasons`: [[RegExp, why]]. */
export const compareServed = (before, after, reasons = []) => {
  const whyOf = (id) => reasons.find(([pattern]) => pattern.test(id))?.[1] ?? null;
  const result = { servedBefore: 0, stillServed: 0, gained: 0, notAsked: [], lost: [] };
  for (const [id, served] of before) {
    if (!served) { if (after.get(id)) result.gained += 1; continue; }
    result.servedBefore += 1;
    if (!after.has(id)) result.notAsked.push({ id, why: whyOf(id) });
    else if (after.get(id)) result.stillServed += 1;
    else result.lost.push({ id, why: whyOf(id) });
  }
  return result;
};

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const opt = (name) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : ''; };
  const reader = READERS[opt('kind')];
  if (!reader) throw new Error(`--kind ${Object.keys(READERS).join('|')}`);
  const reasons = opt('reasons') ? Object.entries(read(opt('reasons'))).map(([pattern, why]) => [new RegExp(pattern), why]) : [];
  const result = compareServed(reader(opt('old')), reader(opt('new')), reasons);
  const unexplained = result.lost.filter((c) => !c.why);
  const dropped = result.notAsked.filter((c) => !c.why);
  console.log(`${opt('kind')}: served before ${result.servedBefore}, still served ${result.stillServed}, not asked on the new release ${result.notAsked.length} (${dropped.length} without a reason), lost ${result.lost.length} (${unexplained.length} without a reason), gained ${result.gained}`);
  for (const c of unexplained) console.log(`  LOST ${c.id}`);
  for (const c of dropped) console.log(`  NOT ASKED ${c.id}`);
  if (opt('kind') === 'records') {
    result.newRefusals = moreRefused(read(opt('old')).results, read(opt('new')).results);
    for (const r of result.newRefusals) console.log(`  REFUSED ${r.before ? 'MORE' : 'ONLY NOW'} (${r.requests} of ${r.of}, before ${r.before} of ${r.beforeOf}) ${r.key}`);
  }
  if (opt('report')) fs.writeFileSync(opt('report'), `${JSON.stringify(result, null, 1)}\n`);
  process.exit(unexplained.length || dropped.length ? 1 : 0);
}
