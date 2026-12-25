// What the stock page itself sends for each upload (WP-078, stage 1): the page of the reference, driven in a headless browser.
//
//   bash eck/corpus/round/files-browser.sh <out name> [--only profile-picture,logo,...]       on the server, through `wt.sh runfree`
//
// Writes `<out>/browser/<upload>.json`: every request to the server in its order, the uploads and writes among them whole. A cookie, an
// authorization header and the token of an address are named, not kept. The records it needs are made and destroyed through the API.
import fs from 'node:fs';
import path from 'node:path';
import { openBrowser, sleep, DEMO_EMAIL } from './lib.mjs';
import { ORIGIN, APPLE, PREFIX, exchangeGql, as, closeAll, setKey, registerSecret, scrub, claimsOf, png, text, sha } from './files-lib.mjs';

const args = process.argv.slice(2);
const flag = (n, d) => { const i = args.indexOf(`--${n}`); return i < 0 ? d : args[i + 1]; };
const out = path.join(flag('out', '/out'), 'browser'); const work = path.join(flag('out', '/out'), '.work');
fs.mkdirSync(out, { recursive: true }); fs.mkdirSync(work, { recursive: true });
const password = fs.readFileSync(flag('password-file'), 'utf8').trim(); registerSecret(password === DEMO_EMAIL ? '' : password);
setKey(flag('key-file'));
const only = flag('only')?.split(','); const wanted = (n) => !only || only.includes(n);
const end = Date.now() + 9 * 60000; const left = () => Math.max(1000, end - Date.now());
const TIM = '20202020-0687-4c41-b707-ed1bfca972a7';

const api = async (query, variables, route = '/graphql') => {
  const s = await as('admin');
  const r = await exchangeGql({ method: 'POST', route, headers: { 'content-type': 'application/json', origin: ORIGIN, authorization: `Bearer ${s.bearer}` }, payload: Buffer.from(JSON.stringify({ query, variables })) });
  const j = JSON.parse(r.bytes.toString('utf8')); if (j.errors) throw new Error(j.errors[0].message); return j.data;
};
const made = [];
const make = async (object, input) => { const cap = object[0].toUpperCase() + object.slice(1); const id = (await api(`mutation ($input: ${cap}CreateInput!) { create${cap}(data: $input) { id } }`, { input }))[`create${cap}`].id; made.push([cap, id]); return id; };

const files = { 'me.png': png(201), 'logo.png': png(202), 'paper (1).png': png(203), 'face.png': png(204), 'field.txt': text(205), 'pasted.png': png(206) };
for (const [n, b] of Object.entries(files)) fs.writeFileSync(path.join(work, n), b);

const b = await openBrowser({ port: 9378 });
const all = []; const push = b.events.push;
b.events.push = (...m) => { all.push(...m); return push.apply(b.events, m); };
await b.send('Network.enable', { maxPostDataSize: 1 << 20 });
await b.send('Page.setInterceptFileChooserDialog', { enabled: true });

const requests = () => {
  const by = new Map();
  for (const { method, params: p } of all) {
    if (method === 'Network.requestWillBeSent') by.set(p.requestId, { id: p.requestId, method: p.request.method, url: p.request.url, headers: p.request.headers, body: p.request.postData, hasBody: !!p.request.hasPostData, status: null });
    const r = by.get(p?.requestId); if (!r) continue;
    if (method === 'Network.requestWillBeSentExtraInfo') r.wire = p.headers;
    if (method === 'Network.responseReceived') { r.status = p.response.status; r.responseHeaders = p.response.headers; }
    if (method === 'Network.loadingFinished') r.done = true;
    if (method === 'Network.loadingFailed') { r.done = true; r.failed = p.errorText; }
  }
  return [...by.values()];
};
const operation = (r) => { try { const j = JSON.parse(r.body ?? ''); return { name: j.operationName ?? /(?:query|mutation|subscription)\s+(\w+)/.exec(j.query ?? '')?.[1] ?? '', kind: /^\s*(?:fragment[\s\S]*?\}\s*)*?(query|mutation|subscription)/.exec(j.query ?? '')?.[1] ?? '', json: j }; } catch { return { name: '', kind: '' }; } };
const NOISE = /^(TrackAnalytics|UpdateTabPresence|AddQueryToEventStream|RemoveQueryFromEventStream|GenerateFrontComponentApplicationTokenPair|OnEventSubscription)$/;
const waitFor = async (what, test, seconds = 90) => { const t0 = Date.now(); for (;;) { const r = test(); if (r) return r; if (Date.now() - t0 > Math.min(seconds * 1000, left())) throw new Error(`${what} did not come`); await sleep(200); } };
const answered = (from, name) => () => requests().slice(from).find((r) => r.done && operation(r).name === name);

