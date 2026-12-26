// WP-070 stage 3b item 1: the golden data of the date buckets - what the reference's OWN Postgres says - and the file the engine's test compares with.
//
//   node eck/corpus/tools/gen-groupby-golden.mjs --fetch <dir> --ssh-key <file> --host <user@host> --port <n>   (asks the server; reads only)
//   node eck/corpus/tools/gen-groupby-golden.mjs --from <dir> [--write]                                          (derives the file from the captures)
//
// For every zone of `compat/group-by-tzdata.json` the instants are: every transition at -1 s, +0, +1 s, -+1 h and -+3 h; the local midnights
// of the first day of a quarter in nine years (-+1 s) - the boundaries of the quarter, the month and the year; random local midnights
// (-1 s, +0, +1 s) and random Mondays at midnight (-1 s, +0), random instants 1970-2100 and random instants after 2037 (the POSIX rule). The
// pseudo-random numbers come from a fixed seed, so the instants are the same on every derivation.
//
// `--fetch` runs only the second read-only kind of command in `/opt/eck-crm-ref/stack`: `docker compose exec -T db psql -U postgres -d
// default -v ON_ERROR_STOP=1 -At` with a script that begins `BEGIN READ ONLY;`, holds one `SELECT` on constants (a `VALUES` list; no table,
// no function that writes) and ends `ROLLBACK;`. The expression is the reference's own:
//   TO_CHAR(DATE_TRUNC(<granularity>, <instant>, Z) AT TIME ZONE Z, 'YYYY-MM-DD')
// with Z the zone, the granularity 'day', 'week' (the default week: it starts on Monday), 'month', 'quarter' and 'year'; and the local time
// `TO_CHAR(<instant> AT TIME ZONE Z, 'YYYY-MM-DD HH24:MI:SS')`, which the derivation checks against the offsets of the tzdata file for every
// instant (the offsets are proved by the database itself, not only the buckets).
//
// The committed file keeps every bucket of every instant in a compact form: the DAY as its distance in days from the UTC day of the instant
// (a letter), and the week, month, quarter and year only where they are NOT the plain calendar arithmetic of that day (an exception lists the
// five texts). So a zone that behaves oddly at a transition (a day that does not exist, a midnight that happens twice) is recorded in full.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { ECK } from './lib.mjs';

const TZDATA = path.join(ECK, 'compat', 'group-by-tzdata.json');
const OUT = path.join(ECK, 'crates', 'crm-exec', 'tests', 'date_golden.json');
const CHUNK = 12000;
const DAY = 86400;
const ZONE_NAME = /^[A-Za-z0-9_+\-/]+$/;

const mulberry32 = (seed) => () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};

export const offsetAt = ([initial, transitions], epoch) => {
  let offset = initial;
  for (let i = 0; i < transitions.length; i += 2) { if (transitions[i] <= epoch) offset = transitions[i + 1]; else break; }
  return offset;
};

// The instants of the executor's end-to-end test (`crates/crm-exec/tests/it/group_by.rs`), asked of every zone; the zones whose five texts per
// instant are kept in full (the section `extra` of the file) are the ones that test groups by.
export const EXTRA_INSTANTS = [
  '2026-11-24T17:05:34.240000Z', '2026-11-30T23:30:00.000000Z', '2026-12-31T23:59:59.999999Z', '2027-01-01T00:00:00.000000Z',
  '2026-03-29T00:30:00.000000Z', '2026-03-29T01:30:00.000000Z', '2026-10-25T00:30:00.000000Z', '2026-10-25T01:30:00.000000Z',
  '2024-02-29T12:00:00.000000Z', '2024-05-01T12:00:00.123456Z', '2026-06-30T22:00:00.000000Z', '2026-04-04T21:00:00.000000Z',
  '2026-04-05T01:00:00.000000Z', '2025-12-31T10:00:00.000000Z', '2026-09-30T20:00:00.000000Z', '1999-12-31T23:59:59.000000Z',
  '2099-12-31T22:00:00.000000Z', '2026-03-28T22:30:00.000000Z', '2026-07-01T11:00:00.000000Z', '2026-12-01T01:00:00.000000Z',
];
export const EXTRA_ZONES = [
  'UTC', 'Etc/GMT+12', 'Europe/Berlin', 'America/New_York', 'America/Sao_Paulo', 'Asia/Kolkata', 'Asia/Kathmandu', 'Australia/Lord_Howe',
  'Pacific/Kiritimati', 'Pacific/Apia', 'America/St_Johns', 'Africa/Casablanca',
];
const extraEpochs = EXTRA_INSTANTS.map((t) => Math.floor(Date.parse(t) / 1000));

