// Golden data for Q-049 (graphql_format_result):
//   BUNDLE_ENTRY=bundle_format_result.ts UPSTREAM_CJS=<path>/format_result.cjs node build.js
//   UPSTREAM_CJS=<path>/format_result.cjs node gen_format_result.js   -> tail-format-result.json
// Functions (row.function): graphQLFormatResultFromSelectedFields (input {result, selectedFields, objectNameSingular,
// method}), getCompositeSubFieldObjectTypeName (input {fieldMetadataType, propertyName}), typename (input {name}:
// pascalCase + the four typename builders), resolverOutputType (input {result}: the five type guards).
const { rng, row, writeGolden, U } = require('./lib.js');

const mk = (id, name, type, o = {}) => {
  const f = {
    id, universalIdentifier: o.uid ?? id, name, objectMetadataId: o.objectId, type, isNullable: true,
    relationTargetObjectMetadataId: o.target === undefined ? null : o.target, morphId: o.morphId ?? null,
  };
  if (!o.noSettings) f.settings = o.relationType ? { relationType: o.relationType } : {};
  return f;
};
const P = (id, name, type, o = {}) => mk(id, name, type, { ...o, objectId: 'p' });
const C = (id, name, type, o = {}) => mk(id, name, type, { ...o, objectId: 'c' });
const Q = (id, name, type, o = {}) => mk(id, name, type, { ...o, objectId: 'pet' });
const fields = [
  P('p-id', 'id', 'UUID'), P('p-name', 'name', 'FULL_NAME'), P('p-emails', 'emails', 'EMAILS'), P('p-phones', 'phones', 'PHONES'),
  P('p-links', 'linkedinLink', 'LINKS'), P('p-addr', 'address', 'ADDRESS'), P('p-salary', 'salary', 'CURRENCY'), P('p-actor', 'createdBy', 'ACTOR'),
  P('p-bio', 'bio', 'RICH_TEXT'), P('p-score', 'score', 'NUMBER'), P('p-rating', 'rating', 'NUMERIC'), P('p-title', 'title', 'TEXT'),
  P('p-created', 'createdAt', 'DATE_TIME'),
  P('p-company', 'company', 'RELATION', { target: 'c', relationType: 'MANY_TO_ONE' }),
  P('p-pets', 'pets', 'RELATION', { target: 'pet', relationType: 'ONE_TO_MANY' }),
  P('p-owner', 'owner', 'MORPH_RELATION', { target: 'c', relationType: 'MANY_TO_ONE', morphId: 'm-own' }),
  P('p-ownerhead', 'ownerHead', 'MORPH_RELATION', { uid: 'm-head', morphId: 'm-head', target: 'c', relationType: 'MANY_TO_ONE' }),
  P('p-ghost', 'ghost', 'RELATION', { target: 'nope', relationType: 'MANY_TO_ONE' }),
  P('p-loose', 'loose', 'RELATION', { target: 'c' }),
  P('p-nosettings', 'bare', 'RELATION', { target: 'c', noSettings: true }),
  C('c-id', 'id', 'UUID'), C('c-name', 'name', 'TEXT'), C('c-emp', 'employees', 'NUMBER'), C('c-domain', 'domainName', 'LINKS'),
  C('c-people', 'people', 'RELATION', { target: 'p', relationType: 'ONE_TO_MANY' }),
  C('c-boss', 'boss', 'RELATION', { target: 'p', relationType: 'MANY_TO_ONE' }),
  Q('pet-id', 'id', 'UUID'), Q('pet-name', 'name', 'TEXT'), Q('pet-weight', 'weight', 'NUMBER'),
  Q('pet-owner', 'owner', 'MORPH_RELATION', { target: 'p', relationType: 'MANY_TO_ONE', morphId: 'm-pet' }),
  Q('pet-friends', 'friends', 'MORPH_RELATION', { target: 'pet', relationType: 'ONE_TO_MANY', morphId: 'm-friends' }),
];
const objects = [['p', 'person'], ['c', 'company'], ['pet', 'petOwner']].map(([id, nameSingular]) => ({
  id, universalIdentifier: id, nameSingular, namePlural: nameSingular + 's', fieldIds: fields.filter((f) => f.objectMetadataId === id).map((f) => f.id).concat(id === 'c' ? ['c-missing'] : []),
}));
const fixtures = { main: { rootObjectMetadataId: 'p', flatObjectMetadatas: objects, flatFieldMetadatas: fields } };
const fieldMaps = { byUniversalIdentifier: Object.fromEntries(fields.map((x) => [x.universalIdentifier, x])), universalIdentifierById: Object.fromEntries(fields.map((x) => [x.id, x.universalIdentifier])), universalIdentifiersByApplicationId: {} };
const objectMaps = { byUniversalIdentifier: Object.fromEntries(objects.map((x) => [x.universalIdentifier, x])), universalIdentifierById: Object.fromEntries(objects.map((x) => [x.id, x.universalIdentifier])), universalIdentifiersByApplicationId: {} };
const objectIdByNameSingular = {};
for (const o of objects) objectIdByNameSingular[o.nameSingular] = o.id;
const format = (result, selectedFields, objectNameSingular, method) => U.graphQLFormatResultFromSelectedFields(result, selectedFields, objectNameSingular, { flatObjectMetadataMaps: objectMaps, flatFieldMetadataMaps: fieldMaps, objectIdByNameSingular, method });

