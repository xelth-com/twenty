// Opens pages of the frontend many times over one session, one full load after another, and says for each how long it took to show its text.
// A page that stays empty past --limit is reported with what it was waiting for: every request without an end, its age and status, and the state of the document.
//   node page-open-loop.mjs --base http://127.0.0.1:<port> --password-file <file> --out <dir> [--times 40] [--limit 120]
import fs from 'node:fs';
import path from 'node:path';
import { openBrowser } from './lib.mjs';

const opt = (name, fallback) => { const i = process.argv.indexOf(`--${name}`); return i > 0 ? process.argv[i + 1] : fallback; };
const BASE = opt('base'), OUT = opt('out'), TIMES = Number(opt('times', 40)), LIMIT = Number(opt('limit', 120)) * 1000;
const EMAIL = opt('email', 'tim@apple.dev'), PASSWORD = fs.readFileSync(opt('password-file'), 'utf8').trim();
const PAGES = [['/objects/tasks', 'By Status'], ['/objects/opportunities', 'By Stage'], ['/objects/companies', 'All Companies']];
const sleep = (ms) => new Promise((resolve) => { setTimeout(resolve, ms); });

const b = await openBrowser({ port: 9395 });
const open = new Map();
const splice = b.events.splice.bind(b.events);
b.events.splice = (...a) => {
  const out = splice(...a);
  for (const { method, params } of out) {
    if (method === 'Network.requestWillBeSent') open.set(params.requestId, { url: params.request.url.slice(0, 160), type: params.type, sent: Date.now(), status: null });
    else if (method === 'Network.responseReceived') { const entry = open.get(params.requestId); if (entry) entry.status = params.response.status; }
    else if (['Network.loadingFinished', 'Network.loadingFailed'].includes(method)) open.delete(params.requestId);
  }
  return out;
};
const state = () => b.evaluate(`(() => { const r = performance.getEntriesByType('resource'); return { ready: document.readyState, url: location.pathname, resources: r.length, last: r.slice(-3).map((e) => e.name.split('/').pop().slice(0, 60)), slowest: r.map((e) => [Math.round(e.duration), e.name.split('/').pop().slice(0, 60)]).sort((x, y) => y[0] - x[0]).slice(0, 5), root: document.querySelector('#root')?.childElementCount ?? null, text: document.body.innerText.slice(0, 120) }; })()`);
const waiting = () => [...open.values()].map((entry) => ({ ...entry, sent: undefined, age: Date.now() - entry.sent }));

const signedIn = await b.login(BASE, EMAIL, PASSWORD);
if (signedIn !== 'signed in') throw new Error(`sign-in: ${signedIn}`);
await b.settle({ quiet: 1500, timeout: 60000 });

fs.mkdirSync(OUT, { recursive: true });
const runs = [];
for (let i = 0; i < TIMES; i += 1) {
  const [page, text] = PAGES[i % PAGES.length];
  b.track(); open.clear();
  const started = Date.now();
  await b.send('Page.navigate', { url: `${BASE}${page}` });
  let shown = false;
  while (!shown && Date.now() - started < LIMIT) {
    b.track();
    shown = await b.evaluate(`!!document.body?.innerText.includes(${JSON.stringify(text)})`).catch(() => false);
    if (!shown) await sleep(200);
  }
  const run = { i, page, shown, ms: Date.now() - started };
  if (!shown || run.ms > LIMIT / 4) Object.assign(run, { document: await state().catch((e) => String(e.message)), waiting: waiting() });
  if (!shown) await b.shot(path.join(OUT, `empty-${i}.png`));
  runs.push(run);
  console.log(JSON.stringify(run).slice(0, 3000));
  // the last page's requests are cut off at a different moment each time, as an impatient reader does it
  await b.settle({ quiet: 300 * (i % 5), timeout: 8000 });
}
const times = runs.map((run) => run.ms).sort((x, y) => x - y);
fs.writeFileSync(path.join(OUT, 'page-open-loop.json'), JSON.stringify(runs, null, 1));
const empty = runs.filter((run) => !run.shown).length;
console.log(`${runs.length} loads, ${empty} stayed empty; median ${times[Math.floor(times.length / 2)]} ms, longest ${times.at(-1)} ms`);
process.exit(empty ? 1 : 0);
