// Golden rows for Q-035 filter_arg_processor: FilterArgProcessorService.process and the validate-and-transform
// utilities of upstream's real code (bundle_part4.ts -> upstream_part4.cjs, built by build_part4.js).
//   node gen_part4_filter.js        (needs tools/upstream_part4.cjs)
// File written: ../filter-arg-processor.json
// Metadata fixtures are upstream's flat form (flatObjectMetadatas / flatFieldMetadatas, README of ../): the
// maps are rebuilt from them here exactly as the unit specs do (byUniversalIdentifier / universalIdentifierById).
// Rows: function `process` {fixture, object, withObjectMaps, filter}, `validateAndTransformOperatorAndValue`
// {fieldName, filterValue, type}, `validateAndTransformValueOrThrow` {operator, value, type},
// `validateAndTransformValueByFieldType` {value, type}, `parseBooleanFromStringValue` {value},
// `validateFieldReferenceFilterValueOrThrow` {fixture, operator, value, fieldName, fieldId, objectId,
// parentObjectId, parentRelationFieldId}.
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const { rng, row, writeGolden, enc } = require('./lib.js');
const { D } = require('./lib_part3.js');
const U = require('./upstream_part4.cjs');

const r = rng('part4-filter-arg-processor');
const { pick, int, rnd } = r;
const rows = [];

// ---- fixtures ------------------------------------------------------------------------------------------
const field = (id, name, type, extra = {}) => ({ id, universalIdentifier: 'u-' + id, name, type, objectMetadataId: id.split('.')[0], isNullable: true, ...extra });
const rel = (id, name, type, relationType, targetObject, targetField, extra = {}) => field(id, name, type, { settings: { relationType }, relationTargetObjectMetadataId: targetObject, relationTargetFieldMetadataId: targetField, ...extra });

const TYPES = ['ACTOR', 'ADDRESS', 'ARRAY', 'BOOLEAN', 'CURRENCY', 'DATE', 'DATE_TIME', 'EMAILS', 'FILES', 'FULL_NAME', 'LINKS', 'MORPH_RELATION', 'MULTI_SELECT', 'NUMBER', 'NUMERIC', 'PHONES', 'POSITION', 'RATING', 'RAW_JSON', 'RELATION', 'RICH_TEXT', 'SELECT', 'TEXT', 'TS_VECTOR', 'UUID'];

const company = ['id:UUID', 'name:TEXT', 'employees:NUMBER', 'createdAt:DATE_TIME', 'updatedAt:DATE_TIME', 'closeDate:DATE', 'isActive:BOOLEAN', 'domain:LINKS', 'address:ADDRESS', 'tags:MULTI_SELECT', 'labels:ARRAY', 'stage:SELECT', 'rating:RATING', 'notes:RAW_JSON', 'body:RICH_TEXT', 'files:FILES', 'position:POSITION', 'amount:NUMERIC', 'searchVector:TS_VECTOR', 'createdBy:ACTOR', 'emails:EMAILS', 'phones:PHONES', 'fullName:FULL_NAME', 'annual:CURRENCY', '10:TEXT', '2:NUMBER']
  .map((s) => { const [n, t] = s.split(':'); return field('company.' + n, n, t); });
company.push(
  rel('company.people', 'people', 'RELATION', 'ONE_TO_MANY', 'person', 'person.company'),
  rel('company.owner', 'owner', 'RELATION', 'MANY_TO_ONE', 'workspaceMember', 'workspaceMember.ownedCompanies'),
  rel('company.target', 'target', 'MORPH_RELATION', 'MANY_TO_ONE', 'person', 'person.x', { morphId: 'morph-1' }),
  rel('company.targetHead', 'targetHead', 'MORPH_RELATION', 'MANY_TO_ONE', 'person', 'person.x', { morphId: 'u-company.targetHead' }),
  rel('company.morphMany', 'morphMany', 'MORPH_RELATION', 'ONE_TO_MANY', 'person', 'person.x', { morphId: 'morph-2' }),
  field('company.broken', 'broken', 'RELATION', { settings: { relationType: 'MANY_TO_ONE' } }),
  rel('company.ghost', 'ghost', 'RELATION', 'MANY_TO_ONE', 'no-such-object', 'x'),
  rel('company.self', 'self', 'RELATION', 'MANY_TO_ONE', 'company', 'company.children'),
  rel('company.children', 'children', 'RELATION', 'ONE_TO_MANY', 'company', 'company.self'),
);
const person = ['id:UUID', 'name:FULL_NAME', 'age:NUMBER', 'createdAt:DATE_TIME', 'birthday:DATE', 'city:TEXT', 'score:NUMERIC', 'role:SELECT']
  .map((s) => { const [n, t] = s.split(':'); return field('person.' + n, n, t); });
person.push(
  rel('person.company', 'company', 'RELATION', 'MANY_TO_ONE', 'company', 'company.people'),
  rel('person.friends', 'friends', 'RELATION', 'ONE_TO_MANY', 'person', 'person.friendOf'),
  rel('person.friendOf', 'friendOf', 'RELATION', 'MANY_TO_ONE', 'person', 'person.friends'),
);
const wm = ['id:UUID', 'name:FULL_NAME', 'userEmail:TEXT', 'createdAt:DATE_TIME', 'lastSeenAt:DATE_TIME', 'joinedOn:DATE', 'visits:NUMBER']
  .map((s) => { const [n, t] = s.split(':'); return field('workspaceMember.' + n, n, t); });
