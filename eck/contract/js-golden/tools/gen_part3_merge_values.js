// Golden rows for Q-030 merge_field_values: hasRecordFieldValue, defaultMergeFieldValue, mergeArrayFieldValues,
// mergeEmailsFieldValues, mergeLinksFieldValues, mergePhonesFieldValues, mergeRelationFieldValuesForDryRunRecord and
// mergeFieldValues from upstream's real code (bundle_part3.ts).
//   node gen_part3_merge_values.js        (needs tools/upstream_part3.cjs: PIN_MODULES=... node build_part3.js)
// File written: ../merge-field-values.json
// Inputs are written in the tagged form of ../README.md; a Date is {"$js":"Date","iso":"..."} and an INVALID Date
// (new Date(NaN), which lib.js enc cannot write) is the marker {"$js":"Date","iso":null}, used for inputs and outputs
// alike. Primary values (primaryEmail / primaryLinkUrl / primaryPhoneNumber) are primitives in every row: an object
// there would be compared by reference upstream (`email !== primaryEmail`), which a data file cannot say.
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const { dec, rng, row, writeGolden } = require('./lib.js');
const U = require('./upstream_part3.cjs');

const r = rng('part3-merge-values');
const pick = r.pick;
const rows = [];

// spec form -> real JS value
function D(v) {
  if (Array.isArray(v)) return v.map(D);
  if (v !== null && typeof v === 'object') {
    if (v.$js === 'Date' && v.iso === null) return new Date(NaN);
    if (typeof v.$js === 'string') return dec(v);
    const o = {};
    for (const [k, x] of Object.entries(v)) Object.defineProperty(o, k, { value: D(x), enumerable: true, writable: true, configurable: true });
    return o;
  }
  return v;
}
// real result -> a structure lib.js enc can write (invalid Dates become the marker)
function E(v) {
  if (v instanceof Date) return Number.isNaN(v.getTime()) ? { $js: 'Date', iso: null } : v;
  if (Array.isArray(v)) return v.map(E);
  if (v !== null && typeof v === 'object') {
    const o = {};
    for (const [k, x] of Object.entries(v)) Object.defineProperty(o, k, { value: E(x), enumerable: true, writable: true, configurable: true });
    return o;
  }
  return v;
}
const UNDEF = { $js: 'undefined' };
const NAN = { $js: 'NaN' };
const NEG0 = { $js: '-0' };
const INF = { $js: 'Infinity' };
const date = (iso) => ({ $js: 'Date', iso });
const BAD = { $js: 'Date', iso: null };
const rec = (recordId, value) => ({ recordId, value });

const add = (fn, input, call) => rows.push(row(input, () => E(call(D(input))), { function: fn }));
const addHas = (value) => add('hasRecordFieldValue', { value }, (i) => U.hasRecordFieldValue(i.value));
const addDefault = (records, priorityRecordId) => add('defaultMergeFieldValue', { records, priorityRecordId }, (i) => U.defaultMergeFieldValue(i.records, i.priorityRecordId));
const addArray = (records) => add('mergeArrayFieldValues', { records }, (i) => U.mergeArrayFieldValues(i.records));
const addEmails = (records, priorityRecordId) => add('mergeEmailsFieldValues', { records, priorityRecordId }, (i) => U.mergeEmailsFieldValues(i.records, i.priorityRecordId));
const addLinks = (records, priorityRecordId) => add('mergeLinksFieldValues', { records, priorityRecordId }, (i) => U.mergeLinksFieldValues(i.records, i.priorityRecordId));
const addPhones = (records, priorityRecordId) => add('mergePhonesFieldValues', { records, priorityRecordId }, (i) => U.mergePhonesFieldValues(i.records, i.priorityRecordId));
const addRelation = (records, relationType, priorityRecordId) => add('mergeRelationFieldValuesForDryRunRecord', { records, relationType, priorityRecordId }, (i) => U.mergeRelationFieldValuesForDryRunRecord(i.records, i.relationType, i.priorityRecordId));
const addMerge = (fieldType, records, priorityRecordId, isDryRun, relationType) => add('mergeFieldValues', { fieldType, records, priorityRecordId, isDryRun, relationType }, (i) => U.mergeFieldValues(i.fieldType, i.records, i.priorityRecordId, i.isDryRun, i.relationType));

