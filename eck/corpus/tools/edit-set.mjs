// WP-071 stage 2b-2b: the edit set of the edit twin, derived (never written by hand) from the definitions, the recorded view
// operations and the rows of the live store.
//
//   node eck/corpus/tools/edit-set.mjs --definitions <definitions.json> --dump-dir <dir> --out <edit-set.json>
//
// `--dump-dir` holds the rows of the seed store as `crm-storediff --dump` writes them (`<name>.records.record_<object>.json` for every
// object, `<name>.view_rows.<kind>.json` for the six view row kinds; each file is `{"a": {id: row}, "b": {...}}` and A is read).
//
// The set is exactly what the engine writes natively, chosen to touch every carry rule of the migration:
//   * on company, person, task and note: a create with an id the set names (the same id on both sides), an update of a created and of a
//     seed record, a soft delete and a restore (of a created and of a seed record), a soft delete and a destroy of a created record and
//     of the seed record that fewest rows name (the reference's foreign keys delete the rows that name it; the engine does not: the control lists it), a seed record left soft-deleted;
//   * views: a seed view (All People) renamed, one of its fields hidden and one moved, a filter and a sort added to it, and the By Stage
//     board moved; a custom table
//     view made with fields, a filter and a sort; a custom board made with fields, groups, a filter and a sort and then renamed; a third
//     custom view made with a field and a filter and destroyed again.
// Every request is literal (ids included) and carries no credential: both sides get it as it is. The operation texts are the
// frontend's, as recorded in `contract/v2.59.3/view-writes/`.
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { ECK } from './lib.mjs';
import { loadDefinitions, selectionOf, textOf, writableKeys, markerData, SIDE } from './twin-cases.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const defsFile = opt('definitions', '');
const dumpDir = opt('dump-dir', '');
const outFile = opt('out', '');
if (!defsFile || !dumpDir || !outFile) throw new Error('usage: edit-set.mjs --definitions <definitions.json> --dump-dir <dir> --out <edit-set.json>');

const lib = loadDefinitions(path.resolve(defsFile));
const TOKEN = 'ed2b'; // takes the place of the side token of a unique value: one value on both sides, none in the seed
const RELEASE = 'v2.59.3';

// ---- the dumps -------------------------------------------------------------------------------------------------------------------
const files = fs.readdirSync(dumpDir);
const dumpOf = (part, type) => {
  const suffix = `.${part}.${type.replace(/[:/]/g, '_')}.json`;
  const name = files.find((f) => f.endsWith(suffix));
  if (!name) throw new Error(`no dump of ${part}/${type} in ${dumpDir}`);
  return JSON.parse(fs.readFileSync(path.join(dumpDir, name), 'utf8')).a ?? {};
};
const UUID = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g;
// how many rows name an id (a relation, a target): the seed is densely linked, so the record the set destroys is the one fewest rows name
// (the reference then deletes the rows that name it, as its foreign keys say; the engine does not: the control lists that)
const referenced = new Map();
const recordRows = new Map(); // object name -> [rows]
for (const object of lib.objects) {
  let rows;
  try { rows = dumpOf('records', `record:${object.nameSingular}`); } catch { continue; }
  recordRows.set(object.nameSingular, Object.values(rows));
  for (const row of Object.values(rows)) {
    for (const [key, value] of Object.entries(row)) {
      if (key === 'id' || key.startsWith('$')) continue;
      for (const id of new Set(JSON.stringify(value).match(UUID) ?? [])) referenced.set(id, (referenced.get(id) ?? 0) + 1);
    }
  }
}

// ---- ids -------------------------------------------------------------------------------------------------------------------------
let counter = 0;
const newId = () => `e0d17000-0000-4000-8000-${String(++counter).padStart(12, '0')}`;
const steps = [];
const picks = {};
const step = (s) => steps.push({ n: steps.length + 1, caller: 'key', ...s });

