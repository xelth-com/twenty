// What the stock page registers on its event stream, when it takes it back, and what it does with a frame (WP-079, stage 1): the page of the
// reference, signed in as the demo user, driven in a headless browser while the API key writes.
//
//   bash eck/corpus/round/live-browser.sh <out name> [--only table,board,...]       on the server, through `wt.sh runfree`
//
// Writes `<out>/browser/<case>.json`: the registrations and removals whole with their answers, and the names of the other operations in their order, each
// with its time. The records it needs are named `eck-live browser ...`, made and destroyed through the API; it leaves nothing.
import fs from 'node:fs';
import path from 'node:path';
import { openBrowser, sleep, DEMO_EMAIL } from './lib.mjs';
import { filterText } from './ui.mjs';
import { ORIGIN, PREFIX, as, ask, gql, setKey, closeSessions, registerSecret, scrub, purge } from './live-lib.mjs';

const args = process.argv.slice(2);
const flag = (n, d) => { const i = args.indexOf(`--${n}`); return i < 0 ? d : args[i + 1]; };
const out = path.join(flag('out', '/out'), 'browser'); const work = path.join(flag('out', '/out'), '.work');
fs.mkdirSync(out, { recursive: true }); fs.mkdirSync(work, { recursive: true });
const password = fs.readFileSync(flag('password-file'), 'utf8').trim(); registerSecret(password === DEMO_EMAIL ? '' : password); setKey(flag('key-file'));
const only = flag('only')?.split(','); const wanted = (n) => !only || only.includes(n);
const end = Date.now() + 555000; const left = () => Math.max(1000, end - Date.now());
const key = await as('key');
const made = []; const NAME = `${PREFIX} browser`;
const make = async (o, input) => { const id = crypto.randomUUID(); await ask(key, `mutation ($input: ${o}CreateInput!) { create${o}(data: $input) { id } }`, { input: { id, ...input } }); made.push([o, id]); return id; };
const change = (o, id, input) => gql(key, `mutation ($id: UUID!, $input: ${o}UpdateInput!) { update${o}(id: $id, data: $input) { id } }`, { id, input });

await purge();
for (const v of (await ask(await as('admin'), 'query Views { getViews(viewTypes: [TABLE]) { id name } }', {}, { route: '/metadata' })).getViews.filter((x) => x.name.startsWith(PREFIX))) await ask(await as('admin'), 'mutation DropView($id: String!) { destroyView(id: $id) }', { id: v.id }, { route: '/metadata' });
const b = await openBrowser({ port: 9379 });
const all = []; const push = b.events.push; b.events.push = (...m) => { const at = Date.now(); for (const x of m) x.at = at; all.push(...m); return push.apply(b.events, m); };
await b.send('Network.enable', { maxPostDataSize: 1 << 20 }); await b.send('Log.enable');
// The stream passes through a wrapper that notes when the page is sent record events and can break the connection off, as a lost network does.
const WRAP = `(() => { const plain = window.fetch; window.__frames = []; window.__cut = () => false;
  window.fetch = async (input, init) => {
    const r = await plain(input, init); if (!(typeof init?.body === 'string' && init.body.includes('OnEventSubscription')) || !r.body) return r;
    const reader = r.body.getReader(); let lost = false; let rest = ''; const text = new TextDecoder();
    const body = new ReadableStream({ start(c) { window.__cut = () => { if (lost) return false; lost = true; c.error(new TypeError('network error')); reader.cancel().catch(() => {}); return true; }; },
      async pull(c) { try { const { done, value } = await reader.read(); if (lost) return; if (done) { lost = true; c.close(); return; }
        rest += text.decode(value, { stream: true }); for (;;) { const i = rest.indexOf('\\n\\n'); if (i < 0) break; const raw = rest.slice(0, i); rest = rest.slice(i + 2); if (raw.includes('objectRecordEvent\"')) window.__frames.push([Date.now(), raw.slice(raw.indexOf('{'))]); }
        c.enqueue(value); } catch (e) { if (!lost) { lost = true; c.error(e); } } } });
    return new Response(body, { status: r.status, statusText: r.statusText, headers: r.headers });
  }; })()`;
