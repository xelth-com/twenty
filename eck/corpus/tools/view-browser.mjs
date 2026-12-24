// WP-064 stage 2b-4, acceptance 3: view editing in a REAL browser against OUR gateway alone (no Node, no reference behind it), with the demo user,
// and a SECOND signed-in session in its own browser (its own profile: its own cookies) that must see each change ARRIVE without a reload.
//
//   node eck/corpus/tools/view-browser.mjs --base http://127.0.0.1:3480 --out <dir> --password-file <file> [--shots <dir>] [--email tim@apple.dev]
//
// The gateway: native state, identity and writes on, no upstream (`first-boot-without-node.md`); a fresh copy of the store (the run edits it).
// Gestures, in order: hide a column, move a column, make a table view, rename it, make a board, change its group-by field (and back), save a
// filter and a sort, destroy each view made - and one gesture the engine refuses by name, a rename of the INDEX view "All People" (see
// `refusedIndexRename`: the stock frontend has no screen that renames an INDEX view, so the page sends its own `UpdateView` document).
// After each gesture, in BOTH sessions, what a user sees is read from the screen (the columns and their order, the view's name, the board's
// groups and their order, the filter and sort chips, the list of views in the picker) and checked
//   * against what the gesture meant, and
//   * against the order by `position` in the STATE (read through the session's own `FindAllViews`: the frontend orders by `position`).
// No reload: each page carries a marker set after its first load; a reload would lose it, and the report says so.
// `--loop <n>`: only the third gesture, n times: session 1 makes a table view, session 2 opens it and must show its columns within 10 seconds; the
// report has the frames session 2 was sent and its reads of all views. `--hold <ms>` gives the page each of those answers that much later.
// It also runs against the reference (`--base http://localhost:<port>`, a clone).
// The report (`view-browser.json`: no screenshots, no secrets) goes to --out; screenshots of every step go to --shots (default <out>/shots).
import fs from 'node:fs';
import path from 'node:path';
import { openBrowser, sleep } from './lib.mjs';
import * as H from './view-browser-lib.mjs';
import { corpusRequests, corpusFragments, buildDocs, viewToolReads, viewsRead } from './view-writes-lib.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const BASE = opt('base', 'http://127.0.0.1:3480');
const OUT = path.resolve(opt('out', ''));
if (!opt('out', '') || !opt('password-file', '')) throw new Error('usage: view-browser.mjs --base <gateway> --out <dir> --password-file <file> [--shots <dir>] [--email <demo user>]');
const SHOTS = path.resolve(opt('shots', path.join(OUT, 'shots')));
fs.mkdirSync(OUT, { recursive: true }); fs.mkdirSync(SHOTS, { recursive: true });
const LOOP = Number(opt('loop', '0')); const HOLD = Number(opt('hold', '0'));
const EMAIL = opt('email', 'tim@apple.dev');
const PASSWORD = fs.readFileSync(opt('password-file'), 'utf8').trim();
const RUN = Date.now().toString(36).slice(-4);
const NAME_T = `eck-bt-${RUN}`; const NAME_T2 = `${NAME_T}-renamed`; const NAME_B = `eck-bb-${RUN}`;

const reqs = corpusRequests();
const D = buildDocs(corpusFragments(reqs));
const READS = viewToolReads(reqs);
const ALL_VIEWS = viewsRead(READS.list);
const MINIMAL = READS.list.find((x) => x.name === 'FindMinimalMetadata');
const OBJECTS = READS.list.find((x) => x.name === 'ObjectMetadataItems');

// kept in the page: every metadata event of the live stream and every read of all views, with their times
const KEEP_FRAMES = `(() => { const real = window.fetch; window.__eckFrames = []; window.__eckReads = []; window.fetch = async (...a) => {
  const sent = Date.now(); const r = await real(...a);
  if (/"operationName":"FindManyViews"/.test(String(a[1]?.body ?? ''))) {
    const answered = Date.now(); const views = (await r.clone().json()).data?.getViews ?? [];
    await new Promise((ok) => setTimeout(ok, ${HOLD}));
    window.__eckReads.push({ sent, answered, given: Date.now(), fields: Object.fromEntries(views.map((v) => [v.name, (v.viewFields ?? []).length])) });
  }
  if (!/event-stream/.test(r.headers.get('content-type') ?? '')) return r;
  const [mine, theirs] = r.body.tee();
  (async () => { const reader = mine.getReader(); const d = new TextDecoder(); let rest = '';
    for (;;) { const { done, value } = await reader.read(); if (done) { window.__eckFrames.push({ t: Date.now(), stream: 'ended' }); return; }
      rest += d.decode(value, { stream: true }); const lines = rest.split('\\n'); rest = lines.pop();
      for (const line of lines) if (line.startsWith('data:')) { try { for (const e of JSON.parse(line.slice(5)).data.onEventSubscription.metadataEvents ?? []) window.__eckFrames.push({ t: Date.now(), what: e.type + ' ' + e.metadataName, view: e.properties?.after?.viewId ?? e.recordId, hash: e.updatedCollectionHash }); } catch { /* not a frame */ } } } })().catch(() => {});
  return new Response(theirs, { status: r.status, statusText: r.statusText, headers: r.headers });
}; })()`;