const r = rng('tail-format-result');
const SUBS = {
  FULL_NAME: ['firstName', 'lastName'], EMAILS: ['primaryEmail', 'additionalEmails'], PHONES: ['primaryPhoneNumber', 'primaryPhoneCountryCode', 'primaryPhoneCallingCode', 'additionalPhones'],
  LINKS: ['primaryLinkUrl', 'primaryLinkLabel', 'secondaryLinks'], ADDRESS: ['addressStreet1', 'addressCity', 'addressLat'], CURRENCY: ['amountMicros', 'currencyCode'],
  ACTOR: ['source', 'workspaceMemberId', 'name', 'context'], RICH_TEXT: ['blocknote', 'markdown'],
};
const OBJ_SUB = { additionalPhones: ['number', 'callingCode', 'countryCode'], secondaryLinks: ['url', 'label'], context: ['provider', 'applicationId', 'workflowId'] };
const NUMERIC_STRINGS = ['12', ' 12 ', '1e3', '0x10', 'abc', '', '-0', 'Infinity', '12px', '0.1', '-7.25', '00012', '1_000', String.fromCharCode(0xa0) + '5', '.5', '5.', '+3', '99999999999999999999'];
const word = () => r.pick(['Ada', 'Bob', 'Zoë', '日本', 'a"b']);
const leaf = () => (r.int(25) === 0 ? r.pick([null, true, { x: {} }, []]) : {});
const objOf = (name) => objects.find((o) => o.nameSingular === name);
const fieldsOf = (name) => objOf(name).fieldIds.map((id) => fields.find((f) => f.id === id)).filter(Boolean);
const shuffle = (a) => { for (let i = a.length - 1; i > 0; i--) { const j = r.int(i + 1); [a[i], a[j]] = [a[j], a[i]]; } return a; };
const targetName = (f) => (objects.find((o) => o.id === f.relationTargetObjectMetadataId) || { nameSingular: 'nope' }).nameSingular;

function compositeSel(type) {
  if (r.int(8) === 0) return {};
  const sel = {};
  for (const s of shuffle([...SUBS[type], '__typename', 'bogusSub'])) {
    if (r.int(3) === 0) continue;
    if (OBJ_SUB[s] || (s === 'additionalEmails' && r.int(2))) {
      const inner = {};
      for (const k of shuffle([...(OBJ_SUB[s] || ['x']), '__typename', '__arguments'])) if (r.int(3)) inner[k] = {};
      sel[s] = r.int(6) === 0 ? {} : inner;
    } else sel[s] = leaf();
  }
  return sel;
}
function recordSel(name, depth) {
  const sel = {};
  if (r.int(5) === 0) sel.__arguments = { filter: { id: { eq: 'x' } } };
  for (const f of shuffle(fieldsOf(name))) {
    if (r.int(2)) continue;
    if (f.name === 'bare' && r.int(15)) continue;
    if (SUBS[f.type]) sel[f.name] = compositeSel(f.type);
    else if (f.type === 'RELATION' || f.type === 'MORPH_RELATION') {
      if (depth >= 2) continue;
      const toMany = f.settings && f.settings.relationType === 'ONE_TO_MANY';
      sel[f.name] = toMany ? connectionSel(targetName(f) === 'nope' ? 'person' : targetName(f), depth + 1) : recordSel(targetName(f) === 'nope' ? 'company' : targetName(f), depth + 1);
      if (r.int(10) === 0) sel[f.name] = {};
    } else sel[f.name] = leaf();
  }
  if (r.int(3) === 0) sel.__typename = {};
  if (r.int(8) === 0) sel.unknownField = r.pick([{}, { a: {} }]);
  if (r.int(8) === 0) sel.id = {};
  return sel;
}
function connectionSel(name, depth) {
  const sel = {};
  if (r.int(3) === 0) sel.__arguments = { first: 5 };
  const parts = shuffle(['edges', 'pageInfo', 'totalCount', '__typename', 'sumScore', 'groupByDimensionValues', 'countEmpty']);
  for (const p of parts) {
    if (r.int(3) === 0 && p !== 'edges') continue;
    if (p === 'edges') {
      const e = {};
      for (const k of shuffle(['node', 'cursor', '__typename', 'other'])) if (r.int(4)) e[k] = k === 'node' ? recordSel(name, depth) : {};
      sel.edges = e;
    } else if (p === 'pageInfo') {
      const pi = {};
      for (const k of shuffle(['hasNextPage', 'hasPreviousPage', 'startCursor', 'endCursor', '__typename'])) if (r.int(3)) pi[k] = {};
      sel.pageInfo = pi;
    } else sel[p] = {};
  }
  return sel;
}

