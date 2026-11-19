// Golden rows for Q-034 duplicate_detection: buildDuplicateConditions, formatData, getCompositeFieldMetadataMap,
// getFieldMetadataIdToColumnNamesMap, getAllSelectableColumnNames and buildDuplicateSourceColumnsToSelect from
// upstream's real code (bundle_part3.ts).
//   node gen_part3_duplicate_detection.js        (needs tools/upstream_part3.cjs: PIN_MODULES=... node build_part3.js)
// File written: ../duplicate-detection.json
// Rows use the {object, fields} spec of lib_part3.js `flatMapsOf` (object {fieldIds, duplicateCriteria?,
// nameSingular?}; fields [{id, name, type, universalIdentifier?, morphId?, settings?, notInMaps?}]); the generator
// builds upstream's FlatEntityMaps. Maps and collections are written as arrays of [key, value] pairs in insertion
// order; getCompositeFieldMetadataMap values are {parentField, name, type} (a subset
// of the property: the members the port reads; `isIncludedInUniqueConstraint` is `false` for some properties and
// absent for others upstream, a distinction the crate's CompositeProperty (Q-004) does not keep and no caller reads). A SyntaxError of JSON.parse is rethrown with the constant message
// `SyntaxError: JSON.parse` (V8's text is not reproduced; the class is what the row pins).
// `settings.minLengthOfStringForDuplicateCheck` is upstream's constant 3 (engine/constants/settings).
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const { rng, row, writeGolden } = require('./lib.js');
const { D, E, flatMapsOf } = require('./lib_part3.js');
const U = require('./upstream_part3.cjs');

const r = rng('part3-duplicate-detection');
const pick = r.pick;
const rows = [];
const UNDEF = { $js: 'undefined' };
const NAN = { $js: 'NaN' };
const NEG0 = { $js: '-0' };

const add = (fn, input, call) => rows.push(row(input, () => E(call(D(input))), { function: fn }));
const guarded = (fn) => { try { return fn(); } catch (e) { if (e instanceof SyntaxError) throw new Error('SyntaxError: JSON.parse'); throw e; } };

const F = (id, name, type, extra = {}) => ({ id, name, type, ...extra });
const M2O = { relationType: 'MANY_TO_ONE' };
const O2M = { relationType: 'ONE_TO_MANY' };
const spec = (fields, duplicateCriteria, fieldIds) => ({ object: { fieldIds: fieldIds ?? fields.map((f) => f.id), indexMetadataIds: [], duplicateCriteria, nameSingular: 'person' }, fields });
const maps = (s) => flatMapsOf(s);

const addConditions = (s, records, filteringByExistingRecordId) => add('buildDuplicateConditions', { ...s, records, filteringByExistingRecordId }, (i) => {
  const { flatObjectMetadata, flatFieldMetadataMaps } = maps(i);
  return guarded(() => U.buildDuplicateConditions(flatObjectMetadata, {}, flatFieldMetadataMaps, i.records, i.filteringByExistingRecordId));
});
const addFormat = (s, data) => add('formatData', { ...s, data }, (i) => {
  const { flatObjectMetadata, flatFieldMetadataMaps } = maps(i);
  return guarded(() => U.formatData(i.data, flatObjectMetadata, flatFieldMetadataMaps));
});
const addComposite = (s) => add('getCompositeFieldMetadataMap', s, (i) => {
  const { flatObjectMetadata, flatFieldMetadataMaps } = maps(i);
  return [...U.getCompositeFieldMetadataMap(flatObjectMetadata, flatFieldMetadataMaps).entries()].map(([column, p]) => [column, { parentField: p.parentField, name: p.name, type: p.type }]);
});
const addColumns = (s) => add('getFieldMetadataIdToColumnNamesMap', s, (i) => {
  const { flatObjectMetadata, flatFieldMetadataMaps } = maps(i);
  return [...U.getFieldMetadataIdToColumnNamesMap(flatObjectMetadata, flatFieldMetadataMaps).entries()];
});
const addSelectable = (s, unreadable) => add('getAllSelectableColumnNames', { ...s, unreadableFieldMetadataIds: unreadable }, (i) => {
  const { flatObjectMetadata, flatFieldMetadataMaps } = maps(i);
  return Object.entries(U.getAllSelectableColumnNames({ unreadableFieldMetadataIds: new Set(i.unreadableFieldMetadataIds), objectMetadata: { objectMetadataMapItem: flatObjectMetadata, flatFieldMetadataMaps } }));
});
const addSource = (s, unreadable) => add('buildDuplicateSourceColumnsToSelect', { ...s, unreadableFieldMetadataIds: unreadable }, (i) => {
  const { flatObjectMetadata, flatFieldMetadataMaps } = maps(i);
  return Object.entries(U.buildDuplicateSourceColumnsToSelect({ flatObjectMetadata, flatFieldMetadataMaps, unreadableFieldMetadataIds: new Set(i.unreadableFieldMetadataIds) }));
});

