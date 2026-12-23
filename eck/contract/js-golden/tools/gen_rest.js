// Golden data for the REST input parsers: Q-006, Q-007, Q-009, Q-010, Q-011 (and Q-003's string helpers).
const fs = require('fs');
const { rng, row, writeGolden, CH, U, nonJson } = require('./lib.js');
const { CR, LS, PS, LF, BS } = CH;
const NAME = (f) => ({ source: 'packages/twenty-server/src/engine/api/rest/input-request-parsers/' + f.source, function: f.function, extra: f.extra });

// ============ Q-006 rest_filter_tokenizer =====================================================
{
  const r = rng('rest-filter-tokenizer');
  const toks = ['a', 'b.c', 'name', 'x', '1', 'and(', 'or(', 'not(', ')', '(', ',', '[eq]:', '[in]:', '[is]:', '[gt]:', '[ilike]:', '"', "'", '[', ']', ':', '.', 'v', 'NULL', ' ', CH.E_ACUTE, '{', '}', BS, LF];
  const withLs = [...toks, CR, LS, PS];
  const fixed = ['', 'a[eq]:1', 'and(a[eq]:1)', 'or(a[eq]:1,b[eq]:2)', 'not(a[eq]:1)', 'and(or(a[eq]:1))', 'or(a[eq]:1)and(b[eq]:2)', 'a[eq]:"x,y"', "a[eq]:'x,y'", 'a[in]:["x,y","z"]', 'a[eq]:"', "a[eq]:'", '((', '))', '(a', 'a)', 'and()', 'and(,)', 'and(a[eq]:1,)', 'a[eq]:O' + "'" + 'Brien',
    'or(a[eq]:x' + CR + 'y)', 'or(a[eq]:x' + LS + 'y)', 'or(a[eq]:x' + PS + 'y)', 'and(' + CR + ')', 'or(' + LS + ')', 'not(a' + CR + 'b)', 'a[eq]:x' + CR, 'a[eq]:x' + LS + 'y', 'and(a[eq]:1' + CR + ',b[eq]:2)', 'or(a[eq]:x' + LF + 'y)', 'and(a[eq]:1,or(b[eq]:2' + CR + ',c[eq]:3))'];
  const ins = [...fixed];
  for (let i = 0; i < 700; i++) ins.push(r.str(r.rnd() < 0.5 ? withLs : toks, 10));
  const rows = [];
  const fns = {
    addDefaultConjunctionIfMissing: (s) => U.addDefaultConjunctionIfMissing(s),
    checkFilterQuery: (s) => U.checkFilterQuery(s),
    parseFilterContent: (s) => U.parseFilterContent(s),
    splitFilterArrayItems: (s) => U.splitFilterArrayItems(s),
    isWrappedInSingleRootConjunction: (s) => U.isWrappedInSingleRootConjunction(s),
  };
  const per = { addDefaultConjunctionIfMissing: 450, checkFilterQuery: 450, parseFilterContent: 350, splitFilterArrayItems: 250, isWrappedInSingleRootConjunction: 400 };
  for (const [name, fn] of Object.entries(fns)) {
    for (const s of ins.slice(0, per[name])) rows.push(row(s, () => fn(s), { function: name }));
  }
  writeGolden('rest-filter-tokenizer', { source: 'packages/twenty-server/src/engine/api/rest/input-request-parsers/filter-parser-utils/{add-default-conjunction,check-filter-query,is-wrapped-in-single-root-conjunction,parse-filter-content}.util.ts + packages/twenty-shared/src/utils/filter/split-filter-array-items.ts', function: 'addDefaultConjunctionIfMissing | checkFilterQuery | parseFilterContent | splitFilterArrayItems | isWrappedInSingleRootConjunction', extra: { notes: 'group file: every row names its function; checkFilterQuery returns undefined on success (tagged)' } }, rows);
}

