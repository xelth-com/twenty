// Golden rows for Q-021 validate_date_fields. Upstream's real code (date-fns 4.4.0 `parse`, temporal-polyfill 0.3.0,
// twenty-shared parseToInstantOrThrow, the three validators) run under node on generated inputs.
//   node gen_part2_dates.js        (needs tools/upstream_part2.cjs: PIN_MODULES=... node build_part2.js)
// Files written: ../validate-date-fields.json, ../date-fns-parse-formats.json, ../temporal-iso-parse.json
// Time zone: date-fns builds local dates; validity must not depend on it. The data was produced under the machine's
// zone (Europe/Berlin) and re-produced under TZ=UTC and TZ=America/Sao_Paulo with identical output (see README note).
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const lib = require('./lib.js');
const { rng, row, writeGolden, CH } = lib;
const U = require('./upstream_part2.cjs');
const { CR, LF, TAB, NUL } = CH;

const r = rng('part2-dates');
const pick = r.pick;
const C = (n) => String.fromCharCode(n);

// ---- helpers: tagged Date inputs (Invalid Date has iso: null, see the notes of the file)
const dateTag = (iso) => ({ $js: 'Date', iso });
const realDate = (t) => (t.iso === null ? new Date(NaN) : new Date(t.iso));

// ---- string pools ------------------------------------------------------------------------------------------
const years = ['2024', '2023', '1999', '2000', '1900', '2100', '0001', '0010', '0000', '1970', '9999', '0099', '24', '99', '2', '123', '12345', '99999', '00001', '+2024', '-2024', ' 2024', '2024 ', '٢٠٢٤', '２０２４'];
const monthNums = ['01', '1', '12', '13', '0', '00', '09', '9', '10', '2', '02', '99', '100', '001', '+1', '-1', 'x', ''];
const monthShort = ['Jan', 'jan', 'JAN', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec', 'Sept', 'Ja', 'J', 'F', 'M', 'A', 'S', 'O', 'N', 'D', 'Foo', 'Janu', 'Jan.', 'jAn', 'Mär', 'Janv', 'Ma', 'Mai', 'ſep'];
const monthLong = ['January', 'february', 'MARCH', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December', 'Janu', 'Decem', 'Sept', 'Jan', 'Febr', 'Septembre', 'Marc', 'Juni', 'Julyy', 'J', 'Foo'];
const days = ['15', '1', '01', '31', '32', '30', '29', '28', '0', '00', '3', '03', '10', '9', '100', '5th', '1st', '+1', '-1', '', 'x', '015', '39', '40'];
const hours = ['10', '00', '23', '24', '25', '9', '1', '', '99', '7', '010'];
const mins = ['30', '00', '59', '60', '5', '9', '', '99'];
const secs = ['00', '59', '60', '5', '', '61', '30'];
const millis = ['000', '123', '999', '1', '12', '1234', '', '12345678'];
const Xs = ['Z', '+02', '+0200', '-0530', '+02:00', '-05:30', '+0', '+2', '', 'z', '+99', '+2400', '+00:00', '-00', 'Z ', '+02:0', '+02:000'];
const xxxs = ['+02:00', '-05:30', 'Z', '+0200', '+02', '', '+99:99', 'z', '+00:00', '-00:00', '+2:00', '+02:3'];

// ---- instantiate a date-fns format string with random token values
const good = (arr, n) => (r.rnd() < 0.75 ? pick(arr.slice(0, n)) : pick(arr));
function instantiate(format) {
  let out = '';
  const re = /yyyy|MMMM|MMM|MM|dd|d|HH|mm|ss|SSS|XXX|xxx|X|x|'[^']*'|./g;
  let m;
  while ((m = re.exec(format))) {
    const t = m[0];
    if (t === 'yyyy') out += good(years, 4);
    else if (t === 'MM') out += good(monthNums, 3);
    else if (t === 'MMM') out += good(monthShort, 14);
    else if (t === 'MMMM') out += good(monthLong, 12);
    else if (t === 'dd' || t === 'd') out += good(days, 4);
    else if (t === 'HH') out += good(hours, 3);
    else if (t === 'mm') out += good(mins, 3);
    else if (t === 'ss') out += good(secs, 2);
    else if (t === 'SSS') out += good(millis, 2);
    else if (t === 'X') out += good(Xs, 5);
    else if (t === 'xxx') out += good(xxxs, 3);
    else if (t[0] === "'") out += t.slice(1, -1);
    else out += t;
  }
  return out;
}
function mutate(s) {
  const kind = r.int(11);
  if (s.length === 0) return s;
  const i = r.int(s.length);
  switch (kind) {
    case 0: return s.slice(0, i) + s.slice(i + 1);
    case 1: return s.slice(0, i) + s[i] + s.slice(i);
    case 2: return s + pick([' ', '  ', TAB, LF, CR, C(0xa0), C(0x2028), C(0x3000), 'x', '0', '-', 'Z', '.']);
    case 3: return pick([' ', TAB, LF, C(0xa0), '0', '+', '-']) + s;
    case 4: return s.toUpperCase();
    case 5: return s.toLowerCase();
    case 6: return s.slice(0, i) + pick(['-', '/', '.', ' ', ':', 'T', ',', '']) + s.slice(i + 1);
    case 7: return s.slice(0, i) + pick('0123456789') + s.slice(i + 1);
    case 8: return s.slice(0, i);
    case 9: return s.slice(0, i) + ' ' + s.slice(i);
    default: return s.replace(/ /g, '  ');
  }
}

// ---- the corpus of strings -----------------------------------------------------------------------------------
const allFormats = [...new Set([...U.ACCEPTED_DATE_FORMATS, ...U.ACCEPTED_DATE_TIME_FORMATS])];
const specStrings = [
  '2024-01-15', '20240115', '2024.01.15', '2024/01/15', '01-15-2024', '01/15/2024', 'January 15, 2024', 'Jan 15, 2024', '15 January 2024', '15 Jan 2024',
  '2024-01-15T10:30:00Z', '2024-01-15T10:30:00.000Z', '2024-01-15T10:30:00', '2024-01-15 10:30:00', '2024', '2024-01', 'invalid-date', '', 'hello world', '2024-13-01', '2024-02-31',
  '2024-01-15T10:30:00+02:00', '2024-01-15T10:30:00.000+02:00', '2024-01-15T10:30:00.000', '2024-01-15 10:30:00.000', '2024-01-15 10:30', 'invalid-datetime',
  '2024-13-01T10:30:00Z', '2024-02-31T10:30:00Z', '2024-01-15T25:30:00Z', '2024-01-15T10:60:00Z', '2024-01-15T10:30:60Z',
  '1/5/2024', '01/15/24', '01-15-24', 'Jan 15, 24', '15 January 24', '24/01/15', 'not-a-date',
];
const handmade = [
  '2024-1-5', '2024-01-5', '2024-1-05', '2024-02-29', '2023-02-29', '1900-02-29', '2000-02-29', '2100-02-29', '2024-04-31', '2024-06-30', '2024-12-31', '2024-00-10', '2024-01-00',
  '0000-01-01', '0001-01-01', '0010-05-05', '00010101', '20240230', '2024011', '202401', '2024011500', '20240115T10', '99991231', '10000101', '2024-01-15 ', ' 2024-01-15', '2024-01-15\n', '2024-01-15' + C(0x2028),
  '2024-01-15T10:30:00.1234Z', '2024-01-15T10:30:00.12Z', '2024-01-15T10:30:00.Z', '2024-01-15T24:00:00Z', '2024-01-15T23:59:59.999Z', '2024-01-15T10:30:00+0200', '2024-01-15T10:30:00+02', '2024-01-15T10:30:00z', '2024-01-15t10:30:00Z',
  '2024-01-15T10:30:00+02:00', '2024-01-15T10:30:00-05:30', '2024-01-15T10:30:00+99:99', '2024-01-15T10:30:00.000+02:00', '2024-01-15T10:30:00.000+0200', '2024-01-15T10:30', '2024-01-15T10:30:00 ', '2024-01-15 10:30:00.123', '2024-01-15 10:30:00Z',
  '01/15/2024 10:30', '1-5-2024', '1.5.2024', '01.15.2024', '13/15/2024', '02/30/2024', 'January 15 2024', 'January 15,2024', 'january 15, 2024', 'JANUARY 15, 2024', 'Jan 15, 2024 ', 'Jan  15, 2024', 'Janu 15, 2024', 'Janx 15, 2024', 'J 15, 2024', 'Sept 5, 2024', 'Sep 5, 2024', 'September 5, 2024', 'May 5, 2024', 'Mar 5, 2024', 'Mär 5, 2024',
  '15 January 2024', '5 jan 2024', '31 Apr 2024', '15-Jan-2024', '15-JAN-2024', '5-Feb-2024', '2024-Jan-15', '2024-January-15', '2024-Sep-1', '15-Jan-24', '15 Jan 0024', '15 Jan 24',
  '٢٠٢٤-٠١-١٥', '２０２４-０１-１５', '2024-01-15' + NUL, '2024/1/5', '24.01.2024', '2024.1.5',
  '15 Jan 0010', 'Jan 15, 0010', '01/15/0010', '0010-01-15', '01/15/10', '1/1/1', '1/1/0001', '01/01/0000', 'Jan 1, 0000',
];
const formatDerived = [];
for (const f of allFormats) for (let i = 0; i < 70; i++) formatDerived.push(instantiate(f));
const alphabet = '0123456789-/.: TZ+,abJMan';
const randomStrings = [];
for (let i = 0; i < 1500; i++) randomStrings.push(r.str(alphabet, 22));
const mutated = [];
for (const s of [...specStrings, ...handmade, ...formatDerived.slice(0, 600)]) { mutated.push(mutate(s)); mutated.push(mutate(s)); }
const rest = [...formatDerived, ...mutated, ...randomStrings];
const sampled = []; for (const s of rest) if (r.rnd() < 0.09) sampled.push(s);
const corpus = [...new Set([...specStrings, ...handmade, ...sampled])];

// ---- non-string values for the validators --------------------------------------------------------------------
const nonStrings = [
  null, undefined, true, false, 0, 1, -1, 42, 1234567890, 1705314600000, 1.5, NaN, Infinity, -Infinity, -0, 1e21, [], [1], ['2024-01-15'], [null], {}, { a: 1 }, { value: '2024-01-15' }, () => {},
];
const dateValues = [
  dateTag('2024-01-15T00:00:00.000Z'), dateTag('2024-01-15T10:30:00.000Z'), dateTag('1970-01-01T00:00:00.000Z'), dateTag('1969-12-31T23:59:59.999Z'), dateTag('2024-01-15T10:30:00.123Z'),
  dateTag('0000-01-01T00:00:00.000Z'), dateTag('0001-01-01T00:00:00.000Z'), dateTag('-000001-01-01T00:00:00.000Z'), dateTag('9999-12-31T23:59:59.999Z'), dateTag('+010000-01-01T00:00:00.000Z'),
  dateTag('+275760-09-13T00:00:00.000Z'), dateTag('-271821-04-20T00:00:00.000Z'), dateTag('1900-02-28T12:00:00.000Z'), dateTag('2024-02-29T23:59:59.999Z'), dateTag(null),
];

// ======================= validate-date-fields.json =========================================================================
{
  const rows = [];
  const fnames = ['validateDateFieldOrThrow', 'validateDateTimeFieldOrThrow', 'validateDateTimeFieldOrThrowFilter'];
  const call = (fn, v) => U[fn](v, 'testField');
  const add = (v, input, expressible = true) => {
    for (const fn of fnames) rows.push(row({ value: input, fieldName: 'testField' }, () => call(fn, v), { function: fn, expressible }));
  };
  for (const s of corpus) add(s, s);
  for (const v of nonStrings) add(v, v, typeof v !== 'function');
  for (const t of dateValues) add(realDate(t), t);
  // field names with quotes and non-ASCII reach the message
  for (const name of ["it's", 'a "b"', 'ünï', '']) for (const fn of fnames) for (const v of ['bad', 5]) rows.push(row({ value: v, fieldName: name }, () => U[fn](v, name), { function: fn }));
  // parseToInstantOrThrow (twenty-shared): string in, instant string or Error out
  for (const s of corpus) rows.push(row({ value: s }, () => U.parseToInstantOrThrow(s).toString(), { function: 'parseToInstantOrThrow' }));
  writeGolden('validate-date-fields', {
    source: 'packages/twenty-server/.../data-arg-processor/validator-utils/validate-date-field-or-throw.util.ts, validate-date-time-field-or-throw.util.ts, .../filter-arg-processor/validator-utils/validate-date-time-field-or-throw.util.ts, packages/twenty-shared/src/utils/date/parseToInstantOrThrow.ts',
    function: 'validateDateFieldOrThrow | validateDateTimeFieldOrThrow (data side) | validateDateTimeFieldOrThrowFilter (filter side) | parseToInstantOrThrow',
    extra: { notes: 'group file; input {value, fieldName} (parseToInstantOrThrow: {value}); every row of the three validators uses fieldName "testField" unless it names the field. A Date value is {"$js":"Date","iso":...}; an Invalid Date is {"$js":"Date","iso":null} (a convention of this file: the generator builds new Date(NaN)). Outputs: null, the original string, a Date tag (the validators return the Date itself) or the Temporal.Instant string. parseToInstantOrThrow throws a plain Error (code null). date-fns 4.4.0 and temporal-polyfill 0.3.0 as pinned by the repo. rows with "expressible": false hold a function value.' },
  }, rows);
}

// ======================= date-fns-parse-formats.json ====================================================================
{
  const rows = [];
  const fnDf = (s, f) => U.dfIsValid(U.dfParse(s, f, new Date()));
  for (const f of allFormats) {
    const own = [...specStrings, ...handmade.slice(0, 80), ...formatDerived.filter((_, i) => Math.floor(i / 70) === allFormats.indexOf(f)), ...mutated.filter(() => r.rnd() < 0.08), ...randomStrings.slice(0, 40)];
    for (const s of [...new Set(own)]) rows.push(row({ value: s, format: f }, () => fnDf(s, f), { function: 'dateFnsParseIsValid' }));
  }
  writeGolden('date-fns-parse-formats', {
    source: 'date-fns 4.4.0 parse + isValid, run on every format of dateInputFormats.ts (ACCEPTED_DATE_FORMATS and ACCEPTED_DATE_TIME_FORMATS)',
    function: 'dateFnsParseIsValid',
    extra: { notes: 'input {value, format}; output = isValid(parse(value, format, new Date())). The reference date is irrelevant to validity for these formats.' },
  }, rows);
}

// ======================= temporal-iso-parse.json ========================================================================
{
  const rows = [];
  const failed = (f) => (s) => { try { return f(s); } catch { throw new Error('Temporal parse failure'); } }; // the polyfill's own message is not part of the contract
  const fnInstant = failed((s) => U.Temporal.Instant.from(s).toString());
  const fnPdt = failed((s) => U.Temporal.PlainDateTime.from(s).toZonedDateTime('UTC').toInstant().toString());
  const dateParts = ['2024-01-15', '20240115', '2024-0115', '202401-15', '1999-12-31', '0000-01-01', '0001-01-01', '9999-12-31', '2024-02-29', '2023-02-29', '2024-13-01', '2024-00-01', '2024-01-00', '2024-01-32', '2024-04-31',
    '+002024-01-15', '-002024-01-15', '+000000-01-01', '-000000-01-01', '+010000-01-01', '+275760-09-13', '+275760-09-14', '+275760-09-12', '-271821-04-20', '-271821-04-19', '-271821-04-21', '+999999-12-31', '-999999-01-01', '+0020-01-15', '2024-1-15', '24-01-15', '12345-01-15', '٢٠٢٤-٠١-١٥'];
  const seps = ['T', 't', ' ', 'T ', '', '  '];
  const timeParts = ['10', '10:30', '1030', '10:30:00', '103000', '10:3000', '1030:00', '10:30:00.5', '10:30:00,5', '10:30:00.123456789', '10:30:00.1234567890', '10:30:00.', '10:30:00.000', '00:00:00', '23:59:59', '23:59:60', '23:59:61', '24:00', '24:00:00', '25:00', '10:60', '10:30:99', '1', '10:3', '10:30:0', '10.5', '10:30.5', '10:30:00.123456789123', '١٠:30'];
  const zoneParts = ['', 'Z', 'z', '+02:00', '-05:30', '+0200', '+02', '-0530', '+02:30:15', '+02:30:15.123456789', '+0230', '+023015', '+99', '+23:59:59', '+24:00', '-24:00', '+01:99', '+00:00', '-00:00', '-00', '+1', '+02:0', '+', '-', 'Z+02:00', '+02:00Z', '−02:00', '+02:00:00,5'];
  const annos = ['', '[UTC]', '[Europe/Paris]', '[+01:00]', '[+01:00:30]', '[+25:00]', '[!Europe/Paris]', '[u-ca=iso8601]', '[u-ca=gregory]', '[u-ca=japanese]', '[u-ca=hebrew]', '[u-ca=GREGORY]', '[u-ca=nonsense]', '[!u-ca=iso8601]', '[!u-ca=gregory]', '[U-CA=iso8601]', '[u-ca=iso8601][u-ca=gregory]', '[!u-ca=iso8601][u-ca=gregory]', '[Europe/Paris][u-ca=gregory]', '[Europe/Paris][UTC]', '[foo=bar]', '[!foo=bar]', '[Foo=bar]', '[a=b=c]', '[]', '[][]', '[x]', '[x]\n', '[Europe/Paris', 'Europe/Paris]', '[Etc/GMT+1]', '[Asia/Kolkata][u-ca=indian]', '[u-ca=islamic]', '[u-ca=islamicc]', '[u-ca=ethiopic]', '[u-ca=ethioaa]', '[u-ca=chinese]', '[u-ca=buddhist]', '[u-ca=roc]', '[u-ca=persian]', '[u-ca=coptic]', '[u-ca=dangi]', '[u-ca=indian]', '[u-ca=islamic-civil]', '[u-ca=islamic-umalqura]', '[u-ca=islamic-tbla]', '[u-ca=islamic-rgsa]', '[u-ca=ethiopic-amete-alem]', '[u-ca=gregorian]', '[u-ca=]', '[u-ca=a]', '[u-ca=abcdefghi]', '[u-ca=abcdefghij]', '[u-ca=a-b]', '[u-ca=gregory-x]', '[u-ca=iso8601-x]', '[u-ca=japanese-x]', '[u-ca=ISO8601]', '[u-ca=Gregory]', '[u-ca=gregory-foo]', '[u-ca=gregory-abc-def]', '[u-ca=gregory-ab]', '[u-ca=hebrew-foo]', '[u-ca=islamic-foo]', '[u-ca=ethiopic-amete-alem]', '[u-ca=iso8601-foo]', '[u-ca=Islamicc]', '[u-ca=abc]', '[u-ca=abc-]', '[u-ca=-abc]', '[u-ca=gregory-]', '[u-ca= gregory]'];
  const strs = new Set();
  for (const d of dateParts) {
    strs.add(d);
    for (const t of timeParts) for (const s of ['T', ' ']) { strs.add(d + s + t); }
    for (const t of ['10:30:00', '10:30', '10', '00:00:00.5']) for (const z of zoneParts) strs.add(d.slice(0, 10) === d ? d + 'T' + t + z : d + 'T' + t + z);
  }
  for (const d of ['2024-01-15']) for (const t of ['', 'T10:30:00', 'T10:30:00Z', 'T10:30:00+01:00', 'T10:30:00.5+01:00']) for (const a of annos) strs.add(d + t + a);
  for (const d of ['2024-01-15']) for (const t of ['T10:30:00']) for (const s of seps) for (const z of zoneParts.slice(0, 6)) strs.add(d + s + t + z);
  const calendars = (() => { try { return Intl.supportedValuesOf('calendar'); } catch { return []; } })();
  for (const c of calendars) for (const t of ['', 'T10:30:00', 'T10:30:00Z']) { strs.add('2024-01-15' + t + '[u-ca=' + c + ']'); strs.add('2024-01-15' + t + '[u-ca=' + c.toUpperCase() + ']'); }
  // spec inputs and the extremes
  for (const s of specStrings) strs.add(s);
  for (const s of ['+275760-09-13T00:00:00Z', '+275760-09-13T00:00:00.000000001Z', '+275760-09-13T00:00:00.000000000Z', '+275760-09-12T23:59:59.999999999Z', '-271821-04-20T00:00:00Z', '-271821-04-19T23:59:59.999999999Z', '-271821-04-20T00:00:00+00:00', '-271821-04-19T23:00:00-01:00', '+275760-09-13T01:00:00+01:00', '+275760-09-13T01:00:00+00:59', '+275760-09-13T00:00:00-01:00', '-271821-04-19T00:00:00', '-271821-04-19T12:00:00', '+275760-09-13T12:00:00', '+275760-09-13T00:00:00', '+275760-09-13T23:59:59.999999999', '1970-01-01T00:00:00Z', '1969-12-31T23:59:59.999999999Z', '2024-01-15T10:30:00.123456789Z', '2024-01-15T10:30:00.100Z', '2024-01-15T10:30:00.120000Z', '2024-01-15T10:30:60Z', '2024-01-15T23:59:60+02:00', '0000-01-01T00:00:00Z', '0000-01-01T00:00:00+01:00', '9999-12-31T23:59:59Z', '+010000-01-01T00:00:00Z', '-000001-12-31T23:59:59Z']) strs.add(s);
  // seeded compositions
  const dp2 = [...dateParts, '2024-03-10', '2024-11-03', '1970-01-01', '2024-06-15'];
  for (let i = 0; i < 1000; i++) strs.add(pick(dp2) + (r.rnd() < 0.85 ? pick(seps) + pick(timeParts) + (r.rnd() < 0.6 ? pick(zoneParts) : '') : '') + (r.rnd() < 0.2 ? pick(annos) : ''));
  for (let i = 0; i < 300; i++) strs.add(mutate(pick([...strs])));
  for (const s of strs) {
    rows.push(row({ value: s }, () => fnInstant(s), { function: 'temporalInstantFrom' }));
    rows.push(row({ value: s }, () => fnPdt(s), { function: 'temporalPlainDateTimeToInstant' }));
    if (r.rnd() < 0.25) rows.push(row({ value: s }, () => U.parseToInstantOrThrow(s).toString(), { function: 'parseToInstantOrThrowIso' }));
  }
  writeGolden('temporal-iso-parse', {
    source: 'temporal-polyfill 0.3.0 (the version pinned by twenty-shared/-server): Temporal.Instant.from(s).toString() and Temporal.PlainDateTime.from(s).toZonedDateTime("UTC").toInstant().toString(), the two calls of getIsoInstant in parseToInstantOrThrow.ts',
    function: 'temporalInstantFrom | temporalPlainDateTimeToInstant | parseToInstantOrThrowIso',
    extra: { notes: 'group file; input {value: string}; output is the instant string or throws; the generator replaces the polyfill RangeError/TypeError text by the constant message "Temporal parse failure" (only success versus failure and the success string are the contract, the first two functions); parseToInstantOrThrowIso = the whole function on ISO-shaped strings (its own error message is upstream code and exact).' },
  }, rows);
}
