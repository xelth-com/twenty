// WP-064 stage 2b-2 acceptance: the twin of the view writes. Every recorded case of `contract/v2.59.3/view-writes/` (the table of
// `crates/crm-views/tests/recorded/cases.json`: 564 cases, the 11 of the corpus sessions included) is sent - the recorded request as it
// is, as the recorded caller, in the order the observation tool ran it - to OUR gateway, and each answer is compared with the recording.
// Nothing is sent to the reference: the tool refuses to run unless the target is local (`ECK_PERM_LOCAL=1`, as the WP-067 twin).
//
//   ECK_PERM_LOCAL=1 ECK_PERM_HOST=127.0.0.1:3480 ECK_REFERENCE=http://127.0.0.1:3480 \
//   node eck/corpus/tools/view-twin.mjs --key-file <a key OF OURS, Admin role> --out <dir> [--limit <n>] [--no-checkpoints]
//
// The store must be a fresh copy (the state the recordings met). The client makes every id (doc 14), so the recorded bodies are sent as
// they are; the ids the SERVER makes (the groups of a board, a view made without an id) are bound by position: the recorded id stands
// for the one our gateway made, and later requests that name the recorded one are sent with ours. What the server makes and is masked:
// times (both sides a time), the ids and hash tokens it makes (not in the request, one binding per id).
//
// Classes (as `perm-twin.mjs`): equal (status and whole body equal under those masks, key for key), by name (ours is `eck_unsupported`:
// listed with its reason, never counted equal), not compared (with its reason: the case depends on a row an earlier by-name refusal left
// out of our store, and our answer differs because of it), different (the only failure).
// THE SET-COMPARED PATHS (WP-064 stage 2b-4, the supervisor's decision after 2b-3b): ONLY these lists are compared as sets of rows by id
// (each row still compared as text, key order included); every other list is compared in order, the lists of the events and of every read
// included. They are the reference's heap and cache order (it lists a view's children in an answer in the order its database holds them, an
// updated row last), which no rule produces and no client asks for (the frontend orders by `position` and applies each event on its own):
//   1. the children's lists inside the answer of a MUTATION:  /data/<mutation>/{viewFields, viewFieldGroups, viewFilters,
//      viewFilterGroups, viewSorts, viewGroups}
//   2. `FindMinimalMetadata.views`, in the checkpoints: the views of the tool are compared as a sorted set of ids.
//   3. `frame events: DELETED <metadataName>`: the events of ONE cascade within one frame of the second session - a run of two or more
//      consecutive DELETED events of one metadata kind (the groups a group-by change or a switch to a table destroys), paired by `recordId`.
//      Every other event, and the order of the frames, stays in order.
// (The checkpoint's difference of the 19 reads pairs every list keyed by id, as the observation tool that recorded it did: those recordings are
// differences of two reads of one side, not an order.) Each is counted in the output (`setCompared`: lists and rows per path;
// `checkpoints.minimalCompared` for the second).
// Besides the answers: the checkpoints of the chains (`*.after.json`: the hashes that moved, the views of the tool in
// FindMinimalMetadata, the difference of the 19 start-up reads), and the frames a second stream of ours receives on the events cases.
import fs from 'node:fs';
import path from 'node:path';
import http from 'node:http';
import crypto from 'node:crypto';
import { ECK, CORPUS_DIR } from './lib.mjs';
import * as L from './perm-lib.mjs';
import { corpusRequests, viewToolReads, diffPaths, collapsePaths } from './view-writes-lib.mjs';
import { REC, readJson } from './view-rules-lib.mjs';
import { whyRefused } from './refusal.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const flag = (n) => args.includes(`--${n}`);
if (!L.LOCAL_TARGET) throw new Error('view-twin.mjs runs against OUR gateway only: set ECK_PERM_LOCAL=1, ECK_PERM_HOST and ECK_REFERENCE (never the reference)');
if (!opt('out', '') || !opt('key-file', '')) throw new Error('usage: view-twin.mjs --key-file <key of ours> --out <dir> [--limit n] [--no-checkpoints]');
const OUT = path.resolve(opt('out', ''));
fs.mkdirSync(OUT, { recursive: true });
const LIMIT = Number(opt('limit', '0')) || Infinity;
const CHECKPOINTS = !flag('no-checkpoints');

