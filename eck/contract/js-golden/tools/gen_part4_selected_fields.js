// Golden rows for Q-047 graphql_selected_fields_parser, made with the REAL collaborators only (the real
// FilterArgProcessorService, extractNestedRelationQueryArgs and getAvailableAggregationsFromObjectFields run inside
// the real GraphqlQuerySelectedFieldsParser): nothing is recorded, the Rust port replays the rows with its own three
// ports (`RealHooks`). The metadata fixtures are the ones of tail-tools/gen_gql.js (read from that file, not copied).
//   node gen_part4_selected_fields.js        (needs tools/upstream_part4.cjs)
// File written: ../selected-fields-parser-real.json
// Rows: {fixture, input: {objectId, selectedFields, isFromOneToManyRelation}, output | throws}; `aggregate` holds each
// AggregationField with its GraphQL scalar replaced by the scalar's name, and {"$js":"function"} for an
// Object.prototype member that the plain `availableAggregations` object answers.
const fs = require('fs');
const path = require('path');
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || path.join(__dirname, '..');
const { rng, row, writeGolden } = require('./lib.js');
const U = require('./upstream_part4.cjs');

const src = fs.readFileSync(path.join(__dirname, '..', 'tail-tools', 'gen_gql.js'), 'utf8');
const a = src.indexOf('const mk = (id, name, type, objectId, o = {}) =>');
const b = src.indexOf('function q047()');
// eslint-disable-next-line no-new-func
const { F47, O47, SPEC_F, SPEC_O, mapsOf, mapAggregate } = new Function(`${src.slice(a, b)}; return { F47, O47, SPEC_F, SPEC_O, mapsOf, mapAggregate };`)();

const r = rng('part4-selected-fields-real');
const { pick, int, rnd } = r;
const fixtures = { main: { flatObjectMetadatas: O47, flatFieldMetadatas: F47 }, spec: { flatObjectMetadatas: SPEC_O, flatFieldMetadatas: SPEC_F } };
const maps = { main: mapsOf(O47, F47), spec: mapsOf(SPEC_O, SPEC_F) };
const objFields = (oid) => F47.filter((f) => f.objectMetadataId === oid);
const fieldById = (id) => F47.find((f) => f.id === id);
const UUID_OK = '20202020-0000-4000-8000-000000000001';

