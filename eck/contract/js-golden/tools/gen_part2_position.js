// Golden rows for Q-026 record_position: the REAL RecordPositionService (buildRecordPosition, overridePositionOnRecords)
// from twenty-server, run against a stub WorkspaceOrmManager whose repository returns the configured minimum / maximum.
//   node gen_part2_position.js        (needs tools/upstream_part2.cjs: PIN_MODULES=... node build_part2.js)
// File written: ../record-position.json
// The stub is the only substitute: executeInWorkspaceContext(fn) runs fn; repository.minimum / maximum('position') return
// the row's `min` / `max` (null, undefined, NaN, numbers, Infinity). Everything else is upstream's code.
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const { rng, row, writeGolden } = require('./lib.js');
const U = require('./upstream_part2.cjs');

const r = rng('part2-position');
const pick = r.pick;

const service = (min, max) => new U.RecordPositionService({
  executeInWorkspaceContext: async (fn) => fn(),
  getRepositoryWithoutPermissionChecks: () => ({ minimum: async () => min, maximum: async () => max }),
});
const meta = { isCustom: false, nameSingular: 'company' };

const nums = [null, undefined, 0, 1, -1, 2, 5, 9, 10, 0.5, -0.5, 1.5, 100, -100, 1e15, -1e15, 1e21, -1e21, 1.7976931348623157e308, -1.7976931348623157e308, 5e-324, NaN, Infinity, -Infinity, -0, 9007199254740991];
const values = [0, 1, -1, 2.5, 5, -0, 1e21, NaN, Infinity, -Infinity, 'first', 'last', 'FIRST', 'x', '', undefined, null, true, 5, 10];
const indexes = [undefined, 0, 1, 2, 5, 100, 0.5, -1, 1e15];

const rows = [];
const pending = [];
const later = (input, fn, extra) => pending.push(fn().then((v) => ({ v }), (e) => ({ e })).then((res) => rows.push(row(input, () => { if (res.e) throw res.e; return res.v; }, extra))));

(async () => {
  // buildRecordPosition
  for (const v of values) for (const idx of indexes) for (const [min, max] of [[null, null], [5, 9], [-3, 7], [undefined, undefined], [NaN, NaN], [Infinity, -Infinity], [0.5, 0.25]]) {
    const args = { objectMetadata: meta, workspaceId: 'w', value: v };
    if (idx !== undefined) args.index = idx;
    later({ value: v, index: idx, min, max }, () => service(min, max).buildRecordPosition(args), { function: 'buildRecordPosition' });
  }
  for (const v of ['first', 'last', 3]) for (const n of nums) later({ value: v, index: 1, min: n, max: n }, () => service(n, n).buildRecordPosition({ objectMetadata: meta, workspaceId: 'w', value: v, index: 1 }), { function: 'buildRecordPosition' });

  // overridePositionOnRecords
  const positions = ['first', 'last', 'x', '', 'FIRST', 3, 0, -2, 1.5, 100, null, true, false, [], {}, 1e21, -1e21, undefined];
  const mkRecord = (p, i) => { const o = { id: 'id' + i }; if (p !== undefined) o.position = p; if (r.rnd() < 0.3) o.name = 'n' + i; return o; };
  const cases = [];
  cases.push([[], true]);
  cases.push([[{ id: 'a' }], true]);
  cases.push([[{ id: 'a' }], false]);
  cases.push([[{ position: 'first' }, { position: 'last' }, { position: 3 }, {}], true]);
  cases.push([[{ position: 'first' }, { position: 'first' }, { position: 'first' }], true]);
  cases.push([[{ position: 'last' }, { position: 'last' }], false]);
  cases.push([[{ position: 5 }, { position: 'first' }, { position: 'last' }, { position: -7 }], false]);
  cases.push([[{ position: 5 }, { position: 5 }], false]);
  for (let i = 0; i < 160; i++) {
    const n = r.int(7);
    cases.push([Array.from({ length: n }, (_, k) => mkRecord(r.rnd() < 0.7 ? pick(positions.slice(0, 7)) : pick(positions), k)), r.rnd() < 0.5]);
  }
  const mm = [[null, null], [5, 9], [-3, 7], [undefined, undefined], [NaN, NaN], [0, 0], [100, -100], [Infinity, -Infinity], [0.5, 0.25]];
  let n = 0;
  for (const [recs, backfill] of cases) {
    const m = n % 3 === 0 ? mm : [pick(mm), pick(mm)];
    for (const [min, max] of m) for (const fieldId of (n % 5 === 0 ? ['posId', undefined, null, ''] : ['posId'])) {
      const fresh = () => JSON.parse(JSON.stringify(recs));
      const input = { records: JSON.parse(JSON.stringify(recs)), positionFieldId: fieldId, backfill, min, max };
      const fieldIdByName = fieldId === undefined ? {} : { position: fieldId };
      later(input, () => service(min, max).overridePositionOnRecords({ partialRecordInputs: fresh(), workspaceId: 'w', objectMetadata: { ...meta, fieldIdByName }, shouldBackfillPositionIfUndefined: backfill }), { function: 'overridePositionOnRecords' });
    }
    n++;
  }
  await Promise.all(pending);
  // the rows were pushed in completion order: sort back into creation order by their text for a stable file
  rows.sort((a, b) => (JSON.stringify(a) < JSON.stringify(b) ? -1 : 1));
  writeGolden('record-position', {
    source: 'packages/twenty-server/src/engine/core-modules/record-position/services/record-position.service.ts (buildRecordPosition, overridePositionOnRecords; sanitizeNumber)',
    function: 'buildRecordPosition | overridePositionOnRecords',
    extra: { notes: 'group file; the REAL service class run against a stub WorkspaceOrmManager (min / max = what repository.minimum / maximum("position") returned: null, undefined, NaN, numbers, Infinity; tagged). buildRecordPosition input {value, index (undefined = default 0), min, max}; output the number. overridePositionOnRecords input {records, positionFieldId (undefined / null = the field id of "position" is missing: the records come back as given), backfill, min, max}; output the returned array (the SAME objects, mutated; the row input holds the pristine copy). Records are JSON objects.' },
  }, rows);
})();