// ---- two browsers, with the console and the mutations they send --------------------------------------------------------------------------------
const mkSession = async (name, port) => {
  const b = await openBrowser({ port });
  const s = { name, b, console: [], mutations: [], ops: [], pending: new Map() };
  const orig = b.events.splice.bind(b.events);
  b.events.splice = (...a) => { // `b.settle` drains the events: take what we need on the way
    const out = orig(...a);
    for (const { method, params } of out) {
      if (method === 'Runtime.consoleAPICalled' && ['error', 'assert'].includes(params.type)) s.console.push({ type: params.type, text: params.args.map((x) => x.value ?? x.description ?? '').join(' ').slice(0, 260) });
      else if (method === 'Runtime.exceptionThrown') s.console.push({ type: 'exception', text: String(params.exceptionDetails?.exception?.description ?? params.exceptionDetails?.text).slice(0, 260) });
      else if (method === 'Log.entryAdded' && params.entry.level === 'error') s.console.push({ type: 'log', text: `${params.entry.text} ${params.entry.url ?? ''}`.slice(0, 260) });
      else if (method === 'Network.requestWillBeSent' && /^\/(metadata|graphql)$/.test(new URL(params.request.url).pathname)) {
        let j = {}; try { j = JSON.parse(params.request.postData ?? '{}'); } catch { /* not JSON */ }
        s.ops.push({ t: Date.now(), op: j.operationName ?? (/^\s*mutation\b/.test(j.query ?? '') ? '(mutation)' : '(query)') });
        if (/^\s*mutation\b/.test(j.query ?? '')) { const m = { op: j.operationName ?? '', status: null, outcome: '' }; s.mutations.push(m); s.pending.set(params.requestId, m); }
      } else if (method === 'Network.responseReceived') { const m = s.pending.get(params.requestId); if (m) m.status = params.response.status; }
      else if (method === 'Network.loadingFinished') {
        const m = s.pending.get(params.requestId);
        if (m) { s.pending.delete(params.requestId); b.send('Network.getResponseBody', { requestId: params.requestId }).then(({ body }) => { try { const e = JSON.parse(body).errors?.[0]; m.outcome = e ? `${e.extensions?.code ?? 'error'}: ${String(e.message).slice(0, 120)}` : 'ok'; } catch { m.outcome = 'not JSON'; } }).catch(() => { m.outcome = 'body not read'; }); }
      }
    }
    return out;
  };
  await b.send('Log.enable').catch(() => {});
  await b.send('Page.addScriptToEvaluateOnNewDocument', { source: KEEP_FRAMES });
  return s;
};
const S1 = await mkSession('session 1', 9392);
const S2 = await mkSession('session 2', 9393);
const sessions = [S1, S2];
const report = { run: RUN, base: BASE, names: { table: NAME_T, renamed: NAME_T2, board: NAME_B }, gestures: [], consoleErrors: {}, mutations: {}, notes: [] };
const shotN = { n: 0 };
const shot = async (s, label) => { shotN.n += 1; const f = `${String(shotN.n).padStart(2, '0')}-${s.name.replace(' ', '')}-${label}.png`; await s.b.shot(path.join(SHOTS, f)); return f; };

const signIn = async (s) => {
  const b = s.b;
  const r = await b.login(BASE, EMAIL, PASSWORD);
  if (r !== 'signed in') throw new Error(`${s.name}: sign-in: ${r}`);
  await b.settle({ quiet: 1500, timeout: 60000 });
};
const goto = async (s, p) => { // the first load of a page; sets the no-reload marker
  await s.b.send('Page.navigate', { url: `${BASE}${p}` });
  for (let i = 0; i < 120; i++) { if (await s.b.evaluate('document.querySelectorAll("[data-testid^=row-id]").length').catch(() => 0) > 5) break; await sleep(500); }
  await s.b.settle({ quiet: 1500, timeout: 30000 });
  await s.b.evaluate('window.__eckNoReload = 1');
};
const noReload = (s) => s.b.evaluate('window.__eckNoReload === 1').catch(() => false);
/** Opens an object from the left navigation (no reload) and waits for its toolbar. */
const nav = async (s, label) => { await H.closePopups(s.b); await s.b.click(label, { maxX: 220, minY: 90, byY: true }); await sleep(900); await s.b.settle({ quiet: 1500, timeout: 30000 }); await sleep(900); };

// ---- the state, as the session itself reads it ----------------------------------------------------------------------------------------------------
const gql = async (s, doc) => {
  const body = JSON.stringify({ operationName: doc.name, query: doc.query, variables: doc.variables ?? {} });
  const text = await s.b.evaluate(`fetch('/metadata', {method: 'POST', credentials: 'include', headers: {'content-type': 'application/json', 'x-twenty-session-cookie': '1'}, body: ${JSON.stringify(body)}}).then((r) => r.text())`);
  return JSON.parse(text);
};
const labelOf = {};
const loadLabels = async (s) => {
  const j = await gql(s, OBJECTS);
  const walk = (x) => { if (Array.isArray(x)) x.forEach(walk); else if (x && typeof x === 'object') { if (typeof x.id === 'string' && typeof x.label === 'string') labelOf[x.id] = x.label; Object.values(x).forEach(walk); } };
  walk(j.data);
};
const stateViews = async (s) => { const j = await gql(s, ALL_VIEWS); if (!j.data?.getViews) throw new Error(`FindAllViews: ${JSON.stringify(j).slice(0, 200)}`); return j.data.getViews; };
const byPosition = (rows) => [...rows].sort((a, b) => a.position - b.position);
const columnsByPosition = (v) => byPosition((v?.viewFields ?? []).filter((f) => f.isVisible)).map((f) => labelOf[f.fieldMetadataId] ?? f.fieldMetadataId);
const groupLabel = (g) => (g.fieldValue === '' ? 'No Value' : g.fieldValue);
const groupsByPosition = (v) => byPosition((v?.viewGroups ?? []).filter((g) => g.isVisible)).map(groupLabel);
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
const norm = (t) => String(t).toUpperCase().replace(/[^A-Z0-9]+/g, '_');