wm.push(rel('workspaceMember.ownedCompanies', 'ownedCompanies', 'RELATION', 'ONE_TO_MANY', 'company', 'company.owner'));
const obj = (id, fields, extra = {}) => ({ id, universalIdentifier: 'u-' + id, nameSingular: id, namePlural: id + 's', fieldIds: fields.map((f) => f.id), ...extra });
const FX = {
  main: {
    flatObjectMetadatas: [obj('company', [...company, { id: 'company.vanished' }]), obj('person', person), obj('workspaceMember', wm)],
    flatFieldMetadatas: [...company, ...person, ...wm],
    rootObjectMetadataId: 'company',
  },
};
// a relation field without `settings`: buildFieldMapsFromFlatObjectMetadata reads `field.settings.relationType` unguarded
FX.nosettings = {
  flatObjectMetadatas: [obj('company', [field('company.name', 'name', 'TEXT'), field('company.noSettings', 'noSettings', 'RELATION', { relationTargetObjectMetadataId: 'person' })]), obj('person', [field('person.name', 'name', 'TEXT')])],
  flatFieldMetadatas: [field('company.name', 'name', 'TEXT'), field('company.noSettings', 'noSettings', 'RELATION', { relationTargetObjectMetadataId: 'person' }), field('person.name', 'name', 'TEXT')],
  rootObjectMetadataId: 'company',
};
// the unit spec's fixture of validate-field-reference-filter-value-or-throw.util.spec.ts
const sf = (name, type) => ({ id: `${name}-id`, name, type, universalIdentifier: `${name}-universal-id` });
const archivedAt = sf('archivedAt', 'DATE_TIME');
const thread = { ...sf('thread', 'RELATION'), relationTargetFieldMetadataId: 'participants-id', settings: { relationType: 'MANY_TO_ONE' } };
const workspaceMember = { ...sf('workspaceMember', 'RELATION'), relationTargetFieldMetadataId: 'participations-id', settings: { relationType: 'MANY_TO_ONE' } };
const participants = { ...sf('participants', 'RELATION'), relationTargetFieldMetadataId: thread.id, settings: { relationType: 'ONE_TO_MANY' } };
const lastReadAt = sf('lastReadAt', 'DATE_TIME');
const title = sf('title', 'TEXT');
const lastActivityAt = sf('lastActivityAt', 'DATE_TIME');
const messageCount = sf('messageCount', 'NUMBER');
const specFields = [archivedAt, lastReadAt, thread, workspaceMember, title, lastActivityAt, messageCount];
FX.spec = {
  flatObjectMetadatas: [
    { id: 'participant-id', nameSingular: 'participant', fieldIds: [archivedAt.id, lastReadAt.id, thread.id, workspaceMember.id] },
    { id: 'thread-id', nameSingular: 'thread', fieldIds: [title.id, lastActivityAt.id, messageCount.id] },
  ],
  flatFieldMetadatas: [...specFields, participants],
  rootObjectMetadataId: 'participant-id',
};

const mapsOf = (fx) => {
  const fields = { byUniversalIdentifier: {}, universalIdentifierById: {}, universalIdentifiersByApplicationId: {} };
  for (const f of fx.flatFieldMetadatas) { const uid = f.universalIdentifier ?? f.id; fields.universalIdentifierById[f.id] = uid; fields.byUniversalIdentifier[uid] = { ...f, universalIdentifier: uid }; }
  const objects = { byUniversalIdentifier: {}, universalIdentifierById: {}, universalIdentifiersByApplicationId: {} };
  for (const o of fx.flatObjectMetadatas) { const uid = o.universalIdentifier ?? o.id; objects.universalIdentifierById[o.id] = uid; objects.byUniversalIdentifier[uid] = { ...o, universalIdentifier: uid }; }
  return { fields, objects };
};
const byName = {};
for (const [name, fx] of Object.entries(FX)) { const m = mapsOf(fx); byName[name] = { ...m, obj: (id) => m.objects.byUniversalIdentifier[m.objects.universalIdentifierById[id]], fld: (id) => m.fields.byUniversalIdentifier[m.fields.universalIdentifierById[id]] }; }

const service = new U.FilterArgProcessorService();
const proc = (fixture, objectId, withObjectMaps, filter) => {
  const m = byName[fixture];
  return service.process({ filter: D(filter), flatObjectMetadata: m.obj(objectId), flatObjectMetadataMaps: withObjectMaps ? m.objects : undefined, flatFieldMetadataMaps: m.fields });
};
const addProc = (fixture, objectId, filter, withObjectMaps = true) => rows.push(row({ fixture, object: objectId, withObjectMaps, filter }, () => proc(fixture, objectId, withObjectMaps, filter), { function: 'process', fixture }));

