// Opens every screen of the stock frontend and writes down what a user sees and what each request of the page was answered (WP-089).
//
//   bash eck/corpus/round/screens.sh ref|ours admin|guest [--only id,id | --group tables,settings | --round] [--fresh]       on the server, through `wt.sh runfree`
//
// What is opened comes from `screen-plan.mjs`; the records are looked up once on the reference (`--make-plan`) and kept in
// `contract/<release>/screens/plan.json`, so that both servers show the same ones. Pages are opened inside the running page, as a click on a
// link does it, with a full load every `--reload` visits. Every tab of a page is opened too.
//
// One line per visit in `<out>/walk.jsonl`; a walk that was broken off goes on where it stopped; `--again` makes visits a second
// time, and the last line of a visit counts. `--round` visits every route once (`roundVisits`). Nothing here is a verdict: `screen-compare.mjs` makes
// them against the reference, `screens-known.mjs` in the round.
//
// Nothing is written on the reference: with `--guard` a mutation of the page that is not in READS never leaves the browser; it is answered with
// no data and named in `withheld`. The server still writes by itself while it answers: never walk the pinned reference (3590). Other hosts are closed to the browser (`screens.sh`). Tokens and invitation links are left out of texts.
import fs from 'node:fs';
import path from 'node:path';
import { CONTRACT_DIR, openBrowser, sleep } from './lib.mjs';
import { buildPlan, planObjects, roundVisits } from './screen-plan.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const BASE = opt('base'), OUT = path.resolve(opt('out')), EMAIL = opt('email');
if (new URL(BASE).port === '3590') { console.log('refused: 3590 is the pinned reference, and a page of an application makes its server write (it generates the SDK client into core.application); walk 3540 or 3480'); process.exit(64); }
const PASSWORD = fs.readFileSync(opt('password-file'), 'utf8').trim();
const GUARD = args.includes('--guard'), RELOAD = Number(opt('reload', 30)), LIMIT = Number(opt('limit', 60)) * 1000, QUIET = 1000;
const PLAN = path.join(CONTRACT_DIR, 'screens', 'plan.json');
const ANSWERS = new Set(opt('answers', '').split(',').filter(Boolean)); // operations whose whole answer is kept, in answers.jsonl
const SHOTS = path.join(OUT, 'shots'), LINES = path.join(OUT, 'walk.jsonl');
fs.mkdirSync(SHOTS, { recursive: true });
if (args.includes('--fresh')) fs.rmSync(LINES, { force: true });

// what a signed-in page sends by itself and what leaves no row: the sign-in and sign-out, the page's own stream and presence, a token that is only signed
const READS = /^(GetLoginTokenFromCredentials|getAuthTokensFromLoginToken|signOut|TrackAnalytics|AddQueryToEventStream|RemoveQueryFromEventStream|UpdateTabPresence|GenerateFrontComponentApplicationTokenPair)$/i;
const NOISE = /^(TrackAnalytics|UpdateTabPresence|AddQueryToEventStream|RemoveQueryFromEventStream)$/;
const scrub = (t) => String(t).replace(/eyJ[\w-]+\.[\w-]+\.[\w-]*/g, '<token>').replace(/(\/invite\/)(?!no-such)[\w-]{8,}/g, '$1<hash>').replace(/([?&]\w*[tT]oken=)[^&\s]+/g, '$1<token>').replace(/\b[0-9a-f]{32,}\b/g, '<hex>');
const clip = (t, n) => { const s = scrub(t).replace(/\s+/g, ' ').trim(); return s.length > n ? `${s.slice(0, n)}...` : s; };

// ---- the page keeps every toast itself: one that comes and goes between two looks is not lost
const KEEP_TOASTS = `(() => { window.__toasts = []; const seen = new WeakSet();
  const take = (n) => { if (n.nodeType !== 1) return; for (const e of [n, ...n.querySelectorAll('[role=status],[role=alert]')]) { if (!e.matches('[role=status],[role=alert]') || seen.has(e)) continue; seen.add(e); setTimeout(() => { const t = (e.innerText || '').trim(); if (t) window.__toasts.push({ role: e.getAttribute('role'), t }); }, 60); } };
  new MutationObserver((l) => l.forEach((m) => m.addedNodes.forEach(take))).observe(document, { childList: true, subtree: true }); })()`;