const headerLines = (h) => Object.entries(h ?? {}).filter(([k]) => !k.startsWith(':')).map(([k, v]) => (/^(cookie|authorization|set-cookie)$/i.test(k) ? `${k} is sent, not kept (${/^cookie$/i.test(k) ? String(v).split(';').map((c) => c.split('=')[0].trim()).join(', ') : `${String(v).length} characters`})` : `${k}: ${v}`));
const write = async (name, title, from, sent, note) => {
  const list = requests().slice(from).filter((r) => r.url.startsWith(ORIGIN) && /^\/(graphql|metadata|rest|file)/.test(new URL(r.url).pathname));
  const steps = []; const tokens = [];
  for (const r of list) {
    const op = operation(r); const p = r.url.slice(ORIGIN.length); if (NOISE.test(op.name)) continue;
    const t = /[?&]token=(eyJ[^&]+)/.exec(r.url)?.[1]; if (t) tokens.push(claimsOf(t));
    const whole = op.kind === 'mutation' || p.startsWith('/file');
    let answer; if (whole && r.done && !r.failed) { try { const a = await b.send('Network.getResponseBody', { requestId: r.id }); answer = a.base64Encoded ? `${Buffer.from(a.body, 'base64').length} bytes, sha256 ${sha(Buffer.from(a.body, 'base64'))}` : (() => { try { return JSON.parse(a.body); } catch { return a.body; } })(); } catch { answer = 'none'; } }
    steps.push(whole ? { request: r.method, path: p, headers: headerLines(r.wire ?? r.headers), ...(op.json ? { body: { ...op.json, query: op.json.query?.replace(/\s+/g, ' ').trim() } } : r.hasBody || r.method === 'PUT' ? { body: 'the bytes of the file' } : {}), status: r.status, ...(r.failed ? { failed: r.failed } : {}), answerHeaders: headerLines(r.responseHeaders), answer } : { request: r.method, path: p, operation: op.name || op.kind, status: r.status });
  }
  const record = { case: `browser/${name}`, title, ...(note ? { note } : {}), ...(sent ? { file: { name: sent, bytes: files[sent].length, sha256: sha(files[sent]) } } : {}), order: steps.map((s) => (s.operation ?? s.body?.operationName ?? `${s.request} ${s.path.split('?')[0].replace(/[0-9a-f-]{36}/, '<file id>')}`)), steps, ...(tokens.length ? { tokens } : {}) };
  fs.writeFileSync(path.join(out, `${name}.json`), `${JSON.stringify(scrub(record), null, 2)}\n`);
  console.log(`  ${name}: ${record.order.join(', ')}`);
};
/** Does `click`, which opens the file dialog, and gives it the file. */
const choose = async (click, file) => {
  const from = all.length; await click();
  const e = await waitFor('the file dialog', () => all.slice(from).find((m) => m.method === 'Page.fileChooserOpened'), 30);
  await b.send('DOM.setFileInputFiles', { files: [path.join(work, file)], backendNodeId: e.params.backendNodeId });
};
// inside the running page: a full load of it takes minutes on the one CPU this container has
const open = async (route, ready, seconds = 120) => { await b.evaluate(`(() => { history.pushState({}, '', ${JSON.stringify(route)}); dispatchEvent(new PopStateEvent('popstate', { state: {} })); })()`); if (!(await b.waitFor(ready, Math.min(seconds * 1000, left())))) throw new Error(`${route} did not show`); await b.settle({ quiet: 1500, timeout: 20000 }); };
const hasText = (t) => `document.body.innerText.includes(${JSON.stringify(t)})`;
const failures = [];
/** What the page shows and what it waits for, kept beside the files to upload and not among the recordings. */
const seen = async (name) => {
  await b.shot(path.join(work, `failed-${name}.png`)).catch(() => {});
  const thrown = all.filter((m) => m.method === 'Runtime.exceptionThrown').slice(-8).map((m) => (m.params.exceptionDetails.exception?.description ?? m.params.exceptionDetails.text).slice(0, 400));
  const open_ = requests().filter((r) => !r.done).slice(-20).map((r) => `${r.method} ${r.url.slice(0, 90)} ${operation(r).name} ${r.status ?? ''}`);
  const last = requests().slice(-20).map((r) => `${r.method} ${r.url.slice(0, 90)} ${operation(r).name} ${r.status ?? ''} ${r.failed ?? ''}`);
  fs.writeFileSync(path.join(work, `failed-${name}.json`), JSON.stringify(scrub({ address: await b.evaluate('location.href').catch(() => ''), requests: requests().length, text: await b.text().catch(() => ''), thrown, unfinished: open_, last }), null, 2));
};
const upload = async (name, run) => {
  if (!wanted(name)) return;
  try { await run(name); } catch (e) { failures.push(name); console.log(`  FAILED ${name}: ${e.message}`); await seen(name); }
};
const REMOVE_AVATAR = 'mutation ($input: UpdateWorkspaceMemberSettingsInput!) { updateWorkspaceMemberSettings(input: $input) }';

