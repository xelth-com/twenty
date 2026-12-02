// What the recorded sessions wrote to the reference (WP-061, part B.2): every GraphQL mutation in the given recordings, by operation
// name, per recording. Offline. A session script that changes data would show here; the sign-in mutations, the analytics sink and
// the live-update registrations are listed too (they are writes of a kind: a session, an analytics row, a watched query).
//
//   node eck/corpus/tools/caller-writes.mjs --set <label>=<dir> [--set ...] [--sessions 01-navigation,03-record-pages] [--out <json>]
import fs from 'node:fs';
import path from 'node:path';

import { CONTRACT_VERSION } from './lib.mjs';
const args = process.argv.slice(2);
const all = (name) => args.flatMap((a, i) => (a === `--${name}` ? [args[i + 1]] : []));
const one = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const sets = all('set').map((s) => { const i = s.indexOf('='); return { label: s.slice(0, i), dir: path.resolve(s.slice(i + 1)) }; });
const SESSIONS = one('sessions', '01-navigation,03-record-pages').split(',');
const rows = [];
for (const { label, dir } of sets) {
  for (const s of SESSIONS) {
    const file = path.join(dir, `${s}.jsonl`);
    if (!fs.existsSync(file)) continue;
    const ops = {};
    let requests = 0;
    for (const line of fs.readFileSync(file, 'utf8').split('\n').filter(Boolean)) {
      requests++;
      const b = JSON.parse(line).request.body;
      if (!b || typeof b.query !== 'string' || !/^\s*mutation\b/.test(b.query.replace(/#[^\n]*/g, ''))) continue;
      const name = b.operationName || '(anonymous)';
      ops[name] = (ops[name] ?? 0) + 1;
    }
    rows.push({ caller: label, session: s, requests, mutations: Object.values(ops).reduce((x, y) => x + y, 0), by_operation: Object.fromEntries(Object.entries(ops).sort()) });
  }
}
const target = one('out', '');
if (target) fs.writeFileSync(path.resolve(target), `${JSON.stringify({ reference: `Twenty ${CONTRACT_VERSION}`, recordings: rows }, null, 1)}\n`);
for (const r of rows) console.log(`${r.caller}\t${r.session}\t${r.requests} requests\t${r.mutations} mutations\t${JSON.stringify(r.by_operation)}`);
