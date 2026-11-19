// Golden rows for Q-043 data_arg_processor: the REAL DataArgProcessorService (upstream's real validators, transformers,
// RecordPositionService and field-option resolution run inside it), with two stand-ins only: the workspace cache
// (returns empty option maps, so each field's own `options` are the resolved options) and the ORM manager behind
// RecordPositionService (its repository returns the row's minimum / maximum position).
//   node gen_part4_data_arg.js        (needs tools/upstream_part4.cjs)
// File written: ../data-arg-processor.json
// Rows: {fixture, input: {object, workspace, records, backfill, min, max}, output | throws}; output = the processed
// records. `hooks.library` per row = the parsePhoneNumberWithError calls the row made (real libphonenumber-js 1.11.5); top-level
// `countries` = [[code, calling code]] (the Rust test answers its phone-number library trait from them). RICH_TEXT inputs avoid `markdown` text without a tiptap / blocknote document, because the
// Markdown lexer (marked) is not ported.
const fs = require('fs');
const path = require('path');
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || path.join(__dirname, '..');
const { rng, row, writeGolden, enc } = require('./lib.js');
const U = require('./upstream_part4.cjs');

const r = rng('part4-data-arg');
const { pick, int, rnd } = r;
const STD = '20202020-64aa-4b6f-b003-9c74b97cee20';
const UUID_OK = 'f47ac10b-58cc-4372-a567-0e02b2c3d479';

