// WP-070 stage 2b: derives `compat/group-by-zones.json` - which spellings of a time zone the reference accepts in a group-by date input
// (`docs/upstream/15` rule 9) - by asking it. READS ONLY: one query per name, `{ opportunitiesGroupBy(groupBy: [{closeDate: {granularity:
// MONTH, timeZone: <name>}}], limit: 1) { totalCount } }`, with the API key read from its file inside the program and never printed.
//
//   node eck/corpus/tools/probe-groupby-zones.mjs --key-file <file> [--write] [--per-minute 40] [--only <name,...>]
//   node eck/corpus/tools/probe-groupby-zones.mjs --retire-unstable    (stage 3b: rewrites the file without its `unstable` list; no request)
//
// Why a probe: the reference's own check of a zone name is a list of its own (since stage 3b the engine's offsets are the reference's own tzdata,
// `compat/group-by-tzdata.json`, derived by `derive-groupby-tzdata.mjs`; this file keeps what the reference was SEEN to accept and to refuse). The recordings give four refusals (`europe/berlin`, `Mars/Phobos`, `UTC+1`, `Z`) and eight acceptances; a probe
// of the 2026-11-24 reference showed that the lists differ at the edges (`Europe/Kyiv`, known to the data, is refused by the reference;
// `GMT0` and `W-SU` are accepted and are no names of the data). So a name is served only where BOTH know it, answered as invalid only where
// the reference was seen to refuse it, and every other spelling is refused by name.
//
// The names asked: every name of the port's zone data, the names of the recordings, and the legacy names of the tz database that ICU may
// lack. (Stage 3b retired the `unstable` list: the offsets are the reference's own tzdata, not an older database's guess.)
import fs from 'node:fs';
import path from 'node:path';
import { ECK, CONTRACT_DIR } from './lib.mjs';

const OUT = path.join(ECK, 'compat', 'group-by-zones.json');
const TZ = path.join(ECK, 'crates', 'crm-port', 'data', 'tail_tz.json');
const REC = path.join(CONTRACT_DIR, 'group-by', 'dates');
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

if (process.argv.includes('--retire-unstable')) {
  // stage 3b: the two-hour margin and the list of unstable zones are retired (the bucket is exact); the file keeps what the probe saw
  const file = JSON.parse(fs.readFileSync(OUT, 'utf8'));
  delete file.unstable;
  fs.writeFileSync(OUT, `${JSON.stringify(file, null, 1)}\n`);
  console.log(`accepted ${file.accepted.length}, refused ${file.refused.length}; no unstable list`);
  process.exit(0);
}
if (!KEY_FILE) {
  console.log(`${names.length} names would be asked (${table.length} of the data, the rest legacy and odd spellings)`);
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
};
const out = `${JSON.stringify(file, null, 1)}\n`;
console.log(`asked ${names.length}: accepted ${accepted.length}, refused ${refused.length}; requests ${L.stats.requests}, failed sign-ins ${L.stats.failedSignIns}`);
if (WRITE && !ONLY) { fs.writeFileSync(OUT, out); console.log(`wrote ${path.relative(ECK, OUT)}`); }
else console.log('(not written: pass --write, without --only)');
