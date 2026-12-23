// Golden data for Q-054 (relative date filters) and the calendar core `tail_zoned.rs` it stands on.
//   node gen_dates.js                 -> tail-temporal-zoned.json, tail-temporal-period.json, tail-relative-date-filter.json,
//                                        tail-date-fns-local.json
//   node gen_dates.js --child <tz>    -> (internal) rows that depend on the system time zone, printed as JSON
const fs = require('fs');
const os = require('os');
const path = require('path');
const { spawnSync } = require('child_process');
const { rng, row, writeGolden, enc, U, CH } = require('./lib.js');
const T = U.Temporal;
const tzdata = require('../../../crates/crm-port/data/tail_tz.json');

const ZONES = ['UTC', 'Europe/Paris', 'Europe/Berlin', 'America/New_York', 'America/Los_Angeles', 'Asia/Kolkata', 'Asia/Kathmandu', 'Australia/Lord_Howe', 'Pacific/Apia', 'America/Sao_Paulo', 'Asia/Beirut', 'America/Havana', 'America/Santiago', 'Africa/Cairo', 'Pacific/Kiritimati', 'Asia/Tehran', 'Europe/London', 'Australia/Sydney', 'Europe/Moscow', 'America/St_Johns', 'Atlantic/Azores', 'Africa/Monrovia', 'America/Caracas', 'Pacific/Chatham', 'Asia/Tokyo', 'Europe/Kyiv', 'US/Eastern', 'europe/paris', '+05:30', '-08:00', '+00:00', '+0100', '-03'];
const zoneKey = (tz) => Object.keys(tzdata.zones).find((k) => k.toLowerCase() === tz.toLowerCase()) || Object.keys(tzdata.links).find((k) => k.toLowerCase() === tz.toLowerCase());
for (const z of ZONES) { if (!/^[+-]/.test(z) && !zoneKey(z)) throw new Error('zone not in data: ' + z); }
const UNITS = ['SECOND', 'MINUTE', 'HOUR', 'DAY', 'WEEK', 'MONTH', 'QUARTER', 'YEAR'];
const FDOW = [undefined, null, 'MONDAY', 'SUNDAY', 'SATURDAY'];
const AMOUNTS = [0, 1, 1, 2, 3, 5, 7, 12, 30, -1, -3, 100, 400];
const MS_1980 = Date.UTC(1980, 0, 1), MS_2060 = Date.UTC(2060, 0, 1);

const zdt = (ns, tz) => new T.ZonedDateTime(BigInt(ns), tz);
const transitionsOf = (tz) => {
  const k = zoneKey(tz);
  if (!k) return [];
  const z = tzdata.zones[k] || tzdata.zones[tzdata.links[k]];
  return z ? z.t.filter((_, i) => i % 2 === 0) : [];
};

// instants (epoch ns as BigInt) for one zone: random, plus a ring around transitions between 2000 and 2040
function instants(r, tz, nRandom, nTransitions) {
  const out = [];
  for (let i = 0; i < nRandom; i++) {
    const ms = MS_1980 + r.int(MS_2060 - MS_1980);
    out.push(BigInt(ms) * 1000000n + (r.int(4) === 0 ? BigInt(r.int(1000000)) : 0n));
  }
  const ts = transitionsOf(tz).filter((s) => s > Date.UTC(2000, 0, 1) / 1000 && s < Date.UTC(2040, 0, 1) / 1000);
  for (let k = 0; k < nTransitions && ts.length; k++) {
    const s = ts[r.int(ts.length)];
    for (const d of [-86400, -3601, -3600, -1, 0, 1, 1799, 3599, 3600, 86400]) out.push(BigInt(s + d) * 1000000000n + (r.int(3) === 0 ? 999999999n : 0n));
  }
  return out;
}

function zdtNow(id, ms) {
  const real = Date.now;
  Date.now = () => ms;
  try { return T.Now.zonedDateTimeISO(id); } finally { Date.now = real; }
}

