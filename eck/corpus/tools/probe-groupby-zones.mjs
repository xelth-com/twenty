// WP-070 stage 2b: derives `compat/group-by-zones.json` - which spellings of a time zone the reference accepts in a group-by date input
// (`docs/upstream/15` rule 9) - by asking it. READS ONLY: one query per name, `{ opportunitiesGroupBy(groupBy: [{closeDate: {granularity:
// MONTH, timeZone: <name>}}], limit: 1) { totalCount } }`, with the API key read from its file inside the program and never printed.
//
//   node eck/corpus/tools/probe-groupby-zones.mjs --key-file <file> [--write] [--per-minute 40] [--only <name,...>]
//   node eck/corpus/tools/probe-groupby-zones.mjs --unstable-only      (recomputes the `unstable` list of the file; no request)
//
// Why a probe: the engine's zone data (`crm-port`'s `tail_tz.json`, ICU 2025b) is the data of the port's calendar code; the reference's own
// check is a list of its own. The recordings give four refusals (`europe/berlin`, `Mars/Phobos`, `UTC+1`, `Z`) and eight acceptances; a probe
// of the 2026-11-24 reference showed that the lists differ at the edges (`Europe/Kyiv`, known to the data, is refused by the reference;
// `GMT0` and `W-SU` are accepted and are no names of the data). So a name is served only where BOTH know it, answered as invalid only where
// the reference was seen to refuse it, and every other spelling is refused by name.
//
// The names asked: every name of the port's zone data, the names of the recordings, and the legacy names of the tz database that ICU may
// lack. `unstable` lists the zones of the data whose rules the reference's older database (it refuses `Europe/Kyiv`, added by the
// tz release 2022b) may not share: a zone whose last change of offset in the data is after 2022-03-01 and before 2030 (a one-off change:
// a daylight saving time abolished, a permanent shift) - the engine refuses those by name.
import fs from 'node:fs';
import path from 'node:path';
import { ECK } from './lib.mjs';

const OUT = path.join(ECK, 'compat', 'group-by-zones.json');
const TZ = path.join(ECK, 'crates', 'crm-port', 'data', 'tail_tz.json');
const REC = path.join(ECK, 'contract', 'v2.59.3', 'group-by', 'dates');
const arg = (name) => { const i = process.argv.indexOf(name); return i < 0 ? null : process.argv[i + 1]; };
const WRITE = process.argv.includes('--write');
const KEY_FILE = arg('--key-file');
const ONLY = arg('--only')?.split(',') ?? null;
const PER_MINUTE = Number(arg('--per-minute') ?? 40);