// ---- filters over the objects of the fixture --------------------------------------------------------------------
const VALID = { NUMBER: ['1', 5, 2.5, 0], POSITION: [1, '2'], TEXT: ['a', 'Paris', ''], BOOLEAN: [true, 'true', false], UUID: [UUID_OK], DATE_TIME: ['2024-01-15T10:00:00Z'], SELECT: ['NEW', 'DONE'], MULTI_SELECT: [['NEW']] };
const OPS_BY_TYPE = { NUMBER: ['eq', 'neq', 'gt', 'gte', 'lt', 'lte', 'in', 'is'], POSITION: ['eq', 'gt', 'in', 'is'], TEXT: ['eq', 'neq', 'in', 'is', 'like', 'ilike', 'startsWith', 'endsWith'], BOOLEAN: ['eq', 'is'], UUID: ['eq', 'in', 'is'], DATE_TIME: ['eq', 'gt', 'lte', 'in', 'is', 'gtField', 'ltField'], SELECT: ['eq', 'in', 'is', 'containsAny', 'isEmptyArray'], MULTI_SELECT: ['containsAny', 'is', 'isEmptyArray'] };
const COMPOSITE = { FULL_NAME: ['firstName', 'lastName'], EMAILS: ['primaryEmail', 'additionalEmails'], PHONES: ['primaryPhoneNumber', 'primaryPhoneCountryCode'], ACTOR: ['source', 'name'], CURRENCY: ['amountMicros', 'currencyCode'], ADDRESS: ['addressCity', 'addressLat'], LINKS: ['primaryLinkUrl', 'secondaryLinks'], RICH_TEXT: ['markdown', 'blocknote'] };
const SUBTYPE = { firstName: 'TEXT', lastName: 'TEXT', primaryEmail: 'TEXT', additionalEmails: 'RAW_JSON', primaryPhoneNumber: 'TEXT', primaryPhoneCountryCode: 'TEXT', source: 'SELECT', name: 'TEXT', amountMicros: 'NUMBER', currencyCode: 'TEXT', addressCity: 'TEXT', addressLat: 'NUMBER', primaryLinkUrl: 'TEXT', secondaryLinks: 'RAW_JSON', markdown: 'TEXT', blocknote: 'RAW_JSON' };
const valueFor = (type, op, strict) => {
  if (op === 'is') return strict ? pick(['NULL', 'NOT_NULL']) : pick(['NULL', 'NOT_NULL', 'x', null]);
  if (op === 'isEmptyArray') return strict ? pick([true, false]) : pick([true, 'x']);
  if (op === 'containsAny') return strict ? ['NEW', 'x'] : pick([['NEW'], 'NEW', null]);
  if (op === 'in') { const pool = VALID[type] || ['a']; return strict ? [pick(pool).constructor === Array ? 'NEW' : pick(pool), null].slice(0, 1 + int(2)) : pick([[pick(pool)], 'x', [null], [{}]]); }
  if (op === 'gtField' || op === 'ltField') return strict ? pick(['createdAt', 'dueAt']) : pick(['createdAt', 'nope', 5, 'a.b.c', 'assignee.dueAt', '']);
  if (['like', 'ilike', 'startsWith', 'endsWith'].includes(op)) return strict ? 'a%' : pick(['a%', 5, null]);
  const pool = VALID[type] || ['a'];
  return strict ? pick(pool) : pick([pick(pool), 'bad', {}, []]);
};
const leafFilter = (type, strict) => {
  const ops = OPS_BY_TYPE[type];
  if (!ops) return { is: 'NULL' };
  if (!strict && rnd() < 0.08) return pick([{}, null, 'x', { eq: 1, neq: 2 }]);
  const op = !strict && rnd() < 0.1 ? pick(['bogus', 'eq', 'containsIlike']) : pick(ops);
  return { [op]: valueFor(type, op, strict) };
};
const genFilter = (oid, depth, strict) => {
  const fields = objFields(oid).filter((f) => !(f.type === 'MORPH_RELATION' && f.morphId === f.universalIdentifier));
  const out = {};
  for (let i = 0; i < 1 + int(2); i++) {
    const roll = rnd();
    if (roll < 0.12 && depth < 2) { out[pick(['and', 'or'])] = Array.from({ length: 1 + int(2) }, () => genFilter(oid, depth + 1, strict)); continue; }
    if (roll < 0.17 && depth < 2) { out.not = genFilter(oid, depth + 1, strict); continue; }
    if (!strict && roll < 0.24) { out[pick(['nope', 'constructor', 'toString', 'Name'])] = { eq: 1 }; continue; }
    const f = pick(fields);
    if (f.type === 'RELATION' || f.type === 'MORPH_RELATION') {
      const m2o = f.settings && f.settings.relationType === 'MANY_TO_ONE';
      if (m2o && rnd() < 0.5) { out[f.name + 'Id'] = leafFilter('UUID', strict); continue; }
      const target = f.relationTargetObjectMetadataId && objFields(f.relationTargetObjectMetadataId).length ? f.relationTargetObjectMetadataId : null;
      out[f.name] = target && depth < 1 ? genFilter(target, depth + 1, strict) : (strict ? { id: { eq: UUID_OK } } : pick([UUID_OK, null, {}]));
      continue;
    }
    if (COMPOSITE[f.type]) { const sub = pick(COMPOSITE[f.type]); out[f.name] = { [sub]: leafFilter(SUBTYPE[sub], strict) }; continue; }
    out[f.name] = leafFilter(f.type, strict);
  }
  return out;
};
const ORDERS = [[{ name: 'AscNullsFirst' }], { score: 'DescNullsLast' }, 'bad', [{ id: 'AscNullsLast' }], [{ title: 'DescNullsFirst' }, { dueAt: 'AscNullsLast' }], [{ nope: 'AscNullsFirst' }], [{ name: 'sideways' }], null, [], {}];
const FIRSTS = [1, 0, -1, 1.5, '2', 10, null, 60, 1000, 0, -0];
const genArgs = (targetObjectId, strict) => {
  const a = {};
  if (rnd() < 0.55) a.filter = rnd() < 0.85 ? genFilter(targetObjectId, 0, strict) : pick([{}, null, 'x', [], 5]);
  if (rnd() < 0.35) a.orderBy = strict ? pick([[{ name: 'AscNullsFirst' }], { score: 'DescNullsLast' }, []]) : pick(ORDERS);
  if (rnd() < 0.35) a.first = strict ? pick([1, 3, 10]) : pick(FIRSTS);
  if (rnd() < 0.06) a[pick(['last', 'after', 'offset', 'limit', 'bogus'])] = pick([1, 'c']);
  return a;
};
const subKeys = { FULL_NAME: ['firstName', 'lastName'], EMAILS: ['primaryEmail', 'additionalEmails'], PHONES: ['primaryPhoneNumber', 'primaryPhoneCountryCode', 'primaryPhoneCallingCode', 'additionalPhones'], RICH_TEXT: ['blocknote', 'markdown'], ACTOR: ['source', 'workspaceMemberId', 'name', 'context'], CURRENCY: ['amountMicros', 'currencyCode'], ADDRESS: ['addressStreet1', 'addressCity', 'addressLat'], LINKS: ['primaryLinkUrl', 'primaryLinkLabel', 'secondaryLinks'] };
const AGG_NAMES = ['totalCount', 'countEmptyCity', 'sumScore', 'avgEmployees', 'minCreatedAt', 'percentageEmptyName', 'countUniqueValuesTitle', 'maxDueAt', 'countNotEmptyId', 'unknownAgg', 'countTrueIsActive', 'countFalseIsActive', 'minSalaryAmountMicros', 'maxScore', 'countNotEmptyBio', 'sumPosition',
  'constructor', 'toString', 'valueOf', 'hasOwnProperty', '__proto__', 'isPrototypeOf', 'toLocaleString', 'propertyIsEnumerable'];