// ---- the screen of a session -------------------------------------------------------------------------------------------------------------------------------
const screen = async (s, kind) => {
  await H.closePopups(s.b);
  const out = { title: await H.viewTitle(s.b), noReload: await noReload(s) };
  if (kind === 'table') { const chips = await H.chips(s.b); out.chips = chips.filter((t) => !['Reset', 'Update view', 'Add filter', 'Add sort'].includes(t)); out.hasUpdate = chips.includes('Update view'); out.columns = await H.columns(s.b); }
  if (kind === 'board') out.groups = await H.groupsOnScreen(s.b);
  return out;
};
const picker = (s) => H.viewList(s.b);

/** Polls `read` until `ok(value)` or the time is up: the second session's change arrives with no reload. Returns { value, ms, arrived }. */
const until = async (read, ok, ms = 20000) => {
  const t0 = Date.now(); let value;
  for (;;) { value = await read(); if (ok(value)) return { value, ms: Date.now() - t0, arrived: true }; if (Date.now() - t0 > ms) return { value, ms: Date.now() - t0, arrived: false }; await sleep(500); }
};

// ---- the gestures: how they are made on the screen ---------------------------------------------------------------------------------------------------
const rowCentre = async (b, name) => (await b.evaluate(`[...document.querySelectorAll('button')].filter((e) => { const q = e.getBoundingClientRect(); return q.x > 230 && q.x < 250 && q.width > 150 && q.width < 260 && (e.innerText || '').trim() === ${JSON.stringify(name)}; }).map((e) => { const q = e.getBoundingClientRect(); return Math.round(q.y + q.height / 2); })`))[0];
const openOptions = async (b) => { await H.closePopups(b); await b.click('Options', H.TOOLBAR); await sleep(800); };
const openFields = async (b) => { await openOptions(b); await b.click('Fields', { minX: 1270, minY: 195, maxY: 225 }); await sleep(900); };
const hideColumn = async (b, label) => {
  await openFields(b);
  const row = await b.find(`(e) => e.children.length <= 3 && (e.innerText || '').trim() === ${JSON.stringify(label)}`, { minX: 1300, minY: 150 });
  if (!row) throw new Error(`fields panel: no row ${label}`);
  await b.hover(row.x + 60, row.y); await sleep(400);
  await b.clickAt(1471, row.y); await sleep(1500); await b.settle({ quiet: 1500, timeout: 30000 });
};
/** Drags a row of the Fields panel down by `dy` pixels with the mouse (the panel's own drag and drop). */
const moveColumn = async (b, label, dy) => {
  await openFields(b);
  const row = await b.find(`(e) => e.children.length <= 3 && (e.innerText || '').trim() === ${JSON.stringify(label)}`, { minX: 1300, minY: 150 });
  if (!row) throw new Error(`fields panel: no row ${label}`);
  await b.mouse('mouseMoved', row.x, row.y, { button: 'none' }); await sleep(200);
  await b.mouse('mousePressed', row.x, row.y, { clickCount: 1 }); await sleep(200);
  for (let i = 1; i <= 12; i++) { await b.mouse('mouseMoved', row.x, row.y + (dy * i) / 12, { buttons: 1 }); await sleep(60); }
  await sleep(300);
  await b.mouse('mouseReleased', row.x, row.y + dy, { clickCount: 1 }); await sleep(1500); await b.settle({ quiet: 1500, timeout: 30000 });
};
const addView = async (s, name, type) => {
  const b = s.b;
  const l = await H.openPicker(b);
  if (!l.includes('Add view')) throw new Error(`addView: no "Add view" in ${JSON.stringify(l)}`);
  await b.click('Add view', { maxX: 440, minY: 100, maxY: 300 }); await sleep(1000);
  await b.evaluate("(() => { const i = [...document.querySelectorAll('input')].filter((e) => e.type === 'text' || !e.type).pop(); if (i) { i.focus(); i.select(); } })()");
  await b.send('Input.insertText', { text: name }); await sleep(300);
  const want = type === 'table' ? 'Table' : 'Kanban';
  if (!(await b.has(want, { minX: 240, maxX: 440, minY: 180, maxY: 215 }))) { // the type menu: the dialog's default is not the one wanted
    const have = type === 'table' ? 'Kanban' : 'Table';
    await b.click(have, { minX: 240, maxX: 440, minY: 180, maxY: 215 }); await sleep(700);
    await b.click(want, { minX: 240, maxX: 440, minY: 215, maxY: 330 }); await sleep(600);
  }
  const create = await b.find("(e) => e.tagName === 'BUTTON' && (e.innerText || '').trim() === 'Create'", { minX: 230, maxX: 450, minY: 200, maxY: 400 });
  if (!create) throw new Error('addView: no Create button');
  await b.clickAt(create.x, create.y); await sleep(2500); await b.settle({ quiet: 1500, timeout: 30000 }); await sleep(500);
};
const renameView = async (s, from, to) => {
  const b = s.b;
  await H.openPicker(b);
  const y = await rowCentre(b, from); if (y === undefined) throw new Error(`rename: no row ${from}`);
  await b.hover(300, y); await sleep(400); await b.clickAt(414, y); await sleep(800);
  await b.click('Edit', { minX: 420, minY: y + 15, maxY: y + 90 }); await sleep(900);
  await b.evaluate("(() => { const a = document.activeElement; if (a.tagName === 'INPUT') a.select(); })()");
  await b.send('Input.insertText', { text: to }); await sleep(300);
  await b.enter(); await sleep(2000); await b.settle({ quiet: 1500, timeout: 30000 });
};
const deleteView = async (s, name) => {
  const b = s.b;
  await H.openPicker(b);
  const y = await rowCentre(b, name); if (y === undefined) throw new Error(`delete: no row ${name}`);
  await b.hover(300, y); await sleep(400); await b.clickAt(414, y); await sleep(800);
  await b.click('Delete', { minX: 420, minY: y + 45, maxY: y + 120 }); await sleep(1500); await b.settle({ quiet: 1500, timeout: 30000 }); await sleep(1500);
};
const setGroupBy = async (b, field) => {
  await openOptions(b);
  await b.click('Group', { minX: 1270, minY: 235, maxY: 260 }); await sleep(800);
  await b.click('Group by', { minX: 1300, minY: 125, maxY: 150 }); await sleep(800);
  await b.click(field, { minX: 1300, minY: 160, maxY: 300 }); await sleep(2500); await b.settle({ quiet: 1500, timeout: 30000 });
};
const saveFilter = async (b, field, text) => {
  await H.closePopups(b);
  await b.click('Filter', H.TOOLBAR); await sleep(900);
  const row = await b.find(`(e) => e.children.length <= 3 && (e.innerText || '').trim() === ${JSON.stringify(field)}`, { minX: 1050, maxX: 1300, minY: 150 });
  if (!row) throw new Error(`filter: no field ${field}`);
  await b.clickAt(row.x, row.y); await sleep(600);
  await b.typeSlowly(text); await sleep(1500); await b.settle({ quiet: 1200, timeout: 20000 });
  await b.escape(); await sleep(600);
  await b.click('Update view', { minX: 1300, minY: 85, maxY: 110 }); await sleep(2500); await b.settle({ quiet: 1500, timeout: 30000 });
};
const saveSort = async (b, field) => {
  await H.closePopups(b);
  await b.click('Sort', H.TOOLBAR); await sleep(900);
  const row = await b.find(`(e) => e.children.length <= 3 && (e.innerText || '').trim() === ${JSON.stringify(field)}`, { minX: 1050, maxX: 1300, minY: 150, maxY: 300 });
  if (!row) throw new Error(`sort: no field ${field}`);
  await b.clickAt(row.x, row.y); await sleep(1500); await b.settle({ quiet: 1200, timeout: 20000 });
  await b.escape(); await sleep(500);
  await b.click('Update view', { minX: 1300, minY: 85, maxY: 110 }); await sleep(2500); await b.settle({ quiet: 1500, timeout: 30000 });
};

