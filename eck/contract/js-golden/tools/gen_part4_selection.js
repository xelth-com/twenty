// Golden rows for Q-037 selected_fields_default: buildFieldSelection, computeDefaultFieldNamesToSelect,
// buildRelationSelectionFromDepth, computeMaxFieldCountPerRecord and their small helpers, from upstream's real code
// (bundle_part4.ts -> upstream_part4.cjs).
//   node gen_part4_selection.js        (needs tools/upstream_part4.cjs)
// File written: ../selected-fields-default.json
// Rows (function; input):
//   buildFieldSelection {fixture, object, fieldIds, unreadable, onlyLabel}    (flatFields = findMany...OrThrow(fieldIds))
//   findManyFlatEntityByIdInFlatEntityMapsOrThrow {fixture, ids} -> ids of the result, in order
//   computeDefaultFieldNamesToSelect {object, fields, max} -> list of names in Set order
//   buildRelationSelectionFromDepth {fixture, object, depth, unreadable, readableObjects, onlyLabel, junction, recurseJunction}
//   computeMaxFieldCountPerRecord {fixture, object, select, relations, limit}
//   getIsFlatFieldAJoinColumn / getIsFlatFieldAJunctionRelationField {field}; isRelationTargetExcludedFromSelection {object};
//   checkIfFieldIsLabelIdentifier / checkIfFieldIsImageIdentifier {field, object}
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const { rng, row, writeGolden } = require('./lib.js');
const { D } = require('./lib_part3.js');
const U = require('./upstream_part4.cjs');

const r = rng('part4-selection');
const { pick, int, rnd } = r;
const rows = [];
const UND = { $js: 'undefined' };
const STD = U.TWENTY_STANDARD_APPLICATION_UNIVERSAL_IDENTIFIER;
const TIMELINE = U.STANDARD_OBJECTS.timelineActivity.universalIdentifier;

// ---- fixtures ----------------------------------------------------------------------------------------------------
const field = (obj, name, type, extra = {}) => ({ id: `${obj}.${name}`, universalIdentifier: `u-${obj}.${name}`, applicationId: 'app-std', workspaceId: 'ws', objectMetadataId: obj, name, type, settings: null, morphId: null, relationTargetObjectMetadataId: null, isSystem: false, ...extra });
const rel = (obj, name, relationType, target, extra = {}) => field(obj, name, 'RELATION', { settings: { relationType }, relationTargetObjectMetadataId: target, ...extra });
const mk = (obj, list) => list.map((s) => { const [n, t, app] = s.split(':'); return field(obj, n, t, app ? { applicationId: 'app-custom' } : {}); });
const object = (id, fields, extra = {}) => ({ id, universalIdentifier: `u-${id}`, applicationId: 'app-std', applicationUniversalIdentifier: STD, workspaceId: 'ws', nameSingular: id, namePlural: id + 's', fieldIds: fields.map((f) => f.id), labelIdentifierFieldMetadataId: null, imageIdentifierFieldMetadataId: null, ...extra });

