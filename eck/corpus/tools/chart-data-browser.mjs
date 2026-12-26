// What the stock page asks again after a write (WP-099, note 33): the figures of a board, the footer of a table and the charts of a dashboard, when the page itself
// writes, when somebody else does, and after "Save". The page of the clone on 3740 in a headless browser, on an object, a board and a dashboard made for it and deleted.
//
//   bash eck/corpus/round/chart-data-browser.sh <out name> [--only board-own,...]       on the server, through `wt.sh runfree`
//
// Writes `<out>/refetch/<case>.json`: every request of the page since the beginning of the gesture, with its milliseconds after the write was sent and after it was answered.
import fs from 'node:fs';
import path from 'node:path';
import { CONTRACT_DIR, openBrowser, sleep } from './lib.mjs';
import { CALLERS, ORIGIN, as, ask, closeSessions, registerSecret, scrub, setKey } from './live-lib.mjs';

const args = process.argv.slice(2);
const flag = (n, d) => { const i = args.indexOf(`--${n}`); return i < 0 ? d : args[i + 1]; };
const out = path.join(flag('out', '/out'), 'refetch'); const work = path.join(flag('out', '/out'), '.work');
fs.mkdirSync(out, { recursive: true }); fs.mkdirSync(work, { recursive: true });
const password = fs.readFileSync(flag('password-file'), 'utf8').trim(); registerSecret(password); setKey(flag('key-file'));
const only = flag('only')?.split(',');
const META = { route: '/metadata' }; const DOCS = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'layout-writes', 'documents.json'), 'utf8'));
// the indexes of a new object are made by a job, and until then the data model takes no change
const api = async (query, variables = {}, more = META, caller = 'admin') => { for (let i = 0; ; i++) { try { return await ask(await as(caller), query, variables, more); } catch (e) { if (i === 100 || !/deferred schema operation/.test(e.message)) throw e; await sleep(8000); } } };
const records = (query, variables, caller) => api(query, variables, {}, caller);

const NAME = 'eckCdBoard';
const gone = async () => {
  for (const { node } of (await records(`{ dashboards(filter: { title: { like: "eck-cd%" } }) { edges { node { id } } } }`)).dashboards.edges) await records('mutation D($id: UUID!) { destroyDashboard(id: $id) { id } }', { id: node.id });
  const o = (await api('query O { objects(paging: { first: 300 }) { edges { node { id nameSingular } } } }')).objects.edges.map((e) => e.node).find((x) => x.nameSingular === NAME); if (o) await api('mutation D($id: UUID!) { deleteOneObject(input: { id: $id }) { id } }', { id: o.id });
};
await gone();
const object = (await api('mutation C($input: CreateOneObjectInput!) { createOneObject(input: $input) { id } }', { input: { object: { nameSingular: NAME, namePlural: `${NAME}s`, labelSingular: 'Eck cd board', labelPlural: 'Eck cd boards', icon: 'IconListNumbers', color: 'gray', isLabelSyncedWithName: false } } })).createOneObject.id;
const add = async (name, label, type, more = {}) => (await api('mutation F($input: CreateOneFieldMetadataInput!) { createOneField(input: $input) { id } }', { input: { field: { objectMetadataId: object, name, label, type, icon: 'IconAbc', isLabelSyncedWithName: false, ...more } } })).createOneField.id;
const kind = await add('kind', 'Kind', 'SELECT', { options: [['ONE', 'First', 'green'], ['TWO', 'Second', 'red']].map(([value, label, color], position) => ({ value, label, position, color })) }); const size = await add('size', 'Size', 'NUMBER');
const things = ['Alder', 'Birch', 'Cedar', 'Dogwood', 'Elm'].map((name, i) => ({ id: crypto.randomUUID(), name, kind: i < 3 ? 'ONE' : 'TWO', size: 10 ** i, position: i }));
await records('mutation T($data: [EckCdBoardCreateInput!]!) { createEckCdBoards(data: $data) { id } }', { data: things });
const board = crypto.randomUUID(); await api(DOCS.CreateView.query, { input: { id: board, name: 'eck-cd board', objectMetadataId: object, icon: 'IconList', type: 'KANBAN', mainGroupByFieldMetadataId: kind, kanbanAggregateOperation: 'SUM', kanbanAggregateOperationFieldMetadataId: size } });
const { createDashboard: dash } = await records('mutation D($d: DashboardCreateInput!) { createDashboard(data: $d) { id pageLayoutId } }', { d: { title: 'eck-cd charts' } }); const l = (await api(DOCS.FindOnePageLayout.query, { id: dash.pageLayoutId })).getPageLayout;
const widget = (title, column, configuration, row = 0) => ({ id: crypto.randomUUID(), pageLayoutTabId: l.tabs[0].id, title, type: 'GRAPH', objectMetadataId: object, position: { layoutMode: 'GRID', row, column, rowSpan: 5, columnSpan: 6 }, configuration: { aggregateFieldMetadataId: size, aggregateOperation: 'SUM', ...configuration } });
await api(DOCS.UpdatePageLayoutWithTabsAndWidgets.query, { id: l.id, input: { name: l.name, type: l.type, objectMetadataId: null, tabs: l.tabs.map((t) => ({ id: t.id, title: t.title, position: t.position, icon: t.icon, layoutMode: t.layoutMode, widgets: [
  widget('Sizes by kind', 0, { configurationType: 'BAR_CHART', primaryAxisGroupByFieldMetadataId: kind, layout: 'VERTICAL' }), widget('Kinds as a pie', 6, { configurationType: 'PIE_CHART', groupByFieldMetadataId: kind }), widget('All of the sizes', 0, { configurationType: 'AGGREGATE_CHART' }, 5)] })) } });


