// What the stock page sends when a layout, a dashboard, the command menu or a creation form is edited (WP-099): the page of the clone on 3740,
// signed in as its administrator, driven in a headless browser.
//
//   bash eck/corpus/round/layout-writes-browser.sh <out name> [--only record-page,form,...]       on the server, through `wt.sh runfree`
//
// Writes `<out>/browser/<case>.json`: every mutation of the gesture whole with its answer, in the order it was sent, and the names of the other operations.
// Each case puts back what it changed through the API.
import fs from 'node:fs';
import path from 'node:path';
import { openBrowser, sleep } from './lib.mjs';
import { DOCS } from './layout-writes-lib.mjs';
import { CALLERS, ORIGIN, as, ask, closeSessions, registerSecret, scrub, setKey } from './live-lib.mjs';

const args = process.argv.slice(2);
const flag = (n, d) => { const i = args.indexOf(`--${n}`); return i < 0 ? d : args[i + 1]; };
const out = path.join(flag('out', '/out'), 'browser'); const work = path.join(flag('out', '/out'), '.work');
fs.mkdirSync(out, { recursive: true }); fs.mkdirSync(work, { recursive: true });
const password = fs.readFileSync(flag('password-file'), 'utf8').trim(); registerSecret(password); setKey(flag('key-file'));
const only = flag('only')?.split(',');
const end = Date.now() + 555000;
const META = { route: '/metadata' };
const PREFIX = 'eck-lw';
const api = async (query, variables = {}, more = META) => ask(await as('admin'), query, variables, more);

const b = await openBrowser({ port: 9380 });
const all = []; const push = b.events.push; b.events.push = (...m) => { all.push(...m); return push.apply(b.events, m); };
await b.send('Network.enable', { maxPostDataSize: 1 << 22 });
const requests = () => {
  const by = new Map();
  for (const { method, params: p } of all) {
    if (method === 'Network.requestWillBeSent') by.set(p.requestId, { id: p.requestId, t: p.timestamp, url: p.request.url, body: p.request.postData, status: null });
    if (method === 'Network.responseReceived' && by.has(p.requestId)) by.get(p.requestId).status = p.response.status;
  }
  return [...by.values()].filter((r) => r.url.startsWith(ORIGIN) && /^\/(graphql|metadata)/.test(new URL(r.url).pathname)).map((r) => { try { r.json = JSON.parse(r.body ?? ''); } catch { r.json = {}; } return r; });
};
const NOISE = /^(TrackAnalytics|UpdateTabPresence|GenerateFrontComponentApplicationTokenPair|AddQueryToEventStream|RemoveQueryFromEventStream|OnEventSubscription)$/;
const hasText = (t) => `document.body.innerText.includes(${JSON.stringify(t)})`;
const shot = (name) => b.shot(path.join(work, `${name}.png`)).catch(() => {});
const go = async (route, ready, seconds = 90) => {
  await b.evaluate(`(() => { history.pushState({ key: crypto.randomUUID().slice(0, 8), idx: (history.state?.idx ?? 0) + 1, usr: null }, '', ${JSON.stringify(route)}); dispatchEvent(new PopStateEvent('popstate', { state: history.state })); })()`);
  if (!(await b.waitFor(hasText(ready), Math.min(seconds * 1000, end - Date.now())))) throw new Error(`${route} does not show ${ready}`);
  await b.settle({ quiet: 1500, timeout: 20000 });
};
const click = async (text, opts) => { if (!(await b.waitForText(text, 20000, opts))) throw new Error(`nothing says ${text}`); const p = await b.click(text, opts); await sleep(700); return p; };
const button = async (selector) => { if (!(await b.waitFor(`!!document.querySelector(${JSON.stringify(selector)})`, 20000))) throw new Error(`nothing matches ${selector}`); await b.clickSelector(selector); await sleep(700); };
/** The first click may only end the editing of a title, or close a menu. */
const save = async () => { await click('Save'); await sleep(1500); if (await b.has('Save')) await click('Save'); };
const quiet = () => b.settle({ quiet: 3000, timeout: 30000 });
// a document may begin with its fragments
const isMutation = (r) => /(^|\n)\s*mutation\b/.test(r.json.query ?? '');
const failures = [];
/** One gesture: `body` acts, and every mutation sent since its beginning is kept. */
const gesture = async (name, title, prepare, body, after) => {
  if (only && !only.includes(name)) return;
  if (Date.now() > end) { console.log(`  ${name}: no time left`); failures.push(name); return; }
  try {
    const held = await prepare(); const from = requests().length; await body(held); await quiet(); await shot(name);
    const list = requests().slice(from).filter((r) => !NOISE.test(r.json.operationName ?? '')); const sent = [];
    for (const r of list) if (isMutation(r)) { let answer; try { answer = JSON.parse((await b.send('Network.getResponseBody', { requestId: r.id })).body); } catch { answer = 'not held by the browser'; } sent.push({ path: new URL(r.url).pathname, operation: r.json.operationName, variables: r.json.variables, status: r.status, answer }); }
    fs.writeFileSync(path.join(out, `${name}.json`), `${JSON.stringify(scrub({ case: `browser/${name}`, title, address: await b.path(), sent, otherOperations: list.filter((r) => !isMutation(r)).map((r) => r.json.operationName ?? '?') }), null, 1)}\n`);
    console.log(`  ${name}: ${sent.map((s) => `${s.operation}${s.answer?.errors ? '!' : ''}`).join(' ') || 'no mutation'}`);
    await after?.(held, sent);
  } catch (e) { failures.push(name); console.log(`  FAILED ${name}: ${e.message}`); await shot(`failed-${name}`); b.send('Page.navigate', { url: `${ORIGIN}/objects/rockets` }).catch(() => {}); await sleep(3000); await b.send('Page.handleJavaScriptDialog', { accept: true }).catch(() => {}); await b.waitFor(hasText('Rockets'), 60000); }
};