const TABLE = readJson(path.join(ECK, 'crates', 'crm-views', 'tests', 'recorded', 'cases.json'));
const CHAINS = readJson(path.join(ECK, 'crates', 'crm-state', 'tests', 'chains', 'chains.json')).parts;
const READS = viewToolReads(corpusRequests());
const MINMETA = READS.list.find((x) => x.name === 'FindMinimalMetadata');

// ---- callers ----------------------------------------------------------------------------------------------------------------------
const sess = {};
const tok = (who) => sess[who]?.token;
const signInAll = async () => {
  for (const c of ['admin', 'member', 'guest', 'demo']) {
    const s = await L.signIn(L.CALLERS[c].email);
    if (s.error) throw new Error(`sign-in of ${c} at our gateway: ${s.error}`);
    sess[c] = s;
  }
  sess.key = { token: L.keyOf(opt('key-file', '')) };
  L.registerSecret(sess.key.token);
};
const signOutAll = async () => {
  for (const s of Object.values(sess)) if (s.cookie) { try { await L.signOut(s); } catch (e) { console.error(`sign-out failed: ${e.message}`); } }
};

// ---- the comparison ---------------------------------------------------------------------------------------------------------------
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const UUIDS = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g;
const isTime = (s) => typeof s === 'string' && /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d/.test(s);
const bound = new Map(); // recorded id -> ours
const boundBack = new Map(); // ours -> recorded id
const tainted = new Set(); // recorded ids of rows an earlier by-name refusal left different in our store
// ids of the metadata and of the callers are never such rows: a case that only names the same field or object stays comparable
const META = readJson(path.join(ECK, 'crates', 'crm-views', 'tests', 'recorded', 'meta.json'));
const metadataIds = new Set(JSON.stringify([META, TABLE.context, TABLE.callers]).match(UUIDS));
const taint = (value) => { for (const id of idsIn(value)) if (!metadataIds.has(id)) tainted.add(id); };

/** Binds a recorded server-made id to ours; false when either is bound to another. */
const bind = (exp, mine) => {
  const a = bound.get(exp); const b = boundBack.get(mine);
  if (a === undefined && b === undefined) { bound.set(exp, mine); boundBack.set(mine, exp); return true; }
  return a === mine && b === exp;
};