// ---- records ---------------------------------------------------------------------------------------------------------------------
// a unique field (an e-mail, a domain) gets a value of its own per record
const settle = (value, n = 0) => JSON.parse(JSON.stringify(value).split(SIDE).join(`${TOKEN}${n}`));
const OBJECTS = ['company', 'person', 'task', 'note'];
for (const name of OBJECTS) {
  const object = lib.object(name);
  const selection = selectionOf(lib, object);
  // the engine refuses a rich text given as Markdown: what it writes natively is the set
  const keys = writableKeys(lib, object, new Map()).filter((k) => k.field.type !== 'RICH_TEXT');
  const marker = markerData(lib, object);
  const markerKeys = new Set(Object.keys(marker));
  const severalOf = (n) => {
    const out = {};
    for (const k of keys.slice(0, 8)) if (!markerKeys.has(k.key)) out[k.key] = settle(k.values[0], n);
    return out;
  };
  const changedOf = (n) => {
    const out = {};
    for (const k of keys.slice(0, 8)) if (!markerKeys.has(k.key)) { out[k.key] = settle(k.values[1], n); break; }
    return out;
  };
  const textKey = keys.find((k) => !markerKeys.has(k.key) && ['TEXT', 'NUMBER'].includes(k.field.type));
  const seedChange = textKey ? { [textKey.key]: settle(textKey.values[1], 8) } : changedOf(8);

  const rows = (recordRows.get(name) ?? []).filter((r) => r.deletedAt === null || r.deletedAt === undefined);
  const sorted = [...rows].sort((a, b) => String(a.id).localeCompare(String(b.id)));
  const free = [...sorted].sort((a, b) => (referenced.get(a.id) ?? 0) - (referenced.get(b.id) ?? 0));
  if (sorted.length < 4) throw new Error(`${name}: not enough seed records to pick from (${sorted.length})`);
  const seedUpdate = sorted[0].id;
  const seedDelete = sorted[1].id;
  const seedRestore = sorted[2].id;
  const seedDestroy = free.find((r) => ![seedUpdate, seedDelete, seedRestore].includes(r.id)).id;
  picks[name] = { seedUpdate, seedDelete, seedRestore, seedDestroy, seedRowsAlive: sorted.length, seedDestroyNamedByRows: referenced.get(seedDestroy) ?? 0 };

  const [c1, c2, c3] = [newId(), newId(), newId()];
  picks[name].created = [c1, c2, c3];
  const make = (kind, variables, note, extra = {}) => step({ object: name, kind, route: '/graphql', query: textOf(object, kind, selection), variables, note, ...extra });
  make('createOne', { data: { id: c1, ...marker, ...severalOf(1) } }, 'create C1 with an explicit id');
  make('createOne', { data: { id: c2, ...marker, ...severalOf(2) } }, 'create C2');
  make('createOne', { data: { id: c3, ...marker, ...severalOf(3) } }, 'create C3, left alone');
  make('updateOne', { id: c1, data: changedOf(9) }, 'update the created C1');
  make('updateOne', { id: seedUpdate, data: seedChange }, 'update a seed record');
  make('deleteOne', { id: c1 }, 'soft delete C1');
  make('restoreOne', { id: c1 }, 'restore C1');
  make('deleteOne', { id: c2 }, 'soft delete C2');
  make('destroyOne', { id: c2 }, 'destroy C2');
  make('deleteOne', { id: seedRestore }, 'soft delete a seed record');
  make('restoreOne', { id: seedRestore }, 'restore it');
  make('deleteOne', { id: seedDelete }, 'soft delete a seed record, left deleted');
  make('deleteOne', { id: seedDestroy }, 'soft delete the seed record that fewest rows name');
  make('destroyOne', { id: seedDestroy }, 'destroy it');
  make('updateOne', { id: c3, data: changedOf(7) }, 'update C3');
}

