// Adds (or refreshes) the column "by comparison" in the table of section 3 of docs/upstream/10-non-record-surface-observed.md (WP-061,
// part B.4): next to each operation's class (my reading) and the evidence computed from the corpus, what the comparison of the three
// callers found (caller-compare.mjs: same / differs / not comparable / not asked by every caller). Idempotent.
//
//   node eck/corpus/tools/doc10-by-comparison.mjs --compare eck/contract/v2.59.3/callers/compare.json
//        [--doc eck/docs/upstream/10-non-record-surface-observed.md]
import fs from 'node:fs';
import path from 'node:path';
import { ECK } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const compare = JSON.parse(fs.readFileSync(path.resolve(opt('compare', '')), 'utf8'));
const docFile = path.resolve(opt('doc', path.join(ECK, 'docs', 'upstream', '10-non-record-surface-observed.md')));
const byName = new Map();
for (const o of compare.non_record.operations) {
  const name = o.opKey.slice(o.opKey.indexOf(' ') + 1);
  const uniq = [...new Set(Object.entries(o.per_caller).filter(([l]) => l !== compare.totals.callers.find((c) => /rerun/.test(c))).flatMap(([, c]) => c.differing_paths.map((p) => p.path)))];
  const n = uniq.slice(0, 3).map((p) => `\`${p}\``).join(', ');
  const cell = o.verdict === 'same' ? 'same for all callers that asked it'
    : o.verdict === 'differs' ? `differs (${o.differs_class}): ${uniq.length} paths, e.g. ${n}`
    : o.verdict === 'not comparable' ? `not comparable (no request with the same identity at another caller); distinct answers ${o.distinct_answers_equal ? 'equal' : 'differ'}`
    : `${o.verdict} (${o.asked_by.join(', ')})`;
  byName.set(name, cell);
}
const lines = fs.readFileSync(docFile, 'utf8').split('\n');
const start = lines.findIndex((l) => l.startsWith('| operation | class | reading (mine) | evidence computed from the corpus |'));
if (start < 0) throw new Error('the table of section 3 was not found');
const COL = 'by comparison';
let i = start;
let rows = 0; let missing = [];
for (; i < lines.length && lines[i].startsWith('|'); i++) {
  const cells = lines[i].replace(/^\|\s?/, '').replace(/\s?\|$/, '').split(/ \| /);
  if (i === start + 1) { lines[i] = '|---|---|---|---|---|'; continue; }
  if (i === start) { if (cells.length === 5) cells.pop(); cells.push(COL); }
  else {
    if (cells.length === 5) cells.pop();
    const name = cells[0].trim();
    const v = byName.get(name);
    if (v === undefined) missing.push(name);
    cells.push(v ?? 'not in the compared sessions (01, 03)');
    rows++;
  }
  lines[i] = `| ${cells.join(' | ')} |`;
}
const NOTE = 'The last column, "by comparison" (added by WP-061; `eck/corpus/tools/doc10-by-comparison.mjs`), is what the comparison of the recorded sessions 01 and 03 of several callers found (`eck/docs/upstream/11-schema-and-callers.md`, `eck/contract/v2.59.3/callers/compare.json`): the answers of an operation are compared between callers of different roles; "only where the control differs too" marks a difference that also appears between two recordings of the same caller, so it is not about who asks.';
if (!lines.includes(NOTE)) lines.splice(start, 0, NOTE, '');
fs.writeFileSync(docFile, lines.join('\n'));
console.log(`${rows} rows; no comparison for: ${missing.join(', ') || '-'}`);
