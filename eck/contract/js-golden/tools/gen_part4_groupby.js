// Golden rows for Q-036 group_by_args: GroupByArgProcessorService, validateAndTransformGroupByFieldsOrThrow and the
// shared helpers of groupBy support, from upstream's real code (bundle_part4.ts -> upstream_part4.cjs).
//   node gen_part4_groupby.js        (needs tools/upstream_part4.cjs)
// File written: ../group-by-args.json
// Rows (function; input):
//   validateAndTransformGroupByFieldsOrThrow {fixture, object, groupBy}  -> list of GroupByField as
//        {fieldMetadataId, nestedFieldMetadataId?, subFieldName?, nestedSubFieldName?, shouldUnnest?, dateGranularity?, weekStartDay?, timeZone?}
//        (an undefined member is left out; `shouldUnnest` is present only when the upstream object has the key)
//   process {groupBy}; getAvailableAggregations {fixture, object, unreadable}; validateAggregateFieldKeysOrThrow
//   {fixture, object, keys}; resolveToolAggregateFieldKeyOrThrow {fixture, object, operation, name};
//   isFieldMetadataSupportedInGroupBy {type, name, isSystem, relationType}; isCompositePropertySupportedInGroupBy
//   {type, hidden}; getGroupableSubFieldsForCompositeType {type, options}; isGroupByDateFieldDefinition {value};
//   isRelationNestedFieldSupportedInGroupBy {nestedFieldName, field}; isFieldMetadataArrayKind {type}.
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const { rng, row, writeGolden } = require('./lib.js');
const { D } = require('./lib_part3.js');
const U = require('./upstream_part4.cjs');

const r = rng('part4-group-by');
const { pick, int, rnd } = r;
const rows = [];

// ---- fixtures (upstream's flat form) ---------------------------------------------------------------------------
// getFlatFieldMetadataMock defaults: settings null, isSystem false, morphId null, relation targets null
const field = (id, name, type, extra = {}) => ({ id, universalIdentifier: 'u-' + id, name, type, objectMetadataId: id.split('.')[0], isNullable: true, isSystem: false, settings: null, morphId: null, relationTargetFieldMetadataId: null, relationTargetObjectMetadataId: null, ...extra });
const rel = (id, name, type, relationType, targetObject, extra = {}) => field(id, name, type, { settings: { relationType }, relationTargetObjectMetadataId: targetObject, ...extra });
const mk = (obj, list) => list.map((s) => { const [n, t, sys] = s.split(':'); return field(obj + '.' + n, n, t, sys ? { isSystem: true } : {}); });
const mkObj = (id, fields, extra = {}) => ({ id, universalIdentifier: 'u-' + id, nameSingular: id, namePlural: id + 's', fieldIds: fields.map((f) => f.id), ...extra });