// ---- views -----------------------------------------------------------------------------------------------------------------------
// the frontend's operation texts, as recorded
const gestures = path.join(ECK, 'contract', RELEASE, 'view-writes', 'gestures');
const documents = new Map();
for (const f of fs.readdirSync(gestures).sort()) {
  if (f.endsWith('.after.json')) continue;
  const d = JSON.parse(fs.readFileSync(path.join(gestures, f), 'utf8'));
  const r = d.request;
  if (r?.route === '/metadata' && r.operationName && d.frontendDocument && !documents.has(r.operationName)) documents.set(r.operationName, r.query);
}
const document = (operationName) => {
  const query = documents.get(operationName);
  if (!query) throw new Error(`no recorded frontend document for ${operationName}`);
  return query;
};
const viewStep = (operationName, variables, note) => step({ object: 'view', kind: operationName, route: '/metadata', operationName, query: document(operationName), variables, note });

const fieldOf = (objectName, fieldName) => {
  const object = lib.object(objectName);
  const field = lib.fieldsOf(object).find((f) => f.name === fieldName);
  if (!field) throw new Error(`no field ${objectName}.${fieldName}`);
  return field;
};
const views = Object.values(dumpOf('view_rows', 'view'));
const viewFields = Object.values(dumpOf('view_rows', 'viewField'));
// the engine edits natively no view with the key INDEX (`index-view-not-observed`): the views the set edits are the seed's others
const standard = (objectName, name, type) => {
  const object = lib.object(objectName);
  const found = views.filter((v) => v.objectMetadataId === object.id && v.key === null && v.type === type && v.name === name && !v.deletedAt);
  if (found.length !== 1) throw new Error(`${objectName}: ${found.length} views named ${name}`);
  return found[0];
};
const person = lib.object('person');
const company = lib.object('company');
const opportunity = lib.object('opportunity');
const standardPerson = standard('person', 'All People', 'TABLE');
const standardCompany = standard('opportunity', 'By Stage', 'KANBAN');
const fieldsOfView = (view) => viewFields.filter((f) => f.viewId === view.id && !f.deletedAt).sort((a, b) => a.position - b.position);
const own = fieldsOfView(standardPerson);
if (own.length < 4) throw new Error('the standard people view has fewer than four fields');
const [toHide, toMove] = [own[2], own[3]];
picks.views = { standardPerson: standardPerson.id, standardBoard: standardCompany.id, hidden: toHide.id, moved: toMove.id };

const update = (viewField, over) => ({ input: { id: viewField.id, update: { aggregateOperation: viewField.aggregateOperation ?? null, isVisible: viewField.isVisible, position: viewField.position, size: viewField.size, ...over } } });
viewStep('UpdateView', { id: standardPerson.id, input: { name: `${standardPerson.name} (edited)` } }, 'rename the All People view of the seed');
viewStep('UpdateView', { id: standardCompany.id, input: { position: 11 } }, 'move the By Stage board of the seed');
viewStep('UpdateViewField', update(toHide, { isVisible: false }), 'hide a field of All People');
viewStep('UpdateViewField', update(toMove, { position: own[0].position - 0.5 }), 'move a field of All People to the front');
const jobTitle = fieldOf('person', 'jobTitle');
const filterOnStandard = newId();
viewStep('CreateViewFilter', { input: { id: filterOnStandard, fieldMetadataId: jobTitle.id, viewId: standardPerson.id, value: 'engineer', operand: 'CONTAINS', subFieldName: null, relationTargetFieldMetadataId: null } }, 'add a filter to All People');
const sortOnStandard = newId();
viewStep('CreateViewSort', { input: { id: sortOnStandard, fieldMetadataId: jobTitle.id, viewId: standardPerson.id, direction: 'ASC', subFieldName: null } }, 'add a sort to All People');

// a custom table view with fields, a filter and a sort
const table = newId();
const tableFields = [fieldOf('company', 'name'), fieldOf('company', 'employees'), fieldOf('company', 'address')];
const tableFieldIds = tableFields.map(() => newId());
viewStep('CreateView', { input: { id: table, name: 'ed2b table', icon: 'IconTable', key: null, type: 'TABLE', objectMetadataId: company.id, visibility: 'WORKSPACE' } }, 'make a custom table view on companies');
viewStep('CreateManyViewFields', { inputs: tableFields.map((f, i) => ({ id: tableFieldIds[i], fieldMetadataId: f.id, position: i, isVisible: true, isCanonical: i === 0, size: 150 + i * 30, aggregateOperation: null, viewFieldGroupId: null, viewId: table })) }, 'give it three fields');
viewStep('CreateViewFilter', { input: { id: newId(), fieldMetadataId: fieldOf('company', 'name').id, viewId: table, value: 'a', operand: 'CONTAINS', subFieldName: null, relationTargetFieldMetadataId: null } }, 'a filter on it');
viewStep('CreateViewSort', { input: { id: newId(), fieldMetadataId: fieldOf('company', 'employees').id, viewId: table, direction: 'DESC', subFieldName: null } }, 'a sort on it');