/** The instants asked about one zone. */
export const instantsOf = (zone, data, seed) => {
  const random = mulberry32(seed);
  const [, transitions] = data;
  const until = Date.UTC(2101, 0, 1) / 1000;
  const out = new Set();
  const add = (e) => { if (Number.isInteger(e) && e >= 0 && e < until) out.add(e); };
  for (let i = 0; i < transitions.length; i += 2) for (const d of [-10800, -3600, -1, 0, 1, 3600, 10800]) add(transitions[i] + d);
  const localMidnight = (days) => { const naive = days * DAY; let e = naive - offsetAt(data, naive); e = naive - offsetAt(data, e); return e; };
  for (const year of [1971, 1985, 1999, 2000, 2024, 2025, 2037, 2038, 2099]) {
    for (const month of [0, 3, 6, 9]) { const e = localMidnight(Date.UTC(year, month, 1) / 1000 / DAY); for (const d of [-1, 0, 1]) add(e + d); }
  }
  const dayCount = (until - DAY * 2) / DAY;
  for (let i = 0; i < 10; i += 1) { const e = localMidnight(1 + Math.floor(random() * dayCount)); for (const d of [-1, 0, 1]) add(e + d); }
  for (let i = 0; i < 10; i += 1) {
    let days = 1 + Math.floor(random() * dayCount);
    days += (7 - (((days + 3) % 7) + 7) % 7) % 7; // the next Monday (1970-01-01 was a Thursday)
    const e = localMidnight(days); for (const d of [-1, 0]) add(e + d);
  }
  for (let i = 0; i < 24; i += 1) add(Math.floor(random() * until));
  const after2037 = Date.UTC(2038, 0, 1) / 1000;
  for (let i = 0; i < 12; i += 1) add(after2037 + Math.floor(random() * (until - after2037)));
  for (const e of extraEpochs) add(e);
  return [...out].sort((a, b) => a - b);
};

const SQL_EXPRESSIONS = ['day', 'week', 'month', 'quarter', 'year']
  .map((g) => `TO_CHAR(DATE_TRUNC('${g}', to_timestamp(v.e), v.z) AT TIME ZONE v.z, 'YYYY-MM-DD')`)
  .join(', ');

export const sqlOf = (rows) => `BEGIN READ ONLY;\nSELECT v.z, v.e, ${SQL_EXPRESSIONS}, TO_CHAR(to_timestamp(v.e) AT TIME ZONE v.z, 'YYYY-MM-DD HH24:MI:SS')\nFROM (VALUES ${rows.map(([z, e]) => `('${z}', ${e})`).join(', ')}) AS v(z, e);\nROLLBACK;\n`;

// ---- the plain calendar arithmetic the compact form leaves out --------------------------------------------------------------------------

const textOfDays = (days) => new Date(days * DAY * 1000).toISOString().slice(0, 10);
const daysOfText = (text) => Date.parse(`${text}T00:00:00Z`) / 1000 / DAY;
export const plainBuckets = (dayText) => {
  const days = daysOfText(dayText);
  const date = new Date(days * DAY * 1000);
  const weekday = (days + 3) % 7 < 0 ? ((days + 3) % 7) + 7 : (days + 3) % 7; // Monday 0
  const y = date.getUTCFullYear(); const m = date.getUTCMonth();
  const at = (yy, mm, dd) => new Date(Date.UTC(yy, mm, dd)).toISOString().slice(0, 10);
  return [textOfDays(days), textOfDays(days - weekday), at(y, m, 1), at(y, Math.floor(m / 3) * 3, 1), at(y, 0, 1)];
};

const LETTERS = 'abc'; // the day is one day before, the same as, or one day after the UTC day of the instant

/** One captured row `z|e|day|week|month|quarter|year|local` into `{ z, e, texts, local }`. */
const parseRow = (line) => {
  const [z, e, day, week, month, quarter, year, local] = line.split('|');
  return { z, e: Number(e), texts: [day, week, month, quarter, year], local };
};

export const derive = (rows, tzdata) => {
  const zones = {};
  const extra = {};
  let offsetMismatches = 0; let exceptions = 0;
  const bad = [];
  for (const row of rows) {
    const data = tzdata.zones[row.z];
    if (!data) throw new Error(`${row.z}: not in the tzdata file`);
    const localSeconds = row.e + offsetAt(data, row.e);
    const expected = new Date(localSeconds * 1000).toISOString().slice(0, 19).replace('T', ' ');
    if (expected !== row.local) { offsetMismatches += 1; if (bad.length < 5) bad.push(`${row.z} ${row.e}: database ${row.local}, file ${expected}`); }
    const entry = (zones[row.z] ??= { t: [], d: '', x: [] });
    const utcDay = Math.floor(row.e / DAY);
    const delta = daysOfText(row.texts[0]) - utcDay;
    if (delta < -1 || delta > 1) throw new Error(`${row.z} ${row.e}: the day ${row.texts[0]} is more than a day from the UTC day`);
    if (EXTRA_ZONES.includes(row.z) && extraEpochs.includes(row.e)) (extra[row.z] ??= {})[row.e] = row.texts;
    entry.t.push(row.e);
    entry.d += LETTERS[delta + 1];
    const plain = plainBuckets(row.texts[0]);
    if (plain.some((text, i) => text !== row.texts[i])) { entry.x.push([entry.t.length - 1, ...row.texts.slice(1)]); exceptions += 1; }
  }
  return { zones, extra, offsetMismatches, exceptions, bad };
};

