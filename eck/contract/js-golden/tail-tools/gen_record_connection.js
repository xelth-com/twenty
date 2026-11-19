// Golden data for Q-050 (object_records_to_connection):
//   BUNDLE_ENTRY=bundle_record_connection.ts UPSTREAM_CJS=<path>/record_connection.cjs node build.js
//   UPSTREAM_CJS=<path>/record_connection.cjs node gen_record_connection.js   -> tail-record-connection.json
// Functions (row.function): createConnection, processRecord (ObjectRecordsToGraphqlConnectionHelper), getPageInfo,
// compositeTypeDefinitions (the table the helper reads, pinned for crm-port's composite_type_definitions.rs).
// Metadata: upstream FLAT form in the header "fixtures"; row.fixture names the entry. objectIdByNameSingular is built
// from flatObjectMetadatas in array order (a later duplicate name would win).
const { rng, row, writeGolden, U } = require('./lib.js');

U.patchLinguiT();

const mk = (id, name, type, o = {}) => ({
  id, universalIdentifier: o.uid ?? id, name, objectMetadataId: o.objectId, type, isNullable: true,
  relationTargetObjectMetadataId: o.target === undefined ? null : o.target, morphId: o.morphId ?? null,
  settings: o.relationType ? { relationType: o.relationType } : {},
});
const P = (id, name, type, o = {}) => mk(id, name, type, { ...o, objectId: 'p' });
const C = (id, name, type, o = {}) => mk(id, name, type, { ...o, objectId: 'c' });
const Q = (id, name, type, o = {}) => mk(id, name, type, { ...o, objectId: 'pet' });
const mainFields = [
  P('p-id', 'id', 'UUID'), P('p-name', 'name', 'FULL_NAME'), P('p-emails', 'emails', 'EMAILS'), P('p-phones', 'phones', 'PHONES'),
  P('p-links', 'linkedinLink', 'LINKS'), P('p-addr', 'address', 'ADDRESS'), P('p-salary', 'salary', 'CURRENCY'), P('p-actor', 'createdBy', 'ACTOR'),
  P('p-bio', 'bio', 'RICH_TEXT'), P('p-bday', 'birthday', 'DATE'), P('p-created', 'createdAt', 'DATE_TIME'), P('p-score', 'score', 'NUMBER'),
  P('p-data', 'data', 'RAW_JSON'), P('p-tags', 'tags', 'MULTI_SELECT'),
  P('p-company', 'company', 'RELATION', { target: 'c', relationType: 'MANY_TO_ONE' }),
  P('p-pets', 'pets', 'RELATION', { target: 'pet', relationType: 'ONE_TO_MANY' }),
  P('p-owner', 'owner', 'MORPH_RELATION', { target: 'c', relationType: 'MANY_TO_ONE', morphId: 'm-own' }),
  // a morph-relation HEAD (universalIdentifier === morphId): not a relation for isMorphOrRelationFlatFieldMetadata
  P('p-ownerhead', 'ownerHead', 'MORPH_RELATION', { uid: 'm-head', morphId: 'm-head', target: 'c', relationType: 'MANY_TO_ONE' }),
  P('p-ghost', 'ghost', 'RELATION', { target: 'nope', relationType: 'MANY_TO_ONE' }),
  P('p-orphan', 'orphan', 'RELATION', { target: null, relationType: 'MANY_TO_ONE' }),
  P('p-loose', 'loose', 'RELATION', { target: 'c' }),
  P('p-fans', 'fans', 'RELATION', { target: null, relationType: 'ONE_TO_MANY' }),
  C('c-id', 'id', 'UUID'), C('c-name', 'name', 'TEXT'), C('c-domain', 'domainName', 'LINKS'), C('c-emp', 'employees', 'NUMBER'),
  C('c-people', 'people', 'RELATION', { target: 'p', relationType: 'ONE_TO_MANY' }), C('c-created', 'createdAt', 'DATE_TIME'),
  C('c-boss', 'boss', 'RELATION', { target: 'p', relationType: 'MANY_TO_ONE' }), C('c-revenue', 'annualRevenue', 'CURRENCY'),
  Q('pet-id', 'id', 'UUID'), Q('pet-name', 'name', 'TEXT'), Q('pet-born', 'bornAt', 'DATE'),
  Q('pet-owner', 'owner', 'MORPH_RELATION', { target: 'p', relationType: 'MANY_TO_ONE', morphId: 'm-pet' }),
];
const objectsOf = (fields, defs) => defs.map(([id, nameSingular]) => ({ id, universalIdentifier: id, nameSingular, namePlural: nameSingular + 's', fieldIds: fields.filter((f) => f.objectMetadataId === id).map((f) => f.id) }));
const mainObjects = objectsOf(mainFields, [['p', 'person'], ['c', 'company'], ['pet', 'pet']]);
const brokenFields = [mk('b-id', 'id', 'UUID', { objectId: 'b' })];
const brokenObjects = [{ id: 'b', universalIdentifier: 'b', nameSingular: 'broken', namePlural: 'brokens', fieldIds: ['b-id', 'b-missing'] }];
const fixtures = {
  main: { rootObjectMetadataId: 'p', flatObjectMetadatas: mainObjects, flatFieldMetadatas: mainFields },
  broken: { rootObjectMetadataId: 'b', flatObjectMetadatas: brokenObjects, flatFieldMetadatas: brokenFields },
};
const maps = (fx) => {
  const f = fixtures[fx];
  const fieldMaps = { byUniversalIdentifier: Object.fromEntries(f.flatFieldMetadatas.map((x) => [x.universalIdentifier, x])), universalIdentifierById: Object.fromEntries(f.flatFieldMetadatas.map((x) => [x.id, x.universalIdentifier])), universalIdentifiersByApplicationId: {} };
  const objectMaps = { byUniversalIdentifier: Object.fromEntries(f.flatObjectMetadatas.map((x) => [x.universalIdentifier, x])), universalIdentifierById: Object.fromEntries(f.flatObjectMetadatas.map((x) => [x.id, x.universalIdentifier])), universalIdentifiersByApplicationId: {} };
  const objectIdByNameSingular = {};
  for (const o of f.flatObjectMetadatas) objectIdByNameSingular[o.nameSingular] = o.id;
  return { fieldMaps, objectMaps, objectIdByNameSingular, objects: f.flatObjectMetadatas, fields: f.flatFieldMetadatas };
};
const M = { main: maps('main'), broken: maps('broken') };
const helper = (fx) => new U.ObjectRecordsToGraphqlConnectionHelper(M[fx].objectMaps, M[fx].fieldMaps, M[fx].objectIdByNameSingular);

