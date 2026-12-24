import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { manifestOf, place } from './round-manifest.mjs';

test('a report older than the round is named, a new one carries its hash and exit code', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'round-'));
  const file = (name, text, seconds) => { const f = path.join(dir, name); fs.writeFileSync(f, text); fs.utimesSync(f, seconds, seconds); return f; };
  const { manifest, stale } = manifestOf({
    binary: file('binary', 'abc123 ffee c0de\n', 100),
    started: file('start', '', 100),
    entries: [['old', file('old.json', '{}', 99)], ['new', file('new.json', '{}', 101), file('new.exit', '1\n', 101)]],
  });
  const at = manifest.reports.new.file;
  file('elsewhere.json', '{}', 200);
  file('other.json', '[]', 200);
  assert.deepEqual(place(manifest, ['other.json'], dir), ['old', 'new']);
  assert.deepEqual(place(manifest, ['other.json', 'elsewhere.json'], dir), []);
  assert.equal(manifest.reports.new.file, 'elsewhere.json');
  // two files with the content: the one of the report's own name
  manifest.reports.new.file = 'new.json';
  fs.mkdirSync(path.join(dir, 'round'));
  fs.writeFileSync(path.join(dir, 'round', 'new.json'), '{}');
  assert.deepEqual(place(manifest, ['elsewhere.json', 'round/new.json'], dir), []);
  fs.rmSync(dir, { recursive: true });
  assert.equal(manifest.reports.new.file, 'round/new.json');
  assert.deepEqual(stale, ['old']);
  assert.deepEqual([manifest.engine.commit, manifest.engine.binary_sha256, manifest.engine.sources_sha256, at], ['abc123', 'ffee', 'c0de', 'new.json']);
  assert.equal(manifest.reports.new.exit, 1);
  assert.equal(manifest.reports.new.sha256, '44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a');
});