// ---- fixtures ---------------------------------------------------------------------------------------------------
const OPTIONS = [{ id: 'o1', value: 'NEW', label: 'New', color: 'red', position: 0 }, { id: 'o2', value: 'DONE', label: 'Done', color: 'green', position: 1 }];
const field = (obj, name, type, extra = {}) => ({ id: `${obj}.${name}`, universalIdentifier: `u-${obj}.${name}`, applicationId: 'app', objectMetadataId: obj, name, type, isNullable: true, defaultValue: null, settings: null, options: null, morphId: null, relationTargetObjectMetadataId: null, ...extra });
const rel = (obj, name, relationType, target, extra = {}) => field(obj, name, 'RELATION', { settings: { relationType }, relationTargetObjectMetadataId: target, ...extra });
const company = [
  field('company', 'id', 'UUID'), field('company', 'name', 'TEXT', { isNullable: false }), field('company', 'nick', 'TEXT', { isNullable: false, defaultValue: "''" }), field('company', 'age', 'NUMBER'), field('company', 'employees', 'NUMERIC'),
  field('company', 'createdAt', 'DATE_TIME'), field('company', 'closeDate', 'DATE'), field('company', 'isActive', 'BOOLEAN', { isNullable: false, defaultValue: false }),
  field('company', 'stage', 'SELECT', { options: OPTIONS }), field('company', 'rating', 'RATING', { options: [{ id: 'r1', value: 'RATING_1', label: '1', color: 'red', position: 0 }, { id: 'r2', value: 'RATING_2', label: '2', color: 'red', position: 1 }] }),
  field('company', 'tags', 'MULTI_SELECT', { options: OPTIONS }), field('company', 'noOptions', 'SELECT'), field('company', 'labels', 'ARRAY'), field('company', 'notes', 'RAW_JSON'), field('company', 'uuidField', 'UUID'),
  field('company', 'position', 'POSITION'), field('company', 'searchVector', 'TS_VECTOR'),
  field('company', 'domain', 'LINKS', { settings: { type: 'domain' } }), field('company', 'links', 'LINKS', { settings: null }), field('company', 'plainLinks', 'LINKS', { settings: {} }),
  field('company', 'emails', 'EMAILS'), field('company', 'phones', 'PHONES'), field('company', 'files', 'FILES', { settings: { maxNumberOfValues: 2 } }), field('company', 'filesNoSettings', 'FILES', { settings: null }),
  field('company', 'fullName', 'FULL_NAME'), field('company', 'address', 'ADDRESS'), field('company', 'annual', 'CURRENCY'), field('company', 'createdBy', 'ACTOR'), field('company', 'body', 'RICH_TEXT'),
  rel('company', 'owner', 'MANY_TO_ONE', 'person'), rel('company', 'people', 'ONE_TO_MANY', 'person'),
  field('company', 'target', 'MORPH_RELATION', { settings: { relationType: 'MANY_TO_ONE' }, relationTargetObjectMetadataId: 'person', morphId: 'm1' }),
  field('company', 'targetHead', 'MORPH_RELATION', { settings: { relationType: 'MANY_TO_ONE' }, relationTargetObjectMetadataId: 'person', morphId: 'u-company.targetHead' }),
  field('company', 'broken', 'RELATION', { settings: { relationType: 'MANY_TO_ONE' } }), field('company', 'ghost', 'RELATION', { settings: { relationType: 'MANY_TO_ONE' }, relationTargetObjectMetadataId: 'no-such' }),
  rel('company', 'self', 'MANY_TO_ONE', 'company'), field('company', 'unknownType', 'WHATEVER'),
];
const person = [
  field('person', 'id', 'UUID'), field('person', 'name', 'FULL_NAME'), field('person', 'email', 'EMAILS'), field('person', 'age', 'NUMBER'), field('person', 'stage', 'SELECT', { options: OPTIONS }), field('person', 'tags', 'MULTI_SELECT', { options: OPTIONS }),
  field('person', 'createdAt', 'DATE_TIME'), field('person', 'city', 'TEXT'), field('person', 'position', 'POSITION'), field('person', 'bio', 'RICH_TEXT'), field('person', 'phones', 'PHONES'), field('person', 'notes', 'RAW_JSON'),
  rel('person', 'company', 'MANY_TO_ONE', 'company'), rel('person', 'friend', 'MANY_TO_ONE', 'person'),
];
const customThing = [field('custom', 'id', 'UUID'), field('custom', 'label', 'TEXT'), field('custom', 'position', 'POSITION')];
const nullSettings = [field('nullsettings', 'name', 'TEXT'), field('nullsettings', 'rel', 'RELATION', { relationTargetObjectMetadataId: 'person' })];
const object = (id, fields, extra = {}) => ({ id, universalIdentifier: `u-${id}`, applicationId: 'app', applicationUniversalIdentifier: STD, nameSingular: id, namePlural: id + 's', fieldIds: fields.map((f) => f.id), ...extra });
const FX = {
  dp: {
    flatObjectMetadatas: [object('company', [...company, { id: 'company.vanished' }]), object('person', person), object('custom', customThing, { applicationUniversalIdentifier: 'custom-app' }), object('nullsettings', nullSettings)],
    flatFieldMetadatas: [...company, ...person, ...customThing, ...nullSettings],
  },
};
const mapsOf = (fx) => {
  const fields = { byUniversalIdentifier: {}, universalIdentifierById: {}, universalIdentifiersByApplicationId: {} };
  for (const f of fx.flatFieldMetadatas) { fields.universalIdentifierById[f.id] = f.universalIdentifier; fields.byUniversalIdentifier[f.universalIdentifier] = f; }
  const objects = { byUniversalIdentifier: {}, universalIdentifierById: {}, universalIdentifiersByApplicationId: {} };
  for (const o of fx.flatObjectMetadatas) { objects.universalIdentifierById[o.id] = o.universalIdentifier; objects.byUniversalIdentifier[o.universalIdentifier] = o; }
  return { fields, objects, obj: (id) => objects.byUniversalIdentifier[objects.universalIdentifierById[id]] };
};
const M = mapsOf(FX.dp);

// ---- phones: the library calls of each row are recorded (tools/stub_part4_libphonenumber.js) ------------------------------
const registerPhones = () => {};