// ---- random records -------------------------------------------------------------------------------------------
const r = rng('tail-record-connection');
const D = ['AscNullsFirst', 'AscNullsLast', 'DescNullsFirst', 'DescNullsLast'];
const date = () => new Date(Date.UTC(1990 + r.int(50), r.int(12), 1 + r.int(28), r.int(24), r.int(60), r.int(60), r.int(1000)));
const uuid = () => { const h = '0123456789abcdef'; let s = ''; for (let i = 0; i < 32; i++) s += h[r.int(16)]; return `${s.slice(0, 8)}-${s.slice(8, 12)}-4${s.slice(13, 16)}-a${s.slice(17, 20)}-${s.slice(20, 32)}`; };
const word = () => r.pick(['Ada', 'Bob', '', 'Zoë', 'O\'Hara', 'a"b', 'line\nbreak', 'x'.repeat(5), 'Émile', '日本']);
const scalar = () => r.pick([word(), r.int(1000), r.int(100000) / 100, null, true, false, -7]);
const odd = () => r.pick([undefined, null, 'oops', 42, true, [], ['a'], '', {}, date()]);

function compositeValue(type) {
  const def = U.compositeTypeDefinitions.get(type);
  const v = {};
  for (const p of def.properties) {
    const k = r.int(10);
    if (k < 3) continue;
    if (k === 3) { v[p.name] = undefined; continue; }
    if (k === 4) { v[p.name] = null; continue; }
    if (p.type === 'RAW_JSON') v[p.name] = r.pick([[{ url: 'https://a.b', label: word() }], [], { context: { provider: word() } }, null, [date()]]);
    else if (p.type === 'NUMBER' || p.type === 'NUMERIC') v[p.name] = r.pick([r.int(1000000), String(r.int(99999)), 1.5]);
    else if (p.type === 'ARRAY') v[p.name] = r.pick([[word(), word()], [], null]);
    else v[p.name] = r.pick([word(), word(), date(), 7]);
  }
  const extra = r.int(90);
  if (extra === 0) v.__typename = type;
  if (extra === 1) v.notASubField = 'boom';
  if (extra === 2) v.notASubField = undefined;
  return v;
}
const compositeOrOdd = (type) => (r.int(40) === 0 ? r.pick(['text', '', 3, true, [], ['x'], date(), {}]) : compositeValue(type));

