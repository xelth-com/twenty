// The full-selection texts are generated from the schema (WP-071 1a): regenerating v2.59.3's from its committed
// `schema/metadata.json` gives, byte for byte, the committed `schema/full-selection/`.
//   node --test eck/corpus/tools/full-selection.test.mjs
import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { ECK, HERE } from './lib.mjs';

const RELEASE = 'v2.59.3'; // pinned on purpose: this is the proof against the committed texts of that release

test(`the committed full-selection texts of ${RELEASE} are what the generator makes of its schema`, () => {
  const out = fs.mkdtempSync(path.join(os.tmpdir(), 'full-selection-'));
  try {
    const run = spawnSync(process.execPath, [path.join(HERE, 'full-selection.mjs'), '--release', RELEASE, '--out', out], { encoding: 'utf8' });
    assert.equal(run.status, 0, run.stderr);
    const committed = path.join(ECK, 'contract', RELEASE, 'schema', 'full-selection');
    const names = fs.readdirSync(committed).sort();
    assert.deepEqual(fs.readdirSync(out).sort(), names, 'the same files');
    assert.ok(names.length > 200, `${names.length} files`);
    for (const name of names) {
      assert.ok(fs.readFileSync(path.join(out, name)).equals(fs.readFileSync(path.join(committed, name))), `${name} differs`);
    }
  } finally {
    fs.rmSync(out, { recursive: true, force: true });
  }
});

test('a release that has no schema is refused, not guessed', () => {
  const run = spawnSync(process.execPath, [path.join(HERE, 'full-selection.mjs'), '--release', 'v0.0.0-none'], { encoding: 'utf8' });
  assert.notEqual(run.status, 0);
  assert.match(run.stderr, /ENOENT/);
});