// the object and its dashboard are there: now the page
const end = Date.now() + 555000; const b = await openBrowser({ port: 9381 });
const all = []; const push = b.events.push; b.events.push = (...m) => { all.push(...m); return push.apply(b.events, m); };
await b.send('Network.enable', { maxPostDataSize: 1 << 22 });
const requests = () => {
  const by = new Map(); let offset;
  for (const { method, params: p } of all) {
    if (method === 'Network.requestWillBeSent') { offset = p.wallTime - p.timestamp; by.set(p.requestId, { id: p.requestId, sent: Math.round(p.wallTime * 1000), url: p.request.url, body: p.request.postData }); }
    if (method === 'Network.loadingFinished' && by.has(p.requestId)) by.get(p.requestId).answered = Math.round((p.timestamp + offset) * 1000);
  }
  return [...by.values()].filter((r) => r.url.startsWith(ORIGIN) && /^\/(graphql|metadata)/.test(new URL(r.url).pathname)).map((r) => { try { r.json = JSON.parse(r.body ?? ''); } catch { r.json = {}; } return r; });
};
const NOISE = /^(TrackAnalytics|UpdateTabPresence|GenerateFrontComponentApplicationTokenPair|OnEventSubscription)$/;
const isMutation = (r) => /(^|\n)\s*mutation\b/.test(r.json.query ?? '');
const hasText = (t) => `document.body.innerText.includes(${JSON.stringify(t)})`;
const shot = (name) => b.shot(path.join(work, `${name}.png`)).catch(() => {});
const go = async (route, ready, seconds = 90) => {
  await b.evaluate(`(() => { history.pushState({ key: crypto.randomUUID().slice(0, 8), idx: (history.state?.idx ?? 0) + 1, usr: null }, '', ${JSON.stringify(route)}); dispatchEvent(new PopStateEvent('popstate', { state: history.state })); })()`);
  if (!(await b.waitFor(hasText(ready), Math.min(seconds * 1000, end - Date.now())))) throw new Error(`${route} does not show ${ready}`);
  await b.settle({ quiet: 2500, timeout: 30000 });
};
const click = async (text, opts) => { if (!(await b.waitForText(text, 20000, opts))) throw new Error(`nothing says ${text}`); await b.click(text, opts); await sleep(700); };
const failures = [];
/** `act` returns the write of somebody else as `{ sent, answered }`, or nothing: then the first mutation of the page is the write. Everything is watched for `watch` milliseconds more. */
const gesture = async (name, title, prepare, act, { watch = 20000 } = {}) => {
  if (only && !only.includes(name)) return;
  if (Date.now() > end - 60000) { console.log(`  ${name}: no time left`); failures.push(name); return; }
  try {
    const held = await prepare?.(); const from = requests().length; await shot(`${name}-before`); const began = Date.now(); const foreign = await act(held); await sleep(watch); await shot(name);
    const list = requests().slice(from).filter((r) => !NOISE.test(r.json.operationName ?? '')); const own = foreign ? null : list.find(isMutation); const write = foreign ?? own ?? { sent: began, answered: began };
    const after = list.map((r) => ({ operation: r.json.operationName, path: new URL(r.url).pathname, ...(isMutation(r) ? { write: true } : {}), msAfterTheWriteWasSent: r.sent - write.sent, ...(write.answered ? { msAfterItsAnswer: r.sent - write.answered } : {}), tookMs: r.answered ? r.answered - r.sent : 'no answer yet', variables: r.json.variables }));
    fs.writeFileSync(path.join(out, `${name}.json`), `${JSON.stringify(scrub({ case: `refetch/${name}`, title, writeBy: foreign ? 'another session' : own ? 'the page' : 'nobody', watchedMs: watch, page: held?.figures, requests: after }), null, 1)}\n`);
    console.log(`  ${name}: ${after.map((r) => `${r.operation}@${r.msAfterItsAnswer ?? r.msAfterTheWriteWasSent}`).join(' ') || 'nothing asked'}`);
  } catch (e) { failures.push(name); console.log(`  FAILED ${name}: ${e.message}`); await shot(`failed-${name}`); }
};
/** A write through the API, by the Member, timed. */
const foreign = async (query, variables) => { const sent = Date.now(); await records(query, variables, 'member'); return { sent, answered: Date.now() }; };