const company = [...mk('company', ['id:UUID', 'name:TEXT', 'domainName:LINKS', 'employees:NUMBER', 'address:ADDRESS', 'createdAt:DATE_TIME', 'updatedAt:DATE_TIME', 'deletedAt:DATE_TIME', 'position:POSITION', 'custom:TEXT:c', 'aCustom:TEXT:c', 'body:RICH_TEXT', 'createdBy:ACTOR', 'amount:CURRENCY']),
  rel('company', 'accountOwner', 'MANY_TO_ONE', 'person'), rel('company', 'people', 'ONE_TO_MANY', 'person'), rel('company', 'timelineActivities', 'ONE_TO_MANY', 'timelineActivity'),
  rel('company', 'noteTargets', 'ONE_TO_MANY', 'noteTarget'), rel('company', 'taskTargets', 'ONE_TO_MANY', 'taskTarget'),
  field('company', 'owner', 'MORPH_RELATION', { settings: { relationType: 'MANY_TO_ONE' }, relationTargetObjectMetadataId: 'person', morphId: 'm1' }),
  field('company', 'ownerHead', 'MORPH_RELATION', { settings: { relationType: 'MANY_TO_ONE' }, relationTargetObjectMetadataId: 'person', morphId: 'u-company.ownerHead' }),
  field('company', 'morphMany', 'MORPH_RELATION', { settings: { relationType: 'ONE_TO_MANY' }, relationTargetObjectMetadataId: 'person', morphId: 'm2' }),
  field('company', 'ghost', 'RELATION', { settings: { relationType: 'MANY_TO_ONE' }, relationTargetObjectMetadataId: 'no-such-object' }),
  field('company', 'noTarget', 'RELATION', { settings: { relationType: 'MANY_TO_ONE' } }),
  rel('company', 'links', 'ONE_TO_MANY', 'junction'),
  rel('company', 'self', 'MANY_TO_ONE', 'company'),
];
const person = [...mk('person', ['id:UUID', 'name:FULL_NAME', 'email:EMAILS', 'phones:PHONES', 'createdAt:DATE_TIME', 'avatarUrl:TEXT', 'city:TEXT']), rel('person', 'company', 'MANY_TO_ONE', 'company'), rel('person', 'noteTargets', 'ONE_TO_MANY', 'noteTarget'), rel('person', 'timelineActivities', 'ONE_TO_MANY', 'timelineActivity'), rel('person', 'friends', 'ONE_TO_MANY', 'person')];
const noteTarget = [...mk('noteTarget', ['id:UUID', 'createdAt:DATE_TIME']), rel('noteTarget', 'note', 'MANY_TO_ONE', 'note'), rel('noteTarget', 'person', 'MANY_TO_ONE', 'person'), rel('noteTarget', 'company', 'MANY_TO_ONE', 'company'), rel('noteTarget', 'other', 'ONE_TO_MANY', 'company')];
const note = [...mk('note', ['id:UUID', 'title:TEXT', 'body:RICH_TEXT']), rel('note', 'noteTargets', 'ONE_TO_MANY', 'noteTarget'), rel('note', 'timelineActivities', 'ONE_TO_MANY', 'timelineActivity')];
const taskTarget = [...mk('taskTarget', ['id:UUID']), rel('taskTarget', 'task', 'MANY_TO_ONE', 'task'), rel('taskTarget', 'company', 'MANY_TO_ONE', 'company')];
const task = [...mk('task', ['id:UUID', 'title:TEXT']), rel('task', 'taskTargets', 'ONE_TO_MANY', 'taskTarget')];
const timeline = mk('timelineActivity', ['id:UUID', 'happensAt:DATE_TIME']);
// a custom junction: a RELATION whose settings name `junctionTargetFieldId`
const junction = [...mk('junction', ['id:UUID']), field('junction', 'toCompany', 'RELATION', { settings: { relationType: 'MANY_TO_ONE', junctionTargetFieldId: 'junction.toPerson' }, relationTargetObjectMetadataId: 'company' }), field('junction', 'toPerson', 'RELATION', { settings: { relationType: 'MANY_TO_ONE', junctionTargetFieldId: 'junction.toCompany' }, relationTargetObjectMetadataId: 'person' }), rel('junction', 'oneToMany', 'ONE_TO_MANY', 'person'), field('junction', 'noSettings', 'RELATION', { relationTargetObjectMetadataId: 'person' })];
// numeric-looking universal identifiers: Object.values(byUniversalIdentifier) lists integer keys first
const numbered = [field('numbered', 'b', 'TEXT', { universalIdentifier: '10' }), field('numbered', 'a', 'TEXT', { universalIdentifier: '2' }), field('numbered', 'c', 'TEXT', { universalIdentifier: 'zz' }), field('numbered', 'd', 'TEXT', { universalIdentifier: '1' })];
const allFields = [...company, ...person, ...noteTarget, ...note, ...taskTarget, ...task, ...timeline, ...junction, ...numbered];
const FX = {
  sel: {
    flatObjectMetadatas: [
      object('company', company, { labelIdentifierFieldMetadataId: 'company.name', imageIdentifierFieldMetadataId: 'company.domainName' }),
      object('person', person, { labelIdentifierFieldMetadataId: 'person.name', imageIdentifierFieldMetadataId: 'person.avatarUrl' }),
      object('noteTarget', noteTarget), object('note', note, { labelIdentifierFieldMetadataId: 'note.title' }), object('taskTarget', taskTarget), object('task', task),
      object('timelineActivity', timeline, { universalIdentifier: TIMELINE }), object('junction', junction), object('numbered', numbered),
      object('dupIds', [], { fieldIds: ['company.id', 'company.name', 'company.id'] }), object('missingIds', [], { fieldIds: ['company.id', 'nope', 'company.name'] }),
    ],
    flatFieldMetadatas: allFields,
    rootObjectMetadataId: 'company',
  },
};
const mapsOf = (fx) => {
  const fields = { byUniversalIdentifier: {}, universalIdentifierById: {}, universalIdentifiersByApplicationId: {} };
  for (const f of fx.flatFieldMetadatas) { fields.universalIdentifierById[f.id] = f.universalIdentifier; fields.byUniversalIdentifier[f.universalIdentifier] = f; }
  const objects = { byUniversalIdentifier: {}, universalIdentifierById: {}, universalIdentifiersByApplicationId: {} };
  for (const o of fx.flatObjectMetadatas) { objects.universalIdentifierById[o.id] = o.universalIdentifier; objects.byUniversalIdentifier[o.universalIdentifier] = o; }
  return { fields, objects, obj: (id) => objects.byUniversalIdentifier[objects.universalIdentifierById[id]] };
};
const M = { sel: mapsOf(FX.sel) };
const OBJS = FX.sel.flatObjectMetadatas.map((o) => o.id).filter((id) => !['dupIds', 'missingIds'].includes(id));
const findMany = (m, ids) => U.findManyFlatEntityByIdInFlatEntityMapsOrThrow({ flatEntityIds: ids, flatEntityMaps: m.fields });