// ---- pools -------------------------------------------------------------------------------------------------------
const STR = ['', ' ', 'a', 'b', 'a ', ' a', 'A', 'x@y.z', 'first@example.com', 'priority@example.com', String.fromCharCode(0xa0), String.fromCharCode(0xfeff), String.fromCharCode(0x85), String.fromCharCode(0x2028) + 'q', '0', '1', 'null', '[]', 'é'];
const PRIM = [...STR, 0, 1, 1.5, -1, NEG0, NAN, INF, true, false, null, UNDEF];
const ANYV = [...PRIM, [], [1], [null], [[]], [''], {}, { a: null }, { a: '' }, { a: 'x' }, { a: { b: ' ' } }, { a: { b: 'x' } }, date('2026-01-15T10:00:00.000Z'), BAD];
const ids = ['r1', 'r2', 'r3', 'priority-record-id', 'record1', 'record3', '', '1', '2'];
const anyValue = (depth = 0) => {
  const k = r.int(10);
  if (depth < 2 && k === 0) return Array.from({ length: r.int(4) }, () => anyValue(depth + 1));
  if (depth < 2 && k === 1) { const o = {}; for (let i = r.int(4); i > 0; i--) o[pick(['a', 'b', 'c', 'url', '1'])] = anyValue(depth + 1); return o; }
  return pick(ANYV);
};

// ---- hasRecordFieldValue ----------------------------------------------------------------------------------------
for (const v of ANYV) addHas(v);
addHas([[[]]]); addHas({ a: [] }); addHas({ a: {} }); addHas({ a: [null] }); addHas({ a: { b: { c: { d: '' } } } }); addHas({ a: { b: { c: { d: 'x' } } } });
addHas({ a: NAN }); addHas({ a: INF }); addHas({ a: BAD }); addHas({ a: date('2026-01-01T00:00:00.000Z') }); addHas({ a: false }); addHas({ a: UNDEF });
addHas({ 1: '', 0: 'x' }); addHas({ __proto__x: '' });
for (let i = 0; i < 120; i++) addHas(anyValue());

// ---- defaultMergeFieldValue: the 9 cases of the spec, then random -----------------------------------------------
addDefault([rec('1', 'priority value'), rec('2', 'other value')], '1');
addDefault([rec('1', null), rec('2', date('2026-01-15T10:00:00.000Z'))], '1');
addDefault([rec('2', 'first value'), rec('3', 'second value')], '1');
addDefault([rec('1', null), rec('2', 'fallback value')], '1');
addDefault([rec('1', ''), rec('2', 'fallback value')], '1');
addDefault([rec('1', UNDEF), rec('2', 'fallback value')], '1');
addDefault([], '1');
addDefault([rec('1', null), rec('2', '')], '1');
addDefault([rec('1', { name: 'priority object', id: 1 }), rec('2', { name: 'fallback object', id: 2 })], '1');
for (const v of ANYV) { addDefault([rec('1', v), rec('2', 'fb')], '1'); addDefault([rec('2', 'fb'), rec('1', v)], '1'); addDefault([rec('1', v)], 'zz'); }
addDefault([rec('1', 'a'), rec('1', 'b')], '1');
addDefault([rec('1', ''), rec('1', 'b')], '1');
addDefault([rec('1', ''), rec('2', 'c'), rec('1', 'b')], '1');
addDefault([rec('', 'a'), rec('2', 'b')], '');
for (let i = 0; i < 200; i++) addDefault(Array.from({ length: r.int(5) }, () => rec(pick(ids), anyValue())), pick([...ids, 'none']));

// ---- mergeArrayFieldValues --------------------------------------------------------------------------------------
addArray([rec('record1', ['a', 'b']), rec('priority-record-id', ['b', 'c']), rec('record3', ['c', 'd'])]);
addArray([]);
addArray([rec('a', null), rec('b', UNDEF)]);
addArray([rec('a', [])]);
addArray([rec('a', ['', ' ', null, UNDEF, NAN, 0, -0, NEG0, 1, 1.0, '1', true, false])]);
addArray([rec('a', [NEG0]), rec('b', [0])]);
addArray([rec('a', [0]), rec('b', [NEG0])]);
addArray([rec('a', [{ x: 1 }, { x: 1 }]), rec('b', [{ x: 1 }, [], [1], [1]])]);
addArray([rec('a', [date('2026-01-01T00:00:00.000Z'), BAD, date('2026-01-01T00:00:00.000Z')])]);
for (const v of [...ANYV, 'abc', 5, true, { a: 1 }]) addArray([rec('a', ['x']), rec('b', v)]);
for (let i = 0; i < 160; i++) addArray(Array.from({ length: r.int(5) }, () => rec(pick(ids), r.rnd() < 0.85 ? Array.from({ length: r.int(5) }, () => (r.rnd() < 0.8 ? pick(PRIM) : anyValue(1))) : pick([null, UNDEF]))));

