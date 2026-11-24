// WP-070 decision 13: the live twin of group-by - the reference and our gateway side by side, READS ONLY.
//
//   node eck/corpus/tools/groupby-twin.mjs --key-file <reference API key file> [--ours-key-file <our key file>]
//        [--ours http://127.0.0.1:3480] [--cases frontend|all] [--per-minute 40] [--report <file>] [--only <case substring>]
//
// For every case of `contract/v2.59.3/group-by/twin-cases.json` of classes A to D (`--cases frontend`: the 24 replays of the
// frontend's documents), the recorded request is sent, as the recorded caller, to the reference and then to our gateway; the
// live reference answer is classified (`classify` of groupby-compare.mjs) and compared with ours by the one comparator (`compare`):
// equal, refused by name (our `eck_unsupported`, with its reason), or different (the only failure). The frozen recording is
// compared with the live reference answer by the same comparator to report drift (never adjusted).
//
// A digest of the objects the cases read (the ids, `updatedAt` and `deletedAt` of every record, soft-deleted ones included, read
// with the reference's API key) is taken from the reference before and after the run; a case of an object whose digest moved -
// or, when it selects records, of any of the relation objects digested - is VOID: counted apart, never as equal.
//
// The reference is asked only queries and GETs: `assertQuery` refuses any other document; the only mutations of the process are the
// sign-in and sign-out of a caller, and every session opened is signed out in a `finally`, also when the run fails half way. At most
// `--per-minute` requests a minute reach the reference, counted over every process that shares the hit file of the other tools
// (perm-lib.mjs); a timeout or a 5xx of the reference is waited out and repeated, never recorded. At most ten failed sign-ins. The
// API keys are read from their files inside the program and never printed.
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { ECK, sleep, DEMO_PASSWORD } from './lib.mjs';
import { classify, compare, rootsOf, decodeCursors } from './groupby-compare.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const KEY_FILE = opt('key-file', '');
const OURS_KEY_FILE = opt('ours-key-file', '');
const OURS = new URL(opt('ours', 'http://127.0.0.1:3480'));
const REFERENCE = new URL(opt('reference', 'http://127.0.0.1:3411'));
const CASES = opt('cases', 'frontend');
const ONLY = opt('only', '');
const PER_MINUTE = Math.min(55, Math.max(1, Number(opt('per-minute', '40'))));
const REPORT = opt('report', '');
if (!KEY_FILE) throw new Error('usage: groupby-twin.mjs --key-file <reference API key file> [--ours-key-file <file>] [--cases frontend|all] [--report <file>]');
if (REFERENCE.port === OURS.port && REFERENCE.hostname === OURS.hostname) throw new Error('the reference and ours are the same server');

const REC = path.join(ECK, 'contract', 'v2.59.3', 'group-by');

/** Throws unless `doc` is one anonymous selection or one `query` and names no mutation or subscription (as groupby-lib.mjs's guard,
 *  which is not imported: its signal handler would end the process before this tool's sessions are signed out). */
const assertQuery = (doc) => {
  const d = String(doc).replace(/"""[\s\S]*?"""/g, '""').replace(/"(?:\\.|[^"\\])*"/g, '""').replace(/#[^\n]*/g, '').trim();
  if (!/^(\{|query\b)/.test(d)) throw new Error(`refused: not a query document (starts with "${d.slice(0, 20)}")`);
  if (/\b(mutation|subscription)\b/.test(d)) throw new Error('refused: the document mentions mutation or subscription');
  return doc;
};
const CALLERS = { admin: 'jane.austen@apple.dev', member: 'jony.ive@apple.dev', guest: 'phil.schiler@apple.dev', demo: 'tim@apple.dev' };
// the reference was told its address is http://localhost:3410; ours answers at its public origin
const SIDES = {
  reference: { url: REFERENCE, host: 'localhost:3410', origin: 'http://localhost:3410', paced: true },
  ours: { url: OURS, host: OURS.host, origin: OURS.origin, paced: false },
};