// ---- findMany ------------------------------------------------------------------------------------------------------
const addFindMany = (ids) => rows.push(row({ fixture: 'sel', ids }, () => findMany(M.sel, ids).map((f) => f.id), { function: 'findManyFlatEntityByIdInFlatEntityMapsOrThrow', fixture: 'sel' }));
addFindMany([]); addFindMany(['company.id']); addFindMany(['company.id', 'company.name']); addFindMany(['company.id', 'company.id']); addFindMany(['company.id', 'nope']); addFindMany(['nope']);
addFindMany(['numbered.b', 'numbered.a', 'numbered.c', 'numbered.d']); addFindMany(['numbered.c', 'numbered.b']); addFindMany(['numbered.a', 'numbered.a']);

// ---- buildFieldSelection ---------------------------------------------------------------------------------------------
const addBuild = (objectId, fieldIds, unreadable, onlyLabel) => rows.push(row({ fixture: 'sel', object: objectId, fieldIds, unreadable, onlyLabel }, () => {
  const m = M.sel; const o = m.obj(objectId);
  return U.buildFieldSelection({ unreadableFieldMetadataIds: new Set(unreadable), flatObjectMetadata: o, flatFields: findMany(m, fieldIds), onlyUseLabelIdentifierFieldsInRelations: onlyLabel === undefined ? undefined : onlyLabel });
}, { function: 'buildFieldSelection', fixture: 'sel' }));
for (const o of OBJS) {
  const ids = M.sel.obj(o).fieldIds;
  addBuild(o, ids, [], false); addBuild(o, ids, [], true); addBuild(o, ids, [], undefined);
  addBuild(o, ids, ids.slice(0, 2), false); addBuild(o, ids, ids.slice(0, 2), true); addBuild(o, ids, ids, false); addBuild(o, [], [], false); addBuild(o, ids, [ids[0]], true);
  addBuild(o, ids.slice(1).reverse(), ids.filter((_, i) => i % 3 === 0), i0(o));
}
function i0(o) { return o === 'company'; }
for (let i = 0; i < 300; i++) {
  const o = pick(OBJS); const ids = M.sel.obj(o).fieldIds.filter(() => rnd() < 0.8);
  addBuild(o, ids, ids.filter(() => rnd() < 0.2), rnd() < 0.5);
}
// objects with other label / image identifiers: the identifier rules read the object, so vary it
for (const [label, image, nameSingular] of [[null, null, 'company'], [undefined, undefined, 'person'], ['company.id', 'company.createdAt', 'company'], ['nope', 'nope', 'company'], ['company.name', null, 'x'], [null, 'company.domainName', 'company']]) {
  const o = { ...M.sel.obj('company'), nameSingular, labelIdentifierFieldMetadataId: label, imageIdentifierFieldMetadataId: image };
  const ids = M.sel.obj('company').fieldIds;
  rows.push(row({ fixture: 'sel', object: o, fieldIds: ids, unreadable: [], onlyLabel: true, inlineObject: true }, () => U.buildFieldSelection({ unreadableFieldMetadataIds: new Set(), flatObjectMetadata: D(o), flatFields: findMany(M.sel, ids), onlyUseLabelIdentifierFieldsInRelations: true }), { function: 'buildFieldSelection', fixture: 'sel' }));
}