// the texts of the page in reading order; the menu on the left apart
const LOOK = `(() => {
  const shown = (r) => r.width > 0 && r.height > 0 && r.bottom > 0 && r.right > 0 && r.left < innerWidth;
  const out = { nav: [], main: [] }; const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT); const all = [];
  for (let n; (n = w.nextNode()) && all.length < 3000;) { const t = n.data.replace(/\\s+/g, ' ').trim(); if (!t || /^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE)$/.test(n.parentElement?.tagName)) continue; const range = document.createRange(); range.selectNodeContents(n); const r = range.getBoundingClientRect(); if (!shown(r)) continue; const c = getComputedStyle(n.parentElement); if (c.visibility === 'hidden' || c.opacity === '0') continue; all.push([Math.round(r.y), Math.round(r.x), t.slice(0, 160)]); }
  all.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  const inApp = location.pathname !== '/welcome' && all.some((l) => l[1] < 215);
  for (const l of all) (inApp && l[1] < 215 ? out.nav : out.main).push(l[2]);
  const count = (s) => [...document.querySelectorAll(s)].filter((e) => { const r = e.getBoundingClientRect(); return shown(r) && r.top < innerHeight; }).length;
  const tabs = [...document.querySelectorAll('[data-testid^="tab-"]')].filter((e) => { const r = e.getBoundingClientRect(); return shown(r) && getComputedStyle(e).visibility !== 'hidden' && !e.closest('[aria-hidden=true]'); }).map((e) => ({ id: e.dataset.testid, title: e.innerText.trim(), on: e.getAttribute('aria-current') === 'page' || e.getAttribute('aria-selected') === 'true', x: e.getBoundingClientRect().x, y: e.getBoundingClientRect().y, w: e.getBoundingClientRect().width, h: e.getBoundingClientRect().height }));
  const more = [...document.querySelectorAll('button')].filter((e) => /^\\+?\\d+ more$/i.test((e.innerText || '').trim())).map((e) => { const r = e.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })[0] ?? null;
  return { at: location.pathname + location.search + location.hash, title: document.title, ...out, skeletons: count('[data-skeleton]'), busy: count('[aria-busy=true]'), rows: document.querySelectorAll('[data-testid^=row-id]').length, tabs, more, dialogs: [...document.querySelectorAll('[role=dialog],[role=alertdialog]')].map((e) => e.innerText.trim().slice(0, 300)).filter(Boolean) };
})()`;