// ============ Q-007 rest_filter_parser =========================================================
{
  const r = rng('rest-filter-parser');
  const toks = ['a', 'b.c', 'name', 'x', '1', 'and(', 'or(', 'not(', ')', '(', ',', '[eq]:', '[in]:', '[containsAny]:', '[is]:', '[gt]:', '[ilike]:', '[approx]:', '"', "'", '[', ']', ':', '.', 'v', 'NULL', ' ', CH.E_ACUTE, '{', '}', BS, LF];
  const withLs = [...toks, CR, LS, PS];
  const fixed = ['a[eq]:1', 'a[eq]:"x"', 'a[eq]:"', "a[eq]:'", 'a[in]:["]', "a[in]:[']", 'a[in]:[]', 'a[in]:[1,2]', 'a[in]:["a,b","c"]', 'a[in]:x', 'a[in]:[x', 'and(a[eq]:1,b[eq]:2)', 'not(a[eq]:1)', 'not(a[eq]:1,b[eq]:2)', 'not()', 'not(,)', 'and()', 'a.b.c[eq]:1', 'a[eq]:b]:c', 'price[gte]:10', 'a[approx]:1', 'a:1', '[eq]:1', 'a[eq]:', 'a[]:1',
    'a[eq]:x' + CR, 'a[eq]:x' + LS + 'y', 'a[eq]:x' + PS, 'or(a[eq]:x' + CR + 'y)', 'and(a[eq]:1' + LS + ',b[eq]:2)', CR + 'a[eq]:1', 'a' + CR + '[eq]:1', 'a[eq]:1' + LF + 'b', 'a[eq]:1' + LF];
  const ins = [...fixed];
  for (let i = 0; i < 1100; i++) ins.push(r.str(r.rnd() < 0.55 ? withLs : toks, 10));
  const rows = [];
  for (const s of ins.slice(0, 1000)) rows.push(row({ query: { filter: s } }, () => U.parseFilterRestRequest({ query: { filter: s } }), { function: 'parseFilterRestRequest' }));
  for (const bad of [undefined, null, 5, true, ['a[eq]:1'], { a: 1 }]) rows.push(row({ query: { filter: bad } }, () => U.parseFilterRestRequest({ query: { filter: bad } }), { function: 'parseFilterRestRequest' }));
  rows.push(row({ query: {} }, () => U.parseFilterRestRequest({ query: {} }), { function: 'parseFilterRestRequest' }));
  for (const s of ins.slice(0, 500)) rows.push(row(s, () => U.parseFilter(s), { function: 'parseFilter' }));
  for (const s of ins.slice(0, 400)) rows.push(row(s, () => U.parseBaseFilter(s), { function: 'parseBaseFilter' }));
  // formatFieldValue(value, fieldType, comparator)
  const types = [undefined, 'TEXT', 'NUMBER', 'NUMERIC', 'POSITION', 'BOOLEAN', 'DATE_TIME', 'UUID'];
  const cmps = [undefined, 'eq', 'in', 'containsAny', 'is', 'gt'];
  const vals = ['', '1', '-1', '1.5', 'abc', 'a', 'true', 'True', 'TRUE', 'false', 'no', '"x"', "'x'", '"', "'", '""', '"x\'', '"a,b"', '[1,2]', '[]', '[', ']', '["a","b"]', '["a,b",\'c\']', '[1,x]', 'NULL', 'NOT_NULL', '99999999999999999999', '12345678901234567890', '9223372036854775807', '12abc', '0x10', '1e3', '1e21', 'Infinity', 'InfinityX', '-Infinity', 'NaN', ' 5 ', '.5', '5.', '0b1', '-0', CH.BOM + '5', CH.NEL + '5', '[' + '"' + ']', "['" + ']'];
  for (let i = 0; i < 1100; i++) {
    const v = r.pick(vals); const t = r.pick(types); const c = r.pick(cmps);
    rows.push(row({ value: v, fieldType: t, comparator: c }, () => U.formatFieldValue(v, t, c), { function: 'formatFieldValue' }));
  }
  writeGolden('rest-filter-parser', { source: 'packages/twenty-server/src/engine/api/rest/input-request-parsers/filter-parser-utils/{parse-filter-rest-request,parse-filter,parse-base-filter,format-field-values}.util.ts', function: 'parseFilterRestRequest | parseFilter | parseBaseFilter | formatFieldValue', extra: { notes: 'group file. parseFilterRestRequest input is the request object {query:{filter}}; formatFieldValue input is {value, fieldType, comparator} (undefined = key absent / tagged). NaN results are tagged.' } }, rows);
}