/** `exp` (recorded) against `mine` (ours); resolves null when equal under the masks, else the first path that differs. `req` is the text of the recorded request. */
const SET_LIST = /^\/data\/\w+\/(viewFields|viewFieldGroups|viewFilters|viewFilterGroups|viewSorts|viewGroups)$/;
let inMutationAnswer = false; // set by `runCase` for the answer it compares: the set paths apply to the answer of a mutation only
const setCompared = {}; // 'answer: <list>' -> { lists, rows }
let inFrames = false; // set around the comparison of the frames of the second session: a frame's run of DELETED events of one kind is a set
const deepEq = (exp, mine, req, p = '') => {
  if (Array.isArray(exp) || Array.isArray(mine)) {
    if (!Array.isArray(exp) || !Array.isArray(mine)) return `${p}: ${typeof exp} against ${typeof mine}`;
    if (exp.length !== mine.length) return `${p}: ${exp.length} items recorded, ${mine.length} ours`;
    if (inFrames && /^\[\d+\]$/.test(p)) {
      // one frame: its events in order, except a run of two or more consecutive DELETED events of one kind (one cascade): a set by `recordId`
      const runAt = (list, i) => {
        const e = list[i];
        if (!e || e.type !== 'DELETED' || typeof e.recordId !== 'string') return 0;
        let n = 1; while (list[i + n]?.type === 'DELETED' && list[i + n].metadataName === e.metadataName && typeof list[i + n].recordId === 'string') n += 1;
        return n;
      };
      for (let i = 0; i < exp.length; ) {
        const n = runAt(exp, i);
        if (n < 2) { const d = deepEq(exp[i], mine[i], req, `${p}[${i}]`); if (d) return d; i += 1; continue; }
        if (runAt(mine, i) !== n || mine[i].metadataName !== exp[i].metadataName) return `${p}[${i}]: a cascade of ${n} DELETED ${exp[i].metadataName} events recorded, ${runAt(mine, i)} ours`;
        const key = `frame events: DELETED ${exp[i].metadataName}`;
        setCompared[key] ??= { lists: 0, rows: 0 };
        setCompared[key].lists += 1; setCompared[key].rows += n;
        const free = mine.slice(i, i + n); const left = [];
        for (const x of exp.slice(i, i + n)) {
          const at = free.findIndex((y) => y.recordId === boundOr(x.recordId));
          if (at >= 0) { const [y] = free.splice(at, 1); const d = deepEq(x, y, req, `${p}[${x.recordId}]`); if (d) return d; } else left.push(x);
        }
        // the rows the server made: in order
        for (let k = 0; k < left.length; k++) { const d = deepEq(left[k], free[k], req, `${p}[made]`); if (d) return d; }
        i += n;
      }
      return null;
    }
    const keyed = (v) => v && typeof v === 'object' && !Array.isArray(v) && typeof v.id === 'string';
    if (inMutationAnswer && SET_LIST.test(p) && exp.every(keyed) && mine.every(keyed)) {
      const key = `answer: ${p.split('/').pop()}`;
      setCompared[key] ??= { lists: 0, rows: 0 };
      setCompared[key].lists += 1; setCompared[key].rows += exp.length;
      const free = [...mine]; const rest = [];
      for (const x of exp) {
        const at = free.findIndex((y) => y.id === boundOr(x.id));
        if (at >= 0) { const [y] = free.splice(at, 1); const d = deepEq(x, y, req, `${p}[${x.id}]`); if (d) return d; } else rest.push(x);
      }
      // the rows the server made: paired by what they say apart from ids and times (a group by its option value, a field by its field),
      // the rest in order
      const sig = (v) => JSON.stringify(v, (k, x) => (typeof x === 'string' && (UUID.test(x) || isTime(x)) ? '*' : x));
      const left = [];
      for (const x of rest) {
        const at = free.findIndex((y) => sig(y) === sig(x));
        if (at >= 0) { const [y] = free.splice(at, 1); const d = deepEq(x, y, req, `${p}[made]`); if (d) return d; } else left.push(x);
      }
      for (let i = 0; i < left.length; i++) { const d = deepEq(left[i], free[i], req, `${p}[made]`); if (d) return d; }
      return null;
    }
    for (let i = 0; i < exp.length; i++) { const d = deepEq(exp[i], mine[i], req, `${p}[${i}]`); if (d) return d; }
    return null;
  }
  if (exp && typeof exp === 'object') {
    if (!mine || typeof mine !== 'object') return `${p}: an object recorded, ${JSON.stringify(mine)} ours`;
    for (const k of Object.keys(exp)) {
      if (!(k in mine)) return `${p}/${k}: missing in ours`;
      const d = deepEq(exp[k], mine[k], req, `${p}/${k}`); if (d) return d;
    }
    for (const k of Object.keys(mine)) if (!(k in exp)) return `${p}/${k}: not in the recording`;
    return null;
  }
  if (typeof exp === 'string' && typeof mine === 'string') {
    if (exp === mine || bound.get(exp) === mine) return null;
    if (isTime(exp) && isTime(mine)) return null;
    if (UUID.test(exp) && UUID.test(mine) && !req.includes(exp) && bind(exp, mine)) return null;
    return `${p}: recorded ${JSON.stringify(exp).slice(0, 120)}, ours ${JSON.stringify(mine).slice(0, 120)}`;
  }
  if (exp === mine) return null;
  return `${p}: recorded ${JSON.stringify(exp)}, ours ${JSON.stringify(mine)}`;
};
const boundOr = (id) => bound.get(id) ?? id;
const subst = (value) => {
  if (!bound.size) return value;
  return JSON.parse(JSON.stringify(value).replace(UUIDS, (u) => bound.get(u) ?? u));
};
const idsIn = (v) => new Set(JSON.stringify(v ?? null).match(UUIDS) ?? []);