function fieldValue(field, depth, maxDepth) {
  const t = field.type;
  if (['FULL_NAME', 'EMAILS', 'PHONES', 'LINKS', 'ADDRESS', 'CURRENCY', 'ACTOR', 'RICH_TEXT'].includes(t)) return compositeOrOdd(t);
  if (t === 'UUID') return r.int(15) === 0 ? r.pick([null, 5]) : uuid();
  if (t === 'DATE') return r.pick([date(), date(), '2024-02-29', null, 1700000000000, 'not a date']);
  if (t === 'DATE_TIME') return r.pick([date(), date(), date(), '2024-02-29T10:00:00.000Z', null, 0]);
  if (t === 'NUMBER') return r.pick([r.int(100), r.int(100000) / 100, '12.5', null, -3]);
  if (t === 'RAW_JSON') return r.pick([{ a: 1, b: [1, 2, { c: date() }] }, [], { nested: { deep: true } }, null, 'raw', date()]);
  if (t === 'MULTI_SELECT') return r.pick([['A', 'B'], [], null]);
  if (t === 'TEXT') return r.pick([word(), word(), null, date(), 12]);
  if (t === 'RELATION' || t === 'MORPH_RELATION') {
    const target = field.relationTargetObjectMetadataId;
    const targetName = (mainObjects.find((o) => o.id === target) || { nameSingular: 'person' }).nameSingular;
    const toMany = field.settings.relationType === 'ONE_TO_MANY';
    const canNest = depth < maxDepth;
    const k = r.int(10);
    if (toMany) {
      if (k < 4 && canNest) return Array.from({ length: r.int(4) }, () => record(targetName, depth + 1, maxDepth));
      if (k < 5) return [];
      if (k === 5 && canNest) return record(targetName, depth + 1, maxDepth);
      return odd();
    }
    if (k < 4 && canNest) return record(targetName, depth + 1, maxDepth);
    if (k === 4 && canNest) return [record(targetName, depth + 1, maxDepth)];
    return odd();
  }
  return scalar();
}

function record(objectName, depth = 0, maxDepth = 2) {
  const obj = mainObjects.find((o) => o.nameSingular === objectName);
  const out = {};
  if (r.int(25) !== 0) out.id = uuid();
  for (const fid of obj.fieldIds) {
    const f = mainFields.find((x) => x.id === fid);
    if (f.name === 'id') continue;
    const k = r.int(10);
    if (k < 3) continue;
    if (k === 3) { out[f.name] = r.pick([undefined, null]); continue; }
    out[f.name] = fieldValue(f, depth, maxDepth);
    if ((f.type === 'RELATION' || f.type === 'MORPH_RELATION') && r.int(2) === 0) out[f.name + 'Id'] = r.pick([uuid(), null, undefined, 0]);
  }
  if (r.int(6) === 0) out.unknownKey = 'ignored';
  return out;
}

