// A pattern search for credentials over the files WP-061 commits. Offline; prints counts and file paths, NEVER a matched value.
//
//   node eck/corpus/tools/credential-scan.mjs --key-file <api key file> [--reviewed <list>] <path> [<path> ...]      (a path is a file or a directory)
//
// Looks for: JWT-shaped strings (`eyJ...`), `Bearer <token>`, an `authorization` / `cookie` / `set-cookie` header or JSON key,
// `twenty-session=`, the API key's value (compared inside the script; the key is read from its file and never printed), and a JSON
// key named like a secret (password, secret, token, api key, authorization) whose value is a non-empty string that is not one of the
// redaction marks (`[redacted]`, `<redacted>`, `<redacted:jwt>`, `<token: 64 hex>`, `<passwordHash: bcrypt $2b$10$>`). A key that merely
// names a field of the schema is not a hit by itself: the value counts. Exit code 1 if anything is found.
// `--reviewed` (`eck/corpus/round/credential-scan-reviewed.tsv`): findings a person has read and found harmless, each bound to the SHA-256
// of the file, the pattern and the number of occurrences, so any change of the file makes it a hit again. The key's value and a JWT never pass.
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

const args = process.argv.slice(2);
const kf = args.indexOf('--key-file');
const keyFile = kf >= 0 ? args[kf + 1] : '';
const rv = args.indexOf('--reviewed');
const paths = args.filter((a, i) => !(a === '--key-file' || i === kf + 1 || (rv >= 0 && (i === rv || i === rv + 1))));
if (!keyFile || !paths.length) throw new Error('usage: credential-scan.mjs --key-file <file> <path>...');
const KEY = fs.readFileSync(keyFile, 'utf8').trim();
const files = [];
const walk = (p) => { const st = fs.statSync(p); if (st.isDirectory()) { for (const e of fs.readdirSync(p)) walk(path.join(p, e)); } else files.push(p); };
for (const p of paths) walk(path.resolve(p));

const RE = {
  'JWT-shaped string': /eyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]*/g,
  'Bearer token': /\bBearer\s+[A-Za-z0-9._~+/=-]{8,}/gi,
  'authorization / cookie header': /"(?:authorization|cookie|set-cookie)"\s*:/gi,
  'twenty-session cookie': /twenty-session=/gi,
};
const SECRETISH = /^(password|secret|clientsecret|token|accesstoken|refreshtoken|apikey|authorization|passwordhash)$/i;
const MARKS = { has: (v) => ['[redacted]', '<redacted>', '<redacted:jwt>'].includes(v) || /^<[a-z ]+: (jwt|\d+ (characters|hex|base64url))>$/i.test(v) || /^<passwordHash: bcrypt \$2b\$\d+\$>$/.test(v) };
const REVIEWABLE = new Set(['Bearer token', 'twenty-session cookie', 'authorization / cookie header']);
const reviewed = new Set(rv < 0 ? [] : fs.readFileSync(args[rv + 1], 'utf8').split('\n').filter((l) => l && !l.startsWith('#')).map((l) => l.split('\t').slice(0, 3).join('\t')));
const keys = new Map(); const hits = {}; let scanned = 0; let bytes = 0; let passed = 0;
const add = (k, f) => { (hits[k] ??= new Set()).add(f); hits[`${k} (count)`] = (hits[`${k} (count)`] ?? 0) + 1; };
const count = (name, n, reviewable, text, f) => {
  if (n && reviewable && reviewed.has([crypto.createHash('sha256').update(text).digest('hex'), name, n].join('\t'))) { passed += n; return; }
  for (let i = 0; i < n; i++) add(name, f);
};
const walkJson = (v, k, f) => {
  if (Array.isArray(v)) v.forEach((x) => walkJson(x, k, f));
  else if (v && typeof v === 'object') for (const [kk, x] of Object.entries(v)) walkJson(x, kk, f);
  else if (typeof v === 'string' && SECRETISH.test(k) && v !== '' && !MARKS.has(v)) { const name = `JSON key "${k}"`; keys.set(name, (keys.get(name) ?? 0) + 1); }
};
for (const f of files) {
  if (/\.(png|jpg|gif|ico|woff2?)$/i.test(f)) continue;
  const text = fs.readFileSync(f, 'utf8');
  scanned++; bytes += text.length;
  for (const [name, re] of Object.entries(RE)) {
    const n = [...text.matchAll(re)].length;
    count(name, n, REVIEWABLE.has(name), text, f);
  }
  if (KEY && text.includes(KEY)) add('the API key value', f);
  if (/\.(jsonl|json)$/.test(f)) {
    try { if (f.endsWith('.jsonl')) text.split('\n').filter(Boolean).forEach((l) => walkJson(JSON.parse(l), '', f)); else walkJson(JSON.parse(text), '', f); } catch { /* not valid JSON: the patterns above still ran */ }
    for (const [name, n] of keys) count(name, n, true, text, f);
    keys.clear();
  }
}
console.log(`scanned ${scanned} files, ${(bytes / 1048576).toFixed(1)} MB${passed ? `; ${passed} occurrences passed as reviewed by hand` : ''}`);
const names = Object.keys(hits).filter((k) => !k.endsWith('(count)'));
if (!names.length) console.log('no hit');
for (const k of names) console.log(`HIT ${k}: ${hits[`${k} (count)`]} occurrences in ${hits[k].size} files, e.g. ${[...hits[k]].slice(0, 3).map((x) => path.relative(process.cwd(), x)).join(', ')}`);
process.exitCode = names.length ? 1 : 0;