// ---- value pools -------------------------------------------------------------------------------------------
const UUID_OK = 'f47ac10b-58cc-4372-a567-0e02b2c3d479';
const POOL = {
  text: ['hello', '', 'NULL', 'a%b', ' ', 'x'.repeat(30), 5, true, null, [], ['a'], {}, { a: 1 }],
  number: ['12', '12.5', '1e3', 'abc', '5abc', ' 7 ', '0x10', '', '-0', 'Infinity', '1e400', '99999999999999999999', '.5', '5.', '-3', '+4', 12, 12.5, 0, -3, 1e21, true, null, [], { a: 1 }, ['1']],
  bool: ['true', 'false', 'TRUE', 'True', '1', '0', '', ' true', true, false, null, 1, 0, [], {}],
  uuid: [UUID_OK, UUID_OK.toUpperCase(), '00000000-0000-0000-0000-000000000000', 'f47ac10b-58cc-6372-a567-0e02b2c3d479', 'not-a-uuid', '', ' ' + UUID_OK, UUID_OK + '\n', null, 5, true, [UUID_OK], {}],
  date: ['2024-01-15', '2024-1-5', '15.01.2024', '2024-02-30', '2024-13-01', '2024-01-15T10:00:00Z', '20240115', '2024', 'x', '', ' 2024-01-15', null, 5, true, [], {}],
  datetime: ['2024-01-15T10:00:00Z', '2024-01-15T10:00:00.123Z', '2024-01-15T10:00:00+02:00', '2024-01-15T10:00:00', '2024-01-15 10:00:00', '2024-01-15', '2024-01-15T25:00:00Z', 'x', '', null, 5, true, [], {}],
  isVal: ['NULL', 'NOT_NULL', 'null', 'NOT NULL', '', null, true, 1, [], {}],
  isEmpty: [true, false, 'true', null, 0, 1, [], {}],
  list: [[], ['a'], ['a', 'b'], [null], ['a', null], 'a', 5, null, {}, [1, 2], [true], [['a']], ['NULL']],
  numList: [['1', '2'], [1, 2], [], [null], ['x'], ['1', 'x'], [1, null, '3'], ['0x10'], ['1e3'], [true], [[1]]],
  boolList: [['true', 'false'], [true, false], [null], ['x'], ['TRUE']],
  uuidList: [[UUID_OK], [UUID_OK, 'bad'], [], [null], ['']],
  dateList: [['2024-01-15'], ['2024-01-15', 'x'], [null], []],
  dtList: [['2024-01-15T10:00:00Z'], ['x'], [null]],
  ref: ['createdAt', 'updatedAt', 'closeDate', 'name', 'employees', 'position', 'amount', 'company.createdAt', 'owner.lastSeenAt', 'owner.createdAt', 'people.createdAt', 'self.createdAt', 'a.b.c', '', '.', 'createdAt.', '.createdAt', 5, null, true, ['createdAt'], 'nope', 'constructor', 'owner.nope', 'age', 'birthday', 'lastSeenAt', 'joinedOn', 'visits', 'friendOf.createdAt', 'friends.createdAt'],
};
const TYPE_POOL = {
  TEXT: ['text'], NUMBER: ['number'], NUMERIC: ['number'], POSITION: ['number'], BOOLEAN: ['bool'], DATE: ['date'], DATE_TIME: ['datetime'], UUID: ['uuid'], RELATION: ['uuid'], MORPH_RELATION: ['uuid'],
  ARRAY: ['text'], MULTI_SELECT: ['text'], SELECT: ['text', 'number'], RATING: ['text', 'number'], RAW_JSON: ['text'], FILES: ['text'], RICH_TEXT: ['text'],
};
const listPoolOf = (type) => (['NUMBER', 'NUMERIC', 'POSITION', 'RATING'].includes(type) ? [...POOL.numList, ...POOL.list.slice(0, 5)] : type === 'BOOLEAN' ? [...POOL.boolList, ...POOL.list.slice(0, 5)] : ['UUID', 'RELATION', 'MORPH_RELATION'].includes(type) ? [...POOL.uuidList, ...POOL.list.slice(0, 5)] : type === 'DATE' ? [...POOL.dateList, ...POOL.list.slice(0, 5)] : type === 'DATE_TIME' ? [...POOL.dtList, ...POOL.list.slice(0, 5)] : POOL.list);
const OPS = ['eq', 'neq', 'gt', 'gte', 'lt', 'lte', 'in', 'is', 'like', 'ilike', 'startsWith', 'endsWith', 'containsAny', 'containsIlike', 'isEmptyArray', 'search', 'gtField', 'gteField', 'ltField', 'lteField', 'bogus', '', 'EQ', 'constructor', '__proto__', ' eq'];
const valueFor = (op, type) => {
  if (op === 'is') return pick(POOL.isVal);
  if (op === 'isEmptyArray') return pick(POOL.isEmpty);
  if (op === 'in') return pick(listPoolOf(type));
  if (op === 'containsAny') return pick(POOL.list);
  if (['gtField', 'gteField', 'ltField', 'lteField'].includes(op)) return pick(POOL.ref);
  if (['like', 'ilike', 'startsWith', 'endsWith', 'containsIlike'].includes(op)) return pick(POOL.text);
  return pick(POOL[pick(Object.hasOwn(TYPE_POOL, type) ? TYPE_POOL[type] : ['text'])]);
};

