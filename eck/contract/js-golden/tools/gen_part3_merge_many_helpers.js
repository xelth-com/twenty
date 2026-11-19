// Golden rows for Q-033 merge_many_helpers: computeDuplicateKeys, computeDuplicateKeyColumnGroupsForJoinColumn,
// splitRelatedRecordIdsToMigrateAndSoftDelete and findRecordKeysChangedByMerge from upstream's real code
// (bundle_part3.ts).
//   node gen_part3_merge_many_helpers.js        (needs tools/upstream_part3.cjs: PIN_MODULES=... node build_part3.js)
// File written: ../merge-many-helpers.json
// Values in the tagged form of ../README.md with lib_part3.js's markers (undefined / NaN / -0 / Infinity tags,
// {"$js":"function"}, a Date, an invalid Date). computeDuplicateKeyColumnGroupsForJoinColumn rows use the
// {object, fields, indexes} spec of gen_part3_upsert_matching.js (see lib_part3.js `flatMapsOf`).
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const { rng, row, writeGolden } = require('./lib.js');
const { D, E, flatMapsOf } = require('./lib_part3.js');
const U = require('./upstream_part3.cjs');

const r = rng('part3-merge-many-helpers');
const pick = r.pick;
const rows = [];
const UNDEF = { $js: 'undefined' };
const NAN = { $js: 'NaN' };
const NEG0 = { $js: '-0' };
const INF = { $js: 'Infinity' };
const FN = { $js: 'function' };
const date = (iso) => ({ $js: 'Date', iso });
const BAD = { $js: 'Date', iso: null };

const add = (fn, input, call) => rows.push(row(input, () => E(call(D(input))), { function: fn }));

// ---- computeDuplicateKeys ----------------------------------------------------------------------------------------
const addKeys = (record, groups) => add('computeDuplicateKeys', { record, duplicateKeyColumnGroups: groups }, (i) => U.computeDuplicateKeys({ record: i.record, duplicateKeyColumnGroups: i.duplicateKeyColumnGroups }));
const specRecord = { id: 'recordId', messageThreadId: 'thread-1', role: 'FROM', externalId: null };
addKeys(specRecord, []);
addKeys(specRecord, [['messageThreadId'], ['role']]);
addKeys(specRecord, [['messageThreadId', 'role']]);
addKeys({ id: 'otherRecordId', messageThreadId: 'thread-1', role: 'FROM' }, [['messageThreadId', 'role']]);
addKeys({ id: 'recordId', firstColumn: 'value', secondColumn: 'value' }, [['firstColumn'], ['secondColumn']]);
addKeys(specRecord, [['messageThreadId'], ['externalId']]);
addKeys(specRecord, [['messageThreadId']]);
addKeys(specRecord, [[]]);
addKeys({ id: 'otherRecordId' }, [[]]);
// every value kind in a one-column group, and in the second place of a two-column group
const VALUES = ['s', '', ' ', 'q"\\', 'a\nb', String.fromCharCode(0x2028), String.fromCharCode(7), 'é', '😀', 0, NEG0, 1, 1.0, 1.5, -2, 1e21, 1e-7, 123456789012345680000, NAN, INF, { $js: '-Infinity' }, true, false, null, UNDEF, [], [1, [2, null], 'q'], [UNDEF], [FN], {}, { a: 1, b: { c: [1] } }, { a: UNDEF, b: FN, c: NAN }, FN, date('2026-01-15T10:00:00.000Z'), BAD, { 2: 'x', 1: 'y', b: 'z' }];
for (const v of VALUES) {
  addKeys({ a: v, b: 'p' }, [['a']]);
  addKeys({ a: v, b: 'p' }, [['b', 'a'], ['a', 'b']]);
  addKeys({ a: v }, [['a'], ['a'], ['b']]);
}
addKeys({ a: 1 }, [['a', 'a']]);
addKeys({ a: 1, b: 2 }, [['b', 'a'], ['a', 'b'], ['a'], ['b']]);
addKeys({ 'a"b': 1, 'c\\d': 2 }, [['a"b', 'c\\d']]);
addKeys({ '': 1, 0: 2 }, [[''], ['0'], ['', '0']]);
addKeys({}, []);
addKeys({}, [['a']]);
for (let i = 0; i < 120; i++) {
  const cols = ['a', 'b', 'c', 'x y', 'é', ''];
  const record = {}; for (const c of cols) if (r.rnd() < 0.7) record[c] = pick(VALUES);
  addKeys(record, Array.from({ length: r.int(4) }, () => Array.from({ length: r.int(4) }, () => pick(cols))));
}