function scalarValue(f) {
  if (f.type === 'NUMBER') return r.pick([...NUMERIC_STRINGS, 3, 4.5, null, undefined, true]);
  if (f.type === 'NUMERIC') return r.pick(['12.50', '7', 3, null]);
  if (f.type === 'UUID') return 'id-' + r.int(1000);
  if (f.type === 'DATE_TIME') return r.pick(['2024-01-01T00:00:00.000Z', null]);
  return r.pick([word(), word(), null, undefined, 12, '42']);
}
function subObjValue(s) {
  const k = r.int(10);
  if (k === 0) return null;
  if (k === 1) return 'str';
  if (k === 2) return [null, undefined, 'x', 5, { number: '1' }];
  if (k === 3) return { provider: 'p', extra: 1 };
  if (s === 'context') return { provider: word(), workflowId: r.pick([null, undefined, 'w']) };
  return Array.from({ length: r.int(3) }, () => r.pick([{ number: '1', callingCode: '+33', url: 'u', label: undefined }, {}, null, 'flat', [1]]));
}
function compositeValue(type) {
  const k = r.int(15);
  if (k === 0) return 'flat string';
  if (k === 1) return 42;
  if (k === 2) return [];
  const v = {};
  for (const s of SUBS[type]) {
    const j = r.int(6);
    if (j === 0) continue;
    if (j === 1) { v[s] = r.pick([null, undefined]); continue; }
    v[s] = OBJ_SUB[s] ? subObjValue(s) : s === 'additionalEmails' ? r.pick([['a@b.c'], [], null]) : r.pick([word(), '12', 7]);
  }
  if (r.int(5) === 0) v.__typename = 'Whatever';
  return v;
}
function recordValue(name, sel, depth) {
  const out = { id: 'id-' + r.int(1000) };
  if (r.int(20) === 0) out.id = undefined;
  const fs = fieldsOf(name);
  for (const [key, sub] of Object.entries(sel || {})) {
    if (key === '__arguments' || key === '__typename') continue;
    const f = fs.find((x) => x.name === key);
    const k = r.int(10);
    if (k === 0) continue;
    if (k === 1) { out[key] = r.pick([null, undefined]); continue; }
    if (!f) { out[key] = r.pick(['u', { a: 1 }, '12']); continue; }
    if (SUBS[f.type]) { out[key] = compositeValue(f.type); continue; }
    if (f.type === 'RELATION' || f.type === 'MORPH_RELATION') {
      const toMany = f.settings && f.settings.relationType === 'ONE_TO_MANY';
      const tn = targetName(f) === 'nope' ? 'company' : targetName(f);
      if (r.int(12) === 0) { out[key] = r.pick(['oops', 5, [1, 2]]); continue; }
      out[key] = toMany ? connectionValue(tn, sub && sub.edges && sub.edges.node, depth + 1) : recordValue(tn, sub, depth + 1);
      continue;
    }
    out[key] = scalarValue(f);
  }
  if (r.int(4) === 0) out.notSelected = 'x';
  return out;
}
function connectionValue(name, nodeSel, depth, groupBy = false) {
  const edges = Array.from({ length: r.int(3) }, () => ({ node: recordValue(name, nodeSel, depth), cursor: r.int(8) ? 'cur-' + r.int(99) : undefined }));
  const c = { edges, pageInfo: r.int(10) === 0 ? {} : { hasNextPage: r.int(2) === 0, hasPreviousPage: false, startCursor: edges[0]?.cursor ?? null, endCursor: r.pick([null, undefined, 'end']) } };
  if (r.int(4)) c.totalCount = r.pick([edges.length, '12', '1e3', 'abc', null, undefined, 0]);
  if (r.int(3) === 0) c.sumScore = r.pick(['12.5', 3, null, ' 7 ', '-0']);
  if (groupBy) c.groupByDimensionValues = r.pick([['A'], [], null, undefined, '12']);
  return c;
}