// ---- value generators ---------------------------------------------------------------------------------------------
const BLOCKS = JSON.stringify([{ type: 'paragraph', content: [{ type: 'text', text: 'hi' }] }]);
const BLOCKS2 = JSON.stringify([{ type: 'heading', props: { level: 2 }, content: [{ type: 'text', text: 'T', styles: { bold: true } }] }, { type: 'bulletListItem', content: [{ type: 'text', text: 'x' }] }]);
const TIPTAP = JSON.stringify({ type: 'doc', content: [{ type: 'paragraph', content: [{ type: 'text', text: 'hello' }] }] });
const PHONE_POOL = [
  { primaryPhoneNumber: '030123456', primaryPhoneCountryCode: 'DE', primaryPhoneCallingCode: '+49' }, { primaryPhoneNumber: '+4930123456' }, { primaryPhoneNumber: '2025550143', primaryPhoneCountryCode: 'US', primaryPhoneCallingCode: '+1' },
  { primaryPhoneNumber: '', primaryPhoneCountryCode: '', primaryPhoneCallingCode: '' }, { primaryPhoneNumber: null }, { primaryPhoneNumber: 'abc' }, { primaryPhoneNumber: '123', primaryPhoneCountryCode: 'XX' }, {},
  { primaryPhoneNumber: '030123456', primaryPhoneCountryCode: 'DE', primaryPhoneCallingCode: '+49', additionalPhones: [{ number: '020712345', countryCode: 'GB', callingCode: '+44' }] },
  { primaryPhoneNumber: '030123456', primaryPhoneCountryCode: 'FR', primaryPhoneCallingCode: '+49' }, { primaryPhoneNumber: '030123456', additionalPhones: '[]' }, { primaryPhoneNumber: '030123456', additionalPhones: 5 },
];
const SCALARS = {
  TEXT: ['hello', '', 'a'.repeat(5), 5, true, [], {}], NUMBER: [1, 2.5, 0, -3, 'x', '5', true, 1e21, null], NUMERIC: [1, '12.5', '', 'x', null, true, {}, '1e3'],
  DATE_TIME: ['2024-01-15T10:00:00Z', '2024-01-15T10:00:00.123+02:00', '2024-01-15', 'x', 5, null, ''], DATE: ['2024-01-15', '2024-1-5', 'x', 5, null, '2024-02-30', '15.01.2024'],
  BOOLEAN: [true, false, 'true', 1, null], SELECT: ['NEW', 'DONE', 'OTHER', '', 5, null, ['NEW']], RATING: ['RATING_1', 'RATING_2', 'RATING_9', 3, null], MULTI_SELECT: [['NEW'], ['NEW', 'DONE'], ['OTHER'], [], 'NEW', null, '["NEW"]', [1]],
  ARRAY: [['a', 'b'], [], 'x', '["a"]', null, [1, 2], [null], {}], RAW_JSON: [{ a: 1 }, [1, 2], '{"a":1}', 'x', 5, null, true, {}], UUID: [UUID_OK, 'bad', '', null, 5, UUID_OK.toUpperCase()],
  POSITION: [1, 2.5, 'first', 'last', 'x', null, -3, 0, true, [] ], TS_VECTOR: ['x', null],
  EMAILS: [{ primaryEmail: 'A@B.COM', additionalEmails: ['x@y.z'] }, { primaryEmail: '', additionalEmails: null }, { primaryEmail: 'bad' }, { primaryEmail: 'a@b.c', additionalEmails: '["q@r.s"]' }, {}, null, 'x', { primaryEmail: 5 }, { additionalEmails: ['bad'] }, { primaryEmail: ' a@b.com ', additionalEmails: ['A@B.COM', 'a@b.com'] }],
  FULL_NAME: [{ firstName: 'Ann', lastName: 'Lee' }, { firstName: '' }, {}, null, 'x', { firstName: 5 }, { nope: 1 }, { firstName: null, lastName: null }],
  ADDRESS: [{ addressStreet1: 's', addressCity: 'c', addressLat: 1.5, addressLng: 2 }, {}, null, { addressLat: 'x' }, { addressCountry: 5 }, { addressStreet1: '' }, 'x', { nope: 1 }],
  CURRENCY: [{ amountMicros: 1500000, currencyCode: 'EUR' }, { amountMicros: '5', currencyCode: 'usd' }, { amountMicros: null, currencyCode: null }, {}, null, { currencyCode: 'XXX' }, { amountMicros: 'x' }, 'x'],
  ACTOR: [{ source: 'API', name: 'n', workspaceMemberId: UUID_OK, context: {} }, { source: 'BAD' }, {}, null, { workspaceMemberId: 'bad' }, { name: 5 }, 'x', { source: 'MANUAL', name: '' }],
  LINKS: [{ primaryLinkUrl: 'https://a.com', primaryLinkLabel: 'A', secondaryLinks: [{ url: 'http://b.com', label: 'B' }] }, { primaryLinkUrl: 'a.com' }, { primaryLinkUrl: '' , secondaryLinks: '[]' }, {}, null, { primaryLinkUrl: 'not a url' }, { primaryLinkUrl: 5 }, { secondaryLinks: [null] }, { secondaryLinks: [{ url: '', label: 'x' }, { url: 'c.com' }] }, 'x', { primaryLinkUrl: 'twenty.com', secondaryLinks: [{ url: 'sub.twenty.com' }] }],
  FILES: [[{ fileId: UUID_OK, label: 'a.png' }], [], null, 'x', '[{"fileId":"' + UUID_OK + '","label":"x"}]', [{ fileId: UUID_OK, label: 'a' }, { fileId: UUID_OK, label: 'b' }, { fileId: UUID_OK, label: 'c' }], [{ fileId: 'bad', label: 'a' }], [{ fileId: UUID_OK }], [{ fileId: UUID_OK, label: 'a', extra: 1 }], 5],
  RICH_TEXT: [null, {}, { markdown: '' }, { blocknote: BLOCKS }, { blocknote: BLOCKS2 }, { tiptap: TIPTAP }, { tiptap: TIPTAP, blocknote: BLOCKS }, { blocknote: 'not json' }, { blocknote: '[]' }, 'x', 5, { blocknote: BLOCKS, markdown: '' }, [], { tiptap: '' }],
};
const STRICT_K = { TEXT: 2, NUMBER: 3, NUMERIC: 2, DATE_TIME: 3, DATE: 1, BOOLEAN: 2, SELECT: 2, RATING: 2, MULTI_SELECT: 2, ARRAY: 2, RAW_JSON: 2, UUID: 1, POSITION: 2, EMAILS: 1, FULL_NAME: 1, ADDRESS: 1, CURRENCY: 1, ACTOR: 1, LINKS: 1, FILES: 1 };
const RICH_TEXT_OK = (v) => !(v && typeof v === 'object' && typeof v.markdown === 'string' && v.markdown !== '');
const valueOf = (f, strict) => {
  if (f.type === 'PHONES') { const v = pick(strict ? PHONE_POOL.slice(0, 9) : [...PHONE_POOL, null, 'x', 5]); registerPhones(v); return v; }
  if (f.type === 'RELATION' || f.type === 'MORPH_RELATION') return relValue(f, strict);
  const pool = SCALARS[f.type] || ['x', null];
  if (f.type === 'RICH_TEXT') return pick(pool.filter(RICH_TEXT_OK));
  if (strict) return pick(pool.slice(0, STRICT_K[f.type] || 1));
  return pick(pool);
};
const WHEREFIELDS = [['id', UUID_OK], ['id', 'bad'], ['name', { firstName: 'a' }], ['name', { firstName: 'a', lastName: 'b' }], ['name', { nope: 1 }], ['email', { primaryEmail: 'X@Y.Z' }], ['age', 5], ['age', 'x'], ['stage', 'NEW'], ['stage', 'BAD'], ['tags', ['NEW']], ['createdAt', '2024-01-15T10:00:00Z'], ['city', ''], ['city', 'Paris'], ['unknownField', 1], ['company', { connect: { where: { id: UUID_OK } } }], ['friend', { connect: { where: { id: UUID_OK } } }], ['friend', 'plain'], ['position', 'first'], ['notes', 'x']];
const relValue = (f, strict) => {
  const m2o = f.settings && f.settings.relationType === 'MANY_TO_ONE';
  const roll = rnd();
  if (roll < 0.35 || !m2o) {
    const where = {}; for (let i = 0; i < 1 + int(2); i++) { const [k, v] = pick(WHEREFIELDS); where[k] = v; }
    return pick([{ connect: { where } }, { connect: { where }, create: { a: 1 } }, { create: { x: 1 } }, { disconnect: { id: UUID_OK } }, { connect: null }, { connect: 'x' }, { connect: { where: 'x' } }, { connect: { where: null } }, { connect: { where: [] } }, { connect: { where: [1] } }, { connect: {} }, { create: null }, { other: 1 }, {}, { connect: { where }, extra: 1 }, { extra: 1, connect: { first: 1, where, last: 2 } }]);
  }
  return strict ? { connect: { where: { id: UUID_OK } } } : pick(['plain', 5, null, [], UUID_OK, true]);
};
const genRecord = (objId, strict) => {
  const rec = {};
  const fields = FX.dp.flatFieldMetadatas.filter((f) => f.objectMetadataId === objId && f.type !== 'TS_VECTOR' && f.type !== 'WHATEVER' && !(f.type === 'MORPH_RELATION' && f.morphId === f.universalIdentifier) && f.id !== 'company.broken' && f.id !== 'company.ghost' && f.id !== 'nullsettings.rel' && f.id !== 'company.filesNoSettings' && f.id !== 'company.people');
  const n = 1 + int(5);
  for (let i = 0; i < n; i++) {
    const f = pick(fields);
    let key = f.name;
    if (f.settings && f.settings.relationType === 'MANY_TO_ONE' && rnd() < 0.3) { rec[key + 'Id'] = pick([UUID_OK, UUID_OK, 'bad', null, 5]); continue; }
    if (!strict && rnd() < 0.04) key = pick(['nope', 'Name', 'constructor', 'toString', '']);
    rec[key] = valueOf(f, strict);
  }
  if (!strict && rnd() < 0.08) rec[pick(['name', 'nick', 'age'])] = null;
  if (rnd() < 0.15) rec.position = pick(['first', 'last', 3, undefined]);
  return rec;
};

