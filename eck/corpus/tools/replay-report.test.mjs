// Tests of the UNANSWERED lines of a replay (WP-071 1a), on a made-up crm-difftest report:
//   node --test eck/corpus/tools/replay-report.test.mjs
import test from 'node:test';
import assert from 'node:assert/strict';
import { unansweredLines, unansweredOf } from './replay-report.mjs';

const report = {
  summary: { replayed: 10, equal: 7, key_order: 0, unsupported: 1, different: 0, errors: 0, unanswered: 2 },
  operations: { FindManyPeople: { requests: 6, equal: 4, unanswered: 2 }, FindOneCompany: { requests: 4, equal: 3, unsupported: 1, unanswered: 0 } },
};

test('the unanswered are in the replayed count and not in the equal one', () => {
  assert.deepEqual(unansweredOf(report), { replayed: 10, equal: 7, unanswered: 2 });
  assert.equal(7 + 1 + 2, 10);
});

test('the lines say how many and which operations', () => {
  assert.deepEqual(unansweredLines(report), [
    'UNANSWERED 2 of 10 replayed (each sent up to three times; counted in the denominator, never equal)',
    '  FindManyPeople\t2 of 6',
  ]);
});

test('a report of an older difftest without the count reads as none', () => {
  assert.deepEqual(unansweredLines({ summary: { replayed: 4, equal: 4 } }), ['UNANSWERED 0 of 4 replayed (each sent up to three times; counted in the denominator, never equal)']);
});