// ---- tallies ----------------------------------------------------------------------------------------------------------------------
const tally = { equal: 0, byName: 0, notCompared: 0, different: 0, sent: 0 };
const byNameReasons = new Map();
const notComparedReasons = new Map();
const differences = [];
const perPart = {};
const count = (m, k) => m.set(k, (m.get(k) ?? 0) + 1);
const note = (part, k) => { perPart[part] ??= { equal: 0, byName: 0, notCompared: 0, different: 0 }; perPart[part][k] += 1; };
const log = [];

// a window of the chain holds a write our gateway did not apply as the reference did (or one that touched what such a write left different):
// the checkpoints of it are not covered. `hashWindow` since the last checkpoint, `fullWindow` since the last full one.
let hashWindow = false; let fullWindow = false;
const markWindows = () => { hashWindow = true; fullWindow = true; };

const reqOf = (c) => {
  if (c.file.startsWith('corpus/')) {
    const lines = fs.readFileSync(path.join(CORPUS_DIR, path.basename(c.file)), 'utf8').split('\n').filter(Boolean);
    const rec = lines.map((l) => JSON.parse(l)).find((r) => r.seq === c.seq);
    return { request: { route: '/metadata', operationName: rec.request.body.operationName, query: rec.request.body.query, variables: rec.request.body.variables ?? {} }, response: { status: rec.response.status, body: rec.response.body } };
  }
  return readJson(path.join(REC, c.file));
};

const runCase = async (c) => {
  const rec = reqOf(c);
  const part = c.file.split('/')[0];
  const request = rec.request;
  const reqText = JSON.stringify(request.variables ?? {});
  const vars = subst(request.variables ?? {});
  const r = await L.gql(tok(c.caller), request.query, vars, { route: request.route ?? '/metadata', operationName: request.operationName });
  tally.sent += 1;
  const recordedOk = !rec.response.body?.errors;
  const code = r.body?.errors?.[0]?.extensions?.code;
  // the case names a row an earlier by-name refusal left different: in its request, or in the recording's answer (an UNLISTED view's
  // rows, which the tool made without recording the making, are named only there)
  let touches = false;
  for (const id of [...idsIn(request.variables), ...idsIn(rec.response.body?.data)]) if (tainted.has(id)) touches = true;
  if (code === 'eck_unsupported') {
    tally.byName += 1; note(part, 'byName');
    count(byNameReasons, whyRefused(r.body.errors[0].message).replace(UUIDS, '<id>').slice(0, 150));
    if (recordedOk) {
      // the reference changed something that ours did not: the rows it names (and makes) are different from here on
      taint(request.variables);
      taint(rec.response.body?.data);
      markWindows();
    }
    return { c, class: 'byName', status: r.status };
  }
  const sameStatus = r.status === rec.response.status;
  inMutationAnswer = /^\s*mutation\b/.test(request.query ?? '');
  const d = sameStatus ? deepEq(rec.response.body, r.body, reqText) : `HTTP ${rec.response.status} recorded, ${r.status} ours`;
  inMutationAnswer = false;
  if (!d) { tally.equal += 1; note(part, 'equal'); if (touches) markWindows(); return { c, class: 'equal', status: r.status }; }
  if (touches) {
    tally.notCompared += 1; note(part, 'notCompared');
    count(notComparedReasons, 'the case names a row that an earlier case this gateway refused by name left out of our store (or left different); our answer differs because of it');
    if (recordedOk) { taint(request.variables); taint(rec.response.body?.data); }
    markWindows();
    return { c, class: 'notCompared', status: r.status };
  }
  tally.different += 1; note(part, 'different');
  differences.push({ case: c.case, caller: c.caller, op: c.op, why: d, recorded: JSON.stringify(rec.response.body).slice(0, 300), ours: JSON.stringify(r.body).slice(0, 300) });
  taint(request.variables);
  markWindows();
  return { c, class: 'different', status: r.status };
};

