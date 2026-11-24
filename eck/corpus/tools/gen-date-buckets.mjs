// WP-070 stage 2b: the independent computation of the date buckets of a group-by (`docs/upstream/15` rules 9 to 13), made with
// JavaScript's `Intl` (the reference computed its 32 recorded cases the same way, section 3.3) and NOT with the engine's own arithmetic.
//
//   node eck/corpus/tools/gen-date-buckets.mjs [--write] [--check]
//
// The instants and zones below are chosen to hit what can go wrong: a day boundary on either side of UTC, a leap day, the two changes
// of daylight saving time in Europe/Berlin, a half-hour zone with a half-hour daylight saving change (Australia/Lord_Howe), a zone of
// a quarter... of an hour (Asia/Kathmandu), the farthest zones (Pacific/Kiritimati +14, Etc/GMT+12), an old alias and a link (`Asia/Calcutta`,
// `CET`), the turn of a year, a quarter and a week. For every instant, every zone and every granularity the file holds the bucket the
// reference's rule gives: the local date of the instant in the zone, cut as the granularity says; the "of the" names of the UTC date.
//
// Stage 3 C: a bucket of a zone that ever changes its offset is served only when the instant lies MORE than two hours from a boundary of
// its bucket (the reference's tz database is older than the port's: an offset may differ by an hour). `near` says, per instant, that
// Intl itself puts a boundary of the bucket within two hours: the bucket two hours (and a second) before or two hours after is another one, or
// is outside 1970 to 2100 where the data does not reach. A zone whose offset never changes (found by looking at it every week from
// 1970 to 2100) has `fixed` and no instant is near. The "of the" names of a DATE_TIME are refused (`refused`): the reference's database zone
// is not pinned.
//
// --write writes `crates/crm-exec/tests/date_buckets.json`; --check exits 1 if the committed file differs.
import fs from 'node:fs';
import path from 'node:path';
import { ECK } from './lib.mjs';

const OUT = path.join(ECK, 'crates', 'crm-exec', 'tests', 'date_buckets.json');
const WRITE = process.argv.includes('--write');
const CHECK = process.argv.includes('--check');

// the stored form of an instant: 27 characters, microseconds
const INSTANTS = [
  '2026-11-24T17:05:34.240000Z',
  '2026-11-30T23:30:00.000000Z',
  '2026-12-31T23:59:59.999999Z',
  '2027-01-01T00:00:00.000000Z',
  '2026-03-29T00:30:00.000000Z',
  '2026-03-29T01:30:00.000000Z',
  '2026-10-25T00:30:00.000000Z',
  '2026-10-25T01:30:00.000000Z',
  '2024-02-29T12:00:00.000000Z',
  '2024-05-01T12:00:00.123456Z',
  '2026-06-30T22:00:00.000000Z',
  '2026-04-04T21:00:00.000000Z',
  '2026-04-05T01:00:00.000000Z',
  '2025-12-31T10:00:00.000000Z',
  '2026-09-30T20:00:00.000000Z',
  '1999-12-31T23:59:59.000000Z',
  '2099-12-31T22:00:00.000000Z',
];
const ZONES = [
  'UTC', 'Europe/Berlin', 'America/Los_Angeles', 'Asia/Kolkata', 'Pacific/Kiritimati', 'Etc/GMT+12', 'Asia/Calcutta', 'CET',
  'Australia/Lord_Howe', 'Asia/Kathmandu', 'America/St_Johns',
];
const DAYS = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday'];
const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];
const WEEK_STARTS = { MONDAY: 0, SUNDAY: 1, SATURDAY: 2 }; // how many days back from the Monday-based weekday (Sunday start: Monday is 1 back)

const pad = (n, w = 2) => String(n).padStart(w, '0');
const instantOf = (s) => new Date(`${s.slice(0, 19)}${s.slice(19, 23)}Z`); // milliseconds are enough for a local date
const localDate = (instant, zone) => {
  const parts = new Intl.DateTimeFormat('en-CA', { timeZone: zone, year: 'numeric', month: '2-digit', day: '2-digit' }).formatToParts(instant);
  const get = (t) => Number(parts.find((p) => p.type === t).value);
  return { y: get('year'), m: get('month'), d: get('day') };
};
const dayNumber = ({ y, m, d }) => Date.UTC(y, m - 1, d) / 86400000;
const fromDayNumber = (n) => { const dt = new Date(n * 86400000); return { y: dt.getUTCFullYear(), m: dt.getUTCMonth() + 1, d: dt.getUTCDate() }; };
const text = ({ y, m, d }) => `${pad(y, 4)}-${pad(m)}-${pad(d)}`;
const weekday = (n) => (((n + 3) % 7) + 7) % 7; // Monday 0