// ---- a browser: its requests with their answers, its console, its guard
let b; let requests, console_, withheld;
const summary = (v, depth = 0) => (Array.isArray(v) ? `[${v.length}]` : v === null || typeof v !== 'object' ? (typeof v === 'string' ? 'text' : String(v)) : depth > 1 ? '{..}' : Array.isArray(v.edges) ? `connection of ${v.edges.length}${v.totalCount === undefined ? '' : ` (total ${v.totalCount})`}` : `{${Object.entries(v).filter(([k]) => k !== '__typename').slice(0, 8).map(([k, x]) => `${k}: ${summary(x, depth + 1)}`).join(', ')}}`);
const read = async (e) => {
  try {
    const { body, base64Encoded } = await b.send('Network.getResponseBody', { requestId: e.requestId });
    const j = JSON.parse(base64Encoded ? Buffer.from(body, 'base64').toString('utf8') : body); const first = j.errors?.[0];
    if (ANSWERS.has(e.op)) fs.appendFileSync(path.join(OUT, 'answers.jsonl'), `${scrub(JSON.stringify({ op: e.op, at: await b.evaluate('location.pathname'), query: e.query, variables: e.variables, answer: j }))}\n`);
    if (first) {
      e.kind = /eck_unsupported/.test(first.extensions?.code ?? '') || /not served natively/.test(first.message) ? 'refused' : 'error';
      e.code = [first.extensions?.code, first.extensions?.subCode].filter(Boolean).join('/') || null; e.message = clip(first.message, 400);
      if (j.data && Object.values(j.data).some((x) => x !== null)) e.kind += ' in part';
    } else e.kind = e.served === 'native' ? 'native' : 'answered';
    if (j.data) e.gives = clip(Object.entries(j.data).map(([k, v]) => `${k}: ${summary(v)}`).join('; '), 240);
  } catch (err) { e.kind = e.status >= 400 ? 'error' : 'not read'; e.message = clip(err.message, 160); }
  e.reading = false;
};
const onEvent = ({ method, params: p }) => {
  if (method === 'Fetch.requestPaused') {
    let j = {}; try { j = JSON.parse(p.request.postData ?? '{}'); } catch { /* not JSON */ }
    const list = Array.isArray(j) ? j : [j]; const write = list.find((x) => /^\s*mutation\b/m.test(x.query ?? '') && !READS.test(x.operationName ?? x.query?.match(/mutation\s+(\w+)/)?.[1] ?? ''));
    if (write && GUARD) { withheld.push(write.operationName ?? clip(write.query, 60)); b.send('Fetch.fulfillRequest', { requestId: p.requestId, responseCode: 200, responseHeaders: [{ name: 'content-type', value: 'application/json' }], body: Buffer.from('{"data":{}}').toString('base64') }).catch(() => {}); } else b.send('Fetch.continueRequest', { requestId: p.requestId }).catch(() => {});
  } else if (method === 'Network.requestWillBeSent') {
    const url = new URL(p.request.url); if (!url.protocol.startsWith('http')) return;
    const api = url.origin === new URL(BASE).origin && /^\/(graphql|metadata|admin-panel|rest|client-config|file|files|open-api|auth|mcp)\b/.test(url.pathname);
    let op = null, kind = null, query, variables; if (api) { try { const j = JSON.parse(p.request.postData ?? '{}'); const q = j.query ?? ''; query = q; variables = j.variables; op = j.operationName ?? q.match(/(?:query|mutation|subscription)\s+(\w+)/)?.[1] ?? null; kind = /^\s*(mutation|subscription)\b/m.exec(q)?.[1] ?? null; } catch { /* not JSON */ } }
    requests.set(p.requestId, { requestId: p.requestId, api, op: op ?? (api ? `${p.request.method} ${scrub(url.pathname)}` : null), kindOf: kind, path: url.pathname, host: url.origin === new URL(BASE).origin ? null : url.host, t: Date.now(), status: null, kind: 'open', ...(ANSWERS.has(op) ? { query, variables } : {}) });
  } else if (method === 'Network.responseReceived') {
    const e = requests.get(p.requestId); if (!e) return;
    e.status = p.response.status; const h = p.response.headers ?? {}; e.served = h['x-eck-served'] ?? '';
    if (/event-stream/.test(p.response.mimeType ?? '')) { e.kind = 'stream'; e.ended = Date.now(); }
  } else if (method === 'Network.loadingFinished') {
    const e = requests.get(p.requestId); if (!e) return; e.ended = Date.now();
    if (e.kind === 'stream') return;
    if (e.api && !/^GET \/(file|files)\b/.test(e.op)) { e.reading = true; read(e); } else e.kind = e.status >= 400 ? 'error' : 'answered';
  } else if (method === 'Network.loadingFailed') {
    const e = requests.get(p.requestId); if (!e) return; e.ended = Date.now(); if (e.kind !== 'stream') { e.kind = p.canceled ? 'cancelled' : 'failed'; e.message = p.errorText; }
  } else if (method === 'Runtime.consoleAPICalled' && ['error', 'assert'].includes(p.type)) console_.push(clip(p.args.map((a) => a.value ?? a.description ?? '').join(' '), 400));
  else if (method === 'Runtime.exceptionThrown') console_.push(`thrown: ${clip(p.exceptionDetails?.exception?.description ?? p.exceptionDetails?.text, 400)}`);
  else if (method === 'Log.entryAdded' && p.entry.level === 'error' && !/ERR_NAME_NOT_RESOLVED/.test(p.entry.text)) console_.push(`log: ${clip(`${p.entry.text} ${p.entry.url ?? ''}`, 300)}`);
};
const start = async () => {
  requests = new Map(); console_ = []; withheld = [];
  b = await openBrowser({ port: Number(opt('cdp-port', 9389)) });
  b.events.push = (...m) => { m.forEach(onEvent); return 0; }; // taken as they come: the guard cannot wait for a look
  await b.send('Network.setBypassServiceWorker', { bypass: true });
  await b.send('Emulation.setDeviceMetricsOverride', { width: 1500, height: 1200, deviceScaleFactor: 1, mobile: false });
  await b.send('Log.enable'); await b.send('Page.addScriptToEvaluateOnNewDocument', { source: KEEP_TOASTS });
  await b.send('Fetch.enable', { patterns: ['graphql', 'metadata', 'admin-panel', 'rest'].map((p) => ({ urlPattern: `${BASE}/${p}*`, requestStage: 'Request' })) });
};
// Chromium hands every answer over through shared memory; when it is full, files fail with net::ERR_INSUFFICIENT_RESOURCES
let shared = 0;
const lookAtShared = () => { try { const f = fs.statfsSync('/dev/shm'); shared = Math.max(shared, Math.round(((f.blocks - f.bfree) * f.bsize) / (1 << 20))); } catch { /* not in the container */ } };
// a worker's own file ends in the worker, never in the page; an error whose body the page does not read has no end either
const open = () => [...requests.values()].filter((e) => !e.host && (!e.ended || e.reading) && !(e.status >= 400 && Date.now() - e.t > 5000) && !/^\/assets\/.*worker.*\.js$/i.test(e.path));
/** Waits until the page asks for nothing more; says what is still open when it does not. */
const quiet = async (since) => {
  let idle = null, at10 = null; await sleep(500);
  for (;;) {
    lookAtShared(); const now = Date.now(), waiting = open();
    if (!at10 && now - since >= 10000) at10 = { open: waiting.filter((e) => e.api).map((e) => e.op), skeletons: await b.evaluate(`document.querySelectorAll('[data-skeleton]').length`).catch(() => null) };
    if (!waiting.length) { idle ??= now; if (now - idle >= QUIET) return { ms: idle - since, at10 }; } else idle = null;
    if (now - since > LIMIT) return { ms: null, at10, stillOpen: waiting.slice(0, 20).map((e) => ({ op: e.op ?? e.path.slice(-80), status: e.status, age: now - e.t })) };
    await sleep(150);
  }
};
const shoot = async (name) => { const { data } = await b.send('Page.captureScreenshot', { format: 'jpeg', quality: 70 }); fs.writeFileSync(path.join(SHOTS, `${name}.jpg`), Buffer.from(data, 'base64')); return `${name}.jpg`; };
const operations = (list) => {
  const by = new Map();
  for (const e of list) if (e.kind === 'open' && e.status >= 400) Object.assign(e, { kind: 'error', message: `HTTP ${e.status}` });
  for (const e of list.filter((x) => x.api && !(NOISE.test(x.op) && /native|answered/.test(x.kind)))) {
    const key = JSON.stringify([e.op, e.kind, e.code, e.message]); const o = by.get(key);
    if (o) { o.times += 1; o.ms = Math.max(o.ms, (e.ended ?? Date.now()) - e.t); } else by.set(key, { op: e.op, endpoint: e.path.split('/')[1], kind: e.kind, status: e.status, ...(e.kindOf ? { is: e.kindOf } : {}), ...(e.code ? { code: e.code } : {}), ...(e.message ? { message: e.message } : {}), ...(e.gives ? { gives: e.gives } : {}), times: 1, ms: (e.ended ?? Date.now()) - e.t });
  }
  return [...by.values()];
};
/** One state of the screen: what `act` leads to. */
const state = async (name, act) => {
  const from = { console: console_.length, withheld: withheld.length, toasts: await b.evaluate('window.__toasts?.length ?? 0').catch(() => 0) };
  requests = new Map([...requests].filter(([, e]) => !e.ended || e.reading || e.kind === 'stream')); // what is still open belongs to the state that waits for it
  const since = Date.now(); const reload = await act();
  let q = await quiet(since); let look = await b.evaluate(LOOK);
  // drawn, or asked for, a moment after the last answer: look again before a skeleton counts as one that stays
  for (let i = 0; i < 6 && (look.skeletons || look.busy || !look.main.length || open().length); i++) { await sleep(700); const more = await quiet(Date.now()); if (more.stillOpen) q = { ...more, at10: q.at10 }; look = await b.evaluate(LOOK); }
  const shot = await shoot(name);
  const toasts = (await b.evaluate('window.__toasts ?? []').catch(() => [])).slice(reload ? 0 : from.toasts);
  const lost = [...requests.values()].filter((e) => !e.host && !e.api && e.kind === 'failed');
  return {
    ...(lost.length ? { filesLost: { files: lost.length, why: lost[0].message, first: lost[0].path } } : {}), at: scrub(look.at), title: look.title, quietAfter: q.ms, ...(q.at10 ? { at10s: q.at10 } : {}), ...(q.stillOpen ? { stillOpen: q.stillOpen } : {}),
    skeletons: look.skeletons, busy: look.busy, rows: look.rows, toasts: toasts.map((t) => clip(t.t, 300)), ...(look.dialogs.length ? { dialogs: look.dialogs.map((d) => clip(d, 300)) } : {}),
    operations: operations([...requests.values()]), hosts: [...new Set([...requests.values()].map((e) => e.host).filter(Boolean))],
    console: [...new Set(console_.slice(from.console))].slice(0, 20), withheld: withheld.slice(from.withheld),
    nav: look.nav.map((t) => clip(t, 100)), main: look.main.slice(0, 500).map((t) => clip(t, 160)), shot, tabs: look.tabs, more: look.more,
  };
};
const load = (p) => async () => { await b.send('Page.navigate', { url: BASE + p }); await b.waitFor(`document.readyState !== 'loading' && !!document.querySelector('#root')?.childElementCount`, LIMIT); return true; };
/** A full load, again when the browser itself could not take a file: such an empty page says something about the browser, not about the server. */
const loadState = async (name, p, line) => {
  for (let i = 1; ; i++) {
    const s = await state(name, load(p)); if (!s.filesLost) return s;
    (line.loadsLost ??= []).push(s.filesLost); if (i === 3) throw new Error(`the page did not load three times: ${JSON.stringify(s.filesLost)}`);
    await sleep(3000);
  }
};
const go = (p) => async () => { await b.evaluate(`(() => { history.pushState({}, '', ${JSON.stringify(p)}); dispatchEvent(new PopStateEvent('popstate', { state: {} })); })()`); };
const signIn = async () => {
  let said = await b.login(BASE, EMAIL, PASSWORD);
  if (said !== 'signed in' && said !== 'page did not render' && (await b.waitFor(`/Settings/.test(document.body.innerText) && !document.querySelector('input[type=password]')`, 90000))) said = 'signed in';
  if (said !== 'signed in') { await shoot('sign-in-failed'); throw new Error(`sign-in: ${said}`); }
  await quiet(Date.now());
};
const signOut = () => b.evaluate(`fetch('/metadata', { method: 'POST', credentials: 'include', headers: { 'content-type': 'application/json', 'x-twenty-session-cookie': '1' }, body: JSON.stringify({ operationName: 'signOut', query: 'mutation signOut { signOut }' }) }).then((r) => r.status)`);
const clickOn = async (text, area) => b.click(text, area);
const GESTURES = {
  'command-menu': async () => { await b.send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'k', code: 'KeyK', windowsVirtualKeyCode: 75, modifiers: 2 }); await b.send('Input.dispatchKeyEvent', { type: 'keyUp', key: 'k', code: 'KeyK', windowsVirtualKeyCode: 75, modifiers: 2 }); },
  search: async () => { await b.press('/', { code: 'Slash', vk: 191, text: '/' }); await sleep(1500); await b.typeSlowly('air'); await sleep(1200); },
  'side-panel-record': async () => { const at = await b.evaluate(`(() => { const row = document.querySelector('[data-testid^=row-id]'); const a = row?.querySelector('a[href*="/object/"]') ?? row?.querySelector('[data-testid*=chip]'); if (!a) return null; const r = a.getBoundingClientRect(); return { x: r.x + r.width / 2, y: r.y + r.height / 2 }; })()`); if (!at) throw new Error('no record to click in the table'); await b.clickAt(at.x, at.y); await sleep(1200); },
  'ask-ai': async () => { await b.press('@', { code: 'Digit2', vk: 50, text: '@' }); await sleep(1200); },
  'view-picker': async () => { const t = await b.find(`(e) => /^All People/.test((e.innerText || '').trim()) && e.children.length <= 3`, { minX: 215, maxY: 120 }); if (!t) throw new Error('no name of a view'); await b.clickAt(t.x, t.y); await sleep(800); },
  filter: async () => { await clickOn('Filter', { minX: 215, maxY: 120 }); await sleep(800); },
  sort: async () => { await clickOn('Sort', { minX: 215, maxY: 120 }); await sleep(800); },
  options: async () => { await clickOn('Options', { minX: 215, maxY: 120 }); await sleep(800); },
  'workspace-menu': async () => { await b.clickAt(80, 25); await sleep(800); },
};