// ---- pacing and the HTTP exchange --------------------------------------------------------------------------------------------------
const HIT_FILE = process.env.ECK_TWIN_HIT_FILE ?? path.join(os.tmpdir(), 'eck-twin-ref-hits.log');
let lastHit = 0;
const stats = { reference: 0, ours: 0, retries: 0, failedSignIns: 0 };
const pace = async () => {
  for (;;) {
    const now = Date.now();
    let hits = [];
    try { hits = fs.readFileSync(HIT_FILE, 'utf8').split('\n').filter(Boolean).map(Number).filter((t) => now - t < 60000); } catch { /* none yet */ }
    const gap = lastHit + 1000 - now;
    if (hits.length < PER_MINUTE && gap <= 0) {
      try { fs.writeFileSync(HIT_FILE, [...hits, now].join('\n') + '\n'); } catch { /* counted next time */ }
      lastHit = now;
      return;
    }
    await sleep(Math.max(200, gap > 0 ? gap : hits[0] + 60000 - now + 100));
  }
};
const once = (side, method, route, headers, payload) => new Promise((resolve, reject) => {
  const s = SIDES[side];
  const req = http.request({ host: s.url.hostname, port: s.url.port, path: route, method, agent: false, timeout: 120000,
    headers: payload === undefined ? headers : { ...headers, 'content-length': Buffer.byteLength(payload) } }, (res) => {
    const chunks = [];
    res.on('data', (c) => chunks.push(c));
    res.on('end', () => {
      const text = Buffer.concat(chunks).toString('utf8');
      let body; try { body = text === '' ? null : JSON.parse(text); } catch { body = { notJson: text.slice(0, 600) }; }
      resolve({ status: res.statusCode, headers: res.headers, body });
    });
  });
  req.on('timeout', () => req.destroy(new Error('timeout')));
  req.on('error', reject);
  req.end(payload);
});
const call = async (side, { method = 'POST', route, token, cookie, body, headers = {} }) => {
  const s = SIDES[side];
  const hdrs = { host: s.host, origin: s.origin, accept: 'application/json', 'x-locale': 'en', ...(body !== undefined ? { 'content-type': 'application/json' } : {}),
    ...(token ? { authorization: `Bearer ${token}` } : {}), ...(cookie ? { cookie } : {}), ...headers };
  const payload = body === undefined ? undefined : JSON.stringify(body);
  for (let attempt = 0; ; attempt++) {
    if (s.paced) await pace();
    stats[side] += 1;
    try {
      const r = await once(side, method, route, hdrs, payload);
      if (s.paced && r.status >= 500 && attempt < 8) { stats.retries += 1; await sleep(15000); continue; }
      return r;
    } catch (e) {
      if (attempt >= (s.paced ? 8 : 2)) throw e;
      stats.retries += 1;
      await sleep(s.paced ? 15000 : 2000);
    }
  }
};