// ---- emails -----------------------------------------------------------------------------------------------------
const emailValue = (primary, additional) => { const o = {}; if (primary !== UNDEF) o.primaryEmail = primary; if (additional !== UNDEF) o.additionalEmails = additional; return o; };
addEmails([rec('record1', emailValue('first@example.com', ['extra1@example.com'])), rec('priority-record-id', emailValue('priority@example.com', ['extra2@example.com']))], 'priority-record-id');
addEmails([], 'x');
addEmails([rec('a', emailValue('', null))], 'a');
addEmails([rec('a', emailValue('', null)), rec('b', emailValue('b@b', '["c@c","","d@d"]'))], 'a');
addEmails([rec('a', emailValue('a@a', 'not json')), rec('b', emailValue('b@b', '{"a":1}'))], 'z');
addEmails([rec('a', emailValue(' ', [' ', 'x'])), rec('b', emailValue('b@b', ['a@a', 'a@a', 'b@b']))], 'a');
addEmails([rec('a', emailValue(0, [0, '0'])), rec('b', emailValue(5, [5, 5.0]))], 'a');
addEmails([rec('a', emailValue(true, [true, false])), rec('b', emailValue(false, [null, UNDEF, NAN]))], 'b');
addEmails([rec('a', null), rec('b', emailValue('b@b', []))], 'b');
addEmails([rec('a', UNDEF)], 'a');
addEmails([rec('a', emailValue('a@a', []))], 'zz');
addEmails([rec('a', 'text'), rec('b', 7), rec('c', true), rec('d', [1])], 'a');
addEmails([rec('a', emailValue('a@a', [{ x: 1 }, { x: 1 }, 'a@a', [], [1]]))], 'a');
addEmails([rec('a', emailValue('a@a', 'a@a'))], 'a');
for (let i = 0; i < 220; i++) {
  addEmails(Array.from({ length: r.int(5) }, () => {
    const k = r.int(30);
    if (k === 0) return rec(pick(ids), pick([null, UNDEF, 'text', 3]));
    const add2 = r.rnd() < 0.5 ? Array.from({ length: r.int(4) }, () => pick(r.rnd() < 0.8 ? STR : PRIM)) : pick([null, UNDEF, '[]', '["a","b"]', '["a",null,"",3]', 'bad', '{}', '"x"', 'null', 5, { a: 1 }]);
    return rec(pick(ids), emailValue(pick(r.rnd() < 0.85 ? STR : PRIM), add2));
  }), pick([...ids, 'none']));
}