// a session is never left behind on the reference
const leave = async (why) => { console.log(why); await signOut().catch(() => {}); await b?.close().catch(() => {}); process.exit(1); };
process.on('uncaughtException', (e) => leave(e.stack)); process.on('SIGTERM', () => leave('told to stop'));

if (args.includes('--make-plan')) {
  await start(); await signIn();
  const records = {}; const names = {};
  const ask = (query) => b.evaluate(`fetch('/graphql', { method: 'POST', credentials: 'include', headers: { 'content-type': 'application/json', 'x-twenty-session-cookie': '1' }, body: ${JSON.stringify(JSON.stringify({ query }))} }).then((r) => r.json())`);
  for (const o of planObjects()) {
    const first = ['dashboard'].includes(o.singular) ? 10 : 1;
    for (const order of ['orderBy: [{ position: AscNullsFirst }]', 'orderBy: [{ id: AscNullsFirst }]']) {
      const said = await ask(`query One { ${o.plural}(first: ${first}, ${order}) { edges { node { id } } } }`);
      if (said.data?.[o.plural]) { records[o.singular] = said.data[o.plural].edges.map((e) => ({ id: e.node.id })); break; }
      names[o.singular] = clip(said.errors?.[0]?.message ?? 'no answer', 120);
    }
  }
  // the demo data's mail and calendar entries hang on most people and companies; a second record of each that has none is what a workspace
  // with nothing connected would show
  for (const [singular, plural] of [['person', 'people'], ['company', 'companies'], ['opportunity', 'opportunities']]) {
    let after = '', found = null, looked = 0;
    while (!found && looked < 1200) {
      const said = await ask(`query Free { ${plural}(first: 60, orderBy: [{ position: AscNullsFirst }]${after}) { edges { node { id calendarEventTargets(first: 1) { edges { node { id } } } messageThreadTargets(first: 1) { edges { node { id } } } timelineActivities(first: 60) { edges { node { id linkedRecordId } } } } } pageInfo { hasNextPage endCursor } } }`);
      const page = said.data?.[plural]; if (!page) { console.log(`${plural}: ${clip(JSON.stringify(said.errors?.[0] ?? said), 300)}`); break; } looked += page.edges.length;
      found = page.edges.map((e) => e.node).find((n) => !n.calendarEventTargets.edges.length && !n.messageThreadTargets.edges.length && n.timelineActivities.edges.length);
      if (!page.pageInfo.hasNextPage) break; after = `, after: ${JSON.stringify(page.pageInfo.endCursor)}`;
    }
    console.log(`${plural}: ${found ? 'one' : 'none'} without mail and calendar among ${looked}`);
    if (found) records[singular].push({ id: found.id, says: `${singular} without mail and calendar entries` });
  }
  for (const [k, v] of Object.entries(records)) if (v.length) delete names[k];
  const plan = buildPlan(records); for (const s of plan.skipped) { const name = s.route.match(/\((\w+)\)$/)?.[1]; if (names[name]) s.reason = `the reference: ${names[name]}`; else if (name) s.reason = 'the reference holds no record of it'; }
  fs.writeFileSync(path.join(OUT, 'plan.json'), `${JSON.stringify(plan, null, 1)}\n`);
  await signOut(); await b.close(); console.log(`${plan.visits.length} visits, ${plan.skipped.length} left out`); process.exit(0);
}

