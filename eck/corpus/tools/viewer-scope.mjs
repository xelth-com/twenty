// Finds the objects whose records depend on who asks (WP-052, part A).
//
//   node eck/corpus/tools/viewer-scope.mjs --key-file <api key file> (--definitions <definitions.json> | --live-definitions) [--out <file.json>]
//        [--objects a,b] [--per-minute 30]
//   The reference, its address and the release are the tools' usual parameters (WP-071): ECK_REFERENCE, ECK_REFERENCE_HOST, ECK_CONTRACT_VERSION;
//   the file is written to eck/contract/<ECK_CONTRACT_VERSION>/viewer-scope.json unless --out says otherwise. --live-definitions reads the
//   objects from the reference's /metadata with the key (id, names, isActive) instead of the importer's definitions file.
//
// For every active object of the definitions (the import mark lists the objects the key can read; an object the key is
// refused is reported as such and is not in the list) the reference is asked twice for `totalCount` and the ids of the
// first page, once with the API key that imports and once with a session of the demo user (signed in the way the corpus
// recorder does: login token, then access token, both through /metadata). The two answers are compared: an object
// where the total or the ids differ is viewer-scoped. Read-only. The two askers' requests together are paced at
// `--per-minute` (default 30). The key is read from its file here and is never printed; the session's token is not
// kept or printed either.
//
// The page is ordered by id (`AscNullsFirst`) so that two answers of one record set are the same list; the default order
// of the reference is the heap order and would differ between two runs for no reason of who asks.
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { CONTRACT_VERSION, DEMO_EMAIL, DEMO_PASSWORD, ECK, REFERENCE_URL, REFERENCE_HOST, sleep } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (name, fallback) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : fallback; };
const keyFile = opt('key-file', '');
const definitionsFile = opt('definitions', '');
const LIVE_DEFINITIONS = args.includes('--live-definitions');
if (!keyFile || (!definitionsFile && !LIVE_DEFINITIONS)) throw new Error('usage: viewer-scope.mjs --key-file <file> (--definitions <file> | --live-definitions) [--out <file>] [--objects a,b] [--per-minute 30]');
const KEY = fs.readFileSync(keyFile, 'utf8').trim();
const REF = new URL(opt('reference', REFERENCE_URL));
const PER_MINUTE = Math.min(30, Number(opt('per-minute', '30')));
const ONLY = opt('objects', '').split(',').map((x) => x.trim()).filter(Boolean);
const HOST = REFERENCE_HOST; // the address the reference was told is its own
const ORIGIN = `http://${HOST}`;
const PAGE = 60;

let last = 0;
/** One POST to the reference, paced. */
const post = async (route, body, token, extraHeaders = {}) => {
  const wait = last + Math.ceil(60000 / PER_MINUTE) - Date.now();
  if (wait > 0) await sleep(wait);
  last = Date.now();
  for (let attempt = 0; ; attempt++) {
    try {
      return await new Promise((resolve, reject) => {
        const req = http.request({ host: REF.hostname, port: REF.port, path: route, method: 'POST',
          headers: { 'content-type': 'application/json', host: HOST, origin: ORIGIN, ...extraHeaders, ...(token ? { authorization: `Bearer ${token}` } : {}) } }, (res) => {
          let data = '';
          res.on('data', (c) => { data += c; });
          res.on('end', () => { try { const j = JSON.parse(data); Object.defineProperty(j, 'setCookie', { value: res.headers['set-cookie'] ?? [], enumerable: false }); resolve(j); } catch { reject(new Error(`not JSON (status ${res.statusCode}): ${data.slice(0, 120)}`)); } });
        });
        req.on('error', reject);
        req.end(JSON.stringify(body));
      });
    } catch (e) {
      if (attempt >= 3) throw e;
      await sleep(3000);
    }
  }
};

let cookie = ''; // the session's cookie, only to sign it out again
const signIn = async () => {
  const a = await post('/metadata', { query: `mutation { getLoginTokenFromCredentials(email: "${DEMO_EMAIL}", password: "${DEMO_PASSWORD}", origin: "${ORIGIN}") { loginToken { token } } }` });
  const loginToken = a.data?.getLoginTokenFromCredentials?.loginToken?.token;
  if (!loginToken) throw new Error('sign-in: no login token');
  const b = await post('/metadata', { query: `mutation { getAuthTokensFromLoginToken(loginToken: "${loginToken}", origin: "${ORIGIN}") { tokens { accessOrWorkspaceAgnosticToken { token } } } }` }, undefined, { 'x-twenty-session-cookie': '1' });
  const token = b.data?.getAuthTokensFromLoginToken?.tokens?.accessOrWorkspaceAgnosticToken?.token;
  if (!token) throw new Error('sign-in: no access token');
  cookie = (b.setCookie ?? []).map((l) => l.split(';')[0]).filter((c) => /^(__Host-)?twenty-session=/.test(c)).join('; ');
  return token;
};