// ---- the three upstream spec cases of validate-and-transform-operator-and-value.util.spec.ts, then more ---------
const fm = (type) => ({ type, name: 'testField' });
const addOp = (fieldName, filterValue, type) => rows.push(row({ fieldName, filterValue, type }, () => U.validateAndTransformOperatorAndValue(fieldName, D(filterValue), fm(type)), { function: 'validateAndTransformOperatorAndValue' }));
addOp('testField', { eq: 'hello' }, 'TEXT');
addOp('testField', null, 'TEXT');
addOp('testField', {}, 'TEXT');
for (const type of [...TYPES, 'NOPE', '', 'constructor']) {
  for (const fv of [null, 'x', 5, true, [], [{ eq: 1 }], {}, { eq: 'a', neq: 'b' }]) addOp('f', fv, type);
  for (const op of OPS) { for (let k = 0; k < 2; k++) addOp('testField', { [op]: valueFor(op, type) }, type); }
}
for (let i = 0; i < 300; i++) { const type = pick(TYPES); const op = pick(OPS.slice(0, 20)); addOp(pick(['testField', 'a.b', '', 'ünï']), { [op]: valueFor(op, type) }, type); }

// ---- validateAndTransformValueOrThrow / ByFieldType (value may be undefined / NaN: top-level tags) ------------------
const SPECIAL = [{ $js: 'undefined' }, { $js: 'NaN' }, { $js: 'Infinity' }, { $js: '-Infinity' }, { $js: '-0' }];
const addVal = (operator, value, type) => rows.push(row({ operator, value, type }, () => U.validateAndTransformValueOrThrow(operator, D(value), fm(type), 'testField'), { function: 'validateAndTransformValueOrThrow' }));
for (const type of TYPES) for (const op of OPS.slice(0, 20)) { for (const v of SPECIAL) addVal(op, v, type); for (let k = 0; k < 3; k++) addVal(op, valueFor(op, type), type); }
for (let i = 0; i < 250; i++) { const type = pick(TYPES); const op = pick(OPS.slice(0, 20)); addVal(op, rnd() < 0.1 ? pick(SPECIAL) : valueFor(op, type), type); }
const addByType = (value, type) => rows.push(row({ value, type }, () => U.validateAndTransformValueByFieldType(D(value), fm(type), 'testField'), { function: 'validateAndTransformValueByFieldType' }));
for (const type of TYPES) { for (const v of SPECIAL) addByType(v, type); for (const pool of Object.values(POOL).slice(0, 4)) for (const v of pool) addByType(v, type); }
for (const v of ['true', 'false', 'TRUE', 'x', '', true, false, null, 1, [], {}, ...SPECIAL]) rows.push(row({ value: v }, () => U.parseBooleanFromStringValue(D(v)), { function: 'parseBooleanFromStringValue' }));

// ---- validateFieldReferenceFilterValueOrThrow: the spec's 11 cases and more over its fixture and the main one ------
const addRef = (fixture, operator, value, fieldId, objectId, parentObjectId, parentRelationFieldId) => {
  const m = byName[fixture];
  const input = { fixture, operator, value, fieldName: m.fld(fieldId).name, fieldId, objectId, parentObjectId: parentObjectId ?? null, parentRelationFieldId: parentRelationFieldId ?? null };
  rows.push(row(input, () => U.validateFieldReferenceFilterValueOrThrow({
    operator, value: D(value), fieldMetadata: m.fld(fieldId), fieldName: input.fieldName, flatObjectMetadata: m.obj(objectId),
    parentFlatObjectMetadata: parentObjectId ? m.obj(parentObjectId) : undefined, parentRelationFieldMetadata: parentRelationFieldId ? m.fld(parentRelationFieldId) : undefined, flatFieldMetadataMaps: m.fields,
  }), { function: 'validateFieldReferenceFilterValueOrThrow', fixture }));
};
// spec: archivedAt (date-time) on participant, inside the relation filter from thread via `participants`
const inside = (op, v) => addRef('spec', op, v, 'archivedAt-id', 'participant-id', 'thread-id', 'participants-id');
const outside = (op, v) => addRef('spec', op, v, 'archivedAt-id', 'participant-id');
inside('gtField', 'lastReadAt');
inside('ltField', 'thread.lastActivityAt');
outside('ltField', 'thread.lastActivityAt');
inside('ltField', 'workspaceMember.createdAt');
inside('gtField', 'lastActivityAt');
for (const v of [{ $js: 'undefined' }, '', 42, 'thread.owner.createdAt']) inside('gtField', v);
for (const v of ['title', 'messageCount']) inside('gtField', `thread.${v}`);
for (const op of ['gtField', 'gteField', 'ltField', 'lteField']) {
  for (const v of ['lastReadAt', 'thread.lastActivityAt', 'thread.title', 'thread.messageCount', 'thread.nope', 'nope', 'archivedAt', 'workspaceMember.x', 'thread', 'constructor', 'thread.constructor', 'a.b', '.x', 'x.', '', null, 7, true, ['lastReadAt']]) { inside(op, v); outside(op, v); }
  // the other field types on the left
  for (const [fid, oid] of [['messageCount-id', 'thread-id'], ['title-id', 'thread-id'], ['lastActivityAt-id', 'thread-id'], ['lastReadAt-id', 'participant-id']]) for (const v of ['title', 'messageCount', 'lastActivityAt', 'lastReadAt', 'archivedAt', 'thread.title']) { addRef('spec', op, v, fid, oid); addRef('spec', op, v, fid, oid, 'participant-id', 'thread-id'); addRef('spec', op, v, fid, oid, 'participant-id', 'workspaceMember-id'); }
}
// the main fixture: relation back to the parent through each relation
const mainPairs = [
  ['person', 'person.createdAt', 'company', 'company.people'], ['workspaceMember', 'workspaceMember.createdAt', 'company', 'company.owner'], ['company', 'company.createdAt', 'person', 'person.company'],
  ['person', 'person.age', 'company', 'company.people'], ['person', 'person.birthday', 'company', 'company.people'], ['person', 'person.score', 'company', 'company.people'],
];
for (const [oid, fid, poid, prf] of mainPairs) for (const op of ['gtField', 'ltField']) for (const v of POOL.ref) { addRef('main', op, v, fid, oid, poid, prf); addRef('main', op, v, fid, oid); }