const rows = [];
const addFormat = (input) => rows.push(row(input, () => format(input.result, input.selectedFields, input.objectNameSingular, input.method), { function: 'graphQLFormatResultFromSelectedFields', fixture: 'main' }));

// 1. upstream's spec inputs, exactly
const specSel = { phones: { primaryPhoneNumber: {}, additionalPhones: { number: {}, countryCode: {}, __typename: {} } } };
addFormat({ result: { id: 'record-id', phones: { primaryPhoneNumber: '123456789', additionalPhones: [{ number: '987654321', callingCode: '+33' }] } }, selectedFields: specSel, objectNameSingular: 'person', method: 'findOne' });
addFormat({ result: { id: 'record-id', phones: { primaryPhoneNumber: '123456789', additionalPhones: '[{"number":"987654321"}]' } }, selectedFields: specSel, objectNameSingular: 'person', method: 'findOne' });
addFormat({ result: { edges: [], pageInfo: { hasNextPage: false, hasPreviousPage: false }, totalCount: 3 }, selectedFields: { __arguments: { first: 1 }, totalCount: {} }, objectNameSingular: 'person', method: 'findMany' });

// 2. random results of every shape
for (let i = 0; i < 700; i++) {
  const name = r.pick(['person', 'person', 'company', 'petOwner']);
  const shape = r.pick(['record', 'record', 'records', 'connection', 'connection', 'groupBy', 'connections']);
  let result; let sel;
  if (shape === 'record') { sel = recordSel(name, 0); result = recordValue(name, sel, 0); }
  else if (shape === 'records') { sel = recordSel(name, 0); result = Array.from({ length: r.int(3) }, () => recordValue(name, sel, 0)); }
  else { sel = connectionSel(name, 0); const n = shape === 'connections' ? 1 + r.int(2) : 1; const cs = Array.from({ length: n }, () => connectionValue(name, sel.edges && sel.edges.node, 0, shape === 'groupBy')); result = shape === 'connections' ? cs : cs[0]; }
  addFormat({ result, selectedFields: sel, objectNameSingular: name, method: r.pick(['findOne', 'findMany', 'groupBy']) });
}

