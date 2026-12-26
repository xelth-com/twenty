import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { CONTRACT_DIR, ECK } from './lib.mjs';
import { roundVisits } from './screen-plan.mjs';
import { findings, isNamed, readKnown, readWalk } from './screens-known.mjs';

const json = (file) => JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, file), 'utf8'));
const refused = (op, why) => ({ op, kind: 'refused', message: `This part is not available on this server yet. (not served natively: ${why})` });
const state = (more) => ({ state: 'page', toasts: [], console: [], main: ['a text'], operations: [], ...more });
const walk = (...visits) => readWalk(visits.map((v) => JSON.stringify(v)).join('\n'));
const SENTENCE = 'This part is not available on this server yet.';
const known = readKnown('[[known]]\npackage = "WP-1"\nwhy = "x"\noperations = [\n    "A",\n]\n\n[[known]]\npackage = "decided"\nwhy = "x"\noperations = ["Quiet"]\nseen = ["nothing"]\n');
const open = (w) => findings('admin', w, known).filter((f) => !known.some((e) => isNamed(e, f))).map((f) => [f.at, f.seen, f.operation ?? f.text]);

test('a sentence of a refusal belongs to every operation refused on the screen, and each has to be named', () => {
  assert.deepEqual(open(walk({ id: 'one', states: [state({ toasts: [SENTENCE], operations: [refused('A', 'a')] })] })), []);
  assert.deepEqual(open(walk({ id: 'one', states: [state({ toasts: [SENTENCE], operations: [refused('A', 'a'), refused('B', 'b')] })] })), [['one', 'message', 'B']]);
});
test('a message with nothing refused, or with what is refused in silence, is not named', () => {
  assert.deepEqual(open(walk({ id: 'one', states: [state({ toasts: [SENTENCE], operations: [refused('Quiet', 'q')] })] })), [['one', 'message', SENTENCE]]);
  assert.deepEqual(open(walk({ id: 'one', states: [state({ operations: [refused('B', 'b')] })] })), []);
});
test('a console error is laid on a refused operation only when it repeats its reason', () => {
  const s = (text) => walk({ id: 'one', states: [state({ console: [text], operations: [refused('A', 'the reason of a')] })] });
  assert.deepEqual(open(s('useFindManyRecords error: not served natively: the reason of a')), []);
  assert.deepEqual(open(s('thrown: TypeError: x is undefined')), [['one', 'console', 'thrown: TypeError: x is undefined']]);
});
test('a loader without an end, an empty page and a page that was not walked count, a message of the page before does not', () => {
  assert.deepEqual(open(walk({ id: 'one', states: [state({ skeletons: 2 }), { ...state({ main: [] }), state: 'tab Two' }] }, { id: 'two', failed: 'no' })), [['one', 'loader', '2 places still being loaded'], ['one Two', 'empty', 'nothing is shown'], ['two', 'message', 'not walked: no']]);
  assert.deepEqual(open(walk({ id: 'one', states: [state({ toasts: [SENTENCE], operations: [refused('A', 'a')] })] }, { id: 'two', states: [state({ main: [SENTENCE] })] })), []);
  assert.deepEqual(open(walk({ id: 'one', states: [state({ toasts: [`${SENTENCE} (cut on the page)`], operations: [refused('A', 'a')] })] }, { id: 'two', states: [state({ main: [SENTENCE] })] })), []);
  assert.deepEqual(open(walk({ id: 'one', states: [state({ toasts: [SENTENCE], operations: [refused('A', 'a')] })] }, { id: 'two', full: true, states: [state({ main: [SENTENCE] })] })), [['two', 'message', SENTENCE]]);
});
test('the file names operations the frontend has and packages the decisions name', () => {
  const entries = readKnown(fs.readFileSync(path.join(ECK, 'compat', 'screens-known.toml'), 'utf8')); const names = new Set(json('frontend/operations.json').operations.map((o) => o.name));
  const records = /^(FindMany|FindOne|Aggregate)/; // made at run time for each object
  for (const e of entries) {
    assert.match(e.package, /^(WP-\d{3}|reference|decided)$/);
    for (const o of e.operations ?? []) assert.ok(names.has(o) || records.test(o), o);
  }
});
test('the round visits every route', () => {
  const { visits } = json('screens/plan.json'); const round = roundVisits(visits);
  assert.deepEqual(new Set(round.map((v) => v.route)), new Set(visits.map((v) => v.route))); assert.ok(round.length < visits.length * 0.7);
});
