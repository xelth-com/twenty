// A relay in front of a reference that keeps the number of requests it sees under a budget (WP-071 stage 0).
//
//   node eck/corpus/tools/paced-relay.mjs --listen 127.0.0.1:3490 --target http://127.0.0.1:3421 --front <built frontend dir>
//        [--per-minute 36] [--log <file>]
//
// A browser that opens the frontend asks for about two thousand files before the first API request. The reference's budget is for API
// reads, so the relay answers the frontend's own files from the directory the frontend was copied to (the same bytes the reference serves
// from its image) and sends the reference only what is the server's: `/graphql`, `/metadata`, `/rest`, `/auth`, `/file`, `/files`, `/mcp`,
// `/webhooks`, `/client-config`, `/healthz`, plus the application's page once (cached; it carries the settings the server injects).
// Those are queued so that no more than `--per-minute` start in any 60 seconds; the answer and the headers are passed through as they come
// (an event stream stays open). Request and response headers (`Host`, `Origin`, `Cookie`, ...) go through unchanged. The relay holds no
// credential and writes only counts: the log has the time, method and path (never a header or a body).
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const [LISTEN_HOST, LISTEN_PORT] = opt('listen', '127.0.0.1:3490').split(':');
const TARGET = new URL(opt('target', 'http://127.0.0.1:3421'));
const FRONT = path.resolve(opt('front', ''));
const PER_MINUTE = Number(opt('per-minute', '36'));
const LOG = opt('log', '');
if (!opt('front', '') || !fs.existsSync(path.join(FRONT, 'index.html'))) throw new Error('usage: paced-relay.mjs --front <dir with index.html> [--listen h:p] [--target url] [--per-minute n] [--log file]');

const SERVER_PATHS = new Set(['graphql', 'metadata', 'rest', 'auth', 'file', 'files', 'mcp', 'webhooks', 'client-config', 'healthz']);
const TYPES = { '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.html': 'text/html; charset=utf-8', '.png': 'image/png', '.jpg': 'image/jpeg', '.svg': 'image/svg+xml', '.ico': 'image/x-icon', '.woff': 'font/woff', '.woff2': 'font/woff2', '.ttf': 'font/ttf', '.map': 'application/json', '.txt': 'text/plain', '.webmanifest': 'application/manifest+json' };

const started = []; // start times of the requests sent to the target
const queue = [];
let pumping = false;
const stamp = (method, p) => { if (LOG) fs.appendFileSync(LOG, `${new Date().toISOString()} ${method} ${p.split('?')[0]}\n`); };
const pump = async () => {
  if (pumping) return;
  pumping = true;
  while (queue.length) {
    const now = Date.now();
    while (started.length && now - started[0] >= 60000) started.shift();
    if (started.length >= PER_MINUTE) { await new Promise((r) => setTimeout(r, started[0] + 60000 - now + 20)); continue; }
    started.push(Date.now());
    queue.shift()();
  }
  pumping = false;
};
let awaiting = 0; // requests sent to the target that have not yet answered with their headers (an event stream answers at once)
const paced = () => new Promise((resolve) => { queue.push(resolve); pump(); });

const forward = async (req, res, body) => {
  await paced();
  stamp(req.method, req.url);
  awaiting++;
  let answered = false;
  const done = () => { if (!answered) { answered = true; awaiting--; } };
  const up = http.request({ host: TARGET.hostname, port: TARGET.port, method: req.method, path: req.url, headers: req.headers }, (r) => {
    done();
    res.writeHead(r.statusCode, r.headers);
    r.pipe(res);
    r.on('error', () => res.destroy());
  });
  up.on('error', (e) => { done(); if (!res.headersSent) res.writeHead(502, { 'content-type': 'text/plain' }); res.end(`relay: ${e.message}`); });
  res.on('close', () => { done(); up.destroy(); });
  up.end(body);
};

let page = null; // { status, headers, body } of the application's page, taken once
const pageOf = (req) => new Promise((resolve, reject) => {
  if (page) return resolve(page);
  paced().then(() => {
    stamp('GET', '/');
    const up = http.request({ host: TARGET.hostname, port: TARGET.port, method: 'GET', path: '/', headers: { ...req.headers, accept: 'text/html', 'accept-encoding': 'identity' } }, (r) => {
      const chunks = [];
      r.on('data', (c) => chunks.push(c));
      r.on('end', () => { page = { status: r.statusCode, headers: r.headers, body: Buffer.concat(chunks) }; resolve(page); });
    });
    up.on('error', reject);
    up.end();
  });
});

const server = http.createServer((req, res) => {
  const chunks = [];
  req.on('data', (c) => chunks.push(c));
  req.on('end', async () => {
    const body = Buffer.concat(chunks);
    const url = new URL(req.url, 'http://relay');
    const first = url.pathname.split('/')[1] ?? '';
    // what a driver asks to know whether the reference still owes the page an answer; it is not forwarded and not counted
    if (url.pathname === '/__relay') { res.writeHead(200, { 'content-type': 'application/json' }); return res.end(JSON.stringify({ queued: queue.length, awaiting, sentLastMinute: started.length })); }
    try {
      if (SERVER_PATHS.has(first)) return await forward(req, res, body);
      if (req.method !== 'GET' && req.method !== 'HEAD') { res.writeHead(404, { 'content-type': 'application/json' }); return res.end('{"statusCode":404}'); }
      const segments = url.pathname.split('/').filter(Boolean).map(decodeURIComponent);
      const file = path.resolve(FRONT, ...segments);
      if (segments.length && !segments.some((s) => s === '..' || s.startsWith('.')) && file.startsWith(FRONT + path.sep) && fs.existsSync(file) && fs.statSync(file).isFile()) {
        res.writeHead(200, { 'content-type': TYPES[path.extname(file).toLowerCase()] ?? 'application/octet-stream', 'cache-control': 'public, max-age=3600' });
        return res.end(req.method === 'HEAD' ? undefined : fs.readFileSync(file));
      }
      if (/text\/html|\*\/\*/.test(req.headers.accept ?? '')) {
        const p = await pageOf(req);
        const headers = { ...p.headers }; delete headers['content-length']; delete headers['transfer-encoding'];
        res.writeHead(p.status, { ...headers, 'content-length': p.body.length });
        return res.end(req.method === 'HEAD' ? undefined : p.body);
      }
      res.writeHead(404, { 'content-type': 'application/json' });
      res.end('{"message":"Cannot GET","statusCode":404}');
    } catch (e) { if (!res.headersSent) res.writeHead(502, { 'content-type': 'text/plain' }); res.end(`relay: ${e.message}`); }
  });
});
server.listen(Number(LISTEN_PORT), LISTEN_HOST, () => console.log(`relay on ${LISTEN_HOST}:${LISTEN_PORT} -> ${TARGET.origin}, ${PER_MINUTE} a minute, frontend ${FRONT}`));
process.on('SIGTERM', () => process.exit(0));
