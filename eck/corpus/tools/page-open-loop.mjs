// Opens pages of the frontend many times over one session, one full load after another, and says for each how long it took to show its text.
// A page that stays empty past --limit is reported with what it was waiting for: every request without an end, its age and status, the state of the
// document, and the files the browser lost. A page that lost files is loaded once more: that run says `again` and what was lost.
//   node page-open-loop.mjs --base http://127.0.0.1:<port> --password-file <file> --out <dir> [--times 40] [--limit 120]
import fs from 'node:fs';
import path from 'node:path';
import { openBrowser } from './lib.mjs';

const opt = (name, fallback) => { const i = process.argv.indexOf(`--${name}`); return i > 0 ? process.argv[i + 1] : fallback; };
const BASE = opt('base'), OUT = opt('out'), TIMES = Number(opt('times', 40)), LIMIT = Number(opt('limit', 120)) * 1000;
const EMAIL = opt('email', 'tim@apple.dev'), PASSWORD = fs.readFileSync(opt('password-file'), 'utf8').trim();
const PAGES = [['/objects/tasks', 'By Status'], ['/objects/opportunities', 'By Stage'], ['/objects/companies', 'All Companies']];

const b = await openBrowser({ port: 9395 });
const signedIn = await b.login(BASE, EMAIL, PASSWORD);
if (signedIn !== 'signed in') throw new Error(`sign-in: ${signedIn}`);
await b.settle({ quiet: 1500, timeout: 60000 });

fs.mkdirSync(OUT, { recursive: true });
const runs = [];
for (let i = 0; i < TIMES; i += 1) {
  const [page, text] = PAGES[i % PAGES.length];
  const started = Date.now();
  const shown = await b.load(`${BASE}${page}`, `!!document.body?.innerText.includes(${JSON.stringify(text)})`, LIMIT, () => b.track());
  const run = { i, page, shown, ms: Date.now() - started, ...(b.filesLost(started) ? { again: b.filesLost(started) } : {}) };
  if (!shown || run.ms > LIMIT / 4) run.standstill = await b.standstill(started);
  if (!shown) await b.shot(path.join(OUT, `empty-${i}.png`));
  runs.push(run);
  console.log(JSON.stringify(run).slice(0, 3000));
  // the last page's requests are cut off at a different moment each time, as an impatient reader does it
  await b.settle({ quiet: 300 * (i % 5), timeout: 8000 });
}
const times = runs.map((run) => run.ms).sort((x, y) => x - y);
fs.writeFileSync(path.join(OUT, 'page-open-loop.json'), JSON.stringify(runs, null, 1));
const empty = runs.filter((run) => !run.shown).length;
console.log(`${runs.length} loads, ${runs.filter((run) => run.again).length} lost files in the browser, ${empty} stayed empty; median ${times[Math.floor(times.length / 2)]} ms, longest ${times.at(-1)} ms`);
process.exit(empty ? 1 : 0);
