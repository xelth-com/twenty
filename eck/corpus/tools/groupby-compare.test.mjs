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

// ---- stage 1b: the comparator proves what it claims (items 2 to 5 of the specification; 1 and 6 are in groupby-twin.test.mjs) ----------

const two = (second) => ({ status: 200, body: { data: { opportunitiesGroupBy: board(), tasksGroupBy: second } } });
const taskGroups = () => [group('TODO', [node('t1', 1, 'TODO')]), group('DONE', [node('t2', 2, 'DONE'), node('t3', 3, 'DONE')])];

test('item 2: every root is compared, not only the first', () => {
  const second = taskGroups();
  assert.equal(compare(two(taskGroups()), two(second), B).outcome, 'equal');
  second[1].totalCount = 99;
  const r = compare(two(taskGroups()), two(second), C);
  assert.equal(r.outcome, 'different');
  assert.ok(r.differences.some((d) => d.includes('tasksGroupBy') && d.includes('totalCount')), r.differences.join('\n'));
  // a root that is not a list is compared too, and so is a key outside `data`
  const withOther = (v) => ({ status: 200, body: { data: { opportunitiesGroupBy: board(), other: v } } });
  assert.equal(compare(withOther({ a: 1 }), withOther({ a: 2 }), C).outcome, 'different');
  const ext = (v) => ({ status: 200, body: { data: { opportunitiesGroupBy: board() }, extensions: { v } } });
  assert.equal(compare(ext(1), ext(2), C).outcome, 'different');
  // the key sets of `data` must be equal
  const renamed = { status: 200, body: { data: { opportunitiesGroupBy: board(), tasksGroupBy2: taskGroups() } } };
  assert.equal(compare(two(taskGroups()), renamed, C).outcome, 'different');
  assert.equal(compare(two(taskGroups()), { status: 200, body: { data: { opportunitiesGroupBy: board() } } }, C).outcome, 'different');
});

test('item 2: the classifier reads every root (the weakest class wins)', () => {
  const doc = '{ a: opportunitiesGroupBy(groupBy:[{stage:true}], orderBy:[{stage:AscNullsFirst}]) { groupByDimensionValues totalCount } b: tasksGroupBy(groupBy:[{status:true}]) { groupByDimensionValues totalCount } }';
  const response = { status: 200, body: { data: { a: [{ groupByDimensionValues: ['A'], totalCount: 1 }, { groupByDimensionValues: ['B'], totalCount: 2 }], b: [{ groupByDimensionValues: ['X'], totalCount: 1 }, { groupByDimensionValues: ['Y'], totalCount: 1 }] } } };
  const how = classify({ case: 'made-up', request: { query: doc }, response });
  assert.equal(how.class, 'C');
  assert.equal(how.roots.a.groupsOrdered, true);
  assert.equal(how.roots.b.groupsOrdered, false);
  // the second root's groups are a set, the first's are in order
  const swapped = structuredClone(response);
  swapped.body.data.b.reverse();
  assert.equal(compare(response, swapped, how).outcome, 'equal');
  const swappedFirst = structuredClone(response);
  swappedFirst.body.data.a.reverse();
  assert.equal(compare(response, swappedFirst, how).outcome, 'different');
});

const refusal = (over = {}) => ({ status: 200, body: { errors: [{ message: 'not served natively: group-by (dimension)', extensions: { code: 'eck_unsupported' } }], data: null, ...over } });