const companyScalars = mk('company', ['id:UUID', 'name:TEXT', 'tags:MULTI_SELECT', 'aliases:ARRAY', 'startedAt:DATE_TIME', 'closeDate:DATE', 'createdAt:DATE_TIME:s', 'updatedAt:DATE_TIME:s', 'deletedAt:DATE_TIME', 'createdBy:ACTOR:s', 'updatedBy:ACTOR:s', 'creator:ACTOR', 'sysText:TEXT:s', 'contactName:FULL_NAME', 'address:ADDRESS', 'domain:LINKS', 'emails:EMAILS', 'phones:PHONES', 'annual:CURRENCY', 'body:RICH_TEXT', 'notes:RAW_JSON', 'files:FILES', 'position:POSITION', 'searchVector:TS_VECTOR', 'stage:SELECT', 'rating:RATING', 'isActive:BOOLEAN', 'amount:NUMBER', 'price:NUMERIC', 'ownerId:TEXT']);
companyScalars.push(field('company.textCreatedBy', 'createdBy', 'TEXT', { isSystem: true }));
const companyRels = [
  rel('company.owner', 'owner', 'RELATION', 'MANY_TO_ONE', 'person'),
  rel('company.people', 'people', 'RELATION', 'ONE_TO_MANY', 'person'),
  rel('company.target', 'target', 'MORPH_RELATION', 'MANY_TO_ONE', 'person', { morphId: 'morph-1' }),
  rel('company.targetHead', 'targetHead', 'MORPH_RELATION', 'MANY_TO_ONE', 'person', { morphId: 'u-company.targetHead' }),
  rel('company.morphMany', 'morphMany', 'MORPH_RELATION', 'ONE_TO_MANY', 'person', { morphId: 'morph-2' }),
  field('company.broken', 'broken', 'RELATION', { settings: { relationType: 'MANY_TO_ONE' } }),
  rel('company.ghost', 'ghost', 'RELATION', 'MANY_TO_ONE', 'no-such-object'),
  rel('company.parent', 'parent', 'RELATION', 'MANY_TO_ONE', 'company'),
  rel('company.sysRel', 'sysRel', 'RELATION', 'MANY_TO_ONE', 'person', { isSystem: true }),
];
const personFields = [...mk('person', ['id:UUID', 'name:FULL_NAME', 'age:NUMBER', 'createdAt:DATE_TIME:s', 'birthday:DATE', 'city:TEXT', 'address:ADDRESS', 'notes:RAW_JSON', 'tags:MULTI_SELECT', 'sysField:TEXT:s', 'createdBy:ACTOR:s', 'creator:ACTOR', 'domain:LINKS', 'body:RICH_TEXT', 'place:POSITION', 'deletedAt:DATE_TIME']),
  rel('person.company', 'company', 'RELATION', 'MANY_TO_ONE', 'company'),
  rel('person.friends', 'friends', 'RELATION', 'ONE_TO_MANY', 'person'),
  rel('person.friend', 'friend', 'RELATION', 'MANY_TO_ONE', 'person'),
  rel('person.employer', 'employer', 'MORPH_RELATION', 'MANY_TO_ONE', 'company', { morphId: 'morph-3' }),
  rel('person.hq', 'hq', 'MORPH_RELATION', 'ONE_TO_MANY', 'company', { morphId: 'morph-4' }),
];
const FX = {
  main: { flatObjectMetadatas: [mkObj('company', [...companyScalars, ...companyRels, { id: 'company.vanished' }]), mkObj('person', personFields)], flatFieldMetadatas: [...companyScalars, ...companyRels, ...personFields], rootObjectMetadataId: 'company' },
};
// a person field named `undefined`: `fieldIdByName[undefined]` finds it when a relation groupBy names no nested field
const personU = [...personFields, field('person.undefined', 'undefined', 'TEXT')];
FX.undefinedField = { flatObjectMetadatas: [FX.main.flatObjectMetadatas[0], mkObj('person', personU)], flatFieldMetadatas: [...companyScalars, ...companyRels, ...personU], rootObjectMetadataId: 'company' };
// a relation field whose `settings` is null (the mock default): buildFieldMapsFromFlatObjectMetadata reads `field.settings.relationType`
const nullSettingsField = field('company.nullSettings', 'nullSettings', 'RELATION', { relationTargetObjectMetadataId: 'person' });
FX.nullSettings = { flatObjectMetadatas: [mkObj('company', [companyScalars[1], nullSettingsField]), mkObj('person', [personFields[0]])], flatFieldMetadatas: [companyScalars[1], nullSettingsField, personFields[0]], rootObjectMetadataId: 'company' };
// the spec's fixture (validate-and-transform-group-by-fields-or-throw.util.spec.ts)
const specFields = [['tags', 'MULTI_SELECT'], ['aliases', 'ARRAY'], ['name', 'TEXT'], ['contactName', 'FULL_NAME'], ['startedAt', 'DATE_TIME']].map(([n, t]) => field(`company-${n}-field-id`, n, t, { universalIdentifier: `company-${n}-field-universal-id`, objectMetadataId: 'company-object-id' }));
FX.spec = { flatObjectMetadatas: [{ id: 'company-object-id', universalIdentifier: 'company-object-universal-id', nameSingular: 'company', namePlural: 'companies', fieldIds: specFields.map((f) => f.id) }], flatFieldMetadatas: specFields, rootObjectMetadataId: 'company-object-id' };

