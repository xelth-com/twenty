// Golden rows for Q-024 transform_field_values: the eight transformers of the data-arg-processor, from upstream's real code.
//   node gen_part2_transform.js        (needs tools/upstream_part2.cjs: PIN_MODULES=... node build_part2.js)
// File written: ../transform-field-values.json
// A composite's SUB-field values are JSON-expressible only (see gen_part2_composite.js); the top-level argument may be
// undefined / NaN / Infinity / -0 (tagged). A composite called with undefined throws a plain TypeError (row kept).
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const { rng, row, writeGolden, CH, nonJson } = require('./lib.js');
const U = require('./upstream_part2.cjs');

const r = rng('part2-transform');
const pick = r.pick;

const scalars = [null, undefined, '', ' ', 'a', 'null', 'NULL', '0', 0, -0, 1, -1, 3.14159, '3.14159', '123.456', '1000', ' 12 ', '12abc', 'abc', '0x10', '1e3', '1e21', '-0', '.5', '5.', '+5', 'Infinity', '-Infinity', 'NaN', '1_000', '', true, false, NaN, Infinity, -Infinity, 1e21, 1e-7, 12345678901234567890, 9007199254740993, '9007199254740993', '12345678901234567890'];
const arrays = [[], [1], [1, 2], ['a'], ['a', 'b'], [null], [[]], [[1]], [{}], [''], [' '], ['5'], [' 5 '], ['a', 'b', 'c', 'd', 'e', 'f', 'g']];
const objects = [{}, { a: 1 }, { a: null }, { a: {} }, [], { length: 0 }, { 0: 'x' }, { toString: 'x' }, { valueOf: 1 }];
const texts = [null, '', ' ', 'a', 'John', "O'Brien", 'null', 5, true, [], ['a'], {}, { a: 1 }];
const nums = [null, 0, 1000, 1.5, -74.006, '1000', '2500', '12.5', '', ' ', 'abc', '0x10', '1e3', true, false, [], [5], {}, 1e21];
const jsons = [null, {}, { a: 1 }, { workflowId: '123', stepId: 'step-1' }, [], [1], '{}', 'x', '', 5, true, { a: {} }];
const sources = ['EMAIL', 'WORKFLOW', 'API', null, 'INVALID', '', 5, [], {}];
const uuids = ['20202020-ef5a-4822-9e08-cf6e4a4dcd6b', null, '', 5, 'x', []];
const COMPOSITES = {
  transformFullNameField: { firstName: texts, lastName: texts },
  transformAddressField: { addressStreet1: texts, addressStreet2: texts, addressCity: texts, addressState: texts, addressPostcode: texts, addressCountry: texts, addressLat: nums, addressLng: nums },
  transformCurrencyField: { amountMicros: nums, currencyCode: texts },
  transformActorField: { source: sources, context: jsons, name: texts, workspaceMemberId: uuids },
};
const extraKeys = ['extra', 'id', '__proto__', 'constructor', '0', '1', 'toString'];

const rows = [];
const add = (fn, value) => rows.push(row({ value }, () => U[fn](value), { function: fn, expressible: !nonJson(value) }));

for (const fn of ['transformTextField', 'transformNumericField', 'transformRawJsonField', 'transformArrayField']) {
  for (const v of [...scalars, ...arrays, ...objects]) add(fn, v);
}
for (const [fn, subs] of Object.entries(COMPOSITES)) {
  for (const v of [null, undefined, 0, 5, 1.5, true, false, '', 'abc', [], [1], ['a'], {}, NaN, Infinity, -0, () => {}]) add(fn, v);
  for (const [k, pool] of Object.entries(subs)) for (const x of pool) add(fn, { [k]: x });
  const keys = Object.keys(subs);
  for (let i = 0; i < 160; i++) {
    const o = {};
    const n = r.int(keys.length + 1);
    for (let j = 0; j < n; j++) { const k = pick(keys); o[k] = pick(subs[k]); }
    if (r.rnd() < 0.12) Object.defineProperty(o, pick(extraKeys), { value: pick(texts), enumerable: true, writable: true, configurable: true });
    // reversed insertion order: the output follows the transformer's own key order
    add(fn, r.rnd() < 0.3 ? Object.fromEntries(Object.entries(o).reverse()) : o);
  }
}
// the spec shapes
add('transformActorField', { source: 'EMAIL' });
add('transformActorField', { source: 'WORKFLOW', context: { workflowId: '123', stepId: 'step-1' } });
add('transformActorField', { source: null, context: { userId: '456' } });
add('transformActorField', { source: 'API', context: null });
add('transformActorField', { source: 'EMAIL', context: {} });
add('transformCurrencyField', {});
add('transformCurrencyField', { amountMicros: '2500', currencyCode: 'EUR' });

writeGolden('transform-field-values', {
  source: 'packages/twenty-server/src/engine/api/common/common-args-processors/data-arg-processor/transformer-utils/transform-{text,numeric,raw-json,array,full-name,address,currency,actor}-field.util.ts',
  function: 'transformTextField | transformNumericField | transformRawJsonField | transformArrayField | transformFullNameField | transformAddressField | transformCurrencyField | transformActorField',
  extra: { notes: 'group file; input {value}; output is the returned value (tagged: undefined, NaN, Infinity, -0 may appear, also nested in a composite result, where an undefined property equals an absent one). A composite called with undefined (not null) throws a plain TypeError "Cannot read properties of undefined (reading \'<first key>\')" (throws.class TypeError, no code). The actor transformer copies `source` and `workspaceMemberId` untouched. rows with "expressible": false hold a function value.' },
}, rows);
