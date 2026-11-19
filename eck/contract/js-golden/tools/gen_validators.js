// Golden data for Q-018 (filter operators) and Q-019 (simple field validators).
const { rng, row, writeGolden, CH, U, nonJson } = require('./lib.js');
const { CR, LF, TAB, BS } = CH;

const TYPES = ['ACTOR', 'ADDRESS', 'ARRAY', 'BOOLEAN', 'CURRENCY', 'DATE', 'DATE_TIME', 'EMAILS', 'FILES', 'FULL_NAME', 'LINKS', 'MORPH_RELATION', 'MULTI_SELECT', 'NUMBER', 'NUMERIC', 'PHONES', 'POSITION', 'RATING', 'RAW_JSON', 'RELATION', 'RICH_TEXT', 'SELECT', 'TEXT', 'TS_VECTOR', 'UUID'];
const OPS = ['eq', 'neq', 'gt', 'gte', 'lt', 'lte', 'in', 'is', 'like', 'ilike', 'startsWith', 'endsWith', 'containsAny', 'containsIlike', 'isEmptyArray', 'search', 'gtField', 'gteField', 'ltField', 'lteField', 'bogus'];

// ============ Q-018 =============================================================================
{
  const r = rng('filter-operators');
  const rows = [];
  for (const t of TYPES) rows.push(row({ fieldType: t }, () => U.getOperatorsForFieldType(t), { function: 'getOperatorsForFieldType' }));
  const numStrs = ['42', '-3.14', '1.5', 'not-a-number', '', ' 7 ', '12abc', '1e3', '1e21', '0x10', 'Infinity', 'InfinityX', '-Infinity', '.5', '5.', '-0', '0', '99999999999999999999', '12345678901234567890', '9223372036854775807', '9223372036854775808', '-9223372036854775809', '1e400', '1e-7', '0.1', '3.0', '1_000', '0b1', CH.BOM + '5', CH.NEL + '5', LF + '7', 'NaN', '+5', '--5'];
  const others = [42, 0, -0, 1.5, NaN, Infinity, true, null, undefined, [], ['1'], { a: 1 }, 1e21];
  for (const t of ['NUMBER', 'NUMERIC', 'POSITION']) for (const v of [...numStrs, ...others]) rows.push(row({ value: v, fieldType: t }, () => U.parseNumberValue(v, t), { function: 'parseNumberValue' }));
  for (const t of TYPES) for (const o of OPS) rows.push(row({ operator: o, fieldMetadata: { type: t }, fieldName: 'fld' }, () => U.validateOperatorForFieldTypeOrThrow(o, { type: t }, 'fld'), { function: 'validateOperatorForFieldTypeOrThrow' }));
  for (const [t, o, n] of [['TEXT', 'like', 'Name'], ['NUMBER', 'ilike', 'a b'], ['BOOLEAN', 'gt', "O'Brien"], ['RELATION', 'containsAny', '']]) rows.push(row({ operator: o, fieldMetadata: { type: t }, fieldName: n }, () => U.validateOperatorForFieldTypeOrThrow(o, { type: t }, n), { function: 'validateOperatorForFieldTypeOrThrow' }));
  const vals = ['', 'a', 5, 0, true, false, null, undefined, [], ['a'], [1, 2], {}, { a: 1 }, NaN, 'NULL', 'NOT_NULL', 'null', 'NULLX'];
  for (const v of vals) {
    for (const [o, n] of [['ilike', 'name'], ['like', 'x y'], ['startsWith', "it's"]]) rows.push(row({ value: v, operator: o, fieldName: n }, () => U.validateStringOperatorValueOrThrow(v, o, n), { function: 'validateStringOperatorValueOrThrow' }));
    for (const [o, n] of [['in', 'name'], ['containsAny', 'tags']]) rows.push(row({ value: v, operator: o, fieldName: n }, () => U.validateArrayOperatorValueOrThrow(v, o, n), { function: 'validateArrayOperatorValueOrThrow' }));
    rows.push(row({ value: v, fieldName: 'tags' }, () => U.validateIsEmptyArrayOperatorValueOrThrow(v, 'tags'), { function: 'validateIsEmptyArrayOperatorValueOrThrow' }));
    rows.push(row({ value: v }, () => U.validateIsOperatorFilterValueOrThrow(v), { function: 'validateIsOperatorFilterValueOrThrow' }));
  }
  writeGolden('filter-operators', { source: 'packages/twenty-server/src/engine/api/common/common-args-processors/filter-arg-processor/utils/*.util.ts', function: 'getOperatorsForFieldType | parseNumberValue | validateOperatorForFieldTypeOrThrow | validateStringOperatorValueOrThrow | validateArrayOperatorValueOrThrow | validateIsEmptyArrayOperatorValueOrThrow | validateIsOperatorFilterValueOrThrow', extra: { notes: 'group file. throws.userFriendlyMessage is the lingui template INTERPOLATED (what the user reads): e.g. Invalid filter: "in" operator requires an array. parseNumberValue results may be NaN (tagged) and may exceed 2^63. validators return undefined on success (tagged).' } }, rows);
}