const mapsOf = (fx) => {
  const fields = { byUniversalIdentifier: {}, universalIdentifierById: {}, universalIdentifiersByApplicationId: {} };
  for (const f of fx.flatFieldMetadatas) { const uid = f.universalIdentifier ?? f.id; fields.universalIdentifierById[f.id] = uid; fields.byUniversalIdentifier[uid] = { ...f, universalIdentifier: uid }; }
  const objects = { byUniversalIdentifier: {}, universalIdentifierById: {}, universalIdentifiersByApplicationId: {} };
  for (const o of fx.flatObjectMetadatas) { const uid = o.universalIdentifier ?? o.id; objects.universalIdentifierById[o.id] = uid; objects.byUniversalIdentifier[uid] = { ...o, universalIdentifier: uid }; }
  return { fields, objects, obj: (id) => objects.byUniversalIdentifier[objects.universalIdentifierById[id]] };
};
const M = {};
for (const [name, fx] of Object.entries(FX)) M[name] = mapsOf(fx);

const encField = (g) => {
  const o = { fieldMetadataId: g.fieldMetadata.id };
  if (g.nestedFieldMetadata !== undefined) o.nestedFieldMetadataId = g.nestedFieldMetadata.id;
  for (const k of ['subFieldName', 'nestedSubFieldName', 'dateGranularity', 'weekStartDay', 'timeZone']) if (g[k] !== undefined) o[k] = g[k];
  if ('shouldUnnest' in g) o.shouldUnnest = g.shouldUnnest;
  return o;
};
const svc = new U.GroupByArgProcessorService();
const addGb = (fixture, object, groupBy) => rows.push(row({ fixture, object, groupBy }, () => {
  const m = M[fixture];
  return U.validateAndTransformGroupByFieldsOrThrow({ groupBy: D(groupBy), flatObjectMetadata: m.obj(object), flatObjectMetadataMaps: m.objects, flatFieldMetadataMaps: m.fields }).map(encField);
}, { function: 'validateAndTransformGroupByFieldsOrThrow', fixture }));

// ---- the spec's 18 cases, then hand-picked ---------------------------------------------------------------------
const UND = { $js: 'undefined' };
const S = (g) => addGb('spec', 'company-object-id', g);
for (const f of ['tags', 'aliases']) S([{ [f]: { unnest: true } }]);
for (const f of ['tags', 'aliases']) S([{ [f]: true }]);
S([{ tags: { unnest: true } }, { aliases: true }]);
S([{ contactName: { firstName: true } }, { startedAt: { granularity: 'MONTH', timeZone: 'UTC' } }]);
for (const d of [{ unnest: false }, { unnest: 'true' }, { unnest: null }, { unnest: UND }, { unnest: true, extra: true }]) S([{ tags: d }]);
for (const f of ['name', 'contactName', 'startedAt']) S([{ [f]: { unnest: true } }]);
S([{ startedAt: { unnest: true, granularity: 'MONTH' } }]);
S([{ tags: { unnest: true } }, { aliases: { unnest: true } }]); S([{ aliases: { unnest: true } }, { tags: { unnest: true } }]); S([{ tags: { unnest: true } }, { tags: { unnest: true } }]);