// ---- the person mock of upstream's __mocks__ and the spec cases ---------------------------------------------------
const person = [F('name-id', 'name', 'FULL_NAME'), F('emails-id', 'emails', 'EMAILS'), F('linkedinLink-id', 'linkedinLink', 'LINKS'), F('jobTitle-id', 'jobTitle', 'TEXT')];
const personRecords = [{ name: { firstName: 'Testfirst', lastName: 'Testlast' }, emails: { primaryEmail: 'test@test.fr', additionalEmails: [] }, linkedinLink: { primaryLinkLabel: '', primaryLinkUrl: '', secondaryLinks: [] }, jobTitle: 'Test job' }];
addConditions(spec(person, [['emailsPrimaryEmail']]), personRecords, 'recordId');
addConditions(spec(person, [['jobTitle']]), personRecords, 'recordId');
addConditions(spec(person, [['linkedinLinkPrimaryLinkUrl']]), personRecords, 'recordId');
addConditions(spec(person, [['jobTitle']]), personRecords, UNDEF);
// source columns: the spec's fields
const srcFields = [F('id-id', 'id', 'UUID'), F('name-id', 'name', 'FULL_NAME'), F('emails-id', 'emails', 'EMAILS'), F('jobTitle-id', 'jobTitle', 'TEXT')];
const srcCriteria = [['nameFirstName', 'nameLastName'], ['emailsPrimaryEmail']];
addSource(spec(srcFields, srcCriteria), []);
addSource(spec(srcFields, srcCriteria), ['name-id']);
addSource(spec(srcFields, null), []);
// column names map: the spec's cases
addColumns(spec([F('field-1', 'name', 'TEXT'), F('field-2', 'age', 'NUMBER')], null));
addColumns(spec([F('field-1', 'fullName', 'FULL_NAME')], null));
addColumns(spec([F('field-1', 'price', 'CURRENCY')], null));
addColumns(spec([F('field-1', 'fullName', 'FULL_NAME'), F('field-2', 'price', 'CURRENCY'), F('field-3', 'name', 'TEXT')], null));
addColumns(spec([F('field-1', 'name', 'TEXT'), F('field-2', 'fullName', 'FULL_NAME'), F('field-3', 'age', 'NUMBER'), F('field-4', 'price', 'CURRENCY')], null));