// ---- links ------------------------------------------------------------------------------------------------------
const linkValue = (url, label, secondary) => { const o = {}; if (url !== UNDEF) o.primaryLinkUrl = url; if (label !== UNDEF) o.primaryLinkLabel = label; if (secondary !== UNDEF) o.secondaryLinks = secondary; return o; };
const L = (url, label, extra) => ({ url, label, ...extra });
addLinks([rec('record1', linkValue('https://first.com', 'First Link', [L('https://extra1.com', 'Extra 1')])), rec('priority-record-id', linkValue('https://priority.com', 'Priority Link', [L('https://extra2.com', 'Extra 2')]))], 'priority-record-id');
addLinks([], 'x');
addLinks([rec('a', linkValue('', '', null))], 'a');
addLinks([rec('a', linkValue('', 'lab', null)), rec('b', linkValue('https://b', 'B', '[{"url":"https://c","label":"C"},{"url":""},{"label":"no url"}]'))], 'a');
addLinks([rec('a', linkValue('https://a', 'A', [L('https://a', 'dup of primary'), L('https://x', 'X'), L('https://x', 'X2'), L('', 'empty'), L(null, 'n'), L(UNDEF, 'u')]))], 'a');
addLinks([rec('a', linkValue('https://a', 'A', [L('https://a', 'again', { extra: { k: [1] } })])), rec('b', linkValue('https://a', 'B', [L('https://z', 'Z', { extra: 1 })]))], 'b');
addLinks([rec('a', linkValue('https://a', UNDEF, [L(5, 'five'), L(5.0, 'five again'), L(NEG0, 'negzero'), L(0, 'zero'), L(true, 't'), L(false, 'f')]))], 'a');
addLinks([rec('a', linkValue('https://a', 'A', [null]))], 'a');
addLinks([rec('a', linkValue('https://a', 'A', [5, 'str', true, [], [1]]))], 'a');
addLinks([rec('a', linkValue('https://a', 'A', [{ url: { x: 1 } }, { url: { x: 1 } }, { url: [1] }]))], 'a');
addLinks([rec('a', null)], 'a');
addLinks([rec('a', linkValue('https://a', 'A', 'bad json')), rec('b', linkValue('https://b', 'B', '{"url":"x"}'))], 'z');
addLinks([rec('a', linkValue(' ', 'sp', [L(' ', 'sp2'), L('u', 'U')]))], 'a');
addLinks([rec('a', linkValue(1, 'one', [L(1, 'again'), L('1', 'string one')]))], 'a');
// more than 200 links: lodash's uniqBy switches to a cache above that size
addLinks([rec('a', linkValue('https://p', 'P', Array.from({ length: 230 }, (_, k) => L('https://u' + (k % 90), 'L' + k)))), rec('b', linkValue('', '', Array.from({ length: 30 }, (_, k) => L(k % 7, 'N' + k))))], 'a');
addLinks([rec('a', linkValue('__proto__', 'p', Array.from({ length: 210 }, (_, k) => L(['__proto__', 'constructor', 'toString', 'a'][k % 4] + (k % 9 === 0 ? '' : k % 5), 'x' + k))))], 'a');
for (let i = 0; i < 220; i++) {
  addLinks(Array.from({ length: r.int(5) }, () => {
    const sec = r.rnd() < 0.55 ? Array.from({ length: r.int(4) }, () => { const k = r.int(14); return k === 0 ? pick([null, 5, 'x', [], true]) : L(pick(r.rnd() < 0.9 ? STR : PRIM), pick(['l', '', null, UNDEF, 'm']), r.rnd() < 0.1 ? { extra: anyValue(1) } : {}); }) : pick([null, UNDEF, '[]', '[{"url":"https://j","label":"J"},{"url":"https://j"}]', 'bad', '{}', 5, { url: 'x' }]);
    return rec(pick(ids), linkValue(pick(r.rnd() < 0.85 ? STR : PRIM), pick(['L', '', null, UNDEF, 7]), sec));
  }), pick([...ids, 'none']));
}