const GRAN = ['DAY', 'MONTH', 'QUARTER', 'YEAR', 'WEEK', 'DAY_OF_THE_WEEK', 'MONTH_OF_THE_YEAR', 'QUARTER_OF_THE_YEAR', 'NONE'];
const BADGRAN = ['day', 'HOUR', '', null, 5, true, 'MONTH '];
const COMPOSITE_SUB = {
  LINKS: ['primaryLinkLabel', 'primaryLinkUrl', 'secondaryLinks'], ADDRESS: ['addressStreet1', 'addressStreet2', 'addressCity', 'addressPostcode', 'addressState', 'addressCountry', 'addressLat', 'addressLng'], CURRENCY: ['amountMicros', 'currencyCode'], FULL_NAME: ['firstName', 'lastName'],
  ACTOR: ['source', 'workspaceMemberId', 'name', 'context'], EMAILS: ['primaryEmail', 'additionalEmails'], PHONES: ['primaryPhoneNumber', 'primaryPhoneCountryCode', 'primaryPhoneCallingCode', 'additionalPhones'], RICH_TEXT: ['blocknote', 'markdown', 'tiptap'],
};
const fieldsOfFx = (fx, obj) => FX[fx].flatFieldMetadatas.filter((f) => f.objectMetadataId === obj);
const HEAD = (f) => f.type === 'MORPH_RELATION' && f.morphId === f.universalIdentifier;
const defFor = (f, strict) => {
  const roll = rnd();
  if (!strict && roll < 0.08) return pick([false, null, 'x', 5, [], {}, UND, 'true', { unnest: true }, { granularity: 'DAY' }, { a: true }]);
  if (['DATE', 'DATE_TIME'].includes(f.type) && roll < 0.55) return { granularity: pick(strict ? GRAN : [...GRAN, ...BADGRAN]), ...(rnd() < 0.4 ? { weekStartDay: pick(['MONDAY', 'SUNDAY', 5, null, 'bogus']) } : {}), ...(rnd() < 0.4 ? { timeZone: pick(['UTC', 'Europe/Berlin', '', null, 5]) } : {}) };
  if (['MULTI_SELECT', 'ARRAY'].includes(f.type) && roll < 0.4) return { unnest: pick(strict ? [true] : [true, true, false, 'true', null]) };
  if (COMPOSITE_SUB[f.type] && roll < 0.8) { const o = {}; const n = !strict && rnd() < 0.1 ? pick([0, 2]) : 1; for (let i = 0; i < n; i++) o[pick(!strict && rnd() < 0.15 ? ['nope', 'tiptap', ''] : COMPOSITE_SUB[f.type])] = !strict && rnd() < 0.1 ? pick([false, 'true', null, 1]) : true; return o; }
  if (f.type === 'RELATION' || f.type === 'MORPH_RELATION') {
    if (roll < 0.15 && !strict) return true;
    const nested = pick(['id', 'name', 'age', 'createdAt', 'birthday', 'city', 'address', 'notes', 'tags', 'sysField', 'createdBy', 'creator', 'domain', 'body', 'place', 'company', 'friends', 'friend', 'employer', 'hq', 'nope', 'deletedAt', 'owner', 'parent', 'startedAt', 'contactName', 'stage', 'position']);
    const nd = rnd();
    const val = nd < 0.5 ? true : nd < 0.7 ? { granularity: pick(GRAN) } : nd < 0.85 ? { [pick(['firstName', 'lastName', 'addressCity', 'primaryLinkUrl', 'markdown', 'source', 'nope'])]: true } : pick([false, {}, 'x', null]);
    const o = { [nested]: val };
    if (!strict && rnd() < 0.08) o.extra = true;
    return o;
  }
  return strict ? true : pick([true, true, true, false, 'x']);
};
const genItem = (fx, obj, strict) => {
  const fields = fieldsOfFx(fx, obj).filter((f) => !HEAD(f) || !strict);
  const f = pick(fields);
  const key = !strict && rnd() < 0.05 ? pick(['nope', '', 'constructor', 'toString', '__typename']) : (f.settings?.relationType === 'MANY_TO_ONE' && rnd() < 0.25 ? f.name + 'Id' : f.name);
  const item = { [key]: key.endsWith('Id') && key !== f.name && rnd() < 0.7 ? true : defFor(f, strict) };
  if (!strict && rnd() < 0.06) { const g = pick(fields); item[g.name] = true; }
  return item;
};
const picks = [
  [], [{}], [{ name: true }], [{ name: true }, { name: true }], [{ name: true, id: true }], [{ id: true }], [{ deletedAt: true }], [{ createdAt: { granularity: 'DAY' } }], [{ createdAt: true }], [{ updatedAt: { granularity: 'MONTH', weekStartDay: 'MONDAY', timeZone: 'UTC' } }], [{ createdBy: { source: true } }], [{ createdBy: true }], [{ updatedBy: true }], [{ creator: { source: true } }], [{ creator: { context: true } }], [{ creator: { name: true } }],
  [{ sysText: true }], [{ searchVector: true }], [{ notes: true }], [{ files: true }], [{ position: true }], [{ stage: true }], [{ rating: true }], [{ isActive: true }], [{ amount: true }], [{ price: true }],
  [{ contactName: {} }], [{ contactName: { firstName: true, lastName: true } }], [{ contactName: { firstName: false } }], [{ contactName: { nope: true } }], [{ contactName: true }], [{ contactName: { unnest: true } }], [{ address: { addressLat: true } }], [{ domain: { secondaryLinks: true } }], [{ domain: { primaryLinkUrl: true } }], [{ body: { blocknote: true } }], [{ body: { markdown: true } }], [{ body: { tiptap: true } }], [{ annual: { amountMicros: true } }], [{ emails: { additionalEmails: true } }], [{ phones: { primaryPhoneCallingCode: true } }],
  [{ name: { firstName: true } }], [{ name: { unnest: true } }], [{ name: { granularity: 'DAY' } }], [{ startedAt: { granularity: 'bogus' } }], [{ startedAt: { granularity: 'DAY', unnest: true } }], [{ startedAt: { granularity: 'DAY', extra: 1 } }], [{ startedAt: { timeZone: 'UTC' } }], [{ startedAt: true }], [{ closeDate: { granularity: 'YEAR' } }], [{ startedAt: { granularity: 'NONE', weekStartDay: null, timeZone: null } }],
  [{ owner: { name: true } }], [{ owner: true }], [{ ownerId: true }], [{ ownerId: { id: true } }], [{ owner: { id: true } }], [{ owner: { id: false } }], [{ owner: {} }], [{ owner: { name: true, age: true } }], [{ owner: { name: { firstName: true } } }], [{ owner: { name: {} } }], [{ owner: { name: { firstName: true, lastName: true } } }], [{ owner: { name: { nope: true } } }], [{ owner: { name: true } }, { name: true }],
  [{ owner: { createdAt: { granularity: 'DAY' } } }], [{ owner: { birthday: { granularity: 'MONTH', weekStartDay: 'MONDAY', timeZone: 'UTC' } } }], [{ owner: { createdAt: true } }], [{ owner: { age: { granularity: 'DAY' } } }], [{ owner: { company: true } }], [{ owner: { friend: true } }], [{ owner: { employer: true } }], [{ owner: { employer: { id: true } } }], [{ owner: { friends: true } }], [{ owner: { hq: true } }], [{ owner: { sysField: true } }], [{ owner: { createdBy: { source: true } } }], [{ owner: { creator: { source: true } } }], [{ owner: { notes: true } }], [{ owner: { place: true } }], [{ owner: { tags: true } }], [{ owner: { tags: { unnest: true } } }], [{ owner: { nope: true } }], [{ owner: { deletedAt: true } }], [{ owner: { domain: { primaryLinkUrl: true } } }], [{ owner: { body: { markdown: true } } }], [{ owner: { address: { addressCity: true, addressLat: true } } }],
  [{ people: { name: true } }], [{ people: true }], [{ peopleId: true }], [{ target: { id: true } }], [{ targetId: true }], [{ targetHead: { id: true } }], [{ morphMany: { id: true } }], [{ broken: { id: true } }], [{ brokenId: true }], [{ ghost: { id: true } }], [{ ghostId: true }], [{ parent: { parent: true } }], [{ parent: { name: true } }], [{ sysRel: { name: true } }], [{ vanished: true }], [{ constructor: true }], [{ toString: true }],
  [{ tags: { unnest: true } }, { owner: { tags: { unnest: true } } }],
  null, 'x', 5, [null], ['x'], [5], [[]], [['a']], [true], [{ name: UND }], [{ name: null }], [{ name: 'true' }], [{ name: 1 }], [{ name: [] }], [{ name: [true] }],
];
for (const g of picks) addGb('main', 'company', g);
for (const g of [[{ company: { name: true } }], [{ company: { name: { firstName: true } } }], [{ employer: { id: true } }], [{ employer: { name: true } }], [{ friend: { friend: { id: true } } }], [{ friend: { company: true } }], [{ hq: { id: true } }], [{ hq: true }], [{ createdAt: { granularity: 'DAY' } }], [{ createdBy: { source: true } }]]) addGb('main', 'person', g);
for (const g of [[{ name: true }], [], [{ nullSettings: { id: true } }]]) addGb('nullSettings', 'company', g);
for (const g of [[{ owner: {} }], [{ owner: { undefined: true } }], [{ owner: { name: true } }]]) addGb('undefinedField', 'company', g);
// seeded
for (let i = 0; i < 2600; i++) {
  const strict = i % 3 !== 0; const obj = pick(['company', 'company', 'person']);
  const n = 1 + int(3);
  const g = Array.from({ length: n }, () => genItem('main', obj, strict));
  addGb('main', obj, !strict && rnd() < 0.05 ? g[0] : g);
}