// ---- computeDefaultFieldNamesToSelect ----------------------------------------------------------------------------------
const WIDE = [['zCustom', 'c'], ['aCustom', 'c'], ['position'], ['zStandard'], ['deletedAt'], ['avatarUrl'], ['updatedAt'], ['aStandard'], ['createdAt'], ['name'], ['id']];
const mkF = (list) => list.map(([name, app]) => ({ id: `${name}-id`, applicationId: app === 'c' ? 'custom-application-id' : 'standard-application-id', name }));
const objOf = (label, image, uid) => ({ labelIdentifierFieldMetadataId: label ? `${label}-id` : null, imageIdentifierFieldMetadataId: image ? `${image}-id` : null, applicationId: 'standard-application-id', applicationUniversalIdentifier: uid ?? STD });
const addDefault = (obj, fields, max) => rows.push(row({ object: obj, fields, max }, () => [...U.computeDefaultFieldNamesToSelect({ flatObjectMetadata: D(obj), readableFlatFields: D(fields), maximumDefaultFieldCount: D(max) })], { function: 'computeDefaultFieldNamesToSelect' }));
// the spec's four cases
addDefault(objOf(), mkF(WIDE), WIDE.length);
addDefault(objOf('name', 'avatarUrl'), mkF(WIDE), WIDE.length - 1);
addDefault(objOf(null, null, 'custom-application-universal-id'), mkF(WIDE), 6);
addDefault(objOf('position', 'position'), mkF(WIDE), 3);
for (const max of [UND, null, 0, 1, 2, 3, 5, 10, 11, 12, 100, -1, -3, 2.7, { $js: 'NaN' }, { $js: 'Infinity' }, { $js: '-Infinity' }]) for (const [label, image] of [[null, null], ['name', 'avatarUrl'], ['id', 'id'], ['zCustom', 'aStandard'], ['nope', 'nope']]) for (const uid of [STD, 'other']) addDefault(objOf(label, image, uid), mkF(WIDE), max);
const NAMES = ['id', 'name', 'createdAt', 'updatedAt', 'deletedAt', 'position', 'Zeta', 'zeta', 'alpha', 'Alpha', 'é', 'z', 'a10', 'a2', 'a1', '', 'ä', 'ß', '10', '9', 'id', 'name'];
for (let i = 0; i < 200; i++) {
  const n = int(14); const list = Array.from({ length: n }, () => [pick(NAMES), rnd() < 0.4 ? 'c' : undefined]);
  const fields = mkF(list.map(([name, c]) => [name, c]));
  if (rnd() < 0.2 && fields.length) fields[0].applicationId = UND;
  addDefault({ ...objOf(rnd() < 0.5 ? pick(NAMES) : null, rnd() < 0.5 ? pick(NAMES) : null, rnd() < 0.7 ? STD : 'x'), applicationId: rnd() < 0.1 ? UND : 'standard-application-id' }, fields, rnd() < 0.1 ? UND : int(n + 3) - 1);
}

// ---- buildRelationSelectionFromDepth ----------------------------------------------------------------------------------
const addRelDepth = (objectId, depth, unreadable, readable, onlyLabel, junction, recurse) => rows.push(row({ fixture: 'sel', object: objectId, depth, unreadable, readableObjects: readable, onlyLabel, junction, recurseJunction: recurse }, () => {
  const m = M.sel; const o = m.obj(objectId);
  return U.buildRelationSelectionFromDepth({
    flatObjectMetadataMaps: m.objects, flatFieldMetadataMaps: m.fields, flatFields: FX.sel.flatFieldMetadatas.filter((f) => o.fieldIds.includes(f.id)),
    unreadableFieldMetadataIds: new Set(unreadable), readableObjectMetadataIds: new Set(readable), depth: D(depth),
    onlyUseLabelIdentifierFieldsInRelations: onlyLabel, currentDepthLevelIsAJunctionTable: junction, recurseIntoJunctionTableRelations: recurse,
  });
}, { function: 'buildRelationSelectionFromDepth', fixture: 'sel' }));
const REL_OBJS = ['company', 'person', 'noteTarget', 'note', 'taskTarget', 'task', 'junction', 'timelineActivity'];
for (const o of REL_OBJS) for (const depth of [0, 1, 2, 3, -1, UND, null, 1.5]) { addRelDepth(o, depth, [], OBJS, false, false, false); addRelDepth(o, depth, [], OBJS, true, false, false); addRelDepth(o, depth, [], OBJS, false, true, false); addRelDepth(o, depth, [], OBJS, false, false, true); addRelDepth(o, depth, [], OBJS, true, true, true); }
const ALLF = FX.sel.flatFieldMetadatas.map((f) => f.id);
for (let i = 0; i < 700; i++) {
  addRelDepth(pick(REL_OBJS), pick([1, 2, 2, 1, 0, 3]), ALLF.filter(() => rnd() < 0.08), OBJS.filter(() => rnd() < 0.85), rnd() < 0.4, rnd() < 0.3, rnd() < 0.4);
}