await b.send('Page.addScriptToEvaluateOnNewDocument', { source: WRAP });
const requests = () => {
  const by = new Map();
  for (const { method, params: p, at } of all) {
    if (method === 'Network.requestWillBeSent') by.set(p.requestId, { id: p.requestId, at, url: p.request.url, body: p.request.postData, method: p.request.method, status: null });
    const r = by.get(p?.requestId); if (!r) continue;
    if (method === 'Network.responseReceived') r.status = p.response.status;
    if (method === 'Network.loadingFinished' ) r.done = true; if (method === 'Network.loadingFailed') { r.done = true; r.failed = p.errorText; }
  }
  return [...by.values()].filter((r) => r.url.startsWith(ORIGIN) && /^\/(graphql|metadata|rest)/.test(new URL(r.url).pathname)).map((r) => { try { r.json = JSON.parse(r.body ?? ''); } catch { r.json = {}; } r.op = r.json.operationName ?? /(?:query|mutation|subscription)\s+(\w+)/.exec(r.json.query ?? '')?.[1] ?? ''; return r; });
};
const STREAM = /^(AddQueryToEventStream|RemoveQueryFromEventStream|OnEventSubscription)$/; const NOISE = /^(TrackAnalytics|UpdateTabPresence|GenerateFrontComponentApplicationTokenPair)$/;
const framesSince = async (t0) => { try { return (await b.evaluate('window.__frames')).filter(([at]) => at >= t0).map(([at, raw]) => ({ ms: at - t0, events: JSON.parse(raw).data.onEventSubscription.objectRecordEventsWithQueryIds.map((e) => ({ action: e.objectRecordEvent.action, object: e.objectRecordEvent.objectNameSingular, recordId: e.objectRecordEvent.recordId, updatedFields: e.objectRecordEvent.properties.updatedFields, queryIds: e.queryIds })) })); } catch { return 'not read'; } };
/** What stands in the way of a page that does not show: its console, the requests without an answer, the ones that failed. */
const diagnosis = (t0) => {
  const net = new Map(); const said = [];
  for (const { method, params: p, at } of all.filter((x) => x.at >= t0)) {
    if (method === 'Network.requestWillBeSent') net.set(p.requestId, { ms: at - t0, method: p.request.method, url: p.request.url.slice(0, 200), type: p.type, answer: 'none' });
    const r = net.get(p?.requestId); if (r && method === 'Network.responseReceived') r.answer = p.response.status; if (r && method === 'Network.loadingFinished') r.done = true; if (r && method === 'Network.loadingFailed') { r.done = true; r.failed = p.errorText; }
    if (method === 'Runtime.exceptionThrown') said.push({ ms: at - t0, exception: (p.exceptionDetails.exception?.description ?? p.exceptionDetails.text).slice(0, 600) });
    if (method === 'Runtime.consoleAPICalled' && /error|warning/.test(p.type)) said.push({ ms: at - t0, [p.type]: p.args.map((a) => a.value ?? a.description ?? '').join(' ').slice(0, 400) });
    if (method === 'Log.entryAdded') said.push({ ms: at - t0, log: `${p.entry.level}: ${p.entry.text}`.slice(0, 300), url: p.entry.url?.slice(0, 200) });
    if (method === 'Page.javascriptDialogOpening') said.push({ ms: at - t0, dialog: p.message });
  }
  const list = [...net.values()]; return { requests: list.length, unanswered: list.filter((r) => !r.done).slice(0, 40), failed: list.filter((r) => r.failed || r.answer >= 400).slice(0, 40), console: said.slice(0, 40) };
};
const save = async (name, title, from, t0, more = {}) => {
  const list = requests().slice(from); const stream = [];
  for (const r of list.filter((x) => STREAM.test(x.op))) { let answer; if (r.op !== 'OnEventSubscription') { try { const a = await b.send('Network.getResponseBody', { requestId: r.id }); answer = JSON.parse(a.body); } catch { answer = 'none read'; } } stream.push({ ms: r.at - t0, operation: r.op, variables: r.json.variables, status: r.status ?? (r.failed ? `failed: ${r.failed}` : null), answer }); }
  const record = { case: `browser/${name}`, title, address: await b.path(), stream, framesOfThePage: await framesSince(t0), otherOperations: list.filter((r) => !STREAM.test(r.op) && !NOISE.test(r.op)).map((r) => ({ ms: r.at - t0, operation: r.op || r.url.slice(ORIGIN.length), ...(r.json.variables?.filter ? { filter: r.json.variables.filter } : {}) })), ...more };
  fs.writeFileSync(path.join(out, `${name}.json`), `${JSON.stringify(scrub(record), null, 1)}\n`);
  console.log(`  ${name}: ${stream.map((s) => `${s.operation === 'AddQueryToEventStream' ? '+' : s.operation === 'RemoveQueryFromEventStream' ? '-' : '*'}${s.variables?.input?.queryId ?? ''}`).join(' ')} | ${record.otherOperations.length} others`);
};
const hasText = (t) => `document.body.innerText.includes(${JSON.stringify(t)})`;
const go = async (route, ready, seconds = 90) => { await b.evaluate(`(() => { history.pushState({ key: crypto.randomUUID().slice(0, 8), idx: (history.state?.idx ?? 0) + 1, usr: null }, '', ${JSON.stringify(route)}); dispatchEvent(new PopStateEvent('popstate', { state: history.state })); })()`); if (!(await b.waitFor(ready, Math.min(seconds * 1000, left())))) throw new Error(`${route} did not show`); await b.settle({ quiet: 2500, timeout: 20000 }); };
const failures = []; let ownView;
const run = async (name, title, body, more) => {
  if (!wanted(name)) return; if (Date.now() > end) { console.log(`  ${name}: no time left`); return; } const from = requests().length; const t0 = Date.now();
  try { await body(t0); await b.shot(path.join(work, `${name}.png`)); await save(name, title, from, t0, more?.()); } catch (e) { failures.push(name); console.log(`  FAILED ${name}: ${e.message}`); await b.shot(path.join(work, `failed-${name}.png`)).catch(() => {}); await save(`failed-${name}`, title, from, t0).catch(() => {}); fs.renameSync(path.join(out, `failed-${name}.json`), path.join(work, `failed-${name}.json`)); }
};
/** A write by the key while the page shows the record: when does the page say it, and what did it ask for? */
const seen = async (name, title, write, expression, seconds = 45) => {
  let told = {}; await run(name, title, async () => { const sentAt = Date.now(); const r = await write(); if (r.json.errors) throw new Error(r.json.errors[0].message); const ok = await b.waitFor(expression, Math.min(seconds * 1000, left())); told = { write: { answerAfterMs: r.answeredAt - sentAt, thePageShowsIt: ok, msAfterTheAnswer: ok ? Date.now() - r.answeredAt : null } }; await b.settle({ quiet: 3000, timeout: 15000 }); }, () => told);
};