const genSel = (oid, depth, strict) => {
  const out = {};
  const fs2 = objFields(oid);
  const n = 1 + int(5);
  for (let i = 0; i < n; i++) {
    const roll = rnd();
    if (roll < 0.1) { const k = pick(strict ? AGG_NAMES.slice(0, 16) : AGG_NAMES); if (k === '__proto__') Object.defineProperty(out, k, { value: {}, enumerable: true, writable: true, configurable: true }); else out[k] = {}; continue; }
    if (roll < 0.14) { out[pick(['companyId', 'ownerId', 'accountOwnerId', 'assigneeId', 'ownerHeadId', 'morphNoTypeId', 'brokenRelId', 'unknownId'])] = pick([{}, true]); continue; }
    if (!strict && roll < 0.17) { out[pick(['unknown', '__typename', 'cursor'])] = {}; continue; }
    const f = pick(fs2);
    if (f.type === 'RELATION' || f.type === 'MORPH_RELATION') {
      if (depth > 2 || (!strict && rnd() < 0.08)) { out[f.name] = pick([true, null, 'x', {}]); continue; }
      const target = f.relationTargetObjectMetadataId && objFields(f.relationTargetObjectMetadataId).length ? f.relationTargetObjectMetadataId : 'company';
      let sub = genSel(target, depth + 1, strict);
      if (rnd() < 0.4) sub = { edges: { node: sub }, ...(rnd() < 0.4 ? { totalCount: {} } : {}) };
      if (rnd() < 0.65) sub = { __arguments: genArgs(target, strict), ...sub };
      out[f.name] = sub;
    } else if (subKeys[f.type]) {
      const o = {};
      for (let j = 0; j < 1 + int(3); j++) o[!strict && rnd() < 0.08 ? pick(['bogus', 'primaryPhoneNumberX']) : rnd() < 0.1 ? '__typename' : pick(subKeys[f.type])] = {};
      out[f.name] = !strict && rnd() < 0.05 ? {} : o;
    } else out[f.name] = pick([{}, {}, true]);
  }
  return out;
};