const rows = [];
const queue = [];
const later = (input, thunk, extra) => queue.push({ input, thunk, extra });
const service = (min, max, withCache = true) => new U.DataArgProcessorService(
  new U.RecordPositionService({ executeInWorkspaceContext: async (fn) => fn(), getRepositoryWithoutPermissionChecks: () => ({ minimum: async () => min, maximum: async () => max }) }),
  { getOrRecompute: async () => ({ flatFieldMetadataOptionMaps: { byUniversalIdentifier: {}, universalIdentifierById: {}, universalIdentifiersByApplicationId: {} } }) },
);
const addCase = (objectId, records, { workspace = true, backfill, min = null, max = null } = {}) => {
  const input = { object: objectId, workspace, records, backfill, min, max };
  const copy = JSON.parse(JSON.stringify(records === undefined ? null : records, (k, v) => (v === undefined ? '__undef__' : v)), (k, v) => (v === '__undef__' ? undefined : v));
  later(input, () => service(min, max).process({
    partialRecordInputs: records === undefined ? undefined : copy, authContext: { workspace: workspace ? { id: 'w' } : undefined },
    flatObjectMetadata: M.obj(objectId), flatFieldMetadataMaps: M.fields, flatObjectMetadataMaps: M.objects, shouldBackfillPositionIfUndefined: backfill,
  }), { fixture: 'dp' });
};