/** The control: the session must read real data, else two refusals would look equal. */
const asks = async (plural, token) => {
  const answer = await post('/graphql', { query: `{ ${plural}(first: ${PAGE}, orderBy: [{id: AscNullsFirst}]) { totalCount edges { node { id } } } }` }, token);
  if (answer.errors?.length) return { error: String(answer.errors[0].message).slice(0, 160) };
  const c = answer.data?.[plural];
  if (!c) return { error: 'no data' };
  return { total: c.totalCount, ids: c.edges.map((e) => e.node.id) };
};

const liveDefinitions = async () => {
  const a = await post('/metadata', { query: '{ objects(paging: { first: 1000 }) { edges { node { id nameSingular namePlural isActive } } } }' }, KEY);
  if (!a.data?.objects) throw new Error(`the objects could not be read: ${a.errors?.[0]?.message}`);
  return { objects: a.data.objects.edges.map((e) => e.node) };
};
const defs = LIVE_DEFINITIONS ? await liveDefinitions() : JSON.parse(fs.readFileSync(definitionsFile, 'utf8'));
const objects = defs.objects.filter((o) => o.isActive && (ONLY.length === 0 || ONLY.includes(o.nameSingular)))
  .sort((x, y) => x.nameSingular.localeCompare(y.nameSingular));
const session = await signIn();
const signOut = async () => { if (cookie) { await post('/metadata', { query: 'mutation SignOut($refreshToken: String) { signOut(refreshToken: $refreshToken) }', variables: {} }, undefined, { cookie, 'x-twenty-session-cookie': '1' }); cookie = ''; } };
try {
const control = await post('/metadata', { query: '{ currentUser { email } }' }, session);
if (control.data?.currentUser?.email !== DEMO_EMAIL) throw new Error('the demo session is not accepted by the reference');

const rows = [];
for (const o of objects) {
  const key = await asks(o.namePlural, KEY);
  const mine = await asks(o.namePlural, session);
  const row = { id: o.id, name: o.nameSingular, plural: o.namePlural, key: key.error ? { error: key.error } : { total: key.total, page: key.ids.length }, session: mine.error ? { error: mine.error } : { total: mine.total, page: mine.ids.length } };
  if (key.error || mine.error) {
    row.verdict = key.error && mine.error ? 'neither reads it' : key.error ? 'key refused' : 'session refused';
  } else {
    const inKeyOnly = key.ids.filter((id) => !mine.ids.includes(id)).length;
    const inSessionOnly = mine.ids.filter((id) => !key.ids.includes(id)).length;
    row.ids_in_key_only = inKeyOnly;
    row.ids_in_session_only = inSessionOnly;
    row.verdict = key.total !== mine.total || inKeyOnly || inSessionOnly ? 'viewer-scoped' : 'same';
  }
  rows.push(row);
  console.log(`${o.nameSingular}\tkey ${row.key.total ?? row.key.error}\tsession ${row.session.total ?? row.session.error}\t${row.verdict}`);
}
const scoped = rows.filter((r) => r.verdict === 'viewer-scoped');
const out = {
  reference: `Twenty ${CONTRACT_VERSION}`,
  taken: new Date().toISOString(),
  askers: ['the API key that imports', `session of ${DEMO_EMAIL}`],
  asked: `{ <plural>(first: ${PAGE}, orderBy: [{id: AscNullsFirst}]) { totalCount edges { node { id } } } }`,
  viewer_scoped: scoped.map((r) => r.id),
  viewer_scoped_names: scoped.map((r) => r.name),
  objects: rows,
};
const target = opt('out', path.join(ECK, 'contract', CONTRACT_VERSION, 'viewer-scope.json'));
fs.mkdirSync(path.dirname(path.resolve(target)), { recursive: true });
fs.writeFileSync(path.resolve(target), `${JSON.stringify(out, null, 2)}\n`);
console.log(`\nobjects asked ${rows.length}; viewer-scoped ${scoped.length}: ${scoped.map((r) => r.name).join(', ') || '-'}`);
} finally {
  await signOut(); // the session this run opened is closed again, also when the run fails half way
}
