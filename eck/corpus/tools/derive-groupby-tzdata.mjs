// WP-070 stage 3b item 1: derives `compat/group-by-tzdata.json` - the time-zone data the reference buckets a DATE_TIME with - from the
// reference's own database container. The reference computes `TO_CHAR(DATE_TRUNC(<granularity>, <column>, Z) AT TIME ZONE Z, 'YYYY-MM-DD')`
// in Postgres with the container's system tzdata (`postgres:16`, Debian `tzdata 2026f`, `--with-system-tzdata`), not with the port's ICU
// table; so the engine's zone table is that data.
//
//   node eck/corpus/tools/derive-groupby-tzdata.mjs --fetch <dir> --ssh-key <file> --host <user@host> --port <n>   (asks the server; reads only)
//   node eck/corpus/tools/derive-groupby-tzdata.mjs --from <dir> [--write]                                         (derives the file from the captures)
//
// `--fetch` runs exactly two kinds of read-only command in `/opt/eck-crm-ref/stack` on the server, one `docker compose exec -T db ...` each:
//   * `zdump -v -c 1800,2101 <zone> ...` - every transition of every zone of the list, 1800 to 2101 (the POSIX rule after 2037 included);
//   * `psql -U postgres -d default -v ON_ERROR_STOP=1`, a script that begins `BEGIN READ ONLY;`, holds `SELECT`s on constants and ends
//     `ROLLBACK;` - for each zone that has no transition at all: whether the database knows the name, and the offset it gives it. (`zdump` cannot say:
//     glibc reads an unknown name as a POSIX rule of offset 0, and Postgres takes `CET`, `EST`, `HST`, `MET`, `MST`, `UTC` ... as abbreviations
//     of one fixed offset before it looks at a zone name.)
// The zones asked are the names of `compat/group-by-zone-names.json` after its alias map. No key is read or printed; the ssh key is a file
// that ssh itself reads.
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { ECK } from './lib.mjs';

const OUT = path.join(ECK, 'compat', 'group-by-tzdata.json');
const NAMES = path.join(ECK, 'compat', 'group-by-zone-names.json');
// the data is served for 1970-01-01T00:00:00Z up to (not including) 2101-01-01T00:00:00Z
export const FROM = 0;
export const UNTIL = Date.UTC(2101, 0, 1) / 1000;
const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];
const ZONE_NAME = /^[A-Za-z0-9_+\-/]+$/;
const LINE = /^(\S+)\s+\w{3} (\w{3}) +(\d+) (\d\d):(\d\d):(\d\d) (-?\d+) UT = .*?isdst=(\d) gmtoff=(-?\d+)$/;

// Names that are POSIX rules to the reference's database (no file: `tzdata-legacy` is absent), not zones of the tz database: Postgres reads
// `CST6CDT` as "six hours west, a daylight saving time" and takes the rule from its `posixrules` file, so its offsets are NOT the offsets of
// `zdump` (which reads the same name with glibc's default rule). The golden data of `gen-groupby-golden.mjs` shows it: the local time of the
// database differs from the file's in 1,327 / 337 / 1,486 / 1,476 of the instants of these four names, and of no other name. Not modelled: refused by name.
export const POSIX_RULE_NAMES = ['CST6CDT', 'EST5EDT', 'MST7MDT', 'PST8PDT'];

/** The zones the reference's database is asked about: the accepted names after the deprecated-alias map. */
export const zonesOf = (names) => [...new Set(names.names.map((n) => names.aliases[n] ?? n))].sort();

/** The transitions of each zone out of a `zdump -v` capture: `{ zone: { floor, events: [[epoch, offset]] } }`. */
export const parseZdump = (text) => {
  const zones = {};
  for (const line of text.split('\n')) {
    const m = LINE.exec(line);
    if (!m) continue;
    const [, zone, month, day, hour, minute, second, yearText, , offsetText] = m;
    const year = Number(yearText);
    const entry = (zones[zone] ??= { floor: null, events: [] });
    const offset = Number(offsetText);
    if (year < 1000) { entry.floor ??= offset; continue; }
    if (year > 2101) continue;
    const epoch = Date.UTC(year, MONTHS.indexOf(month), Number(day), Number(hour), Number(minute), Number(second)) / 1000;
    entry.events.push([epoch, offset]);
  }
  return zones;
};