// ---- computeDuplicateKeyColumnGroupsForJoinColumn ---------------------------------------------------------------
const addGroups = (spec, joinColumnName) => add('computeDuplicateKeyColumnGroupsForJoinColumn', { ...spec, joinColumnName }, (i) => {
  const { flatObjectMetadata, flatFieldMetadataMaps, flatIndexMaps } = flatMapsOf(i);
  return U.computeDuplicateKeyColumnGroupsForJoinColumn({ flatObjectMetadata, flatFieldMetadataMaps, flatIndexMaps, joinColumnName: i.joinColumnName });
});
const F = (id, name, type, extra = {}) => ({ id, name, type, ...extra });
const M2O = { relationType: 'MANY_TO_ONE' };
const IX = (id, isUnique, fields, indexWhereClause = null) => ({ id, isUnique, indexWhereClause, fields });
const IF = (fieldMetadataId, order, subFieldName = null) => ({ fieldMetadataId, order, subFieldName });
const spec = (fields, indexes, fieldIds, indexMetadataIds) => ({ object: { fieldIds: fieldIds ?? fields.map((f) => f.id), indexMetadataIds: indexMetadataIds ?? indexes.map((ix) => ix.id) }, fields, indexes });
const idField = F('idFieldId', 'id', 'UUID');
const threadField = F('messageThreadFieldId', 'messageThread', 'RELATION', { settings: M2O });
const personField = F('targetPersonFieldId', 'targetPerson', 'RELATION', { settings: M2O });
const fields = [idField, threadField, personField];
const composite = IX('messageThreadTargetPersonUniqueIndex', true, [IF(threadField.id, 0), IF(personField.id, 1)]);
addGroups(spec(fields, [composite]), 'targetPersonId');
addGroups(spec(fields, [composite]), 'targetCompanyId');
addGroups(spec(fields, [IX('messageThreadIdIndex', false, [IF(threadField.id, 0), IF(personField.id, 1)])]), 'targetPersonId');
addGroups(spec(fields, [IX('targetPersonUniqueIndex', true, [IF(personField.id, 0)])]), 'targetPersonId');
// edges
addGroups(spec(fields, []), 'id');
addGroups(spec(fields, []), 'targetPersonId');
addGroups(spec(fields, [composite]), 'id');
addGroups(spec(fields, [composite]), 'messageThreadId');
addGroups(spec(fields, [composite]), '');
addGroups(spec(fields, [composite, composite]), 'messageThreadId');
addGroups(spec(fields, [composite, IX('other', true, [IF(personField.id, 0)])]), 'targetPersonId');
addGroups(spec([idField, F('p', 'phonesField', 'PHONES')], [IX('i', true, [IF('p', 0)])]), 'phonesFieldPrimaryPhoneNumber');
addGroups(spec([idField, F('p', 'phonesField', 'PHONES'), threadField], [IX('i', true, [IF('p', 0), IF(threadField.id, 1)])]), 'messageThreadId');
addGroups(spec([idField, F('p', 'phonesField', 'PHONES'), threadField], [IX('i', true, [IF('p', 0), IF(threadField.id, 1)])]), 'phonesFieldPrimaryPhoneCallingCode');
addGroups(spec([idField, threadField, personField, F('t', 'text', 'TEXT')], [IX('i', true, [IF(threadField.id, 0), IF('t', 1), IF(personField.id, 2)]), IX('j', true, [IF(personField.id, 0)])]), 'targetPersonId');
addGroups(spec([idField, threadField, personField], [IX('i', true, [IF(threadField.id, 0), IF(threadField.id, 1)])]), 'messageThreadId');
addGroups(spec([idField, threadField], [IX('i', true, [IF(threadField.id, 0)], '"deletedAt" IS NULL')]), 'messageThreadId');
addGroups(spec([idField, threadField, personField], [IX('i', true, [IF(personField.id, 5), IF(threadField.id, -1)])]), 'targetPersonId');
addGroups(spec([idField, threadField], [IX('i', true, [IF(threadField.id, 0), IF('missing', 1)])]), 'messageThreadId');
for (let i = 0; i < 100; i++) {
  const n = 1 + r.int(5);
  const fs = [r.rnd() < 0.9 ? idField : F('idx', 'idx', 'UUID')];
  const names = ['company', 'person', 'messageThread', 'owner', 'text', 'name', 'emailsField', 'phonesField'];
  for (let k = 0; k < n; k++) {
    const type = pick(['RELATION', 'RELATION', 'TEXT', 'EMAILS', 'PHONES', 'ADDRESS', 'MORPH_RELATION', 'NUMBER']);
    const extra = {};
    if (type === 'RELATION' || type === 'MORPH_RELATION') extra.settings = pick([M2O, M2O, { relationType: 'ONE_TO_MANY' }, null]);
    if (type === 'MORPH_RELATION') extra.morphId = pick(['f' + k, 'other']);
    fs.push(F('f' + k, pick(names) + (r.rnd() < 0.5 ? k : ''), type, extra));
  }
  const ids = fs.map((f) => f.id);
  const indexes = Array.from({ length: r.int(4) }, (_, m) => IX('ix' + m, r.rnd() < 0.85, Array.from({ length: 1 + r.int(3) }, () => IF(r.rnd() < 0.05 ? 'missing' : pick(ids), r.int(3), pick([null, null, null, 'primaryEmail', 'primaryPhoneNumber', 'nope']))), pick([null, '"deletedAt" IS NULL'])));
  const joinColumns = fs.filter((f) => f.type === 'RELATION').map((f) => f.name + 'Id');
  addGroups(spec(fs, indexes), pick([...joinColumns, ...joinColumns, 'id', 'zzId', 'emailsFieldPrimaryEmail', 'phonesFieldPrimaryPhoneNumber', 'text']));
}