// a person -> company -> people[0] -> company ... chain of n nested records (n relation hops)
function chain(n, startObject = 'person') {
  const top = { id: uuid(), name: { firstName: word(), lastName: word() } };
  let cur = top; let kind = startObject;
  for (let i = 0; i < n; i++) {
    if (kind === 'person') { const c = { id: uuid(), name: word() }; cur.company = c; cur = c; kind = 'company'; }
    else { const p = { id: uuid(), createdAt: date() }; cur.people = [p]; cur = p; kind = 'person'; }
  }
  return top;
}

const ORDER_ENTRIES = {
  person: [() => ({ id: r.pick(D) }), () => ({ createdAt: r.pick(D) }), () => ({ score: r.pick(D) }), () => ({ name: { firstName: r.pick(D) } }),
    () => ({ name: { lastName: r.pick(D) } }), () => ({ company: { name: r.pick(D) } }), () => ({ company: { domainName: { primaryLinkUrl: r.pick(D) } } }),
    () => ({ companyId: r.pick(D) }), () => ({ data: r.pick(D) }), () => ({ linkedinLink: { secondaryLinks: r.pick(D) } }),
    () => ({ linkedinLink: { primaryLinkUrl: r.pick(D) } }), () => ({ owner: { name: r.pick(D) } }), () => ({ pets: { name: r.pick(D) } }),
    () => ({ bogus: r.pick(D) }), () => ({ address: { addressCity: r.pick(D) } }), () => ({ salary: { amountMicros: r.pick(D) } }),
    () => ({ company: { createdAt: r.pick(D) } }), () => ({ company: { annualRevenue: { amountMicros: r.pick(D) } } }), () => ({ birthday: r.pick(D) })],
};
ORDER_ENTRIES.company = [() => ({ name: r.pick(D) }), () => ({ createdAt: r.pick(D) }), () => ({ employees: r.pick(D) }), () => ({ boss: { name: { firstName: r.pick(D) } } }),
  () => ({ domainName: { primaryLinkUrl: r.pick(D) } }), () => ({ bossId: r.pick(D) }), () => ({ id: r.pick(D) })];
ORDER_ENTRIES.pet = [() => ({ name: r.pick(D) }), () => ({ bornAt: r.pick(D) }), () => ({ owner: { score: r.pick(D) } })];
function genOrder(objectName) {
  const k = r.int(12);
  if (k === 0) return undefined;
  if (k === 1) return [];
  const pool = r.int(3) === 0 ? [...ORDER_ENTRIES.person, ...ORDER_ENTRIES.company] : ORDER_ENTRIES[objectName];
  return Array.from({ length: 1 + r.int(4) }, () => r.pick(pool)());
}
function genScan(records) {
  if (r.int(3) === 0) return undefined;
  const out = {};
  for (const rec of records) {
    if (r.int(3) === 0) continue;
    const key = rec.id === undefined ? 'undefined' : rec.id === null ? 'null' : String(rec.id);
    out[key] = r.pick([null, { createdAt: date(), name: { firstName: null, lastName: word() }, company: { name: word() } }, { score: r.int(9), id: 'scan-id' }, { createdAt: null, company: null }, {}]);
  }
  return out;
}
function genAggregates(records) {
  const sel = r.pick([undefined, {}, ['a', 'b'], { totalCount: true, sumScore: true }, { totalCount: true, pets: { totalCount: true, countName: true } }, { avgScore: true, company: { countName: true }, pets: { totalCount: true } }]);
  const k = r.int(4);
  if (k === 0) return { sel, vals: undefined };
  const vals = { totalCount: r.pick([3, 0, null, undefined]), sumScore: r.pick([12.5, null, '7']), avgScore: r.pick([1, undefined]), 0: 'zero', a: 'A' };
  if (r.int(2)) {
    vals.pets = {};
    for (const rec of records) if (rec.id !== undefined && r.int(2)) vals.pets[rec.id] = r.pick([{ totalCount: r.int(50), countName: 2 }, { totalCount: null }, {}, null]);
  }
  if (r.int(2)) vals.company = { countName: 4, totalCount: 9 };
  return { sel, vals };
}