// a custom board with fields, groups, a filter and a sort, then renamed
const stage = fieldOf('opportunity', 'stage');
const board = newId();
const boardFields = [fieldOf('opportunity', 'name'), stage].map((f) => ({ f, id: newId() }));
viewStep('CreateView', { input: { id: board, name: 'ed2b board', icon: 'IconLayoutKanban', key: null, type: 'KANBAN', objectMetadataId: opportunity.id, visibility: 'WORKSPACE', mainGroupByFieldMetadataId: stage.id } }, 'make a custom board on opportunities, grouped by stage');
viewStep('CreateManyViewFields', { inputs: boardFields.map(({ f, id }, i) => ({ id, fieldMetadataId: f.id, position: i, isVisible: true, isCanonical: i === 0, size: 180, aggregateOperation: null, viewFieldGroupId: null, viewId: board })) }, 'give it two fields');
viewStep('CreateManyViewGroups', { inputs: stage.options.slice(0, 3).map((o, i) => ({ id: newId(), fieldValue: o.value, isVisible: true, position: i, viewId: board })) }, 'its first three stages as groups');
viewStep('CreateViewFilter', { input: { id: newId(), fieldMetadataId: fieldOf('opportunity', 'name').id, viewId: board, value: 'deal', operand: 'CONTAINS', subFieldName: null, relationTargetFieldMetadataId: null } }, 'a filter on it');
viewStep('CreateViewSort', { input: { id: newId(), fieldMetadataId: fieldOf('opportunity', 'name').id, viewId: board, direction: 'ASC', subFieldName: null } }, 'a sort on it');
viewStep('UpdateView', { id: board, input: { name: 'ed2b board (renamed)' } }, 'rename the board');

// a third view, made and destroyed with its children
const gone = newId();
viewStep('CreateView', { input: { id: gone, name: 'ed2b gone', icon: 'IconTable', key: null, type: 'TABLE', objectMetadataId: person.id, visibility: 'WORKSPACE' } }, 'make a view that is destroyed again');
viewStep('CreateManyViewFields', { inputs: [{ id: newId(), fieldMetadataId: fieldOf('person', 'jobTitle').id, position: 0, isVisible: true, isCanonical: true, size: 150, aggregateOperation: null, viewFieldGroupId: null, viewId: gone }] }, 'with a field');
viewStep('CreateViewFilter', { input: { id: newId(), fieldMetadataId: fieldOf('person', 'jobTitle').id, viewId: gone, value: 'x', operand: 'CONTAINS', subFieldName: null, relationTargetFieldMetadataId: null } }, 'and a filter');
viewStep('DestroyView', { id: gone }, 'destroy it');

const set = {
  release: RELEASE,
  note: 'derived by eck/corpus/tools/edit-set.mjs: do not edit, run it again',
  digest: null,
  picks,
  steps,
};
set.digest = crypto.createHash('sha256').update(JSON.stringify(steps)).digest('hex');
fs.mkdirSync(path.dirname(path.resolve(outFile)), { recursive: true });
fs.writeFileSync(outFile, `${JSON.stringify(set, null, 2)}\n`);
const by = {};
for (const s of steps) by[`${s.object}/${s.kind}`] = (by[`${s.object}/${s.kind}`] ?? 0) + 1;
console.log(`${steps.length} steps (${Object.entries(by).map(([k, n]) => `${k} ${n}`).join(', ')}); digest ${set.digest.slice(0, 16)}`);