const plan = JSON.parse(fs.readFileSync(PLAN, 'utf8'));
const only = opt('only')?.split(','), groups = opt('group')?.split(',');
const done = new Set(fs.existsSync(LINES) ? fs.readFileSync(LINES, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)).filter((l) => !l.failed).map((l) => l.id) : []);
const todo = (args.includes('--round') ? roundVisits(plan.visits) : plan.visits).filter((v) => (!only || only.includes(v.id)) && (!groups || groups.includes(v.group)) && (args.includes('--again') || !done.has(v.id)));
const unknown = (only ?? []).filter((id) => !plan.visits.some((v) => v.id === id)); if (unknown.length) throw new Error(`not in the plan: ${unknown}`);
todo.sort((x, y) => (y.group === 'signed-out') - (x.group === 'signed-out'));
console.log(`${todo.length} visits to make, ${done.size} made before`);
let signedIn = false, sinceLoad = 0, failures = 0, cameFrom = '';
const begun = Date.now(); await start();
for (const v of todo) {
  const line = { id: v.id, group: v.group, route: v.route, says: v.says, asked: v.path };
  try {
    if (v.group !== 'signed-out' && !signedIn) { await signIn(); signedIn = true; sinceLoad = 0; }
    const anew = v.group === 'signed-out' || v.group === 'gestures' || v.group === 'outside' || sinceLoad === 0 || sinceLoad >= RELOAD || v.id === 'pages-index';
    line.full = anew;
    let first = await (anew ? loadState(v.id, v.path, line) : state(v.id, go(v.path)));
    // a table opened from a page of the same object stays without rows, on the reference too: only a full load counts there
    if (v.group === 'tables' && !anew && !first.rows && cameFrom.startsWith(v.path)) { line.withoutRowsBeforeALoad = true; first = await loadState(v.id, v.path, line); line.full = true; sinceLoad = 0; } sinceLoad = line.full ? 1 : sinceLoad + 1; if (line.full) { line.sharedMemoryPeakMb = shared; shared = 0; }
    if (v.gesture) { line.states = [{ state: v.gesture, ...(await state(v.id, GESTURES[v.gesture])) }]; sinceLoad = 0; } else {
      line.states = [{ state: 'page', ...first }];
      const place = first.at.split('#')[0]; const titles = new Set(first.tabs.filter((t) => t.on).map((t) => t.title));
      for (let i = 0; i < 14; i++) {
        const last = line.states.at(-1); let next = last.tabs.find((t) => !titles.has(t.title)); let act;
        if (next) act = async () => { await b.clickAt(next.x + next.w / 2, next.y + next.h / 2); };
        else if (last.more) {
          await b.clickAt(last.more.x, last.more.y); await sleep(700);
          const items = await b.evaluate(`[...document.querySelectorAll('[role=option],[role=menuitem],[role=menuitemradio]')].map((e) => { const r = e.getBoundingClientRect(); return { title: e.innerText.trim(), x: r.x, y: r.y, w: r.width, h: r.height }; }).filter((e) => e.w && e.title)`);
          next = items.find((t) => !titles.has(t.title)); if (!next) { await b.escape(); break; }
          act = async () => { await b.clickAt(next.x + next.w / 2, next.y + next.h / 2); };
        } else break;
        titles.add(next.title);
        const s = await state(`${v.id}--${next.title.toLowerCase().replace(/[^a-z0-9]+/g, '-').slice(0, 40)}`, act);
        line.states.push({ state: `tab ${next.title}`, ...s });
        if (s.at.split('#')[0] !== place) break; // the tab led to another page
      }
    }
    for (const s of line.states) { s.tabs = s.tabs.map((t) => t.title); delete s.more; }
    cameFrom = line.states.at(-1).at; if (/^record-inboxthread/.test(v.id)) sinceLoad = RELOAD; // the chat it opens beside the page would stay for the next ones
  } catch (e) {
    failures += 1; line.failed = clip(e.message, 300); await shoot(`failed-${v.id}`).catch(() => {});
    if (/crashed|did not answer/.test(e.message)) { await b.close().catch(() => {}); await start(); signedIn = false; }
    sinceLoad = 0;
  }
  fs.appendFileSync(LINES, `${JSON.stringify(line)}\n`);
  const last = line.states ?? []; const flags = [line.loadsLost && `${line.loadsLost.length} load(s) lost`, last.some((s) => s.toasts.length) && 'message', last.some((s) => s.skeletons) && 'skeleton', last.some((s) => s.stillOpen) && 'open request', last.some((s) => /Sorry, something went wrong/.test(s.main.join(' '))) && 'error page', last.some((s) => !s.main.length) && 'EMPTY', last.some((s) => s.withheld.length) && 'write withheld'].filter(Boolean);
  console.log(`${v.id}: ${line.failed ?? ''}${line.failed ? '' : `${last.length} state(s), quiet after ${last.map((s) => s.quietAfter ?? 'never').join('/')} ms${flags.length ? `; ${flags.join(', ')}` : ''}`}`);
}
if (signedIn) await signOut().catch(() => {});
await b.close();
console.log(`${todo.length} visits in ${Math.round((Date.now() - begun) / 60000)} min, ${failures} failed`);
process.exit(failures ? 1 : 0);
