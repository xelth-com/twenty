// WP-070 stage 2b / 3b: the derived files of the date rules agree with the recordings and with themselves.
//   node --test eck/corpus/tools/groupby-zones.test.mjs
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { ECK } from './lib.mjs';
import { derive, parseFixed, parseZdump, zoneEntry, zonesOf, UNTIL } from './derive-groupby-tzdata.mjs';
import { EXTRA_INSTANTS, EXTRA_ZONES, plainBuckets } from './gen-groupby-golden.mjs';

const read = (...parts) => JSON.parse(fs.readFileSync(path.join(ECK, ...parts), 'utf8'));
const ZONES = read('compat', 'group-by-zones.json');
const NAMES = read('compat', 'group-by-zone-names.json');
const TZDATA = read('compat', 'group-by-tzdata.json');
const GOLDEN = read('crates', 'crm-exec', 'tests', 'date_golden.json');
const RELEASE = fs.readFileSync(path.join(ECK, 'REFERENCE_VERSION'), 'utf8').trim();
const REC = path.join(ECK, 'contract', RELEASE, 'group-by', 'dates');

test('the zone spellings the reference was probed with agree with every recorded zone', () => {
  let seen = 0;
  for (const f of fs.readdirSync(REC).filter((n) => /^dates\.tz\./.test(n))) {
    const r = JSON.parse(fs.readFileSync(path.join(REC, f), 'utf8'));
    const m = String(r.request.query).match(/timeZone:"([^"]*)"/);
    if (!m) continue;
    const error = r.response.body?.errors?.[0];
    if (error?.extensions?.subCode === 'INVALID_TIMEZONE') assert.ok(ZONES.refused.includes(m[1]), `${m[1]} was refused by the reference`);
    else if (!error) assert.ok(ZONES.accepted.includes(m[1]), `${m[1]} was accepted by the reference`);
    else continue;
    seen += 1;
  }
  assert.ok(seen >= 12, `${seen} recorded zones`);
});

test('the zone file is consistent with the reference\'s own list of names (twenty-shared)', () => {
  const accepted = new Set(ZONES.accepted);
  const listed = new Set(NAMES.names);
  assert.equal(ZONES.accepted.length, accepted.size);
  assert.equal(ZONES.unstable, undefined, 'the unstable list is retired (stage 3b)');
  for (const n of ZONES.refused) assert.ok(!accepted.has(n), `${n} is in both lists`);
  // what the probe saw accepted is in the reference's list; what it saw refused is not
  for (const n of ZONES.accepted) assert.ok(listed.has(n), `${n} was accepted by the reference and is not in its list`);
  for (const n of ZONES.refused) assert.ok(!listed.has(n), `${n} was refused by the reference and is in its list`);
});

test('the refusals of the data file are what the recordings give', () => {
  execFileSync(process.execPath, [path.join(ECK, 'corpus', 'tools', 'derive-groupby-rules.mjs'), '--check'], { stdio: 'pipe', env: { ...process.env, ECK_CONTRACT_VERSION: RELEASE } });
});

// ---- stage 3b: the tzdata of the reference's database ------------------------------------------------------------------------------

test('the tzdata file is the data of the reference\'s database for every name of its list', () => {
  assert.equal(TZDATA.tzdata, '2026f');
  assert.match(TZDATA.image, /postgres:16/);
  const known = new Set(Object.keys(TZDATA.zones));
  const out = new Set([...TZDATA.unknown, ...TZDATA.notModelled]);
  for (const zone of zonesOf(NAMES)) assert.ok(known.has(zone) !== out.has(zone), `${zone} is served or not served, not both and not neither`);
  assert.equal(known.size + out.size, zonesOf(NAMES).length);
  // names the database does not know (no tzdata-legacy), by name
  for (const name of ['Japan', 'Cuba', 'GB', 'Universal']) assert.ok(TZDATA.unknown.includes(name), name);
  // the alias map decides what Z is: US/Alaska is served because America/Anchorage is a zone the database knows
  assert.equal(NAMES.aliases['US/Alaska'], 'America/Anchorage');
  assert.ok(TZDATA.zones['America/Anchorage']);
  for (const [zone, [initial, t]] of Object.entries(TZDATA.zones)) {
    assert.ok(Number.isInteger(initial) && Math.abs(initial) <= 16 * 3600, zone);
    assert.equal(t.length % 2, 0, zone);
    for (let i = 0; i < t.length; i += 2) {
      assert.ok(t[i] > 0 && t[i] < UNTIL, `${zone} ${t[i]}`);
      if (i > 0) assert.ok(t[i] > t[i - 2], `${zone} out of order`);
      const before = i === 0 ? initial : t[i - 1];
      assert.notEqual(t[i + 1], before, `${zone} ${t[i]}: no change of offset`);
    }
  }
  // spot checks the supervisor's probe fixed: Mexico abolished its daylight saving time in 2022 (2026f knows it), Berlin has two changes a year
  assert.deepEqual(TZDATA.zones['America/Mexico_City'][1].filter((_, i) => i % 2 === 0 && _ > Date.UTC(2023, 0, 1) / 1000), []);
  assert.equal(TZDATA.zones['Europe/Berlin'][1].filter((_, i) => i % 2 === 0 && _ >= Date.UTC(2026, 0, 1) / 1000 && _ < Date.UTC(2027, 0, 1) / 1000).length, 2);
});

