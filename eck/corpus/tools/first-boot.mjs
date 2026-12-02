// WP-066 part E: the first boot with no reference server. A headless browser opens the gateway (native records, writes, state, identity and start-up on,
// the frontend directory set, NO upstream, ECK_CRM_UNSERVED=refuse), signs in as the demo user and waits for the People table. Every request of the page and
// its answer is recorded - request, status, and, for /graphql and /metadata, whether the gateway answered it natively, refused it by name (the reason) or
// something failed - with screenshots at each step and the console's errors. SUCCEEDS WHATEVER IT SHOWS: the deliverable is the table and the list of what
// still stops the first screen. Nothing is made to answer in order to get further.
//
//   node eck/corpus/tools/first-boot.mjs --base http://127.0.0.1:3480 --out <dir> [--password-file <file>] [--wait 90]
import fs from 'node:fs';
import path from 'node:path';
import { openBrowser, sleep } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const BASE = opt('base', 'http://127.0.0.1:3480');
const OUT = path.resolve(opt('out', ''));
if (!opt('out', '')) throw new Error('usage: first-boot.mjs --base <gateway> --out <dir> [--password-file <file>]');
fs.mkdirSync(OUT, { recursive: true });
const WAIT = Number(opt('wait', '90')) * 1000;
const EMAIL = opt('email', 'tim@apple.dev'); // the demo user; `--email phil.schiler@apple.dev` is Guest (WP-067)
const PASSWORD = fs.readFileSync(opt('password-file'), 'utf8').trim();

const b = await openBrowser({ port: Number(opt('cdp-port', '9380')) });
const requests = []; // { n, method, path, op, status, kind, why, ms }
const console_ = [];
const pending = new Map();
let counter = 0;
const steps = [];