// ---- the service's other methods -------------------------------------------------------------------------------
for (const g of [[{ a: true }], { a: true }, [], [[{ a: 1 }]], null, UND, 'x', 5, [null], { 0: 1 }, [{ a: UND }]]) rows.push(row({ groupBy: g }, () => svc.process({ groupBy: D(g) }), { function: 'process' }));
const aggEnc = (acc) => Object.entries(acc).map(([key, value]) => [key, { ...value, type: value.type.name }]);
const addAvail = (fixture, object, unreadable) => rows.push(row({ fixture, object, unreadable }, () => {
  const m = M[fixture];
  return aggEnc(svc.getAvailableAggregations({ flatObjectMetadata: m.obj(object), flatFieldMetadataMaps: m.fields, unreadableFieldMetadataIds: unreadable === undefined ? undefined : new Set(unreadable) }));
}, { function: 'getAvailableAggregations', fixture }));
for (const o of ['company', 'person']) { addAvail('main', o, undefined); addAvail('main', o, []); addAvail('main', o, ['company.name', 'company.owner', 'person.age', 'nope']); addAvail('main', o, FX.main.flatFieldMetadatas.filter((f) => f.objectMetadataId === o).map((f) => f.id)); }
addAvail('spec', 'company-object-id', undefined);
const availOf = (fixture, object) => { const m = M[fixture]; return svc.getAvailableAggregations({ flatObjectMetadata: m.obj(object), flatFieldMetadataMaps: m.fields }); };
const KEYS = ['totalCount', 'sumAmount', 'avgAmount', 'countEmptyName', 'countUniqueValuesName', 'minCreatedAt', 'nope', '', 'constructor', 'toString', 'hasOwnProperty', '__proto__', 'minAnnualAmountMicros', 'countNotEmptyOwner', 'percentageEmptyTags', 'countTrueIsActive', 'countFalseIsActive', 'maxPrice'];
for (let i = 0; i < 160; i++) { const keys = Array.from({ length: int(4) }, () => pick(KEYS)); rows.push(row({ fixture: 'main', object: 'company', keys }, () => svc.validateAggregateFieldKeysOrThrow({ aggregateFieldKeys: keys, availableAggregations: availOf('main', 'company') }), { function: 'validateAggregateFieldKeysOrThrow', fixture: 'main' })); }
const OPS = ['COUNT', 'SUM', 'AVG', 'MIN', 'MAX', 'COUNT_UNIQUE_VALUES', 'COUNT_EMPTY', 'COUNT_NOT_EMPTY', 'COUNT_TRUE', 'COUNT_FALSE', 'PERCENTAGE_EMPTY', 'PERCENTAGE_NOT_EMPTY', 'BOGUS', 'sum', 'constructor', 'toString', ''];
const NAMES = [UND, '', 'amount', 'price', 'annual', 'annual.amountMicros', 'annual.currencyCode', 'annual.nope', 'contactName.firstName', 'name', 'isActive', 'createdAt', 'a.b.c', '.', 'annual.', '.annual', 'owner', 'tags', 'address.addressLat', 'domain.primaryLinkUrl', 'body.markdown', 'id', 'constructor', 'stage', 'rating', 'position', 'startedAt', 'closeDate'];
for (const op of OPS) for (const nm of NAMES) rows.push(row({ fixture: 'main', object: 'company', operation: op, name: nm }, () => svc.resolveToolAggregateFieldKeyOrThrow({ aggregateOperation: op, aggregateFieldName: D(nm), availableAggregations: availOf('main', 'company') }), { function: 'resolveToolAggregateFieldKeyOrThrow', fixture: 'main' }));