// ---- hand-picked edges -------------------------------------------------------------------------------------------
const ALL_TYPES = ['ACTOR', 'ADDRESS', 'ARRAY', 'BOOLEAN', 'CURRENCY', 'DATE', 'DATE_TIME', 'EMAILS', 'FILES', 'FULL_NAME', 'LINKS', 'MULTI_SELECT', 'NUMBER', 'NUMERIC', 'PHONES', 'POSITION', 'RATING', 'RAW_JSON', 'RICH_TEXT', 'SELECT', 'TEXT', 'TS_VECTOR', 'UUID', 'UNKNOWN_TYPE'];
const every = ALL_TYPES.map((t, k) => F('t' + k, t.toLowerCase() + 'Field', t));
const relationFields = [F('rm', 'company', 'RELATION', { settings: M2O }), F('ro', 'items', 'RELATION', { settings: O2M }), F('rn', 'noSettings', 'RELATION'), F('rz', 'nullSettings', 'RELATION', { settings: null }), F('mh', 'ownerHead', 'MORPH_RELATION', { morphId: 'mh', settings: M2O }), F('mm', 'ownerMorph', 'MORPH_RELATION', { morphId: 'other', settings: M2O }), F('mo', 'ownerMorphMany', 'MORPH_RELATION', { morphId: 'other', settings: O2M })];
const everything = [...every, ...relationFields];
addComposite(spec(everything, null)); addComposite(spec([], null)); addComposite(spec(person, null));
addColumns(spec(everything, null)); addColumns(spec([], null));
addColumns(spec(everything, null, [...everything.map((f) => f.id), 'ghost']));
addColumns(spec(everything, null, ['ghost', ...everything.map((f) => f.id)]));
addColumns(spec([F('a', 'a', 'TEXT'), F('b', 'b', 'FULL_NAME')], null, ['a', 'b', 'a', 'b']));
addColumns(spec([F('a', 'a', 'TEXT'), F('b', 'a', 'NUMBER')], null));
addColumns(spec([F('a', 'x', 'FULL_NAME'), F('b', 'xFirstName', 'TEXT')], null));
addColumns(spec([F('a', 'x', 'TEXT', { notInMaps: true })], null));
addColumns(spec([F('a', 'x', 'TEXT', { universalIdentifier: 'uni-a' })], null));
addComposite(spec([F('a', 'x', 'FULL_NAME'), F('b', 'xFirstName', 'TEXT'), F('c', 'x', 'FULL_NAME')], null));
addComposite(spec(everything, null, ['ghost', ...everything.map((f) => f.id)]));
addComposite(spec([F('mh', 'ownerHead', 'MORPH_RELATION', { morphId: 'mh' })], null));
for (const unreadable of [[], ['t0'], ['t0', 't9', 'ghost'], everything.map((f) => f.id), ['rm'], ['mh', 'mm']]) { addSelectable(spec(everything, null), unreadable); addSource(spec(everything, [['actorFieldSourceX'], ['actorFieldSource'], ['fullNameFieldFirstName', 'fullNameFieldLastName'], ['companyId'], ['ownerMorphId'], ['ownerHeadId'], ['textField'], ['id']]), unreadable); }
addSelectable(spec([], null), []);
addSelectable(spec([F('a', 'x', 'FULL_NAME'), F('b', 'xFirstName', 'TEXT')], null), ['a']);
addSelectable(spec([F('a', 'x', 'FULL_NAME'), F('b', 'xFirstName', 'TEXT')], null), ['b']);
addSelectable(spec([F('a', 'x', 'FULL_NAME'), F('b', 'xFirstName', 'TEXT')], null), ['a', 'b']);
addSource(spec([F('a', 'id', 'UUID'), F('b', 'x', 'FULL_NAME')], [['xFirstName'], ['xFirstName', 'id'], []]), []);
addSource(spec([F('a', 'id', 'UUID')], []), []);
addSource(spec([], [['id']]), []);
addSource(spec([F('a', 'name', 'TEXT')], UNDEF), []);
addSource(spec([F('a', 'name', 'TEXT')], [['name'], ['name']]), []);
addSource(spec([F('a', 'name', 'TEXT')], [['name', 'zzz']]), ['a']);