// ---- hand-picked ----------------------------------------------------------------------------------------------------
addCase('company', undefined); addCase('company', null); addCase('company', []); addCase('company', [{}]); addCase('company', [{ name: 'a' }], { workspace: false });
addCase('company', [{ name: 'Acme' }, { name: 'Beta' }]);
addCase('company', [{ name: null }]); addCase('company', [{ nick: null }]); addCase('company', [{ isActive: null }]); addCase('company', [{ age: null }]); addCase('company', [{ ownerId: null }]);
addCase('company', [{ nope: 1 }]); addCase('company', [{ constructor: 1 }]); addCase('company', [{ toString: 'x' }]); addCase('company', [{ name: 'a', nope: undefined }]);
addCase('company', [{ vanished: 1 }]); addCase('company', [{ searchVector: 'x' }]); addCase('company', [{ unknownType: 'x' }]); addCase('company', [{ people: [] }]); addCase('company', [{ peopleId: UUID_OK }]);
addCase('company', [{ owner: 'x' }]); addCase('company', [{ owner: { connect: { where: { id: UUID_OK } } } }]); addCase('company', [{ ownerId: UUID_OK }]); addCase('company', [{ ownerId: 'bad' }]); addCase('company', [{ ownerId: '' }]);
addCase('company', [{ broken: { connect: { where: { id: UUID_OK } } } }]); addCase('company', [{ ghost: { connect: { where: { id: UUID_OK } } } }]); addCase('company', [{ brokenId: UUID_OK }]);
addCase('company', [{ target: { connect: { where: { id: UUID_OK } } } }]); addCase('company', [{ targetId: UUID_OK }]); addCase('company', [{ targetHead: { connect: { where: { id: UUID_OK } } } }]);
addCase('company', [{ self: { connect: { where: { name: 'x', id: UUID_OK } } } }]);
addCase('company', [{ owner: { connect: { where: { name: { firstName: 'a' }, age: '5', stage: 'BAD', email: { primaryEmail: 'A@B.C' }, unknown: 1, company: { connect: { where: { name: 'q' } } } } } } }]);
addCase('company', [{ owner: { connect: { where: { id: 'bad' } } } }]); addCase('company', [{ owner: { connect: { where: { phones: { primaryPhoneNumber: '030123456' } } } } }]);
addCase('company', [{ owner: { connect: { where: [] } } }]); addCase('company', [{ owner: { connect: { where: [{ id: 1 }] } } }]); addCase('company', [{ owner: { connect: { where: { tags: ['NEW'], bio: { markdown: '' } } } } }]);
addCase('nullsettings', [{ name: 'x' }]); addCase('nullsettings', []); addCase('nullsettings', [{ rel: { connect: { where: {} } } }]);
addCase('custom', [{ label: 'x', position: 'first' }, { label: 'y', position: 'last' }, { label: 'z' }], { min: 5, max: 9 });
addCase('company', [{ position: 'first', name: 'a' }, { position: 'last', name: 'b' }, { position: 5, name: 'c' }, { name: 'd' }], { min: 3, max: 7 });
addCase('company', [{ position: 'first' }, { name: 'a' }], { backfill: false, min: 1, max: 2 }); addCase('company', [{ position: 'last' }], { backfill: true, min: null, max: null });
for (const f of FX.dp.flatFieldMetadatas.filter((x) => x.objectMetadataId === 'company')) for (const v of (SCALARS[f.type] || [])) { if (f.type === 'RICH_TEXT' && !RICH_TEXT_OK(v)) continue; if (f.type === 'PHONES') continue; addCase('company', [{ [f.name]: v }]); }
for (const v of PHONE_POOL) { addCase('company', [{ phones: v }]); addCase('person', [{ phones: v }]); }
addCase('company', [{ phones: null }]); addCase('company', [{ phones: 'x' }]); addCase('company', [{ phones: 5 }]);
for (let i = 0; i < 1700; i++) {
  const strict = i % 3 !== 0;
  const objId = pick(['company', 'company', 'person', 'custom']);
  const n = int(4);
  addCase(objId, Array.from({ length: n }, () => genRecord(objId, strict)), { backfill: pick([undefined, true, false]), min: pick([null, 5, -3, undefined]), max: pick([null, 9, 100, undefined]) });
}