// ============ Q-019 =============================================================================
{
  const r = rng('validate-simple-fields');
  const UU = '20202020-ef5a-4822-9e08-cf6e4a4dcd6b';
  const jsonVals = [null, true, false, 0, 1, -1, 3.14, 42, 1e21, 1e-7, 12345678901234567890, '', ' ', 'abc', '1', '12abc', '0x10', ' 5 ', 'true', UU, UU.toUpperCase(), '550e8400-e29b-41d4-a716-446655440000', 'not-a-uuid', '{"a":1}', '[1]', 'not json', 'null', '"s"', '123', "it's", 'say "hi"', "it's \"q\" `b`", 'a' + TAB + 'b', 'a' + CR + 'b', 'a' + LF + 'b', 'a' + BS + 'b', 'a' + CH.NUL + 'b', CH.E_ACUTE + CH.CJK + CH.EMOJI, 'x'.repeat(120),
    [], [1], ['a'], ['a', 'b'], ['a', 1], [null], ["it's"], [[]], [{}], ['a', { key: 'value' }, 'b'], ['x'.repeat(30), 'y'.repeat(30), 'z'.repeat(30)], [1, 2, 3, 4, 5, 6, 7], ['a', 'b', 'c', 'd', 'e', 'f', 'g'],
    {}, { a: 1 }, { key: 'value' }, { a: { b: { c: { d: 1 } } } }, { $x: 1 }, { 'a-b': 1 }, { alpha: 'aaaaaaaaaaaa', beta: 'bbbbbbbbbbbbbb', gamma: 'cccccccccccccc', delta: 'dddddddddddd', e: 'eeeeee' }, { key: 'value', nested: { prop: 123 } }];
  const special = [undefined, NaN, Infinity, -Infinity, -0, () => {}];
  const vals = [...special, ...jsonVals];
  const opts = [undefined, ['a', 'b'], [], ['abc', 'x'], ['a,b', "it's"]];
  const fns = {
    validateTextFieldOrThrow: (v, o) => U.validateTextFieldOrThrow(v, 'testField'),
    validateBooleanFieldOrThrow: (v, o) => U.validateBooleanFieldOrThrow(v, 'testField'),
    validateNumberFieldOrThrow: (v, o) => U.validateNumberFieldOrThrow(v, 'testField'),
    validateNumericFieldOrThrow: (v, o) => U.validateNumericFieldOrThrow(v, 'testField'),
    validateUUIDFieldOrThrow: (v, o) => U.validateUUIDFieldOrThrow(v, 'testField'),
    validateRawJsonFieldOrThrow: (v, o) => U.validateRawJsonFieldOrThrow(v, 'testField'),
    validateArrayFieldOrThrow: (v, o) => U.validateArrayFieldOrThrow(v, 'testField'),
    validateRatingAndSelectFieldOrThrow: (v, o) => U.validateRatingAndSelectFieldOrThrow(v, 'testField', o),
    validateMultiSelectFieldOrThrow: (v, o) => U.validateMultiSelectFieldOrThrow(v, 'testField', o),
    validateOverriddenPositionFieldOrThrow: (v, o) => U.validateOverriddenPositionFieldOrThrow(v, 'testField'),
  };
  const rows = [];
  for (const [name, f] of Object.entries(fns)) {
    const withOpts = name === 'validateRatingAndSelectFieldOrThrow' || name === 'validateMultiSelectFieldOrThrow';
    for (const v of vals) for (const o of (withOpts ? opts : [undefined])) {
      const input = withOpts ? { value: v, fieldName: 'testField', options: o } : { value: v, fieldName: 'testField' };
      rows.push(row(input, () => f(v, o), { function: name, expressible: !nonJson(v) }));
    }
  }
  // the three position spec cases that the model dropped, spelled out
  writeGolden('validate-simple-fields', { source: 'packages/twenty-server/src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-{text,boolean,number,numeric,uuid,raw-json,array,rating-and-select,multi-select,overridden-position}-field-or-throw.util.ts', function: 'ten validators (row.function names each)', extra: { notes: 'group file. Rows with "expressible": false carry a function value (the two spec cases the queue allows to drop). throws.message embeds util.inspect(value). Rating/multi rows carry options (undefined = missing option list). Success outputs are the returned value (tagged undefined/NaN possible). The position rows with input undefined/NaN, an array and an object are the three spec cases missing from the Rust tests.' } }, rows);
}
