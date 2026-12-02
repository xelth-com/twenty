// WP-070 stage 3b item 4: `collectionHashes` is compared by design, nothing else is.
//   node --test eck/corpus/tools/state-by-design.test.mjs
import test from 'node:test';
import assert from 'node:assert/strict';
import { collectionHashesShape, withCollectionHashesByDesign } from './state-by-design.mjs';

const answer = (hashes, extra = {}) => ({ data: { minimalMetadata: { objectMetadataItems: [{ id: 'a' }], views: [], collectionHashes: hashes, ...extra } } });
const rows = (names) => names.map((collectionName) => ({ collectionName, hash: `h-${collectionName}` }));

test('two answers whose collectionHashes differ in content and length are equal once the shape is checked', () => {
  const a = withCollectionHashesByDesign(answer(rows(['x', 'y', 'z'])));
  const b = withCollectionHashesByDesign(answer(rows(['y'])));
  assert.deepEqual(a.problems, []);
  assert.deepEqual(b.problems, []);
  assert.equal(a.replaced, 1);
  assert.equal(JSON.stringify(a.json), JSON.stringify(b.json));
});

test('every other field is still compared: a changed view or item stays a difference', () => {
  const a = withCollectionHashesByDesign(answer(rows(['x'])));
  const b = withCollectionHashesByDesign(answer(rows(['x']), { views: [{ id: 'v' }] }));
  assert.notEqual(JSON.stringify(a.json), JSON.stringify(b.json));
});

test('a collectionHashes of the wrong shape is a problem, not a pass', () => {
  for (const bad of [null, 'x', {}, [null], [{ collectionName: 'x' }], [{ collectionName: '', hash: 'h' }], [{ collectionName: 'x', hash: 3 }], [['x', 'h']]]) {
    const r = withCollectionHashesByDesign(answer(bad));
    assert.equal(r.problems.length, 1, JSON.stringify(bad));
    assert.notEqual(collectionHashesShape(bad), null);
  }
  assert.equal(collectionHashesShape([]), null, 'an empty list has the right shape');
  assert.equal(collectionHashesShape(rows(['a', 'b'])), null);
});

test('an answer without collectionHashes is left as it is', () => {
  const r = withCollectionHashesByDesign({ data: { x: [1, 2] } });
  assert.equal(r.replaced, 0);
  assert.deepEqual(r.json, { data: { x: [1, 2] } });
});
