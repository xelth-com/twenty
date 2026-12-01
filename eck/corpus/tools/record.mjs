// Records the corpus (WP-007): one scripted browser session per file, each against a freshly
// started gateway with recording on.
//
//   node eck/corpus/tools/record.mjs [--only 01-navigation,02-table-views]
//        [--mode proxy|direct]        proxy = through the gateway (records); direct = through a plain
//                                     TCP relay, no gateway: the baseline "what the browser does
//                                     without the proxy"
//        [--rec-dir <dir>]            outside the repository; default: <repo parent>/rec
//        [--out <dir>]                where the .jsonl files go (proxy mode); default eck/corpus/<version>
//        [--version v2.59.3]          default: ECK_CONTRACT_VERSION
//   ECK_REFERENCE (default http://127.0.0.1:3411) is the stock server; ECK_GATEWAY_URL (default http://localhost:3410) the gateway's
//   address for the browser; ECK_CONTRACT_VERSION the release the recordings are filed under (WP-071).
//
// Needs: the stock Twenty server answering at ECK_REFERENCE and configured with the public address
// http://localhost:3410, the gateway's port free, the gateway built (cargo build -p crm-gateway), Chrome.
// Output next to the recordings in <rec-dir>: <session>.steps.json, <session>.<mode>.net.json (what the
// browser saw), <session>.gateway.log (method, path, status of every request the gateway forwarded).
import fs from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import { CONTRACT_VERSION, ECK, GATEWAY_PORT, HERE, GATEWAY_URL, REFERENCE, makeContext, openBrowser, signIn, sleep, startGateway } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const MODE = opt('mode', 'proxy');
const VERSION = opt('version', CONTRACT_VERSION);
const REC_DIR = path.resolve(opt('rec-dir', path.join(ECK, '..', '..', 'rec')));
const OUT = path.resolve(opt('out', path.join(ECK, 'corpus', VERSION)));
const ALL = fs.readdirSync(path.join(HERE, 'sessions')).filter((f) => f.endsWith('.mjs')).map((f) => f.replace(/\.mjs$/, '')).sort();
const only = opt('only', '');
const NAMES = only ? only.split(',') : ALL;

/** A byte relay: what an SSH tunnel does. No HTTP is understood. */
const startRelay = (listenPort, targetPort) => new Promise((resolve, reject) => {
  const sockets = new Set();
  const server = net.createServer((client) => {
    const upstream = net.connect(targetPort, '127.0.0.1');
    sockets.add(client); sockets.add(upstream);
    client.pipe(upstream); upstream.pipe(client);
    const end = () => { client.destroy(); upstream.destroy(); sockets.delete(client); sockets.delete(upstream); };
    client.on('error', end); upstream.on('error', end); client.on('close', end); upstream.on('close', end);
  });
  server.on('error', reject);
  server.listen(listenPort, '127.0.0.1', () => resolve({ stop: async () => { for (const s of sockets) s.destroy(); await new Promise((r) => server.close(r)); } }));
});

const preflight = async () => {
  try { const r = await fetch(`${REFERENCE}/healthz`); if (!r.ok) throw new Error(`status ${r.status}`); } catch (e) { throw new Error(`the Twenty server does not answer at ${REFERENCE}: ${e.message}`); }
  const free = await new Promise((r) => { const s = net.connect(GATEWAY_PORT, '127.0.0.1'); s.on('connect', () => { s.destroy(); r(false); }); s.on('error', () => r(true)); });
  if (!free) throw new Error(`port ${GATEWAY_PORT} is not free`);
};

const runSession = async (name) => {
  const mod = await import(`./sessions/${name}.mjs`);
  console.log(`\n== ${name}: ${mod.title} (${MODE})`);
  fs.mkdirSync(REC_DIR, { recursive: true });
  const tmpRec = path.join(REC_DIR, `${name}.${MODE}.rec`);
  fs.rmSync(tmpRec, { recursive: true, force: true });
  let gateway = null;
  let relay = null;
  if (MODE === 'proxy') gateway = await startGateway({ recordDir: tmpRec, logFile: path.join(REC_DIR, `${name}.gateway.log`) });
  else relay = await startRelay(GATEWAY_PORT, Number(new URL(REFERENCE).port));
  const b = await openBrowser();
  const steps = [];
  try {
    const ctx = makeContext(b, steps);
    ctx.step(`Open ${GATEWAY_URL} in a fresh headless Chrome (empty profile), sign in as tim@apple.dev (e-mail, Enter, password, Enter)`);
    await signIn(b);
    await mod.default(ctx);
    await b.settle({ quiet: 2000 });
  } catch (err) {
    try { await b.shot(path.join(REC_DIR, `${name}.${MODE}.failure.png`)); } catch { /* browser gone */ }
    console.error(`  FAILED: ${err.message}\n  (screenshot in ${REC_DIR})`);
    process.exitCode = 1;
    throw err;
  } finally {
    b.track();
    fs.writeFileSync(path.join(REC_DIR, `${name}.${MODE}.net.json`), JSON.stringify(b.netlog));
    fs.writeFileSync(path.join(REC_DIR, `${name}.steps.json`), JSON.stringify({ title: mod.title, steps }, null, 1));
    await b.close();
    if (gateway) await gateway.stop();
    if (relay) await relay.stop();
  }
  if (MODE === 'proxy') {
    const files = fs.readdirSync(tmpRec).filter((f) => f.endsWith('.jsonl'));
    if (files.length !== 1) throw new Error(`expected one recording in ${tmpRec}, found ${files.length}`);
    fs.mkdirSync(OUT, { recursive: true });
    fs.copyFileSync(path.join(tmpRec, files[0]), path.join(OUT, `${name}.jsonl`));
    const lines = fs.readFileSync(path.join(OUT, `${name}.jsonl`), 'utf8').split('\n').filter(Boolean).length;
    console.log(`  recorded ${lines} requests -> ${path.join(OUT, `${name}.jsonl`)}`);
  }
  await sleep(1500);
};

await preflight();
for (const name of NAMES) await runSession(name);
console.log('\nall sessions done');
