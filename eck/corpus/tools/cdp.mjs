// Minimal Chrome DevTools driver (no dependencies, Node 22+): headless Chrome with a
// throw-away profile. Used where the claude-in-chrome extension is not connected.
// Copied from eck/wms-app/tools/cdp.mjs for the corpus recorder (WP-007); the copy
// removes its throw-away profile on close.
//   import { launch } from './cdp.mjs'; const b = await launch(); await b.goto(url); ...
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const CHROME = process.env.CHROME ?? 'C:/Program Files/Google/Chrome/Application/chrome.exe';
const ENTER = String.fromCharCode(13);
const ANSWER_MS = 60000;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

export const launch = async ({ port = 9333, width = 1500, height = 950 } = {}) => {
  const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'cdp-profile-'));
  const proc = spawn(CHROME, [
    '--headless=new', `--remote-debugging-port=${port}`, `--user-data-dir=${profile}`,
    `--window-size=${width},${height}`, '--lang=en-US', '--accept-lang=en-US', '--no-first-run', '--no-default-browser-check', 'about:blank',
  ], { stdio: 'ignore' });
  let target;
  for (let i = 0; i < 150; i++) {
    try {
      const list = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
      target = list.find((t) => t.type === 'page');
      if (target) break;
    } catch { /* not up yet */ }
    await sleep(200);
  }
  if (!target) throw new Error('chrome did not start');
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((r) => ws.addEventListener('open', r, { once: true }));
  let id = 0; const pending = new Map(); const events = [];
  let crashed = false;
  // a file the browser could not take (net::ERR_NETWORK_CHANGED, net::ERR_INSUFFICIENT_RESOURCES) leaves the page empty for good, and the page says
  // nothing about it: counted here, so that it is not taken for a slow server
  const files = new Map(); const lost = [];
  const watchFiles = ({ method, params }) => {
    if (method === 'Network.requestWillBeSent') {
      const { url } = params.request;
      if (url.startsWith('http') && new URL(url).origin === new URL(params.documentURL).origin && !/^\/(graphql|metadata|admin-panel|rest)\b/.test(new URL(url).pathname)) files.set(params.requestId, new URL(url).pathname);
    } else if (method === 'Network.loadingFinished') files.delete(params.requestId);
    else if (method === 'Network.loadingFailed') {
      if (files.has(params.requestId) && !params.canceled) lost.push({ at: Date.now(), path: files.get(params.requestId).slice(-80), why: params.errorText || params.blockedReason });
      files.delete(params.requestId);
    }
  };
  ws.addEventListener('message', (m) => {
    const msg = JSON.parse(m.data);
    if (msg.method === 'Inspector.targetCrashed') { crashed = true; for (const answer of pending.values()) answer({ error: 'the page crashed' }); pending.clear(); return; }
    if (msg.id && pending.has(msg.id)) { pending.get(msg.id)(msg); pending.delete(msg.id); } else { watchFiles(msg); events.push(msg); }
  });
  const send = (method, params = {}) => new Promise((res, rej) => {
    if (crashed) { rej(new Error('the page crashed')); return; }
    const i = ++id;
    const late = setTimeout(() => { pending.delete(i); rej(new Error(`the browser did not answer ${method} in ${ANSWER_MS / 1000} s`)); }, ANSWER_MS);
    pending.set(i, (m) => { clearTimeout(late); if (m.error) rej(new Error(JSON.stringify(m.error))); else res(m.result); });
    ws.send(JSON.stringify({ id: i, method, params }));
  });
  await send('Inspector.enable'); await send('Page.enable'); await send('Runtime.enable'); await send('Network.enable');
  await send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
  const evaluate = async (expression) => {
    const r = await send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? 'eval error');
    return r.result.value;
  };
  const filesLost = (since = 0) => { const list = lost.filter((f) => f.at >= since); return list.length ? { files: list.length, why: list[0].why, first: list[0].path } : null; };
  /** Loads a page in full and waits until `shown` holds in it: whether it does. A page that lost files is loaded once more, and that is said.
   *  `meanwhile` is called at every look. */
  const load = async (url, shown, ms = 120000, meanwhile = null) => {
    for (let again = false; ; again = true) {
      const since = Date.now(); let is = false; await send('Page.navigate', { url });
      for (let gone = null; !is && Date.now() - since < ms && !(gone && Date.now() - gone > 5000);) {
        try { is = !!(await evaluate(shown)); } catch (e) { if (crashed) throw e; /* else the page is not ready */ }
        await meanwhile?.(); if (!again && filesLost(since)) gone ??= Date.now();
        if (!is) await sleep(400);
      }
      const gone = filesLost(since); if (gone) console.log(`LOST FILES ${new URL(url).pathname}: ${JSON.stringify(gone)}; ${is ? 'the page is there' : again ? 'the second load too' : 'loaded again'}`);
      if (is || again || !gone) return is;
    }
  };
  return {
    send, evaluate, events, sleep, load, filesLost,
    goto: async (url, wait = 2500) => { await send('Page.navigate', { url }); await sleep(wait); },
    text: () => evaluate('document.body.innerText'),
    shot: async (file) => {
      const { data } = await send('Page.captureScreenshot', { format: 'png' });
      fs.writeFileSync(file, Buffer.from(data, 'base64')); return file;
    },
    type: async (text) => send('Input.insertText', { text }),
    key: async (key) => { await send('Input.dispatchKeyEvent', { type: 'keyDown', key, code: key, windowsVirtualKeyCode: key === 'Enter' ? 13 : 0 }); await send('Input.dispatchKeyEvent', { type: 'keyUp', key, code: key }); },
    // click the first visible element whose text matches
    clickText: (text, sel = 'button, a, div[role=button], span') => evaluate(`(() => {
      const els=[...document.querySelectorAll(${JSON.stringify(sel)})].filter(e=>e.innerText&&e.innerText.trim()===${JSON.stringify(text)}&&e.offsetParent);
      if(!els.length) return false; els[0].click(); return true; })()`),
    focusSelector: (sel) => evaluate('(() => { const e = document.querySelector(' + JSON.stringify(sel) + '); if (!e) return false; e.focus(); return true; })()'),
    waitFor: async (expr, timeout = 40000) => {
      const t0 = Date.now();
      while (Date.now() - t0 < timeout) {
        try { if (await evaluate(expr)) return true; } catch (e) { if (crashed) throw e; /* else the page is not ready */ }
        await sleep(500);
      }
      return false;
    },
    login: async (base, email, password) => {
      const emailSel = 'input[type=email], input[name=email], input[placeholder=Email]';
      const pre = 'document.querySelector(' + JSON.stringify(emailSel) + ')';
      if (!(await load(base, '!!' + pre, 60000))) return 'page did not render';
      if (!(await evaluate('!!' + pre))) return 'already signed in';
      await evaluate(pre + '.focus()');
      await send('Input.insertText', { text: email });
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: ENTER });
      const pw = 'document.querySelector("input[type=password]")';
      const t1 = Date.now(); let ok2 = false; const entered = t1;
      while (Date.now() - t1 < 20000) { try { if (await evaluate('!!' + pw)) { ok2 = true; break; } } catch {} await sleep(400); }
      if (!ok2) return 'no password field';
      await evaluate(pw + '.focus()');
      await send('Input.insertText', { text: password });
      await send('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: ENTER });
      const inside = `!${pw} && /Settings/.test(document.body.innerText)`;
      let ok3 = await (async () => { const t0 = Date.now(); while (Date.now() - t0 < 40000) { try { if (await evaluate(inside)) return true; } catch {} await sleep(500); } return false; })();
      if (!ok3 && filesLost(entered)) ok3 = await load(base, inside, 60000);
      return ok3 ? 'signed in' : 'login not confirmed';
    },
    // real mouse click at the centre of the visible element whose own text equals `text` (topmost-leftmost wins)
    mouseClickText: async (text, { minY = 0, maxY = 1e9 } = {}) => {
      const pt = await evaluate('(() => { const out = []; for (const e of document.querySelectorAll("*")) { if (e.children.length > 3) continue; const t = (e.innerText || "").trim(); if (t !== ' + JSON.stringify(text) + ') continue; const r = e.getBoundingClientRect(); if (r.width === 0 || r.height === 0 || r.y < ' + minY + ' || r.y > ' + maxY + ') continue; out.push({ x: r.x + r.width / 2, y: r.y + r.height / 2, a: r.width * r.height }); } out.sort((a, b) => a.a - b.a); return out[0] || null; })()');
      if (!pt) return false;
      for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x: pt.x, y: pt.y, button: 'left', clickCount: 1 });
      return true;
    },
    close: async () => {
      try { await send('Browser.close'); } catch {}
      ws.close(); proc.kill(); await sleep(500);
      try { fs.rmSync(profile, { recursive: true, force: true }); } catch { /* still locked: leave it in the temp directory */ }
    },
  };
};