// ---- phones -----------------------------------------------------------------------------------------------------
const phoneValue = (number, country, calling, additional) => { const o = {}; if (number !== UNDEF) o.primaryPhoneNumber = number; if (country !== UNDEF) o.primaryPhoneCountryCode = country; if (calling !== UNDEF) o.primaryPhoneCallingCode = calling; if (additional !== UNDEF) o.additionalPhones = additional; return o; };
const P = (number, countryCode, callingCode, extra) => ({ number, countryCode, callingCode, ...extra });
addPhones([rec('record1', phoneValue('+11234567890', 'US', '+1', [P('+19876543210', 'US', '+1')])), rec('priority-record-id', phoneValue('+14445556666', 'US', '+1', [P('+17778889999', 'US', '+1')]))], 'priority-record-id');
addPhones([], 'x');
addPhones([rec('a', phoneValue('', 'FR', '+33', null))], 'a');
addPhones([rec('a', phoneValue('', 'FR', '+33', null)), rec('b', phoneValue('555', 'DE', '+49', [P('', 'x', 'y'), P('666', 'DE', '+49'), P('555', 'FR', '+33'), P(UNDEF, 'q', 'w')]))], 'a');
addPhones([rec('a', phoneValue('555', 'DE', '+49', '[{"number":"1"}]')), rec('b', phoneValue('777', 'DE', '+49', [P('555', 'DE', '+49', { extra: 1 }), P('888', UNDEF, UNDEF)]))], 'b');
addPhones([rec('a', phoneValue(UNDEF, UNDEF, UNDEF, UNDEF)), rec('b', phoneValue('', UNDEF, UNDEF, []))], 'a');
addPhones([rec('a', phoneValue('555', UNDEF, UNDEF, [null]))], 'a');
addPhones([rec('a', phoneValue('555', 'DE', '+49', [5, 'x', true, []]))], 'a');
addPhones([rec('a', phoneValue(5, 'DE', '+49', [P(5, 'x', 'y'), P(5.0, 'z', 'w'), P(NEG0, 'a', 'b'), P(0, 'c', 'd'), P('5', 'e', 'f')]))], 'a');
addPhones([rec('a', null)], 'a');
addPhones([rec('a', phoneValue(' ', 'DE', '+49', [P(' ', 'x', 'y'), P('1', 'x', 'y')]))], 'a');
addPhones([rec('a', phoneValue('1', 'DE', '+49', { number: '2' })), rec('b', phoneValue('3', 'DE', '+49', 'str'))], 'a');
addPhones([rec('a', phoneValue('1', 'US', '+1', Array.from({ length: 230 }, (_, k) => P('n' + (k % 100), 'US', '+1')))), rec('b', phoneValue('', '', '', Array.from({ length: 30 }, (_, k) => P(k % 6, 'x', 'y'))))], 'a');
for (let i = 0; i < 220; i++) {
  addPhones(Array.from({ length: r.int(5) }, () => {
    const add2 = r.rnd() < 0.6 ? Array.from({ length: r.int(4) }, () => { const k = r.int(14); return k === 0 ? pick([null, 5, 'x', [], true]) : P(pick(r.rnd() < 0.9 ? STR : PRIM), pick(['US', 'FR', null, UNDEF]), pick(['+1', '', null, UNDEF]), r.rnd() < 0.1 ? { extra: anyValue(1) } : {}); }) : pick([null, UNDEF, '[{"number":"1"}]', 'bad', {}, 5]);
    return rec(pick(ids), phoneValue(pick(r.rnd() < 0.85 ? STR : PRIM), pick(['US', 'FR', 'DE', null, UNDEF, '']), pick(['+1', '+33', '', null, UNDEF]), add2));
  }), pick([...ids, 'none']));
}

// ---- relations (dry run) ----------------------------------------------------------------------------------------
const R = (id, extra) => { const o = {}; if (id !== UNDEF) o.id = id; return { ...o, ...extra }; };
addRelation([rec('a', [R('1', { n: 1 }), R('2')]), rec('b', [R('2', { n: 2 }), R('3')])], 'ONE_TO_MANY', 'a');
addRelation([rec('a', [R('1')]), rec('b', null), rec('c', UNDEF), rec('d', 'x'), rec('e', { id: '9' })], 'ONE_TO_MANY', 'a');
addRelation([], 'ONE_TO_MANY', 'a');
addRelation([rec('a', [R(UNDEF, { n: 1 }), R(null), R(0), R(0, { k: 1 }), R(NEG0, { k: 2 }), R(1), R(1.0, { k: 3 }), R('1'), R(true), R(false), R('', { e: 1 }), R(NAN)])], 'ONE_TO_MANY', 'a');
addRelation([rec('a', [R({ x: 1 }), R({ x: 1 }), R([1]), R([1])])], 'ONE_TO_MANY', 'a');
addRelation([rec('a', [null, UNDEF, 5, 'x', [], [1], true, R('k')])], 'ONE_TO_MANY', 'a');
addRelation([rec('a', { id: '1' }), rec('b', { id: '2' })], 'MANY_TO_ONE', 'b');
addRelation([rec('a', { id: '1' }), rec('b', null)], 'MANY_TO_ONE', 'b');
addRelation([rec('a', [R('1')]), rec('b', [R('2')])], UNDEF, 'b');
addRelation([rec('a', [R('1')]), rec('b', [R('2')])], 'ONE_TO_MANY_X', 'b');
addRelation([rec('a', [R('1')]), rec('b', [])], 'MANY_TO_ONE', 'a');
for (let i = 0; i < 160; i++) {
  addRelation(Array.from({ length: r.int(5) }, () => rec(pick(ids), r.rnd() < 0.8 ? Array.from({ length: r.int(5) }, () => { const k = r.int(10); return k === 0 ? pick([null, UNDEF, 5, 'x', []]) : R(pick(['1', '2', '3', 1, 2, 0, NEG0, null, UNDEF, true, '', { a: 1 }]), r.rnd() < 0.5 ? { n: r.int(5) } : {}); }) : anyValue())), pick(['ONE_TO_MANY', 'ONE_TO_MANY', 'MANY_TO_ONE', UNDEF, 'x']), pick([...ids, 'none']));
}