// ---- sessions ------------------------------------------------------------------------------------------------------------------------
const sessions = { reference: {}, ours: {} };
const signIn = async (side, email) => {
  if (stats.failedSignIns >= 10) throw new Error('the budget of failed sign-ins is spent');
  const s = SIDES[side];
  const a = await call(side, { route: '/metadata', body: { query: `mutation { getLoginTokenFromCredentials(email: ${JSON.stringify(email)}, password: ${JSON.stringify(DEMO_PASSWORD)}, origin: ${JSON.stringify(s.origin)}) { loginToken { token } } }`, variables: {} } });
  const lt = a.body?.data?.getLoginTokenFromCredentials?.loginToken?.token;
  if (!lt) { stats.failedSignIns += 1; throw new Error(`sign-in of ${email} at ${side} failed: ${a.body?.errors?.[0]?.extensions?.code ?? a.status}`); }
  const b = await call(side, { route: '/metadata', headers: { 'x-twenty-session-cookie': '1' }, body: { query: `mutation { getAuthTokensFromLoginToken(loginToken: ${JSON.stringify(lt)}, origin: ${JSON.stringify(s.origin)}) { tokens { accessOrWorkspaceAgnosticToken { token } } } }`, variables: {} } });
  const token = b.body?.data?.getAuthTokensFromLoginToken?.tokens?.accessOrWorkspaceAgnosticToken?.token;
  const cookie = (b.headers['set-cookie'] ?? []).map((l) => l.split(';')[0]).filter((c) => new RegExp('^(__Host-)?twenty-session' + '=').test(c)).join('; ');
  if (!token || !cookie) throw new Error(`sign-in of ${email} at ${side}: the exchange failed`);
  return { token, cookie };
};
const signOutAll = async () => {
  for (const side of ['ours', 'reference']) {
    for (const [caller, s] of Object.entries(sessions[side])) {
      if (!s.cookie) continue;
      try {
        const r = await call(side, { route: '/metadata', headers: { cookie: s.cookie, 'x-twenty-session-cookie': '1' }, body: { query: 'mutation SignOut($refreshToken: String) { signOut(refreshToken: $refreshToken) }', variables: {} } });
        if (r.body?.data?.signOut !== true) console.error(`sign-out of ${caller} at ${side}: the server did not say true`);
      } catch (e) { console.error(`sign-out of ${caller} at ${side} failed: ${e.message}`); }
      delete sessions[side][caller];
    }
  }
};
let stopping = false;
for (const sig of ['SIGINT', 'SIGTERM']) process.on(sig, async () => { if (stopping) return; stopping = true; await signOutAll(); process.exit(130); });

const keys = { reference: fs.readFileSync(KEY_FILE, 'utf8').trim(), ours: OURS_KEY_FILE ? fs.readFileSync(OURS_KEY_FILE, 'utf8').trim() : '' };
const tokenOf = (side, caller) => (caller === 'key' ? keys[side] : sessions[side][caller]?.token);

/** A session's access token expires (the reference answers `Token has expired.` after about half an hour): a session older than
 *  SESSION_RENEW_MS is signed out and signed in again on both sides before it is used. */
const SESSION_RENEW_MS = 15 * 60 * 1000;
const renewIfOld = async (caller) => {
  if (caller === 'key') return;
  for (const side of ['reference', 'ours']) {
    const s = sessions[side][caller];
    if (s && Date.now() - s.at < SESSION_RENEW_MS) continue;
    if (s?.cookie) {
      try { await call(side, { route: '/metadata', headers: { cookie: s.cookie, 'x-twenty-session-cookie': '1' }, body: { query: 'mutation SignOut($refreshToken: String) { signOut(refreshToken: $refreshToken) }', variables: {} } }); } catch (e) { console.error(`sign-out of ${caller} at ${side} failed: ${e.message}`); }
    }
    delete sessions[side][caller];
    sessions[side][caller] = { ...(await signIn(side, CALLERS[caller])), at: Date.now() };
  }
};
/** An answer about the credential, not about the request: such a pair is never compared. */
const authFailure = (r) => /Token has expired|UNAUTHENTICATED/.test(JSON.stringify(r?.body?.errors ?? []));

/** One recorded request, as `caller`, at `side`. Only a query document or a GET leaves for the reference. */
const ask = async (side, caller, request) => {
  const token = tokenOf(side, caller);
  if (!token) return null;
  if (request.method === 'GET') {
    if (!String(request.route).startsWith('/rest/')) throw new Error(`refused: a GET outside /rest: ${request.route}`);
    return call(side, { method: 'GET', route: request.route, token });
  }
  if (request.method !== 'POST' || (request.route ?? '/graphql') !== '/graphql') throw new Error('refused: not a GraphQL request on /graphql');
  assertQuery(request.query);
  return call(side, { route: '/graphql', token, body: { query: request.query, variables: request.variables ?? {}, ...(request.operationName ? { operationName: request.operationName } : {}) } });
};

