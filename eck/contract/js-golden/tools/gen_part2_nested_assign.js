// Golden rows for Q-028 nested_relation_assign: getUniqueRelationIds, assignManyToOneRelationRecords,
// assignOneToManyRelationRecords from upstream's real code (the assign functions mutate the parents: the output is the
// parents AFTER the call, the row input holds the pristine copies).
//   node gen_part2_nested_assign.js        (needs tools/upstream_part2.cjs: PIN_MODULES=... node build_part2.js)
// File written: ../nested-relation-assign.json
// Records are JSON objects; a join column that is absent is `undefined` (a Map key of its own: it matches a relation
// record without an `id`). Object / array ids are distinct references in JS: they never match each other.
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const { rng, row, writeGolden } = require('./lib.js');
const U = require('./upstream_part2.cjs');

const r = rng('part2-nested-assign');
const pick = r.pick;
const clone = (v) => (v === undefined ? undefined : JSON.parse(JSON.stringify(v)));
const rows = [];

const ids = ['a', 'b', 'c', 'company', '', 'A', '1', 1, 2, 1.5, 0, true, false, null, undefined, [], { x: 1 }, ['a']];
const rec = (idKey, pool, extra = {}) => { const o = {}; const v = pick(pool); if (v !== undefined) o[idKey] = clone(v); return Object.assign(o, extra); };

const addUnique = (records, idField) => rows.push(row({ records, idField }, () => U.getUniqueRelationIds({ records: clone(records), idField }), { function: 'getUniqueRelationIds' }));
const addManyToOne = (parents, relations, selectedFields) => {
  const input = { parentRecords: clone(parents), relationRecords: clone(relations), sourceFieldName: 'company', parentRecordJoinColumnName: 'companyId', selectedFields };
  const p = clone(parents), q = clone(relations);
  rows.push(row(input, () => { U.assignManyToOneRelationRecords({ parentRecords: p, relationRecords: q, sourceFieldName: 'company', parentRecordJoinColumnName: 'companyId', selectedFields }); return p; }, { function: 'assignManyToOneRelationRecords' }));
};
const addOneToMany = (parents, relations) => {
  const input = { parentRecords: clone(parents), relationRecords: clone(relations), sourceFieldName: 'activities', relatedRecordJoinColumnName: 'opportunityId' };
  const p = clone(parents), q = clone(relations);
  rows.push(row(input, () => { U.assignOneToManyRelationRecords({ parentRecords: p, relationRecords: q, sourceFieldName: 'activities', relatedRecordJoinColumnName: 'opportunityId' }); return p; }, { function: 'assignOneToManyRelationRecords' }));
};

// spec inputs
const buildRecords = (list) => list.map((targetCompanyId, index) => { const o = { id: `record-${index}`, createdAt: '2024-01-01T00:00:00.000Z', updatedAt: '2024-01-01T00:00:00.000Z', deletedAt: null }; if (targetCompanyId !== undefined) o.targetCompanyId = targetCompanyId; return o; });
addUnique(buildRecords(['company-1', null, undefined, 'company-2']), 'targetCompanyId');
addUnique(buildRecords([null, null, null]), 'targetCompanyId');
addUnique(buildRecords(['company-1', 'company-1', 'company-2']), 'targetCompanyId');
addUnique([], 'targetCompanyId');
addOneToMany([{ id: 'first' }, { id: 'second' }, { id: 'empty' }], [{ id: 'activity-1', opportunityId: 'second' }, { id: 'activity-2', opportunityId: 'first' }, { id: 'activity-3', opportunityId: 'other' }, { id: 'activity-4', opportunityId: 'second' }, { id: 'activity-5', opportunityId: null }]);
addOneToMany([{ id: 'first' }, { id: 'first' }, { id: 'empty-1' }, { id: 'empty-2' }], [{ id: 'activity', opportunityId: 'first' }]);
addOneToMany([{ id: 'first' }, { id: 'second' }], []);
addManyToOne([{ id: 'first', companyId: 'company' }, { id: 'second', companyId: 'company' }], [{ id: 'company', name: 'Original', deletedAt: null }, { id: 'company', name: 'Duplicate' }], {});
addManyToOne([{ id: 'first', companyId: 'company' }], [{ id: 'company', deletedAt: null }], { deletedAt: true });
addManyToOne([{ id: 'first', companyId: 'company' }], [{ id: 'company', deletedAt: '2026-01-01' }], {});
addManyToOne([{ id: 'first', companyId: 'missing' }, { id: 'second', companyId: null }, { id: 'third' }], [{ id: 'other' }], {});