// ============ Q-009 rest_order_by_parser ========================================================
{
  const r = rng('rest-order-by-parser');
  const ob = ['a', 'b', '.', 'AscNullsFirst', 'DescNullsLast', 'AscNullsLast', 'DescNullsFirst', 'Asc', '[', ']', '[AscNullsFirst]', '[DescNullsFirst]', '[AscNullsLast]', '[DescNullsLast]', ',', 'id', 'x.y', 'constructor', 'toString', '__proto__', 'hasOwnProperty', '', ' ', '[constructor]', '[toString]', 'valueOf'];
  const fixed = ['fieldNumber', 'fieldNumber[AscNullsFirst],fieldText[DescNullsLast]', 'fieldCurrency.amountMicros', 'fieldCurrency.amountMicros[DescNullsLast],fieldText.label[AscNullsLast]', 'fieldText[invalid]', 'a[b[c]', 'a[AscNullsFirst[x]', 'a[AscNullsFirst][DescNullsLast]', 'a]b[c', 'a[AscNullsFirst]]', 'a[]', '[AscNullsFirst]', '[[DescNullsFirst]', 'a[constructor]', 'a[toString]', 'a[__proto__]', 'a.__proto__', '__proto__[AscNullsFirst]', '__proto__', 'a.__proto__.b', 'id', 'id[DescNullsFirst]', 'a,id.b', 'field.id', '', ',', ',,', 'a,,b'];
  const ins = [...fixed];
  for (let i = 0; i < 1500; i++) ins.push(r.str(ob, 7));
  const rows = [];
  for (const s of ins) rows.push(row({ query: { order_by: s } }, () => U.parseOrderByRestRequest({ query: { order_by: s } }), { function: 'parseOrderByRestRequest' }));
  for (const bad of [undefined, null, 5, ['a'], { a: 1 }]) rows.push(row({ query: { order_by: bad } }, () => U.parseOrderByRestRequest({ query: { order_by: bad } }), { function: 'parseOrderByRestRequest' }));
  rows.push(row({ query: {} }, () => U.parseOrderByRestRequest({ query: {} }), { function: 'parseOrderByRestRequest' }));
  for (const s of ins.slice(0, 120)) rows.push(row({ query: { order_by_for_records: s } }, () => U.parseOrderByForRecordsWithGroupByRestRequest({ query: { order_by_for_records: s } }), { function: 'parseOrderByForRecordsWithGroupByRestRequest' }));
  writeGolden('rest-order-by-parser', { source: 'packages/twenty-server/src/engine/api/rest/input-request-parsers/order-by-parser-utils/{parse-order-by-rest-request,utils/parse-order-by-rest-request-common,add-default-order-by-id}.util.ts', function: 'parseOrderByRestRequest | parseOrderByForRecordsWithGroupByRestRequest', extra: { notes: 'group file; input is the request object' } }, rows);
}