try {
  const state = await b.login(ORIGIN, CALLERS.admin.email, password); if (state !== 'signed in' && !(await b.waitFor(hasText('Settings'), 60000))) throw new Error(`sign-in: ${state}`);
  const { objects } = await api('query O { objects(paging: { first: 200 }) { edges { node { id nameSingular } } } }'); const objectId = (n) => objects.edges.find((e) => e.node.nameSingular === n).node.id;
  const layoutOf = async (n, type = 'RECORD_PAGE') => (await api('query L($o: String, $t: PageLayoutType) { getPageLayouts(objectMetadataId: $o, pageLayoutType: $t) { id name } }', { o: objectId(n), t: type })).getPageLayouts[0];
  const reset = async (id) => api('mutation R($id: String!) { resetPageLayoutToDefault(id: $id) { id } }', { id });
  const rocket = (await api('query R { rockets(first: 1) { edges { node { id name } } } }', {}, { route: '/graphql' })).rockets.edges[0].node;

  await gesture('record-page', 'The page of a rocket in the layout editor: an empty tab is added and the layout saved', async () => { await go(`/object/rocket/${rocket.id}`, rocket.name); await button('[aria-label="Customize sidebar"]'); await shot('record-page-editor'); return layoutOf('rocket'); },
    async () => { await click('New Tab'); await sleep(1200); await shot('record-page-new-tab'); await click('Save'); }, async (l) => reset(l.id));
  await gesture('record-page-reset', 'The same page: renamed tab saved, then "Reset record page layout" in the menu of the bar', async () => { await go(`/object/rocket/${rocket.id}`, rocket.name); await button('[aria-label="Customize sidebar"]'); return layoutOf('rocket'); },
    async () => { await button('[aria-label="Layout customization menu"]'); await shot('record-page-reset-menu'); await click('Reset record page layout'); await sleep(800); await shot('record-page-reset-confirm'); await click('Reset'); }, async (l) => reset(l.id));

  await gesture('dashboard', 'A dashboard with a chart, a frame and a text in edit mode: an empty tab is added and the dashboard saved', async () => {
    const { createDashboard: d } = await api('mutation D($d: DashboardCreateInput!) { createDashboard(data: $d) { id title pageLayoutId } }', { d: { title: `${PREFIX} browser` } }, { route: '/graphql' });
    const l = (await api(DOCS.FindOnePageLayout.query, { id: d.pageLayoutId })).getPageLayout; const field = await api('query F($id: UUID!) { object(id: $id) { fields(paging: { first: 200 }) { edges { node { id name } } } } }', { id: objectId('rocket') }); const id = field.object.fields.edges.find((e) => e.node.name === 'id').node.id;
    const at = (column) => ({ layoutMode: 'GRID', row: 0, column, rowSpan: 4, columnSpan: 4 }); const w = (title, type, column, configuration, more = {}) => ({ id: crypto.randomUUID(), pageLayoutTabId: l.tabs[0].id, title, type, objectMetadataId: null, position: at(column), configuration, ...more });
    await api(DOCS.UpdatePageLayoutWithTabsAndWidgets.query, { id: l.id, input: { name: l.name, type: l.type, objectMetadataId: null, tabs: l.tabs.map((t) => ({ id: t.id, title: t.title, position: t.position, icon: t.icon, layoutMode: t.layoutMode, widgets: [
      w('Rockets', 'GRAPH', 0, { configurationType: 'AGGREGATE_CHART', aggregateFieldMetadataId: id, aggregateOperation: 'COUNT' }, { objectMetadataId: objectId('rocket') }), w('Frame', 'IFRAME', 4, { configurationType: 'IFRAME', url: 'https://example.com' }), w('Text', 'STANDALONE_RICH_TEXT', 8, { configurationType: 'STANDALONE_RICH_TEXT', body: { markdown: 'Some text', blocknote: null } })] })) } });
    await go(`/object/dashboard/${d.id}`, 'Rockets'); await shot('dashboard-open'); return d;
  }, async () => { await click('Edit'); await sleep(1200); await shot('dashboard-editor'); await click('New Tab'); await sleep(1500); await shot('dashboard-with-tab'); await save(); },
  async (d) => { await api('mutation D($id: UUID!) { destroyDashboard(id: $id) { id } }', { id: d.id }, { route: '/graphql' }); });

  const editActions = async () => { if (await b.has('Cancel')) await click('Cancel'); await go(`/object/rocket/${rocket.id}`, rocket.name); await button('[aria-label="Customize sidebar"]'); await click('Edit actions'); await sleep(1500); };
  /** The first such button of the side panel, from the top. */
  const inPanel = async (label, nth = 0) => { const at = await b.find(`(e) => e.matches('[aria-label^="${label}"]')`, { minX: 1100, minY: 100, byY: true, nth }); if (!at) throw new Error(`the panel has no ${label}`); await b.clickAt(at.x, at.y); await sleep(900); };
  const itemsReset = async (_, sent) => { for (const { variables } of sent) if (variables.input?.id) await api('mutation R($id: UUID!) { resetCommandMenuItem(id: $id) { id } }', { id: variables.input.id }); };
  await gesture('commands', 'The command menu in edit mode on the page of a rocket: the first action that is not pinned is pinned, then saved', async () => { await editActions(); await shot('commands-panel'); },
    async () => { await inPanel('Pin'); await shot('commands-pinned'); await click('Save'); }, itemsReset);
  await gesture('commands-options', 'The same: the label of "Create Rocket" hidden, saved', async () => { await editActions(); await inPanel('More options', 2); await shot('commands-options-menu'); },
    async () => { await click('Hide label'); await shot('commands-label-hidden'); await save(); }, itemsReset);

  await gesture('commands-reset', 'The same: the label hidden by the tool, then "Reset to default" in the menu of the action, saved', async () => {
    const { commandMenuItems } = await api('query C { commandMenuItems { id label shortLabel isPinned position engineComponentKey } }'); const item = commandMenuItems.find((i) => i.engineComponentKey === 'CREATE_NEW_RECORD');
    await api('mutation U($input: UpdateCommandMenuItemInput!) { updateCommandMenuItem(input: $input) { id } }', { input: { id: item.id, shortLabel: 'Make' } }); await sleep(4000); await editActions(); return item;
  }, async () => { await inPanel('More options', 2); await click('Reset to default'); await shot('commands-reset-draft'); await save(); }, async (item) => api('mutation R($id: UUID!) { resetCommandMenuItem(id: $id) { id } }', { id: item.id }));

  await gesture('form', 'The settings of the creation form of a company: one field hidden, saved', async () => { if (await b.has('Cancel')) await click('Cancel'); await go('/objects/companies', 'Companies'); await shot('form-table'); return layoutOf('company', 'RECORD_FORM'); },
    async () => { await click('New Company').catch(() => click('Create')); await sleep(2500); const at = await b.find('(e) => e.tagName === "BUTTON"', { minX: 1300, maxX: 1345, minY: 900, byY: true }); await b.clickAt(at.x, at.y); await sleep(900); await shot('form-menu'); await click('Edit form'); await sleep(1500); await shot('form-settings'); await inPanel('Hide'); await shot('form-hidden'); await click('Save'); }, async (l) => reset(l.id));
} catch (e) { failures.push('run'); console.log(`  FAILED: ${e.stack}`); await shot('failed-run'); }
await closeSessions(); b.close?.();
process.exit(failures.length ? 1 : 0);