/** The page reads all views when a view arrives by event, and its answer replaces the columns: one that left the server before the columns were made
 * and reached the page after their events leaves the table blank until a reload. The stock frontend, seen on the reference too (`--loop 3 --hold 3000`).
 * True only when the page's own log shows it: every column event came, and after the last of them an answer with fewer columns. */
const wipedByOldRead = async (s, name, wanted, t0) => {
  const columns = (await s.b.evaluate('window.__eckFrames')).filter((x) => x.t >= t0 && x.what === 'CREATED viewField');
  const reads = (await s.b.evaluate('window.__eckReads')).filter((x) => x.sent >= t0);
  const last = Math.max(...columns.map((x) => x.t));
  return columns.length >= wanted && reads.some((x) => x.fields[name] < wanted && x.given >= last) && { columnEvents: columns.length, lastColumnEvent: last - t0, reads: reads.map((x) => ({ sent: x.sent - t0, answered: x.answered - t0, given: x.given - t0, columns: x.fields[name] ?? null })) };
};

// ---- the record of a gesture -------------------------------------------------------------------------------------------------------------------------------
const check = (rec, name, ok, detail) => { rec.checks.push({ name, ok: !!ok, ...(detail !== undefined ? { detail } : {}) }); if (!ok) rec.failed = true; console.log(`    ${ok ? 'ok  ' : 'FAIL'} ${name}${ok || detail === undefined ? '' : ' - ' + JSON.stringify(detail).slice(0, 220)}`); };
const begin = (id, meant) => { console.log(`[${id}] ${meant}`); return { id, meant, t0: Date.now(), checks: [], screens: {}, shots: [] }; };
/** The operations a session sent since the gesture began (name x count): what it asked the gateway for after the change. */
const asked = (s, g) => { const m = {}; for (const o of s.ops.filter((x) => x.t >= g.t0)) m[o.op] = (m[o.op] ?? 0) + 1; return m; };
/** The screen did not follow live: switch to another view and back IN THE APP (no reload) and read the chips again; what the session asked for is recorded. */
const reselect = async (s, g, name, want) => {
  const other = (await picker(s)).find((n) => n !== name && n !== 'Add view');
  await H.selectView(s.b, other);
  const t0 = Date.now();
  await H.selectView(s.b, name);
  const x = await screen(s, 'table');
  g.s2AfterReselect = { chips: x.chips, noReload: x.noReload, asked: asked(s, { t0 }) };
  const viewAsks = (m) => Object.keys(m ?? {}).filter((k) => /View|Metadata|Minimal/.test(k));
  check(g, 'session 2 (never reloaded, asked the gateway for no view and no metadata): after switching to another view and back in the app the saved chips are there - the change had arrived in its store', same(x.chips, want) && x.noReload && viewAsks(g.s2Asked).length === 0 && viewAsks(g.s2AfterReselect.asked).length === 0, { chips: x.chips, askedDuringTheGesture: g.s2Asked, askedWhileSwitching: g.s2AfterReselect.asked });
};
let ALL_PEOPLE = '';
const viewIn = (views, name) => views.find((v) => v.name === name);

