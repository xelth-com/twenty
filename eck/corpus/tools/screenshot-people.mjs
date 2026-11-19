// Opens the People table of the stock frontend in a headless browser through the gateway and saves a screenshot
// (WP-036 acceptance): once through the gateway as the plain proxy (the reference's answers), once with native
// serving on and `ECK_CRM_UNSERVED=forward` (the list from our store, the rest from the reference).
//
//   node eck/corpus/tools/screenshot-people.mjs --out <file.png> [--native-store <dir> [--native-definitions <file>]] [--unserved forward]
//        [--rec-dir <dir>] [--scroll]
//
// It prints the text of the first visible rows (to compare the two runs), and, from the gateway's log, which
// operations were answered natively. The screenshot and the log are written outside the repository (give --out
// and --rec-dir paths there). The demo user's password is the seeded one (`lib.mjs`).
import fs from 'node:fs';
import path from 'node:path';
import { ECK, GATEWAY_URL, openBrowser, signIn, sleep, startGateway } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const out = path.resolve(opt('out', ''));
if (!opt('out', '')) throw new Error('usage: screenshot-people.mjs --out <file.png> [--native-store <dir>] [--unserved forward]');
const REC_DIR = path.resolve(opt('rec-dir', path.join(ECK, '..', '..', 'rec')));
fs.mkdirSync(REC_DIR, { recursive: true });
const env = {};
if (opt('native-store', '')) {
  env.ECK_CRM_NATIVE_STORE = path.resolve(opt('native-store', ''));
  env.ECK_CRM_NATIVE_DEFINITIONS = path.resolve(opt('native-definitions', path.join(path.dirname(env.ECK_CRM_NATIVE_STORE), 'definitions.json')));
}
if (opt('unserved', '')) env.ECK_CRM_UNSERVED = opt('unserved', '');
const logFile = path.join(REC_DIR, `screenshot-${env.ECK_CRM_NATIVE_STORE ? 'native' : 'proxy'}.log`);
const gateway = await startGateway({ recordDir: '', listen: '127.0.0.1:3410', logFile, noRecord: true, env });
const b = await openBrowser({ port: 9360 });
try {
  await signIn(b);
  await b.settle({ quiet: 2000 });
  await b.send('Page.navigate', { url: GATEWAY_URL + '/objects/people' });
  const ok = await b.waitFor('document.querySelectorAll("[data-testid^=row-id]").length > 5', 90000);
  if (!ok) throw new Error('the People table did not show rows');
  await b.settle({ quiet: 2500 });
  // the navigation, the footer's aggregates and the company logos arrive after the rows
  await b.waitFor('document.body.innerText.includes("Opportunities") && document.body.innerText.includes("Empty of Phones")', 30000);
  await sleep(4000);
  await b.settle({ quiet: 2000 });
  if (args.includes('--scroll')) {
    for (let i = 0; i < 8; i++) { await b.wheel(700, 500, 600); await sleep(400); }
    await b.settle({ quiet: 2000 });
    await b.evaluate('document.querySelector("[data-testid^=row-id]")?.scrollIntoView()');
    await sleep(500);
  }
  const rows = await b.evaluate(`[...document.querySelectorAll("[data-testid^=row-id]")].slice(0, 14).map((r) => r.innerText.replace(/\\s+/g, " ").trim())`);
  console.log(`rows shown (${rows.length}):`);
  for (const row of rows) console.log('  ' + row);
  b.track();
  const api = b.netlog.filter((n) => n.path === '/graphql').map((n) => `${n.op || '(unnamed)'} ${n.status}`);
  console.log(`/graphql requests of the page: ${api.join(', ')}`);
  await b.shot(out);
  console.log(`screenshot: ${out}`);
} finally {
  await b.close();
  await gateway.stop();
}
const log = fs.readFileSync(logFile, 'utf8');
const counts = {};
for (const line of log.split('\n')) {
  const m = /served natively operation="([^"]*)"/.exec(line);
  if (m) counts[m[1] || '(unnamed)'] = (counts[m[1] || '(unnamed)'] ?? 0) + 1;
}
const forwarded = (log.match(/forwarded: not served natively/g) ?? []).length;
console.log(`gateway log ${logFile}: answered natively ${JSON.stringify(counts)}; record requests forwarded as unserved: ${forwarded}`);