try {
  let state = await b.login(ORIGIN, DEMO_EMAIL, password);
  if (state !== 'signed in' && (await b.waitFor(hasText('Settings'), 90000))) state = 'signed in';
  if (state !== 'signed in') { await seen('login'); throw new Error(`sign-in: ${state}`); }
  console.log('  signed in');
  await upload('profile-picture', async (n) => {
    await open('/settings/profile', hasText('Upload')); const from = requests().length;
    await choose(() => b.click('Upload'), 'me.png'); await waitFor('the member', answered(from, 'UpdateWorkspaceMemberSettings')); await b.settle({ quiet: 2000 });
    await write(n, 'Settings, Profile: a picture is chosen', from, 'me.png');
    const from2 = requests().length; await b.click('Remove'); await waitFor('the removal', answered(from2, 'UpdateWorkspaceMemberSettings')); await b.settle({ quiet: 2000 });
    await write(`${n}-removed`, 'Settings, Profile: Remove', from2);
  });
  await upload('logo', async (n) => {
    await open('/settings/general', hasText('Upload')); const from = requests().length;
    await choose(() => b.click('Upload'), 'logo.png'); await waitFor('the completion', answered(from, 'CompleteWorkspaceLogoUpload')); await b.settle({ quiet: 2000 });
    await write(n, 'Settings, General: a logo is chosen', from, 'logo.png');
    const from2 = requests().length; await b.click('Remove'); await waitFor('the removal', answered(from2, 'UpdateWorkspace')); await b.settle({ quiet: 2000 });
    await write(`${n}-removed`, 'Settings, General: Remove', from2);
  });
  let person; const personPage = async () => { person ??= await make('person', { name: { firstName: `${PREFIX} browser`, lastName: 'Person' } }); await open(`/object/person/${person}`, `${hasText('Files')} && ${hasText(`${PREFIX} browser Person`)}`); };
  await upload('attachment', async (n) => {
    await personPage(); await b.click('Files'); if (!(await b.waitFor(hasText('Add file'), 30000))) throw new Error('no Add file'); await b.settle({ quiet: 1500 });
    const from = requests().length;
    await choose(() => b.click('Add file'), 'paper (1).png'); await waitFor('the attachment', answered(from, 'CreateOneAttachment')); await b.settle({ quiet: 2500 });
    await write(n, 'A person, tab Files: Add file', from, 'paper (1).png');
  });
  await upload('person-avatar', async (n) => {
    await personPage(); const from = requests().length;
    // the hidden input of the title belongs to the same container as the avatar
    await choose(async () => { const ok = (await b.send('Runtime.evaluate', { userGesture: true, returnByValue: true, expression: `(() => { const i = [...document.querySelectorAll('input[type=file]:not([multiple])')].find((e) => e.parentElement && e.parentElement.innerText.includes(${JSON.stringify(PREFIX)}) && e.parentElement.innerText.length < 200); if (!i) return false; i.click(); return true; })()` })).result.value; if (!ok) throw new Error('no input beside the avatar'); }, 'face.png');
    await waitFor('the person', answered(from, 'UpdateOnePerson')); await b.settle({ quiet: 2500 });
    await write(n, 'A person, the picture beside the name', from, 'face.png');
  });
  await upload('files-field', async (n) => {
    const id = await make('eckProbe', { name: `${PREFIX} browser` }); const label = 'fFiles';
    await open(`/object/eckProbe/${id}`, hasText(label)); const from = requests().length;
    const at = await b.find(`(e) => e.children.length <= 3 && (e.innerText || '').trim() === ${JSON.stringify(label)}`, { minX: 340 }); // the empty value repeats the label
    await choose(async () => { await b.hover(at.x, at.y); await sleep(400); await b.clickAt(at.x, at.y); }, 'field.txt');
    await waitFor('the record', answered(from, 'UpdateOneEckProbe')); await b.settle({ quiet: 2500 });
    await write(n, 'A record of a custom object, a FILES field', from, 'field.txt');
  });
  await upload('rich-text', async (n) => {
    const id = await make('note', { title: `${PREFIX} browser`, bodyV2: { markdown: 'before the image' } });
    await open(`/object/note/${id}`, `!!document.querySelector('.ProseMirror')`); const from = requests().length;
    const said = await b.evaluate(`(() => { const e = [...document.querySelectorAll('.ProseMirror')].find((x) => x.isContentEditable); if (!e) return 'no editor'; e.focus(); const raw = atob(${JSON.stringify(files['pasted.png'].toString('base64'))}); const d = new DataTransfer(); d.items.add(new File([Uint8Array.from(raw, (c) => c.charCodeAt(0))], 'pasted.png', { type: 'image/png' })); return String(e.dispatchEvent(new ClipboardEvent('paste', { clipboardData: d, bubbles: true, cancelable: true }))); })()`);
    if (said !== 'false') throw new Error(`the paste was not taken: ${said}`);
    await waitFor('the note', () => requests().slice(from).find((r) => r.done && operation(r).name === 'UpdateOneNote' && /files-field/.test(r.body ?? ''))); await b.settle({ quiet: 3000 });
    await write(n, 'A note: an image is pasted into the text', from, 'pasted.png', 'The paste is an event made in the page with a file in it.');
  });
  await upload('company-icons', async (n) => {
    const from = requests().length; await open('/objects/companies', hasText('Companies')); await sleep(4000);
    const foreign = requests().slice(from).filter((r) => r.url.startsWith('http') && !r.url.startsWith(ORIGIN));
    fs.writeFileSync(path.join(out, `${n}.json`), `${JSON.stringify(scrub({ case: `browser/${n}`, title: 'The list of companies: requests to other hosts', count: foreign.length, first: foreign.slice(0, 8).map((r) => ({ request: r.method, url: r.url, headers: headerLines(r.wire ?? r.headers), status: r.status, ...(r.failed ? { failed: r.failed } : {}) })) }), null, 2)}\n`); console.log(`  ${n}: ${foreign.length}`);
  });
} catch (e) { failures.push('run'); console.log(`  FAILED: ${e.stack}`); }
await b.close();
for (const [cap, id] of made) await api(`mutation ($id: UUID!) { destroy${cap}(id: $id) { id } }`, { id }).catch((e) => console.log(`  left ${cap} ${id}: ${e.message}`));
if (wanted('profile-picture')) await api(REMOVE_AVATAR, { input: { workspaceMemberId: TIM, update: { avatarUrl: null } } }, '/metadata');
// Remove empties the logo column too: the seed's address goes back
if (wanted('logo')) { const w = 'mutation ($input: UpdateWorkspaceInput!) { updateWorkspace(data: $input) { id } }'; await api(w, { input: { logo: null } }, '/metadata'); await api(w, { input: { logo: 'https://twentyhq.github.io/placeholder-images/workspaces/apple-logo.png' } }, '/metadata'); }
await closeAll();
console.log(failures.length ? `failed: ${failures.join(', ')}` : `all done, workspace ${APPLE.slice(0, 8)}`);
process.exit(failures.length ? 1 : 0);