// ============ Q-010 rest_pagination_params =======================================================
{
  const r = rng('rest-pagination-params');
  const strs = ['', '0', '1', '2', '10', '60', '200', '201', '-1', '1.5', '1e2', '1e21', ' 5 ', '0x10', '-0x10', '0b1', '0o7', 'abc', 'Infinity', '-Infinity', '1e400', '  ', '+1', '.5', '5.', 'true', 'NaN', '99999999999999999999', '1_0', LF + '3', CH.BOM + '3', CH.NEL + '3', '-0', '0.0', '00', '1,2', '12abc'];
  const vals = [...strs, 0, 1, 2, -1, 1.5, 200, 500, 1e21, NaN, Infinity, -Infinity, -0, true, false, null, undefined, [], [5], ['3'], [1, 2], ['a'], {}, { a: 1 }];
  const rows = [];
  for (const v of vals) rows.push(row({ query: { limit: v } }, () => U.parseLimitRestRequest({ query: { limit: v } }), { function: 'parseLimitRestRequest' }));
  for (const v of vals) for (const [d, m] of [[1000, 1000], [5, 10], [60, 200]]) rows.push(row({ request: { query: { limit: v } }, defaultLimit: d, maxLimit: m }, () => U.parseLimitRestRequest({ query: { limit: v } }, d, m), { function: 'parseLimitRestRequest' }));
  rows.push(row({ request: { query: {} }, defaultLimit: 1000, maxLimit: 1000 }, () => U.parseLimitRestRequest({ query: {} }, 1000, 1000), { function: 'parseLimitRestRequest' }));
  for (const v of vals) rows.push(row({ query: { depth: v } }, () => U.parseDepthRestRequest({ query: { depth: v } }), { function: 'parseDepthRestRequest' }));
  rows.push(row({ query: {} }, () => U.parseDepthRestRequest({ query: {} }), { function: 'parseDepthRestRequest' }));
  for (const v of ['uuid', '', 5, null, undefined, ['a'], { a: 1 }, true]) {
    rows.push(row({ query: { starting_after: v } }, () => U.parseStartingAfterRestRequest({ query: { starting_after: v } }), { function: 'parseStartingAfterRestRequest' }));
    rows.push(row({ query: { ending_before: v } }, () => U.parseEndingBeforeRestRequest({ query: { ending_before: v } }), { function: 'parseEndingBeforeRestRequest' }));
  }
  writeGolden('rest-pagination-params', { source: 'packages/twenty-server/src/engine/api/rest/input-request-parsers/{limit,depth,starting-after,ending-before}-parser-utils/*.util.ts', function: 'parseLimitRestRequest | parseDepthRestRequest | parseStartingAfterRestRequest | parseEndingBeforeRestRequest', extra: { notes: 'group file; limit rows with defaultLimit/maxLimit carry {request, defaultLimit, maxLimit}, the others the request object' } }, rows);
}

