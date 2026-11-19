// Golden rows for Q-031 record_update_merge: mergeRecordWithUpdateValues, mergeRecordsWithUpdateValues and
// getUpdateEventRecords from upstream's real code (bundle_part3.ts).
//   node gen_part3_record_update_merge.js        (needs tools/upstream_part3.cjs: PIN_MODULES=... node build_part3.js)
// File written: ../record-update-merge.json
// Values in the tagged form of ../README.md with lib_part3.js's markers (function {"$js":"function"}, an invalid
// Date {"$js":"Date","iso":null}). `values` is a record-shaped object, an ARRAY of them (one per record index) or,
// as upstream's types allow at run time, null / undefined / a scalar / an array.
process.env.GOLDEN_DIR = process.env.GOLDEN_DIR || require('path').join(__dirname, '..');
const { rng, row, writeGolden } = require('./lib.js');
const { D, E } = require('./lib_part3.js');
const U = require('./upstream_part3.cjs');

const r = rng('part3-record-update-merge');
const pick = r.pick;
const rows = [];
const UNDEF = { $js: 'undefined' };
const FN = { $js: 'function' };
const NAN = { $js: 'NaN' };
const NEG0 = { $js: '-0' };

const add = (fn, input, call) => rows.push(row(input, () => E(call(D(input))), { function: fn }));
const addOne = (record, values) => add('mergeRecordWithUpdateValues', { record, values }, (i) => U.mergeRecordWithUpdateValues(i.record, i.values));
const addMany = (records, values) => add('mergeRecordsWithUpdateValues', { records, values }, (i) => U.mergeRecordsWithUpdateValues(i.records, i.values));
const addEvents = (recordsBefore, recordsAfter) => add('getUpdateEventRecords', { recordsBefore, recordsAfter }, (i) => U.getUpdateEventRecords(i.recordsBefore, i.recordsAfter));

// ---- the 7 cases of the spec --------------------------------------------------------------------------------------
addMany([{ id: 'first', name: 'First' }, { id: 'second', name: 'Second' }], { name: 'Updated', optionalValue: UNDEF });
addOne({ id: 'first', name: 'First', computedValue: 'Persisted value' }, { name: 'Updated', computedValue: FN });
addMany([{ id: 'first', name: 'First' }, { id: 'second', name: 'Second' }], [{ name: 'First updated' }, { name: 'Second updated' }]);
addMany([{ id: 'first', name: 'First' }, { id: 'second', name: 'Second' }], [{ name: 'Updated' }]);
addOne({ id: 'first', name: 'First' }, UNDEF);
addEvents([{ id: 'first', name: 'First before' }, { id: 'second', name: 'Second before' }], [{ id: 'second', name: 'Second after' }, { id: 'first', name: 'First after' }]);
addEvents([{ id: 'first', name: 'First before' }, { id: 'second', name: 'Second before' }], [{ id: 'first', name: 'First after' }]);

// ---- hand-picked edges ---------------------------------------------------------------------------------------------
const VALUE_POOL = ['x', '', 0, NEG0, NAN, null, UNDEF, true, [], [1], {}, { a: 1 }, FN, { $js: 'Date', iso: '2026-01-01T00:00:00.000Z' }, { $js: 'Date', iso: null }];
const KEYS = ['id', 'name', 'a', 'b', '2', '1', '0', '10', '-1', '01', 'x y', 'constructor', 'toString', ''];
const ids = ['first', 'second', 'third', '', 'a', 'A', '1', 1, 0, null, UNDEF, true, [], { x: 1 }, 'x'];
const record = () => { const o = {}; const id = pick(ids); if (id !== UNDEF) o.id = id; for (let i = r.int(4); i > 0; i--) o[pick(KEYS)] = pick(VALUE_POOL); return o; };