// ---- splitRelatedRecordIdsToMigrateAndSoftDelete ----------------------------------------------------------------
const addSplit = (toDelete, priority, groups) => add('splitRelatedRecordIdsToMigrateAndSoftDelete', { relatedRecordsOfRecordsToDelete: toDelete, relatedRecordsOfPriorityRecord: priority, duplicateKeyColumnGroups: groups }, (i) => U.splitRelatedRecordIdsToMigrateAndSoftDelete({ relatedRecordsOfRecordsToDelete: i.relatedRecordsOfRecordsToDelete, relatedRecordsOfPriorityRecord: i.relatedRecordsOfPriorityRecord, duplicateKeyColumnGroups: i.duplicateKeyColumnGroups }));
const rr = (id, columns = {}) => ({ id, ...columns });
addSplit([rr('first'), rr('second')], [rr('third')], []);
addSplit([rr('shared', { messageThreadId: 'thread-1' }), rr('exclusive', { messageThreadId: 'thread-2' })], [rr('priority', { messageThreadId: 'thread-1' })], [['messageThreadId']]);
addSplit([rr('first', { messageThreadId: 'thread-1' }), rr('second', { messageThreadId: 'thread-1' }), rr('third', { messageThreadId: 'thread-1' })], [], [['messageThreadId']]);
addSplit([rr('first', { messageThreadId: null }), rr('second', { messageThreadId: null })], [rr('priority', { messageThreadId: null })], [['messageThreadId']]);
addSplit([rr('same-pair', { threadId: 'a', role: 'FROM' }), rr('same-thread-other-role', { threadId: 'a', role: 'TO' })], [rr('priority', { threadId: 'a', role: 'FROM' })], [['threadId', 'role']]);
addSplit([rr('first'), rr('second')], [rr('priority')], [[]]);
addSplit([rr('collides-on-second-group', { threadId: 'b', externalId: 'x' })], [rr('priority', { threadId: 'a', externalId: 'x' })], [['threadId'], ['externalId']]);
// edges
addSplit([], [], []);
addSplit([], [rr('p')], [['a']]);
addSplit([rr('d')], [], [[]]);
addSplit([rr('d1'), rr('d2')], [], [[]]);
addSplit([rr('d')], [rr('p', { a: 1 })], [['a']]);
addSplit([rr('d', { a: 1 })], [rr('p', { a: 1 })], [['a']]);
addSplit([rr('d', { a: 1 })], [rr('p', { a: '1' })], [['a']]);
addSplit([rr('d', { a: 1 })], [rr('p', { a: 1.0 })], [['a']]);
addSplit([rr('d', { a: NAN })], [rr('p', { a: INF })], [['a']]);
addSplit([rr('d', { a: { x: 1 } })], [rr('p', { a: { x: 1 } })], [['a']]);
addSplit([rr('d', { a: [1] })], [rr('p', { a: [1] })], [['a']]);
addSplit([rr('d', { a: '' })], [rr('p', { a: '' })], [['a']]);
addSplit([{ a: 'x' }, { id: UNDEF, a: 'x' }, { id: null, a: 'y' }], [], [['a']]);
addSplit([rr('d1', { a: 1, b: 2 }), rr('d2', { a: 1, b: 3 }), rr('d3', { a: 2, b: 2 })], [], [['a', 'b'], ['a'], ['b']]);
addSplit([rr('d1', { a: 1 }), rr('d2', { b: 1 })], [], [['a'], ['b']]);
addSplit([rr('d1', { a: 1 }), rr('d1', { a: 2 }), rr('d1', { a: 1 })], [], [['a']]);
addSplit([rr(5, { a: 1 }), rr(true, { a: 2 }), rr({ x: 1 }, { a: 1 })], [], [['a']]);
for (let i = 0; i < 160; i++) {
  const cols = ['a', 'b', 'c'];
  const mk = (prefix) => (_, k) => { const o = { id: prefix + k }; for (const c of cols) if (r.rnd() < 0.7) o[c] = pick([...VALUES.slice(0, 12), 'x', 'y', 'x', 'y', null, UNDEF]); return o; };
  addSplit(Array.from({ length: r.int(6) }, mk('d')), Array.from({ length: r.int(4) }, mk('p')), Array.from({ length: r.int(4) }, () => Array.from({ length: r.int(3) }, () => pick(cols))));
}