test('item 3: a refusal is a refusal only in its full envelope', () => {
  assert.equal(compare(ok('x', board()), refusal(), C).outcome, 'refused');
  const wrong = [
    ['HTTP 500', { ...refusal(), status: 500 }],
    ['partial data', refusal({ data: { x: board() } })],
    ['data absent', { status: 200, body: { errors: refusal().body.errors } }],
    ['a second error', refusal({ errors: [...refusal().body.errors, { message: 'another', extensions: { code: 'X' } }] })],
    ['an empty reason', refusal({ errors: [{ message: '  ', extensions: { code: 'eck_unsupported' } }] })],
    ['no message', refusal({ errors: [{ extensions: { code: 'eck_unsupported' } }] })],
    ['an extra top-level key', refusal({ extensions: { a: 1 } })],
  ];
  for (const [what, ours] of wrong) {
    const r = compare(ok('x', board()), ours, C);
    assert.equal(r.outcome, 'different', `${what}: ${r.outcome}`);
  }
});

const ORDERED_DOC = '{ opportunitiesGroupBy(groupBy:[{stage:true}], orderBy:[{aggregate:{totalCount:AscNullsFirst}}]) { groupByDimensionValues totalCount edges { cursor node { id position } } pageInfo { startCursor endCursor } } }';
const recFor = (doc, groups) => ({ case: 'made-up', request: { query: doc }, response: ok('opportunitiesGroupBy', groups) });
const ORDER_RECORDS_DOC = '{ opportunitiesGroupBy(groupBy:[{stage:true}], orderBy:[{stage:AscNullsFirst}], orderByForRecords:[{position:AscNullsFirst}]) { groupByDimensionValues totalCount edges { cursor node { id position } } pageInfo { startCursor endCursor } } }';

test('item 4: groups: only the members of a tied run are a set', () => {
  const expected = [
    group('A', [node('a', 1, 'A'), node('a2', 2, 'A'), node('a3', 3, 'A')], { totalCount: 3 }),
    group('B', [node('b', 1, 'B'), node('b2', 2, 'B'), node('b3', 3, 'B')], { totalCount: 3 }),
    group('C', [node('c', 1, 'C'), node('c2', 2, 'C'), node('c3', 3, 'C'), node('c4', 4, 'C')], { totalCount: 4 }),
  ];
  const rec = recFor(ORDERED_DOC, expected);
  const how = classify(rec);
  assert.deepEqual(how.groupTies, [true, false]);
  // two tied peers swapped: equal
  assert.equal(compare(rec.response, ok('opportunitiesGroupBy', [expected[1], expected[0], expected[2]]), how).outcome, 'equal');
  // a group moved across a strict boundary: different
  const r = compare(rec.response, ok('opportunitiesGroupBy', [expected[0], expected[2], expected[1]]), how);
  assert.equal(r.outcome, 'different', r.differences.join('\n'));
});

test('item 4: records: a tied run is a set, every other position is kept, and one tied group does not unorder the others', () => {
  const groups = () => [
    group('A', [node('a1', 1, 'A'), node('a2', 1, 'A'), node('a3', 2, 'A')]),
    group('B', [node('b1', 1, 'B'), node('b2', 2, 'B'), node('b3', 3, 'B')]),
  ];
  const rec = recFor(ORDER_RECORDS_DOC, groups());
  const how = classify(rec);
  assert.equal(how.class, 'D');
  assert.deepEqual(how.recordTies, [[true, false], [false, false]]);
  const swapTied = groups();
  [swapTied[0].edges[0], swapTied[0].edges[1]] = [swapTied[0].edges[1], swapTied[0].edges[0]];
  swapTied[0].pageInfo.startCursor = swapTied[0].edges[0].cursor;
  assert.equal(compare(rec.response, ok('opportunitiesGroupBy', swapTied), how).outcome, 'equal');
  // a record moved across the strict boundary of the run
  const across = groups();
  [across[0].edges[1], across[0].edges[2]] = [across[0].edges[2], across[0].edges[1]];
  across[0].pageInfo.endCursor = across[0].edges[2].cursor;
  const r1 = compare(rec.response, ok('opportunitiesGroupBy', across), how);
  assert.equal(r1.outcome, 'different', r1.differences.join('\n'));
  // the fully ordered group reversed
  const reversed = groups();
  reversed[1].edges.reverse();
  reversed[1].pageInfo.startCursor = reversed[1].edges[0].cursor;
  reversed[1].pageInfo.endCursor = reversed[1].edges[2].cursor;
  const r2 = compare(rec.response, ok('opportunitiesGroupBy', reversed), how);
  assert.equal(r2.outcome, 'different', r2.differences.join('\n'));
});