// ---- mergeFieldValues (the dispatcher) --------------------------------------------------------------------------
const PRIORITY = 'priority-record-id';
const BASE = [rec('record1', 'value1'), rec(PRIORITY, 'value2'), rec('record3', 'value3')];
addMerge('TEXT', BASE, PRIORITY, UNDEF, UNDEF);
addMerge('TEXT', [rec('record1', 'value1'), rec('record3', 'value3')], 'non-existent-id', UNDEF, UNDEF);
addMerge('ARRAY', [rec('record1', ['a', 'b']), rec(PRIORITY, ['b', 'c']), rec('record3', ['c', 'd'])], PRIORITY, UNDEF, UNDEF);
addMerge('EMAILS', [rec('record1', emailValue('first@example.com', ['extra1@example.com'])), rec(PRIORITY, emailValue('priority@example.com', ['extra2@example.com']))], PRIORITY, UNDEF, UNDEF);
addMerge('PHONES', [rec('record1', phoneValue('+11234567890', 'US', '+1', [P('+19876543210', 'US', '+1')])), rec(PRIORITY, phoneValue('+14445556666', 'US', '+1', [P('+17778889999', 'US', '+1')]))], PRIORITY, UNDEF, UNDEF);
addMerge('LINKS', [rec('record1', linkValue('https://first.com', 'First Link', [L('https://extra1.com', 'Extra 1')])), rec(PRIORITY, linkValue('https://priority.com', 'Priority Link', [L('https://extra2.com', 'Extra 2')]))], PRIORITY, UNDEF, UNDEF);
const FIELD_TYPES = ['ACTOR', 'ADDRESS', 'ARRAY', 'BOOLEAN', 'CURRENCY', 'DATE', 'DATE_TIME', 'EMAILS', 'FILES', 'FULL_NAME', 'LINKS', 'MORPH_RELATION', 'MULTI_SELECT', 'NUMBER', 'NUMERIC', 'PHONES', 'POSITION', 'RATING', 'RAW_JSON', 'RELATION', 'RICH_TEXT', 'SELECT', 'TEXT', 'TS_VECTOR', 'UUID', 'NOPE', 'relation'];
for (const type of FIELD_TYPES) for (const dry of [UNDEF, false, true]) for (const rt of [UNDEF, 'ONE_TO_MANY', 'MANY_TO_ONE']) {
  addMerge(type, [rec('a', [R('1')]), rec('b', [R('1', { n: 2 }), R('2')])], 'b', dry, rt);
  addMerge(type, [rec('a', null), rec('b', { primaryEmail: 'e', primaryLinkUrl: 'u', primaryPhoneNumber: 'p' })], 'a', dry, rt);
}
for (let i = 0; i < 90; i++) addMerge(pick(FIELD_TYPES), Array.from({ length: r.int(4) }, () => rec(pick(ids), anyValue())), pick([...ids, 'none']), pick([UNDEF, false, true]), pick([UNDEF, 'ONE_TO_MANY', 'MANY_TO_ONE']));

writeGolden('merge-field-values', {
  source: 'packages/twenty-server/src/engine/api/graphql/graphql-query-runner/utils/{has-record-field-value,default-merge-field-value,merge-array-field-values,merge-emails-field-values,merge-links-field-values,merge-phones-field-values,merge-relation-field-values-for-dry-run-record,merge-field-values}.util.ts',
  function: 'hasRecordFieldValue | defaultMergeFieldValue | mergeArrayFieldValues | mergeEmailsFieldValues | mergeLinksFieldValues | mergePhonesFieldValues | mergeRelationFieldValuesForDryRunRecord | mergeFieldValues',
  extra: { notes: 'group file (row.function). Inputs: {value} | {records:[{recordId, value}], priorityRecordId} | {records} (array) | {records, relationType, priorityRecordId} | {fieldType, records, priorityRecordId, isDryRun, relationType}; absent optional arguments are the tag undefined. A Date is {"$js":"Date","iso":..}; an INVALID Date is {"$js":"Date","iso":null} (inputs and outputs). primaryEmail / primaryLinkUrl / primaryPhoneNumber are primitives in every row (an object there is compared by reference upstream). A thrown value is a plain Error (array of non-array: `Expected array value but received <typeof>`) or a TypeError of V8 (`Cannot read properties of null (reading \'primaryEmail\')`).' },
}, rows);