// ============ Q-011 rest_flag_params ============================================================
{
  const r = rng('rest-flag-params');
  const rows = [];
  const flagVals = ['true', 'false', 'True', 'TRUE', '', '1', 'yes', true, false, 1, 0, null, undefined, [], ['true'], { a: 1 }, ' true'];
  const flagFns = { parseSoftDeleteRestRequest: ['soft_delete', U.parseSoftDeleteRestRequest], parseUpsertRestRequest: ['upsert', U.parseUpsertRestRequest], parseIncludeRecordsSampleRestRequest: ['include_records_sample', U.parseIncludeRecordsSampleRestRequest] };
  for (const [fname, [key, f]] of Object.entries(flagFns)) for (const v of flagVals) rows.push(row({ query: { [key]: v } }, () => f({ query: { [key]: v } }), { function: fname }));
  for (const v of ['20202020-e29b-41d4-a716-446655440000', '', 'x', 5, null, undefined, ['a'], { a: 1 }, true]) rows.push(row({ query: { view_id: v } }, () => U.parseViewIdRestRequest({ query: { view_id: v } }), { function: 'parseViewIdRestRequest' }));
  // fields
  const fieldVals = [undefined, null, '', ' , ', 'a', 'a,b', ' a , b , a ,, ', ['a', 'b,c'], ['a', 5], [], [''], [null], [undefined], { name: 'true' }, 5, true, ['a', ['b']], 'a' + CH.NEL, CH.BOM + 'a', ['a' + CH.BOM], CH.NBSP + 'a' + CH.NBSP, 'a' + CH.TAB, 'a,' + CH.LF + 'b', CH.ZWSP, 'a b', 'a,a,a', ['a', 'a']];
  for (const v of fieldVals) rows.push(row({ query: { fields: v } }, () => U.parseFieldsRestRequest({ query: { fields: v } }), { function: 'parseFieldsRestRequest' }));
  const ws = [' ', CH.TAB, CH.NBSP, CH.BOM, CH.NEL, CH.LS, CH.ZWSP, ',', 'a', 'b'];
  for (let i = 0; i < 150; i++) { const v = r.str(ws, 8); rows.push(row({ query: { fields: v } }, () => U.parseFieldsRestRequest({ query: { fields: v } }), { function: 'parseFieldsRestRequest' })); }
  // aggregate / group_by
  const jsonish = [undefined, null, '[]', '["a","b"]', '[1,2]', '[null]', '[["a","b"],["c"]]', '[{}]', '{"a":1}', '"abc"', '42', 'null', 'not json', '["b","2","1"]', '["__proto__"]', ['a'], 5, true, { a: 1 }, '[1e999]', '["a",]', ' ["a"] ', '[1.0, 1.5, -0, 1e21]', '[true,false]', '[[]]', '["a","a"]', '[1e21,1e-7,12345678901234567890]', '["constructor","toString"]', '[{"a":1}]', '[' + '['.repeat(150) + ']'.repeat(150) + ']', '["\\ud800"]', '[{"firstField":true},{"x":{"y":true}}]'];
  for (const v of jsonish) rows.push(row({ query: { aggregate: v } }, () => U.parseAggregateFieldsRestRequest({ query: { aggregate: v } }), { function: 'parseAggregateFieldsRestRequest' }));
  for (const v of jsonish) rows.push(row({ query: { group_by: v } }, () => U.parseGroupByRestRequest({ query: { group_by: v } }), { function: 'parseGroupByRestRequest' }));
  for (const v of jsonish) rows.push(row({ query: { order_by: v } }, () => U.parseOrderByWithGroupByRestRequest({ query: { order_by: v } }), { function: 'parseOrderByWithGroupByRestRequest' }));
  rows.push(row({ query: {} }, () => U.parseGroupByRestRequest({ query: {} }), { function: 'parseGroupByRestRequest' }));
  rows.push(row({ query: {} }, () => U.parseAggregateFieldsRestRequest({ query: {} }), { function: 'parseAggregateFieldsRestRequest' }));
  rows.push(row({ query: {} }, () => U.parseOrderByWithGroupByRestRequest({ query: {} }), { function: 'parseOrderByWithGroupByRestRequest' }));
  // isDefined itself
  for (const v of [undefined, null, 0, '', false, NaN, [], {}]) rows.push(row(v, () => U.isDefined(v), { function: 'isDefined' }));
  writeGolden('rest-flag-params', { source: 'packages/twenty-server/src/engine/api/rest/input-request-parsers/{soft-delete,upsert,view-id,group-by-with-records,fields,aggregate-fields,group-by,order-by-with-group-by}-parser-utils/*.util.ts + packages/twenty-shared/src/utils/validation/isDefined.ts', function: 'parseSoftDeleteRestRequest | parseUpsertRestRequest | parseIncludeRecordsSampleRestRequest | parseViewIdRestRequest | parseFieldsRestRequest | parseAggregateFieldsRestRequest | parseGroupByRestRequest | parseOrderByWithGroupByRestRequest | isDefined', extra: { notes: 'group file; isDefined(null) is FALSE upstream (isUndefined || isNull); parseFieldsRestRequest returns a Set (tagged {"$js":"Set","values":[...]}) or undefined' } }, rows);
}
