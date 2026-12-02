// WP-070 stage 3b item 1 (the names of a DATE_TIME): which time zone the reference's database cuts `DAY_OF_THE_WEEK`, `MONTH_OF_THE_YEAR` and
// `QUARTER_OF_THE_YEAR` of a DATE_TIME in. The reference computes them as `TO_CHAR(<col>, 'TMDay' | 'TMMonth' | '"Q"Q')` in the SESSION zone of
// its database connection (the specification expects `Etc/UTC`, which its container says). READS ONLY: queries - the records' own instants by
// the list, then the name the reference gives the group of ONE record.
//
//   node eck/corpus/tools/probe-groupby-dbzone.mjs --key-file <file> [--write] [--per-minute 40]
//
// A record whose instant lies within an hour of UTC midnight tells the zone: at 23:30Z a zone east of UTC+0:30 names the NEXT day, at 00:30Z a
// zone west of UTC-0:30 names the PREVIOUS day. The probe needs one record on each side and finds the first it can in a few date-time fields; it
// concludes `UTC` only when every probed record carries the name of its UTC date (the English name: the weekday, the month, the quarter), and
// writes `compat/group-by-dbzone.json` only then; otherwise it writes nothing and exits 1 (the engine keeps refusing the names of a DATE_TIME).
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { ECK } from './lib.mjs';

const OUT = path.join(ECK, 'compat', 'group-by-dbzone.json');
const arg = (name) => { const i = process.argv.indexOf(name); return i < 0 ? null : process.argv[i + 1]; };
const WRITE = process.argv.includes('--write');
const KEY_FILE = arg('--key-file');
const PER_MINUTE = Number(arg('--per-minute') ?? 40);
if (!KEY_FILE) { console.log('usage: probe-groupby-dbzone.mjs --key-file <file> [--write]'); process.exit(2); }

// the date-time fields looked at: [plural, singular filter type is not needed, field]
const FIELDS = [['timelineActivities', 'happensAt'], ['workflowRuns', 'createdAt'], ['workflowRuns', 'startedAt'], ['messages', 'receivedAt'], ['timelineActivities', 'createdAt'], ['opportunities', 'closeDate'], ['tasks', 'dueAt'], ['opportunities', 'createdAt'], ['people', 'createdAt'], ['companies', 'createdAt'], ['tasks', 'createdAt'], ['notes', 'createdAt'], ['workflows', 'createdAt'], ['workspaceMembers', 'createdAt']];
const DAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];
const NEEDED_EACH_SIDE = 2;

const lib = await import(pathToFileURL(path.join(ECK, 'corpus', 'tools', 'groupby-lib.mjs')).href);
const L = await import(pathToFileURL(path.join(ECK, 'corpus', 'tools', 'perm-lib.mjs')).href);
L.setPerMinute(PER_MINUTE);
await lib.openSessions(['key'], KEY_FILE);
const evidence = []; const wrong = [];
try {
  const side = { before: 0, after: 0 };
  for (const [plural, field] of FIELDS) {
    if (side.before >= NEEDED_EACH_SIDE && side.after >= NEEDED_EACH_SIDE) break;
    let after = null; let pages = 0;
    while (pages < 80 && !(side.before >= NEEDED_EACH_SIDE && side.after >= NEEDED_EACH_SIDE)) {
      pages += 1;
      const doc = `{ ${plural}(first: 60${after ? `, after: ${JSON.stringify(after)}` : ''}) { edges { node { id ${field} } } pageInfo { hasNextPage endCursor } } }`;
      const r = await lib.ask('key', { doc });
      const page = r.body?.data?.[plural];
      if (!page) { console.log(`${plural}.${field}: not readable (${JSON.stringify(r.body?.errors?.[0]?.message ?? r.status).slice(0, 80)})`); break; }
      for (const { node } of page.edges) {
        const at = node[field] ? new Date(node[field]) : null;
        if (!at || Number.isNaN(at.getTime())) continue;
        const secondOfDay = at.getUTCHours() * 3600 + at.getUTCMinutes() * 60 + at.getUTCSeconds();
        const near = secondOfDay >= 23 * 3600 ? 'before' : secondOfDay < 3600 ? 'after' : null;
        if (!near || side[near] >= NEEDED_EACH_SIDE) continue;
        // what the reference names the group of this one record
        const one = async (granularity) => {
          const q = `{ ${plural}GroupBy(groupBy: [{${field}: {granularity: ${granularity}}}], filter: {id: {eq: ${JSON.stringify(node.id)}}}) { groupByDimensionValues totalCount } }`;
          const g = await lib.ask('key', { doc: q });
          const groups = g.body?.data?.[`${plural}GroupBy`];
          return Array.isArray(groups) && groups.length === 1 ? groups[0].groupByDimensionValues?.[0] : `no answer: ${JSON.stringify(g.body?.errors?.[0]?.message ?? g.status).slice(0, 60)}`;
        };
        const got = { day: await one('DAY_OF_THE_WEEK'), month: await one('MONTH_OF_THE_YEAR'), quarter: await one('QUARTER_OF_THE_YEAR') };
        const utc = { day: DAYS[at.getUTCDay()], month: MONTHS[at.getUTCMonth()], quarter: `Q${Math.floor(at.getUTCMonth() / 3) + 1}` };
        const row = { object: plural, field, instant: at.toISOString(), side: near, secondsFromMidnight: near === 'before' ? 86400 - secondOfDay : secondOfDay, referenceNamed: got, utcDateNames: utc };
        side[near] += 1;
        (got.day === utc.day && got.month === utc.month && got.quarter === utc.quarter ? evidence : wrong).push(row);
        console.log(`${plural}.${field} ${row.instant} (${near} UTC midnight): the reference names ${JSON.stringify(got)}; the UTC date is ${JSON.stringify(utc)}`);
      }
      if (!page.pageInfo?.hasNextPage) break;
      after = page.pageInfo.endCursor;
    }
  }
} finally { await lib.closeSessions(); }
const sides = new Set(evidence.map((e) => e.side));
const concluded = wrong.length === 0 && evidence.length > 0 && sides.has('before') && sides.has('after');
console.log(`records within an hour of UTC midnight: ${evidence.length + wrong.length} (${evidence.filter((e) => e.side === 'before').length} before, ${evidence.filter((e) => e.side === 'after').length} after); named as their UTC date: ${evidence.length}; not: ${wrong.length}; requests ${L.stats.requests}, failed sign-ins ${L.stats.failedSignIns}`);
console.log(concluded ? 'the database zone is UTC' : 'NOT concluded: the zone is not shown to be UTC (a record on each side of UTC midnight, all named as their UTC date, is needed)');
if (concluded && WRITE) {
  fs.writeFileSync(OUT, `${JSON.stringify({ source: 'derived by eck/corpus/tools/probe-groupby-dbzone.mjs from the reference (read only); do not edit by hand', probedAt: new Date().toISOString().slice(0, 10), zone: 'UTC', how: 'records within an hour of UTC midnight, on both sides, are named (TMDay, TMMonth, "Q"Q) as their UTC date', evidence }, null, 1)}\n`);
  console.log(`wrote ${path.relative(ECK, OUT)}`);
}
process.exit(concluded ? 0 : 1);
