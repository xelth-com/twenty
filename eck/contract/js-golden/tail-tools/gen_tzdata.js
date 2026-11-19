// Time-zone offset table for crm-port's tail_zoned.rs, read out of the REAL temporal-polyfill (which gets its offsets from
// Node's Intl/ICU). Not a golden file: it is data the Rust calendar code runs on; the golden files then prove that the
// Rust arithmetic over this table equals the polyfill's. Output: eck/crates/crm-port/data/tail_tz.json
// Method: sample the offset every 2 days over [FROM, TO); where it differs between two samples, bisect to the second.
const fs = require('fs');
const path = require('path');
const U = require(process.env.UPSTREAM_CJS || './upstream.cjs');
const T = U.Temporal;
const FROM = Date.UTC(1970, 0, 1) / 1000;
const TO = Date.UTC(2100, 0, 1) / 1000;
const STEP = 2 * 86400;
const off = (tz, s) => T.Instant.fromEpochMilliseconds(s * 1000).toZonedDateTimeISO(tz).offsetNanoseconds / 1e9;

function transitionsOf(tz) {
  const t = [];
  let prev = off(tz, FROM);
  const initial = prev;
  for (let s = FROM + STEP; s <= TO; s += STEP) {
    const o = off(tz, s);
    if (o !== prev) {
      let lo = s - STEP, hi = s; // offset(lo) = prev, offset(hi) = o
      while (hi - lo > 1) {
        const mid = Math.floor((lo + hi) / 2);
        if (off(tz, mid) === prev) lo = mid; else hi = mid;
      }
      t.push(hi, o);
      prev = o;
    }
  }
  return { initial, t };
}

const zones = new Set(Intl.supportedValuesOf('timeZone'));
['UTC', 'Etc/UTC', 'Etc/GMT', 'GMT'].forEach((z) => zones.add(z));
const dest = path.join(__dirname, '..', '..', '..', 'crates', 'crm-port', 'data', 'tail_tz.json');
const out = { zones: {}, links: {} };
const LINKS_ONLY = process.env.LINKS_ONLY === '1'; // reuse the zones already in the file (the zone scan takes minutes)
let n = 0;
if (LINKS_ONLY) { out.zones = JSON.parse(fs.readFileSync(dest, 'utf8')).zones; }
for (const z of LINKS_ONLY ? [] : [...zones].sort()) {
  out.zones[z] = transitionsOf(z);
  n += out.zones[z].t.length / 2;
}
// legacy and newer IANA names: an alias when ICU resolves it to a zone we have
const candidates = ['Asia/Kolkata', 'Europe/Kyiv', 'Asia/Ho_Chi_Minh', 'America/Nuuk', 'Pacific/Kanton', 'Asia/Yangon', 'Atlantic/Faroe', 'Asia/Kathmandu', 'America/Argentina/Buenos_Aires', 'America/Indiana/Indianapolis', 'US/Eastern', 'US/Pacific', 'US/Central', 'US/Mountain', 'Europe/Belfast', 'Asia/Saigon', 'Asia/Rangoon', 'Asia/Calcutta', 'Europe/Kiev', 'Asia/Katmandu', 'Pacific/Truk', 'Pacific/Ponape', 'Africa/Asmara', 'America/Buenos_Aires', 'Australia/ACT', 'Australia/NSW', 'Canada/Eastern', 'Canada/Pacific', 'Etc/Greenwich', 'Etc/UCT', 'UCT', 'Zulu', 'Universal', 'Greenwich', 'Japan', 'Singapore', 'Turkey', 'Israel', 'Egypt', 'Iran', 'EST5EDT', 'CST6CDT', 'MST7MDT', 'PST8PDT', 'EST', 'MST', 'HST', 'CET', 'EET', 'MET', 'WET', 'Hongkong', 'PRC', 'ROC', 'ROK', 'Poland', 'Portugal', 'Eire', 'GB', 'NZ', 'Cuba', 'Jamaica', 'Navajo', 'Libya', 'Iceland'];
for (let i = 0; i <= 14; i++) { if (i <= 12) candidates.push('Etc/GMT+' + i); candidates.push('Etc/GMT-' + i); }
candidates.push('Etc/GMT0', 'Etc/Zulu', 'Etc/Universal');
for (const c of candidates) {
  if (zones.has(c)) continue;
  try {
    const r = new Intl.DateTimeFormat('en', { timeZone: c }).resolvedOptions().timeZone;
    T.Now.zonedDateTimeISO(c); // the polyfill must accept it too
    if (zones.has(r)) out.links[c] = r; // alias keeps the case it is written in: the polyfill prints the name as given
    else out.zones[c] = transitionsOf(c); // ICU keeps it as its own zone
  } catch (e) { /* not a zone for this ICU */ }
}
fs.mkdirSync(path.dirname(dest), { recursive: true });
const doc = { source: 'temporal-polyfill 0.3.0 offsets (Node Intl/ICU) at node ' + process.version + ' (ICU ' + process.versions.icu + ', tz ' + process.versions.tz + ')', from: FROM, to: TO, zones: out.zones, links: out.links };
fs.writeFileSync(dest, JSON.stringify(doc) + '\n');
console.log(Object.keys(out.zones).length, 'zones', Object.keys(out.links).length, 'links', n, 'transitions', (fs.statSync(dest).size / 1024).toFixed(0) + ' KB', 'ICU', process.versions.icu, 'tz', process.versions.tz);