addOne({}, {});
// an own `__proto__` key (JSON.parse makes one, an object literal would set the prototype)
addOne(JSON.parse('{"a":1,"__proto__":2}'), JSON.parse('{"__proto__":3}'));
addOne({ a: 1 }, JSON.parse('{"__proto__":{"b":1}}'));
addMany([JSON.parse('{"id":"x","__proto__":1}')], [JSON.parse('{"constructor":2}')]);
addOne({ a: 1 }, {});
addOne({ a: 1 }, { a: UNDEF });
addOne({ a: 1 }, { a: null });
addOne({ a: 1 }, { a: FN, b: FN });
addOne({ a: 1, b: 2 }, { b: 3, a: 4 });
addOne({ 2: 'x', b: 'y', 1: 'z' }, { 0: 'q', c: 1 });
addOne({ b: 1, 1: 2 }, { a: 3, 0: 4, 2: 5 });
addOne({ a: 1 }, null);
addOne({ a: 1 }, 'ab');
addOne({ a: 1 }, 5);
addOne({ a: 1 }, true);
addOne({ a: 1 }, [1, 2]);
addOne({ a: 1 }, FN);
addOne({ a: 1 }, { $js: 'Date', iso: '2026-01-01T00:00:00.000Z' });
addOne(null, { a: 1 });
addOne(UNDEF, { a: 1 });
addOne('xy', { a: 1 });
addOne([5, 6], { a: 1, 0: 7 });
addOne({ id: 'x' }, { id: UNDEF });
addMany([], { a: 1 });
addMany([], null);
addMany([], UNDEF);
addMany([{ a: 1 }], null);
addMany([{ a: 1 }], UNDEF);
addMany([{ a: 1 }], 'ab');
addMany([{ a: 1 }, { a: 2 }], []);
addMany([{ a: 1 }, { a: 2 }], [UNDEF, { a: 3 }]);
addMany([{ a: 1 }, { a: 2 }], [{ a: 3 }, UNDEF]);
addMany([{ a: 1 }, { a: 2 }], [{ a: 3 }, null]);
addMany([{ a: 1 }, { a: 2 }], [null, { a: 3 }]);
addMany([{ a: 1 }, { a: 2 }], [UNDEF, UNDEF]);
addMany([{ a: 1 }, { a: 2 }, { a: 3 }], [{ a: 'x' }, { b: 'y' }]);
addMany([{ a: 1 }], [{ a: 'x' }, { a: 'y' }, { a: 'z' }]);
addMany([{ a: 1 }, { a: 2 }], [5, 'str']);
addMany([{ a: 1 }, { a: 2 }], [FN, { a: 3 }]);
addMany([{ a: 1 }, { a: 2 }], { a: FN });
addMany([{ a: 1 }, { a: 2 }], { 1: 'x', a: 'y', 0: 'z' });
addMany([1, null, 'ab', { a: 1 }], { c: 1 });
addEvents([], []);
addEvents([], [{ id: 'a' }]);
addEvents([{ id: 'a', n: 1 }], []);
addEvents([{ id: '', n: 1 }, { n: 2 }, { id: null, n: 3 }, { id: 5, n: 4 }], [{ id: 'z', n: 10 }, { id: 'y', n: 11 }]);
addEvents([{ id: '', n: 1 }, { id: 'a', n: 2 }], [{ id: '', n: 10 }, { id: 'a', n: 11 }]);
addEvents([{ id: 'a', n: 1 }], [{ id: 'a', n: 2 }, { id: 'a', n: 3 }]);
addEvents([{ id: 'a', n: 1 }, { id: 'a', n: 2 }], [{ id: 'a', n: 3 }]);
addEvents([{ id: 'a' }], [null]);
addEvents([{ id: 'a' }], [UNDEF]);
addEvents([null], [{ id: 'a' }]);
addEvents([UNDEF], []);
addEvents([{ id: 'a' }, { n: 2 }], [{ id: 'a', n: 9 }, null]);
addEvents([{ n: 2 }], [null]);
addEvents([{ n: 2 }], [UNDEF, { id: 'x' }]);
addEvents([{ n: 2 }, { n: 3 }], [{ id: 'x' }]);
addEvents([{ id: 'a' }], [{ id: 'a', n: 1 }, 5, 'str']);
addEvents([5, 'str'], [{ id: 'a' }]);
addEvents([{ id: 'ab' }, { id: 'ab ' }], [{ id: 'ab ', n: 1 }, { id: 'ab', n: 2 }]);

// ---- seeded random ------------------------------------------------------------------------------------------------
const valuesObject = () => { const o = {}; for (let i = r.int(4); i > 0; i--) o[pick(KEYS)] = pick(VALUE_POOL); return o; };
for (let i = 0; i < 160; i++) addOne(record(), pick([valuesObject(), valuesObject(), valuesObject(), UNDEF, null, {}, []]));
for (let i = 0; i < 160; i++) {
  const records = Array.from({ length: r.int(5) }, record);
  const k = r.int(8);
  const values = k < 3 ? valuesObject() : k < 6 ? Array.from({ length: r.int(5) }, () => (r.rnd() < 0.15 ? pick([UNDEF, null]) : valuesObject())) : pick([UNDEF, null, [], {}]);
  addMany(records, values);
}
for (let i = 0; i < 160; i++) {
  const before = Array.from({ length: r.int(5) }, record);
  const after = r.rnd() < 0.5 ? before.map((x) => (r.rnd() < 0.2 ? record() : { ...x, after: true })) : Array.from({ length: r.int(5) }, record);
  if (r.rnd() < 0.5) after.reverse();
  addEvents(before, after);
}

writeGolden('record-update-merge', {
  source: 'packages/twenty-server/src/engine/twenty-orm/utils/merge-records-with-update-values.util.ts',
  function: 'mergeRecordWithUpdateValues | mergeRecordsWithUpdateValues | getUpdateEventRecords',
  extra: { notes: 'group file (row.function). mergeRecordWithUpdateValues {record, values}; mergeRecordsWithUpdateValues {records, values} (values an object or an array of them); getUpdateEventRecords {recordsBefore, recordsAfter}; the tag undefined is `undefined`, {"$js":"function"} a function value (dropped from update values), {"$js":"Date","iso":null} an invalid Date. Output: the records / record (an object key that holds undefined is the tag). A TypeError is V8 text (`Cannot convert undefined or null to object`, `Cannot read properties of null (reading id)`).' },
}, rows);