function connectionInput(objectName, records, extra = {}) {
  const { sel, vals } = genAggregates(records);
  const input = {
    objectRecords: records, objectRecordsAggregatedValues: vals, selectedAggregatedFields: sel, objectName, take: 60,
    totalCount: r.pick([records.length, 100, undefined, 0]), order: genOrder(objectName), hasNextPage: r.int(2) === 0, hasPreviousPage: r.int(2) === 0,
    depth: r.pick([undefined, undefined, undefined, undefined, 0, 1, 2, 4, 5, 6]), orderByValuesByRecordId: genScan(records), ...extra,
  };
  if (r.int(8) === 0 && records.length) input.parentObjectRecord = records[0];
  return input;
}
const runCreate = (fx, input) => helper(fx).createConnection(input);
const runProcess = (fx, input) => helper(fx).processRecord(input);

const rows = [];
const add = (fn, fx, input, call) => rows.push(row(input, call, { function: fn, fixture: fx }));

// 1. random connections on the three objects
for (let i = 0; i < 330; i++) {
  const objectName = r.pick(['person', 'person', 'person', 'company', 'pet']);
  const records = Array.from({ length: r.int(4) }, () => record(objectName, 0, r.pick([0, 1, 1, 2])));
  const input = connectionInput(objectName, records);
  add('createConnection', 'main', input, () => runCreate('main', input));
}
// 2. depth: chains of 0..8 hops at depth 0, and start depths around the limit (CONNECTION_MAX_DEPTH = 5)
for (let n = 0; n <= 8; n++) for (const d of [undefined, 0, 1, 2]) {
  const input = { objectRecords: [chain(n)], objectName: 'person', take: 10, totalCount: 1, order: [{ createdAt: 'AscNullsFirst' }, { id: 'AscNullsFirst' }], hasNextPage: false, hasPreviousPage: true, depth: d };
  add('createConnection', 'main', input, () => runCreate('main', input));
}
for (const d of [4, 5, 6, 10]) for (const recs of [[], [{ id: 'x1' }]]) {
  const input = { objectRecords: recs, objectName: 'company', take: 10, totalCount: undefined, hasNextPage: false, hasPreviousPage: false, depth: d };
  add('createConnection', 'main', input, () => runCreate('main', input));
}
// 3. hand-picked edges
const edge = [
  { objectRecords: [], objectName: 'person', take: 60, totalCount: undefined, hasNextPage: false, hasPreviousPage: false },
  { objectRecords: [], objectName: 'person', take: 60, totalCount: 0, hasNextPage: true, hasPreviousPage: false, selectedAggregatedFields: { totalCount: true }, objectRecordsAggregatedValues: { totalCount: 4 } },
  { objectRecords: [{ id: 'a' }], objectName: 'person', take: 60, totalCount: undefined, hasNextPage: false, hasPreviousPage: false, selectedAggregatedFields: { totalCount: true, edges: true, pageInfo: true }, objectRecordsAggregatedValues: { totalCount: 4, edges: 'E', pageInfo: 'P' } },
  { objectRecords: [{ id: 'a', createdAt: new Date(Date.UTC(2020, 1, 29, 23, 59, 59, 999)) }], objectName: 'person', take: 1, totalCount: 1, order: [{ createdAt: 'DescNullsLast' }], hasNextPage: true, hasPreviousPage: false },
  { objectRecords: [{ id: 'a', createdAt: new Date(0) }, { id: 'b', createdAt: null }, { createdAt: new Date(1) }], objectName: 'person', take: 3, totalCount: 3, order: [{ createdAt: 'AscNullsFirst' }, { id: 'AscNullsFirst' }], hasNextPage: false, hasPreviousPage: false, orderByValuesByRecordId: { a: { createdAt: '2020-01-01 00:00:00+00' }, undefined: { createdAt: 'U' } } },
  { objectRecords: [{ id: 'a', company: { id: 'c1', name: 'Acme', domainName: { primaryLinkUrl: 'acme.com', secondaryLinks: [] } } }], objectName: 'person', take: 1, totalCount: 1, order: [{ company: { name: 'AscNullsLast' } }, { company: { domainName: { primaryLinkUrl: 'AscNullsFirst' } } }, { linkedinLink: { secondaryLinks: 'AscNullsFirst' } }], hasNextPage: false, hasPreviousPage: false },
  { objectRecords: [{ id: 'a' }, { id: 'b', company: null }, { id: 'c', company: 'str' }], objectName: 'person', take: 3, totalCount: 3, order: [{ company: { name: 'AscNullsLast' } }, { name: { firstName: 'DescNullsFirst' } }], hasNextPage: false, hasPreviousPage: false },
  { objectRecords: [{ id: 'a', name: { firstName: 'A', lastName: undefined, __typename: 'FullName' }, emails: { primaryEmail: 'a@b.c', additionalEmails: null }, birthday: new Date(Date.UTC(1999, 11, 31)) }], objectName: 'person', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false },
  { objectRecords: [{ id: 'a', name: { firstName: 'A', middleName: 'X' } }], objectName: 'person', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false },
  { objectRecords: [{ id: 'a', name: 'flat string' }], objectName: 'person', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false },
  { objectRecords: [{ id: 'a', name: '', emails: 5, phones: [], linkedinLink: new Date(5), address: true }], objectName: 'person', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false },
  { objectRecords: [{ id: 'a', name: ['x'] }], objectName: 'person', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false },
  { objectRecords: [{ id: 'a', pets: undefined, fans: undefined, ghost: { id: 'g' }, orphan: { id: 'o' }, loose: [{ id: 'l1' }], ownerHead: { id: 'h' }, ownerHeadId: 'h' }], objectName: 'person', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false },
  { objectRecords: [{ id: 'a', pets: null, company: new Date(3), owner: [], ownerId: 'o1' }], objectName: 'person', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false },
  { objectRecords: [{ id: 'p1', pets: [{ id: 'q1', name: 'Rex', bornAt: new Date(Date.UTC(2015, 4, 3)) }, { id: 'q2' }] }], objectName: 'person', take: 1, totalCount: 1, order: [{ name: { firstName: 'AscNullsFirst' } }, { createdAt: 'AscNullsFirst' }, { name: 'AscNullsLast' }], hasNextPage: false, hasPreviousPage: false, selectedAggregatedFields: { pets: { totalCount: true, countName: true } }, objectRecordsAggregatedValues: { pets: { p1: { totalCount: 17, countName: 2 } } } },
  { objectRecords: [{ id: 'p1', pets: [{ id: 'q1' }] }], objectName: 'person', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false, objectRecordsAggregatedValues: { pets: { p1: { totalCount: null } } } },
  { objectRecords: [{ id: 'p1' }], objectName: 'person', parentObjectRecord: { id: 'parent' }, take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false, selectedAggregatedFields: { sumScore: true, totalCount: true }, objectRecordsAggregatedValues: { parent: { sumScore: 5, totalCount: null }, sumScore: 'top' } },
  { objectRecords: [{ id: 'p1' }], objectName: 'person', parentObjectRecord: { id: 'parent' }, take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false, selectedAggregatedFields: { sumScore: true }, objectRecordsAggregatedValues: { sumScore: 'top' } },
  { objectRecords: [{ id: 'p1' }], objectName: 'person', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false, selectedAggregatedFields: ['x', 'y'], objectRecordsAggregatedValues: { 0: 'zero', 1: null, x: 'X' } },
  { objectRecords: [{ id: 'p1' }], objectName: 'nobody', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false },
  { objectRecords: [], objectName: 'nobody', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false },
  { objectRecords: [{ id: 5, score: 1 }, { id: null }], objectName: 'person', take: 1, totalCount: 1, order: [{ score: 'AscNullsFirst' }, { id: 'AscNullsFirst' }], hasNextPage: false, hasPreviousPage: false, orderByValuesByRecordId: { 5: { score: 'five' }, null: { score: 'nul' } } },
  { objectRecords: [{ id: 'a', score: 3 }], objectName: 'person', take: 1, totalCount: 1, order: [{ score: 'AscNullsFirst' }], hasNextPage: false, hasPreviousPage: false, orderByValuesByRecordId: null },
  { objectRecords: [{ id: 'a', data: { x: [1, undefined, new Date(9)], y: undefined } }], objectName: 'person', take: 1, totalCount: 1, order: [{ data: 'AscNullsFirst' }], hasNextPage: false, hasPreviousPage: false },
  { objectRecords: [{ id: 'a', owner: { id: 'c9', name: 'Owner' } }], objectName: 'person', take: 1, totalCount: 1, order: [{ owner: { name: 'AscNullsFirst' } }, { ownerId: 'AscNullsFirst' }, { companyId: 'AscNullsFirst' }], hasNextPage: false, hasPreviousPage: false },
  { objectRecords: [{ id: 'a', company: { id: 'c', name: null } }], objectName: 'person', take: 1, totalCount: 1, order: [{ company: { name: 'AscNullsFirst' } }], hasNextPage: false, hasPreviousPage: false },
  { objectRecords: [{ id: 'a', company: { id: 'c', domainName: null } }], objectName: 'person', take: 1, totalCount: 1, order: [{ company: { domainName: { primaryLinkUrl: 'AscNullsFirst' } } }, { name: { firstName: 'AscNullsFirst' } }], hasNextPage: false, hasPreviousPage: false },
  { objectRecords: [{ id: 'a', company: { id: 'c', domainName: 'flat' } }], objectName: 'person', take: 1, totalCount: 1, order: [{ company: { domainName: { primaryLinkUrl: 'AscNullsFirst' } } }], hasNextPage: false, hasPreviousPage: false },
  // null where upstream indexes without `?.` (defaults apply to undefined only): JS TypeErrors
  { objectRecords: [{ id: 'p1', pets: [{ id: 'q1' }] }], objectName: 'person', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false, objectRecordsAggregatedValues: { pets: null } },
  { objectRecords: [{ id: 'p1', company: { id: 'c1', people: [] } }], objectName: 'person', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false, objectRecordsAggregatedValues: { company: null } },
  { objectRecords: [{ id: 'p1' }], objectName: 'person', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false, selectedAggregatedFields: null },
  { objectRecords: [], objectName: 'person', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false, selectedAggregatedFields: null, objectRecordsAggregatedValues: null },
  { objectRecords: [{ id: 'p1', company: { id: 'c' } }], objectName: 'person', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false, selectedAggregatedFields: null },
  { objectRecords: [], objectName: 'person', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false, selectedAggregatedFields: 'ab', objectRecordsAggregatedValues: { 0: 'zero', 1: 'one' } },
  { objectRecords: [], objectName: 'person', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false, selectedAggregatedFields: ['a', 'b', 'c', 'd'], objectRecordsAggregatedValues: 'xyz' },
  { objectRecords: [], objectName: 'person', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false, selectedAggregatedFields: { length: 1, x: 1 }, objectRecordsAggregatedValues: [7, 8] },
  { objectRecords: [{ id: 'p1', pets: ['str', 5, { id: 'q1' }] }], objectName: 'person', take: 1, totalCount: 1, order: [{ name: 'AscNullsFirst' }, { id: 'DescNullsLast' }], hasNextPage: false, hasPreviousPage: false },
];
for (const input of edge) add('createConnection', 'main', input, () => runCreate('main', input));
for (const input of [{ objectRecords: [{ id: 'b1' }], objectName: 'broken', take: 1, totalCount: 1, hasNextPage: false, hasPreviousPage: false }, { objectRecords: [], objectName: 'broken', take: 1, totalCount: 0, hasNextPage: false, hasPreviousPage: false }]) add('createConnection', 'broken', input, () => runCreate('broken', input));

