// Compares what the browser saw in two runs of the same sessions: through the gateway (--mode proxy) and through a
// plain TCP relay (--mode direct) - see record.mjs. The net logs are <rec-dir>/<session>.<mode>.net.json.
//
//   node eck/corpus/tools/compare-net.mjs [--rec-dir <dir>] [--a direct] [--b proxy]
//
// A request is identified by method, path, GraphQL operation name, status and response content type; asset
// paths (/assets/*, images, company logos) are folded into a class. Prints, per session, the identities that exist
// in one run only (these are the differences that matter) and the identities whose counts differ (timing: the
// frontend re-asks for aggregates while it is typing or scrolling, so counts vary even between two identical runs).
import fs from 'node:fs';
import path from 'node:path';
import { ECK } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const REC_DIR = path.resolve(opt('rec-dir', path.join(ECK, '..', '..', 'rec')));
const A = opt('a', 'direct');
const B = opt('b', 'proxy');

const identity = (n) => {
  let p = n.path;
  if (p.startsWith('/assets/')) p = '/assets/*';
  else if (p.startsWith('/images/') || p.startsWith('/placeholder-images/') || p.startsWith('/icons/')) p = '/images/*';
  else if (n.type.startsWith('image/') || (/^\/[a-z0-9.-]+\.[a-z]{2,}$/.test(p) && (n.type.startsWith('image/') || n.status === 404))) p = '/<company logo by domain>';
  else if (p.startsWith('data:') || p.startsWith('image/svg')) p = '(data: URL)';
  if (n.host) p = `[${n.host}]${p.replace(/^\/[a-z0-9.-]+\.[a-z]{2,}$/, '/<domain>')}`;
  const op = n.op ? ` ${n.op}` : n.bodyHead ? ` {${n.bodyHead.slice(0, 40)}...}` : '';
  return `${n.method} ${p}${op} -> ${n.status ?? 'no response'} ${n.type}`;
};
const tally = (log) => { const m = new Map(); for (const n of log) { const k = identity(n); m.set(k, (m.get(k) ?? 0) + 1); } return m; };

const sessions = fs.readdirSync(REC_DIR).filter((f) => f.endsWith(`.${A}.net.json`)).map((f) => f.replace(`.${A}.net.json`, '')).sort();
let onlyOne = 0;
for (const s of sessions) {
  const fb = path.join(REC_DIR, `${s}.${B}.net.json`);
  if (!fs.existsSync(fb)) { console.log(`${s}: no ${B} log`); continue; }
  const a = tally(JSON.parse(fs.readFileSync(path.join(REC_DIR, `${s}.${A}.net.json`), 'utf8')));
  const b = tally(JSON.parse(fs.readFileSync(fb, 'utf8')));
  const keys = [...new Set([...a.keys(), ...b.keys()])].sort();
  const only = keys.filter((k) => !a.has(k) || !b.has(k));
  const differ = keys.filter((k) => a.has(k) && b.has(k) && a.get(k) !== b.get(k));
  const total = (m) => [...m.values()].reduce((x, y) => x + y, 0);
  console.log(`\n## ${s}: ${A} ${total(a)} requests / ${a.size} identities, ${B} ${total(b)} requests / ${b.size} identities`);
  console.log(`   identities in one run only: ${only.length}; identities with different counts: ${differ.length}`);
  for (const k of only) console.log(`   ONLY IN ${a.has(k) ? A : B} (${a.get(k) ?? b.get(k)}x): ${k}`);
  for (const k of differ) console.log(`   count ${A} ${a.get(k)} / ${B} ${b.get(k)}: ${k}`);
  onlyOne += only.length;
}
console.log(`\nidentities in one run only, all sessions: ${onlyOne}`);
