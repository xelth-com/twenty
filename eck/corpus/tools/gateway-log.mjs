// Summarises the gateway's debug logs (<rec-dir>/<session>.gateway.log: method, path, status of every request it
// forwarded; RUST_LOG=crm_gateway=debug) - the requests the recorder skips by rule are in here (WP-007).
//
//   node eck/corpus/tools/gateway-log.mjs [--rec-dir <dir>]
import fs from 'node:fs';
import path from 'node:path';
import { ECK } from './lib.mjs';

const args = process.argv.slice(2);
const i = args.indexOf('--rec-dir');
const REC_DIR = path.resolve(i >= 0 ? args[i + 1] : path.join(ECK, '..', '..', 'rec'));
const fold = (p) => {
  if (p.startsWith('/assets/')) return '/assets/* (' + (p.match(/\.(\w+)$/)?.[1] ?? '?') + ')';
  if (/^\/(images|placeholder-images|icons)\//.test(p)) return '/images/*';
  if (/^\/rest\/sdk-client\/metadata\//.test(p)) return '/rest/sdk-client/metadata/<hash>';
  if (/^\/rest\/sdk-client\/[0-9a-f-]{36}\/core\//.test(p)) return '/rest/sdk-client/<application id>/core/<hash>';
  if (/^\/rest\/front-components\//.test(p)) return '/rest/front-components/<id>';
  if (/^\/file\//.test(p)) return '/file/*';
  if (/^\/[a-z0-9.-]+\.[a-z]{2,}$/.test(p)) return '/<company logo by domain>';
  return p.replace(/[0-9a-f]{8}-[0-9a-f-]{27}/g, '<uuid>');
};
const total = new Map();
const perSession = {};
for (const f of fs.readdirSync(REC_DIR).filter((f) => f.endsWith('.gateway.log')).sort()) {
  const s = f.replace('.gateway.log', '');
  let n = 0;
  for (const line of fs.readFileSync(path.join(REC_DIR, f), 'utf8').split('\n')) {
    const m = /forwarded method=(\S+) path=(\S+) status=(\d+)/.exec(line);
    if (!m) continue;
    n++;
    const k = `${m[1]} ${fold(m[2])} ${m[3]}`;
    total.set(k, (total.get(k) ?? 0) + 1);
  }
  perSession[s] = n;
}
console.log('forwarded requests per session:', JSON.stringify(perSession));
for (const [k, v] of [...total].sort((a, b) => b[1] - a[1])) console.log(String(v).padStart(6), k);
