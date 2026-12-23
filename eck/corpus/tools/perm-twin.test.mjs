// Tests of the verdict of the twin per caller, on made-up answers and on two recordings of the reference.
//   node --test eck/corpus/tools/perm-twin.test.mjs
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { ECK } from './lib.mjs';
import { classOf, verdictOf, exitCodeOf } from './perm-twin-lib.mjs';

const TWIN = fileURLToPath(new URL('./perm-twin.mjs', import.meta.url));
const CASE = 'X.noteTarget-rocket.write.create-pointing-at-forbidden';
const recorded = (caller) => JSON.parse(fs.readFileSync(path.join(ECK, 'contract/v2.74.0/permissions/A-relations', `${CASE}.${caller}.json`), 'utf8'));
const answer = (body, query = 'mutation { createNote(data: {}) { id } }') => ({ request: { query }, response: { body } });
const refusal = (message, extensions) => answer({ data: { createNote: null }, errors: [{ message, extensions }] });
const done = answer({ data: { createNote: { id: 'a' } } });
const missing = refusal('Record not found', { code: 'NOT_FOUND', subCode: 'RECORD_NOT_FOUND' });
const denied = refusal('Entity performing the request does not have permission', { code: 'FORBIDDEN', subCode: 'PERMISSION_DENIED' });

test('a write the reference refused and ours answered is different, whatever the stage of the error', () => {
  assert.equal(verdictOf(recorded('admin'), recorded('demo')), 'different');
  assert.equal(verdictOf(done, denied), 'different');
  assert.equal(verdictOf(done, missing), 'different');
});

test('a rule over records is a refusal: only the same entry is equal', () => {
  assert.equal(classOf(recorded('demo')), 'refused');
  assert.equal(verdictOf(recorded('demo'), recorded('demo')), 'equal');
  assert.equal(verdictOf(missing, recorded('demo')), 'different');
});

test('past permission on both sides the text of a later error is counted apart', () => {
  const other = refusal('null value in column "role" of relation "callParticipant" violates not-null constraint', { code: 'BAD_USER_INPUT' });
  assert.equal(verdictOf(missing, other), 'equalClass');
  assert.equal(verdictOf(missing, missing), 'equal');
  assert.equal(verdictOf(done, done), 'equal');
  const read = '{ note(filter: {}) { id } }';
  assert.equal(verdictOf(answer({ data: { note: {} } }, read), answer(missing.response.body, read)), 'equalClass');
});

test('a write ours refuses and the reference does is counted by its class', () => {
  assert.equal(verdictOf(denied, done), 'different');
  assert.equal(verdictOf(missing, done), 'equalClass');
});

test('the tool exits 1 on a difference and on a recorded case nobody asked', () => {
  assert.equal(exitCodeOf({ different: 0, missing: 0, notAsked: 0, equalClass: 3 }), 0);
  const run = (ours) => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'perm-twin-'));
    fs.mkdirSync(path.join(dir, 'A-relations'));
    fs.writeFileSync(path.join(dir, 'A-relations', `${CASE}.demo.json`), JSON.stringify(ours));
    const result = spawnSync(process.execPath, [TWIN, '--ours', dir], { encoding: 'utf8', env: { ...process.env, ECK_CONTRACT_VERSION: 'v2.74.0' } });
    fs.rmSync(dir, { recursive: true });
    return result;
  };
  const wrong = run({ ...recorded('admin'), caller: 'demo (Object-restricted)' });
  assert.equal(wrong.status, 1, wrong.stderr);
  assert.match(wrong.stdout, /different: 1/);
  const short = run(recorded('demo'));
  assert.equal(short.status, 1);
  assert.match(short.stdout, /"notAsked": 4167/);
  assert.match(short.stdout, /different: 0/);
});
