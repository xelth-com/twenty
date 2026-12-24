import assert from 'node:assert/strict';
import test from 'node:test';
import { compareServed, moreRefused, refusalsOf, servedShares } from './served-cases.mjs';

const before = new Map([['a', true], ['b', true], ['c', false], ['d', true], ['e', false]]);

test('a case served before and refused after is lost, and named', () => {
  const r = compareServed(before, new Map([['a', true], ['b', false], ['c', true], ['e', false]]));
  assert.deepEqual([r.servedBefore, r.stillServed, r.gained], [3, 1, 1]);
  assert.deepEqual(r.notAsked, [{ id: 'd', why: null }]);
  assert.deepEqual(r.lost, [{ id: 'b', why: null }]);
});

test('a reason explains only the ids it matches', () => {
  const r = compareServed(before, new Map([['a', false], ['b', false], ['d', true]]), [[/^b$/, 'gone upstream']]);
  assert.deepEqual(r.lost, [{ id: 'a', why: null }, { id: 'b', why: 'gone upstream' }]);
});

test('an operation counts as served in full and in part', () => {
  const cases = servedShares([['demo A', true], ['demo A', false], ['demo B', true], ['demo C', false]]);
  assert.deepEqual([...cases], [['demo A: every request', false], ['demo A: some request', true], ['demo B: every request', true], ['demo B: some request', true], ['demo C: every request', false], ['demo C: some request', false]]);
});

test('one more refused request of an operation shows by its reason', () => {
  const row = (why, kind = 'refused-by-name') => ({ caller: 'demo', name: 'A', kind, why });
  assert.deepEqual([...refusalsOf([row('x'), row('x'), row('y'), row('z', 'equal')])], [['demo A: x', 2], ['demo A: y', 1]]);
});

test('a refusal that existed before is listed when it takes a larger share', () => {
  const rows = (refused, all) => Array.from({ length: all }, (_, i) => ({ caller: 'demo', name: 'A', kind: i < refused ? 'refused-by-name' : 'equal', why: 'x' }));
  assert.deepEqual(moreRefused(rows(1, 4), rows(1, 2)), [{ key: 'demo A: x', requests: 1, of: 2, before: 1, beforeOf: 4 }]);
  assert.deepEqual(moreRefused(rows(2, 4), rows(1, 2)), []);
  assert.deepEqual(moreRefused(rows(0, 4), rows(1, 4)).length, 1);
});