function zonedRows() {
  const r = rng('tail-temporal-zoned');
  const rows = [];
  for (const tz of ZONES) {
    for (const ns of instants(r, tz, 18, 3)) {
      const s = ns.toString();
      const unit = r.pick(UNITS), amount = r.pick(AMOUNTS), unit2 = r.pick(UNITS), amount2 = r.pick(AMOUNTS);
      rows.push(row({ epochNs: s, tz, unit, amount }, () => U.addUnitToZonedDateTime(zdt(s, tz), unit, amount).toString(), { function: 'add' }));
      rows.push(row({ epochNs: s, tz, unit: unit2, amount: amount2 }, () => U.subUnitFromZonedDateTime(zdt(s, tz), unit2, amount2).toString(), { function: 'subtract' }));
      rows.push(row({ epochNs: s, tz }, () => zdt(s, tz).round({ smallestUnit: 'second' }).toString(), { function: 'round' }));
      rows.push(row({ epochNs: s, tz }, () => zdt(s, tz).toString(), { function: 'toString' }));
    }
  }
  // systematic: every unit x amounts on a few instants in DST zones
  for (const tz of ['Europe/Paris', 'America/New_York', 'Australia/Lord_Howe', 'America/Sao_Paulo', 'UTC']) {
    for (const iso of ['2024-01-31T12:00:00', '2024-02-29T23:59:59', '2024-03-31T01:30:00', '2024-10-27T02:30:00', '2024-12-31T00:00:00', '2023-03-12T01:59:59', '2023-11-05T01:30:00']) {
      const base = T.ZonedDateTime.from(iso + '[' + tz + ']');
      const s = base.epochNanoseconds.toString();
      for (const unit of UNITS) {
        for (const amount of [1, 2, 3, 13]) {
          rows.push(row({ epochNs: s, tz, unit, amount }, () => U.addUnitToZonedDateTime(zdt(s, tz), unit, amount).toString(), { function: 'add' }));
          rows.push(row({ epochNs: s, tz, unit, amount }, () => U.subUnitFromZonedDateTime(zdt(s, tz), unit, amount).toString(), { function: 'subtract' }));
        }
      }
    }
  }
  // out-of-bounds and far results
  const inWindow = (text) => {
    const m = /^(-|\+)?(\d+)-/.exec(text);
    const y = Number(m[2]) * (m[1] === '-' ? -1 : 1);
    return y >= 1971 && y <= 2099;
  };
  for (const tz of ['UTC', '+01:00', 'Europe/Paris']) {
    const ss = (BigInt(Date.UTC(2024, 2, 15, 12)) * 1000000n).toString();
    for (const unit of UNITS) {
      for (const amount of [100000, 1000000, 1000000000, 4294967296, 1e12, 1e15, 9007199254740991, -100000, -9007199254740991]) {
        for (const [fn, f] of [['add', U.addUnitToZonedDateTime], ['subtract', U.subUnitFromZonedDateTime]]) {
          const rw = row({ epochNs: ss, tz, unit, amount }, () => f(zdt(ss, tz), unit, amount).toString(), { function: fn });
          if (tz === 'Europe/Paris' && typeof rw.output === 'string' && !inWindow(rw.output)) {
            rw.optional = true;
            rw.why = 'result outside the time-zone data window (1970-2100) of a named zone: crm-port answers with an error instead of guessing';
          }
          rows.push(rw);
        }
      }
    }
  }
  // any named-zone row whose result is outside the zone-data window cannot be matched: optional
  for (const rw of rows) {
    if (!rw.optional && typeof rw.output === 'string' && ['add', 'subtract'].includes(rw.function) && !/^[+-]|^UTC$|^Etc/.test(rw.input.tz) && !inWindow(rw.output)) {
      rw.optional = true;
      rw.why = 'result outside the time-zone data window (1970-2100) of a named zone: crm-port answers with an error instead of guessing';
    }
  }
  // fractional / non-finite amounts: the polyfill throws
  for (const amount of [1.5, -0.5, NaN, Infinity]) {
    for (const unit of ['DAY', 'MONTH', 'SECOND']) {
      const s = '1710504000000000000';
      rows.push(row({ epochNs: s, tz: 'UTC', unit, amount }, () => U.addUnitToZonedDateTime(zdt(s, 'UTC'), unit, amount).toString(), { function: 'add', optional: true, why: 'non-integer amounts are outside the contract of the port (amount is a positive integer by the schema); the polyfill throws RangeError' }));
    }
  }
  // zone ids
  const ids = ['Europe/Paris', 'europe/paris', 'EUROPE/PARIS', 'Foo/Bar', '', ' ', '+01:00', '+0100', '+01', '-0530', '+24:00', '+23:59', '-23:59', '+00:60', 'UTC', 'utc', 'Utc', 'GMT', 'gmt', 'Etc/UTC', 'Etc/GMT', 'Asia/Calcutta', 'Asia/Kolkata', 'US/Eastern', 'EST5EDT', 'CET', 'Europe/Kyiv', 'Europe/Kiev', 'Z', '+1', 'UTC+1', '2026', 'Europe/Paris ', ' Europe/Paris', 'America/Argentina/Buenos_Aires', 'America/Indiana/Indianapolis', 'Etc/GMT+5', 'Etc/GMT-14', 'Australia/Lord_Howe', 'Asia/Kathmandu', 'Asia/Katmandu', 'Africa/Asmara', 'Africa/Asmera', 'Pacific/Kanton', 'Pacific/Enderbury'];
  for (const id of ids) {
    for (const ms of [1700000000123, Date.UTC(2026, 6, 1), Date.UTC(1971, 0, 1)]) {
      rows.push(row({ id, nowMs: ms }, () => zdtNow(id, ms).toString(), { function: 'zonedDateTimeISO' }));
    }
  }
  // ISO strings
  for (const tz of ['Europe/Paris', 'UTC', 'America/New_York', 'Australia/Lord_Howe', '+05:30']) {
    for (const local of ['2026-01-14T12:34:56', '2024-03-15T12:00:00', '2026-03-29T02:30:00', '2026-10-25T02:30:00', '2026-10-25T02:30:00.5', '2026-03-29T00:00:00', '2024-02-29T23:59:59.999999999', '2026-04-05T02:15:00', '2026-10-04T02:15:00', '2026-02-30T00:00:00', '2026-13-01T00:00:00', '2026-01-14T24:00:00', '2026-01-14T12:34']) {
      const text = local + '[' + tz + ']';
      rows.push(row({ text }, () => T.ZonedDateTime.from(text).toString(), { function: 'fromIso' }));
    }
  }
  return rows;
}

