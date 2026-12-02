// Replays the corpus against the Node server (A) and the gateway (B) with crm-difftest (WP-007, acceptance 3 and 4).
//
//   node eck/corpus/tools/replay.mjs [--corpus eck/corpus/v2.59.3] [--rec-dir <dir>] [--report <file.json>] [--max-diffs 20]
//        [--operations FindManyPeople,AggregatePeople] [--native-store <dir> --native-definitions <file> [--native-objects person,company] [--unserved refuse|forward] [--text-order refuse|code-point]]
//        [--port 3410] [--only-path /graphql]   (the gateway's port; the Host sent to both servers is always the reference's)
//   --identity (WP-065b): the gateway runs with native identity on (`ECK_CRM_NATIVE_IDENTITY=on`, its public origin the replay's own
//   `http://127.0.0.1:3411`) and the replay signs in THROUGH it, with the demo member's password set in the store by `eck-crm user
//   set-password`: the cookie B is sent is the gateway's own session (`--b-cookie-file`), A's is the reference's.
//   With --native-store the gateway answers the record requests it can from that store (WP-036);
//   --operations replays only those operation names and prints a table per operation.
//
// - signs in as the demo user through the API, the way the frontend does (cookie session), and keeps the
//   cookie in <rec-dir>/session-cookie.txt - outside the repository; the value is never printed;
// - starts the gateway (no recording) on 127.0.0.1:<port> (default 3410) in front of 127.0.0.1:3411;
// - runs crm-difftest with --a http://127.0.0.1:3411 --b http://127.0.0.1:3410 (Host and Origin as the server expects);
// - prints crm-difftest's output and exits with its exit code.
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { DEMO_EMAIL, DEMO_PASSWORD, ECK, startGateway, targetDir, CORPUS_DIR, REFERENCE_URL, REFERENCE_HOST } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const CORPUS = path.resolve(opt('corpus', CORPUS_DIR));
const REC_DIR = path.resolve(opt('rec-dir', path.join(ECK, '..', '..', 'rec')));
const IGNORE = path.resolve(opt('ignore', path.join(ECK, 'corpus', 'ignore.toml')));
const A = REFERENCE_URL;
const PORT = opt('port', '3410'); // the gateway's own port; the Host the servers see does not depend on it
const B = `http://127.0.0.1:${PORT}`;
const ORIGIN = 'http://localhost:3410'; // the address the server was told is its own (sign-in)
// The server refuses a cookie-authenticated request whose Origin is not the one derived from its Host header
// (403 CSRF_ORIGIN_MISMATCH). Both servers must therefore see the same Host: A is reached by it naturally;
// B is reached at the gateway's own address with this Host sent explicitly, which the gateway forwards unchanged.
const REPLAY_HOST = REFERENCE_HOST;
const REPLAY_ORIGIN = `http://${REPLAY_HOST}`;
const IDENTITY = args.includes('--identity');

const post = (body) => new Promise((resolve, reject) => {
  const req = http.request(`${A}/metadata`, {
    method: 'POST',
    headers: { 'content-type': 'application/json', host: 'localhost:3410', origin: ORIGIN, 'x-twenty-session-cookie': '1' },
  }, (res) => {
    let data = '';
    res.on('data', (c) => { data += c; });
    res.on('end', () => resolve({ headers: res.headers, json: JSON.parse(data) }));
  });
  req.on('error', reject);
  req.end(JSON.stringify(body));
});

const signIn = async () => {
  const login = await post({ query: `mutation { getLoginTokenFromCredentials(email: "${DEMO_EMAIL}", password: "${DEMO_PASSWORD}", origin: "${ORIGIN}") { loginToken { token } } }` });
  const loginToken = login.json.data?.getLoginTokenFromCredentials?.loginToken?.token;
  if (!loginToken) throw new Error('sign-in: no login token');
  const auth = await post({ query: `mutation { getAuthTokensFromLoginToken(loginToken: "${loginToken}", origin: "${ORIGIN}") { tokens { accessOrWorkspaceAgnosticToken { token } } } }` });
  const cookies = (auth.headers['set-cookie'] ?? []).map((c) => c.split(';')[0]).filter((c) => c.startsWith('twenty-session='));
  if (cookies.length !== 1) throw new Error('sign-in: no session cookie in the answer');
  fs.mkdirSync(REC_DIR, { recursive: true });
  const file = path.join(REC_DIR, 'session-cookie.txt');
  fs.writeFileSync(file, cookies[0]);
  return file;
};