// ---- computeMaxFieldCountPerRecord -------------------------------------------------------------------------------------
const addMax = (objectId, select, relations, limit) => rows.push(row({ fixture: 'sel', object: objectId, select, relations, limit }, () => {
  const m = M.sel;
  return U.computeMaxFieldCountPerRecord({ selectedFieldsResult: { select: D(select), relations: D(relations) }, flatObjectMetadata: m.obj(objectId), flatObjectMetadataMaps: m.objects, flatFieldMetadataMaps: m.fields, recordLimitPerOneToManyRelation: D(limit) });
}, { function: 'computeMaxFieldCountPerRecord', fixture: 'sel' }));
// the spec's seven cases on a company / person pair of its own are mirrored on the company / person of this fixture
addMax('company', { id: true, name: true }, {}, 60); addMax('company', {}, {}, 60);
addMax('person', { id: true, company: { id: true, name: true } }, { company: {} }, 60);
addMax('company', { id: true, people: { id: true } }, { people: {} }, 60);
addMax('company', { id: true, people: { id: true, company: { id: true, name: true } } }, { people: { company: {} } }, 60);
addMax('company', { id: true, people: { id: true } }, { people: {} }, 5); addMax('company', { id: true, people: { id: true } }, { people: {} }, 0);
for (const limit of [60, 0, 1, -1, 2.5, { $js: 'NaN' }, { $js: 'Infinity' }, UND]) {
  addMax('company', { id: true, people: { id: true, company: { id: true, people: { id: true } } } }, { people: { company: { people: {} } } }, limit);
  addMax('company', { id: true, accountOwner: { id: true, name: true }, people: { id: true } }, { accountOwner: {}, people: {} }, limit);
}
for (const [select, relations] of [
  [{ id: true, nope: { id: true } }, { nope: {} }], [{ id: true, people: true }, { people: {} }], [{ id: true, people: { id: true } }, { people: true }], [{ id: true, people: [] }, { people: {} }], [{ id: true, people: { id: true } }, { people: [] }],
  [{ id: true, people: null }, { people: {} }], [{ id: true, name: { id: true } }, { name: {} }], [{ id: true }, { people: {} }], [{ people: { id: true } }, { people: {} }], [{ id: true, ghost: { id: true } }, { ghost: {} }],
  [{ id: true, noTarget: { id: true } }, { noTarget: {} }], [{ id: true, owner: { id: true } }, { owner: {} }], [{ id: true, ownerHead: { id: true } }, { ownerHead: {} }], [{ id: true, morphMany: { id: true } }, { morphMany: {} }],
  [{ id: true, constructor: { id: true } }, { constructor: {} }], [{ id: true, people: { id: true } }, { people: {}, accountOwner: {} }], [{ id: true, self: { id: true, self: { id: true } } }, { self: { self: {} } }], [{ id: true, links: { id: true } }, { links: {} }],
]) for (const limit of [60, 3]) { addMax('company', select, relations, limit); addMax('person', select, relations, limit); }
addMax('junction', { id: true, noSettings: { id: true } }, { noSettings: {} }, 60); addMax('junction', { id: true, oneToMany: { id: true } }, { oneToMany: {} }, 60);
for (let i = 0; i < 160; i++) {
  const o = pick(['company', 'person']); const names = M.sel.obj(o).fieldIds.map((id) => id.split('.')[1]);
  const select = {}; const relations = {};
  const walk = (obj, sel, rels, depth) => {
    for (const n of names.filter(() => rnd() < 0.3)) { if (rnd() < 0.4 && depth < 3) { sel[n] = {}; if (rnd() < 0.8) { rels[n] = {}; walk(obj, sel[n], rels[n], depth + 1); } } else sel[n] = true; }
  };
  walk(o, select, relations, 0);
  addMax(o, select, relations, pick([60, 5, 0, 200]));
}

