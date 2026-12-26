// The order of requests on a cold load of a page of the app (WP-007, "what does the frontend ask for first"):
// signs in, then loads the page again from scratch (a full navigation: no in-memory state, cookies kept, the
// browser's cache is disabled), and prints every request in the order it was sent until the first record list arrived.
//
//   node eck/corpus/tools/coldload.mjs [/objects/people] [--rec-dir <dir>]
// Needs what record.mjs needs. The recording is thrown away (written to <rec-dir>/coldload.rec).
import path from 'node:path';
import { ECK, GATEWAY_URL, openBrowser, signIn, sleep, startGateway } from './lib.mjs';

const args = process.argv.slice(2);
const pagePath = args.find((a) => a.startsWith('/')) ?? '/objects/people';
const i = args.indexOf('--rec-dir');
const REC_DIR = path.resolve(i >= 0 ? args[i + 1] : path.join(ECK, '..', '..', 'rec'));
const gateway = await startGateway({ recordDir: path.join(REC_DIR, 'coldload.rec') });
const b = await openBrowser({ port: 9350 });
try {
  await signIn(b);
  await b.settle({ quiet: 2000 });
  await b.send('Network.setCacheDisabled', { cacheDisabled: true });
  b.netlog.length = 0;
  if (!(await b.load(GATEWAY_URL + pagePath, '!!document.querySelector("[data-testid^=row-id]")', 90000))) throw new Error(`no rows: ${JSON.stringify(await b.standstill())}`);
  await b.settle({ quiet: 2500 });
  b.track();
  // a load that lost files was made again: only the last one counts
  b.netlog.splice(0, b.netlog.findLastIndex((n) => n.method === 'GET' && n.path === new URL(pagePath, GATEWAY_URL).pathname));
  const t0 = b.netlog[0]?.t ?? 0;
  const classify = (n) => (n.path.startsWith('/assets/') ? (n.type.includes('css') ? 'css' : 'js') : n.path.startsWith('/graphql') || n.path.startsWith('/metadata') ? 'api' : n.path.startsWith('/rest') ? 'rest' : n.type.startsWith('image/') || n.type.startsWith('font/') ? 'static' : 'other');
  let assets = 0; let n = 0;
  const lines = [];
  for (const r of b.netlog) {
    const kind = classify(r);
    if (kind === 'js' || kind === 'css' || kind === 'static') { assets++; continue; }
    lines.push(`${String(++n).padStart(3)}  +${String(r.t - t0).padStart(5)} ms  ${r.method.padEnd(4)} ${r.host ? '[' + r.host + ']' : ''}${r.path}${r.op ? '  ' + r.op : r.bodyHead ? '  ' + r.bodyHead.slice(0, 60).replace(/\s+/g, ' ') : ''}  -> ${r.status} ${r.type}`);
  }
  console.log(`cold load of ${pagePath}: ${b.netlog.length} requests, of which ${assets} are scripts, styles, fonts and images (/assets/*, /images/*, ...)`);
  console.log(lines.join('\n'));
} finally {
  await b.close();
  await gateway.stop();
}
