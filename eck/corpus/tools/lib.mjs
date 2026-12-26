// Helpers for the corpus sessions (WP-007): the gateway process, and a browser
// wrapper on top of cdp.mjs with real mouse and keyboard input, and a notion of
// "the page has stopped asking" so a session waits for what it clicked.
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { launch } from './cdp.mjs';

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
export const HERE = path.dirname(fileURLToPath(import.meta.url));
export const ECK = path.resolve(HERE, '..', '..');

// The release the tools work on (WP-071 1a): one value picks the contract and corpus directories. The default is the release the engine is
// built for (`eck/REFERENCE_VERSION`); another one needs `ECK_CONTRACT_VERSION` and its reference's address.
export const CONTRACT_VERSION = process.env.ECK_CONTRACT_VERSION ?? fs.readFileSync(path.join(ECK, 'REFERENCE_VERSION'), 'utf8').trim();
export const CONTRACT_DIR = path.join(ECK, 'contract', CONTRACT_VERSION);
export const CORPUS_DIR = path.join(ECK, 'corpus', CONTRACT_VERSION);
export const CALLERS_CORPUS_DIR = path.join(ECK, 'corpus', `${CONTRACT_VERSION}-callers`);
export const REFERENCE_URL = process.env.ECK_REFERENCE ?? 'http://127.0.0.1:3411';
export const REFERENCE_HOST = process.env.ECK_REFERENCE_HOST ?? new URL(REFERENCE_URL).host;
export const REFERENCE_PORT = Number(new URL(REFERENCE_URL).port);
export const GATEWAY_URL = process.env.ECK_GATEWAY_URL ?? 'http://localhost:3410';
export const DEMO_EMAIL = 'tim@apple.dev';
export const DEMO_PASSWORD = 'tim@apple.dev';

const exe = (name) => (process.platform === 'win32' ? `${name}.exe` : name);
export const targetDir = () => process.env.CARGO_TARGET_DIR ?? path.join(ECK, 'target');
export const gatewayBinary = () => process.env.ECK_CRM_BIN ?? path.join(targetDir(), 'debug', exe('eck-crm'));

/** Starts the gateway with recording on; resolves once /eck/healthz answers. */
export const startGateway = async ({ recordDir, listen = '127.0.0.1:3410', upstream = REFERENCE_URL, logFile, noRecord = false, env = {} }) => {
  if (!noRecord) fs.mkdirSync(recordDir, { recursive: true });
  const log = logFile ? fs.openSync(logFile, 'w') : 'ignore';
  const proc = spawn(gatewayBinary(), [], {
    env: {
      ...process.env,
      ECK_CRM_LISTEN: listen,
      ECK_CRM_UPSTREAM: upstream,
      ECK_CRM_RECORD_DIR: noRecord ? '' : recordDir, // empty = recording off
      ECK_CRM_RECORD_PRINCIPAL: 'demo-admin',
      // method, path, status only; header values and bodies are never logged
      RUST_LOG: 'crm_gateway=debug',
      NO_COLOR: '1',
      ...env, // for example the ECK_CRM_NATIVE_* variables of WP-036
    },
    stdio: ['ignore', log, log],
  });
  let exited = false;
  proc.on('exit', () => { exited = true; });
  proc.on('error', (err) => { exited = true; throw new Error(`cannot start ${gatewayBinary()}: ${err.message} (set ECK_CRM_BIN or CARGO_TARGET_DIR)`); });
  const url = `http://${listen}`;
  // a debug build opening a large store can take longer than ten seconds on a busy machine (WP-064 stage 3): up to 90 s
  for (let i = 0; i < 450; i++) {
    if (exited) throw new Error('the gateway exited at start-up (is port 3410 free?)');
    try { if ((await fetch(`${url}/eck/healthz`)).ok) break; } catch { /* not up yet */ }
    await sleep(200);
    if (i === 449) { proc.kill(); throw new Error('the gateway did not come up'); }
  }
  return {
    url,
    // Every record is flushed as it is written; the pause lets the writer drain.
    stop: async () => {
      await sleep(1500);
      proc.kill();
      await new Promise((r) => (exited ? r() : proc.once('exit', r)));
      if (typeof log === 'number') fs.closeSync(log);
    },
  };
};