const rows = [];
const addCase = (c) => {
  const fx = fixtures[c.fixture]; const m = maps[c.fixture];
  rows.push(row({ objectId: c.objectId, selectedFields: c.selectedFields, isFromOneToManyRelation: c.isFromOneToManyRelation }, () => {
    const parser = new U.GraphqlQuerySelectedFieldsParser(m.objectMaps, m.fieldMaps);
    const object = fx.flatObjectMetadatas.find((o) => o.id === c.objectId);
    const res = parser.parse(c.selectedFields, object, c.isFromOneToManyRelation);
    return { ...res, aggregate: mapAggregate(res.aggregate) };
  }, { fixture: c.fixture }));
};
// the spec's two cases, then hand-picked paths that need the real collaborators
addCase({ fixture: 'spec', objectId: 'investor-lead-object-id', selectedFields: { id: true, fund: true } });
addCase({ fixture: 'spec', objectId: 'investor-lead-object-id', selectedFields: { id: true, fund: { id: true, name: true } } });
for (const name of AGG_NAMES) {
  addCase({ fixture: 'main', objectId: 'person', selectedFields: { id: {}, [name]: {} } });
  addCase({ fixture: 'main', objectId: 'company', selectedFields: { edges: { node: { id: {} } }, [name]: {} } });
}
const cases = [
  // filters: every error of the real processor reached through a nested to-many relation
  ['company', { people: { __arguments: { filter: { city: { eq: 'Paris' } } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { bogus: { eq: 1 } } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { score: { gt: 'abc' } } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { score: { gt: '5' } } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { score: { eq: 1, gt: 2 } } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { company: { name: { eq: 'x' } } } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { company: { eq: 'x' } } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { companyId: { eq: 'bad' } } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { companyId: { eq: UUID_OK } } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { createdAt: { gtField: 'createdAt' } } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { createdAt: { gtField: 'company.createdAt' } } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { name: { firstName: { eq: 'a' } } } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { name: { nope: { eq: 'a' } } } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { and: [{ city: { eq: 'a' } }, { or: [{ score: { lt: 3 } }] }] } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { and: 'x' } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { not: null } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { constructor: { eq: 1 } } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { assignedTasks: { title: { eq: 'x' } } } }, id: {} } }],
  ['company', { people: { __arguments: { filter: { assignedTasks: { assignee: { name: { firstName: { eq: 'a' } } } } } }, id: {} } }],
  ['person', { assignedTasks: { __arguments: { filter: { assignee: { city: { eq: 'x' } } } }, id: {} } }],
  ['person', { assignedTasks: { __arguments: { filter: { dueAt: { gtField: 'assignee.createdAt' } } }, id: {} } }],
  ['person', { assignedTasks: { __arguments: { filter: { dueAt: { gtField: 'dueAt' } } }, id: {} } }],
  ['person', { assignedTasks: { __arguments: { filter: { title: { eq: 5 } } }, subTasks: { __arguments: { filter: { title: { eq: 'x' } } }, id: {} } } }],
  ['person', { assignedTasks: { __arguments: { first: 2 }, subTasks: { __arguments: { filter: { bad: {} } }, id: {} } } }],
  ['person', { assignedTasks: { subTasks: { id: {} }, companies: { people: { id: {} } } } }],
  ['person', { company: { __arguments: { filter: { name: { eq: 'x' } } }, id: {} } }],
  ['person', { owner: { __arguments: { filter: { name: { eq: 'x' } } }, id: {} } }],
  ['person', { morphMany: { __arguments: { filter: { title: { eq: 'x' } }, orderBy: [{ title: 'AscNullsFirst' }], first: 4 }, id: {} } }],
  ['person', { morphMany: { __arguments: { orderBy: { title: 'AscNullsFirst' } }, id: {} } }],
  ['person', { morphMany: { __arguments: { first: 0 }, id: {} } }],
  ['person', { morphMany: { __arguments: { orderBy: [] }, id: {} } }],
  ['person', { assignedTasks: { __arguments: { orderBy: null, first: null, filter: null }, id: {} } }],
];
for (const [objectId, selectedFields] of cases) addCase({ fixture: 'main', objectId, selectedFields });
for (let i = 0; i < 1500; i++) {
  const strict = i % 3 !== 0;
  const objectId = pick(['person', 'company', 'task']);
  let selectedFields = genSel(objectId, 0, strict);
  if (rnd() < 0.35) selectedFields = { edges: { node: selectedFields }, ...(rnd() < 0.5 ? { totalCount: {}, pageInfo: { hasNextPage: {} } } : {}) };
  addCase({ fixture: 'main', objectId, selectedFields, isFromOneToManyRelation: pick([undefined, undefined, true, false]) });
}

writeGolden('selected-fields-parser-real', {
  source: 'packages/twenty-server/src/engine/api/graphql/graphql-query-runner/graphql-query-parsers/graphql-query-selected-fields/{graphql-selected-fields.parser,graphql-selected-fields-relation.parser,graphql-selected-fields-aggregate.parser}.ts with the real FilterArgProcessorService, extractNestedRelationQueryArgs and getAvailableAggregationsFromObjectFields',
  function: 'GraphqlQuerySelectedFieldsParser.parse',
  extra: { notes: 'rows as in tail-selected-fields-parser.json but with NO recorded collaborators: every collaborator ran for real inside the parser. fixtures = the flat metadata of tail-tools/gen_gql.js (main, spec). aggregate: AggregationField with the scalar replaced by its name; an Object.prototype member selected by name is stored upstream as the inherited function ({"$js":"function"}). Real code, Node v24.13.0.', fixtures },
}, rows);
