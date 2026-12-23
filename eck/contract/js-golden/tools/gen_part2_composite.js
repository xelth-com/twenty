// Golden rows for Q-022 validate_composite_fields: the six composite write validators and the two e-mail sub-field
// validators of the data-arg-processor, run from upstream's real code (zod 4.6.7 for the e-mail schema).
//   node gen_part2_composite.js        (needs tools/upstream_part2.cjs: PIN_MODULES=... node build_part2.js)
// File written: ../validate-composite-fields.json
// Nested values are JSON-expressible only (no undefined / NaN / -0 / function inside an object): a request body
// cannot carry them and a serde_json::Value cannot hold a property that is present but undefined.
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const fs = require('fs');
const path = require('path');
const { rng, row, writeGolden, CH, nonJson } = require('./lib.js');
const U = require('./upstream_part2.cjs');

const r = rng('part2-composite');
const pick = r.pick;
const UU = '20202020-ef5a-4822-9e08-cf6e4a4dcd6b';

// ---- value pools (valid ones first)
const texts = ['John', '', 'Doe', "O'Brien", 'a "quoted" name', 'ünï' + CH.CJK + CH.EMOJI, 'x'.repeat(40), 'line' + CH.LF + 'break', null, 5, 0, 1.5, true, false, [], ['a'], {}, { a: 1 }, 'null', '123'];
const numerics = [null, '', 12.5, -74.006, 0, '12.5', ' 7 ', '1e3', 'abc', '0x10', '12abc', true, false, [], [1], {}, { a: 1 }, 1e21, 12345678901234567890, 'Infinity', '-5', '.5', 5, '9007199254740993'];
const jsons = [null, {}, { a: 1 }, { userId: '123', email: 'test@example.com' }, [], [1, 2], '{"a":1}', '[]', 'null', '123', 'not json', '', 'x', 5, true, false, 1.5, { n: { m: [1, { k: null }] } }];
const uuids = [UU, null, '', UU.toUpperCase(), '550e8400-e29b-41d4-a716-446655440000', 'not-a-uuid', 5, true, [], {}, ' ' + UU];
const sources = ['EMAIL', 'CALENDAR', 'WORKFLOW', 'AGENT', 'API', 'IMPORT', 'MANUAL', 'SYSTEM', 'WEBHOOK', 'APPLICATION', 'email', 'INVALID_SOURCE', '', null, 5, true, [], {}, 'toString', '__proto__', ' EMAIL', 'EMAIL '];
const currencyCodes = ['USD', 'EUR', 'JPY', 'ZWG', 'XCG', 'CLF', 'usd', 'XYZ', 'toString', '__proto__', 'constructor', 'hasOwnProperty', 'USD ', ' USD', 'US', 'USDX', '', null, 123, true, [], ['USD'], {}, { code: 'USD' }];
// e-mails: the url-helpers corpus (spec inputs and the classes of its generator) plus structure cases
const emailStrings = (() => {
  const d = JSON.parse(fs.readFileSync(path.join(process.env.GOLDEN_DIR, 'url-helpers.json'), 'utf8'));
  const list = [];
  for (const x of d.rows) if (x.function === 'emailSchema' && typeof x.input === 'string') list.push(x.input);
  const sampled = list.filter(() => r.rnd() < 0.35);
  return [...new Set(['primary@example.com', 'secondary1@example.com', 'ADDITIONALexample.com', 'Primaryexample.com', 'Additional1example.com', 'additional2@example.com', 'a@b', 'a@b.c', 'USER@EXAMPLE.COM', '', ' ', 'a b@c.d', ...sampled])];
})();
const emailValues = [...emailStrings, null, 12345, 0, true, false, [], ['a@b.c'], {}, { a: 1 }, 1.5];
const additionalEmailValues = [
  null, '', 'a@b.c', 'bad', 5, true, {}, { key: 'not an array' }, [], ['a@b.c'], ['a@b.c', 'd@e.f'], ['bad'], ['a@b.c', 'bad'], ['a@b.c', ''], [''], [null], ['a@b.c', null], [5], ['a@b.c', 5], [['a@b.c']], [{}], ['x'.repeat(300) + '@b.c'], ['it\'s@b.c', "it's"],
  ...emailStrings.slice(0, 40),
];

// ---- composites
const COMPOSITES = {
  FullName: { fn: 'validateFullNameFieldOrThrow', subs: { firstName: texts, lastName: texts } },
  Address: { fn: 'validateAddressFieldOrThrow', subs: { addressStreet1: texts, addressStreet2: texts, addressCity: texts, addressState: texts, addressPostcode: texts, addressCountry: texts, addressLat: numerics, addressLng: numerics } },
  Actor: { fn: 'validateActorFieldOrThrow', subs: { source: sources, context: jsons, name: texts, workspaceMemberId: uuids } },
  Currency: { fn: 'validateCurrencyFieldOrThrow', subs: { amountMicros: numerics, currencyCode: currencyCodes } },
  Emails: { fn: 'validateEmailsFieldOrThrow', subs: { primaryEmail: emailValues, additionalEmails: additionalEmailValues, categories: jsons } },
  Phones: { fn: 'validatePhonesFieldOrThrow', subs: { primaryPhoneNumber: texts, primaryPhoneCountryCode: texts, primaryPhoneCallingCode: texts, primaryPhoneCategory: texts, additionalPhones: jsons } },
};
const unknownSubs = ['invalidField', 'invalidSubField', 'Invalid', 'firstname', '__proto__', 'constructor', 'toString', '0', '1', '10', '2', '', ' ', 'a.b', "it's", 'ünï', 'id', 'extra'];
const topValues = [null, undefined, true, false, 0, 1, -1, 42, 1.5, 1e21, '', ' ', 'abc', 'not an object', 'invalid', '{"a":1}', '[1]', '{}', 'null', '123', '"s"', 'true', '[]', "it's", 'say "hi"', CH.EMOJI, 'x'.repeat(50), [], [1], ['a'], ['123 Main St'], [null], [[]], [{}], {}, { a: 1 }, NaN, Infinity, -Infinity, -0, () => {}];
const fieldNames = ['testField', 'testField', 'testField', 'a.b', "it's", 'ünï', ''];

