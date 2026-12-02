// The oracle loop of WP-036 / WP-051: replays the record reads of the corpus against the reference (A) and against
// the gateway (B) and prints, per operation name: requests, equal, refused (unsupported), different, with the
// first differences as a path and both values, and the reasons of the refusals per operation.
//
//   node eck/corpus/tools/native-replay.mjs [--native-store <dir> --native-definitions <file>] [--unserved forward]
//        [--rec-dir <dir>] [--report <file.json>] [--max-diffs 20] [--port 3410]
//        [--set all|six] [--operations A,B,...] [--native-objects a,b,...]
//
// The set of operations: by default (`--set all`) EVERY record read of the corpus - each operation name on
// `/graphql` that is a find-many, a find-one or an aggregate (`FindMany*`, `FindOne*`, `Aggregate*`) or a combined
// find-many (`CombinedFindMany*`, always refused so far) - read from the corpus files, so a new recording needs no
// edit here. `--set six` is the six operations of WP-036; `--operations` names them.
//
// Without --native-store the gateway is the plain proxy and everything is equal (forwarded): the control.
// With it, every request is either answered by the gateway from its store, equal to the reference's, or
// refused by name (`eck_unsupported`); `different` is the only failure.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { ECK, HERE, CORPUS_DIR } from './lib.mjs';
import { unansweredLines } from './replay-report.mjs';

export const SIX_OPERATIONS = ['FindManyPeople', 'FindManyCompanies', 'FindOnePerson', 'FindOneCompany', 'AggregatePeople', 'AggregateCompanies'];
const READ_NAME = /^(FindMany|FindOne|Aggregate|CombinedFindMany)/;

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };

/** Every distinct operation name of a record read on /graphql in the corpus directory, in file order. */
export const recordReadOperations = (corpusDir) => {
  const names = new Set();
  for (const f of fs.readdirSync(corpusDir).filter((x) => x.endsWith('.jsonl')).sort()) {
    for (const line of fs.readFileSync(path.join(corpusDir, f), 'utf8').split('\n').filter(Boolean)) {
      const r = JSON.parse(line).request;
      const name = r?.body?.operationName;
      if (r?.path === '/graphql' && typeof name === 'string' && READ_NAME.test(name)) names.add(name);
    }
  }
  return [...names].sort();
};

const corpusDir = path.resolve(opt('corpus', CORPUS_DIR));
let operations = opt('operations', '');
if (!operations) {
  operations = (opt('set', 'all') === 'six' ? SIX_OPERATIONS : recordReadOperations(corpusDir)).join(',');
}
const passthrough = [];
for (let i = 0; i < args.length; i++) {
  if (['--operations', '--set', '--report'].includes(args[i])) { i++; continue; }
  passthrough.push(args[i]);
}
const reportFile = path.resolve(opt('report', path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'native-replay-')), 'report.json')));
const run = spawnSync(process.execPath, [path.join(HERE, 'replay.mjs'), '--operations', operations, '--only-path', '/graphql', '--report', reportFile, ...passthrough], { stdio: 'inherit' });

// The reasons of the refusals, per operation, from the report.
try {
  const report = JSON.parse(fs.readFileSync(reportFile, 'utf8'));
  const byOperation = new Map();
  for (const pair of report.pairs ?? []) {
    if (pair.outcome !== 'unsupported') continue;
    const op = pair.operation ?? '(none)';
    const reasons = byOperation.get(op) ?? new Map();
    reasons.set(pair.unsupported_reason, (reasons.get(pair.unsupported_reason) ?? 0) + 1);
    byOperation.set(op, reasons);
  }
  for (const line of unansweredLines(report)) console.log(line);
  if (byOperation.size) {
    console.log('\nrefusals per operation:');
    for (const [op, reasons] of [...byOperation].sort(([a], [b]) => a.localeCompare(b))) {
      for (const [reason, n] of [...reasons].sort((a, b) => b[1] - a[1])) console.log(`  ${op}\t${n}\t${reason}`);
    }
  }
} catch (e) {
  console.log(`(no refusal breakdown: ${e.message})`);
}
process.exit(run.status ?? 1);