/** One zone as `[offset at FROM, [t, offset, t, offset, ...]]` with the transitions of FROM..UNTIL, or null where there is none to keep. */
export const zoneEntry = (name, { floor, events }) => {
  if (floor === null) throw new Error(`${name}: no floor line in the capture`);
  let current = floor;
  const transitions = [];
  let initial = null;
  for (const [epoch, offset] of events.sort((a, b) => a[0] - b[0])) {
    if (offset === current) continue;
    if (epoch > FROM && initial === null) initial = current;
    current = offset;
    if (epoch > FROM) transitions.push(epoch, offset);
  }
  // transitions at or before FROM only moved the offset that holds at FROM
  return [initial ?? current, transitions];
};

/** What the reference's Postgres said of a zone without a transition: the capture of `fetchFixed` (`<name>|<offset>` or `<name>|unknown`). */
export const parseFixed = (text) => {
  const out = {};
  for (const line of text.split('\n')) {
    const m = /^(\S+)\|(unknown|-?\d+)$/.exec(line.trim());
    if (m) out[m[1]] = m[2] === 'unknown' ? null : Number(m[2]);
  }
  return out;
};

export const derive = ({ zdump, fixed, names, version, image }) => {
  const parsed = parseZdump(zdump);
  const zones = {};
  const unknown = [];
  const notModelled = [];
  for (const zone of zonesOf(names)) {
    if (POSIX_RULE_NAMES.includes(zone)) { notModelled.push(zone); continue; }
    const entry = parsed[zone];
    if (!entry) throw new Error(`${zone}: not in the zdump capture`);
    const [initial, transitions] = zoneEntry(zone, entry);
    if (entry.events.length === 0) {
      // no transition at all: glibc's reading of an unknown name looks the same as a real zone of offset 0, so Postgres is asked
      if (!(zone in fixed)) throw new Error(`${zone}: no transition and no answer of the database`);
      if (fixed[zone] === null) { unknown.push(zone); continue; }
      // one offset at every time, before 1970 and after 2100 too (`UTC`, `Etc/GMT+12`, the abbreviations): the third element says so
      zones[zone] = [fixed[zone], [], true];
    } else zones[zone] = [initial, transitions];
  }
  return {
    source: 'derived by eck/corpus/tools/derive-groupby-tzdata.mjs from the reference database container (read only); do not edit by hand',
    tzdata: version,
    image,
    served: { from: FROM, until: UNTIL },
    zdump: 'zdump -v -c 1800,2101 (glibc 2.41, Debian 13), transitions after 2037 from the POSIX rule of each file',
    zones,
    unknown: unknown.sort(),
    notModelled: notModelled.sort(),
  };
};

const render = (file) => {
  const lines = Object.entries(file.zones).map(([zone, [initial, t, forever]]) => ` ${JSON.stringify(zone)}: [${initial}, [${t.join(',')}]${forever ? ', true' : ''}]`);
  return `{\n "source": ${JSON.stringify(file.source)},\n "tzdata": ${JSON.stringify(file.tzdata)},\n "image": ${JSON.stringify(file.image)},\n "served": ${JSON.stringify(file.served)},\n "zdump": ${JSON.stringify(file.zdump)},\n "zones": {\n${lines.join(',\n')}\n },\n "unknown": ${JSON.stringify(file.unknown)},
 "notModelled": ${JSON.stringify(file.notModelled)}\n}\n`;
};

// ---- the server --------------------------------------------------------------------------------------------------------------------

const arg = (name) => { const i = process.argv.indexOf(name); return i < 0 ? null : process.argv[i + 1]; };