// ---- the shared helpers --------------------------------------------------------------------------------------------
const TYPES = ['ACTOR', 'ADDRESS', 'ARRAY', 'BOOLEAN', 'CURRENCY', 'DATE', 'DATE_TIME', 'EMAILS', 'FILES', 'FULL_NAME', 'LINKS', 'MORPH_RELATION', 'MULTI_SELECT', 'NUMBER', 'NUMERIC', 'PHONES', 'POSITION', 'RATING', 'RAW_JSON', 'RELATION', 'RICH_TEXT', 'SELECT', 'TEXT', 'TS_VECTOR', 'UUID'];
const ODD = ['', 'NOPE', 'constructor', 'text', UND, null, 5];
const NAMES2 = ['createdAt', 'updatedAt', 'createdBy', 'updatedBy', 'id', 'deletedAt', 'searchVector', 'name', 'position', 'createdAtX', 'CreatedAt', ''];
for (const type of [...TYPES, ...ODD]) for (const name of NAMES2) for (const isSystem of [false, true]) for (const relationType of [UND, null, 'MANY_TO_ONE', 'ONE_TO_MANY', 'x']) {
  const input = { type, name, isSystem, relationType };
  rows.push(row(input, () => U.isFieldMetadataSupportedInGroupBy(D(input)), { function: 'isFieldMetadataSupportedInGroupBy' }));
}
for (const type of [...TYPES, ...ODD]) for (const hidden of [false, true, 'input', 'output', UND, null, 'true', 0]) { const input = { type, hidden }; rows.push(row(input, () => U.isCompositePropertySupportedInGroupBy({ name: 'subField', ...D(input), isRequired: false }), { function: 'isCompositePropertySupportedInGroupBy' })); }
for (const type of [...TYPES, ...ODD]) for (const options of [{}, { excludeDeprecated: true }, { excludeDeprecated: false }, UND]) { const input = { type, options }; rows.push(row(input, () => U.getGroupableSubFieldsForCompositeType(D(type), ...(options && options.$js === 'undefined' ? [] : [options])), { function: 'getGroupableSubFieldsForCompositeType' })); }
const DATEDEFS = [{ granularity: 'DAY' }, { granularity: 'NOPE' }, { granularity: UND }, { granularity: null }, { granularity: 5 }, {}, { unnest: true, granularity: 'MONTH' }, { Granularity: 'DAY' }, [], ['DAY'], 'DAY', null, UND, true, 5, { granularity: 'NONE', weekStartDay: 'MONDAY' }, ...GRAN.map((g) => ({ granularity: g })), { granularity: 'day' }, { granularity: ' DAY' }];
for (const v of DATEDEFS) rows.push(row({ value: v }, () => U.isGroupByDateFieldDefinition(D(v)), { function: 'isGroupByDateFieldDefinition' }));
for (const type of TYPES) for (const name of ['id', 'name', 'createdAt', 'createdBy', 'deletedAt']) for (const settings of [null, UND, { relationType: 'MANY_TO_ONE' }, { relationType: 'ONE_TO_MANY' }, {}]) for (const isSystem of [false, true]) for (const nestedFieldName of [name, 'id']) {
  const f = { id: 'f', name, type, isSystem, settings, universalIdentifier: 'f', morphId: null };
  const input = { nestedFieldName, field: f };
  rows.push(row(input, () => U.isRelationNestedFieldSupportedInGroupBy({ nestedFieldName, nestedFieldMetadata: D(f) }), { function: 'isRelationNestedFieldSupportedInGroupBy' }));
}
for (const type of [...TYPES, ...ODD]) rows.push(row({ type }, () => U.isFieldMetadataArrayKind(D(type)), { function: 'isFieldMetadataArrayKind' }));