const render = (derived, tzdata, count) => {
  const lines = Object.entries(derived.zones).map(([z, e]) => ` ${JSON.stringify(z)}: ${JSON.stringify({ t: e.t, d: e.d, x: e.x })}`);
  return `{\n "source": "derived by eck/corpus/tools/gen-groupby-golden.mjs from the reference database container (read only); do not edit by hand",\n "tzdata": ${JSON.stringify(tzdata.tzdata)},\n "expression": "TO_CHAR(DATE_TRUNC(<day|week|month|quarter|year>, <instant>, Z) AT TIME ZONE Z, 'YYYY-MM-DD'); the week starts on Monday",\n "letters": "the day is one day before (a), the same as (b), or one day after (c) the UTC day of the instant; x lists [index, week, month, quarter, year] where a text is not the plain calendar arithmetic of the day",\n "instants": ${count},\n "extra": ${JSON.stringify({ instants: EXTRA_INSTANTS, zones: Object.fromEntries(EXTRA_ZONES.map((z) => [z, extraEpochs.map((e) => derived.extra[z]?.[e])])) })},\n "zones": {\n${lines.join(',\n')}\n }\n}\n`;
};

// ---- the server --------------------------------------------------------------------------------------------------------------------

const arg = (name) => { const i = process.argv.indexOf(name); return i < 0 ? null : process.argv[i + 1]; };

const runPsql = (sql) => {
  const key = arg('--ssh-key'); const host = arg('--host'); const port = arg('--port');
  if (!key || !host || !port) throw new Error('--fetch needs --ssh-key, --host and --port');
  return execFileSync('ssh', ['-p', port, '-i', key, '-o', 'BatchMode=yes', host, 'cd /opt/eck-crm-ref/stack && sudo docker compose exec -T db psql -U postgres -d default -v ON_ERROR_STOP=1 -At -F "|"'], { input: sql, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024, stdio: ['pipe', 'pipe', 'inherit'] });
};

const allRows = (tzdata) => {
  const rows = [];
  let seed = 20261201;
  for (const [zone, data] of Object.entries(tzdata.zones)) {
    if (!ZONE_NAME.test(zone)) throw new Error(`a zone name that is not plain: ${zone}`);
    seed += 1;
    for (const e of instantsOf(zone, data, seed)) rows.push([zone, e]);
  }
  return rows;
};

const main = () => {
  const tzdata = JSON.parse(fs.readFileSync(TZDATA, 'utf8'));
  const dir = arg('--fetch');
  if (dir) {
    fs.mkdirSync(dir, { recursive: true });
    const rows = allRows(tzdata);
    const chunks = Math.ceil(rows.length / CHUNK);
    for (let c = 0; c < chunks; c += 1) {
      const file = path.join(dir, `chunk-${String(c).padStart(4, '0')}.txt`);
      if (fs.existsSync(file)) continue; // a capture already in the directory is kept
      const out = runPsql(sqlOf(rows.slice(c * CHUNK, (c + 1) * CHUNK)));
      fs.writeFileSync(file, out);
      console.log(`chunk ${c + 1}/${chunks}`);
    }
    console.log(`fetched ${rows.length} instants of ${Object.keys(tzdata.zones).length} zones`);
    return;
  }
  const from = arg('--from');
  if (!from) { console.log('usage: --fetch <dir> ... | --from <dir> [--write]'); return; }
  const wanted = allRows(tzdata);
  const rows = fs.readdirSync(from).filter((n) => /^chunk-\d+\.txt$/.test(n)).sort()
    .flatMap((n) => fs.readFileSync(path.join(from, n), 'utf8').split('\n').filter((l) => /^[^|]+\|\d+\|/.test(l)).map(parseRow));
  if (rows.length !== wanted.length) throw new Error(`${rows.length} rows captured, ${wanted.length} asked`);
  const derived = derive(rows, tzdata);
  console.log(`${rows.length} instants; offsets of the file that differ from the database's local time: ${derived.offsetMismatches}; exceptions to the plain calendar: ${derived.exceptions}`);
  for (const b of derived.bad) console.log(`  ${b}`);
  if (derived.offsetMismatches > 0) throw new Error('the tzdata file disagrees with the database');
  if (process.argv.includes('--write')) { fs.writeFileSync(OUT, render(derived, tzdata, rows.length)); console.log(`wrote ${path.relative(ECK, OUT)}`); }
};

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main();