const remote = (script) => {
  const key = arg('--ssh-key'); const host = arg('--host'); const port = arg('--port');
  if (!key || !host || !port) throw new Error('--fetch needs --ssh-key, --host and --port');
  return execFileSync('ssh', ['-p', port, '-i', key, '-o', 'BatchMode=yes', host, script], { encoding: 'utf8', maxBuffer: 512 * 1024 * 1024, stdio: ['ignore', 'pipe', 'inherit'] });
};
// the text of a single-quoted shell word
const shellQuote = (text) => text.split("'").join("'\\''");
const STACK = 'cd /opt/eck-crm-ref/stack';
const COMPOSE = 'sudo docker compose exec -T db';

const fetchZdump = (zones) => {
  for (const z of zones) if (!ZONE_NAME.test(z)) throw new Error(`a zone name that is not plain: ${z}`);
  return remote(`${STACK} && ${COMPOSE} zdump -v -c 1800,2101 ${zones.join(' ')} </dev/null`);
};

const fetchFixed = (zones) => {
  let out = '';
  for (const z of zones) {
    if (!ZONE_NAME.test(z)) throw new Error(`a zone name that is not plain: ${z}`);
    // the offset at 2040-07-01 00:30Z (past the last transition of a 64-bit file: the POSIX rule or the fixed offset)
    const sql = `BEGIN READ ONLY;\\nSELECT (TIMESTAMPTZ '2040-07-01 00:30+00' AT TIME ZONE '${z}');\\nROLLBACK;\\n`;
    let answer = null;
    try {
      answer = remote(`${STACK} && printf '${shellQuote(sql)}' | ${COMPOSE} psql -U postgres -d default -v ON_ERROR_STOP=1 -At`);
    } catch { answer = null; }
    const m = answer && /^(\d{4})-(\d\d)-(\d\d) (\d\d):(\d\d):(\d\d)$/m.exec(answer);
    if (!m) { out += `${z}|unknown\n`; continue; }
    const local = Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3]), Number(m[4]), Number(m[5]), Number(m[6])) / 1000;
    out += `${z}|${local - Date.UTC(2040, 6, 1, 0, 30, 0) / 1000}\n`;
  }
  return out;
};

const main = () => {
  const names = JSON.parse(fs.readFileSync(NAMES, 'utf8'));
  const dir = arg('--fetch');
  if (dir) {
    fs.mkdirSync(dir, { recursive: true });
    const zones = zonesOf(names);
    const zdumpFile = path.join(dir, 'zdump.txt');
    // a capture already in the directory is kept (the zdump of 500 zones takes minutes)
    if (!fs.existsSync(zdumpFile)) fs.writeFileSync(zdumpFile, fetchZdump(zones));
    const zdump = fs.readFileSync(zdumpFile, 'utf8');
    const parsed = parseZdump(zdump);
    const still = zones.filter((z) => parsed[z] && parsed[z].events.length === 0);
    fs.writeFileSync(path.join(dir, 'fixed.txt'), fetchFixed(still));
    console.log(`fetched ${zones.length} zones (${still.length} without any transition) into ${dir}`);
    return;
  }
  const from = arg('--from');
  const meta = { version: '2026f', image: 'postgres:16 sha256:dd2bf3ce (Debian tzdata 2026f-0+deb13u1)' };
  const build = (d) => derive({ zdump: fs.readFileSync(path.join(d, 'zdump.txt'), 'utf8'), fixed: parseFixed(fs.readFileSync(path.join(d, 'fixed.txt'), 'utf8')), names, ...meta });
  if (from) {
    const file = build(from);
    const text = render(file);
    if (process.argv.includes('--write')) { fs.writeFileSync(OUT, text); console.log(`wrote ${path.relative(ECK, OUT)}: ${Object.keys(file.zones).length} zones, ${file.unknown.length} unknown to the database, ${file.notModelled.length} not modelled`); } else console.log(`derived ${Object.keys(file.zones).length} zones, ${file.unknown.length} unknown (not written: pass --write)`);
    return;
  }
  console.log('usage: --fetch <dir> ... | --from <dir> [--write]');
};

if (process.argv[1] && path.resolve(process.argv[1]) === path.resolve(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1'))) main();