// 3. hand-picked edges: shapes, typenames, TypeErrors
const person = 'person';
const edges = [
  [undefined, { id: {} }], [null, { id: {} }], ['text', { id: {} }], [5, { id: {} }], [true, { id: {} }], [{ foo: 1 }, { foo: {} }], [[1, 2], { id: {} }], [[], { id: {} }],
  [[{ id: 1 }, { edges: [], pageInfo: {} }], { id: {} }], [[{ edges: [], pageInfo: {} }, { edges: [], pageInfo: {} }], { totalCount: {} }],
  [{ id: undefined }, { id: {}, __typename: {} }], [{ id: 'a', edges: [], pageInfo: {} }, { id: {}, edges: {} }],
  [{ edges: [], pageInfo: {}, groupByDimensionValues: undefined }, { __typename: {}, groupByDimensionValues: {}, totalCount: {} }],
  [{ edges: [], pageInfo: {}, groupByDimensionValues: '12' }, { groupByDimensionValues: {}, __typename: {} }],
  [{ edges: [], pageInfo: {}, groupByDimensionValues: ['x'] }, { totalCount: {} }],
  [{ edges: null, pageInfo: {} }, { edges: { node: { id: {} } } }], [{ edges: undefined, pageInfo: {} }, { edges: {} }], [{ edges: {}, pageInfo: {} }, { edges: {} }], [{ edges: 'abc', pageInfo: {} }, { edges: {} }],
  [{ edges: [null], pageInfo: {} }, { edges: { cursor: {} } }], [{ edges: [null], pageInfo: {} }, { edges: { __typename: {} } }], [{ edges: [{}], pageInfo: {} }, { edges: { node: { __typename: {}, id: {} } } }],
  [{ edges: [{ node: null }], pageInfo: {} }, { edges: { node: { __typename: {} } } }], [{ edges: [{ cursor: 'c' }], pageInfo: {} }, { edges: null }], [{ edges: [], pageInfo: {} }, { edges: null }],
  [{ edges: [], pageInfo: null }, { pageInfo: { __typename: {} } }], [{ edges: [], pageInfo: null }, { pageInfo: { hasNextPage: {} } }], [{ edges: [], pageInfo: undefined }, { pageInfo: { endCursor: {} } }], [{ edges: [], pageInfo: {} }, { pageInfo: null }],
  [{ edges: [], pageInfo: {}, totalCount: '1e3', countX: '0x10', sumY: '-0', avgZ: ' ', minW: 'Infinity', maxV: '12px', other: [1] }, { totalCount: {}, countX: {}, sumY: {}, avgZ: {}, minW: {}, maxV: {}, other: {}, missing: {} }],
  [{ id: 'p', score: '1e3', company: { id: 'c', employees: '0x1F', people: { edges: [{ node: { id: 'p2', score: '-0' } }], pageInfo: { hasNextPage: true } } } }, { score: {}, company: { employees: {}, people: { edges: { node: { score: {}, __typename: {} } }, pageInfo: { hasNextPage: {}, __typename: {} }, __typename: {} }, __typename: {} } }],
  [{ id: 'p', score: '12', title: '12', rating: '12' }, { score: { x: {} }, title: { x: {} }, rating: {} }],
  [{ id: 'p', score: '12' }, { score: null }], [{ id: 'p', score: '12' }, { score: true }], [{ id: 'p', company: 'flat' }, { company: { id: {}, __typename: {} } }], [{ id: 'p', company: [1] }, { company: { length: {}, 0: {} } }],
  [{ id: 'p', pets: 'flat' }, { pets: { totalCount: {}, length: {} } }], [{ id: 'p', pets: [1, 2] }, { pets: { length: {}, edges: {} } }], [{ id: 'p', pets: { edges: [] } }, { pets: { pageInfo: { hasNextPage: {} } } }],
  [{ id: 'p', bare: { id: 'c' } }, { bare: { id: {} } }], [{ id: 'p', bare: { id: 'c' } }, { bare: {} }], [{ id: 'p', ghost: { id: 'g', x: '1' } }, { ghost: { x: {} } }], [{ id: 'p', loose: { id: 'l', name: 'n' } }, { loose: { name: {}, __typename: {} } }],
  [{ id: 'p', ownerHead: { id: 'h' } }, { ownerHead: { id: {} } }], [{ id: 'p', owner: { id: 'o', name: 'n' } }, { owner: { name: {}, __typename: {} } }],
  [{ id: 'p', name: 'flat', phones: 7, emails: ['a'] }, { name: { firstName: {}, __typename: {} }, phones: { primaryPhoneNumber: {}, length: {} }, emails: { 0: {}, length: {} } }],
  [{ id: 'p', phones: { additionalPhones: [{ number: '1' }] } }, { phones: { additionalPhones: true } }], [{ id: 'p', phones: { additionalPhones: [{ number: '1' }] } }, { phones: { additionalPhones: 'ab' } }],
  [{ id: 'p', phones: { additionalPhones: [{ number: '1' }] } }, { phones: { additionalPhones: null } }], [{ id: 'p', phones: { additionalPhones: [{ number: '1' }] } }, { phones: { additionalPhones: [] } }],
  [{ id: 'p', phones: { additionalPhones: [{ number: '1' }] } }, { phones: { additionalPhones: ['number'] } }], [{ id: 'p', createdBy: { context: { provider: 'x' } }, linkedinLink: { secondaryLinks: [{ url: 'u' }, undefined] } }, { createdBy: { context: { provider: {}, __typename: {} }, __typename: {} }, linkedinLink: { secondaryLinks: { url: {}, label: {}, __typename: {} }, __typename: {} } }],
  [{ id: 'p', emails: { additionalEmails: ['a@b'] }, address: { addressCity: 'B' } }, { emails: { additionalEmails: { x: {} }, __proto__x: {} }, address: { addressCity: { x: {} }, __typename: {} } }],
  [{ id: 'p', name: { firstName: 'A' }, salary: { amountMicros: '12' }, bio: { markdown: 'm' } }, { name: { firstName: {}, __arguments: {}, __typename: {} }, salary: { amountMicros: {}, __typename: {} }, bio: { __typename: {}, markdown: {} } }],
  [{ id: 'p' }, { __arguments: {}, id: {} }], [{ id: 'p', title: undefined, score: null }, { title: {}, score: {}, nothing: {} }],
];
for (const [result, selectedFields] of edges) addFormat({ result, selectedFields, objectNameSingular: person, method: 'findOne' });
for (const name of ['company', 'petOwner', 'unknownObject', 'opportunity2', 'x_y']) addFormat({ result: { id: 'z', name: 'n', employees: '5' }, selectedFields: { __typename: {}, name: { a: {} }, employees: { a: {} } }, objectNameSingular: name, method: 'findOne' });
addFormat({ result: { edges: [{ node: { id: 'q', friends: { edges: [{ node: { id: 'r', weight: '2.5' }, cursor: 'x' }], pageInfo: {} } }, cursor: 'c' }], pageInfo: {} }, selectedFields: { __typename: {}, edges: { __typename: {}, node: { __typename: {}, friends: { __typename: {}, edges: { __typename: {}, cursor: {}, node: { weight: {}, __typename: {} } } } } } }, objectNameSingular: 'petOwner', method: 'findMany' });