// ---- the checkpoints ----------------------------------------------------------------------------------------------------------------
const gqlAdmin = (rd) => L.gql(tok('admin'), rd.query, rd.variables, { route: '/metadata', operationName: rd.name });
const snapshot = async (who) => {
  const slots = {};
  for (const rd of READS.list) {
    const r = await L.gql(tok(who), rd.query, rd.variables, { route: '/metadata', operationName: rd.name });
    slots[rd.slot] = { status: r.status, body: r.body, sha: crypto.createHash('sha256').update(JSON.stringify(r.body)).digest('hex').slice(0, 16) };
  }
  return slots;
};
const compareSnapshots = (a, b) => {
  const rows = [];
  for (const slot of Object.keys(b)) {
    if (a[slot]?.sha === b[slot].sha) { rows.push({ slot, same: true }); continue; }
    const d = diffPaths(a[slot]?.body, b[slot].body, 600);
    rows.push({ slot, same: false, differences: d.n, collapsed: collapsePaths(d.paths).slice(0, 24) });
  }
  return rows;
};
const hashesOf = (slots) => Object.fromEntries((slots[MINMETA.slot]?.body?.data?.minimalMetadata?.collectionHashes ?? []).map((h) => [h.collectionName, h.hash]));
const cp = { compared: 0, equal: 0, different: 0, notCovered: 0, minimalCompared: 0, minimalEqual: 0, readsCompared: 0, readsEqual: 0 };
const cpDifferences = [];
let lastHashes = {}; let lastFull = null; let baselineViews = new Set(); let baseHashes = {};
const checkpoint = async (item) => {
  const rec = readJson(path.join(REC, item.file));
  const r = await gqlAdmin(MINMETA);
  const m = r.body?.data?.minimalMetadata;
  const hashes = Object.fromEntries((m?.collectionHashes ?? []).map((h) => [h.collectionName, h.hash]));
  const keys = new Set([...Object.keys(lastHashes), ...Object.keys(hashes)]);
  const changed = [...keys].filter((k) => lastHashes[k] !== hashes[k]).sort();
  const views = (m?.views ?? []).filter((v) => !baselineViews.has(v.id)).map((v) => boundBack.get(v.id) ?? v.id).sort();
  const wantViews = [...(rec.minimalViewsOfThisTool ?? [])].sort();
  lastHashes = hashes;
  const full = rec.changedReads !== undefined && rec.changedReads !== null || (item.file && rec.changedReadsNote);
  let reads = null;
  if (full) {
    const s = await snapshot('admin');
    reads = lastFull ? compareSnapshots(lastFull, s).filter((x) => !x.same) : null;
    lastFull = s; lastHashes = hashesOf(s);
  }
  cp.compared += 1;
  const problems = [];
  if (hashWindow) { /* not covered: counted below */ } else if (JSON.stringify(changed) !== JSON.stringify([...(rec.hashesChanged ?? [])].sort())) problems.push(`hashes moved: ours ${changed.join(',')} recorded ${(rec.hashesChanged ?? []).join(',')}`);
  if (!fullWindow || !full) {
    if (!fullWindow) { cp.minimalCompared += 1; if (JSON.stringify(views) === JSON.stringify(wantViews)) cp.minimalEqual += 1; else problems.push(`views of the tool in FindMinimalMetadata: ours ${views.length} recorded ${wantViews.length}`); }
  }
  if (full && !fullWindow && rec.changedReads && reads) {
    cp.readsCompared += 1;
    const sig = (rows) => JSON.stringify(rows.map((x) => [x.slot, x.differences, [...x.collapsed].sort()]).sort());
    if (sig(reads) === sig(rec.changedReads)) cp.readsEqual += 1; else problems.push(`the 19 reads: ours ${reads.map((x) => `${x.slot}:${x.differences}`).join(' ')} recorded ${rec.changedReads.map((x) => `${x.slot}:${x.differences}`).join(' ')}`);
  }
  if (hashWindow || (full && fullWindow)) cp.notCovered += 1;
  if (problems.length) { cp.different += 1; cpDifferences.push({ checkpoint: rec.case, problems }); } else if (!hashWindow) cp.equal += 1;
  hashWindow = false; if (full) fullWindow = false;
};

