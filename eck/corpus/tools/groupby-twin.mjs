// WP-070 decision 13: the live twin of group-by - the reference and our gateway side by side, READS ONLY.
//
//   node eck/corpus/tools/groupby-twin.mjs --key-file <reference API key file> [--ours-key-file <our key file>]
//        [--ours http://127.0.0.1:3480] [--cases frontend|all] [--per-minute 40] [--report <file>] [--only <case substring>]
//        [--reference http://127.0.0.1:3411 (default ECK_REFERENCE)] [--schema <graphql introspection>] [--min-gap-ms 1000] [--digest-pages 400]
//        [--recordings <dir with twin-cases.json>]   (the recordings; the tests of the tool give it a made-up one)
//        [--baseline <file>] [--write-baseline]      (stage 3 B: the cases that were equal in the last accepted run; default
//                                                     <recordings>/twin-baseline.json. A baseline case that is not equal now fails the run.
//                                                     --write-baseline writes the file after a clean run over every case, and only then)
//        [--no-baseline] [--rebaseline]             (stage 3b: a full run with no baseline file fails unless --no-baseline is given; a baseline
//                                                     written against another reference - its origin and the hash of its /client-config -
//                                                     fails the run unless --rebaseline is given)
//
// For every case of `contract/v2.59.3/group-by/twin-cases.json` of classes A to D (`--cases frontend`: the 24 replays of the
// frontend's documents), the recorded request is sent, as the recorded caller, to the reference and then to our gateway; the
// live reference answer is classified (`classify` of groupby-compare.mjs) and compared with ours by the one comparator (`compare`):
// equal, refused by name (our `eck_unsupported`, with its reason), or different (the only failure). The frozen recording is
// compared with the live reference answer by the same comparator to report drift (never adjusted).
//
// A digest of the objects each case reads (derived from the case: its root object and the objects of the relations it selects; every row,
// soft-deleted ones included, with every column, read with the reference's API key) is taken from the reference before and after the run
// (groupby-verdict.mjs). A case of an object whose digest moved is VOID (never equal); a case that is different stays different and is
// listed as moved too; a digest that cannot be read whole makes the whole run VOID. The exit code is non-zero for a difference, a void or
// moved digest, a credential failure (an answer about the credential is never compared, on either side), and for a frontend case that is
// not served and equal.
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
import { CONTRACT_VERSION, ECK, REFERENCE as REFERENCE_ORIGIN, REFERENCE_HOST, sleep, DEMO_PASSWORD } from './lib.mjs';
import { classify, compare, decodeCursors, learnRequest, learnedFrom } from './groupby-compare.mjs';
import { loadIntrospection, objectsOfCase, digestOf, credentialFailure, judge, baselineGuard } from './groupby-verdict.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const KEY_FILE = opt('key-file', '');
const OURS_KEY_FILE = opt('ours-key-file', '');
const OURS = new URL(opt('ours', 'http://127.0.0.1:3480'));
const REFERENCE = new URL(opt('reference', REFERENCE_ORIGIN));
const CASES = opt('cases', 'frontend');
const ONLY = opt('only', '');
const PER_MINUTE = Math.min(55, Math.max(1, Number(opt('per-minute', '40'))));
const REPORT = opt('report', '');
const MIN_GAP_MS = Math.max(0, Number(opt('min-gap-ms', '1000')));
const DIGEST_PAGES = Math.max(1, Number(opt('digest-pages', '400')));
if (!KEY_FILE) throw new Error('usage: groupby-twin.mjs --key-file <reference API key file> [--ours-key-file <file>] [--cases frontend|all] [--report <file>]');
if (REFERENCE.port === OURS.port && REFERENCE.hostname === OURS.hostname) throw new Error('the reference and ours are the same server');

const REC = path.resolve(opt('recordings', path.join(ECK, 'contract', CONTRACT_VERSION, 'group-by')));
const BASELINE = path.resolve(opt('baseline', path.join(REC, 'twin-baseline.json')));
const WRITE_BASELINE = args.includes('--write-baseline');
const NO_BASELINE = args.includes('--no-baseline');
const REBASELINE = args.includes('--rebaseline');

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
  reference: { url: REFERENCE, host: REFERENCE_HOST, origin: `http://${REFERENCE_HOST}`, paced: true },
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
    const gap = lastHit + MIN_GAP_MS - now;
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
const INTRO = loadIntrospection(opt('schema', path.join(ECK, 'contract', CONTRACT_VERSION, 'schema', 'graphql.json')));
const readPage = (query, variables) => call('reference', { route: '/graphql', token: keys.reference, body: { query: assertQuery(query), variables } });
const digests = async (plurals) => { const out = {}; for (const plural of plurals) out[plural] = await digestOf({ plural, intro: INTRO, readPage, maxPages: DIGEST_PAGES }); return out; };