test('item 5: the cursors of a page are the cursors of its first and last edges, also when the records are a set', () => {
  const page = () => group('A', [node('a', 1, 'A'), node('b', 1, 'A'), node('c', 1, 'A')]);
  const rec = recFor('{ opportunitiesGroupBy(groupBy:[{stage:true}]) { groupByDimensionValues edges { cursor node { id position } } pageInfo { startCursor endCursor } } }', [page()]);
  const how = classify(rec);
  assert.equal(how.class, 'D');
  // a permutation whose cursors follow its own order: equal
  const permuted = page();
  permuted.edges = [permuted.edges[2], permuted.edges[0], permuted.edges[1]];
  permuted.pageInfo.startCursor = permuted.edges[0].cursor;
  permuted.pageInfo.endCursor = permuted.edges[2].cursor;
  assert.equal(compare(rec.response, ok('opportunitiesGroupBy', [permuted]), how).outcome, 'equal');
  // the same permutation whose cursors are a middle edge's: different
  for (const [start, end] of [[1, 1], [0, 1], [1, 2]]) {
    const bad = structuredClone(permuted);
    bad.pageInfo.startCursor = bad.edges[start].cursor;
    bad.pageInfo.endCursor = bad.edges[end].cursor;
    const r = compare(rec.response, ok('opportunitiesGroupBy', [bad]), how);
    assert.equal(r.outcome, 'different', `${start},${end}: ${r.differences.join('\n')}`);
  }
  // a cursor that is not on the page
  const off = structuredClone(permuted);
  off.pageInfo.endCursor = 'not-a-cursor-of-the-page';
  assert.equal(compare(rec.response, ok('opportunitiesGroupBy', [off]), how).outcome, 'different');
});

test('a REST refusal is HTTP 404 in the gateway body, a GraphQL refusal is HTTP 200: nothing else is a refusal', () => {
  const rest = { status: 400, body: { statusCode: 400, error: 'BadRequestException', messages: ['x'] } };
  const withStatus = (status, over = {}) => ({ ...refusal(over), status });
  // the exact REST envelope: refused
  const r = compare(rest, withStatus(404), { class: 'A', rest: true });
  assert.equal(r.outcome, 'refused');
  assert.match(r.reason, /group-by/);
  // a REST refusal with 200, with a second error, with another message shape or with more keys: different
  const wrong = [
    ['REST with 200', withStatus(200)],
    ['REST with a second error', withStatus(404, { errors: [...refusal().body.errors, { message: 'another', extensions: { code: 'X' } }] })],
    ['REST with an extra key in the error', withStatus(404, { errors: [{ message: 'not served natively: x', extensions: { code: 'eck_unsupported' }, path: ['a'] }] })],
    ['REST with an extra key in extensions', withStatus(404, { errors: [{ message: 'not served natively: x', extensions: { code: 'eck_unsupported', more: 1 } }] })],
    ['REST with another message', withStatus(404, { errors: [{ message: 'nope', extensions: { code: 'eck_unsupported' } }] })],
    ['REST with data', withStatus(404, { data: {} })],
    ['REST with a 500', withStatus(500)],
  ];
  for (const [what, ours] of wrong) assert.equal(compare(rest, ours, { class: 'A', rest: true }).outcome, 'different', what);
  // a GraphQL refusal with 404: different; with 200: refused
  assert.equal(compare(ok('x', board()), withStatus(404), C).outcome, 'different');
  assert.equal(compare(ok('x', board()), withStatus(200), C).outcome, 'refused');
});