const data = JSON.parse(fs.readFileSync(TZ, 'utf8'));
const table = Object.keys(data.zones).concat(Object.keys(data.links ?? {}));
// the legacy names of the tz database (`backward`) that may be missing from ICU, and shapes the reference might take
const LEGACY = [
  'GMT0', 'GMT+0', 'GMT-0', 'Greenwich', 'Etc/Greenwich', 'Etc/GMT0', 'Etc/GMT+0', 'Etc/GMT-0', 'Etc/Universal', 'Etc/Zulu', 'W-SU', 'Eire',
  'GB', 'GB-Eire', 'NZ', 'NZ-CHAT', 'PRC', 'ROC', 'ROK', 'Singapore', 'Turkey', 'Cuba', 'Egypt', 'Hongkong', 'Iceland', 'Iran', 'Israel',
  'Jamaica', 'Japan', 'Kwajalein', 'Libya', 'Poland', 'Portugal', 'Canada/Eastern', 'Canada/Pacific', 'Canada/Central', 'Canada/Mountain',
  'Canada/Atlantic', 'Canada/Newfoundland', 'Mexico/General', 'Mexico/BajaNorte', 'Brazil/East', 'Brazil/West', 'Chile/Continental',
  'Chile/EasterIsland', 'US/Alaska', 'US/Aleutian', 'US/Arizona', 'US/Hawaii', 'US/Indiana-Starke', 'US/Michigan', 'US/Samoa',
  'Australia/ACT', 'Australia/NSW', 'Australia/North', 'Australia/Queensland', 'Australia/South', 'Australia/Tasmania', 'Australia/Victoria',
  'Australia/West', 'Australia/Yancowinna', 'Asia/Ashkhabad', 'Asia/Chongqing', 'Asia/Chungking', 'Asia/Dacca', 'Asia/Harbin', 'Asia/Istanbul',
  'Asia/Kashgar', 'Asia/Macao', 'Asia/Saigon', 'Asia/Tel_Aviv', 'Asia/Thimbu', 'Asia/Ujung_Pandang', 'Asia/Ulan_Bator', 'Europe/Nicosia',
  'Europe/Tiraspol', 'Africa/Asmera', 'Africa/Timbuktu', 'America/Buenos_Aires', 'America/Catamarca', 'America/Cordoba', 'America/Fort_Wayne',
  'America/Indianapolis', 'America/Jujuy', 'America/Knox_IN', 'America/Louisville', 'America/Mendoza', 'America/Porto_Acre', 'America/Rosario',
  'America/Virgin', 'America/Shiprock', 'Atlantic/Faeroe', 'Atlantic/Jan_Mayen', 'Pacific/Samoa', 'Pacific/Yap', 'Pacific/Truk', 'Pacific/Ponape',
  'Pacific/Johnston', 'Zulu', 'UTC', 'UCT', 'GMT', 'CET', 'EET', 'MET', 'WET', 'EST', 'MST', 'HST', 'EST5EDT', 'CST6CDT', 'MST7MDT', 'PST8PDT',
  'Asia/Calcutta', 'Europe/Kyiv', 'Europe/Kiev', 'Etc/GMT+12', 'Etc/GMT-14', 'Etc/GMT+13', 'Etc/GMT-15',
  '+01:00', '-05:00', '+0100', '+01', 'GMT+1', 'UTC+1', 'UTC+01:00', 'Z', 'z', 'utc', 'Utc', 'europe/berlin', 'EUROPE/BERLIN', 'Europe/Berlin ', ' Europe/Berlin',
  'Mars/Phobos', 'Factory', 'localtime', 'posix/Europe/Berlin', 'right/UTC', 'posixrules',
];
const names = [...new Set([...table, ...LEGACY])].filter((n) => !ONLY || ONLY.includes(n));

/**
 * The zones of the data whose rules the reference's database may not share. It refuses `Europe/Kyiv` (tz 2022b), `America/Ciudad_Juarez`
 * (2022g) and `America/Coyhaique` (2025b) and accepts `Pacific/Kanton` (2021b): its database is the 2022a release. A zone is stable when its
 * rules of 2021 - what 2022a knew - are the rules the data gives for 2026, 2028 and 2030: the same offsets at the turn of the year and in
 * mid-year, and in each year the same changes (month, weekday, week of the month, wall-clock hour, size). A permanent shift (a daylight saving
 * time abolished, a new zone offset), a rule that moved (Egypt, Lebanon, Greenland, Chile) or an irregular one (Morocco, Palestine) is not.
 */
const unstable = () => {
  const at = (entry, sec) => { let off = entry.initial; for (let i = 0; i < entry.t.length; i += 2) { if (entry.t[i] <= sec) off = entry.t[i + 1]; else break; } return off; };
  const yearSig = (entry, year) => {
    const from = Date.UTC(year, 0, 1) / 1000; const to = Date.UTC(year + 1, 0, 1) / 1000; const out = [];
    for (let i = 0; i < entry.t.length; i += 2) {
      const sec = entry.t[i]; if (sec < from || sec >= to) continue;
      const before = i === 0 ? entry.initial : entry.t[i - 1];
      const delta = entry.t[i + 1] - before;
      // the wall clock just before the change: a rule is "the first Sunday of October at 2:00", whatever the date in UTC
      const d = new Date((sec + before) * 1000); const last = new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + 1, 0)).getUTCDate();
      const nth = last - d.getUTCDate() < 7 ? 'L' : Math.ceil(d.getUTCDate() / 7);
      out.push(`${d.getUTCMonth()}/${d.getUTCDay()}/${nth}/${d.getUTCHours()}:${d.getUTCMinutes()}/${delta}`);
    }
    return out.sort().join(';');
  };
  const stable = (entry) => {
    const baseSig = yearSig(entry, 2021);
    for (const year of [2026, 2028, 2030]) {
      if (yearSig(entry, year) !== baseSig) return false;
      for (const [m, d] of [[0, 1], [6, 1]]) if (at(entry, Date.UTC(year, m, d) / 1000) !== at(entry, Date.UTC(2021, m, d) / 1000)) return false;
    }
    return true;
  };
  const out = [];
  for (const [id, entry] of Object.entries(data.zones)) if (!stable(entry)) out.push(id);
  const bad = new Set(out);
  for (const [alias, target] of Object.entries(data.links ?? {})) if (bad.has(target)) out.push(alias);
  return out.sort();
};

