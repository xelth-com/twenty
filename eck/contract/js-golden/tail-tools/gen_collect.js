// Golden data for Q-052 (collect_records_by_object): the REAL collectRecordsByObjectNameSingular on flat fixtures.
// Records are DAGs of JS objects: a record that appears under several parents is ONE object (identity de-duplication
// upstream); every distinct record has its own id, so de-duplication by (object, id) in Rust gives the same lists.
const { rng, row, writeGolden, U } = require('./lib.js');

const mk = (id, name, type, o = {}) => ({
  id, universalIdentifier: o.uid ?? id, name, objectMetadataId: o.objectId, type, isNullable: true,
  relationTargetObjectMetadataId: o.relationTarget ?? null, morphId: o.morphId ?? null, settings: o.relationType ? { relationType: o.relationType } : {},
});
const flatFieldMetadatas = [
  mk('pf-name', 'name', 'TEXT', { objectId: 'person' }),
  mk('pf-parts', 'calendarEventParticipants', 'RELATION', { objectId: 'person', relationTarget: 'participant', relationType: 'ONE_TO_MANY' }),
  mk('pf-company', 'company', 'RELATION', { objectId: 'person', relationTarget: 'company', relationType: 'MANY_TO_ONE' }),
  mk('pf-head', 'ownerHead', 'MORPH_RELATION', { objectId: 'person', uid: 'm1', morphId: 'm1', relationTarget: 'company', relationType: 'MANY_TO_ONE' }),
  mk('pf-owner', 'owner', 'MORPH_RELATION', { objectId: 'person', relationTarget: 'company', relationType: 'MANY_TO_ONE', morphId: 'm1' }),
  mk('pf-ghost', 'ghost', 'RELATION', { objectId: 'person', relationTarget: 'nowhere', relationType: 'MANY_TO_ONE' }),
  mk('pf-notarget', 'notarget', 'RELATION', { objectId: 'person', relationType: 'MANY_TO_ONE' }),
  mk('cf-people', 'people', 'RELATION', { objectId: 'company', relationTarget: 'person', relationType: 'ONE_TO_MANY' }),
  mk('cf-boss', 'boss', 'RELATION', { objectId: 'company', relationTarget: 'person', relationType: 'MANY_TO_ONE' }),
  mk('xf-event', 'calendarEvent', 'RELATION', { objectId: 'participant', relationTarget: 'event', relationType: 'MANY_TO_ONE' }),
  mk('xf-person', 'person', 'RELATION', { objectId: 'participant', relationTarget: 'person', relationType: 'MANY_TO_ONE' }),
];
const flatObjectMetadatas = [
  { id: 'person', universalIdentifier: 'person', nameSingular: 'person', fieldIds: ['pf-name', 'pf-parts', 'pf-company', 'pf-head', 'pf-owner', 'pf-ghost', 'pf-notarget', 'pf-missing-id'] },
  { id: 'company', universalIdentifier: 'company', nameSingular: 'company', fieldIds: ['cf-people', 'cf-boss'] },
  { id: 'participant', universalIdentifier: 'participant', nameSingular: 'calendarEventParticipant', fieldIds: ['xf-event', 'xf-person'] },
  { id: 'event', universalIdentifier: 'event', nameSingular: 'calendarEvent', fieldIds: [] },
  { id: 'message', universalIdentifier: 'message', nameSingular: 'message', fieldIds: [] },
];
const fixtures = { main: { flatObjectMetadatas, flatFieldMetadatas } };
const fieldMaps = { byUniversalIdentifier: Object.fromEntries(flatFieldMetadatas.map((f) => [f.universalIdentifier, f])), universalIdentifierById: Object.fromEntries(flatFieldMetadatas.map((f) => [f.id, f.universalIdentifier])), universalIdentifiersByApplicationId: {} };
const objectMaps = { byUniversalIdentifier: Object.fromEntries(flatObjectMetadatas.map((o) => [o.id, o])), universalIdentifierById: Object.fromEntries(flatObjectMetadatas.map((o) => [o.id, o.id])), universalIdentifiersByApplicationId: {} };
const objectById = Object.fromEntries(flatObjectMetadatas.map((o) => [o.id, o]));

const r = rng('tail-collect');
const names = ['person', 'company', 'calendarEventParticipant', 'calendarEvent', 'message', 'unknown'];
const relationNames = { person: ['calendarEventParticipants', 'company', 'ownerHead', 'owner', 'ghost', 'notarget'], company: ['people', 'boss'], participant: ['calendarEvent', 'person'], event: [], message: [] };

function generate() {
  let counter = 0;
  const pool = {};
  const make = (objectId, depth) => {
    if (pool[objectId] && pool[objectId].length && r.rnd() < 0.3) return r.pick(pool[objectId]);
    const rec = { id: `${objectId}-${++counter}` };
    if (r.rnd() < 0.5) rec.name = 'n' + counter;
    if (depth > 0) {
      for (const f of relationNames[objectId]) {
        if (r.rnd() < 0.55) {
          const target = { calendarEventParticipants: 'participant', company: 'company', ownerHead: 'company', owner: 'company', ghost: 'event', notarget: 'event', people: 'person', boss: 'person', calendarEvent: 'event', person: 'person' }[f];
          const kind = r.int(6);
          if (kind === 0) rec[f] = null;
          else if (kind === 1) rec[f] = [];
          else if (kind === 2) rec[f] = [make(target, depth - 1), null, make(target, depth - 1)];
          else if (kind === 3) rec[f] = [make(target, depth - 1), make(target, depth - 1)];
          else rec[f] = make(target, depth - 1);
        }
      }
    }
    (pool[objectId] = pool[objectId] || []).push(rec);
    return rec;
  };
  return { make };
}

const rows = [];
const rootObjects = ['person', 'company', 'participant', 'event', 'message'];
for (let i = 0; i < 900; i++) {
  const { make } = generate();
  const rootId = r.pick(rootObjects);
  const records = []; const n = r.int(4);
  for (let k = 0; k < n; k++) records.push(make(rootId, 3));
  if (records.length && r.rnd() < 0.3) records.push(records[0]); // a root repeated: one object twice
  const wanted = []; for (const nm of names) if (r.rnd() < 0.4) wanted.push(nm);
  const input = { fixture: 'main', rootObjectMetadataId: rootId, records, objectNameSingulars: wanted };
  rows.push(row(input, () => {
    const res = U.collectRecordsByObjectNameSingular({ records, flatObjectMetadata: objectById[rootId], flatObjectMetadataMaps: objectMaps, flatFieldMetadataMaps: fieldMaps, objectNameSingulars: new Set(wanted) });
    return [...res].map(([k, v]) => [k, v]);
  }, { fixture: 'main' }));
}
writeGolden('tail-collect-records', { source: 'packages/twenty-server/src/engine/api/common/common-record-visibility/utils/collect-records-by-object-name-singular.util.ts', function: 'collectRecordsByObjectNameSingular', extra: { fixtures, notes: 'output = the Map as an array of [objectNameSingular, records[]] pairs in Map insertion order. Records are DAGs; a record under several parents is one JS object and every distinct record has its own id (the Rust port de-duplicates by object + id). The spec inputs (4 cases) are replayed by the Rust unit tests.' } }, rows);