function periodRows() {
  const r = rng('tail-temporal-period');
  const rows = [];
  for (const tz of ZONES) {
    for (const ns of instants(r, tz, 14, 3)) {
      const s = ns.toString();
      for (let k = 0; k < 2; k++) {
        const unit = r.pick(UNITS), fd = r.pick(FDOW);
        rows.push(row({ epochNs: s, tz, unit, firstDayOfTheWeek: fd }, () => U.getPeriodStart(zdt(s, tz), unit, fd).toString(), { function: 'getPeriodStart' }));
        rows.push(row({ epochNs: s, tz, unit, firstDayOfTheWeek: fd }, () => U.getNextPeriodStart(zdt(s, tz), unit, fd).toString(), { function: 'getNextPeriodStart' }));
      }
    }
  }
  // every unit and first day on fixed instants (week boundaries, quarter ends, leap day, DST days)
  for (const tz of ['Europe/Paris', 'America/New_York', 'UTC', 'America/Sao_Paulo', 'Asia/Beirut']) {
    for (const iso of ['2024-02-29T23:59:59', '2024-03-31T00:30:00', '2024-03-10T12:00:00', '2024-10-27T12:00:00', '2026-01-14T12:34:56', '2026-12-31T23:59:59', '2024-09-08T00:00:00', '2024-11-03T12:00:00', '2018-11-04T12:00:00', '2022-03-27T12:00:00']) {
      const s = T.ZonedDateTime.from(iso + '[' + tz + ']').epochNanoseconds.toString();
      for (const unit of UNITS) {
        for (const fd of FDOW) {
          rows.push(row({ epochNs: s, tz, unit, firstDayOfTheWeek: fd }, () => U.getPeriodStart(zdt(s, tz), unit, fd).toString(), { function: 'getPeriodStart' }));
          rows.push(row({ epochNs: s, tz, unit, firstDayOfTheWeek: fd }, () => U.getNextPeriodStart(zdt(s, tz), unit, fd).toString(), { function: 'getNextPeriodStart' }));
        }
      }
    }
  }
  return rows;
}

