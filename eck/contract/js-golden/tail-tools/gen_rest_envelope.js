// Golden data for Q-051 (rest_find_many_envelope): the REAL RestApiFindManyHandler.parseRequestArgs / formatRestResponse
// (private methods, called on a prototype-only instance; the framework classes the handler imports are stubbed by
// tail-tools/stub_q051_base.ts, see tail-tools/README.md) and pickRestResponseFields.
//   BUNDLE_ENTRY=bundle_q051.ts EXTRA_ALIAS=... UPSTREAM_CJS=... node build.js ; node gen_rest_envelope.js
const { rng, row, writeGolden } = require('./lib.js');
const { U } = require('./lib.js');

const handler = Object.create(U.RestApiFindManyHandler.prototype);
const r = rng('tail-rest-envelope');

// ---- parseRequestArgs: clean query values (no CR / U+2028 / lone surrogates: those are known-defect classes of the first
// part of the crate and are covered by the supervisor's own golden files of the parsers)
const limits = [undefined, '5', '0', '1', '60', '200', '201', '1000', '', 'abc', '-1', '3.5', '1e2', ' 7', '0x10'];
const depths = [undefined, '0', '1', '2', '3', 'x', '', '-1'];
const orderBys = [undefined, 'position[AscNullsFirst]', 'name[DescNullsLast]', 'name[AscNullsLast],id[DescNullsFirst]', 'createdAt', 'name', 'name[Bad]', 'name,position[AscNullsFirst]', 'fullName.firstName[AscNullsLast]', ''];
const filters = [undefined, 'name[eq]:Ann', 'and(name[eq]:Ann,age[gt]:3)', 'or(a[in]:[1,2],b[is]:NULL)', 'not(id[eq]:5)', 'name[ilike]:"%x%"', 'bad', 'name[eq]', 'and(', 'deletedAt[is]:NOT_NULL', 'createdAt[gte]:"2026-01-01T00:00:00Z"', ''];
const cursors = [undefined, 'abc', 'eyJpZCI6IjEifQ', '', ['a', 'b']];
const viewIds = [undefined, undefined, '20202020-e29b-41d4-a716-446655440000', '', 5];
const fieldsQ = [undefined, 'id,name', 'name', ' name , name ,id', ['a', 'b,c'], '', ' , ', ['a', 5], 'a,,b', 7, 'id'];
const rows = [];
for (let i = 0; i < 900; i++) {
  const query = {};
  const put = (k, v) => { if (v !== undefined) query[k] = v; };
  // mostly valid values so that the parsers' errors do not hide the composition (the error rows still occur)
  const mostly = (good, bad) => (r.rnd() < 0.8 ? r.pick(good) : r.pick(bad));
  put('limit', mostly(limits.filter((x) => !['abc', '-1'].includes(x)), limits)); put('depth', mostly([undefined, '0', '1', ''], depths)); put('order_by', mostly(orderBys.filter((x) => x !== 'name[Bad]'), orderBys)); put('filter', mostly(filters.filter((x) => ['name[eq]:Ann', 'and(name[eq]:Ann,age[gt]:3)', 'or(a[in]:[1,2],b[is]:NULL)', 'not(id[eq]:5)', 'name[ilike]:"%x%"', 'deletedAt[is]:NOT_NULL', undefined, ''].includes(x)), filters));
  put('starting_after', r.pick(cursors)); put('ending_before', r.pick(cursors)); put('view_id', r.pick(viewIds)); put('fields', mostly(fieldsQ.filter((x) => [undefined, 'id,name', 'name', ' name , name ,id', 'a,,b', 'id'].includes(x) || (Array.isArray(x) && x[1] === 'b,c')), fieldsQ));
  rows.push(row({ query }, () => handler.parseRequestArgs({ query }), { function: 'parseRequestArgs' }));
}
for (const query of [{}, { limit: '5', ending_before: 'abc' }, { limit: '5', starting_after: 'abc' }, { limit: '5', starting_after: 'abc', ending_before: 'def' }, { ending_before: '' }, { fields: 'id,name', depth: '1' }]) rows.push(row({ query }, () => handler.parseRequestArgs({ query }), { function: 'parseRequestArgs' }));