// ---- the small helpers --------------------------------------------------------------------------------------------------
const helperFields = [...allFields.slice(0, 60), field('x', 'note', 'RELATION', { settings: { relationType: 'ONE_TO_MANY' } }), field('x', 'task', 'TEXT'), field('x', 'noteTargets', 'TEXT'), field('x', 'taskTargets', 'RELATION', { settings: null }), field('x', 'y', 'RELATION', { settings: { relationType: 'MANY_TO_ONE' } }), field('x', 'z', 'RELATION', { settings: { junctionTargetFieldId: 'q' } }), field('x', 'w', 'RELATION', { settings: { junctionTargetFieldId: UND } }), field('x', 'v', 'RELATION', { settings: {} })];
for (const f of helperFields) {
  rows.push(row({ field: f }, () => U.getIsFlatFieldAJoinColumn({ flatField: D(f) }), { function: 'getIsFlatFieldAJoinColumn' }));
  rows.push(row({ field: f }, () => U.getIsFlatFieldAJunctionRelationField({ flatField: D(f) }), { function: 'getIsFlatFieldAJunctionRelationField' }));
}
for (const uid of [TIMELINE, 'u-company', '', UND, null, TIMELINE.toUpperCase()]) rows.push(row({ object: { universalIdentifier: uid } }, () => U.isRelationTargetExcludedFromSelection(D({ universalIdentifier: uid })), { function: 'isRelationTargetExcludedFromSelection' }));
const OBJ_IDS = [{ nameSingular: 'company', imageIdentifierFieldMetadataId: 'f1', labelIdentifierFieldMetadataId: 'f2' }, { nameSingular: 'company' }, { nameSingular: 'person', imageIdentifierFieldMetadataId: 'f1' }, { nameSingular: 'person', imageIdentifierFieldMetadataId: null, labelIdentifierFieldMetadataId: null }, { nameSingular: 'company', labelIdentifierFieldMetadataId: UND, imageIdentifierFieldMetadataId: UND }, { nameSingular: 'Company', imageIdentifierFieldMetadataId: 'domainName' }];
for (const o of OBJ_IDS) for (const f of [{ id: 'f1', name: 'domainName' }, { id: 'f2', name: 'name' }, { id: 'f3', name: 'name' }, { id: 'f4', name: 'x' }, { id: 'f1', name: 'x' }, { id: UND, name: 'name' }]) {
  rows.push(row({ field: f, object: o }, () => U.checkIfFieldIsLabelIdentifier(D(f), D(o)), { function: 'checkIfFieldIsLabelIdentifier' }));
  rows.push(row({ field: f, object: o }, () => U.checkIfFieldIsImageIdentifier(D(f), D(o)), { function: 'checkIfFieldIsImageIdentifier' }));
}
rows.push(row({}, () => [U.MAX_SELECTION_DEPTH, U.REST_API_DEFAULT_MAX_FIELDS], { function: 'constants' }));

writeGolden('selected-fields-default', {
  source: 'packages/twenty-server/src/engine/api/common/common-select-fields/utils/*.ts; common-query-runners/utils/compute-max-field-count-per-record.util.ts; rest/input-request-parsers/constants/rest-api-default-max-fields.constant.ts; twenty-shared metadata/check-if-field-is-{label,image}-identifier.util.ts; flat-entity find-many-...-or-throw (+ get-sub-flat-entity-by-ids-maps-or-throw, add-flat-entity-...-through-mutation-or-throw)',
  function: 'buildFieldSelection | computeDefaultFieldNamesToSelect | buildRelationSelectionFromDepth | computeMaxFieldCountPerRecord | getIsFlatFieldAJoinColumn | getIsFlatFieldAJunctionRelationField | isRelationTargetExcludedFromSelection | checkIfFieldIsLabelIdentifier | checkIfFieldIsImageIdentifier | findManyFlatEntityByIdInFlatEntityMapsOrThrow',
  extra: { notes: 'group file; `fixtures.sel` holds upstream\'s flat metadata (objects carry label / image identifier ids, applicationUniversalIdentifier; fields carry settings, morphId, applicationId, isSystem); rows name fixture/object; `inlineObject` buildFieldSelection rows carry the object itself. computeDefault rows carry object (labelIdentifierFieldMetadataId, imageIdentifierFieldMetadataId, applicationId, applicationUniversalIdentifier), fields [{id, applicationId, name}], max. Real code, Node v24.13.0.', fixtures: FX },
}, rows);