/** Reads what the browser reported since the last call. */
const drain = async () => {
  const events = b.events.splice(0);
  for (const { method, params } of events) {
    if (method === 'Network.requestWillBeSent') {
      const url = new URL(params.request.url);
      let op = '', bodyHead = '';
      try { const j = JSON.parse(params.request.postData ?? '{}'); op = j.operationName ?? ''; if (!op && j.query) bodyHead = String(j.query).replace(/\s+/g, ' ').slice(0, 80); } catch { /* not JSON */ }
      const entry = { n: ++counter, method: params.request.method, host: url.host, path: url.pathname, op: op || bodyHead, status: null, kind: '', why: '', t: params.timestamp, accept: params.request.headers?.Accept ?? params.request.headers?.accept ?? '' };
      pending.set(params.requestId, entry);
      requests.push(entry);
    } else if (method === 'Network.responseReceived') {
      const e = pending.get(params.requestId);
      if (e) { e.status = params.response.status; e.type = String(params.response.mimeType || ''); e.served = params.response.headers?.['x-eck-served'] ?? ''; if (/event-stream/.test(e.type)) e.kind = 'stream (open)'; }
    } else if (method === 'Network.loadingFinished') {
      const e = pending.get(params.requestId);
      if (e && /^\/(graphql|metadata)$/.test(e.path) && !/event-stream/.test(e.type ?? '')) {
        try {
          const { body } = await b.send('Network.getResponseBody', { requestId: params.requestId });
          e.bodyHead = body.slice(0, 200);
          if (/eck_unsupported/.test(body)) { e.kind = 'refused by name'; try { e.why = JSON.parse(body).errors?.[0]?.message?.slice(0, 160) ?? ''; } catch { /* */ } }
          else if (/"errors"/.test(body) && !/"data":\{/.test(body)) { e.kind = 'error answer'; try { e.why = JSON.parse(body).errors?.[0]?.message?.slice(0, 160) ?? ''; } catch { /* */ } }
          else e.kind = e.served === 'native' ? 'native' : 'answered';
        } catch (err) { e.kind = 'body not read'; e.why = String(err.message).slice(0, 80); }
      } else if (e && !e.kind) e.kind = /event-stream/.test(e.type ?? '') ? 'stream' : (e.status && e.status < 400 ? 'served' : 'status ' + e.status);
    } else if (method === 'Network.loadingFailed') {
      const e = pending.get(params.requestId);
      if (e) { e.kind = 'FAILED'; e.why = params.errorText; }
    } else if (method === 'Runtime.consoleAPICalled' && ['error', 'warning', 'assert'].includes(params.type)) {
      console_.push({ type: params.type, text: params.args.map((a) => a.value ?? a.description ?? '').join(' ').slice(0, 300) });
    } else if (method === 'Runtime.exceptionThrown') {
      console_.push({ type: 'exception', text: String(params.exceptionDetails?.exception?.description ?? params.exceptionDetails?.text).slice(0, 300) });
    } else if (method === 'Log.entryAdded' && params.entry.level === 'error') {
      console_.push({ type: 'log', text: `${params.entry.text} ${params.entry.url ?? ''}`.slice(0, 300) });
    }
  }
};
const settle = async (ms) => { const t0 = Date.now(); while (Date.now() - t0 < ms) { await drain(); await sleep(150); } };
const shot = async (name, note) => { await drain(); await b.shot(path.join(OUT, `${name}.png`)); const text = await b.evaluate('document.body.innerText').catch(() => ''); steps.push({ name, note, url: await b.evaluate('location.href').catch(() => ''), text: String(text).replace(/\s+/g, ' ').slice(0, 400) }); console.log(`[${name}] ${note}`); };

try {
  await b.send('Log.enable').catch(() => {});
  await b.send('Page.navigate', { url: BASE });
  const emailSel = 'input[type=email], input[name=email], input[placeholder=Email]';
  // the page loads some 2,300 files before it shows the form: wait for the form, not for a fixed time
  for (let t = Date.now(); Date.now() - t < 90000; ) {
    await drain();
    if (await b.evaluate(`!!document.querySelector(${JSON.stringify(emailSel)})`).catch(() => false)) break;
    await sleep(500);
  }
  await settle(2000);
  await shot('01-sign-in-page', 'the gateway\'s own page, before any caller');
  const hasEmail = await b.evaluate(`!!document.querySelector(${JSON.stringify(emailSel)})`).catch(() => false);
  if (hasEmail) {
    await b.evaluate(`document.querySelector(${JSON.stringify(emailSel)}).focus()`);
    await b.send('Input.insertText', { text: EMAIL });
    await b.send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: '\r' });
    await settle(3000);
    const pw = 'document.querySelector("input[type=password]")';
    if (await b.evaluate('!!' + pw).catch(() => false)) {
      await shot('02-password-step', 'the e-mail was accepted');
      await b.evaluate(pw + '.focus()');
      await b.send('Input.insertText', { text: PASSWORD });
      await b.send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: '\r' });
      await settle(12000);
      await shot('03-after-sign-in', 'twelve seconds after the password');
    } else await shot('02-no-password-field', 'no password field appeared');
  } else await shot('02-no-email-field', 'the page has no e-mail field');
  await b.send('Page.navigate', { url: `${BASE}/objects/people` });
  const t0 = Date.now();
  let rows = 0;
  while (Date.now() - t0 < WAIT) {
    await drain();
    rows = await b.evaluate('document.querySelectorAll("[data-testid^=row-id]").length').catch(() => 0);
    if (rows > 5) break;
    await sleep(500);
  }
  await settle(4000);
  await shot('04-people', rows > 5 ? `the People table shows ${rows} rows` : `no People table after ${WAIT / 1000} s`);
  const finalUrl = await b.evaluate('location.href').catch(() => '');
  // sign out through the page's own API call, so no session is left (best effort; the store is a scratch copy anyway)
  await b.evaluate(`fetch('/metadata', {method: 'POST', credentials: 'include', headers: {'content-type': 'application/json', 'x-twenty-session-cookie': '1'}, body: JSON.stringify({query: 'mutation { signOut }'})}).then(r => r.status)`).catch(() => null);
  await settle(500);
  const rowsShown = rows > 5 ? await b.evaluate('[...document.querySelectorAll("[data-testid^=row-id]")].slice(0,5).map(r=>r.innerText.replace(/\\s+/g," ").trim())').catch(() => []) : [];
  const api = requests.filter((r) => /^\/(graphql|metadata)$/.test(r.path));
  const summary = { people_table_rows: rows, final_url: finalUrl, requests: requests.length, api_requests: api.length, by_kind: {} };
  for (const r of requests) summary.by_kind[r.kind || 'unclassified'] = (summary.by_kind[r.kind || 'unclassified'] ?? 0) + 1;
  fs.writeFileSync(path.join(OUT, 'first-boot.json'), JSON.stringify({ summary, steps, rowsShown, console: console_, requests }, null, 1));
  console.log(JSON.stringify(summary));
  console.log(`console errors: ${console_.length}`);
} finally {
  await b.close();
}
process.exit(0);