// 4. processRecord called directly
for (let i = 0; i < 120; i++) {
  const objectName = r.pick(['person', 'company', 'pet']);
  const rec = record(objectName, 0, r.pick([0, 1, 2]));
  const { sel, vals } = genAggregates([rec]);
  const input = { objectRecord: rec, objectName, objectRecordsAggregatedValues: vals, selectedAggregatedFields: sel, take: 5, totalCount: r.pick([1, undefined]), order: genOrder(objectName), depth: r.pick([undefined, undefined, 0, 2, 4, 5, 7]) };
  add('processRecord', 'main', input, () => runProcess('main', input));
}
for (let n = 3; n <= 7; n++) {
  const input = { objectRecord: chain(n, 'company'), objectName: 'company', take: 5, totalCount: 1, depth: 0 };
  add('processRecord', 'main', input, () => runProcess('main', input));
}
add('processRecord', 'broken', { objectRecord: { id: 'z' }, objectName: 'broken', take: 1, totalCount: 1 }, () => runProcess('broken', { objectRecord: { id: 'z' }, objectName: 'broken', take: 1, totalCount: 1 }));

// 5. getPageInfo
for (let i = 0; i < 160; i++) {
  const objectName = r.pick(['person', 'person', 'company', 'pet']);
  const records = Array.from({ length: r.pick([0, 1, 1, 2, 3, 5]) }, () => record(objectName, 0, r.pick([0, 1])));
  const pageInfo = r.pick([{ hasNextPage: true, hasPreviousPage: false }, { hasNextPage: false, hasPreviousPage: true }, {}, { hasNextPage: false, hasPreviousPage: false, startCursor: 'override' }, { endCursor: undefined, hasNextPage: true }]);
  const withObjectMaps = r.int(3) !== 0;
  const input = { objectName, records, orderBy: genOrder(objectName), pageInfo, withObjectMaps, orderByValuesByRecordId: genScan(records) };
  const m = M.main;
  add('getPageInfo', 'main', input, () => U.getPageInfo({ records, orderBy: input.orderBy, pageInfo, flatObjectMetadata: m.objects.find((o) => o.nameSingular === objectName), flatObjectMetadataMaps: withObjectMaps ? m.objectMaps : undefined, flatFieldMetadataMaps: m.fieldMaps, orderByValuesByRecordId: input.orderByValuesByRecordId }));
}

