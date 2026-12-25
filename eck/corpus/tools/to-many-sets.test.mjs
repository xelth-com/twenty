import test from 'node:test';
import assert from 'node:assert/strict';
import { alignToMany } from './to-many-sets.mjs';

const list = (ids, extra = {}) => ({ edges: ids.map((id) => ({ node: { id } })), ...extra });
const record = (people) => ({ data: { company: { people } } });
const numbers = (from, count) => [...Array(count).keys()].map((n) => String(from + n).padStart(3, '0'));

test('the records of a relation are a set', () => {
  const [a, b] = [record(list(['b', 'a'])), record(list(['a', 'b']))];
  assert.deepEqual(alignToMany(a, b), { order: 1, choice: 0 });
  assert.deepEqual(a, b);
});
test('another record, one missing, or another value is still a difference', () => {
  for (const [x, y] of [[list(['a', 'b']), list(['a', 'c'])], [list(['a', 'b']), list(['a'])]]) {
    const [a, b] = [record(x), record(y)];
    alignToMany(a, b);
    assert.notDeepEqual(a, b);
  }
  const [a, b] = [record(list(['b', 'a'])), record(list(['a', 'b']))];
  b.data.company.people.edges[0].node.name = 'x';
  alignToMany(a, b);
  assert.notDeepEqual(a, b);
});
test('sixty out of more may be another sixty, and only then', () => {
  const pair = (x, y, count) => [record(list(x, { totalCount: count })), record(list(y, { totalCount: count }))];
  const [a, b] = pair(numbers(0, 60), numbers(5, 60), 65);
  assert.deepEqual(alignToMany(a, b), { order: 0, choice: 1 });
  assert.deepEqual(a, b);
  assert.equal(a.data.company.people.edges.length, 55);
  const [c, d] = pair(numbers(0, 60), numbers(5, 60), 60);
  alignToMany(c, d);
  assert.notDeepEqual(c, d);
});
test('the order of the list that was asked for is compared', () => {
  const [a, b] = [{ data: { people: list(['b', 'a']) } }, { data: { people: list(['a', 'b']) } }];
  assert.deepEqual(alignToMany(a, b), { order: 0, choice: 0 });
  assert.notDeepEqual(a, b);
});