function randomObject(subs) {
  const keys = Object.keys(subs);
  const o = {};
  const n = r.int(4);
  for (let i = 0; i < n; i++) {
    if (r.rnd() < 0.12) o[pick(unknownSubs)] = pick(texts);
    else {
      const k = pick(keys);
      // mostly valid values: the first quarter of the pool
      const pool = subs[k];
      o[k] = r.rnd() < 0.65 ? pick(pool.slice(0, Math.max(3, Math.floor(pool.length / 4)))) : pick(pool);
    }
  }
  return o;
}
function ownProto(value) { const o = {}; Object.defineProperty(o, '__proto__', { value, enumerable: true, writable: true, configurable: true }); return o; }

const rows = [];
const add = (fnName, f, value, fieldName = 'testField') => rows.push(row({ value, fieldName }, () => f(value, fieldName), { function: fnName, expressible: !nonJson(value) }));

for (const [name, spec] of Object.entries(COMPOSITES)) {
  const f = U[spec.fn];
  for (const v of topValues) add(spec.fn, f, v);
  // spec shapes: each sub-field alone with every pool value
  for (const [sub, pool] of Object.entries(spec.subs)) for (const x of pool) add(spec.fn, f, { [sub]: x });
  // pairs of sub-fields (error order: the first bad entry reported)
  const keys = Object.keys(spec.subs);
  for (let i = 0; i < 160; i++) add(spec.fn, f, randomObject(spec.subs), pick(fieldNames));
  for (const k of unknownSubs) add(spec.fn, f, { [keys[0]]: spec.subs[keys[0]][0], [k]: 'x' });
  // key order: integer-like keys first, then insertion order
  add(spec.fn, f, { b: 1, 1: 'x', a: 2, 0: 'y' });
  add(spec.fn, f, { [keys[0]]: spec.subs[keys[0]][0], 2: 1, 1: 1 });
  add(spec.fn, f, ownProto(1));
  add(spec.fn, f, ownProto({ a: 1 }));
  add(spec.fn, f, { [keys[0]]: 5, unknownA: 1 });
  add(spec.fn, f, { unknownA: 1, [keys[0]]: 5 });
  // field names in the messages
  for (const fnm of ["it's", 'a "b"', 'ünï', '']) { add(spec.fn, f, { zzz: 1 }, fnm); add(spec.fn, f, { [keys[0]]: { x: 1 } }, fnm); add(spec.fn, f, 5, fnm); }
}
// the two e-mail sub-field validators
for (const v of emailValues) add('validateEmailsPrimaryEmailSubfieldOrThrow', U.validateEmailsPrimaryEmailSubfieldOrThrow, v);
for (const v of [undefined, NaN, ...additionalEmailValues]) add('validateEmailsAdditionalEmailsSubfieldOrThrow', U.validateEmailsAdditionalEmailsSubfieldOrThrow, v);
for (const fnm of ["it's", 'a "b"', '']) for (const v of [5, 'bad', ['bad'], [5]]) {
  add('validateEmailsPrimaryEmailSubfieldOrThrow', U.validateEmailsPrimaryEmailSubfieldOrThrow, v, fnm);
  add('validateEmailsAdditionalEmailsSubfieldOrThrow', U.validateEmailsAdditionalEmailsSubfieldOrThrow, v, fnm);
}

writeGolden('validate-composite-fields', {
  source: 'packages/twenty-server/src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-{full-name,address,actor,currency,emails,phones}-field-or-throw.util.ts and validate-emails-{primary-email,additional-emails}-subfield-or-throw.util.ts',
  function: 'validateFullNameFieldOrThrow | validateAddressFieldOrThrow | validateActorFieldOrThrow | validateCurrencyFieldOrThrow | validateEmailsFieldOrThrow | validatePhonesFieldOrThrow | validateEmailsPrimaryEmailSubfieldOrThrow | validateEmailsAdditionalEmailsSubfieldOrThrow',
  extra: { notes: 'group file; input {value, fieldName}; output is the returned value (the original object / string / array / null) or the thrown CommonQueryRunnerException (message, code INVALID_ARGS_DATA, userFriendlyMessage interpolated). Nested values are JSON-expressible only. Object.entries order matters for which error is reported (integer-like keys first). zod 4.6.7 (pinned ^4.6.6) for the e-mail schema; the e-mail strings come from url-helpers.json (the Q-020 corpus). rows with "expressible": false hold a function value.' },
}, rows);