// ---- date-fns on JS Dates in the process's local zone (the deprecated addUnitToDateTime / subUnitFromDateTime) -------
function dateFnsRows() {
  const r = rng('tail-date-fns-local');
  const rows = [];
  const locals = ['UTC', 'Europe/Paris', 'America/New_York', 'Australia/Lord_Howe', 'America/Sao_Paulo', 'Pacific/Apia', 'Asia/Kolkata'];
  for (const localTz of locals) {
    process.env.TZ = localTz;
    const ms = [];
    for (let i = 0; i < 40; i++) ms.push(Date.UTC(1990, 0, 1) + r.int(Date.UTC(2020, 0, 1) - Date.UTC(1990, 0, 1)));
    for (const s of transitionsOf(localTz).filter((x) => x > Date.UTC(2000, 0, 1) / 1000 && x < Date.UTC(2020, 0, 1) / 1000).slice(0, 8)) {
      for (const d of [-86400, -3600, -1, 0, 1, 3600, 86400]) ms.push((s + d) * 1000);
    }
    ms.push(Date.UTC(2024, 0, 31, 12), Date.UTC(2024, 1, 29, 12), Date.UTC(2024, 2, 15, 12));
    for (const t of ms) {
      const unit = r.pick(UNITS), amount = r.pick([0, 1, 1, 2, 3, 7, 12, -1, -5, -12]);
      rows.push(row({ epochMs: t, amount, unit, localTz }, () => U.addUnitToDateTime(new Date(t), amount, unit), { function: 'addUnitToDateTime' }));
      rows.push(row({ epochMs: t, amount, unit, localTz }, () => U.subUnitFromDateTime(new Date(t), amount, unit), { function: 'subUnitFromDateTime' }));
    }
  }
  return rows;
}

// ---- the relative-date filter functions -------------------------------------------------------------------------
function relativeFilterRows() {
  const r = rng('tail-relative-filter');
  const rows = [];
  const dirs = ['NEXT', 'PAST', 'THIS'];
  const tzs = ['UTC', 'Europe/Paris', 'America/New_York', 'Asia/Kolkata', 'Pacific/Apia', 'Australia/Lord_Howe', 'America/Sao_Paulo', '+05:30'];
  const refs = [];
  for (const tz of tzs) for (const ns of instants(r, tz, 6, 1)) refs.push({ tz, ns: ns.toString() });
  for (const tz of tzs) {
    for (const iso of ['2024-03-15T12:00:00', '2024-12-31T23:59:59', '2024-01-01T00:00:00', '2024-02-29T12:00:00', '2024-05-31T12:00:00']) {
      refs.push({ tz, ns: T.ZonedDateTime.from(iso + '[' + tz + ']').epochNanoseconds.toString() });
    }
  }
  for (const ref of refs) {
    for (let k = 0; k < 4; k++) {
      const filter = { direction: r.pick(dirs), amount: r.pick([1, 1, 2, 3, 7, 12, 30, 0, -2, null, undefined]), unit: r.pick(UNITS) };
      if (r.int(2)) filter.timezone = r.pick([ref.tz, null, 'Other/Zone', '']);
      if (r.int(2)) filter.firstDayOfTheWeek = r.pick(['MONDAY', 'SUNDAY', 'SATURDAY', null]);
      const input = { filter, epochNs: ref.ns, tz: ref.tz };
      rows.push(row(input, () => U.resolveRelativeDateFilter(filter, zdt(ref.ns, ref.tz)), { function: 'resolveRelativeDateFilter' }));
      rows.push(row(input, () => { const x = U.resolveRelativeDateTimeFilter(filter, zdt(ref.ns, ref.tz)); return { ...x, start: x.start.toString(), end: x.end.toString() }; }, { function: 'resolveRelativeDateTimeFilter' }));
    }
  }
  return rows;
}