// formatData
const nameF = F('name-id', 'name', 'FULL_NAME');
const rawF = F('raw-id', 'meta', 'RAW_JSON');
const actorF = F('actor-id', 'createdBy', 'ACTOR');
const textF = F('text-id', 'title', 'TEXT');
const relF = F('rel-id', 'company', 'RELATION', { settings: M2O });
const base = [nameF, rawF, actorF, textF, relF, F('em', 'emails', 'EMAILS'), F('rt', 'body', 'RICH_TEXT'), F('mm', 'ownerMorph', 'MORPH_RELATION', { morphId: 'x', settings: M2O }), F('mh', 'ownerHead', 'MORPH_RELATION', { morphId: 'mh', settings: M2O }), F('o2', 'items', 'RELATION', { settings: O2M })];
const fmt = (data) => addFormat(spec(base, null), data);
for (const data of [null, UNDEF, 0, '', false, NAN, [], {}, [null, UNDEF, 0, ''], [[], [{}]], { title: 'x' }, { title: 'x', name: { firstName: 'a', lastName: 'b' } }, { name: { firstName: 'a' } }, { name: { firstName: UNDEF, lastName: null } }, { name: null }, { name: UNDEF }, { name: 'abc' }, { name: ['x'] }, { name: 5 }, { name: true }, { name: {} }, { name: { other: 'x' } }, { name: { lastName: 'z', firstName: 'a' } }]) fmt(data);
for (const data of [{ meta: '{"a":1}' }, { meta: '[1,2,{"b":null}]' }, { meta: '"s"' }, { meta: '1.5e2' }, { meta: 'null' }, { meta: 'true' }, { meta: '   {"a" : 1}  ' }, { meta: '' }, { meta: 'not json' }, { meta: '{"a":}' }, { meta: '{\'a\':1}' }, { meta: { a: 1 } }, { meta: [1] }, { meta: 5 }, { meta: null }, { meta: UNDEF }, { meta: '{"__proto__":{"x":1}}' }, { meta: '{"a":1,"a":2}' }, { meta: '[1,2' }, { meta: '12345678901234567890' }, { meta: '{"n":-0}' }, { meta: '"\\u00e9\\n"' }, { meta: '{"b":1,"a":2,"1":3}' }]) fmt(data);
for (const data of [{ createdBy: { source: 'API', workspaceMemberId: 'w', name: 'n', context: '{"k":1}' } }, { createdBy: { context: 'oops' } }, { createdBy: { context: { k: 1 } } }, { createdBy: { context: UNDEF, source: UNDEF } }, { createdBy: { context: null } }, { createdBy: { context: '' } }, { createdBy: 'text' }, { createdBy: [] }, { createdBy: { name: 'only' } }, { emails: { primaryEmail: 'a@b', additionalEmails: '[1]' } }, { emails: { additionalEmails: ['x'] } }, { body: { blocknote: '{"x":1}', markdown: 'm', tiptap: '{"t":1}' } }, { body: { markdown: null } }]) fmt(data);
for (const data of [{ company: 'id' }, { companyId: 'id' }, { companyId: null }, { ownerMorphId: 'x' }, { ownerMorph: 'x' }, { ownerHeadId: 'x' }, { ownerHead: 'x' }, { items: [1] }, { itemsId: 'x' }, { nope: 1 }, { title: 'a', nope: 1 }, { nope: 1, title: 'a' }, { constructor: 1 }, { toString: 1 }, { '': 1 }, { 1: 'x' }, { NameFirstName: 'x' }, { nameFirstName: 'x' }, { title: 1, 0: 'x' }]) fmt(data);
fmt([{ title: 'a' }, { name: { firstName: 'f' } }, null, [{ meta: '{"z":1}' }]]);
fmt([{ title: 'a' }, { nope: 1 }]);
fmt('abc');
fmt('');
fmt(5);
fmt(true);
fmt([5, 'x']);
addFormat(spec([], null), { a: 1 });
addFormat(spec([], null), [{}]);
addFormat(spec(base, null, ['ghost']), { title: 'x' });
addFormat(spec([F('a', 'title', 'TEXT', { notInMaps: true })], null), { title: 'x' });
addFormat(spec([F('a', 'dup', 'TEXT'), F('b', 'dup', 'RAW_JSON')], null), { dup: '{"a":1}' });
addFormat(spec([F('a', 'x', 'FULL_NAME'), F('b', 'xFirstName', 'RAW_JSON')], null), { x: { firstName: 'f' }, xFirstName: '{"j":1}' });