/** A control: a replay with a session the server does not accept compares two "Authentication required"
 *  answers and reports "equal" for everything. Refuse to start unless the session reads real data from A. */
const assertSessionWorks = (cookieFile) => new Promise((resolve, reject) => {
  const req = http.request(`${A}/metadata`, {
    method: 'POST',
    headers: { 'content-type': 'application/json', host: REPLAY_HOST, origin: REPLAY_ORIGIN, 'x-twenty-session-cookie': '1', cookie: fs.readFileSync(cookieFile, 'utf8').trim() },
  }, (res) => {
    let data = '';
    res.on('data', (c) => { data += c; });
    res.on('end', () => {
      try { if (JSON.parse(data).data?.currentUser?.email === DEMO_EMAIL) return resolve(); } catch { /* fall through */ }
      reject(new Error(`the session is not accepted by A with Host ${REPLAY_HOST} (status ${res.statusCode}): a replay would compare error answers`));
    });
  });
  req.on('error', reject);
  req.end(JSON.stringify({ query: '{ currentUser { email } }' }));
});

/** Signs the demo member in at the gateway (native identity) and keeps its session cookie beside the other one. */
const signInGateway = async () => {
  const call = (body) => new Promise((resolve, reject) => {
    const req = http.request(`${B}/metadata`, { method: 'POST', headers: { 'content-type': 'application/json', host: REPLAY_HOST, origin: REPLAY_ORIGIN, 'x-twenty-session-cookie': '1' } }, (res) => {
      let data = ''; res.on('data', (c) => { data += c; }); res.on('end', () => resolve({ headers: res.headers, json: JSON.parse(data) }));
    });
    req.on('error', reject); req.end(JSON.stringify(body));
  });
  const login = await call({ query: `mutation { getLoginTokenFromCredentials(email: "${DEMO_EMAIL}", password: "${DEMO_PASSWORD}", origin: "${REPLAY_ORIGIN}") { loginToken { token } } }` });
  const loginToken = login.json.data?.getLoginTokenFromCredentials?.loginToken?.token;
  if (!loginToken) throw new Error(`sign-in at the gateway: ${login.json.errors?.[0]?.message ?? 'no login token'}`);
  const auth = await call({ query: `mutation { getAuthTokensFromLoginToken(loginToken: "${loginToken}", origin: "${REPLAY_ORIGIN}") { tokens { accessOrWorkspaceAgnosticToken { token } } } }` });
  const cookies = (auth.headers['set-cookie'] ?? []).map((c) => c.split(';')[0]).filter((c) => c.startsWith('twenty-session='));
  if (cookies.length !== 1) throw new Error('sign-in at the gateway: no session cookie in the answer');
  const file = path.join(REC_DIR, 'b-session-cookie.txt');
  fs.writeFileSync(file, cookies[0]);
  return file;
};

