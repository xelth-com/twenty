// WP-071 stage 7: do sessions opened on the old release still work after the cut-over? `open` signs the demo user in on the old server and
// keeps the secrets in the scratch directory; `ask` presents them to the new one and writes what it answered, without a secret. Run both
// phases on the reference (before and after its upgrade) and on our engine (before and after `crm-migrate`), then `compare`.
//
//   node eck/corpus/tools/session-carry.mjs --phase open --at http://127.0.0.1:3500 --host localhost:3500 --scratch <dir> --side ref
//   node eck/corpus/tools/session-carry.mjs --phase ask --at http://127.0.0.1:3540 --host localhost:3540 --scratch <dir> --side ref --out <file>
//   node eck/corpus/tools/session-carry.mjs --phase compare --ref <file> --ours <file>
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { DEMO_EMAIL, DEMO_PASSWORD } from './lib.mjs';
import { openSession } from './sign-in-twin-lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback = '') => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const PHASE = opt('phase');
const read = (file) => JSON.parse(fs.readFileSync(file, 'utf8'));

if (PHASE === 'compare') {
  const [ref, ours] = [read(opt('ref')), read(opt('ours'))];
  let different = 0;
  for (const [id, answer] of Object.entries(ref.answers)) {
    const same = JSON.stringify(answer) === JSON.stringify(ours.answers[id]);
    if (!same) different += 1;
    console.log(`${same ? 'equal    ' : 'DIFFERENT'} ${id}${same ? '' : `\n  reference ${JSON.stringify(answer)}\n  ours      ${JSON.stringify(ours.answers[id])}`}`);
  }
  console.log(`cases ${Object.keys(ref.answers).length}, different ${different}`);
  process.exit(different ? 1 : 0);
}

const AT = new URL(opt('at'));
const ORIGIN = `http://${opt('host', AT.host)}`;
const secretsFile = path.join(opt('scratch'), `session-carry.${opt('side')}.json`);
const send = (query, variables = {}, headers = {}) => new Promise((resolve, reject) => {
  const payload = JSON.stringify({ query, variables });
  const request = http.request({ host: AT.hostname, port: AT.port, path: '/metadata', method: 'POST', agent: false, headers: { host: new URL(ORIGIN).host, origin: ORIGIN, accept: 'application/json', 'content-type': 'application/json', 'content-length': Buffer.byteLength(payload), ...headers } }, (response) => {
    const chunks = [];
    response.on('data', (c) => chunks.push(c));
    response.on('end', () => { const text = Buffer.concat(chunks).toString('utf8'); let json; try { json = JSON.parse(text); } catch { json = null; } resolve({ status: response.statusCode, headers: response.headers, json }); });
  });
  request.on('error', reject);
  request.end(payload);
});
const LOGIN = 'mutation L($email: String!, $password: String!, $origin: String!) { getLoginTokenFromCredentials(email: $email, password: $password, origin: $origin) { loginToken { token expiresAt } } }';
const EXCHANGE = 'mutation E($loginToken: String!, $origin: String!) { getAuthTokensFromLoginToken(loginToken: $loginToken, origin: $origin) { tokens { accessOrWorkspaceAgnosticToken { token expiresAt } refreshToken { token expiresAt } } } }';
const MARKER = { 'x-twenty-session-cookie': '1' };
const byCookie = (cookie) => ({ cookie: `twenty-session=${cookie}`, ...MARKER });
const signIn = () => openSession({ name: opt('side'), login: () => send(LOGIN, { email: DEMO_EMAIL, password: DEMO_PASSWORD, origin: ORIGIN }, MARKER), exchange: (loginToken) => send(EXCHANGE, { loginToken, origin: ORIGIN }, MARKER) });
const ME = '{ currentUser { id email } }';
const SIGN_OUT = 'mutation { signOut }';
const SESSIONS = '{ currentUserSessions { authProvider isImpersonating isCurrent } }';

if (PHASE === 'open') {
  const kept = await signIn();
  const closed = await signIn();
  const toClose = await signIn();
  const out = await send(SIGN_OUT, {}, byCookie(closed.cookie));
  if (out.status !== 200 || out.json?.errors) throw new Error(`sign-out refused: ${JSON.stringify(out.json).slice(0, 200)}`);
  const login = await send(LOGIN, { email: DEMO_EMAIL, password: DEMO_PASSWORD, origin: ORIGIN }, MARKER);
  const secrets = Object.fromEntries(Object.entries({ kept, closed, toClose }).map(([k, s]) => [k, { cookie: s.cookie, access: s.access, refresh: s.refresh }]));
  fs.writeFileSync(secretsFile, JSON.stringify({ ...secrets, loginToken: login.json.data.getLoginTokenFromCredentials.loginToken.token, opened: Date.now() }), { mode: 0o600 });
  console.log(`three sessions opened, one signed out; refresh token given: ${kept.refresh !== null}`);
} else if (PHASE === 'ask') {
  const secrets = read(secretsFile);
  const answers = {};
  const ask = async (id, query, variables, headers) => {
    const { status, json, headers: got } = await send(query, variables, headers);
    const list = json?.data?.currentUserSessions;
    if (Array.isArray(list)) json.data.currentUserSessions = list.filter((s) => s.isCurrent);
    const text = JSON.stringify(json).replace(/"token":"[^"]+"/g, '"token":"<redacted>"').replace(/"expiresAt":"[^"]+"/g, '"expiresAt":"<instant>"');
    answers[id] = { status, setsCookie: Boolean(got['set-cookie']), body: JSON.parse(text) };
    console.log(`${id}: ${status} ${text.slice(0, 160)}`);
  };
  await ask('cookie: who am I', ME, {}, byCookie(secrets.kept.cookie));
  await ask('cookie: the current session', SESSIONS, {}, byCookie(secrets.kept.cookie));
  await ask('access token as Bearer', ME, {}, { authorization: `Bearer ${secrets.kept.access}` });
  await ask('cookie of a session signed out before', ME, {}, byCookie(secrets.closed.cookie));
  await ask('sign-out by an old cookie', SIGN_OUT, {}, byCookie(secrets.toClose.cookie));
  await ask('the same cookie after it', ME, {}, byCookie(secrets.toClose.cookie));
  if (secrets.kept.refresh) await ask('refresh token', 'mutation R($appToken: String!) { renewToken(appToken: $appToken) { tokens { accessOrWorkspaceAgnosticToken { token expiresAt } refreshToken { token expiresAt } } } }', { appToken: secrets.kept.refresh }, MARKER);
  await ask('login token never exchanged', EXCHANGE, { loginToken: secrets.loginToken, origin: ORIGIN }, MARKER);
  fs.writeFileSync(opt('out'), `${JSON.stringify({ side: opt('side'), minutesSinceSignIn: Math.round((Date.now() - secrets.opened) / 60000), answers }, null, 1)}\n`);
} else throw new Error('--phase open | ask | compare');