function stringifiedRows(defaultTz) {
  // run in a child whose system zone is defaultTz
  const r = rng('tail-relative-stringified-' + defaultTz);
  const rows = [];
  const dirs = ['THIS', 'PAST', 'NEXT'];
  const amounts = ['1', '7', '30', '0', '00', '012', '', '99999999999999999999', '9007199254740991', '9007199254740992', '9007199254740993', '1000000', '2', '3', '12'];
  const suffixes = ['', ';;UTC;;', ';;Europe/Paris;;', ';;America/New_York;;MONDAY;;', ';;;;SUNDAY;;', ';;Foo/Bar;;', ';;;;', ';;+05:30;;SATURDAY;;', 'MONDAY;;', ';;Asia/Kolkata;;FRIDAY;;', ';;Pacific/Apia;;SUNDAY;;', ';;;;MONDAY', ';;Europe/Paris', ';;UTC;;;;', ';;a;b;;', ';;' + CH.LF + ';;', ';;Europe/Paris;;MONDAY;;trailing', ';;Australia/Lord_Howe;;', ';;America/Sao_Paulo;;SATURDAY;;'];
  const prefixes = ['', 'x', ' ', CH.LF];
  const tails = ['', 'x', ' ', CH.LF + 'PAST_1_DAY'];
  const specials = ['', 'INVALID', 'PAST_7_DAY', 'NEXT_3_MONTH', 'PAST_24_HOUR', 'THIS_1_WEEK;;UTC;;MONDAY;;', 'PAST_1_QUARTER', 'THIS_1_YEAR', 'next_3_month', 'NEXT_3_MONTHS', 'NEXT_3_DAYS', 'PAST__DAY', 'THIS_DAY', 'THIS_1_', 'PAST_1_SECOND', 'PAST_30_MINUTE', 'NEXT_1_HOUR', 'THIS_1_MINUTE', 'THIS_1_SECOND'];
  const nows = [1700000000123, Date.UTC(2024, 2, 15, 12), Date.UTC(2024, 11, 31, 23, 59, 59, 999), Date.UTC(2026, 2, 29, 0, 30), Date.UTC(2026, 9, 25, 0, 59, 59, 600), Date.UTC(2023, 10, 5, 5, 59, 59, 700), Date.UTC(2024, 0, 1, 0, 0, 0, 499), Date.UTC(2024, 0, 1, 0, 0, 0, 500)];
  const values = [...specials];
  for (const d of dirs) for (const u of UNITS) values.push(`${d}_${r.pick(['1', '2', '7', '30', '12'])}_${u}`);
  for (let i = 0; i < 260; i++) values.push(r.pick(prefixes) + r.pick(dirs) + '_' + r.pick(amounts) + '_' + r.pick(UNITS) + r.pick(suffixes) + r.pick(tails));
  const withNow = (ms, fn) => { const real = Date.now; Date.now = () => ms; try { return fn(); } finally { Date.now = real; } };
  for (const value of values) {
    const nowMs = r.pick(nows.concat([MS_1980 + r.int(MS_2060 - MS_1980)]));
    const input = { value, nowMs, defaultTz };
    rows.push(row(input, () => withNow(nowMs, () => U.resolveRelativeDateFilterStringified(value)), { function: 'resolveRelativeDateFilterStringified', defaultTz }));
    rows.push(row(input, () => withNow(nowMs, () => { const x = U.resolveRelativeDateTimeFilterStringified(value); return x === null ? null : { ...x, start: x.start.toString(), end: x.end.toString() }; }), { function: 'resolveRelativeDateTimeFilterStringified', defaultTz }));
    rows.push(row({ value }, () => { const x = U.relativeDateFilterStringifiedSchema.safeParse(value); return x.success ? { success: true, data: x.data } : { success: false, issues: x.error.issues.map((i) => i.message) }; }, { function: 'relativeDateFilterStringifiedSchema' }));
  }
  for (const value of [null, undefined]) {
    for (const fn of ['resolveRelativeDateFilterStringified', 'resolveRelativeDateTimeFilterStringified']) {
      rows.push(row({ value, nowMs: nows[0], defaultTz }, () => withNow(nows[0], () => U[fn](value)), { function: fn, defaultTz }));
    }
  }
  // resolveDateFilter / resolveDateTimeFilter
  for (const operand of ['IS_RELATIVE', 'IS_AFTER', 'IS', 'IS_BEFORE']) {
    for (const value of ['', '2024-03-15', '2024-03-15T10:00:00Z', 'PAST_7_DAY', 'THIS_1_MONTH;;Europe/Paris;;', 'NEXT_2_WEEK;;;;SUNDAY;;', 'junk', 'PAST_1_HOUR', 'PAST_1_SECOND;;Asia/Kolkata;;']) {
      const nowMs = nows[1];
      const input = { value, operand, nowMs, defaultTz };
      rows.push(row(input, () => withNow(nowMs, () => U.resolveDateFilter({ value, operand })), { function: 'resolveDateFilter', defaultTz }));
      rows.push(row(input, () => withNow(nowMs, () => { const x = U.resolveDateTimeFilter({ value, operand }); return x && typeof x === 'object' ? { ...x, start: x.start.toString(), end: x.end.toString() } : x; }), { function: 'resolveDateTimeFilter', defaultTz }));
    }
  }
  return rows;
}

