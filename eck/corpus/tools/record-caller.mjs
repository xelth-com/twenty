// Records corpus sessions as ANOTHER member of the seeded workspace (WP-061, part B.2): the same session scripts as the corpus
// (tools/sessions/), the same recorder, a different person signed in.
//
//   ECK_CRM_BIN=<eck-crm binary> node eck/corpus/tools/record-caller.mjs --email <member e-mail> --label <role name>
//        --out eck/corpus/v2.59.3-callers/<label> [--password <p> (default: the seed's password, DEMO_PASSWORD of lib.mjs, which every seeded member has)]
//        [--sessions 01-navigation,03-record-pages] [--listen 127.0.0.1:3440] [--chrome-port 9361]
//        [--rec-dir <dir outside the repository>] [--upstream http://127.0.0.1:3411]
//
// What differs from record.mjs: the gateway listens on --listen (default 127.0.0.1:3440; the browser opens http://localhost:<that
// port>), not on 3410; the member signing in is the one given, and the recording's `principal` is the role's --label (never the
// e-mail); Chrome's debugging port is --chrome-port. The gateway is the plain recording proxy: no native store. A session that
// fails part-way keeps the requests recorded until then and is marked `completed: false` with the error in `sessions.json`.
//
// The recorded files hold response bodies of the reference's demo workspace; the recorder keeps no Authorization or Cookie header.
import fs from 'node:fs';
import path from 'node:path';
import { DEMO_PASSWORD, ECK, makeContext, openBrowser, sleep, startGateway, CONTRACT_VERSION, REFERENCE_URL } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const email = opt('email', '');
const label = opt('label', '');
const out = path.resolve(opt('out', ''));
if (!email || !label || !opt('out', '')) throw new Error('usage: record-caller.mjs --email <e-mail> --label <role name> --out <dir> [--sessions a,b] [--listen host:port]');
const password = opt('password', DEMO_PASSWORD);
const listen = opt('listen', '127.0.0.1:3440');
const base = `http://localhost:${listen.split(':')[1]}`;
const chromePort = Number(opt('chrome-port', '9361'));
const upstream = opt('upstream', REFERENCE_URL);
const recDir = path.resolve(opt('rec-dir', path.join(ECK, '..', '..', 'wp061-scratch', `rec-${label}`)));
const names = opt('sessions', '01-navigation,03-record-pages').split(',');

fs.mkdirSync(out, { recursive: true });
fs.mkdirSync(recDir, { recursive: true });
const summary = [];

for (const name of names) {
  const mod = await import(`./sessions/${name}.mjs`);
  console.log(`\n== ${name} as ${label}: ${mod.title}`);
  const tmpRec = path.join(recDir, `${name}.rec`);
  fs.rmSync(tmpRec, { recursive: true, force: true });
  const gateway = await startGateway({ recordDir: tmpRec, listen, upstream, logFile: path.join(recDir, `${name}.gateway.log`), env: { ECK_CRM_RECORD_PRINCIPAL: label } });
  const b = await openBrowser({ port: chromePort });
  const steps = [];
  const entry = { session: name, title: mod.title, completed: false, error: null, steps };
  try {
    const ctx = makeContext(b, steps);
    ctx.step(`Open ${base} in a fresh headless Chrome (empty profile), sign in as the member of the role "${label}" (e-mail, Enter, password, Enter)`);
    const result = await b.login(base, email, password);
    if (result !== 'signed in') throw new Error(`sign-in failed: ${result}`);
    await b.settle({ quiet: 1500, timeout: 60000 });
    entry.signed_in = true;
    await mod.default(ctx);
    await b.settle({ quiet: 2000 });
    entry.completed = true;
  } catch (err) {
    entry.error = String(err.message).slice(0, 300);
    entry.signed_in ??= false;
    try { await b.shot(path.join(recDir, `${name}.failure.png`)); } catch { /* browser gone */ }
    console.error(`  FAILED: ${entry.error}`);
  } finally {
    b.track();
    fs.writeFileSync(path.join(recDir, `${name}.net.json`), JSON.stringify(b.netlog));
    await b.close();
    await gateway.stop();
  }
  const files = fs.readdirSync(tmpRec).filter((f) => f.endsWith('.jsonl'));
  if (files.length === 1) {
    fs.copyFileSync(path.join(tmpRec, files[0]), path.join(out, `${name}.jsonl`));
    entry.requests = fs.readFileSync(path.join(out, `${name}.jsonl`), 'utf8').split('\n').filter(Boolean).length;
    console.log(`  recorded ${entry.requests} requests -> ${path.join(out, `${name}.jsonl`)}`);
  } else { entry.requests = 0; console.error(`  expected one recording in ${tmpRec}, found ${files.length}`); }
  summary.push(entry);
  await sleep(1500);
}
// a re-run of one session replaces that session's entry and keeps the others
const summaryFile = path.join(out, 'sessions.json');
const before = fs.existsSync(summaryFile) ? JSON.parse(fs.readFileSync(summaryFile, 'utf8')).sessions.filter((x) => !summary.some((y) => y.session === x.session)) : [];
fs.writeFileSync(summaryFile, `${JSON.stringify({ role: label, reference: `Twenty ${CONTRACT_VERSION}`, sessions: [...before, ...summary].sort((a, b) => a.session.localeCompare(b.session)) }, null, 1)}\n`);
console.log('\ndone');