writeGolden('group-by-args', {
  source: 'packages/twenty-server/src/engine/api/common/common-args-processors/group-by-arg-processor/**; packages/twenty-shared/src/utils/fieldMetadata/{isFieldMetadataSupportedInGroupBy,isCompositePropertySupportedInGroupBy,isFieldMetadataArrayKind}.ts; field-metadata/utils/get-groupable-sub-fields-for-composite-type.util.ts; core-modules/record-crud/utils/resolve-aggregate-field-key.util.ts',
  function: 'validateAndTransformGroupByFieldsOrThrow | process | getAvailableAggregations | validateAggregateFieldKeysOrThrow | resolveToolAggregateFieldKeyOrThrow | isFieldMetadataSupportedInGroupBy | isCompositePropertySupportedInGroupBy | getGroupableSubFieldsForCompositeType | isGroupByDateFieldDefinition | isRelationNestedFieldSupportedInGroupBy | isFieldMetadataArrayKind',
  extra: { notes: 'group file; `fixtures` hold upstream\'s flat metadata; rows name fixture/object; groupBy values may hold {"$js":"undefined"} members (key present, value undefined). GroupByField rows are encoded as {fieldMetadataId, nestedFieldMetadataId?, subFieldName?, nestedSubFieldName?, shouldUnnest?, dateGranularity?, weekStartDay?, timeZone?} with undefined members left out; aggregation maps as [key, {...}] pairs (type = scalar name). Real code, Node v24.13.0.', fixtures: FX },
}, rows);