const recorded = () => {
  const accepted = new Set(); const refused = new Set();
  for (const f of fs.readdirSync(REC)) {
    if (!/^dates\.tz\./.test(f)) continue;
    const r = JSON.parse(fs.readFileSync(path.join(REC, f), 'utf8'));
    const m = String(r.request.query).match(/timeZone:"([^"]*)"/);
    if (!m) continue;
    const e = r.response.body?.errors?.[0];
    if (!e) accepted.add(m[1]);
    else if (e.extensions?.subCode === 'INVALID_TIMEZONE') refused.add(m[1]);
  }
  return { accepted, refused };
};

if (process.argv.includes('--unstable-only')) {
  // recomputes the `unstable` list of the file from the port's data alone (no request)
  const file = JSON.parse(fs.readFileSync(OUT, 'utf8'));
  file.unstable = unstable().filter((n) => file.accepted.includes(n));
  fs.writeFileSync(OUT, `${JSON.stringify(file, null, 1)}\n`);
  console.log(`unstable: ${file.unstable.length} of ${file.accepted.length} accepted names`);
  process.exit(0);
}
if (!KEY_FILE) {
  console.log(`${names.length} names would be asked (${table.length} of the data, the rest legacy and odd spellings); ${unstable().length} unstable zones`);
  process.exit(0);
}
const { pathToFileURL } = await import('node:url');
const lib = await import(pathToFileURL(path.join(ECK, 'corpus', 'tools', 'groupby-lib.mjs')).href);
const L = await import(pathToFileURL(path.join(ECK, 'corpus', 'tools', 'perm-lib.mjs')).href);
L.setPerMinute(PER_MINUTE);
await lib.openSessions(['key'], KEY_FILE);
const accepted = []; const refused = [];
try {
  for (const name of names) {
    const doc = `{ opportunitiesGroupBy(groupBy:[{closeDate:{granularity:MONTH,timeZone:${JSON.stringify(name)}}}], limit:1) { totalCount } }`;
    const r = await lib.ask('key', { doc });
    const err = r.body?.errors?.[0];
    if (!err && Array.isArray(r.body?.data?.opportunitiesGroupBy)) accepted.push(name);
    else if (err?.extensions?.subCode === 'INVALID_TIMEZONE' && err.message === `Invalid timezone: ${name}`) refused.push(name);
    else throw new Error(`${JSON.stringify(name)}: neither an answer nor the zone refusal: ${JSON.stringify(r.body).slice(0, 200)}`);
  }
} finally { await lib.closeSessions(); }
const rec = recorded();
for (const n of rec.accepted) if (names.includes(n) && !accepted.includes(n)) throw new Error(`the recording accepts ${n}, the probe did not`);
for (const n of rec.refused) if (names.includes(n) && !refused.includes(n)) throw new Error(`the recording refuses ${n}, the probe did not`);
const file = {
  source: 'derived by eck/corpus/tools/probe-groupby-zones.mjs from the reference (read only); do not edit by hand',
  probedAt: new Date().toISOString().slice(0, 10),
  accepted: accepted.sort(),
  refused: refused.sort(),
  unstable: unstable().filter((n) => accepted.includes(n)),
};
const out = `${JSON.stringify(file, null, 1)}\n`;
console.log(`asked ${names.length}: accepted ${accepted.length}, refused ${refused.length}; requests ${L.stats.requests}, failed sign-ins ${L.stats.failedSignIns}`);
if (WRITE && !ONLY) { fs.writeFileSync(OUT, out); console.log(`wrote ${path.relative(ECK, OUT)}`); }
else console.log('(not written: pass --write, without --only)');