// 6. the composite type table the helper reads (compositeTypeDefinitions.get(type).properties: name + type)
for (const type of ['ACTOR', 'ADDRESS', 'CURRENCY', 'EMAILS', 'FULL_NAME', 'LINKS', 'PHONES', 'RICH_TEXT', 'TEXT', 'RELATION', 'FILES']) {
  add('compositeTypeDefinitions', null, { type }, () => { const d = U.compositeTypeDefinitions.get(type); return d ? d.properties.map((p) => ({ name: p.name, type: p.type })) : undefined; });
}

writeGolden('tail-record-connection', {
  source: 'packages/twenty-server/src/engine/api/graphql/graphql-query-runner/helpers/object-records-to-graphql-connection.helper.ts, packages/twenty-server/src/engine/api/common/utils/get-page-info.util.ts (+ cursors.util.ts encodeCursor, resolve-order-by-leaves.utils.ts, twenty-shared composite-type-definitions.ts)',
  function: 'createConnection | processRecord | getPageInfo | compositeTypeDefinitions',
  extra: {
    fixtures,
    notes: 'row.fixture names an entry of "fixtures" (upstream FLAT metadata); the helper is constructed with the flat maps and objectIdByNameSingular built from flatObjectMetadatas in order. getPageInfo: input.objectName selects flatObjectMetadata; input.withObjectMaps=false passes flatObjectMetadataMaps undefined. Dates are {"$js":"Date"} tags in inputs and outputs; an undefined property is the undefined tag (JSON.stringify would omit it). lingui: the bundle replaces the stub `t` by a string-returning one (real lingui `t` returns a string; FlatEntityMapsException uses it as Error message). take is forwarded but never read upstream.',
  },
}, rows);
