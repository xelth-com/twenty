//   node --test eck/corpus/tools/owners-title.test.mjs
import assert from 'node:assert/strict';
import test from 'node:test';
import { PLACEHOLDER, asOthersReadIt, isOwnersTitle } from './owners-title.mjs';

test('only what the owner reads and ours hides is taken for the same', () => {
  const page = (...titles) => ({ data: { edges: titles.map((title) => ({ node: { id: 'e', title } })) } });
  assert.deepEqual(asOthersReadIt(page('Kick-off', PLACEHOLDER, 'open'), page(PLACEHOLDER, PLACEHOLDER, 'open')), { value: page(PLACEHOLDER, PLACEHOLDER, 'open'), replaced: 1 });
  // ours tells more, another value, another field, another number of records
  assert.equal(asOthersReadIt(page(PLACEHOLDER), page('Kick-off')).replaced, 0);
  assert.deepEqual(asOthersReadIt(page('a'), page('b')).value, page('a'));
  assert.equal(asOthersReadIt({ name: 'Kick-off' }, { name: PLACEHOLDER }).replaced, 0);
  assert.deepEqual(asOthersReadIt(page('a', 'b'), page(PLACEHOLDER)).value, page(PLACEHOLDER, 'b'));
  assert.equal(isOwnersTitle('/data/calendarEvent/title', 'Kick-off', PLACEHOLDER), true);
  assert.equal(isOwnersTitle('/data/calendarEvent/title', PLACEHOLDER, 'Kick-off'), false);
  assert.equal(isOwnersTitle('/data/calendarEvent/location', 'x', PLACEHOLDER), false);
});
