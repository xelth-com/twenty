// Tests of the group-by comparator and classifier (WP-070 decision 13) on made-up answers, and of the classifier on the recordings.
//   node --test eck/corpus/tools/groupby-compare.test.mjs
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { classify, compare, rootsOf, decodeCursors } from './groupby-compare.mjs';
import { ECK } from './lib.mjs';

const ok = (root, groups) => ({ status: 200, body: { data: { [root]: groups } } });
const node = (id, position, stage) => ({ node: { id, position, stage }, cursor: Buffer.from(JSON.stringify({ position, id })).toString('base64') });
const group = (dim, records, extra = {}) => ({ groupByDimensionValues: [dim], totalCount: records.length, ...extra, edges: records, pageInfo: { startCursor: records[0]?.cursor ?? null, endCursor: records.at(-1)?.cursor ?? null, hasNextPage: false } });
const board = () => [
  group('NEW', [node('a', 1, 'NEW'), node('b', 2, 'NEW'), node('c', 3, 'NEW')], { sumAmountAmountMicros: 30 }),
  group('MEETING', [node('d', 4, 'MEETING'), node('e', 5, 'MEETING')], { sumAmountAmountMicros: 12 }),
  group('CUSTOMER', [node('f', 6, 'CUSTOMER')], { sumAmountAmountMicros: 7 }),
];
const C = { groupsOrdered: false, recordsOrdered: true };
const B = { groupsOrdered: true, recordsOrdered: true };
const D = { groupsOrdered: false, recordsOrdered: false };

test('class C: the same groups in another order are equal', () => {
  const r = compare(ok('opportunitiesGroupBy', board()), ok('opportunitiesGroupBy', board().reverse()), C);
  assert.equal(r.outcome, 'equal', r.differences.join('\n'));
});

test('class C: a wrong aggregate in one group is different', () => {
  const ours = board();
  ours[1].sumAmountAmountMicros = 13;
  const r = compare(ok('opportunitiesGroupBy', board()), ok('opportunitiesGroupBy', ours.reverse()), C);
  assert.equal(r.outcome, 'different');
  assert.ok(r.differences.some((d) => d.includes('["MEETING"]') && d.includes('sumAmountAmountMicros')), r.differences.join('\n'));
});

test('class C: a wrong totalCount in one group is different', () => {
  const ours = board();
  ours[2].totalCount = 2;
  assert.equal(compare(ok('x', board()), ok('x', ours), C).outcome, 'different');
});

test('an ordered window: two swapped records are different (class B and class C alike)', () => {
  const ours = board();
  [ours[0].edges[0], ours[0].edges[1]] = [ours[0].edges[1], ours[0].edges[0]];
  for (const how of [B, C]) {
    const r = compare(ok('x', board()), ok('x', ours), how);
    assert.equal(r.outcome, 'different');
    assert.ok(r.differences.some((d) => d.includes('record 1')), r.differences.join('\n'));
  }
});

test('class D: the records of a group are a set (a swap is equal, the page cursors are any edge of the page)', () => {
  const ours = board();
  [ours[0].edges[0], ours[0].edges[2]] = [ours[0].edges[2], ours[0].edges[0]];
  ours[0].pageInfo.startCursor = ours[0].edges[0].cursor;
  ours[0].pageInfo.endCursor = ours[0].edges[2].cursor;
  assert.equal(compare(ok('x', board()), ok('x', ours.reverse()), D).outcome, 'equal');
});

test('class D: a start cursor that is not on the page is different', () => {
  const ours = board();
  ours[0].pageInfo.startCursor = 'not-a-cursor-of-the-page';
  assert.equal(compare(ok('x', board()), ok('x', ours), D).outcome, 'different');
});

test('class D: another record in the set is different', () => {
  const ours = board();
  ours[0].edges[1] = node('z', 2, 'NEW');
  assert.equal(compare(ok('x', board()), ok('x', ours), D).outcome, 'different');
});

test('a missing group is different (B, C and D)', () => {
  for (const how of [B, C, D]) {
    const r = compare(ok('x', board()), ok('x', board().slice(0, 2)), how);
    assert.equal(r.outcome, 'different');
    if (!how.groupsOrdered) assert.ok(r.differences.some((d) => d.includes('["CUSTOMER"]: missing')), r.differences.join('\n'));
  }
});

test('an extra group is different', () => {
  const ours = [...board(), group('PROPOSAL', [node('g', 9, 'PROPOSAL')], { sumAmountAmountMicros: 1 })];
  const r = compare(ok('x', board()), ok('x', ours), C);
  assert.equal(r.outcome, 'different');
  assert.ok(r.differences.some((d) => d.includes('["PROPOSAL"]: extra')), r.differences.join('\n'));
});

test('a group with one record more is different (B, C and D)', () => {
  const ours = board();
  ours[1].edges.push(node('y', 7, 'MEETING'));
  for (const how of [B, C, D]) {
    const r = compare(ok('x', board()), ok('x', ours), how);
    assert.equal(r.outcome, 'different');
    assert.ok(r.differences.some((d) => d.includes('2 records against 3')), r.differences.join('\n'));
  }
});