// 4. the composite sub-field object type table (real graphql-js getNamedType / isObjectType)
for (const t of ['ACTOR', 'ADDRESS', 'CURRENCY', 'EMAILS', 'FULL_NAME', 'LINKS', 'PHONES', 'RICH_TEXT', 'TEXT', 'RELATION', 'FILES']) {
  for (const p of [...new Set([...Object.values(SUBS).flat(), 'context', 'additionalPhones', 'secondaryLinks', 'additionalEmails', 'bogus', 'constructor', '__proto__', 'toString', 'hasOwnProperty', ''])]) {
    rows.push(row({ fieldMetadataType: t, propertyName: p }, () => U.getCompositeSubFieldObjectTypeName(t, p), { function: 'getCompositeSubFieldObjectTypeName' }));
  }
}
// 5. typename builders (pascalCase of lodash camelCase) on every object name used and the composite type names
for (const n of ['person', 'company', 'petOwner', 'unknownObject', 'opportunity2', 'x_y', 'ACTOR', 'ADDRESS', 'CURRENCY', 'EMAILS', 'FULL_NAME', 'LINKS', 'PHONES', 'RICH_TEXT']) {
  rows.push(row({ name: n }, () => ({ pascalCase: U.pascalCase(n), node: U.getNodeTypename(n), connection: U.getConnectionTypename(n), edge: U.getEdgeTypename(n), groupBy: U.getGroupByConnectionTypename(n) }), { function: 'typename' }));
}
// 6. the resolver-output type guards
for (const result of [undefined, null, 1, 'x', [], [{ id: 1 }], [{ id: 1 }, 2], { id: undefined }, { edges: 1 }, { edges: 1, pageInfo: 1 }, { edges: 1, pageInfo: 1, groupByDimensionValues: undefined }, { id: 1, edges: 1, pageInfo: 1 }, [{ edges: 1, pageInfo: 1 }], [{ edges: 1, pageInfo: 1 }, { id: 2 }], new Date(0), [new Date(0)]]) {
  rows.push(row({ result }, () => ({ isObjectRecord: U.isObjectRecord(result), isObjectRecordArray: U.isObjectRecordArray(result), isConnection: U.isConnection(result), isConnectionArray: U.isConnectionArray(result), isGroupByConnection: U.isGroupByConnection(result) }), { function: 'resolverOutputType' }));
}

writeGolden('tail-format-result', {
  source: 'packages/twenty-server/src/engine/api/graphql/direct-execution/utils/graphql-format-result-from-selected-fields.util.ts (+ graphql-is-resolver-output-type.util.ts, workspace-schema-builder/utils/get-composite-sub-field-gql-types.util.ts, graphql-types/object/{actor-context,additional-phones,secondary-links}.object-type.ts, twenty-shared utils/graphql typename helpers)',
  function: 'graphQLFormatResultFromSelectedFields | getCompositeSubFieldObjectTypeName | typename | resolverOutputType',
  extra: {
    fixtures,
    notes: `row.fixture names an entry of "fixtures" (upstream FLAT metadata; objectIdByNameSingular built from flatObjectMetadatas in order; object "company" lists a field id missing from the field map, which upstream skips). Outputs: an undefined property is the undefined tag (JSON.stringify omits it); -0 is the -0 tag (JSON.stringify writes 0). graphql-js ${U.graphqlVersion}. Rows 0-2 are upstream's spec inputs.`,
  },
}, rows);