try {
  const [a, z] = [await make('Company', { name: `${NAME} A`, employees: 1 }), await make('Company', { name: `${NAME} B`, employees: 2 })]; const p = await make('Person', { name: { firstName: `${NAME} P`, lastName: 'Person' }, companyId: a, emails: { primaryEmail: 'browser@eck-live.example' } }); const o = await make('Opportunity', { name: `${NAME} deal`, stage: 'NEW', companyId: a, position: 'first' });
  const board = (await ask(await as('demo'), 'query Views { getViews(viewTypes: [KANBAN, TABLE]) { id name type key objectMetadataId } objects(paging: { first: 200 }) { edges { node { id nameSingular } } } }', {}, { route: '/metadata' })); const object = (n) => board.objects.edges.find((e) => e.node.nameSingular === n).node.id; const stage = board.getViews.find((v) => v.objectMetadataId === object('opportunity') && v.type === 'KANBAN')?.id;
  // an address without a view leaves this page with an empty table when it is entered through the history
  const companies = board.getViews.find((v) => v.objectMetadataId === object('company') && v.type === 'TABLE' && v.key === 'INDEX').id;
  const outside = await make('Company', { name: `${PREFIX} elsewhere` });
  const admin = await as('admin'); const meta = { route: '/metadata' }; const own = crypto.randomUUID(); const fields = (await ask(admin, 'query Fields { objects(paging: { first: 200 }) { edges { node { nameSingular fieldsList { id name } } } } }', {}, meta)).objects.edges.find((e) => e.node.nameSingular === 'company').node.fieldsList; const field = (n) => fields.find((f) => f.name === n).id;
  await ask(admin, 'mutation OwnView($input: CreateViewInput!) { createView(input: $input) { id } }', { input: { id: own, name: `${NAME} view`, objectMetadataId: object('company'), icon: 'IconList', type: 'TABLE' } }, meta); ownView = own;
  await ask(admin, 'mutation OwnFields($inputs: [CreateViewFieldInput!]!) { createManyViewFields(inputs: $inputs) { id } }', { inputs: ['name', 'employees'].map((n, i) => ({ viewId: own, fieldMetadataId: field(n), position: i, size: 200 })) }, meta);
  await ask(admin, 'mutation OwnFilter($input: CreateViewFilterInput!) { createViewFilter(input: $input) { id } }', { input: { viewId: own, fieldMetadataId: field('name'), operand: 'CONTAINS', value: NAME } }, meta);
  const filtered = (text) => `/objects/companies?viewId=${companies}&filter[name][CONTAINS]=${encodeURIComponent(text)}`;
  const signIn = async () => { let state = await b.login(ORIGIN, DEMO_EMAIL, password); if (state !== 'signed in' && (await b.waitFor(hasText('Settings'), Math.min(90000, left())))) state = 'signed in'; if (state !== 'signed in') throw new Error(state); await b.settle({ quiet: 4000, timeout: 40000 }); };
  if (wanted('sign-in')) await run('sign-in', 'The first page after signing in', signIn); else await signIn();
  const reads = (o, id) => gql(key, `query ($id: UUID!) { ${o}(filter: { id: { eq: $id } }) { name } }`, { id });
  /** A lost connection while a record changes: every attempt to open the stream again, what is registered, what is asked for, and whether the page ends up right. */
  const gap = (name, title, lose, id, renamed) => { let told = {}; return run(name, title, async (t0) => {
    const from = requests().length; const { lostAt, backAt } = await lose(async () => { const r = await change('Company', id, { name: renamed }); if (r.json.errors) throw new Error(r.json.errors[0].message); });
    const added = () => requests().slice(from).find((r) => r.op === 'AddQueryToEventStream' && r.status === 200 && r.at > backAt); const until = Date.now() + Math.min(150000, left()); while (Date.now() < until && !added()) await sleep(500);
    await b.settle({ quiet: 5000, timeout: 25000 }); const shows = await b.waitFor(hasText(renamed), 5000);
    told = { gap: { lostMs: lostAt - t0, backMs: backAt - t0, registeredAgainMs: added() ? added().at - t0 : null, attempts: requests().slice(from).filter((r) => r.op === 'OnEventSubscription').map((r) => ({ ms: r.at - t0, status: r.status, failed: r.failed })), theChangeMadeInTheGap: { theServerHasIt: (await reads('company', id)).json.data?.company?.name === renamed, thePageShowsItAfterwards: shows } } };
  }, () => told); };
  // Chrome's offline setting leaves a stream that is open alone; `gap-cut` is the lost connection.
  await gap('gap-offline', 'The table is open, the browser is offline for twenty seconds, a company of the table is renamed meanwhile', async (write) => {
    const offline = (on) => b.send('Network.emulateNetworkConditions', { offline: on, latency: 0, downloadThroughput: -1, uploadThroughput: -1 }); const lostAt = Date.now(); await offline(true); await sleep(3000); await write(); while (Date.now() - lostAt < 20000) await sleep(200); await offline(false); return { lostAt, backAt: Date.now() };
  }, z, `${NAME} B, renamed offline`);
  await run('record-page', 'The page of a company', () => go(`/object/company/${a}`, hasText(`${NAME} A`)));
  await gap('gap-cut', 'The page of a company is open, only the stream is broken off, the company is renamed at once', async (write) => { const lostAt = Date.now(); if (!(await b.evaluate('window.__cut()'))) throw new Error('there was no stream to break off'); await write(); return { lostAt, backAt: Date.now() }; }, a, `${NAME} A, renamed in the gap`);
  await seen('gap-cut-then-update', 'The company is renamed once more after the stream is back', () => change('Company', a, { name: `${NAME} A, renamed after the gap` }), hasText(`${NAME} A, renamed after the gap`), 40);
  await run('view-with-filter', 'A view with a saved filter on the name is opened', () => go(`/objects/companies?viewId=${own}`, `${hasText(`${NAME} A`)} && ${hasText(`${NAME} B`)}`, 45));
  await run('filter-removed', 'The filter is taken away: the table shows every company', async () => { await b.clickSelector('[data-testid^="remove-icon-"]'); if (!(await b.waitFor(hasText(`${PREFIX} elsewhere`), Math.min(30000, left())))) throw new Error('the company outside the filter did not show'); await b.settle({ quiet: 3000, timeout: 15000 }); });
  await seen('filter-removed-outside', 'A company outside the filter taken away is renamed', () => change('Company', outside, { name: `${PREFIX} elsewhere 2` }), hasText(`${PREFIX} elsewhere 2`), 40);
  await seen('filter-removed-inside', 'A company inside it is renamed', () => change('Company', a, { name: `${NAME} A again` }), hasText(`${NAME} A again`), 40);
  await run('person-page', 'The page of a person', () => go(`/object/person/${p}`, hasText(`${NAME} P`)));
  await run('relation-picker', 'The pencil beside the company of the person is clicked: the picker opens', async () => { const at = await b.find(`(e) => e.children.length <= 3 && (e.innerText || '').trim() === 'Company'`, { minX: 200, minY: 400 }); if (!at) throw new Error('no section Company'); await b.hover(543, at.y); await sleep(600); await b.clickAt(543, at.y); await sleep(2500); await b.settle({ quiet: 2500, timeout: 15000 }); });
  await b.escape();
  await run('people', 'From there to the table of the people', async () => { await b.click('People'); await b.settle({ quiet: 3000, timeout: 30000 }); });
  await run('table', 'And to the table of all companies', async () => { await b.click('Companies'); await b.settle({ quiet: 3000, timeout: 30000 }); });
  await run('table-filtered', 'The table is filtered: the name contains the text', async () => { await filterText(b, 'Name', NAME); if (!(await b.waitFor(`${hasText(`${NAME} A`)} && ${hasText(`${NAME} B`)}`, Math.min(30000, left())))) throw new Error('the two companies did not show'); });
  await seen('table-rename', 'A row is renamed: the field the table is filtered by', () => change('Company', z, { name: `${NAME} B renamed` }), hasText(`${NAME} B renamed`));
  let c; await seen('table-create', 'A company that fits the filter is created by the key', async () => { const id = crypto.randomUUID(); c = id; made.push(['Company', id]); return gql(key, 'mutation ($input: CompanyCreateInput!) { createCompany(data: $input) { id } }', { input: { id, name: `${NAME} C` } }); }, hasText(`${NAME} C`));
  await seen('table-leave', 'It is renamed so that it leaves the filter', () => change('Company', c, { name: `${PREFIX} elsewhere 3` }), `!${hasText(`${NAME} C`)}`);
  await run('board', 'The board of the opportunities by stage', () => go(`/objects/opportunities?viewId=${stage}`, hasText(`${NAME} deal`)));
  await seen('board-move', 'The key moves the card to another column', () => change('Opportunity', o, { stage: 'MEETING' }), hasText(`${NAME} deal`));
  await seen('board-rename', 'And renames it', () => change('Opportunity', o, { name: `${NAME} deal 2` }), hasText(`${NAME} deal 2`));
  await run('company-page', 'The page of a company, its first tab', () => go(`/object/company/${a}`, hasText(`${NAME} A`)));
  await seen('company-page-update', 'The company is renamed by the key while its page is open', () => change('Company', a, { name: `${NAME} A renamed` }), hasText(`${NAME} A renamed`));
  await run('timeline-tab', 'The tab Timeline', async () => { await b.click('Timeline'); await b.settle({ quiet: 3000, timeout: 20000 }); });
  await seen('timeline-tab-update', 'The company is changed while the timeline is open', () => change('Company', a, { tagline: 'told by the timeline' }), hasText('told by the timeline'), 60);
  await run('settings', 'From the page of the company to the settings: what is taken back', () => go('/settings/profile', hasText('Profile')));
  // Last, as this browser does not survive it: of the 1171 files of a second full load it refuses some with ERR_INSUFFICIENT_RESOURCES and the page stays empty.
  if (wanted('reload') && left() > 60000) { let state = {}; const t0 = Date.now(); await run('reload', 'The filtered table is loaded anew by its address', async () => {
    await b.send('Page.navigate', { url: `${ORIGIN}${filtered(NAME)}` }); const shows = await b.waitFor(hasText(`${NAME} A`), Math.min(50000, left() - 5000)); state = { thePageShows: shows, waitsFor: diagnosis(t0) };
  }, () => state); }
} catch (e) { failures.push('run'); console.log(`  FAILED: ${e.stack}`); await b.shot(path.join(work, 'failed-run.png')).catch(() => {}); }
await b.close();
if (ownView) await ask(await as('admin'), 'mutation DropView($id: String!) { destroyView(id: $id) }', { id: ownView }, { route: '/metadata' }).catch((e) => console.log(`  left the view ${ownView}: ${e.message}`));
for (const [obj, id] of made.reverse()) await ask(key, `mutation ($id: UUID!) { destroy${obj}(id: $id) { id } }`, { id }).catch((e) => console.log(`  left ${obj} ${id}: ${e.message}`));
await closeSessions();
console.log(failures.length ? `failed: ${failures.join(', ')}` : 'all done');
process.exit(failures.length ? 1 : 0);
