// Golden rows for Q-027 nested_relation_query_args: extractNestedRelationQueryArgs and the two order-by arg processors
// (OrderByArgProcessorService / OrderByWithGroupByArgProcessorService .process), from upstream's real code.
//   node gen_part2_nested_args.js        (needs tools/upstream_part2.cjs: PIN_MODULES=... node build_part2.js)
// File written: ../nested-relation-query-args.json
// An argument whose value is undefined is a PRESENT key (Object.keys lists it): the tagged undefined value is kept in `input`.
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const { rng, row, writeGolden, nonJson } = require('./lib.js');
const U = require('./upstream_part2.cjs');

const r = rng('part2-nested-args');
const pick = r.pick;
const rows = [];
const addExtract = (args) => rows.push(row({ graphqlArguments: args }, () => U.extractNestedRelationQueryArgs(args), { function: 'extractNestedRelationQueryArgs', expressible: !nonJson(args) }));

const filters = [undefined, null, {}, { status: { eq: 'OPEN' } }, { and: [{ a: { eq: 1 } }] }, [], [{}], 'x', '', 5, 0, true, false, NaN, { a: undefined }.a];
const orderBys = [undefined, null, [], [{ dueAt: 'AscNullsLast' }], { dueAt: 'DescNullsLast' }, {}, [{}, { a: 'AscNullsFirst' }], 'name', '', 5, true, false, [null], [[]]];
const firsts = [undefined, null, 0, 1, 5, 100, 1e21, 1.0, 2.5, -1, -0, -0.5, '5', '', true, false, NaN, Infinity, -Infinity, [], {}, [1]];
const others = [['after', 'cursor'], ['before', 'cursor'], ['last', 2], ['offset', 1], ['last', undefined], ['offset', null], ['limit', 5], ['Filter', {}], ['filter ', {}], ['orderby', []], ['__proto__', 1], ['constructor', 1], ['toString', 1], ['', 1], ['0', 1], ['first2', 1], ['nestedRelationQueryArgsByFieldName', {}]];

// spec inputs
addExtract({});
addExtract({ filter: { status: { eq: 'OPEN' } }, orderBy: [{ dueAt: 'AscNullsLast' }], first: 1 });
addExtract({ orderBy: { dueAt: 'DescNullsLast' } });
addExtract({ first: 0 });
addExtract({ filter: null, orderBy: null, first: null });
addExtract({ after: 'cursor', before: 'cursor', last: 2, offset: 1, filter: undefined });
for (const a of [{ filter: [] }, { filter: 'x' }, { orderBy: 'name' }, { first: '5' }, { first: -1 }, { first: 2.5 }, { limit: 5 }]) addExtract(a);
// every value alone, then combined
for (const f of filters) addExtract({ filter: f });
for (const o of orderBys) addExtract({ orderBy: o });
for (const f of firsts) addExtract({ first: f });
for (const [k, v] of others) { addExtract({ [k]: v }); addExtract({ filter: {}, [k]: v }); addExtract({ [k]: v, first: 'bad' }); addExtract({ first: 'bad', [k]: v }); }
for (let i = 0; i < 220; i++) {
  const args = {};
  const order = ['filter', 'orderBy', 'first', 'x'];
  for (const k of order.sort(() => r.rnd() - 0.5)) {
    if (r.rnd() < 0.55) continue;
    if (k === 'filter') args.filter = pick(filters);
    else if (k === 'orderBy') args.orderBy = pick(orderBys);
    else if (k === 'first') args.first = pick(firsts);
    else { const [kk, vv] = pick(others); args[kk] = vv; }
  }
  addExtract(args);
}
// the processors
for (const o of [...orderBys, 'x', { a: 1 }]) {
  rows.push(row({ orderBy: o }, () => new U.OrderByArgProcessorService().process({ orderBy: o }), { function: 'OrderByArgProcessorService.process' }));
  rows.push(row({ orderBy: o }, () => new U.OrderByWithGroupByArgProcessorService().process({ orderBy: o }), { function: 'OrderByWithGroupByArgProcessorService.process' }));
}
writeGolden('nested-relation-query-args', {
  source: 'packages/twenty-server/src/engine/api/common/common-nested-relations-processor/utils/extract-nested-relation-query-args.util.ts, common-args-processors/order-by-arg-processor/order-by-arg-processor.service.ts, common-args-processors/order-by-with-group-by-arg-processor/order-by-with-group-by-arg-processor.service.ts',
  function: 'extractNestedRelationQueryArgs | OrderByArgProcessorService.process | OrderByWithGroupByArgProcessorService.process',
  extra: { notes: 'group file; extract input {graphqlArguments}: a property whose value is the tagged undefined is a PRESENT key (Object.keys lists it, so an unknown name with an undefined value still throws); output {filter?, orderBy?, first?} (undefined = absent); throws CommonQueryRunnerException (message, code INVALID_QUERY_INPUT, userFriendlyMessage "An error occurred."). The processors take {orderBy} and return it, wrapped in a list when it is a defined non-array. rows with "expressible": false hold a function value.' },
}, rows);
