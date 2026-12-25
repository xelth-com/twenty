#!/usr/bin/env node
// Writes eck/compat/capabilities.toml from the reports of the release's round (contract/<release>/round), one section per object and
// kind of record operation. Nothing in it is written by hand.
//
//   node eck/corpus/tools/capabilities.mjs [--check]
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { CONTRACT_DIR, CONTRACT_VERSION } from './lib.mjs';

const eck = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const read = (file) => JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, file), 'utf8'));
const objects = read('viewer-scope.json').objects;
const upper = (s) => s[0].toUpperCase() + s.slice(1);

const READS = ['find_many', 'find_one', 'aggregate', 'group_by'];
const WRITES = ['create_one', 'create_many', 'update_one', 'update_many', 'delete_one', 'delete_many', 'restore_one', 'restore_many', 'destroy_one', 'destroy_many'];
const OUTCOMES = { equal: 'equal', 'equal-but-by-design': 'designed', 'refused-by-name': 'refused', refused: 'refused' };

const seen = new Map();
const count = (object, kind, source, outcome) => {
  const key = `${object}.${kind}`;
  if (!seen.has(key)) seen.set(key, new Map());
  const sources = seen.get(key);
  if (!sources.has(source)) sources.set(source, { equal: 0, designed: 0, refused: 0, other: 0 });
  sources.get(source)[OUTCOMES[outcome] ?? 'other'] += 1;
};

// the operations of the frontend, by the names it gives them; one that reads several objects at once is told apart by none
const unassigned = {};
for (const result of read('round/records-report.json').results) {
  const found = objects.flatMap((o) => [
    [`FindMany${upper(o.plural)}`, o.name, 'find_many'], [`FindOne${upper(o.name)}`, o.name, 'find_one'],
    [`Aggregate${upper(o.plural)}`, o.name, 'aggregate'], [`${upper(o.plural)}GroupByAggregates`, o.name, 'group_by'],
    [`${upper(o.plural)}GroupByRecords`, o.name, 'group_by'],
  ]).find(([name]) => name === result.name);
  if (found) count(found[1], found[2], 'record replay', result.kind);
  else unassigned[result.name] = (unassigned[result.name] ?? 0) + 1;
}
for (const result of read('round/gb-all.json').results) {
  for (const plural of result.objects ?? []) {
    const object = objects.find((o) => o.plural === plural);
    if (!object) throw new Error(`group-by case of no known object: ${plural}`);
    count(object.name, 'group_by', 'group-by twin', result.outcome);
  }
}
for (const [file, source] of [['writes-main', 'write twin'], ['writes-recorded', 'recorded writes']]) {
  for (const result of read(`round/${file}.json`).results) count(result.object, result.kind.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`), source, result.outcome);
  const differing = read(`round/${file}.json`).readbacks.filter((r) => r.outcome === 'different');
  if (differing.length) throw new Error(`${file}: ${differing.length} read-backs differ: which kind of write to blame is not in the report`);
}

const section = (object, kind) => {
  const sources = seen.get(`${object.name}.${kind}`);
  if (object.verdict === 'viewer-scoped') return ['off', 'its records depend on who asks: every request that reaches it is refused by name'];
  if (object.verdict === 'neither reads it' || object.verdict === 'key refused') return ['off', 'the importing key may not read it: it is not in the store and never served'];
  if (!sources) return ['off', READS.includes(kind) ? 'served by the same rules; no case of the round asks for it' : 'performed by the same rules; no write of the round was sent to it'];
  const all = [...sources.values()];
  const good = all.reduce((n, s) => n + s.equal + s.designed, 0);
  const bad = all.reduce((n, s) => n + s.other, 0);
  const text = [...sources].map(([source, s]) => `${source}: ${s.equal} equal${s.designed ? `, ${s.designed} equal but for a difference by design` : ''}, ${s.refused} refused by name, ${s.other} different`).join('; ');
  return [good > 0 && bad === 0 ? 'on' : 'off', text];
};

const engine = read('round.json').engine;
const lines = [
  `# What the record engine was shown to answer, per object and kind of operation, at Twenty ${CONTRACT_VERSION} (ARCHITECTURE D5).`,
  '# Written by corpus/tools/capabilities.mjs from the reports of the round; do not edit. Read by nothing: what is served is decided by the',
  '# import mark and the code, and `eck-crm surface` lists it by method.',
  '#',
  '# `on`: at least one case was answered natively and equal to the reference, every other was equal or refused by name, none was different.',
  '# `off`: nothing of the round shows it, or it is never served; `evidence` says which.',
  `# The round: contract/${CONTRACT_VERSION}/round.json, engine ${engine.commit}. A case that reads several objects is counted for each of them.`,
  `# Operations of the record replay that name no one object: ${Object.entries(unassigned).map(([name, n]) => `${name} ${n}`).join(', ')}.`,
  '# To-many relations inside a record have no section: no report of the round counts them apart.',
];
for (const object of [...objects].sort((a, b) => (a.name < b.name ? -1 : 1))) {
  const kinds = WRITES.some((kind) => seen.has(`${object.name}.${kind}`)) ? [...READS, ...WRITES] : READS;
  for (const kind of kinds) {
    const [state, evidence] = section(object, kind);
    lines.push('', `[${object.name}.${kind}]`, `state = "${state}"`, `evidence = ${JSON.stringify(evidence)}`);
  }
}
const known = new Set(objects.map((o) => o.name));
for (const key of seen.keys()) if (!known.has(key.split('.')[0])) throw new Error(`a result of no known object: ${key}`);

const target = path.join(eck, 'compat/capabilities.toml');
const text = lines.join('\n') + '\n';
if (process.argv.includes('--check')) {
  if (!fs.existsSync(target) || fs.readFileSync(target, 'utf8') !== text) { console.error('compat/capabilities.toml is not what this script writes'); process.exit(1); }
  console.log('compat/capabilities.toml is up to date');
} else {
  fs.writeFileSync(target, text);
  const states = lines.filter((l) => l.startsWith('state')).map((l) => l.includes('"on"'));
  console.log(`wrote ${target}: ${states.length} sections, ${states.filter(Boolean).length} on`);
}