test('the derivation reads zdump the way the file was made', () => {
  const lines = [
    'Z/Test  Thu Jan  1 00:00:00 -2147481748 UT = Thu Jan  1 00:16:08 -2147481748 LMT isdst=0 gmtoff=3600',
    'Z/Test  Sun Mar 29 00:59:59 2037 UT = Sun Mar 29 01:59:59 2037 CET isdst=0 gmtoff=3600',
    'Z/Test  Sun Mar 29 01:00:00 2037 UT = Sun Mar 29 03:00:00 2037 CEST isdst=1 gmtoff=7200',
    'Z/Test  Wed Dec 31 23:59:59 2147485547 UT = Wed Dec 31 23:59:59 2147485547 CEST isdst=0 gmtoff=7200',
  ];
  const parsed = parseZdump(lines.join('\n'));
  assert.deepEqual(zoneEntry('Z/Test', parsed['Z/Test']), [3600, [Date.UTC(2037, 2, 29, 1) / 1000, 7200]]);
  assert.deepEqual(parseFixed('CET|3600\nCuba|unknown\n'), { CET: 3600, Cuba: null });
  // a zone without any transition is asked of the database; no answer is no zone
  assert.throws(() => derive({ zdump: lines.slice(0, 1).join('\n'), fixed: {}, names: { names: ['Z/Test'], aliases: {} }, version: 'x', image: 'y' }), /no transition and no answer/);
});

// ---- the golden data of the reference's own Postgres -----------------------------------------------------------------------------------

test('the golden file holds every zone of the tzdata file, every transition at the offsets asked, and what the calendar says where Postgres says nothing else', () => {
  assert.deepEqual(Object.keys(GOLDEN.zones).sort(), Object.keys(TZDATA.zones).sort());
  let instants = 0;
  for (const [zone, entry] of Object.entries(GOLDEN.zones)) {
    assert.equal(entry.t.length, entry.d.length, zone);
    instants += entry.t.length;
    const have = new Set(entry.t);
    const [initial, t] = TZDATA.zones[zone];
    for (let i = 0; i < t.length; i += 2) for (const d of [-10800, -3600, -1, 0, 1, 3600, 10800]) assert.ok(have.has(t[i] + d), `${zone}: the transition ${t[i]} at ${d}`);
    for (let i = 1; i < entry.t.length; i += 1) assert.ok(entry.t[i] > entry.t[i - 1], `${zone} out of order`);
    assert.ok(/^[abc]*$/.test(entry.d), zone);
    void initial;
  }
  assert.equal(instants, GOLDEN.instants);
  assert.ok(instants > 300000, `${instants} instants`);
  // every zone holds the instants of the executor's end-to-end test, and the zones it groups by hold their texts in full
  for (const e of EXTRA_INSTANTS.map((t) => Math.floor(Date.parse(t) / 1000))) for (const zone of Object.keys(GOLDEN.zones)) assert.ok(GOLDEN.zones[zone].t.includes(e), `${zone} ${e}`);
  assert.deepEqual(GOLDEN.extra.instants, EXTRA_INSTANTS);
  for (const zone of EXTRA_ZONES) assert.ok(GOLDEN.extra.zones[zone].every((row) => Array.isArray(row) && row.length === 5), zone);
  assert.deepEqual(plainBuckets('2026-12-01'), ['2026-12-01', '2026-11-30', '2026-12-01', '2026-10-01', '2026-01-01']);
  assert.deepEqual(plainBuckets('2027-01-01'), ['2027-01-01', '2026-12-28', '2027-01-01', '2027-01-01', '2027-01-01']);
});