// buildDuplicateConditions
const crit = (c) => spec(person, c);
const rec = (o) => o;
for (const records of [UNDEF, null, [], [{}], personRecords, [{ jobTitle: 'ab' }], [{ jobTitle: 'abc' }], [{ jobTitle: ' abc' }], [{ jobTitle: '   ' }], [{ jobTitle: 'ééé' }], [{ jobTitle: '😀' }], [{ jobTitle: 'ab', emails: { primaryEmail: 'abc' } }], [{ jobTitle: 5 }], [{ jobTitle: ['abc'] }], [{ jobTitle: ['a', 'b', 'c'] }], [{ jobTitle: { length: 9 } }], [{ jobTitle: NAN }], [{ jobTitle: true }], [{ jobTitle: null }], [{ jobTitle: 'abc' }, { jobTitle: 'abc' }, { jobTitle: 'xyz' }], [{ jobTitle: 'abc' }, { nope: 1 }]]) {
  addConditions(crit([['jobTitle']]), records, 'rid');
  addConditions(crit([['jobTitle']]), records, UNDEF);
}
addConditions(crit([['jobTitle']]), [{ jobTitle: 'abc' }], '');
addConditions(crit([['jobTitle']]), [{ jobTitle: 'abc' }], 0);
addConditions(crit([['jobTitle']]), [{ jobTitle: 'abc' }], null);
addConditions(crit(null), [{ jobTitle: 'abc' }], 'rid');
addConditions(crit(UNDEF), [{ jobTitle: 'abc' }], 'rid');
addConditions(crit([]), [{ jobTitle: 'abc' }], 'rid');
addConditions(crit([[]]), [{ jobTitle: 'abc' }], 'rid');
addConditions(crit([[], ['jobTitle']]), [{ jobTitle: 'abc' }, { jobTitle: 'xyz' }], UNDEF);
addConditions(crit([['jobTitle'], ['emailsPrimaryEmail']]), [{ jobTitle: 'abc', emails: { primaryEmail: 'e@e.e' } }, { jobTitle: 'xyz' }], 'rid');
addConditions(crit([['nameFirstName', 'nameLastName']]), [{ name: { firstName: 'Ann', lastName: 'Lee' } }, { name: { firstName: 'Ann', lastName: 'Le' } }, { name: { firstName: 'Ann' } }], 'rid');
addConditions(crit([['nameFirstName', 'jobTitle']]), [{ name: { firstName: 'Ann' }, jobTitle: 'Dev' }], UNDEF);
addConditions(crit([['jobTitle', 'nameFirstName']]), [{ name: { firstName: 'Ann' }, jobTitle: 'Dev' }], UNDEF);
addConditions(crit([['nameFirstName'], ['nameFirstName']]), [{ name: { firstName: 'Ann' } }], UNDEF);
addConditions(crit([['jobTitle', 'jobTitle']]), [{ jobTitle: 'abc' }], UNDEF);
addConditions(crit([['unknownColumn']]), [{ jobTitle: 'abc' }], UNDEF);
addConditions(crit([['emailsPrimaryEmail']]), [{ emails: { primaryEmail: 'abc', additionalEmails: ['x'] } }], UNDEF);
addConditions(crit([['emailsAdditionalEmails']]), [{ emails: { primaryEmail: 'abc', additionalEmails: ['abc'] } }], UNDEF);
addConditions(crit([['emailsAdditionalEmails']]), [{ emails: { additionalEmails: '["abcd"]' } }], UNDEF);
addConditions(crit([['jobTitle']]), [{ unknownKey: 'abc' }], UNDEF);
addConditions(crit([['jobTitle']]), [{ jobTitle: 'abc', unknownKey: 'abc' }], UNDEF);
addConditions(spec([F('raw', 'jobTitle', 'RAW_JSON')], [['jobTitle']]), [{ jobTitle: '"abc"' }, { jobTitle: '{"a":1}' }, { jobTitle: '[1,2,3]' }, { jobTitle: 'bad' }], UNDEF);
addConditions(spec([F('raw', 'jobTitle', 'RAW_JSON')], [['jobTitle']]), [{ jobTitle: '"abc"' }, { jobTitle: '[1,2,3]' }, { jobTitle: '"ab"' }], UNDEF);
addConditions(spec([F('rt', 'body', 'RICH_TEXT')], [['bodyMarkdown']]), [{ body: { markdown: 'hello' } }, { body: { markdown: 'hi' } }], UNDEF);
addConditions(spec([F('a', 'actor', 'ACTOR')], [['actorContext']]), [{ actor: { context: '{"a":"bcd"}' } }], UNDEF);
for (let i = 0; i < 160; i++) {
  const fields = [pick([F('n', 'name', 'FULL_NAME'), F('n', 'title', 'TEXT')]), F('e', 'emails', 'EMAILS'), F('j', 'jobTitle', 'TEXT'), F('l', 'linkedinLink', 'LINKS')];
  const criteriaPool = [['jobTitle'], ['emailsPrimaryEmail'], ['nameFirstName', 'nameLastName'], ['linkedinLinkPrimaryLinkUrl'], ['jobTitle', 'emailsPrimaryEmail'], ['title'], ['nope'], []];
  const criteria = r.rnd() < 0.1 ? pick([null, UNDEF]) : Array.from({ length: r.int(4) }, () => pick(criteriaPool));
  const strs = ['', 'a', 'ab', 'abc', 'abcd', ' ab', 'é', 'ééé', 'Test job', 'x@y.z'];
  const records = r.rnd() < 0.08 ? pick([UNDEF, null, []]) : Array.from({ length: r.int(4) }, () => {
    const o = {};
    if (r.rnd() < 0.6) o.jobTitle = r.rnd() < 0.9 ? pick(strs) : pick([5, null, ['abc'], true]);
    if (r.rnd() < 0.5) o.emails = { ...(r.rnd() < 0.8 ? { primaryEmail: pick(strs) } : {}), ...(r.rnd() < 0.3 ? { additionalEmails: pick([[], ['abc']]) } : {}) };
    if (r.rnd() < 0.4) o.name = { ...(r.rnd() < 0.8 ? { firstName: pick(strs) } : {}), ...(r.rnd() < 0.8 ? { lastName: pick(strs) } : {}) };
    if (r.rnd() < 0.3) o.title = pick(strs);
    if (r.rnd() < 0.2) o.linkedinLink = { primaryLinkUrl: pick(strs) };
    return o;
  });
  addConditions(spec(fields, criteria), records, pick([UNDEF, 'rid', '']));
}