try {
  const state = await b.login(ORIGIN, CALLERS.admin.email, password); if (state !== 'signed in' && !(await b.waitFor(hasText('Settings'), 60000))) throw new Error(`sign-in: ${state}`);
  const move = 'mutation U($id: UUID!, $data: EckCdBoardUpdateInput!) { updateEckCdBoard(id: $id, data: $data) { id } }'; const thing = (n) => things.find((t) => t.name === n).id;
  const openBoard = async () => { await go(`/objects/${NAME}s?viewId=${board}`, 'Alder'); return { figures: await b.evaluate('document.body.innerText.split("\\n").filter((t) => /^[\\d.,]+k?$/.test(t)).join(" ")') }; };
  const place = async (text) => { const at = await b.find(`(e) => (e.innerText || '').trim() === ${JSON.stringify(text)}`, { minX: 230, minY: 100 }); if (!at) throw new Error(`no ${text}`); return at; };
  await gesture('board-open', 'The board opened', null, async () => { await openBoard(); }, { watch: 5000 });
  await gesture('board-own', 'A card dragged to the other column', openBoard, async () => {
    const [from, to] = [await place('Alder'), await place('Dogwood')]; await b.mouse('mouseMoved', from.x, from.y, { button: 'none' }); await sleep(250); await b.mouse('mousePressed', from.x, from.y, { clickCount: 1 }); await sleep(250);
    for (let i = 1; i <= 24; i += 1) { await b.mouse('mouseMoved', from.x + ((to.x - from.x) * i) / 24, from.y + ((to.y - from.y) * i) / 24, { buttons: 1 }); await sleep(60); } await sleep(500); await b.mouse('mouseReleased', to.x, to.y, { clickCount: 1 });
  });
  await gesture('board-other', 'The same page; somebody else moves a card', openBoard, () => foreign(move, { id: thing('Birch'), data: { kind: 'TWO' } }));
  await gesture('board-other-size', 'The same page; somebody else changes the number that is summed', openBoard, () => foreign(move, { id: thing('Cedar'), data: { size: 7 } }));
  await gesture('board-other-new', 'The same page; somebody else makes a record', openBoard, () => foreign('mutation C($data: EckCdBoardCreateInput!) { createEckCdBoard(data: $data) { id } }', { data: { name: 'Fir', kind: 'ONE', size: 5 } }));

  const dashboard = async () => { await go(`/object/dashboard/${dash.id}`, 'Sizes by kind'); };
  await gesture('charts-open', 'The dashboard opened', () => go('/objects/companies', 'Companies'), dashboard, { watch: 5000 });
  await gesture('charts-other', 'The dashboard is open; somebody else changes a record its charts count', dashboard, () => foreign(move, { id: thing('Elm'), data: { size: 500 } }), { watch: 45000 });
  await gesture('charts-again', 'Another page, then the dashboard again', () => go('/objects/companies', 'Companies'), dashboard, { watch: 5000 });
  await gesture('charts-save', 'The dashboard edited (an empty tab) and saved', dashboard, async () => { await click('Edit'); await sleep(1200); await click('New Tab'); await sleep(1500); await click('Save'); await sleep(1500); if (await b.has('Save')) await click('Save'); });
  await gesture('charts-save-nothing', 'The dashboard edited, nothing changed, saved', dashboard, async () => { await click('Edit'); await sleep(1200); await click('Save'); await sleep(1500); if (await b.has('Save')) await click('Save'); });
  await gesture('charts-cancel', 'The dashboard edited and the edit given up', dashboard, async () => { await click('Edit'); await sleep(1200); await click('Cancel'); });
} catch (e) { failures.push('run'); console.log(`  FAILED: ${e.stack}`); await shot('failed-run'); }
await gone().catch((e) => { failures.push('clean'); console.log(`  not cleaned: ${e.message}`); }); await closeSessions(); b.close?.();
process.exit(failures.length ? 1 : 0);