// ---- formatRestResponse
const recs = () => {
  const n = r.int(4); const out = [];
  for (let i = 0; i < n; i++) {
    const rec = {};
    if (r.rnd() < 0.9) rec.id = r.pick(['a', 'b', 'c-' + i, null, 5]);
    for (const k of ['name', 'position', 'companyId', 'emails', 'company', 'jobTitle', 'hidden']) if (r.rnd() < 0.6) rec[k] = r.pick(['x', 3, null, { primaryEmail: 'e' }, { id: 'c', name: 'Co' }, true, [1, 2], undefined]);
    out.push(rec);
  }
  return out;
};
// CommonSelectedFields: relations are the members with a selection of their own
const split = (s) => { const out = { fields: {}, relations: {}, aggregates: [] }; for (const [k, v] of Object.entries(s)) out[v === true ? 'fields' : 'relations'][k] = v; return out; };
const sel = () => { const s = {}; for (const k of ['name', 'position', 'companyId', 'emails', 'company', 'id', 'totalCount', 'zzz']) if (r.rnd() < 0.5) s[k] = r.pick([true, { id: true, name: true }]); return split(s); };
const aggs = [undefined, {}, { totalCount: 5 }, { totalCount: '12' }, { totalCount: null }, { totalCount: 0 }, { totalCount: '' }, { totalCount: 'abc' }, { totalCount: 1.5 }, { totalCount: true }, { totalCount: '0x10' }, { totalCount: ' 3 ' }, { other: 1 }, { totalCount: undefined }, { totalCount: 9007199254740993 }, { totalCount: '9007199254740993' }];
const pageInfos = [{ hasNextPage: false, hasPreviousPage: false, startCursor: null, endCursor: null }, { hasNextPage: true, hasPreviousPage: false, startCursor: 'a', endCursor: 'b' }, { hasNextPage: false }, {}];
for (let i = 0; i < 400; i++) {
  const input = { records: recs(), aggregatedValues: r.pick(aggs), objectNamePlural: r.pick(['people', 'companies', 'opportunities', '__proto__', 'constructor', '']), pageInfo: r.pick(pageInfos), selectedFields: sel() };
  rows.push(row(input, () => handler.formatRestResponse(input), { function: 'formatRestResponse' }));
}

// ---- pickRestResponseFields (spec input first)
const specRecord = { id: 'record-id', jobTitle: 'Engineer', position: 3, emails: { primaryEmail: 'test@example.com' }, companyId: 'company-id', company: { id: 'company-id', name: 'Company' } };
const specSel = split({ jobTitle: true, companyId: true, company: { id: true, name: true } });
rows.push(row({ record: specRecord, selectedFields: specSel }, () => U.pickRestResponseFields({ record: specRecord, selectedFields: specSel }), { function: 'pickRestResponseFields' }));
for (let i = 0; i < 300; i++) {
  const record = recs()[0] ?? {}; const selectedFields = sel();
  rows.push(row({ record, selectedFields }, () => U.pickRestResponseFields({ record, selectedFields }), { function: 'pickRestResponseFields' }));
}
// a record whose id is selected too, and one without an id
for (const record of [{ id: 'a', name: 'n' }, { name: 'n', id: 'a' }, { name: 'n' }, {}, { id: undefined, name: 'n' }]) for (const selectedFields of [{ id: true }, { name: true }, {}, { id: true, name: true }].map(split)) rows.push(row({ record, selectedFields }, () => U.pickRestResponseFields({ record, selectedFields }), { function: 'pickRestResponseFields' }));

writeGolden('tail-rest-envelope', { source: 'packages/twenty-server/src/engine/api/rest/core/handlers/rest-api-find-many.handler.ts (parseRequestArgs, formatRestResponse, real methods) + rest/core/utils/pick-rest-response-fields.util.ts', function: 'parseRequestArgs | formatRestResponse | pickRestResponseFields', extra: { notes: 'parseRequestArgs input {query}: output {requestedFields (tagged Set or undefined), filter, orderBy, first, last, before, after, depth}; formatRestResponse input is the argument object; pickRestResponseFields {record, selectedFields}. Clean query values only (no CR / U+2028 / lone surrogates). The framework base classes the handler extends are stubbed (tail-tools/stub_q051_base.ts).' } }, rows);