if (process.argv[2] === '--child') {
  process.env.TZ = process.argv[3];
  // the polyfill reads the system zone once: make sure this child really runs in it
  const sys = T.Now.zonedDateTimeISO().timeZoneId;
  if (sys !== process.argv[3]) throw new Error('child zone ' + sys + ' != ' + process.argv[3]);
  fs.writeFileSync(process.argv[4], JSON.stringify(stringifiedRows(process.argv[3])));
  process.exit(0);
}

writeGolden('tail-temporal-zoned', { source: 'temporal-polyfill 0.3.0 (ZonedDateTime) through packages/twenty-shared/src/utils/filter/dates/utils/{addUnitToZonedDateTime,subUnitFromZonedDateTime}.ts', function: 'add | subtract | round | toString | zonedDateTimeISO | fromIso', extra: { notes: 'input.epochNs is a decimal string of epoch nanoseconds; tz an IANA name, alias or fixed offset. add/subtract = addUnitToZonedDateTime / subUnitFromZonedDateTime(zdt, unit, amount); round = round({smallestUnit:"second"}); zonedDateTimeISO = Temporal.Now.zonedDateTimeISO(id) with Date.now() = nowMs; fromIso = Temporal.ZonedDateTime.from(text). Outputs are toString() texts. Time-zone data: crates/crm-port/data/tail_tz.json (window 1970-2100). Library versions: see tail-tools/README.md' } }, zonedRows());
writeGolden('tail-temporal-period', { source: 'packages/twenty-shared/src/utils/filter/dates/utils/{getPeriodStart,getNextPeriodStart}.ts', function: 'getPeriodStart | getNextPeriodStart', extra: { notes: 'input.firstDayOfTheWeek: tagged undefined = absent; null allowed; output = toString() of the returned ZonedDateTime' } }, periodRows());
writeGolden('tail-date-fns-local', { source: 'packages/twenty-shared/src/utils/filter/dates/utils/{addUnitToDateTime,subUnitFromDateTime}.ts (date-fns 3.6.0; upstream locks 4.4.0, not installed)', function: 'addUnitToDateTime | subUnitFromDateTime', extra: { notes: 'date-fns works in the process local zone: input.localTz is the zone the Date methods ran in (process.env.TZ). Output is the resulting Date as {$js:"Date"}. Amounts are integers.' } }, dateFnsRows());
const all = relativeFilterRows();
for (const tz of ['UTC', 'Europe/Berlin', 'America/New_York', 'Pacific/Auckland']) {
  // a file, not the pipe: `process.exit` cuts a long write to a pipe on Linux
  const childOut = path.join(os.tmpdir(), `dates-${process.pid}.json`);
  const res = spawnSync(process.execPath, [__filename, '--child', tz, childOut], { env: { ...process.env, UPSTREAM_CJS: process.env.UPSTREAM_CJS }, maxBuffer: 1 << 28 });
  if (res.status !== 0) throw new Error('child failed: ' + res.stderr.toString());
  all.push(...JSON.parse(fs.readFileSync(childOut, 'utf8')));
}
// rows whose result lies outside the zone-data window of a named zone (1970-2100) cannot be matched: optional
{
  const yearOf = (t) => { const m = /^([-+])?([0-9]+)-/.exec(t); return Number(m[2]) * (m[1] === '-' ? -1 : 1); };
  const named = (z) => typeof z === 'string' && !/^[+-]/.test(z) && !/^UTC$|^Etc/.test(z);
  for (const rw of all) {
    const o = rw.output;
    if (!o || typeof o !== 'object' || typeof o.start !== 'string') continue;
    const zone = rw.input.filter && rw.input.filter.timezone ? rw.input.filter.timezone : (typeof rw.input.value === 'string' && /;;([^;]*);;/.test(rw.input.value) ? /;;([^;]*);;/.exec(rw.input.value)[1] : null);
    const effective = rw.input.tz || zone || rw.input.defaultTz;
    const far = [o.start, o.end].some((t) => { const y = yearOf(t); return y < 1971 || y > 2099; });
    if (far && (named(effective) || named(zone))) { rw.optional = true; rw.why = 'result outside the time-zone data window (1970-2100) of a named zone: crm-port answers with an error instead of guessing'; }
  }
}
writeGolden('tail-relative-date-filter', { source: 'packages/twenty-shared/src/utils/filter/dates/utils/{resolveRelativeDateFilter,resolveRelativeDateTimeFilter,resolveRelativeDateFilterStringified,resolveRelativeDateTimeFilterStringified,resolveDateFilter,resolveDateTimeFilter,relativeDateFilterStringifiedSchema}.ts', function: 'see row.function', extra: { notes: 'resolveRelative*Filter: input {filter, epochNs, tz} (the reference zoned date-time). *Stringified / resolveDate*Filter: input {value, nowMs, defaultTz} - Temporal.Now returned nowMs in the zone named by the filter, or defaultTz (the process zone) when it names none. DateTime variants return start/end as toString() texts. relativeDateFilterStringifiedSchema: {success:true,data} | {success:false,issues:[message]}. Rows of the same function with different defaultTz differ only in the zone-less case. zod 4.1.11 was used (upstream locks 4.6.7, not installed); only success/failure and the custom issue text are relied on.' } }, all);