try {
  await signIn(S1); await signIn(S2);
  await goto(S1, '/objects/people'); await goto(S2, '/objects/people');
  await loadLabels(S1);
  const start = await stateViews(S1);
  report.startViews = start.length;
  const startIds = new Set(start.map((v) => v.id));
  // the same view on both screens: the picker's "All People" (a table view; the INDEX view of the same name is not in the picker)
  for (const s of sessions) await H.selectView(s.b, 'All People');
  ALL_PEOPLE = decodeURIComponent((await S1.b.path()).split('viewId=')[1] ?? '');
  const startShot = [await shot(S1, '00-start'), await shot(S2, '00-start')];
  { const a = await screen(S1, 'table'); const c = await screen(S2, 'table'); report.start = { s1: a, s2: c, shots: startShot }; }

  if (LOOP) {
    report.loop = [];
    for (let i = 0; i < LOOP; i++) {
      const name = `eck-l${i}-${RUN}`; const t0 = Date.now();
      await addView(S1, name, 'table'); const made = Date.now() - t0;
      const seen = await until(() => picker(S2), (l) => l.includes(name)); const listed = Date.now() - t0;
      await H.selectView(S2.b, name); const opened = Date.now() - t0;
      const c = await until(() => H.columns(S2.b), (x) => x.length > 0, 10000);
      const want = columnsByPosition(viewIn(await stateViews(S1), name));
      const frames = {};
      for (const f of (await S2.b.evaluate('window.__eckFrames')).filter((x) => x.t >= t0)) (frames[f.what ?? f.stream] ??= []).push(f.t - t0);
      const turn = { made, listed: seen.arrived && listed, opened, columns: c.value, want, ok: same(c.value, want), frames: Object.fromEntries(Object.entries(frames).map(([k, v]) => [k, `${v.length} in ${Math.min(...v)}..${Math.max(...v)} ms`])), reads: (await S2.b.evaluate('window.__eckReads')).filter((x) => x.sent >= t0).map((x) => `sent ${x.sent - t0}, answered ${x.answered - t0}, given ${x.given - t0}, columns of the view in it: ${x.fields[name] ?? 'no view'}`) };
      report.loop.push(turn); if (!turn.ok) await shot(S2, `loop-${i}`);
      console.log(`${turn.ok ? 'ok  ' : 'FAIL'} ${i} ${JSON.stringify(turn)}`);
      await deleteView(S1, name);
    }
  } else {
  // --- 1. hide a column ---
  {
    const g = begin('hide-column', 'hide the column "Job Title" of "All People"'); report.gestures.push(g);
    const before = await screen(S1, 'table');
    await hideColumn(S1.b, 'Job Title');
    const v = (await stateViews(S1)).find((x) => x.id === ALL_PEOPLE);
    const want = before.columns.filter((c) => c !== 'Job Title');
    const a1 = await screen(S1, 'table'); g.screens.s1 = a1;
    const a2 = await until(() => screen(S2, 'table'), (x) => same(x.columns, want)); g.screens.s2 = a2.value; g.arrivedMs = a2.ms;
    g.shots.push(await shot(S1, 'hide'), await shot(S2, 'hide'));
    check(g, 'session 1: the column is gone, the others as before', same(a1.columns, want), { before: before.columns, after: a1.columns });
    check(g, 'session 2: the change arrived with no reload', a2.arrived && a2.value.noReload, { columns: a2.value.columns, ms: a2.ms });
    check(g, 'state: the field is hidden', v.viewFields.some((f) => labelOf[f.fieldMetadataId] === 'Job Title' && !f.isVisible));
    check(g, 'screen order = order by position (both sessions)', same(a1.columns, columnsByPosition(v)) && same(a2.value.columns, columnsByPosition(v)), { state: columnsByPosition(v) });
  }
  // --- 2. move a column ---
  {
    const g = begin('move-column', 'move the column "Emails" down by one place (drag in Options > Fields)'); report.gestures.push(g);
    const before = await screen(S1, 'table');
    await moveColumn(S1.b, 'Emails', 60);
    const v = (await stateViews(S1)).find((x) => x.id === ALL_PEOPLE);
    const a1 = await screen(S1, 'table'); g.screens.s1 = a1;
    const i = before.columns.indexOf('Emails');
    const want = [...before.columns]; want.splice(i, 1); want.splice(i + 1, 0, 'Emails');
    const a2 = await until(() => screen(S2, 'table'), (x) => same(x.columns, a1.columns)); g.screens.s2 = a2.value; g.arrivedMs = a2.ms;
    g.shots.push(await shot(S1, 'move'), await shot(S2, 'move'));
    check(g, 'session 1: "Emails" moved down one place', same(a1.columns, want), { before: before.columns, after: a1.columns });
    check(g, 'session 2: the change arrived with no reload', a2.arrived && a2.value.noReload, { columns: a2.value.columns, ms: a2.ms });
    check(g, 'screen order = order by position (both sessions)', same(a1.columns, columnsByPosition(v)) && same(a2.value.columns, columnsByPosition(v)), { state: columnsByPosition(v) });
  }
  // --- 3. make a table view ---
  {
    const g = begin('make-table-view', `make a table view "${NAME_T}" on People`); report.gestures.push(g);
    const listBefore = await picker(S2);
    await addView(S1, NAME_T, 'table');
    const a1 = (await until(() => screen(S1, 'table'), (x) => x.title === NAME_T)).value; g.screens.s1 = a1;
    const l1 = await picker(S1);
    const a2 = await until(() => picker(S2), (l) => l.includes(NAME_T)); g.screens.s2 = { views: a2.value, noReload: await noReload(S2), before: listBefore }; g.arrivedMs = a2.ms;
    g.shots.push(await shot(S1, 'table-view'), await shot(S2, 'table-view'));
    const views = await stateViews(S1); const v = viewIn(views, NAME_T);
    check(g, 'session 1: the new view is open, named as made', a1.title === NAME_T, a1.title);
    check(g, 'session 1: its list has it', l1.includes(NAME_T), l1);
    check(g, 'session 2: the view arrived in its list with no reload', a2.arrived && g.screens.s2.noReload, a2.value);
    check(g, 'state: a TABLE view with the name and its columns', v && v.type === 'TABLE' && (v.viewFields ?? []).length > 0, v && { type: v.type, fields: v.viewFields.length });
    check(g, 'session 1: its columns = order by position', same(a1.columns, columnsByPosition(v)), { screen: a1.columns, state: columnsByPosition(v) });
    // session 2 opens it (a switch in the app, not a reload) and reads its columns
    await H.selectView(S2.b, NAME_T);
    let c2 = await screen(S2, 'table');
    g.wipedByOldRead = c2.columns.length === 0 && (await wipedByOldRead(S2, NAME_T, v.viewFields.length, g.t0));
    if (g.wipedByOldRead) {
      report.notes.push('make-table-view: session 2 was reloaded, its own older read of the views had wiped the columns (see `wipedByOldRead`)');
      await goto(S2, await S2.b.path()); c2 = await screen(S2, 'table');
    }
    g.screens.s2opened = c2;
    check(g, 'session 2: the view opened, its columns = order by position', c2.title === NAME_T && same(c2.columns, columnsByPosition(v)), { screen: c2.columns, state: columnsByPosition(v) });
  }
  // --- 4. rename it ---
  {
    const g = begin('rename-view', `rename "${NAME_T}" to "${NAME_T2}" (the picker: More options > Edit)`); report.gestures.push(g);
    await renameView(S1, NAME_T, NAME_T2);
    const a1 = await screen(S1, 'table'); g.screens.s1 = a1;
    const l1 = await picker(S1);
    const a2 = await until(() => screen(S2, 'table'), (x) => x.title === NAME_T2); g.screens.s2 = a2.value; g.arrivedMs = a2.ms;
    const l2 = await picker(S2); g.screens.s2.views = l2;
    g.shots.push(await shot(S1, 'rename'), await shot(S2, 'rename'));
    const v = viewIn(await stateViews(S1), NAME_T2);
    check(g, 'session 1: the title and the list say the new name', a1.title === NAME_T2 && l1.includes(NAME_T2) && !l1.includes(NAME_T), { title: a1.title, list: l1 });
    check(g, 'session 2: the title and the list changed with no reload', a2.arrived && a2.value.noReload && l2.includes(NAME_T2) && !l2.includes(NAME_T), { title: a2.value.title, list: l2 });
    check(g, 'state: the view carries the new name', !!v);
  }
  // --- 5. make a board ---
  {
    await nav(S1, 'Opportunities'); await nav(S2, 'Opportunities');
    const g = begin('make-board', `make a board "${NAME_B}" on Opportunities (grouped by Stage)`); report.gestures.push(g);
    const listBefore = await picker(S2);
    await addView(S1, NAME_B, 'board');
    const a1 = (await until(() => screen(S1, 'board'), (x) => x.title === NAME_B)).value; g.screens.s1 = a1;
    const l1 = await picker(S1);
    const a2 = await until(() => picker(S2), (l) => l.includes(NAME_B)); g.screens.s2 = { views: a2.value, noReload: await noReload(S2), before: listBefore }; g.arrivedMs = a2.ms;
    g.shots.push(await shot(S1, 'board'), await shot(S2, 'board'));
    const views = await stateViews(S1); const v = viewIn(views, NAME_B);
    check(g, 'session 1: the board is open, named as made', a1.title === NAME_B && l1.includes(NAME_B), { title: a1.title });
    check(g, 'session 2: the view arrived in its list with no reload', a2.arrived && g.screens.s2.noReload, a2.value);
    check(g, 'state: a KANBAN view grouped by a field', v && v.type === 'KANBAN' && !!v.mainGroupByFieldMetadataId, v && { type: v.type, group: labelOf[v.mainGroupByFieldMetadataId] });
    check(g, 'session 1: the groups on the screen = groups by position', same(a1.groups.map(norm), groupsByPosition(v).map(norm)), { screen: a1.groups, state: groupsByPosition(v) });
    await H.selectView(S2.b, NAME_B);
    const c2 = await screen(S2, 'board'); g.screens.s2opened = c2;
    check(g, 'session 2: the board opened, its groups = groups by position', c2.title === NAME_B && same(c2.groups.map(norm), groupsByPosition(v).map(norm)), { screen: c2.groups, state: groupsByPosition(v) });
  }
  // --- 6. change the group-by field (and back) ---
  for (const [field, id] of [['Owner', 'group-by-owner'], ['Stage', 'group-by-stage']]) {
    const g = begin(id, `change the board's group-by field to ${field} (Options > Group > Group by)`); report.gestures.push(g);
    const before = await screen(S1, 'board');
    await setGroupBy(S1.b, field);
    const views = await stateViews(S1); const v = viewIn(views, NAME_B);
    const a1 = await screen(S1, 'board'); g.screens.s1 = a1; g.screens.before = before;
    const a2 = await until(() => screen(S2, 'board'), (x) => same(x.groups, a1.groups)); g.screens.s2 = a2.value; g.arrivedMs = a2.ms;
    g.shots.push(await shot(S1, id), await shot(S2, id));
    check(g, `state: the group-by field is ${field}`, labelOf[v.mainGroupByFieldMetadataId] === field, labelOf[v.mainGroupByFieldMetadataId]);
    check(g, 'session 1: the groups on the screen = groups by position', same(a1.groups.map(norm), groupsByPosition(v).map(norm)), { screen: a1.groups, state: groupsByPosition(v) });
    check(g, 'session 2: the same groups in the same order, with no reload', a2.arrived && a2.value.noReload && same(a2.value.groups.map(norm), groupsByPosition(v).map(norm)), { screen: a2.value.groups, state: groupsByPosition(v) });
    check(g, 'the groups changed with the field', !same(a1.groups, before.groups), { before: before.groups, after: a1.groups });
  }
  // --- 7. save a filter and a sort ---
  {
    await nav(S1, 'People'); await nav(S2, 'People');
    await H.selectView(S1.b, NAME_T2); await H.selectView(S2.b, NAME_T2);
    const g = begin('save-filter', 'save a filter "Job Title contains Engineer" (Filter, then Update view)'); report.gestures.push(g);
    await saveFilter(S1.b, 'Job Title', 'Engineer');
    const v = viewIn(await stateViews(S1), NAME_T2);
    const a1 = await screen(S1, 'table'); g.screens.s1 = a1;
    const a2 = await until(() => screen(S2, 'table'), (x) => same(x.chips, a1.chips)); g.screens.s2 = a2.value; g.arrivedMs = a2.ms;
    g.shots.push(await shot(S1, 'filter'), await shot(S2, 'filter'));
    check(g, 'session 1: a chip "Job Title : Engineer", nothing left to save', a1.chips.some((c) => /Job Title/.test(c)) && a1.chips.some((c) => /Engineer/.test(c)) && !a1.hasUpdate, a1.chips);
    g.liveOnOpenScreen = { arrived: a2.arrived, chips: a2.value.chips, hasUpdate: a2.value.hasUpdate }; console.log(`    note session 2's open screen followed live: ${a2.arrived} (chips ${JSON.stringify(a2.value.chips)})`);
    g.s2Asked = asked(S2, g);
    if (!a2.arrived) await reselect(S2, g, NAME_T2, a1.chips);
    check(g, 'state: one filter on Job Title, CONTAINS "Engineer"', v.viewFilters.length === 1 && labelOf[v.viewFilters[0].fieldMetadataId] === 'Job Title' && v.viewFilters[0].operand === 'CONTAINS' && v.viewFilters[0].value === 'Engineer', v.viewFilters);
  }
  {
    const g = begin('save-sort', 'save a sort on "Name" (Sort, then Update view)'); report.gestures.push(g);
    await saveSort(S1.b, 'Name');
    const v = viewIn(await stateViews(S1), NAME_T2);
    const a1 = await screen(S1, 'table'); g.screens.s1 = a1;
    const a2 = await until(() => screen(S2, 'table'), (x) => same(x.chips, a1.chips)); g.screens.s2 = a2.value; g.arrivedMs = a2.ms;
    g.shots.push(await shot(S1, 'sort'), await shot(S2, 'sort'));
    check(g, 'session 1: a sort chip on Name next to the filter chip, nothing left to save', a1.chips.some((c) => /Name/.test(c)) && a1.chips.some((c) => /Engineer/.test(c)) && !a1.hasUpdate, a1.chips);
    g.liveOnOpenScreen = { arrived: a2.arrived, chips: a2.value.chips, hasUpdate: a2.value.hasUpdate }; console.log(`    note session 2's open screen followed live: ${a2.arrived} (chips ${JSON.stringify(a2.value.chips)})`);
    g.s2Asked = asked(S2, g);
    if (!a2.arrived) await reselect(S2, g, NAME_T2, a1.chips);
    check(g, 'state: one sort on Name, ascending', v.viewSorts.length === 1 && labelOf[v.viewSorts[0].fieldMetadataId] === 'Name' && v.viewSorts[0].direction === 'ASC', v.viewSorts);
  }
  // --- 8. destroy each view made ---
  {
    const g = begin('destroy-table-view', `destroy "${NAME_T2}" (the picker: More options > Delete)`); report.gestures.push(g);
    await deleteView(S1, NAME_T2);
    const views = await stateViews(S1);
    const l1 = await picker(S1);
    const a2 = await until(() => picker(S2), (l) => !l.includes(NAME_T2)); g.screens.s2 = { views: a2.value, noReload: await noReload(S2), title: await H.viewTitle(S2.b) }; g.arrivedMs = a2.ms;
    g.screens.s1 = { views: l1, title: await H.viewTitle(S1.b) };
    g.shots.push(await shot(S1, 'destroy-table'), await shot(S2, 'destroy-table'));
    check(g, 'session 1: the view is not in its list', !l1.includes(NAME_T2), l1);
    check(g, 'session 2: the view left its list with no reload', a2.arrived && g.screens.s2.noReload, a2.value);
    check(g, 'state: the view and its rows are gone', !viewIn(views, NAME_T2));
  }
  {
    await nav(S1, 'Opportunities'); await nav(S2, 'Opportunities');
    await H.selectView(S1.b, NAME_B); await H.selectView(S2.b, NAME_B);
    const g = begin('destroy-board', `destroy "${NAME_B}" (the picker: More options > Delete), both sessions looking at it`); report.gestures.push(g);
    await deleteView(S1, NAME_B);
    const views = await stateViews(S1);
    const l1 = await picker(S1);
    const a2 = await until(() => picker(S2), (l) => !l.includes(NAME_B)); g.screens.s2 = { views: a2.value, noReload: await noReload(S2), title: await H.viewTitle(S2.b) }; g.arrivedMs = a2.ms;
    g.screens.s1 = { views: l1, title: await H.viewTitle(S1.b) };
    g.shots.push(await shot(S1, 'destroy-board'), await shot(S2, 'destroy-board'));
    check(g, 'session 1: the board is not in its list', !l1.includes(NAME_B), l1);
    check(g, 'session 2: the board left its list with no reload', a2.arrived && g.screens.s2.noReload, a2.value);
    check(g, 'state: the view and its groups are gone', !viewIn(views, NAME_B));
  }
  // --- 9. the engine refuses by name: a rename of the INDEX view "All People" ---
  {
    const g = begin('refused-index-rename', 'rename the INDEX view "All People" (refused by name; the stock frontend has no screen for it, so the page sends its own UpdateView document)'); report.gestures.push(g);
    await nav(S1, 'People');
    const before = await stateViews(S1);
    const index = before.find((v) => v.key === 'INDEX' && v.name === 'All People');
    const minimalBefore = (await gql(S1, MINIMAL)).data.minimalMetadata;
    // what the user sees on the INDEX view's own screen (reached by its address, which the app accepts) before ...
    await S1.b.send('Page.navigate', { url: `${BASE}/objects/people?viewId=${index.id}` });
    for (let i = 0; i < 120; i++) { if (await S1.b.evaluate('document.querySelectorAll("[data-testid^=row-id]").length').catch(() => 0) > 5) break; await sleep(500); }
    await S1.b.settle({ quiet: 1500, timeout: 30000 }); await S1.b.evaluate('window.__eckNoReload = 1');
    const options = await (async () => { await H.closePopups(S1.b); await S1.b.click('Options', H.TOOLBAR); await sleep(700); const t = (await H.leaves(S1.b, { x0: 1260, x1: 1500, y0: 90, y1: 400 })).filter((x) => x[0] < 1380 && x[1] > 95).map((x) => x[2]); await H.closePopups(S1.b); return t; })();
    const rowMenu = await (async () => { await H.openPicker(S1.b); const y = await rowCentre(S1.b, 'All People'); await S1.b.hover(300, y); await sleep(400); await S1.b.clickAt(414, y); await sleep(700); const t = (await H.leaves(S1.b, { x0: 400, x1: 700, y0: y + 10, y1: y + 140 })).map((x) => x[2]).filter((x) => /^(Add to Favorite|Edit|Delete|Remove)/.test(x)); await H.closePopups(S1.b); return t; })();
    const titleBefore = await H.viewTitle(S1.b); const listBefore2 = await picker(S2);
    g.shots.push(await shot(S1, 'index-before'));
    const doc = { ...D.UpdateView, variables: { id: index.id, input: { name: 'All People (renamed by the browser)' } } };
    const answer = await gql(S1, doc);
    await sleep(2500);
    const after = await stateViews(S1);
    const minimalAfter = (await gql(S1, MINIMAL)).data.minimalMetadata;
    const titleAfter = await H.viewTitle(S1.b); const listAfter2 = await picker(S2);
    g.shots.push(await shot(S1, 'index-after'), await shot(S2, 'index-after'));
    const e = answer.errors?.[0];
    g.answer = { code: e?.extensions?.code ?? null, message: e ? String(e.message).slice(0, 300) : null, data: answer.data };
    g.screens = { options: options, rowMenuOfTheIndexView: rowMenu, title: { before: titleBefore, after: titleAfter }, session2List: { before: listBefore2, after: listAfter2 } };
    const idx = (vs) => JSON.stringify(vs.find((v) => v.id === index.id));
    check(g, 'the answer is a refusal by name (eck_unsupported) and carries no view', e?.extensions?.code === 'eck_unsupported' && !answer.data?.updateView, g.answer);
    check(g, 'state: the INDEX view is exactly as it was (every key, children included)', idx(before) === idx(after));
    check(g, 'state: every view is as it was', JSON.stringify(before) === JSON.stringify(after));
    check(g, 'state: the collection hashes did not move', JSON.stringify(minimalBefore.collectionHashes) === JSON.stringify(minimalAfter.collectionHashes));
    check(g, 'screens: the title and session 2\'s list did not change', titleBefore === titleAfter && same(listBefore2, listAfter2), g.screens);
  }
  }
  // --- the end: what the run left in the state ---
  const end = await stateViews(S1);
  const endIds = new Set(end.map((v) => v.id));
  report.left = {
    made_and_still_there: end.filter((v) => !startIds.has(v.id)).map((v) => ({ name: v.name, type: v.type, key: v.key })),
    gone: start.filter((v) => !endIds.has(v.id)).map((v) => v.name),
    note: 'views the run made that are still in the state (including any the frontend made by itself, e.g. a default view after the last view of an object was destroyed)',
  };
  report.noReloadEverywhere = (await noReload(S1)) && (await noReload(S2));
  for (const s of sessions) await s.b.evaluate("fetch('/metadata', {method: 'POST', credentials: 'include', headers: {'content-type': 'application/json', 'x-twenty-session-cookie': '1'}, body: JSON.stringify({query: 'mutation { signOut }'})}).then((r) => r.status)").catch(() => null);
  await sleep(500);
} catch (e) {
  report.error = String(e.stack ?? e).slice(0, 800);
  console.error(report.error);
  for (const s of sessions) await shot(s, 'error').catch(() => {});
} finally {
  for (const s of sessions) {
    report.consoleErrors[s.name] = s.console;
    report.mutations[s.name] = s.mutations;
  }
  report.failed = [...report.gestures.filter((g) => g.failed).map((g) => g.id), ...(report.loop ?? []).flatMap((x, i) => (x.ok ? [] : [`loop ${i}`]))];
  fs.writeFileSync(path.join(OUT, 'view-browser.json'), `${JSON.stringify(report, null, 1)}\n`);
  for (const s of sessions) { try { await s.b.close(); } catch { /* closed */ } }
}
console.log(`gestures ${report.gestures.length}, failed ${report.failed.length ? report.failed.join(',') : 'none'}, console errors ${S1.console.length} + ${S2.console.length}`);
process.exit(report.failed.length || report.error ? 1 : 0);