// ---- process: hand-picked, then seeded --------------------------------------------------------------------------
const C = 'company';
const picks = [
  undefined, null, {}, [], 'x', 5, true, [{ name: { eq: 'a' } }], 'ab',
  { name: { eq: 'Acme' } }, { name: { eq: 'a', neq: 'b' } }, { name: {} }, { name: null }, { name: 'x' }, { name: [] }, { nope: { eq: 1 } }, { constructor: { eq: 1 } }, { toString: { eq: 1 } }, { __proto__x: 1 },
  { and: [{ name: { eq: 'a' } }, { employees: { gt: '5' } }] }, { or: [] }, { or: [{}], and: [] }, { and: null }, { or: 'x' }, { and: {} }, { and: 5 }, { and: [null] }, { and: ['x'] }, { and: [5] },
  { not: { name: { eq: 'a' } } }, { not: null }, { not: 'ab' }, { not: 5 }, { not: [] }, { not: [{ name: { eq: 'a' } }] }, { not: { not: { not: { name: { is: 'NULL' } } } } },
  { employees: { eq: '12.5' } }, { employees: { in: ['1', '2'] } }, { employees: { in: ['1', null] } }, { employees: { in: 'x' } }, { employees: { gt: 'abc' } }, { employees: { is: 'NULL' } }, { employees: { gtField: 'position' } }, { employees: { gtField: 'amount' } }, { employees: { gtField: 'name' } }, { employees: { gtField: 'createdAt' } }, { employees: { gtField: 'nope' } }, { employees: { gtField: 5 } }, { employees: { gtField: 'owner.x' } },
  { createdAt: { gtField: 'updatedAt' } }, { createdAt: { gtField: 'closeDate' } }, { closeDate: { ltField: 'createdAt' } }, { closeDate: { ltField: 'closeDate' } },
  { isActive: { eq: 'true' } }, { isActive: { eq: 'yes' } }, { isActive: { in: ['true'] } }, { isActive: { is: 'NOT_NULL' } },
  { id: { eq: UUID_OK } }, { id: { in: [UUID_OK, 'bad'] } }, { id: { eq: 'bad' } }, { ownerId: { eq: UUID_OK } }, { ownerId: { eq: 'bad' } }, { ownerId: { is: 'NULL' } },
  { owner: { eq: UUID_OK } }, { owner: UUID_OK }, { owner: null }, { owner: 'x' }, { owner: { id: { eq: UUID_OK } } }, { owner: {} }, { owner: { name: { firstName: { eq: 'a' } } } },
  { owner: { userEmail: { eq: 'a@b.c' } } }, { owner: { nope: { eq: 1 } } }, { owner: { ownedCompanies: { name: { eq: 'x' } } } }, { owner: { lastSeenAt: { gtField: 'createdAt' } } }, { owner: { lastSeenAt: { gtField: 'nope' } } }, { owner: { lastSeenAt: { gtField: 'ownedCompanies.createdAt' } } }, { owner: { lastSeenAt: { gtField: 'visits' } } }, { owner: { and: [{ visits: { gt: 3 } }, { not: { visits: { lt: '1' } } }] } },
  { owner: { not: { owner: {} } } },
  { people: { age: { gt: 18 } } }, { people: { age: { gt: 'x' } } }, { people: { company: { name: { eq: 'a' } } } }, { people: { companyId: { eq: UUID_OK } } }, { people: { createdAt: { gtField: 'company.createdAt' } } }, { people: { createdAt: { gtField: 'company.age' } } }, { people: { createdAt: { gtField: 'createdAt' } } }, { people: { birthday: { gtField: 'company.createdAt' } } }, { people: { birthday: { gtField: 'company.closeDate' } } }, { people: { createdAt: { gtField: 'company.nope' } } }, { people: { createdAt: { gtField: 'friendOf.createdAt' } } },
  { people: { age: { gtField: 'score' } } }, { people: { friends: { age: { gt: 1 } } } }, { people: 5 }, { people: null },
  { target: { id: { eq: UUID_OK } } }, { target: UUID_OK }, { targetId: { eq: UUID_OK } }, { targetHead: { id: { eq: UUID_OK } } }, { targetHeadId: { eq: UUID_OK } }, { morphMany: { id: { eq: UUID_OK } } },
  { broken: { id: { eq: UUID_OK } } }, { broken: 5 }, { ghost: { id: { eq: UUID_OK } } }, { ghostId: { eq: UUID_OK } }, { noSettings: { id: { eq: UUID_OK } } }, { self: { name: { eq: 'a' } } }, { self: { self: {} } }, { children: { children: {} } }, { self: { children: { name: { eq: 'a' } } } }, { children: { self: { name: { eq: 'x' } } } },
  { vanished: { eq: 1 } }, { vanishedId: { eq: 1 } },
  { domain: { primaryLinkUrl: { eq: 'a' } } }, { domain: { primaryLinkUrl: { eq: 5 } } }, { domain: { primaryLinkUrl: { ilike: '%a%' } } }, { domain: { secondaryLinks: { like: 'a' } } }, { domain: { nope: { eq: 'a' } } }, { domain: {} }, { domain: null }, { domain: 5 }, { domain: 'ab' }, { domain: [] }, { domain: { primaryLinkUrl: { gtField: 'x' } } }, { domain: { primaryLinkUrl: {} } }, { domain: { primaryLinkUrl: null } }, { domain: { primaryLinkUrl: { is: 'NULL' } } }, { domain: { primaryLinkLabel: { eq: 'a' }, primaryLinkUrl: { eq: 'b' } } }, { domain: { eq: 'x' } }, { domain: { is: 'NULL' } },
  { address: { addressLat: { gt: '1.5' } }, createdBy: { source: { in: ['EMAIL', 'API'] } } }, { address: { addressLat: { gtField: 'x' } } }, { annual: { amountMicros: { gt: '5' }, currencyCode: { eq: 'EUR' } } }, { annual: { amountMicros: { gt: 'x' } } }, { fullName: { firstName: { eq: 'a' }, lastName: { startsWith: 'b' } } }, { emails: { primaryEmail: { eq: 'a@b.c' }, additionalEmails: { containsIlike: 'a' } } }, { phones: { primaryPhoneNumber: { eq: '1' } } }, { body: { blocknote: { ilike: 'a' } } }, { body: { markdown: { ilike: 'a' } } }, { body: { markdown: { eq: 'a' } } }, { createdBy: { name: { eq: 'a' } } }, { createdBy: { context: { is: 'NULL' } } },
  { tags: { containsAny: ['a'] } }, { tags: { containsAny: 'a' } }, { tags: { isEmptyArray: true } }, { tags: { isEmptyArray: 'true' } }, { labels: { containsIlike: 'a' } }, { labels: { containsIlike: 5 } }, { stage: { eq: 'OPEN' } }, { stage: { in: ['A', 'B'] } }, { stage: { containsAny: ['A'] } }, { rating: { gt: 'RATING_2' } }, { notes: { like: 'a' } }, { notes: { eq: 'a' } }, { body: { ilike: 'a' } }, { files: { is: 'NULL' } }, { files: { eq: 'a' } }, { position: { gt: '1.5' } }, { amount: { gte: '99999999999999999999' } }, { searchVector: { eq: 'x' } }, { searchVector: { is: 'NULL' } }, { searchVector: { search: 'x' } },
  { 10: { eq: 'a' }, 2: { eq: 3 } }, { name: { eq: 'a' }, 10: { eq: 'b' }, 2: { eq: 1 } },
];
const PROTO = ['constructor', '__defineGetter__', '__defineSetter__', 'hasOwnProperty', '__lookupGetter__', '__lookupSetter__', 'isPrototypeOf', 'propertyIsEnumerable', 'toString', 'valueOf', '__proto__', 'toLocaleString'];
for (const k of PROTO) { picks.push({ [k]: { eq: 1 } }); picks.push(JSON.parse(`{"${k}": {"eq": 1}}`)); picks.push({ [k + 'Id']: { eq: UUID_OK } }); picks.push({ owner: { [k]: { eq: 1 } } }); picks.push({ createdAt: { gtField: k } }); picks.push({ people: { createdAt: { gtField: k + '.createdAt' } } }); }
for (const f of picks) { addProc('main', C, f, true); addProc('main', C, f, false); }
for (const f of [{ people: { age: { gt: 1 } } }, { owner: { name: { firstName: { eq: 'a' } } } }, { people: { createdAt: { gtField: 'company.createdAt' } } }, { createdAt: { gtField: 'updatedAt' } }, { and: [{ owner: {} }] }, { target: { id: { eq: UUID_OK } } }]) { addProc('main', 'person', f, true); addProc('main', 'workspaceMember', f, true); addProc('main', 'person', f, false); }
addProc('nosettings', 'company', { name: { eq: 'a' } }); addProc('nosettings', 'person', { name: { eq: 'a' } }); addProc('nosettings', 'company', {}); addProc('nosettings', 'company', undefined);
addProc('main', 'person', { company: { people: {} } }); addProc('main', 'person', { company: { name: { eq: 'a' } }, friendOf: { age: { gt: 1 } } }); addProc('main', 'person', { friends: { friendOf: {} } });
addProc('main', 'workspaceMember', { ownedCompanies: { people: {} } }); addProc('main', 'workspaceMember', { ownedCompanies: { name: { eq: 'x' } } });
// the spec fixture's objects
for (const f of [{ archivedAt: { gtField: 'lastReadAt' } }, { thread: { lastActivityAt: { gtField: 'archivedAt' } } }, { thread: { title: { eq: 'a' } } }, { threadId: { eq: UUID_OK } }, { thread: { messageCount: { gt: 1 } } }, { workspaceMember: { x: 1 } }]) { addProc('spec', 'participant-id', f); addProc('spec', 'participant-id', f, false); }
addProc('spec', 'thread-id', { participants: { archivedAt: { gtField: 'thread.lastActivityAt' } } });
addProc('spec', 'thread-id', { participants: { archivedAt: { ltField: 'thread.messageCount' } } });
addProc('spec', 'thread-id', { participants: { thread: {} } });