// ---- findRecordKeysChangedByMerge --------------------------------------------------------------------------------
const addChanged = (mergedData, priorityRecord, recordKeys) => add('findRecordKeysChangedByMerge', { mergedData, priorityRecord, recordKeys }, (i) => U.findRecordKeysChangedByMerge({ mergedData: i.mergedData, priorityRecord: i.priorityRecord, recordKeys: i.recordKeys }));
addChanged({ salary: 120000, jobTitle: 'CEO' }, { id: 'priority', salary: null, jobTitle: 'CEO' }, ['salary', 'jobTitle']);
addChanged({ emails: { primaryEmail: 'a@acme.com', additionalEmails: ['b@acme.com'] }, phones: { primaryPhoneNumber: '123', additionalPhones: null } }, { id: 'priority', emails: { primaryEmail: 'a@acme.com', additionalEmails: null }, phones: { primaryPhoneNumber: '123', additionalPhones: null } }, ['emails', 'phones']);
addChanged({ phones: { primaryPhoneNumber: '123456789', primaryPhoneCountryCode: 'FR', primaryPhoneCallingCode: '+33', additionalPhones: null } }, { id: 'priority', phones: { primaryPhoneNumber: '123456789', primaryPhoneCountryCode: 'FR', primaryPhoneCallingCode: '+33', additionalPhones: [] } }, ['phones']);
addChanged({ birthday: date('2026-01-15T10:00:00.000Z') }, { id: 'priority', birthday: null }, ['birthday']);
addChanged({}, { id: 'priority', salary: 120000 }, ['salary']);
// edges
addChanged({}, {}, []);
addChanged({ a: 1 }, { a: 1 }, ['a']);
addChanged({ a: 1 }, { a: 1.0 }, ['a']);
addChanged({ a: 0 }, { a: NEG0 }, ['a']);
addChanged({ a: NAN }, { a: null }, ['a']);
addChanged({ a: UNDEF }, { a: null }, ['a']);
addChanged({ a: UNDEF }, { a: 5 }, ['a']);
addChanged({ a: null }, { a: UNDEF }, ['a']);
addChanged({ a: 'x' }, { a: ' x' }, ['a']);
addChanged({ a: '  ' }, { a: '' }, ['a']);
addChanged({ a: '  ' }, { a: null }, ['a']);
addChanged({ a: '1' }, { a: 1 }, ['a']);
addChanged({ a: true }, { a: false }, ['a']);
addChanged({ a: false }, { a: null }, ['a']);
addChanged({ a: [] }, { a: null }, ['a']);
addChanged({ a: [] }, { a: UNDEF }, ['a']);
addChanged({ a: [null] }, { a: null }, ['a']);
addChanged({ a: [null] }, { a: [] }, ['a']);
addChanged({ a: [[]] }, { a: [null] }, ['a']);
addChanged({ a: [1, 2] }, { a: [2, 1] }, ['a']);
addChanged({ a: [1, [2, '']] }, { a: [1, [2, null]] }, ['a']);
addChanged({ a: {} }, { a: null }, ['a']);
addChanged({ a: { b: '' } }, { a: null }, ['a']);
addChanged({ a: { b: { c: '' } } }, { a: { b: null } }, ['a']);
addChanged({ a: { b: 1, c: 2 } }, { a: { c: 2, b: 1 } }, ['a']);
addChanged({ a: { b: 1, c: null } }, { a: { b: 1 } }, ['a']);
addChanged({ a: { b: 1, c: UNDEF } }, { a: { b: 1 } }, ['a']);
addChanged({ a: { b: 1, c: [] } }, { a: { b: 1, c: null } }, ['a']);
addChanged({ a: [] }, { a: {} }, ['a']);
addChanged({ a: [1] }, { a: { 0: 1 } }, ['a']);
addChanged({ a: [1] }, { a: [1.0] }, ['a']);
addChanged({ a: date('2026-01-15T10:00:00.000Z') }, { a: date('2027-02-16T11:00:00.000Z') }, ['a']);
addChanged({ a: date('2026-01-15T10:00:00.000Z') }, { a: date('2026-01-15T10:00:00.000Z') }, ['a']);
addChanged({ a: BAD }, { a: null }, ['a']);
addChanged({ a: BAD }, { a: date('2026-01-15T10:00:00.000Z') }, ['a']);
addChanged({ a: date('2026-01-15T10:00:00.000Z') }, { a: { x: 1 } }, ['a']);
addChanged({ a: date('2026-01-15T10:00:00.000Z') }, { a: {} }, ['a']);
addChanged({ a: { d: date('2026-01-15T10:00:00.000Z') } }, { a: { d: date('2000-01-01T00:00:00.000Z') } }, ['a']);
addChanged({ a: INF }, { a: INF }, ['a']);
addChanged({ a: INF }, { a: { $js: '-Infinity' } }, ['a']);
addChanged({ a: FN }, { a: FN }, ['a']);
addChanged({ a: FN }, { a: null }, ['a']);
addChanged({ a: { f: FN } }, { a: { f: FN } }, ['a']);
addChanged({ a: 1, b: 2, c: 3 }, { a: 1, b: 5, c: 3 }, ['c', 'b', 'a']);
addChanged({ a: 1, b: 2 }, { a: 5, b: 6 }, ['b', 'b', 'a', 'a']);
addChanged({ a: 1 }, { a: 5 }, ['missing', 'a']);
addChanged({ a: 1 }, { b: 5 }, ['a', 'b']);
addChanged({ '': 1, 0: 2 }, { '': 1, 0: 3 }, ['', '0']);
for (let i = 0; i < 200; i++) {
  const keys = ['a', 'b', 'c', 'd', 'e'];
  const val = (depth = 0) => { const k = r.int(10); if (depth < 2 && k === 0) return Array.from({ length: r.int(3) }, () => val(depth + 1)); if (depth < 2 && k === 1) { const o = {}; for (let m = r.int(3); m > 0; m--) o[pick(['x', 'y', 'z'])] = val(depth + 1); return o; } return pick(VALUES.slice(0, 31)); };
  const merged = {}; const priority = { id: 'p' };
  for (const k of keys) { if (r.rnd() < 0.7) merged[k] = val(); if (r.rnd() < 0.7) priority[k] = r.rnd() < 0.4 && merged[k] !== undefined ? JSON.parse(JSON.stringify(merged[k]) ?? 'null') : val(); }
  addChanged(merged, priority, Array.from({ length: r.int(6) }, () => pick([...keys, 'zz'])));
}