/** A browser with the helpers sessions use. */
export const openBrowser = async ({ port = 9340 } = {}) => {
  const b = await launch({ port, width: 1500, height: 950 });
  const inflight = new Map(); // requestId -> url, for /graphql, /metadata and /rest
  // What the browser itself saw: method, path, operation name, status, content type, in request order.
  const netlog = [];
  const netIndex = new Map();
  /** Moves the browser's network events into `inflight` and `netlog`. */
  const track = () => {
    const events = b.events.splice(0);
    for (const { method, params } of events) {
      if (method === 'Network.requestWillBeSent') {
        const url = new URL(params.request.url);
        let op = '';
        try { op = JSON.parse(params.request.postData ?? '{}').operationName ?? ''; } catch { /* not JSON */ }
        const entry = { method: params.request.method, path: url.pathname, op, status: null, type: '', t: Math.round(params.wallTime * 1000) };
        // a body with no operation name (an anonymous query, a subscription): keep its head, to see what it is
        if (!op && params.request.postData) entry.bodyHead = params.request.postData.slice(0, 160);
        if (url.host !== new URL(GATEWAY_URL).host) entry.host = url.host; // not the gateway's address: a third party, never seen by the gateway
        netIndex.set(params.requestId, entry);
        netlog.push(entry);
        if (/\/(graphql|metadata|rest)/.test(url.pathname)) inflight.set(params.requestId, url.pathname);
      } else if (method === 'Network.responseReceived') {
        const entry = netIndex.get(params.requestId);
        const headers = params.response.headers ?? {};
        if (entry) { entry.status = params.response.status; entry.type = String(headers['content-type'] ?? headers['Content-Type'] ?? '').split(';')[0]; }
        if (/event-stream/.test(params.response.mimeType ?? '')) inflight.delete(params.requestId);
      } else if (method === 'Network.loadingFinished' || method === 'Network.loadingFailed') {
        inflight.delete(params.requestId);
        const entry = netIndex.get(params.requestId);
        if (entry) entry.ended = Date.now();
      }
    }
  };
  /** Waits until no API request has been in flight for `quiet` ms. */
  // with ECK_SETTLE_PROBE_URL (the paced relay's /__relay) the page is also not quiet while the relay still holds a request back
  const relayBusy = async () => {
    const url = process.env.ECK_SETTLE_PROBE_URL;
    if (!url) return false;
    try { const j = await (await fetch(url)).json(); return j.queued > 0 || j.awaiting > 0; } catch { return false; }
  };
  // a reference that is reached through a paced relay answers late: ECK_SETTLE_FACTOR (default 1) stretches every wait for the page to go quiet
  const settle = async ({ quiet = 900, timeout: timeout0 = 30000 } = {}) => {
    const timeout = timeout0 * Number(process.env.ECK_SETTLE_FACTOR ?? 1);
    const t0 = Date.now();
    let idleSince = null;
    while (Date.now() - t0 < timeout) {
      track();
      if (inflight.size === 0 && !(await relayBusy())) {
        idleSince ??= Date.now();
        if (Date.now() - idleSince >= quiet) return true;
      } else idleSince = null;
      await sleep(100);
    }
    return false;
  };
  /** What a page that does not show what it should is waiting for: the state of its document, its requests without an end since `since` (the server is
   *  slow) and the files the browser lost (the page stays empty, however fast the server is). */
  const standstill = async (since = 0) => {
    track();
    const page = await b.evaluate(`(() => { const r = performance.getEntriesByType('resource'); return { ready: document.readyState, path: location.pathname, resources: r.length, slowest: r.map((e) => [Math.round(e.duration), e.name.split('/').pop().slice(0, 60)]).sort((x, y) => y[0] - x[0]).slice(0, 5), mounted: document.querySelector('#root')?.childElementCount ?? null, text: document.body.innerText.slice(0, 120) }; })()`).catch((e) => String(e.message));
    const waiting = netlog.filter((e) => !e.ended && e.t >= since).map((e) => ({ path: e.path.slice(0, 120), op: e.op, status: e.status, age: Date.now() - e.t }));
    return { page, waiting: waiting.length, first: waiting.slice(0, 12), filesLost: b.filesLost(since) };
  };
  const mouse = async (type, x, y, extra = {}) => b.send('Input.dispatchMouseEvent', { type, x, y, button: 'left', ...extra });
  const clickAt = async (x, y) => {
    await mouse('mouseMoved', x, y, { button: 'none' });
    await mouse('mousePressed', x, y, { clickCount: 1 });
    await mouse('mouseReleased', x, y, { clickCount: 1 });
  };
  /** Centre of the visible element matching a predicate source evaluated in the page; smallest area wins. */
  const find = async (predicate, { within = 'document', minY = 0, maxY = 1e9, minX = 0, maxX = 1e9, nth = 0, byY = false } = {}) =>
    b.evaluate(`(() => {
      const root = ${within};
      if (!root) return null;
      const test = ${predicate};
      const out = [];
      for (const e of root.querySelectorAll('*')) {
        const r = e.getBoundingClientRect();
        if (r.width === 0 || r.height === 0 || r.y < ${minY} || r.y > ${maxY} || r.x < ${minX} || r.x > ${maxX}) continue;
        const cs = getComputedStyle(e);
        if (cs.visibility === 'hidden' || cs.display === 'none') continue;
        if (test(e)) out.push({ x: r.x + r.width / 2, y: r.y + r.height / 2, a: r.width * r.height, t: (e.innerText || '').trim().slice(0, 60) });
      }
      out.sort(${byY} ? (p, q) => p.y - q.y || p.x - q.x : (p, q) => p.a - q.a || p.y - q.y || p.x - q.x);
      return out[${nth}] ?? null;
    })()`);
  const textEq = (text) => `(e) => e.children.length <= 3 && (e.innerText || '').trim() === ${JSON.stringify(text)}`;
  const api = {
    ...b, settle, standstill, netlog, track, clickAt, find, inflight: () => { track(); return inflight.size; },
    mouse,
    /** Real click on the element whose text equals `text`; throws if there is none. */
    click: async (text, opts = {}) => {
      const pt = await find(textEq(text), opts);
      if (!pt) throw new Error(`click: no visible element with the text ${JSON.stringify(text)}`);
      await clickAt(pt.x, pt.y);
      return pt;
    },
    /** Real click on the first element matching a CSS selector. */
    clickSelector: async (selector, { nth = 0, within = 'document' } = {}) => {
      const pt = await find(`(e) => e.matches(${JSON.stringify(selector)})`, { nth, within });
      if (!pt) throw new Error(`clickSelector: nothing visible matches ${selector}`);
      await clickAt(pt.x, pt.y);
      return pt;
    },
    has: async (text, opts = {}) => !!(await find(textEq(text), opts)),
    waitForText: async (text, timeout = 30000, opts = {}) => {
      const t0 = Date.now();
      while (Date.now() - t0 < timeout) {
        if (await find(textEq(text), opts)) return true;
        await sleep(300);
      }
      return false;
    },
    hover: async (x, y) => mouse('mouseMoved', x, y, { button: 'none' }),
    wheel: async (x, y, deltaY) => { await mouse('mouseMoved', x, y, { button: 'none' }); await b.send('Input.dispatchMouseEvent', { type: 'mouseWheel', x, y, deltaX: 0, deltaY }); },
    press: async (key, { code = key, vk = 0, text } = {}) => {
      await b.send('Input.dispatchKeyEvent', { type: 'keyDown', key, code, windowsVirtualKeyCode: vk, ...(text ? { text } : {}) });
      await b.send('Input.dispatchKeyEvent', { type: 'keyUp', key, code, windowsVirtualKeyCode: vk });
    },
    enter: async () => api.press('Enter', { vk: 13, text: String.fromCharCode(13) }),
    escape: async () => api.press('Escape', { vk: 27 }),
    /** Types text the way a user does: one key event per character, so debounced inputs fire. */
    typeSlowly: async (text, delay = 60) => {
      for (const ch of text) { await b.send('Input.dispatchKeyEvent', { type: 'char', text: ch }); await sleep(delay); }
    },
    path: () => b.evaluate('location.pathname + location.search'),
    /** Opens a path of the app without reloading it (history API), the way a link click does. */
    spaGoto: async (p) => { await b.evaluate(`(() => { history.pushState({}, '', ${JSON.stringify(p)}); dispatchEvent(new PopStateEvent('popstate')); })()`); },
  };
  return api;
};

/** Context handed to a session: the browser plus a step log that becomes the README. */
export const makeContext = (b, steps) => ({
  b,
  base: GATEWAY_URL,
  /** Names the next stretch of the session in the README. */
  step: (text) => { steps.push(text); console.log(`  - ${text}`); },
  settle: (opts) => b.settle(opts),
  sleep,
});

/** Signs in through the frontend, at the gateway's address. */
export const signIn = async (b, base = GATEWAY_URL) => {
  const result = await b.login(base, DEMO_EMAIL, DEMO_PASSWORD);
  if (result !== 'signed in') throw new Error(`sign-in failed: ${result}`);
  await b.settle({ quiet: 1500, timeout: 60000 });
};