// ---- the stream of a second session (the events part) -----------------------------------------------------------------------------------
const SUBSCRIPTION = readJson(path.join(REC, 'events', 'V.stream.admin.json')).subscription;
const openStream = (token, streamId) => {
  const frames = [];
  const target = L.REFERENCE;
  const payload = JSON.stringify({ operationName: 'OnEventSubscription', query: SUBSCRIPTION, variables: { eventStreamId: streamId } });
  const req = http.request({ host: target.hostname, port: target.port, path: '/metadata', method: 'POST', agent: false,
    headers: { host: L.HOST, origin: L.ORIGIN, accept: 'text/event-stream', 'content-type': 'application/json', authorization: `Bearer ${token}`, 'content-length': Buffer.byteLength(payload) } });
  let buf = '';
  const done = new Promise((resolve) => {
    req.on('response', (res) => {
      res.setEncoding('utf8');
      res.on('data', (chunk) => {
        buf += chunk;
        let at;
        while ((at = buf.indexOf('\n\n')) >= 0) {
          const block = buf.slice(0, at); buf = buf.slice(at + 2);
          const data = block.split('\n').find((l) => l.startsWith('data: '));
          if (block.startsWith('event: next') && data) { try { frames.push(JSON.parse(data.slice(6))); } catch { /* a partial frame is never compared */ } }
        }
      });
      res.on('end', resolve);
    });
    req.on('error', resolve);
  });
  req.end(payload);
  return { frames, close: () => req.destroy(), done };
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const ev = { cases: 0, equal: 0, different: 0, notCompared: 0, unsent: 0 };
const evDifferences = [];

// ---- the run ----------------------------------------------------------------------------------------------------------------------------
const main = async () => {
  await signInAll();
  const startKey = await snapshot('key');
  const startAdmin = await snapshot('admin');
  lastFull = startAdmin; lastHashes = hashesOf(startAdmin); baseHashes = lastHashes;
  baselineViews = new Set((startAdmin[MINMETA.slot]?.body?.data?.minimalMetadata?.views ?? []).map((v) => v.id));

  const byCase = new Map(TABLE.cases.map((c) => [c.case, c]));
  const order = [];
  const partItems = (part) => (CHAINS[part] ? CHAINS[part].map((i) => (i.write ? { c: byCase.get(i.write), part } : { checkpoint: i, part })) : TABLE.cases.filter((x) => x.file.startsWith(`${part}/`)).map((c) => ({ c, part })));
  for (const part of ['gestures', 'mutations', 'effects', 'hashes', 'events', 'frontend', 'who']) order.push(...partItems(part));
  // the corpus sessions last: the stock frontend's own mutations of the views it found (the default ones, which the tool never touches), so
  // they meet the state they read whatever the tool left, and the baselines of the checkpoints are the tool's own
  for (const c of TABLE.cases.filter((x) => x.file.startsWith('corpus/'))) order.push({ c, part: 'corpus' });

  let n = 0; let stream = null; let events = null; let currentPart = null;
  for (const item of order) {
    // every part of the recorded observation is a run of its own: it starts from the state it finds, and cleans up its own views
    if (item.part && item.part !== currentPart && item.part !== 'corpus') {
      currentPart = item.part;
      const s = await snapshot('admin');
      lastFull = s; lastHashes = hashesOf(s);
      baselineViews = new Set((s[MINMETA.slot]?.body?.data?.minimalMetadata?.views ?? []).map((v) => v.id));
      hashWindow = false; fullWindow = false;
    }
    if (item.checkpoint) { if (CHECKPOINTS) await checkpoint(item.checkpoint); continue; }
    if (n >= LIMIT) break;
    n += 1;
    const c = item.c;
    const isEvent = item.part === 'events';
    if (isEvent && !stream) {
      const second = await L.signIn(L.CALLERS.admin.email);
      if (second.error) throw new Error(`a second session of admin: ${second.error}`);
      sess.admin2 = second;
      stream = openStream(second.token, crypto.randomUUID());
      await sleep(500);
      events = { mark: stream.frames.length };
    }
    const before = stream ? stream.frames.length : 0;
    const result = await runCase(c);
    if (isEvent && stream && TABLE.events[c.case]) {
      ev.cases += 1;
      let last = -1;
      // the frames come some time after the answer: quiet counts once the recorded number is there, or a loaded server's come in the next case
      const due = result.class === 'equal' ? before + TABLE.events[c.case].frames.length : before;
      for (let i = 0; i < 25; i++) { await sleep(120); if (stream.frames.length === last && last >= due && i > 2) break; last = stream.frames.length; }
      const got = stream.frames.slice(before).map((f) => f.data?.onEventSubscription?.metadataEvents ?? []).filter((e) => e.length);
      const want = TABLE.events[c.case].frames;
      if (result.class === 'byName') { ev.notCompared += 1; }
      else if (result.class === 'notCompared' || result.class === 'different') { ev.notCompared += 1; }
      else {
        inFrames = true;
        const d = deepEq(want, got, JSON.stringify(readJson(path.join(REC, c.file)).request.variables ?? {}));
        inFrames = false;
        if (d) { ev.different += 1; evDifferences.push({ case: c.case, why: d, want: JSON.stringify(want).slice(0, 300), got: JSON.stringify(got).slice(0, 300) }); } else ev.equal += 1;
      }
    }
    log.push({ case: c.case, class: result.class, status: result.status });
  }
  if (stream) { stream.close(); }
  void events;

  const endKey = CHECKPOINTS ? await snapshot('key') : null;
  const endAdmin = CHECKPOINTS ? await snapshot('admin') : null;
  const stateDiff = endKey ? { key: compareSnapshots(startKey, endKey).filter((x) => !x.same), admin: compareSnapshots(startAdmin, endAdmin).filter((x) => !x.same) } : null;
  await signOutAll();
  if (sess.admin2) { try { await L.signOut(sess.admin2); } catch { /* counted by the gateway */ } }

  const report = {
    note: 'view-twin.mjs against our gateway; nothing was sent to the reference',
    tally, perPart,
    setCompared: { note: 'compared as sets of rows by id (each row as text); every other list in order', paths: setCompared, minimalViewsOfTheTool: { note: 'FindMinimalMetadata.views in the checkpoints: the views of the tool as a sorted set of ids', checkpoints: cp.minimalCompared } },
    byNameReasons: [...byNameReasons].sort((a, b) => b[1] - a[1]),
    notComparedReasons: [...notComparedReasons],
    differences,
    checkpoints: cp, checkpointDifferences: cpDifferences,
    events: ev, eventDifferences: evDifferences,
    startUpReads: stateDiff ? { note: 'the reads that differ between before the first write and after the last (no clean-up: the tool\'s own views stay)', key: stateDiff.key.map((x) => ({ slot: x.slot, differences: x.differences })), admin: stateDiff.admin.map((x) => ({ slot: x.slot, differences: x.differences })) } : null,
    signIns: { failed: L.stats.failedSignIns, requests: L.stats.requests },
    bindings: bound.size,
  };
  fs.writeFileSync(path.join(OUT, 'view-twin.json'), `${JSON.stringify(report, null, 2)}\n`);
  fs.writeFileSync(path.join(OUT, 'view-twin-cases.json'), `${JSON.stringify(log)}\n`);
  console.log(JSON.stringify({ tally, perPart, setCompared: report.setCompared, checkpoints: cp, events: ev, startUpReads: report.startUpReads }, null, 1));
  console.log(`by name: ${byNameReasons.size} reasons; not compared: ${[...notComparedReasons.values()].reduce((a, b) => a + b, 0)}; differences: ${differences.length}; checkpoint differences: ${cpDifferences.length}; event differences: ${evDifferences.length}`);
  process.exit(differences.length || cpDifferences.length || evDifferences.length ? 1 : 0);
};
main().catch(async (e) => { console.error(String(e?.message ?? e)); try { await signOutAll(); } catch { /* the twin's own sessions */ } process.exit(2); });