// seeded random filters over the main fixture
const fieldsOf = (objId) => FX.main.flatFieldMetadatas.filter((f) => f.objectMetadataId === objId && f.type !== 'MORPH_RELATION' || (f.objectMetadataId === objId && f.morphId !== 'u-' + f.id));
const COMPOSITE_SUB = {
  LINKS: ['primaryLinkLabel', 'primaryLinkUrl', 'secondaryLinks'], ADDRESS: ['addressStreet1', 'addressCity', 'addressLat', 'addressLng', 'addressCountry'], CURRENCY: ['amountMicros', 'currencyCode'], FULL_NAME: ['firstName', 'lastName'],
  ACTOR: ['source', 'name', 'context', 'workspaceMemberId'], EMAILS: ['primaryEmail', 'additionalEmails'], PHONES: ['primaryPhoneNumber', 'primaryPhoneCountryCode', 'additionalPhones'], RICH_TEXT: ['blocknote', 'markdown'],
};
const SUBTYPE = { primaryLinkLabel: 'TEXT', primaryLinkUrl: 'TEXT', secondaryLinks: 'RAW_JSON', addressStreet1: 'TEXT', addressCity: 'TEXT', addressLat: 'NUMERIC', addressLng: 'NUMERIC', addressCountry: 'TEXT', amountMicros: 'NUMERIC', currencyCode: 'TEXT', firstName: 'TEXT', lastName: 'TEXT', source: 'SELECT', name: 'TEXT', context: 'RAW_JSON', workspaceMemberId: 'UUID', primaryEmail: 'TEXT', additionalEmails: 'RAW_JSON', primaryPhoneNumber: 'TEXT', primaryPhoneCountryCode: 'TEXT', additionalPhones: 'RAW_JSON', blocknote: 'RAW_JSON', markdown: 'TEXT' };
const scalarFilter = (type, depth) => {
  const roll = rnd();
  if (roll < 0.04) return pick([null, 'x', 5, [], true]);
  if (roll < 0.08) return {};
  const n = roll < 0.12 ? 2 : 1;
  const out = {};
  for (let i = 0; i < n; i++) { const op = rnd() < 0.8 ? pick(OPS.slice(0, 20)) : pick(OPS); out[op] = valueFor(op, type); }
  return out;
};
const VALID = {
  num: ['12', 5, '12.5', 0, -3, '1e3'], text: ['hello', 'a b', ''], bool: ['true', true, false, 'false'], uuid: [UUID_OK], date: ['2024-01-15', '1999-12-31'], dt: ['2024-01-15T10:00:00Z', '2024-01-15T10:00:00.123+02:00'],
};
const classOf = (t) => (['NUMBER', 'NUMERIC', 'POSITION'].includes(t) ? 'num' : t === 'BOOLEAN' ? 'bool' : ['UUID', 'RELATION', 'MORPH_RELATION'].includes(t) ? 'uuid' : t === 'DATE' ? 'date' : t === 'DATE_TIME' ? 'dt' : 'text');
const validFilter = (type) => {
  const cls = classOf(type);
  const ops = { num: ['eq', 'neq', 'gt', 'gte', 'lt', 'lte', 'in', 'is'], text: ['eq', 'neq', 'in', 'is', 'like', 'ilike', 'startsWith', 'endsWith'], bool: ['eq', 'is'], uuid: ['eq', 'neq', 'in', 'is'], date: ['eq', 'gt', 'lte', 'in', 'is'], dt: ['eq', 'gt', 'lte', 'in', 'is'] }[cls];
  let op = pick(ops);
  if (type === 'ARRAY') op = pick(['containsIlike', 'is', 'isEmptyArray']);
  else if (type === 'MULTI_SELECT') op = pick(['containsAny', 'is', 'isEmptyArray']);
  else if (['SELECT', 'RATING'].includes(type)) op = pick(['eq', 'in', 'containsAny', 'is', 'isEmptyArray', 'gt']);
  else if (['RAW_JSON', 'FILES'].includes(type)) op = pick(['is', 'like', 'ilike']);
  else if (type === 'RICH_TEXT') op = 'ilike';
  else if (type === 'TS_VECTOR') op = pick(['eq', 'neq', 'is']);
  if (op === 'is') return { is: pick(['NULL', 'NOT_NULL']) };
  if (op === 'isEmptyArray') return { isEmptyArray: pick([true, false]) };
  if (op === 'containsAny') return { containsAny: pick([['a'], ['a', 'b']]) };
  if (op === 'in') return { in: [pick(VALID[cls]), pick(VALID[cls]), ...(rnd() < 0.3 ? [null] : [])] };
  if (op === 'containsIlike') return { containsIlike: 'a' };
  if (['like', 'ilike', 'startsWith', 'endsWith'].includes(op)) return { [op]: pick(VALID.text) };
  return { [op]: pick(VALID[cls]) };
};
const relFilter = (objId, depth) => {
  if (rnd() < 0.15) return pick([UUID_OK, null, 5, 'x', [], { eq: UUID_OK }]);
  return genFilter(objId, depth + 1);
};
let STRICT = false;
function genFilter(objId, depth) {
  const out = {};
  const n = 1 + int(3);
  const fields = fieldsOf(objId);
  if (fields.length === 0) return { id: { eq: 'x' } };
  const scalar = (type) => (STRICT && rnd() < 0.92 ? validFilter(type) : scalarFilter(type, depth));
  for (let i = 0; i < n; i++) {
    const roll = rnd();
    if (roll < 0.12 && depth < 3) { const k = pick(['and', 'or']); out[k] = !STRICT && rnd() < 0.07 ? pick([null, 'x', {}, 5]) : Array.from({ length: int(3) }, () => genFilter(objId, depth + 1)); continue; }
    if (roll < 0.17 && depth < 3) { out.not = !STRICT && rnd() < 0.07 ? pick([null, 'ab', 5, []]) : genFilter(objId, depth + 1); continue; }
    if (!STRICT && roll < 0.24) { out[pick(['nope', 'Name', 'constructor', '', 'ownerIdd', 'peopleId', 'targetHeadId', 'toString'])] = scalarFilter('TEXT', depth); continue; }
    const f = pick(fields);
    const joinCol = f.settings?.relationType === 'MANY_TO_ONE' && rnd() < 0.3;
    const key = joinCol ? f.name + 'Id' : f.name;
    if (joinCol) { out[key] = scalar('UUID'); continue; }
    if (f.type === 'RELATION' || f.type === 'MORPH_RELATION') { out[key] = STRICT && !(f.settings?.relationType === 'MANY_TO_ONE' || (f.type === 'RELATION' && f.settings?.relationType === 'ONE_TO_MANY')) ? scalar('UUID') : relFilter(f.relationTargetObjectMetadataId ?? 'company', depth); continue; }
    if (COMPOSITE_SUB[f.type]) {
      if (!STRICT && rnd() < 0.08) { out[key] = pick([null, 'x', 5, [], {}, scalarFilter('TEXT', depth)]); continue; }
      const sub = {}; const m = 1 + int(2);
      for (let j = 0; j < m; j++) { const sn = !STRICT && rnd() < 0.1 ? pick(['nope', '__typename', 'Name', '']) : pick(COMPOSITE_SUB[f.type]); sub[sn] = scalar(SUBTYPE[sn] || 'TEXT'); }
      out[key] = sub; continue;
    }
    out[key] = scalar(f.type);
  }
  return out;
}
for (let i = 0; i < 2300; i++) { STRICT = i % 3 !== 0; const o = pick(['company', 'company', 'person', 'workspaceMember']); addProc('main', o, genFilter(o, 0), rnd() < 0.9); }

writeGolden('filter-arg-processor', {
  source: 'packages/twenty-server/src/engine/api/common/common-args-processors/filter-arg-processor/{filter-arg-processor.service.ts, utils/validate-and-transform-*.util.ts, utils/validate-field-reference-filter-value-or-throw.util.ts}; packages/twenty-shared/src/workflow/utils/parseBooleanFromStringValue.ts',
  function: 'process | validateAndTransformOperatorAndValue | validateAndTransformValueOrThrow | validateAndTransformValueByFieldType | validateFieldReferenceFilterValueOrThrow | parseBooleanFromStringValue',
  extra: { notes: 'group file; `fixtures` hold upstream\'s flat metadata (flatObjectMetadatas, flatFieldMetadatas); `process` rows say fixture/object/withObjectMaps (flatObjectMetadataMaps undefined when false); the maps are built as the unit specs do. validateFieldReferenceFilterValueOrThrow rows: operator, value, fieldId (the left field), objectId, parentObjectId / parentRelationFieldId (null = undefined). Inputs hold no NaN / undefined nested in a filter; top-level value tags only in the validateAndTransform* and parseBoolean rows. date-fns 4.4.0 (the repo pin), real code, Node v24.13.0.', fixtures: FX },
}, rows);
