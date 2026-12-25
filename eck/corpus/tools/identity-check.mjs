// Checks what WP-077a leaves behind; reads files only.
//
//   node eck/corpus/tools/identity-check.mjs --recordings <dir> [--against <dir of a second run>] [--doc <document>]
//
// Two runs must be the same byte for byte (ids, times and secrets are already names and marks in a recording). Every case a rule of the document
// cites must exist, and every numbered rule must cite one. No recording may hold a secret-shaped string or an address outside the seeded domains.
import fs from 'node:fs';
import path from 'node:path';

const args = process.argv.slice(2);
const opt = (n) => { const i = args.indexOf(`--${n}`); return i < 0 ? undefined : args[i + 1]; };
const dir = opt('recordings');
if (!dir) throw new Error('usage: identity-check.mjs --recordings <dir> [--against <dir>] [--doc <document>]');
let bad = 0;
const fail = (line) => { bad += 1; console.log(`  ${line}`); };
const files = fs.readdirSync(dir).filter((f) => f.endsWith('.json') && f !== 'documents.json').sort();
const phases = new Map(files.map((f) => [f.slice(0, -5), JSON.parse(fs.readFileSync(path.join(dir, f), 'utf8'))]));
const count = [...phases.values()].reduce((n, p) => n + p.cases.length, 0);

if (opt('against')) {
  const other = fs.readdirSync(opt('against')).filter((f) => f.endsWith('.json') && f !== 'documents.json');
  let same = 0;
  for (const f of new Set([...files, ...other])) {
    const [a, b] = [dir, opt('against')].map((d) => (fs.existsSync(path.join(d, f)) ? fs.readFileSync(path.join(d, f), 'utf8') : ''));
    if (a === b) { same += 1; continue; }
    const cases = (t) => new Map((t ? JSON.parse(t).cases : []).map((c) => [c.case, c]));
    const [x, y] = [cases(a), cases(b)];
    for (const id of new Set([...x.keys(), ...y.keys()])) {
      const parts = [...new Set([...Object.keys(x.get(id) ?? {}), ...Object.keys(y.get(id) ?? {})])].filter((k) => JSON.stringify(x.get(id)?.[k]) !== JSON.stringify(y.get(id)?.[k]));
      if (parts.length) fail(`${f.slice(0, -5)}/${id}: ${!x.has(id) || !y.has(id) ? 'in one run only' : `another ${parts.join(', ')}`}`);
    }
  }
  console.log(`two runs: ${same} of ${files.length} files the same byte for byte`);
}

const SECRET = { 'JWT': /eyJ[\w-]{5,}/, 'session cookie': /sess_[\w-]{8,}/, 'bearer': /Bearer\s+[\w-]{16,}/, '64 hex characters': /\b[0-9a-f]{64}\b/, 'bcrypt hash': /\$2[aby]\$\d\d\$[./A-Za-z0-9]{20,}/ };
const SEEDED = /@(example\.com|apple\.dev|yourdomain\.com|twenty\.com)$/i;
for (const [phase, p] of phases) {
  const text = JSON.stringify(p);
  for (const [kind, re] of Object.entries(SECRET)) if (re.test(text)) fail(`${phase}: a string shaped like a ${kind}`);
  const strangers = [...new Set(text.match(/[\w.+-]+(?:@|%40)[\w-]+(?:\.[\w-]+)+/g) ?? [])].filter((a) => !SEEDED.test(a.replace('%40', '@')));
  if (strangers.length) fail(`${phase}: ${strangers.length} addresses outside the seeded domains`);
}
console.log(`${phases.size} recordings, ${count} cases looked through for secrets and addresses`);

if (opt('doc')) {
  const has = (phase, id) => phases.get(phase)?.cases.some((c) => c.case === id);
  const cited = new Set();
  const cite = (text) => {
    let n = 0; let phase;
    for (const [, inside] of text.matchAll(/`([^`]+)`/g)) {
      const m = /^([a-z-]+)\/([a-z0-9-]+)$/.exec(inside);
      if (m && phases.has(m[1])) { phase = m[1]; if (has(phase, m[2])) { n += 1; cited.add(inside); } else fail(`cited and not recorded: ${inside}`); }
      else if (phase && /^[a-z0-9-]+$/.test(inside)) { if (has(phase, inside)) { n += 1; cited.add(`${phase}/${inside}`); } else fail(`cited and not recorded: ${phase}/${inside}`); }
    }
    return n;
  };
  const doc = fs.readFileSync(opt('doc'), 'utf8').split(/^## 9\. /m)[0];
  const rules = [...doc.matchAll(/^(\d+)\. ([\s\S]*?)(?=^\d+\. |^#|(?![\s\S]))/gm)];
  // A rule cites in parentheses or in the last column of its table.
  for (const [, number, text] of rules) {
    const places = [...text.matchAll(/\((?=[^)]*`[a-z-]+\/)[^)]*\)|\| (`[^|]*) \|$/gm)].map((m) => m[1] ?? m[0]);
    if (!places.reduce((n, t) => n + cite(t), 0)) fail(`rule ${number} cites no recording`);
  }
  console.log(`${rules.length} rules, ${cited.size} different cases cited`);
}
console.log(bad ? `${bad} findings` : 'OK');
process.exitCode = bad ? 1 : 0;