// getUniqueRelationIds: every id kind, repeated
for (let i = 0; i < 80; i++) addUnique(Array.from({ length: r.int(8) }, () => rec('targetCompanyId', ids, { id: 'r' })), r.rnd() < 0.9 ? 'targetCompanyId' : pick(['id', 'missing', '', '0']));
for (const v of ids) addUnique([{ k: clone(v) }, { k: clone(v) }].map((o) => (o.k === undefined ? {} : o)), 'k');

// assignManyToOneRelationRecords
const selectedPool = [{}, {}, { deletedAt: true }, { deletedAt: false }, { deletedAt: 'true' }, { deletedAt: 1 }, { id: true }, undefined, null];
const relationRec = () => {
  const o = {};
  const id = pick(ids);
  if (id !== undefined && r.rnd() < 0.95) o.id = clone(id);
  if (r.rnd() < 0.7) o.name = pick(['x', 'Original', 'Duplicate', '', null]);
  const k = r.int(5);
  if (k === 0) o.deletedAt = null;
  else if (k === 1) o.deletedAt = '2026-01-01';
  else if (k === 2) o.deletedAt = '';
  else if (k === 3) o.deletedAt = 0;
  if (r.rnd() < 0.1) o.extra = { n: [1] };
  return o;
};
for (let i = 0; i < 260; i++) {
  const parents = Array.from({ length: r.int(5) }, (_, k) => { const o = { id: 'p' + k }; const v = pick(ids); if (v !== undefined && r.rnd() < 0.9) o.companyId = clone(v); if (r.rnd() < 0.15) o.company = 'old'; return o; });
  const relations = Array.from({ length: r.int(5) }, relationRec);
  addManyToOne(parents, relations, pick(selectedPool));
}
addManyToOne([{}], [{}], {});
addManyToOne([{ companyId: null }], [{ id: null }], {});
addManyToOne([{ companyId: { x: 1 } }], [{ id: { x: 1 } }], {});
addManyToOne([{ companyId: 1 }], [{ id: 1.0 }], {});
addManyToOne([{ companyId: '1' }], [{ id: 1 }], {});

// assignOneToManyRelationRecords
for (let i = 0; i < 200; i++) {
  const parents = Array.from({ length: r.int(5) }, () => { const o = {}; const v = pick(ids); if (v !== undefined && r.rnd() < 0.95) o.id = clone(v); if (r.rnd() < 0.15) o.activities = 'old'; return o; });
  const relations = Array.from({ length: r.int(6) }, (_, k) => { const o = { id: 'a' + k }; const v = pick(ids); if (v !== undefined && r.rnd() < 0.95) o.opportunityId = clone(v); return o; });
  addOneToMany(parents, relations);
}
addOneToMany([{}], [{ id: 'x' }]);
addOneToMany([{ id: { x: 1 } }], [{ opportunityId: { x: 1 } }]);
addOneToMany([{ id: 1 }], [{ opportunityId: 1.0 }, { opportunityId: '1' }]);

writeGolden('nested-relation-assign', {
  source: 'packages/twenty-server/src/engine/api/common/common-nested-relations-processor/utils/{get-unique-relation-ids,assign-many-to-one-relation-records,assign-one-to-many-relation-records}.util.ts',
  function: 'getUniqueRelationIds | assignManyToOneRelationRecords | assignOneToManyRelationRecords',
  extra: { notes: 'group file; getUniqueRelationIds input {records, idField}, output the list; the two assign functions take the other fields of upstream argument object (sourceFieldName "company" / "activities", join column "companyId" / "opportunityId", selectedFields undefined / null / an object) and return void: the output is the parent records AFTER the call (mutated in place upstream); the row input holds the pristine copies. Map / Set keys are JS SameValueZero: 1 and 1.0 match, 1 and "1" do not, an absent join column is the key undefined and matches a relation record without an id, equal-looking object ids never match (distinct references).' },
}, rows);