const files = fs.readdirSync(CORPUS).filter((f) => f.endsWith('.jsonl')).sort().map((f) => path.join(CORPUS, f));
if (files.length === 0) throw new Error(`no .jsonl files in ${CORPUS}`);
const cookieFile = await signIn();
await assertSessionWorks(cookieFile);
const nativeEnv = {};
if (opt('native-store', '')) {
  nativeEnv.ECK_CRM_NATIVE_STORE = path.resolve(opt('native-store', ''));
  nativeEnv.ECK_CRM_NATIVE_DEFINITIONS = path.resolve(opt('native-definitions', path.join(path.dirname(nativeEnv.ECK_CRM_NATIVE_STORE), 'definitions.json')));
  if (opt('native-objects', '')) nativeEnv.ECK_CRM_NATIVE_OBJECTS = opt('native-objects', '');
}
if (opt('unserved', '')) nativeEnv.ECK_CRM_UNSERVED = opt('unserved', '');
if (IDENTITY) {
  nativeEnv.ECK_CRM_NATIVE_IDENTITY = 'on';
  nativeEnv.ECK_CRM_PUBLIC_ORIGINS = REPLAY_ORIGIN;
  if (opt('native-state', '') === 'on') nativeEnv.ECK_CRM_NATIVE_STATE = 'on';
}
if (opt('text-order', '')) nativeEnv.ECK_CRM_TEXT_ORDER = opt('text-order', ''); // `code-point`: measure how text order differs from the reference's
let gateway;
try {
  gateway = await startGateway({ recordDir: '', listen: `127.0.0.1:${PORT}`, logFile: path.join(REC_DIR, 'replay-gateway.log'), noRecord: true, env: nativeEnv });
} catch (e) {
  // the reference session opened above is signed out before the run stops (WP-064 stage 3: it was left open)
  const body = JSON.stringify({ query: 'mutation { signOut }' });
  await new Promise((resolve) => {
    const req = http.request(`${A}/metadata`, { method: 'POST', headers: { 'content-type': 'application/json', host: REPLAY_HOST, origin: REPLAY_ORIGIN, 'x-twenty-session-cookie': '1', cookie: fs.readFileSync(cookieFile, 'utf8').trim(), 'content-length': Buffer.byteLength(body) } }, (res) => { res.resume(); res.on('end', resolve); });
    req.on('error', resolve); req.end(body);
  });
  throw e;
}
let code = 1;
let bCookieFile = '';
try {
  if (IDENTITY) bCookieFile = await signInGateway();
  const exe = process.env.ECK_DIFFTEST_BIN ?? path.join(targetDir(), 'debug', process.platform === 'win32' ? 'crm-difftest.exe' : 'crm-difftest');
  const cliArgs = ['--corpus', ...files, '--a', A, '--b', B, '--cookie-file', cookieFile, '--origin', REPLAY_ORIGIN, '--b-header', `host=${REPLAY_HOST}`, '--max-diffs', opt('max-diffs', '20')];
  if (bCookieFile) cliArgs.push('--b-cookie-file', bCookieFile);
  if (opt('a-gap-ms', '')) cliArgs.push('--a-gap-ms', opt('a-gap-ms', '')); // pace the requests to the reference (it is shared)
  // a request the reference does not answer is sent again (crm-difftest: twice, after a pause) and then counted UNANSWERED
  for (const flag of ['a-retries', 'a-retry-pause-ms', 'a-timeout-ms']) if (opt(flag, '')) cliArgs.push(`--${flag}`, opt(flag, ''));
  if (fs.existsSync(IGNORE)) cliArgs.push('--ignore-file', IGNORE);
  if (opt('operations', '')) cliArgs.push('--operations', opt('operations', ''));
  if (opt('only-path', '')) cliArgs.push('--only-path', opt('only-path', ''));
  const report = opt('report', '');
  if (report) cliArgs.push('--report', path.resolve(report));
  const run = spawnSync(exe, cliArgs, { stdio: 'inherit', env: { ...process.env, RUST_LOG: 'warn' } });
  code = run.status ?? 1;
} finally {
  // the sessions this run opened are signed out again: the reference's (A) and, with --identity, ours (B, which also signs out the
  // reference session the bridge opened for it)
  const signOut = (base, host, origin, file) => new Promise((resolve) => {
    try {
      const body = JSON.stringify({ query: 'mutation { signOut }' });
      const req = http.request(`${base}/metadata`, { method: 'POST', headers: { 'content-type': 'application/json', host, origin, 'x-twenty-session-cookie': '1', cookie: fs.readFileSync(file, 'utf8').trim(), 'content-length': Buffer.byteLength(body) } }, (res) => { res.resume(); res.on('end', resolve); });
      req.on('error', resolve); req.end(body);
    } catch { resolve(); }
  });
  if (bCookieFile) await signOut(B, REPLAY_HOST, REPLAY_ORIGIN, bCookieFile);
  await signOut(A, REPLAY_HOST, REPLAY_ORIGIN, cookieFile);
  await gateway.stop();
}
process.exit(code);