// ---- digests -----------------------------------------------------------------------------------------------------------------------
const pluralOf = (rec) => {
  if (rec.request.method === 'GET') return /^\/rest\/(\w+)\/groupBy/.exec(rec.request.route)?.[1] ?? null;
  try { return rootsOf(rec.request.query, rec.request.variables ?? {})[0]?.name.replace(/GroupBy$/, '') ?? null; } catch { return null; }
};
/** The relation objects of the records the board's documents and the record cases select. */
const RELATION_OBJECTS = ['companies', 'people', 'workspaceMembers'];
const digestOf = async (plural) => {
  const rows = [];
  let after = null;
  let selection = 'id updatedAt deletedAt';
  let filter = '{or: [{deletedAt: {is: NULL}}, {deletedAt: {is: NOT_NULL}}]}';
  for (let page = 0; page < 200; page++) {
    const q = `query D($after: String) { ${plural}(first: 200, after: $after, filter: ${filter}) { edges { node { ${selection} } } pageInfo { hasNextPage endCursor } } }`;
    const r = await call('reference', { route: '/graphql', token: keys.reference, body: { query: assertQuery(q), variables: { after } } });
    if (r.body?.errors && selection !== 'id' && page === 0) { selection = 'id'; filter = '{}'; page -= 1; continue; }
    if (r.body?.errors) return { plural, error: `${r.body.errors[0]?.extensions?.code}: ${String(r.body.errors[0]?.message).slice(0, 120)}` };
    const conn = r.body?.data?.[plural];
    for (const e of conn?.edges ?? []) rows.push(e.node);
    if (!conn?.pageInfo?.hasNextPage) break;
    after = conn.pageInfo.endCursor;
  }
  rows.sort((a, b) => (a.id < b.id ? -1 : 1));
  return { plural, rows: rows.length, sha256: crypto.createHash('sha256').update(JSON.stringify(rows)).digest('hex') };
};
const digests = async (plurals) => { const out = {}; for (const p of plurals) out[p] = await digestOf(p); return out; };