// ---- the run -----------------------------------------------------------------------------------------------------------------------
const reasonOf = (message) => {
  const m = /group-by \(([^)]+)\)/.exec(message);
  if (m) return `group-by (${m[1]})`;
  return String(message).replace(/^not served natively: /, '').replace(/`[^`]*`/g, '`..`').slice(0, 90);
};

/** Who the reference is: its origin and what it answers about itself (`/client-config`, no credential) - a stand-in that answers from the frozen
 *  recordings shows in the report (and differs from the last accepted run's). Never fails the run: a missing answer is recorded as such. */
const nameReference = async () => {
  const out = { origin: REFERENCE.origin };
  try {
    const r = await call('reference', { method: 'GET', route: '/client-config' });
    out.clientConfig = { status: r.status, sha256: crypto.createHash('sha256').update(JSON.stringify(r.body ?? null)).digest('hex') };
  } catch (e) { out.clientConfig = { error: String(e.message).slice(0, 80) }; }
  return out;
};

const readBaseline = () => {
  try {
    const b = JSON.parse(fs.readFileSync(BASELINE, 'utf8'));
    if (!Array.isArray(b?.equal)) throw new Error('no "equal" list');
    return b;
  } catch (e) {
    if (e.code === 'ENOENT') return null;
    throw new Error(`the baseline ${BASELINE} cannot be read: ${e.message}`);
  }
};

const main = async () => {
  const table = JSON.parse(fs.readFileSync(path.join(REC, 'twin-cases.json'), 'utf8'));
  const inRun = (r) => ['A', 'B', 'C', 'D'].includes(r.class) && (CASES === 'all' || r.part === 'frontend');
  const rows = table.rows.filter((r) => inRun(r) && (!ONLY || r.case.includes(ONLY)));
  // the frontend cases the run must hold: all of them, unless a case filter was asked for
  const expectedFrontend = ONLY ? rows.filter((r) => r.part === 'frontend').length : table.rows.filter((r) => inRun(r) && r.part === 'frontend').length;
  const recs = rows.map((r) => ({ row: r, rec: JSON.parse(fs.readFileSync(path.join(REC, r.part, `${r.case}.json`), 'utf8')) }));
  const callerOf = (rec) => String(rec.caller).split(' ')[0];
  const needed = new Set(recs.map(({ rec }) => callerOf(rec)).filter((c) => c !== 'key'));
  // the objects EVERY case may read are digested, whatever its recorded class: the recording may be an error answer (a validation or
  // permission refusal reads no rows) while the LIVE answer reads rows. Whether a class A case depends on its objects is decided by its live
  // answer (groupby-verdict.mjs `judge`). A document that cannot be read is not "nothing to check": the case is void.
  const objectsOf = new Map(); const objectsError = new Map();
  for (const { row, rec } of recs) {
    try { objectsOf.set(row, objectsOfCase(INTRO, rec)); } catch (e) { objectsOf.set(row, []); objectsError.set(row, e.message); }
  }
  const objects = [...new Set([...objectsOf.values()].flat())].sort();
  const baselineFile = readBaseline();
  const fullRun = CASES === 'all' && !ONLY;
  let guard = { use: null, failures: [] }; let baseline = null;
  const report = { started: new Date().toISOString(), cases: CASES, ours: OURS.origin, reference: null, baseline: null, objects, digests: {}, results: [] };
  try {
    report.reference = await nameReference();
    guard = baselineGuard({ baseline: baselineFile, reference: report.reference, fullRun, noBaseline: NO_BASELINE, rebaseline: REBASELINE });
    baseline = guard.use;
    report.baseline = baselineFile && !NO_BASELINE ? { file: path.basename(BASELINE), equal: baselineFile.equal.length, reference: baselineFile.reference ?? null, used: !!baseline } : null;
    for (const c of needed) await renewIfOld(c);
    report.digests.before = await digests(objects);
    for (const { row, rec } of recs) {
      const caller = callerOf(rec);
      const result = { case: row.case, part: row.part, recordedClass: row.class, caller, objects: objectsOf.get(row), ...(objectsError.has(row) ? { objectsError: objectsError.get(row) } : {}) };
      await renewIfOld(caller);
      const theirs = await ask('reference', caller, rec.request);
      const ours = await ask('ours', caller, rec.request);
      report.results.push(result);
      if (!theirs || !ours) { result.outcome = 'not run'; result.reason = `no ${caller} credential at ${!theirs ? 'the reference' : 'ours'}`; console.log(`${row.case} NOT RUN (${result.reason})`); continue; }
      if (credentialFailure(theirs, rec.response) || credentialFailure(ours, rec.response)) { result.outcome = 'credential'; result.reason = `a credential failed at ${credentialFailure(theirs, rec.response) ? 'the reference' : 'ours'}: not compared`; console.log(`${row.case} CREDENTIAL FAILURE (not compared)`); continue; }
      const live = { case: rec.case, request: rec.request, response: { status: theirs.status, body: decodeCursors(theirs.body) } };
      // an order key the answer does not show is not a tie (stage 3 A): the values are learned by a second read-only request that selects
      // them; where they cannot be learned the order is compared exactly
      let learned = null; let learnState;
      const learn = live.response.status === 200 ? learnRequest(live) : null;
      if (learn) {
        let second = null;
        try { second = await ask('reference', caller, { method: 'POST', route: '/graphql', query: learn.query, variables: learn.variables, ...(learn.operationName ? { operationName: learn.operationName } : {}) }); } catch (e) { console.error(`the order keys of ${row.case} could not be learned: ${e.message}`); }
        if (second && credentialFailure(second, rec.response)) { result.outcome = 'credential'; result.reason = 'a credential failed at the reference while the order keys were learned: not compared'; console.log(`${row.case} CREDENTIAL FAILURE (not compared)`); continue; }
        learned = second ? learnedFrom(live, { status: second.status, body: decodeCursors(second.body) }) : null;
        learnState = learned ? 'learned' : 'not learnable';
      }
      let how;
      try { how = classify(live, { learned }); } catch (e) { how = { class: row.class, groupsOrdered: true, recordsOrdered: true, why: `not classified: ${e.message}` }; }
      how = { ...how, rest: rec.request?.method === 'GET' };
      if (learnState) result.orderKeys = learnState;
      result.liveClass = how.class;
      const cmp = compare(live.response, { status: ours.status, body: ours.body }, how);
      result.outcome = cmp.outcome;
      if (cmp.outcome === 'refused') result.reason = reasonOf(cmp.reason);
      if (cmp.differences.length) result.differences = cmp.differences.slice(0, 12);
      let driftHow;
      // a recording cannot be asked again: where it does not show an order key, the live answer's ties (learned) decide
      try { driftHow = classify(rec); if (driftHow.unlearned) driftHow = how; } catch (e) { driftHow = null; result.drift = [`the recording is not classified: ${e.message}`]; }
      const drift = driftHow ? compare(rec.response, live.response, driftHow) : null;
      if (drift && drift.outcome !== 'equal') result.drift = drift.differences.slice(0, 6);
      console.log(`${row.case} [${row.class}${how.class !== row.class ? `->${how.class}` : ''}] ${result.outcome}${result.reason ? ` (${result.reason})` : ''}${result.drift ? ' DRIFT' : ''}${cmp.differences.length ? ` :: ${cmp.differences.slice(0, 2).join(' | ')}` : ''}`);
    }
    report.digests.after = await digests(objects);
  } finally {
    await signOutAll();
  }
  const v = judge(report, { expectedFrontend, baseline: baseline ? { equal: baseline.equal, fullRun } : undefined, extraFailures: guard.failures });
  Object.assign(report, { tally: v.tally, refusedByReason: v.refusedByReason, different: v.different, drifted: v.drifted, moved: v.moved, void: v.voidWhy.length > 0, voidWhy: v.voidWhy, movedCases: v.voidCases, credential: v.credential, notRun: v.notRun, frontend: v.frontend, regressions: v.regressions, failures: v.failures, stats, finished: new Date().toISOString() });
  if (REPORT) { fs.mkdirSync(path.dirname(path.resolve(REPORT)), { recursive: true }); fs.writeFileSync(path.resolve(REPORT), `${JSON.stringify(report, null, 2)}\n`); }
  console.log(`\nby class: ${JSON.stringify(v.tally)}`);
  console.log(`refused by reason: ${JSON.stringify(v.refusedByReason)}`);
  console.log(`different: ${v.different.length}${v.different.length ? ` (${v.different.join(', ')})` : ''}; drifted: ${v.drifted.length}; credential failures: ${v.credential.length}; not run: ${v.notRun.length}`);
  console.log(`digests moved: ${v.moved.length ? v.moved.join(', ') : 'none'}; run void: ${v.voidWhy.length ? `YES (${v.voidWhy.join('; ')})` : 'no'}; cases of moved data: ${v.voidCases.length}`);
  console.log(`frontend: ${JSON.stringify(v.frontend)}`);
  console.log(`reference: ${report.reference.origin} (${report.reference.clientConfig?.status ?? report.reference.clientConfig?.error}); baseline: ${baseline ? `${baseline.equal.length} cases equal, ${v.regressions.length} regressed` : NO_BASELINE ? 'none (--no-baseline)' : baselineFile ? 'not used (another reference, --rebaseline)' : 'none'}`);
  console.log(`requests: reference ${stats.reference}, ours ${stats.ours}, retries ${stats.retries}, failed sign-ins ${stats.failedSignIns}`);
  for (const f of v.failures) console.log(`FAILED: ${f}`);
  console.log(v.failures.length ? 'RESULT: FAILED' : 'RESULT: ok');
  if (WRITE_BASELINE) {
    if (!fullRun) console.log('baseline NOT written: only a run over every case (--cases all, no --only) can write it');
    else if (v.exitCode !== 0) console.log('baseline NOT written: the run failed');
    else {
      const equal = report.results.filter((r) => r.outcome === 'equal').map((r) => r.case).sort();
      fs.mkdirSync(path.dirname(BASELINE), { recursive: true });
      fs.writeFileSync(BASELINE, `${JSON.stringify({ schema: 1, written: report.finished, reference: report.reference, ours: OURS.origin, cases: report.results.length, equal }, null, 2)}
`);
      console.log(`baseline written: ${equal.length} of ${report.results.length} cases equal -> ${BASELINE}`);
    }
  }
  process.exitCode = v.exitCode;
};
await main();
