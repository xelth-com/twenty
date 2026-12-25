// Checks what WP-077a leaves behind; reads files only.
//
//   node eck/corpus/tools/identity-check.mjs --recordings <dir> [--against <dir of a second run> [--earlier]] [--doc <document>]
//
// Two runs must hold the same (ids, times and secrets are already names and marks in a recording); the order of an object's keys is not compared,
// the server reads the relations of an event in no fixed order. `--earlier`: the second run was written before the tool's last corrections; those that
// can be made on a finished recording are made on both sides first. Every case a rule of the document cites must exist, and every numbered rule must
// cite one. No recording may hold a secret-shaped string or an address outside the seeded domains.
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

const inOrder = (v) => (Array.isArray(v) ? v.map(inOrder) : v && typeof v === 'object' ? Object.fromEntries(Object.keys(v).sort().map((k) => [k, inOrder(v[k])])) : v);
// Two streams told the same are recorded under one label, unless the order of the keys differed.
const streams = (c) => (c.stream ? { ...c, stream: Object.fromEntries(Object.entries(c.stream).flatMap(([label, f]) => label.split(' and ').map((l) => [l, f]))) } : c);
const CUT = /\.(loginToken|rowLevelRecordsPermissions|canReadSomeRecords)$/;
const canonical = (v, key = '') => {
  if (typeof v === 'string') return v.replace(/^(Expires=)(?!<|Thu, 01 Jan 1970).+$/, '$1<a time>').replace(/^(Expires=)<.+$/, '$1<a time>').replace(/^<now \+ (6|7|8|9|1[0-5]) minutes>$/, '<now + 15 minutes>').replace(/^<now \+ (3[1-9]|[45]\d|60) minutes>$/, '<now + 60 minutes>')
    .replace(/[\w.+-]+@(?!(?:example\.com|apple\.dev|yourdomain\.com|twenty\.com)\b)([\w-]+(?:\.[\w-]+)+)/gi, '<somebody>@$1');
  if (Array.isArray(v)) return v.map((x) => canonical(x));
  if (!v || typeof v !== 'object') return v;
  const out = Object.fromEntries(Object.entries(v).map(([k, x]) => [k, canonical(x, k)]));
  if (key === 'set' && Object.keys(out).length > 1) delete out.updatedAt;
  for (const k of ['inserted', 'updated', 'deleted', 'findWorkspaceInvitations']) if (Array.isArray(out[k])) out[k] = sorted(out[k]);
  return out;
};
const sorted = (list) => [...list].sort((a, b) => (unnumbered(a) < unnumbered(b) ? -1 : 1));
const unnumbered = (x) => JSON.stringify(x).replace(/<new id \d+>/g, '<new id>');
const corrected = (c) => {
  const x = canonical(c);
  if (x.reads) for (const [k, d] of Object.entries(x.reads)) if (Array.isArray(d)) x.reads[k] = sorted(d.filter((y) => !CUT.test(y.at)));
  const numbers = new Map();
  return JSON.parse(JSON.stringify(x).replace(/<new id \d+>/g, (m) => { if (!numbers.has(m)) numbers.set(m, `<new id ${numbers.size + 1}>`); return numbers.get(m); }));
};

if (opt('against')) {
  const total = { both: 0, equal: 0, one: 0 };
  const other = fs.readdirSync(opt('against')).filter((f) => f.endsWith('.json') && f !== 'documents.json');
  let same = 0;
  for (const f of new Set([...files, ...other])) {
    const [a, b] = [dir, opt('against')].map((d) => (fs.existsSync(path.join(d, f)) ? fs.readFileSync(path.join(d, f), 'utf8') : ''));
    const before = bad;
    const cases = (t) => new Map((t ? JSON.parse(t).cases : []).map((c) => [c.case, inOrder(streams(args.includes('--earlier') ? corrected(c) : c))]));
    const [x, y] = [cases(a), cases(b)];
    for (const id of new Set([...x.keys(), ...y.keys()])) {
      const parts = [...new Set([...Object.keys(x.get(id) ?? {}), ...Object.keys(y.get(id) ?? {})])].filter((k) => JSON.stringify(x.get(id)?.[k]) !== JSON.stringify(y.get(id)?.[k]));
      if (!x.has(id) || !y.has(id)) total.one += 1; else { total.both += 1; if (!parts.length) total.equal += 1; }
      if (parts.length) fail(`${f.slice(0, -5)}/${id}: ${!x.has(id) || !y.has(id) ? 'in one run only' : `another ${parts.join(', ')}`}`);
    }
    if (bad === before) same += 1;
  }
  console.log(`two runs: ${same} of ${files.length} files the same; ${total.both} cases in both, ${total.equal} equal, ${total.both - total.equal} different, ${total.one} in one run only`);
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