// ---- the run -----------------------------------------------------------------------------------------------------------------------
const reasonOf = (message) => {
  const m = /group-by \(([^)]+)\)/.exec(message);
  if (m) return `group-by (${m[1]})`;
  return String(message).replace(/^not served natively: /, '').replace(/`[^`]*`/g, '`..`').slice(0, 90);
};

const main = async () => {
  const table = JSON.parse(fs.readFileSync(path.join(REC, 'twin-cases.json'), 'utf8'));
  const rows = table.rows.filter((r) => ['A', 'B', 'C', 'D'].includes(r.class) && (CASES === 'all' || r.part === 'frontend') && (!ONLY || r.case.includes(ONLY)));
  const recs = rows.map((r) => ({ row: r, rec: JSON.parse(fs.readFileSync(path.join(REC, r.part, `${r.case}.json`), 'utf8')) }));
  const callerOf = (rec) => String(rec.caller).split(' ')[0];
  const needed = new Set(recs.map(({ rec }) => callerOf(rec)).filter((c) => c !== 'key'));
  const objects = [...new Set([...recs.map(({ rec }) => pluralOf(rec)).filter(Boolean), ...RELATION_OBJECTS])].sort();
  const report = { started: new Date().toISOString(), cases: CASES, ours: OURS.origin, objects, digests: {}, results: [] };
  try {
    for (const c of needed) await renewIfOld(c);
    report.digests.before = await digests(objects);
    for (const { row, rec } of recs) {
      const caller = callerOf(rec);
      const result = { case: row.case, part: row.part, recordedClass: row.class, caller };
      await renewIfOld(caller);
      const theirs = await ask('reference', caller, rec.request);
      const ours = await ask('ours', caller, rec.request);
      if (theirs && ours && (authFailure(theirs) || authFailure(ours))) { result.outcome = 'not run'; result.reason = 'a credential failed (expired or refused): not compared'; report.results.push(result); console.log(`${row.case} NOT RUN (credential)`); continue; }
      if (!theirs || !ours) { result.outcome = 'not run'; result.reason = `no ${caller} credential at ${!theirs ? 'the reference' : 'ours'}`; report.results.push(result); continue; }
      const live = { case: rec.case, request: rec.request, response: { status: theirs.status, body: decodeCursors(theirs.body) } };
      let how;
      try { how = classify(live); } catch (e) { how = { class: row.class, groupsOrdered: true, recordsOrdered: true, why: `not classified: ${e.message}` }; }
      result.liveClass = how.class;
      const cmp = compare(live.response, { status: ours.status, body: ours.body }, how);
      result.outcome = cmp.outcome;
      if (cmp.outcome === 'refused') result.reason = reasonOf(cmp.reason);
      if (cmp.differences.length) result.differences = cmp.differences.slice(0, 12);
      const drift = compare(rec.response, live.response, classify(rec));
      if (drift.outcome !== 'equal') result.drift = drift.differences.slice(0, 6);
      report.results.push(result);
      console.log(`${row.case} [${row.class}${how.class !== row.class ? `->${how.class}` : ''}] ${result.outcome}${result.reason ? ` (${result.reason})` : ''}${result.drift ? ' DRIFT' : ''}${cmp.differences.length ? ` :: ${cmp.differences.slice(0, 2).join(' | ')}` : ''}`);
    }
    report.digests.after = await digests(objects);
  } finally {
    await signOutAll();
  }
  const moved = objects.filter((p) => JSON.stringify(report.digests.before?.[p]) !== JSON.stringify(report.digests.after?.[p]));
  report.moved = moved;
  const relationsMoved = moved.some((p) => RELATION_OBJECTS.includes(p));
  const tally = {}; const reasons = {}; const different = []; const drifted = [];
  for (const r of report.results) {
    const rec = recs.find((x) => x.row.case === r.case && x.row.part === r.part)?.rec;
    const plural = rec ? pluralOf(rec) : null;
    const selectsRecords = rec?.request?.query && /\bedges\b/.test(rec.request.query);
    if (r.outcome !== 'not run' && (moved.includes(plural) || (selectsRecords && relationsMoved))) { r.void = true; r.outcome = 'void'; }
    const cls = r.recordedClass;
    tally[cls] ??= { equal: 0, refused: 0, different: 0, void: 0, 'not run': 0 };
    tally[cls][r.outcome] = (tally[cls][r.outcome] ?? 0) + 1;
    if (r.outcome === 'refused') reasons[r.reason] = (reasons[r.reason] ?? 0) + 1;
    if (r.outcome === 'different') different.push(r.case);
    if (r.drift) drifted.push(r.case);
  }
  report.tally = tally; report.refusedByReason = reasons; report.different = different; report.drifted = drifted; report.stats = stats; report.finished = new Date().toISOString();
  const fe = report.results.filter((r) => r.part === 'frontend');
  report.frontend = { cases: fe.length, equal: fe.filter((r) => r.outcome === 'equal').length, refused: fe.filter((r) => r.outcome === 'refused').length, different: fe.filter((r) => r.outcome === 'different').length, void: fe.filter((r) => r.outcome === 'void').length };
  if (REPORT) { fs.mkdirSync(path.dirname(path.resolve(REPORT)), { recursive: true }); fs.writeFileSync(path.resolve(REPORT), `${JSON.stringify(report, null, 2)}\n`); }
  console.log(`\nby class: ${JSON.stringify(tally)}`);
  console.log(`refused by reason: ${JSON.stringify(reasons)}`);
  console.log(`different: ${different.length}${different.length ? ` (${different.join(', ')})` : ''}; drifted: ${drifted.length}; digests moved: ${moved.length ? moved.join(', ') : 'none'}`);
  console.log(`frontend: ${JSON.stringify(report.frontend)}`);
  console.log(`requests: reference ${stats.reference}, ours ${stats.ours}, retries ${stats.retries}, failed sign-ins ${stats.failedSignIns}`);
  process.exitCode = different.length || moved.length ? 1 : 0;
};
await main();
