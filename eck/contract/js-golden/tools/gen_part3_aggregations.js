// Golden rows for Q-029 available_aggregations: getAvailableAggregationsFromObjectFields,
// getSubfieldsForAggregateOperation and isFieldMetadataDateKind from upstream's real code (bundle_part3.ts).
//   node gen_part3_aggregations.js        (needs tools/upstream_part3.cjs: PIN_MODULES=... node build_part3.js)
// File written: ../available-aggregations.json
// The aggregation record is an object whose KEY ORDER is the schema's field order and a later assignment to an
// existing key overwrites in place: the output is therefore written as an array of [key, value] pairs.
// GraphQLInt / GraphQLFloat / GraphQLISODateTime are written as their `name` (`Int`, `Float`, `DateTime`).
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const { rng, row, writeGolden } = require('./lib.js');
const U = require('./upstream_part3.cjs');

const r = rng('part3-aggregations');
const pick = r.pick;
const rows = [];

const TYPES = ['ACTOR', 'ADDRESS', 'ARRAY', 'BOOLEAN', 'CURRENCY', 'DATE', 'DATE_TIME', 'EMAILS', 'FILES', 'FULL_NAME', 'LINKS', 'MORPH_RELATION', 'MULTI_SELECT', 'NUMBER', 'NUMERIC', 'PHONES', 'POSITION', 'RATING', 'RAW_JSON', 'RELATION', 'RICH_TEXT', 'SELECT', 'TEXT', 'TS_VECTOR', 'UUID'];
const ODD_TYPES = ['', 'text', 'Number', 'UNKNOWN', 'constructor', '__proto__', 'toString', 'NUMBER ', 'DATE-TIME'];
const NAMES = ['name', 'Name', 'amount', 'price', 'priceAmountMicros', 'createdAt', 'deletedAt', 'id', 'totalCount', 'a', 'A', '', 'x y', 'ünï', 'éa', 'ßeta', '9lives', '__proto__', 'constructor', 'hasOwnProperty', 'toString', 'valueOf', 'emptyA', 'UniqueValuesA', 'AmountMicros', 'maxPrice', 'min', 'countEmpty', 'rating', 'isActive', 'closeDate', 'full_name', 'x'.repeat(40), 'name x'];

const run = (fields) => U.getAvailableAggregationsFromObjectFields(fields.map((f) => ({ ...f })));
const encodeResult = (acc) => Object.entries(acc).map(([key, value]) => {
  const out = { ...value, type: value.type.name };
  // fromSubFields / subFieldForNumericOperation are absent keys when undefined: keep them as undefined values
  return [key, out];
});
const addAgg = (fields) => rows.push(row({ fields }, () => encodeResult(run(fields)), { function: 'getAvailableAggregationsFromObjectFields' }));
const field = (name, type) => ({ name, type });

// the spec of upstream has none for this function: one field of every type, alone
for (const type of TYPES) addAgg([field('amount', type)]);
for (const type of ODD_TYPES) addAgg([field('amount', type)]);
addAgg([]);
// every type with every name
for (const name of NAMES) for (const type of ['TEXT', 'NUMBER', 'CURRENCY', 'DATE', 'BOOLEAN', 'RATING', 'FULL_NAME', 'RELATION']) addAgg([field(name, type)]);
// one list with all types, in the declaration order and reversed
addAgg(TYPES.map((t) => field(t.toLowerCase(), t)));
addAgg(TYPES.map((t) => field(t.toLowerCase(), t)).reverse());
// collisions: same capitalised name, and a CURRENCY `price` against a NUMBER `priceAmountMicros`
addAgg([field('name', 'TEXT'), field('Name', 'NUMBER')]);
addAgg([field('Name', 'NUMBER'), field('name', 'TEXT')]);
addAgg([field('price', 'CURRENCY'), field('priceAmountMicros', 'NUMBER')]);
addAgg([field('priceAmountMicros', 'NUMBER'), field('price', 'CURRENCY')]);
addAgg([field('price', 'CURRENCY'), field('price', 'NUMBER'), field('price', 'DATE')]);
addAgg([field('a', 'DATE'), field('a', 'TEXT')]);
addAgg([field('a', 'RATING'), field('A', 'BOOLEAN'), field('a', 'EMAILS')]);
addAgg([field('totalCount', 'NUMBER'), field('id', 'UUID')]);
// seeded random lists
for (let i = 0; i < 260; i++) {
  const n = r.int(7);
  const fields = Array.from({ length: n }, () => field(r.rnd() < 0.12 ? pick(NAMES) : pick(['a', 'b', 'c', 'name', 'Name', 'price', 'amount']) + (r.rnd() < 0.2 ? pick(['', 'X', 'AmountMicros']) : ''), r.rnd() < 0.05 ? pick(ODD_TYPES) : pick(TYPES)));
  addAgg(fields);
}

// getSubfieldsForAggregateOperation
for (const type of [...TYPES, ...ODD_TYPES, undefined, null, 5]) {
  rows.push(row({ fieldType: type }, () => U.getSubfieldsForAggregateOperation(type), { function: 'getSubfieldsForAggregateOperation' }));
}

// isFieldMetadataDateKind: the four cases of the spec first
for (const type of ['DATE', 'DATE_TIME', 'TEXT', undefined, ...TYPES, ...ODD_TYPES, null, 0, 'date']) {
  rows.push(row({ fieldType: type }, () => U.isFieldMetadataDateKind(type), { function: 'isFieldMetadataDateKind' }));
}

writeGolden('available-aggregations', {
  source: 'packages/twenty-server/src/engine/api/graphql/workspace-schema-builder/utils/get-available-aggregations-from-object-fields.util.ts, packages/twenty-server/src/engine/twenty-orm/utils/get-subfields-for-aggregate-operation.util.ts, packages/twenty-shared/src/utils/fieldMetadata/isFieldMetadataDateKind.ts',
  function: 'getAvailableAggregationsFromObjectFields | getSubfieldsForAggregateOperation | isFieldMetadataDateKind',
  extra: { notes: 'group file (row.function). getAvailableAggregationsFromObjectFields: input {fields: [{name, type}]}, output the record as an ARRAY of [key, value] in JS own-key order (a repeated key overwrites in place and keeps its first position); each value has type (the GraphQL scalar NAME: Int | Float | DateTime), description, fromField, fromFieldType, aggregateOperation and, when upstream sets them, fromSubFields / subFieldForNumericOperation (an absent or undefined member is the tag undefined). getSubfieldsForAggregateOperation: input {fieldType}, output the list or undefined. isFieldMetadataDateKind: input {fieldType} (the value may be undefined / null / a number), output a boolean.' },
}, rows);