(async () => {
  for (const { input, thunk, extra } of queue) {
    globalThis.__phoneLog = [];
    const res = await thunk().then((v) => ({ v }), (e) => ({ e }));
    const made = row(input, () => { if (res.e) throw res.e; return res.v; }, extra);
    made.hooks = { library: globalThis.__phoneLog.map((entry) => ({ ...entry })) };
    rows.push(made);
  }
  writeGolden('data-arg-processor', {
    source: 'packages/twenty-server/src/engine/api/common/common-args-processors/data-arg-processor/** (service, validator-utils, transformer-utils, utils/is-relation-nested-operation.util.ts) with record-position.service.ts, record-transformer utils, flat-field-metadata-option utils',
    function: 'DataArgProcessorService.process',
    extra: { notes: 'rows: input {object, workspace (false = authContext.workspace undefined), records (undefined / null possible), backfill (shouldBackfillPositionIfUndefined, undefined = default true), min, max (the stub repository answers of RecordPositionService)}; output = the processed records. fixtures.dp = upstream flat metadata (objects carry applicationUniversalIdentifier; fields carry defaultValue, isNullable, settings, options = the resolved options because the workspace-cache stub returns empty option maps). `hooks.library` = every parsePhoneNumberWithError call the row made (recorded from the real libphonenumber-js 1.11.5), and top-level `countries` = [[code, calling code]] in getCountries() order: the Rust test answers the phone-number library trait from them. RICH_TEXT inputs avoid markdown-only content (the lexer is not ported). Real code, Node v24.13.0.', fixtures: FX, countries: U.getCountries().map((c) => [c, U.getCountryCallingCode(c)]) },
  }, rows);
})();