const bucket = (stored, zone, granularity, weekStart) => {
  const utc = localDate(instantOf(stored), 'UTC');
  switch (granularity) {
    case 'DAY_OF_THE_WEEK': return DAYS[weekday(dayNumber(utc))];
    case 'MONTH_OF_THE_YEAR': return MONTHS[utc.m - 1];
    case 'QUARTER_OF_THE_YEAR': return `Q${Math.floor((utc.m - 1) / 3) + 1}`;
    default: break;
  }
  const local = localDate(instantOf(stored), zone);
  switch (granularity) {
    case 'DAY': return text(local);
    case 'WEEK': { const n = dayNumber(local); return text(fromDayNumber(n - ((weekday(n) + WEEK_STARTS[weekStart]) % 7))); }
    case 'MONTH': return text({ ...local, d: 1 });
    case 'QUARTER': return text({ y: local.y, m: Math.floor((local.m - 1) / 3) * 3 + 1, d: 1 });
    case 'YEAR': return text({ y: local.y, m: 1, d: 1 });
    default: throw new Error(granularity);
  }
};

const MARGIN = 7200;
const FROM = Date.UTC(1970, 0, 1) / 1000;
const TO = Date.UTC(2100, 0, 1) / 1000;
const seconds = (stored) => Math.floor(instantOf(stored).getTime() / 1000);
const offsetOf = (zone, sec) => {
  const f = new Intl.DateTimeFormat('en-US', { timeZone: zone, timeZoneName: 'longOffset' }).formatToParts(new Date(sec * 1000)).find((p) => p.type === 'timeZoneName').value;
  const m = /GMT(?:([+-])(\d\d):(\d\d))?$/.exec(f);
  return m && m[1] ? (m[1] === '-' ? -1 : 1) * (Number(m[2]) * 3600 + Number(m[3]) * 60) : 0;
};
const isFixed = (zone) => { const first = offsetOf(zone, FROM); for (let t = FROM; t < TO; t += 7 * 86400) if (offsetOf(zone, t) !== first) return false; return true; };
const FIXED = new Map(ZONES.map((z) => [z, isFixed(z)]));
const isNear = (stored, zone, granularity, weekStart) => {
  if (FIXED.get(zone)) return false;
  const t = seconds(stored);
  const at = (sec) => bucket(new Date(sec * 1000).toISOString().replace(/\.(\d{3})Z$/, '.$1000Z'), zone, granularity, weekStart);
  const here = bucket(stored, zone, granularity, weekStart);
  return [t - MARGIN - 1, t + MARGIN].some((p) => p < FROM || p >= TO || at(p) !== here);
};

const cases = [];
for (const zone of ZONES) {
  for (const granularity of ['DAY', 'MONTH', 'QUARTER', 'YEAR']) {
    cases.push({ zone, granularity, weekStartDay: null, fixed: FIXED.get(zone), buckets: INSTANTS.map((i) => bucket(i, zone, granularity, 'MONDAY')), near: INSTANTS.map((i) => isNear(i, zone, granularity, 'MONDAY')) });
  }
  for (const weekStartDay of ['MONDAY', 'SUNDAY', 'SATURDAY']) {
    cases.push({ zone, granularity: 'WEEK', weekStartDay, fixed: FIXED.get(zone), buckets: INSTANTS.map((i) => bucket(i, zone, 'WEEK', weekStartDay)), near: INSTANTS.map((i) => isNear(i, zone, 'WEEK', weekStartDay)) });
  }
}
for (const granularity of ['DAY_OF_THE_WEEK', 'MONTH_OF_THE_YEAR', 'QUARTER_OF_THE_YEAR']) {
  cases.push({ zone: null, granularity, weekStartDay: null, refused: 'a DATE_TIME: the reference\'s database zone is not pinned', buckets: INSTANTS.map((i) => bucket(i, 'UTC', granularity, 'MONDAY')) });
}
const file = {
  source: 'generated by eck/corpus/tools/gen-date-buckets.mjs with JavaScript Intl (independent of the engine); do not edit by hand',
  instants: INSTANTS,
  cases,
};
const out = `${JSON.stringify(file, null, 1)}\n`;
if (WRITE) { fs.writeFileSync(OUT, out); console.log(`wrote ${path.relative(ECK, OUT)}: ${cases.length} cases of ${INSTANTS.length} instants`); }
else if (CHECK) {
  const now = fs.existsSync(OUT) ? fs.readFileSync(OUT, 'utf8').replace(/\r\n/g, '\n') : '';
  if (now !== out) { console.error(`${path.relative(ECK, OUT)} differs from what Intl gives: run with --write`); process.exit(1); }
  console.log(`${path.relative(ECK, OUT)}: as Intl gives (${cases.length} cases)`);
} else process.stdout.write(out);