// JSON.parse keeps the sign of `-0`; the crate's JSON reader (rich_text_support::js_json_parse, a serde_json Value) does
// not: that one row is optional (declared difference, counted by the replay).
for (const rw of rows) if (rw.function === 'formatData' && JSON.stringify(rw.input.data).includes('-0}')) { rw.optional = true; rw.why = 'JSON.parse of -0 keeps the negative zero, serde_json::Value cannot hold it (declared in js.rs)'; }

writeGolden('duplicate-detection', {
  source: 'packages/twenty-server/src/engine/{api/utils/{build-duplicate-conditions,get-all-selectable-column-names}.util.ts,api/common/common-query-runners/utils/build-duplicate-source-columns-to-select.util.ts,twenty-orm/utils/{format-data,get-field-metadata-id-to-column-names-map,get-composite-field-metadata-collection,format-result}.util.ts,metadata-modules/flat-field-metadata/utils/process-field-metadata-for-column-name-mapping.util.ts}',
  function: 'buildDuplicateConditions | formatData | getCompositeFieldMetadataMap | getFieldMetadataIdToColumnNamesMap | getAllSelectableColumnNames | buildDuplicateSourceColumnsToSelect',
  extra: { notes: 'group file (row.function). Every row has {object: {fieldIds, duplicateCriteria?, nameSingular, indexMetadataIds}, fields: [{id, name, type, universalIdentifier?, morphId?, settings?, notInMaps?}]} (FlatEntityMaps are built by the generator) plus: buildDuplicateConditions {records, filteringByExistingRecordId} -> the filter; formatData {data} -> the data; getCompositeFieldMetadataMap -> [[column, {parentField, name, type}]]; getFieldMetadataIdToColumnNamesMap -> [[fieldId, [columns]]] (throws FlatEntityMapsException `Could not find flat entity in maps`, code ENTITY_NOT_FOUND for a field id the maps do not resolve); getAllSelectableColumnNames {unreadableFieldMetadataIds} -> [[column, canRead]]; buildDuplicateSourceColumnsToSelect {unreadableFieldMetadataIds} -> [[column, true]]. A JSON.parse SyntaxError is the constant message `SyntaxError: JSON.parse`. minLengthOfStringForDuplicateCheck is 3.' },
}, rows);