test('class B: groups in another order are different', () => {
  assert.equal(compare(ok('x', board()), ok('x', board().reverse()), B).outcome, 'different');
});

test('a group whose keys come in another order is different', () => {
  const ours = board().map(({ totalCount, ...rest }) => ({ ...rest, totalCount }));
  assert.equal(compare(ok('x', board()), ok('x', ours), C).outcome, 'different');
});

test('a refusal by name is neither equal nor different', () => {
  const ours = { status: 200, body: { errors: [{ message: 'not served natively: group-by of two dimensions', extensions: { code: 'eck_unsupported' } }], data: null } };
  const r = compare(ok('x', board()), ours, C);
  assert.equal(r.outcome, 'refused');
  assert.match(r.reason, /two dimensions/);
});

test('class A: a refusal is compared whole, word for word', () => {
  const theirs = { status: 200, body: { errors: [{ message: 'Unidentified field in groupBy: nope', extensions: { code: 'BAD_USER_INPUT', subCode: 'INVALID_QUERY_INPUT', userFriendlyMessage: 'An error occurred.' } }], data: { opportunitiesGroupBy: null } } };
  assert.equal(compare(theirs, structuredClone(theirs), { class: 'A' }).outcome, 'equal');
  const other = structuredClone(theirs);
  other.body.errors[0].message = 'Unidentified field in groupBy: nope.';
  assert.equal(compare(theirs, other, { class: 'A' }).outcome, 'different');
});

test('cursors are compared decoded, as the recordings hold them', () => {
  const recorded = decodeCursors(ok('x', board()).body);
  assert.equal(compare({ status: 200, body: recorded }, ok('x', board()), B).outcome, 'equal');
});

test('the classifier resolves variables', () => {
  const doc = 'query Q($groupBy: [OpportunityGroupByInput!]!, $orderByForRecords: [OpportunityOrderByInput!], $orderBy: [OpportunityOrderByWithGroupByInput!], $limit: Int) { opportunitiesGroupBy(groupBy: $groupBy orderBy: $orderBy orderByForRecords: $orderByForRecords limit: $limit) { groupByDimensionValues edges { node { id position } } } }';
  const [root] = rootsOf(doc, { groupBy: { stage: true }, orderByForRecords: [{ position: 'AscNullsFirst' }], limit: 5 });
  assert.deepEqual(root.args, { groupBy: { stage: true }, orderByForRecords: [{ position: 'AscNullsFirst' }], limit: 5 });
  const rec = (vars) => ({ case: 'made-up', request: { query: doc, variables: vars }, response: ok('opportunitiesGroupBy', board().map((g) => ({ groupByDimensionValues: g.groupByDimensionValues, edges: g.edges.map((e) => ({ node: { id: e.node.id, position: e.node.position } })) }))) });
  // the board's order of records in a variable is decided; `orderBy: $orderBy` with no variable given orders nothing
  assert.equal(classify(rec({ groupBy: { stage: true }, orderByForRecords: [{ position: 'AscNullsFirst' }] })).class, 'C');
  // no orderByForRecords: the records are a set
  assert.equal(classify(rec({ groupBy: { stage: true } })).class, 'D');
  // an orderBy on the dimension, given in a variable: decided
  assert.equal(classify(rec({ groupBy: { stage: true }, orderBy: [{ stage: 'AscNullsFirst' }], orderByForRecords: [{ position: 'AscNullsFirst' }] })).class, 'B');
});

test('an order that leaves neighbours tied is not decided', () => {
  const doc = '{ opportunitiesGroupBy(groupBy:[{stage:true}], orderBy:[{aggregate:{totalCount:AscNullsFirst}}]) { groupByDimensionValues totalCount } }';
  const tied = [{ groupByDimensionValues: ['A'], totalCount: 3 }, { groupByDimensionValues: ['B'], totalCount: 3 }, { groupByDimensionValues: ['C'], totalCount: 4 }];
  assert.equal(classify({ case: 'made-up', request: { query: doc }, response: ok('opportunitiesGroupBy', tied) }).class, 'C');
  tied[1].totalCount = 2;
  tied.sort((a, b) => a.totalCount - b.totalCount);
  assert.equal(classify({ case: 'made-up', request: { query: doc }, response: ok('opportunitiesGroupBy', tied) }).class, 'B');
});

test('twin-cases.json is what the classifier makes of the recordings', () => {
  const root = path.join(ECK, 'contract', 'v2.59.3', 'group-by');
  const file = JSON.parse(fs.readFileSync(path.join(root, 'twin-cases.json'), 'utf8'));
  let n = 0;
  for (const row of file.rows) {
    const rec = JSON.parse(fs.readFileSync(path.join(root, row.part, `${row.case}.json`), 'utf8'));
    assert.equal(classify(rec).class, row.class, row.case);
    n += 1;
  }
  assert.equal(n, 790);
  // the 24 replays of the frontend's documents: groups as a set (or one group), records exact
  const fe = file.rows.filter((r) => r.part === 'frontend');
  assert.equal(fe.length, 24);
  assert.ok(fe.every((r) => r.class === 'B' || r.class === 'C'), JSON.stringify(fe.map((r) => [r.case, r.class])));
});