writeGolden('merge-many-helpers', {
  source: 'packages/twenty-server/src/engine/api/common/common-query-runners/utils/{compute-duplicate-keys,compute-duplicate-key-column-groups-for-join-column,split-related-record-ids-to-migrate-and-soft-delete,find-record-keys-changed-by-merge}.util.ts',
  function: 'computeDuplicateKeys | computeDuplicateKeyColumnGroupsForJoinColumn | splitRelatedRecordIdsToMigrateAndSoftDelete | findRecordKeysChangedByMerge',
  extra: { notes: 'group file (row.function). computeDuplicateKeys {record, duplicateKeyColumnGroups} -> string[]; computeDuplicateKeyColumnGroupsForJoinColumn {object, fields, indexes, joinColumnName} (the spec of upsert-matching.json: object {fieldIds, indexMetadataIds}, fields [{id, name, type, settings?, ...}], indexes [{id, isUnique, indexWhereClause, fields: [{fieldMetadataId, order, subFieldName}]}]) -> string[][]; splitRelatedRecordIdsToMigrateAndSoftDelete {relatedRecordsOfRecordsToDelete, relatedRecordsOfPriorityRecord, duplicateKeyColumnGroups} -> {idsToMigrate, idsToSoftDelete}; findRecordKeysChangedByMerge {mergedData, priorityRecord, recordKeys} -> string[]. A function value is an own instance per row (two function values are never the same reference). Object.prototype member names as record keys are not in the rows.' },
}, rows);
