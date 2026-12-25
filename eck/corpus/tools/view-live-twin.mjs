// WP-064 stage 2b-3: the live twin of the gesture chains. The `gestures` plan of `view-writes-observe.mjs` (a table on person, a board on
// opportunity, a table on company) is run against the REFERENCE and OUR gateway side by side, gesture by gesture, and each side's
// answer, the state reads after the write and the frames a SECOND signed-in session receives on that side's event stream are compared.
//
//   node eck/corpus/tools/view-live-twin.mjs --key-file <the reference's api key> --ours-key-file <a key of ours, Admin role>
//        [--ours http://127.0.0.1:3480] [--out <dir>] [--run <id>] [--per-minute 45] [--summary <file>]
//
// The reference side keeps every rule of the observation tool (`view-writes-observe.mjs`): it writes ONLY views this run made (named
// `eck-wp064b-<run>-<n>`) and what belongs to them, every id a mutation names is checked against the set of ids this tool made BEFORE the
// request is sent (`guard`), a view's id is written to the ledger before the request that makes it, every view is destroyed at the end (by
// its maker, then by the key) and counted, a run takes the 19 start-up reads before the first write and after the clean-up and names every
// path that differs. It never reads or writes a record, a field, an object, a role, a page layout or a navigation item. At most
// --per-minute requests a minute reach the reference (shared hit file, perm-lib.mjs); a timeout or 5xx is waited out; at most ten failed
// sign-ins; every session is signed out by its cookie.
//
// The ids are made by the client (doc 14), so both sides get the same request; the ids the SERVER makes (the groups of a board, the
// `universalIdentifier` of a row) and the hash tokens are bound by position/consistency (one binding per id: reference -> ours, used to
// rewrite later requests to ours). Times are masked (both sides a time). Everything else, key for key and in list order, counts.
//
// THE SET-COMPARED PATHS (WP-064 stage 2b-4, the supervisor's decision after 2b-3b): ONLY these lists are compared as sets of rows by id (each
// row still compared as text, key order included); every other list - the other lists of the events, of every other read - is compared in
// order. They are the reference's heap and cache order (a view's children come in the order its database holds them, an updated row last,
// or in the order of a cache a create or a destroy has rebuilt; `FindMinimalMetadata.views` in its heap order), which no rule produces and
// no client asks for (the frontend orders by `position`, and applies each event on its own):
//   1. `answer: viewFields | viewFieldGroups | viewFilters | viewFilterGroups | viewSorts | viewGroups`: the children's lists inside the
//      answer of a mutation (path /data/<mutation>/<list>);
//   2. `FindAllViews: <the same six lists>`: a view's children inside `FindAllViews` (path /data/getViews[i]/<list>); the list of views
//      itself (getViews) stays in order;
//   3. `FindMinimalMetadata.views` (path /data/minimalMetadata/views), in every comparison of that read;
//   4. `frame events: DELETED <metadataName>`: the events of ONE cascade within one frame - a run of two or more consecutive DELETED events
//      of one metadata kind (the groups a group-by change or a switch to a table destroys), paired by `recordId`. Every other event of a
//      frame, and the order of the frames, stays in order.
// A row is paired by its id (the ids both sides were given, and the bound ids of what the server made); rows the server made on both sides
// that no id pairs are paired in order. The output counts every set comparison (lists and rows per path).
//
// Classes (as `perm-twin.mjs`): equal, by name (ours is `eck_unsupported`: with its reason, never counted equal), not compared (with its
// reason), different (the only failure). A control run (both sides OURS: `ECK_PERM_LOCAL=1 ECK_PERM_HOST=<2nd gateway host:port>
// ECK_REFERENCE=<2nd gateway>`) proves the comparison before the reference is asked.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import http from 'node:http';
import { ECK, sleep, DEMO_PASSWORD, CONTRACT_DIR, REFERENCE_URL } from './lib.mjs';
import { withCollectionHashesByDesign } from './state-by-design.mjs';
import { uuid, sha, corpusRequests, corpusFragments, viewToolReads, viewsRead, forRelease, OLD_VIEW_ROWS, buildDocs, diffPaths, collapsePaths } from './view-writes-lib.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const KEY_FILE = opt('key-file', '');
const OURS_KEY_FILE = opt('ours-key-file', '');
// `--self-check`: the final gate (`compareSnapshots`) on fixtures, offline, then exit - nothing is sent anywhere (WP-064 stage 4, part C)
const SELF_CHECK = args.includes('--self-check');
if (!SELF_CHECK && (!KEY_FILE || !OURS_KEY_FILE)) throw new Error('usage: view-live-twin.mjs --key-file <reference api key> --ours-key-file <our key> [--ours <url>] [--out <dir>] [--run <id>] [--per-minute n]');
// the only difference a run may leave in the 19 start-up reads (doc 14 rule 11): the hash tokens of FindMinimalMetadata. The gate
// (WP-064 stage 4, part C): the hash VALUES of FindMinimalMetadata are masked - nothing else - and the two reads must then be equal
// as whole documents, order and duplicates included. The path difference (which pairs lists by id) is for the report only: it
// cannot see a reordered or a duplicated row.
function maskHashes(slot, body, minSlot) {
  if (slot !== minSlot || !Array.isArray(body?.data?.minimalMetadata?.collectionHashes)) return body;
  const out = structuredClone(body);
  for (const h of out.data.minimalMetadata.collectionHashes) if (h && typeof h === 'object' && 'hash' in h) h.hash = '<hash>';
  return out;
}
// The reference lists the collections its cache holds at the moment: a list seen with 23 names had 30 a minute later. For its side only,
// the collections both reads list are compared, in any order; the others are named in the report (`listed`).
const hashList = (body) => body?.data?.minimalMetadata?.collectionHashes ?? [];
function commonCollections(slot, a, b, minSlot) {
  if (slot !== minSlot) return { a, b };
  const names = [a, b].map((body) => hashList(body).map((h) => h.collectionName));
  if (names.some((list) => new Set(list).size !== list.length)) return { a, b };
  const cut = (body, other) => {
    const out = structuredClone(body);
    out.data.minimalMetadata.collectionHashes = hashList(body).filter((h) => other.includes(h.collectionName)).sort((x, y) => (x.collectionName < y.collectionName ? -1 : 1));
    return out;
  };
  return { a: cut(a, names[1]), b: cut(b, names[0]), listed: { onlyBefore: names[0].filter((n) => !names[1].includes(n)), onlyAfter: names[1].filter((n) => !names[0].includes(n)) } };
}
// The collections whose token changed since `last`, which keeps every token seen. A name the reference lists for the first time was not
// written: its cache holds more now. It is named (`appeared`); one that comes back with another token has moved.
function movedSince(last, now, cachedList) {
  const appeared = cachedList ? Object.keys(now).filter((k) => !(k in last)).sort() : [];
  const gone = cachedList ? [] : Object.keys(last).filter((k) => !(k in now));
  const moved = [...Object.keys(now).filter((k) => last[k] !== now[k] && !appeared.includes(k)), ...gone].sort();
  return { moved, appeared, last: cachedList ? { ...last, ...now } : now };
}
function finalGate(a, b, minSlot, cachedList = false) {
  const rows = [];
  for (const slot of Object.keys(b)) {
    if (a[slot]?.sha === b[slot].sha) { rows.push({ slot, same: true }); continue; }
    const d = diffPaths(a[slot]?.body, b[slot].body, 600);
    const read = a[slot] !== undefined && cachedList ? commonCollections(slot, a[slot].body, b[slot].body, minSlot) : { a: a[slot]?.body, b: b[slot].body };
    const expected = a[slot] !== undefined && JSON.stringify(maskHashes(slot, read.a, minSlot)) === JSON.stringify(maskHashes(slot, read.b, minSlot));
    rows.push({ slot, same: false, expected, listed: read.listed, differences: d.n, collapsed: collapsePaths(d.paths).slice(0, 24), first: d.paths.slice(0, 6) });
  }
  return rows;
}
// `--self-check` runs here, before any target check or output directory (WP-064 stage 4 part C; stage 5 part D: the order)
if (SELF_CHECK) {
  const minSlot = viewToolReads(corpusRequests()).list.find((x) => x.name === 'FindMinimalMetadata').slot;
  // the two fixtures of the review (F10-3) and a control: a reordered objectMetadataItems with a hash change, a duplicated view row
  // with a hash change - neither is "expected"; only the hash change alone is
  const doc = (objects, views, hashes) => ({ sha: JSON.stringify([objects, views, hashes]), body: { data: { minimalMetadata: { objectMetadataItems: objects, views, collectionHashes: hashes.map(([c, h]) => ({ collectionName: c, hash: h })) } } } });
  const o = [{ id: 'o1', nameSingular: 'person' }, { id: 'o2', nameSingular: 'company' }];
  const v = [{ id: 'v1', type: 'TABLE' }, { id: 'v2', type: 'KANBAN' }];
  const before = doc(o, v, [['view', 'h1'], ['viewField', 'h2']]);
  const cases = [
    ['only the hash tokens moved', doc(o, v, [['view', 'h9'], ['viewField', 'h2']]), true],
    ['objectMetadataItems reordered, a hash changed', doc([o[1], o[0]], v, [['view', 'h9'], ['viewField', 'h2']]), false],
    ['a view row duplicated, a hash changed', doc(o, [...v, v[1]], [['view', 'h9'], ['viewField', 'h2']]), false],
    ['a collection renamed, its hash changed', doc(o, v, [['viewX', 'h9'], ['viewField', 'h2']]), false],
    ['a collection more, not the reference', doc(o, v, [['view', 'h1'], ['viewField', 'h2'], ['webhook', 'h3']]), false],
    ['a collection more and another order at the reference', doc(o, v, [['webhook', 'h3'], ['viewField', 'h2'], ['view', 'h9']]), true, true],
    ['a collection twice at the reference', doc(o, v, [['view', 'h1'], ['view', 'h1'], ['viewField', 'h2']]), false, true],
    ['a view row duplicated at the reference', doc(o, [...v, v[1]], [['view', 'h9'], ['viewField', 'h2'], ['webhook', 'h3']]), false, true],
  ];
  let wrong = 0;
  for (const [what, after, want, cachedList] of cases) {
    const [r] = finalGate({ [minSlot]: before }, { [minSlot]: after }, minSlot, cachedList);
    const ok = r.expected === want;
    if (!ok) wrong += 1;
    console.log(`${ok ? 'ok   ' : 'WRONG'} ${what}: expected=${r.expected}`);
  }
  for (const [what, last, now, cachedList, want] of [
    ['a name the reference lists for the first time', { view: 'h1' }, { view: 'h2', webhook: 'h3' }, true, 'view'],
    ['the same on our side', { view: 'h1' }, { view: 'h2', webhook: 'h3' }, false, 'view,webhook'],
    ['a name the reference stops listing', { view: 'h1', webhook: 'h3' }, { view: 'h1' }, true, ''],
    ['the same on our side', { view: 'h1', webhook: 'h3' }, { view: 'h1' }, false, 'webhook'],
    ['a name the reference lists again with another token', movedSince({ view: 'h1', webhook: 'h3' }, { view: 'h1' }, true).last, { view: 'h1', webhook: 'h4' }, true, 'webhook'],
  ]) {
    const got = movedSince(last, now, cachedList).moved.join();
    if (got !== want) wrong += 1;
    console.log(`${got === want ? 'ok   ' : 'WRONG'} moved, ${what}: [${got}]`);
  }
  process.exit(wrong ? 1 : 0);
}
// the libraries with target guards of their own are loaded only after the self-check (WP-064 stage 6, part C)
const L = await import('./perm-lib.mjs');
const OURS = new URL(opt('ours', 'http://127.0.0.1:3480'));
const OURS_HOST = OURS.host;
const OURS_ORIGIN = `http://${OURS_HOST}`;
const CONTROL = L.LOCAL_TARGET; // both sides ours: a control run of the comparison
const OUT = path.resolve(opt('out', path.join(os.tmpdir(), 'wp064b-live-twin')));
const RUN = opt('run', Date.now().toString(36).slice(-5));
const PREFIX = 'eck-wp064b-';
const MARK = `${PREFIX}${RUN}`;
const LEDGER = path.resolve(opt('ledger', path.join(OUT, 'ledger.jsonl')));
L.setPerMinute(Number(opt('per-minute', '45')));
if (!CONTROL && (L.LOCAL_TARGET || String(OURS.port) === String(L.REFERENCE.port))) throw new Error(`the reference is ${REFERENCE_URL} (ECK_REFERENCE), not our gateway`);
if (CONTROL && String(OURS.port) === String(L.REFERENCE.port)) throw new Error('control run: the two sides must be two gateways');
fs.mkdirSync(OUT, { recursive: true });

const reqs = corpusRequests();
const FR = corpusFragments(reqs);
const D = buildDocs(FR);
const READS = viewToolReads(reqs);
const MINMETA = READS.list.find((x) => x.name === 'FindMinimalMetadata');
const readSets = (rd) => (rd.slot === MINMETA.slot ? setOfMinimal : rd.slot === ALLVIEWS.slot ? setOfAllViews : null);
const ALLVIEWS = viewsRead(READS.list);
const SUBSCRIPTION = JSON.parse(fs.readFileSync(path.join(CONTRACT_DIR, 'view-writes', 'events', 'V.stream.admin.json'), 'utf8')).subscription;

// ---- the two sides ------------------------------------------------------------------------------------------------------------------
const oursOnce = (method, route, headers, payload) => new Promise((resolve, reject) => {
  const req = http.request({ host: OURS.hostname, port: OURS.port, path: route, method, agent: false, timeout: 90000,
    headers: payload === undefined ? headers : { ...headers, 'content-length': Buffer.byteLength(payload) } }, (res) => {
    const chunks = [];
    res.on('data', (c) => chunks.push(c));
    res.on('end', () => {
      const text = Buffer.concat(chunks).toString('utf8');
      let body;
      try { body = text === '' ? null : JSON.parse(text); } catch { body = { notJson: text.slice(0, 600) }; }
      resolve({ status: res.statusCode, headers: res.headers, body });
    });
  });
  req.on('timeout', () => req.destroy(new Error('timeout')));
  req.on('error', reject);
  req.end(payload);
});
const oursCall = async ({ method = 'POST', route, token, body, headers = {} }) => {
  const hdrs = { host: OURS_HOST, origin: OURS_ORIGIN, accept: 'application/json', 'x-locale': 'en', ...(body !== undefined ? { 'content-type': 'application/json' } : {}), ...(token ? { authorization: `Bearer ${token}` } : {}), ...headers };
  const r = await oursOnce(method, route, hdrs, body === undefined ? undefined : JSON.stringify(body));
  return r;
};
const oursGql = (token, query, variables, { route = '/metadata', operationName } = {}) => oursCall({ route, token, body: { query, variables: variables ?? {}, ...(operationName ? { operationName } : {}) } });
let oursFailedSignIns = 0;
const oursSignIn = async (email, password = DEMO_PASSWORD) => {
  const a = await oursGql(null, `mutation { getLoginTokenFromCredentials(email: ${JSON.stringify(email)}, password: ${JSON.stringify(password)}, origin: ${JSON.stringify(OURS_ORIGIN)}) { loginToken { token } } }`, {});
  const lt = a.body?.data?.getLoginTokenFromCredentials?.loginToken?.token;
  if (!lt) { oursFailedSignIns += 1; return { error: `${a.body?.errors?.[0]?.extensions?.code ?? a.status}: ${String(a.body?.errors?.[0]?.message ?? '').slice(0, 160)}` }; }
  const b = await oursCall({ route: '/metadata', headers: { 'x-twenty-session-cookie': '1' }, body: { query: `mutation { getAuthTokensFromLoginToken(loginToken: ${JSON.stringify(lt)}, origin: ${JSON.stringify(OURS_ORIGIN)}) { tokens { accessOrWorkspaceAgnosticToken { token } } } }`, variables: {} } });
  const token = b.body?.data?.getAuthTokensFromLoginToken?.tokens?.accessOrWorkspaceAgnosticToken?.token;
  const cookie = (b.headers['set-cookie'] ?? []).map((l) => l.split(';')[0]).filter((c) => new RegExp('^(__Host-)?twenty-session' + '=').test(c)).join('; ');
  if (!token || !cookie) return { error: `${b.body?.errors?.[0]?.extensions?.code ?? b.status}: exchange failed` };
  L.registerSecret(token); L.registerSecret(cookie.split('=').slice(1).join('='));
  return { token, cookie };
};
const oursSignOut = async (s) => (await oursCall({ route: '/metadata', headers: { cookie: s.cookie, 'x-twenty-session-cookie': '1' }, body: { query: 'mutation SignOut($refreshToken: String) { signOut(refreshToken: $refreshToken) }', variables: {} } })).body?.data?.signOut === true;

const SIDES = {
  ref: { name: 'ref', gql: (t, q, v, o) => L.gql(t, q, v, o), signIn: (e) => L.signIn(e), signOut: (s) => L.signOut(s), host: L.HOST, origin: L.ORIGIN, target: L.REFERENCE, paced: !CONTROL, sess: {} },
  ours: { name: 'ours', gql: (t, q, v, o) => oursGql(t, q, v, o), signIn: (e) => oursSignIn(e), signOut: (s) => oursSignOut(s), host: OURS_HOST, origin: OURS_ORIGIN, target: OURS, paced: false, sess: {} },
};
const SIDE_LIST = [SIDES.ref, SIDES.ours];
const secretList = [];
const registerSecret = (s) => { L.registerSecret(s); if (typeof s === 'string' && s.length >= 8) secretList.push(s); };
const tok = (side, who) => { const s = side.sess[who]; if (!s) throw new Error(`no session ${who} on ${side.name}`); return s.token; };
const openSessions = async () => {
  for (const side of SIDE_LIST) {
    for (const who of ['admin', 'admin2']) {
      const s = await side.signIn(L.CALLERS.admin.email);
      if (!s.token) throw new Error(`sign-in of ${who} on ${side.name} failed: ${s.error}`);
      registerSecret(s.token); registerSecret(s.cookie);
      side.sess[who] = s;
    }
    const k = L.keyOf(side === SIDES.ref ? KEY_FILE : OURS_KEY_FILE);
    registerSecret(k);
    side.sess.key = { token: k };
  }
};
const closeSessions = async () => {
  for (const side of SIDE_LIST) for (const [w, s] of Object.entries(side.sess)) if (s.cookie) { try { await side.signOut(s); } catch (e) { console.error(`sign-out of ${w} on ${side.name} failed: ${e.message}`); } delete side.sess[w]; }
};

// ---- the guard: the reference is written only with what this tool made -------------------------------------------------------------------------
const mineViews = new Set(); const owner = new Map(); const allowed = new Set(); const clientMade = new Set(); // allowed: ids a request may name; clientMade: the ids both sides were given
const ID_KEYS = new Set(['id', 'viewId', 'viewFilterGroupId', 'parentViewFilterGroupId', 'viewFieldGroupId', 'widgetId']);
const fresh = () => { const id = uuid(); allowed.add(id); clientMade.add(id); return id; };
const newViewId = (who) => { const id = fresh(); mineViews.add(id); owner.set(id, who); fs.appendFileSync(LEDGER, `${JSON.stringify({ run: RUN, id, who })}\n`); return id; };
const guard = (where, v) => {
  const walk = (x, key) => {
    if (Array.isArray(x)) { x.forEach((e) => walk(e, key)); return; }
    if (x && typeof x === 'object') { for (const [k, e] of Object.entries(x)) walk(e, k); return; }
    if (typeof x === 'string' && ID_KEYS.has(key) && !allowed.has(x)) throw new Error(`${where}: ${key}=${x} is not an id this tool made`);
  };
  walk(v, '');
  const viewIdOf = (x) => (x && typeof x === 'object' ? [x.viewId, ...Object.values(x).filter((e) => e && typeof e === 'object').flatMap(viewIdOf)] : []);
  for (const vid of viewIdOf(v).filter(Boolean)) if (!mineViews.has(vid)) throw new Error(`${where}: viewId ${vid} is not a view of this tool`);
};
const harvest = (body) => {
  const walk = (x) => {
    if (Array.isArray(x)) { x.forEach(walk); return; }
    if (!x || typeof x !== 'object') return;
    if (typeof x.id === 'string' && (mineViews.has(x.id) || mineViews.has(x.viewId))) allowed.add(x.id);
    Object.values(x).forEach(walk);
  };
  walk(body?.data);
};

// ---- the comparison: reference (exp) against ours (mine) ----------------------------------------------------------------------------------------
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const UUIDS = /[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g;
const isTime = (s) => typeof s === 'string' && /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d/.test(s);
const bound = new Map(); const boundBack = new Map();
const bind = (exp, mine) => {
  const a = bound.get(exp); const b = boundBack.get(mine);
  if (a === undefined && b === undefined) { bound.set(exp, mine); boundBack.set(mine, exp); return true; }
  return a === mine && b === exp;
};
const subst = (value) => (bound.size ? JSON.parse(JSON.stringify(value).replace(UUIDS, (u) => bound.get(u) ?? u)) : value);
// the set-compared paths (see the header): a function path -> the name of the list, or null
const CHILD_LISTS = 'viewFields|viewFieldGroups|viewFilters|viewFilterGroups|viewSorts|viewGroups';
const SET_LIST = new RegExp(String.raw`^/data/\w+/(${CHILD_LISTS})$`);
const SET_ALL_VIEWS = new RegExp(String.raw`^/data/getViews\[\d+\]/(${CHILD_LISTS})$`);
const setOfAnswer = (p) => { const m = SET_LIST.exec(p); return m ? `answer: ${m[1]}` : null; };
const setOfMinimal = (p) => (p === '/data/minimalMetadata/views' ? 'FindMinimalMetadata.views' : null);
const setOfAllViews = (p) => { const m = SET_ALL_VIEWS.exec(p); return m ? `FindAllViews: ${m[1]}` : null; };
const FRAME = /^\[\d+\]$/; // a frame of the second session: the list of its events
const FRAME_SET = Symbol('frame');
const setOfFrames = (p) => (FRAME.test(p) ? FRAME_SET : null);
// a start-up read: null, or where the two sides differ. `collectionHashes` is compared by shape (state-by-design.mjs); what moved in it is compared
// per write by `checkHashes`. A read that already differs before the first write says nothing about the writes: it is named and left out,
// unless it is one of the two reads of the views.
const startDrift = new Map(); // slot -> why
// `--aside <view id>`: a standard view whose position was changed is listed by the reference at its old place (the change is an override);
// put last on both sides, it does not hide what else may differ in the list
const ASIDE = opt('aside', '');
const aside = (body) => {
  const views = ASIDE && body?.data?.getViews;
  if (!Array.isArray(views)) return body;
  return { ...body, data: { ...body.data, getViews: [...views.filter((v) => v.id !== ASIDE), ...views.filter((v) => v.id === ASIDE)] } };
};
const cmpRead = (rd, a, b) => {
  const [x, y] = [a, b].map((body) => withCollectionHashesByDesign(aside(body)));
  const shape = [...x.problems, ...y.problems][0];
  return shape ?? cmp(x.json, y.json, '', readSets(rd));
};
const setCompared = {}; // name -> { lists, rows }
/** The rows of two lists compared as a SET by id (each row as text): `idOf(row)` is a row's id; a row is paired with the row of the other side that has
 *  its id, or whose id it is bound to; the rows the server made on both sides, which no id pairs, are paired in order; a row on one side only is a
 *  difference. Counted under `label`. */
const cmpSet = (exp, mine, p, label, idOf) => {
  setCompared[label] ??= { lists: 0, rows: 0 };
  setCompared[label].lists += 1; setCompared[label].rows += exp.length;
  if (new Set(exp.map(idOf)).size !== exp.length || new Set(mine.map(idOf)).size !== mine.length) return `${p}: an id twice in a list`;
  const free = [...mine]; const rest = [];
  for (const e of exp) {
    const at = free.findIndex((m) => idOf(m) === idOf(e) || bound.get(idOf(e)) === idOf(m) || boundBack.get(idOf(m)) === idOf(e));
    if (at < 0) { rest.push(e); continue; }
    const [m] = free.splice(at, 1);
    const d = cmp(e, m, `${p}[${idOf(e).slice(0, 8)}]`); if (d) return d;
  }
  // the rows the server made on both sides, which no id pairs, in order; a row that is only on one side is a difference
  for (const e of rest) {
    const at = free.findIndex((m) => !clientMade.has(idOf(e)) && !clientMade.has(idOf(m)));
    if (at < 0) return `${p}: the row ${idOf(e)} is not in ours`;
    const [m] = free.splice(at, 1);
    const d = cmp(e, m, `${p}[made ${idOf(e).slice(0, 8)}]`); if (d) return d;
  }
  return free.length ? `${p}: the row ${idOf(free[0])} is only ours` : null;
};
/** The events of one frame in order, except a run of two or more consecutive DELETED events of one metadata kind (one cascade): a set by `recordId`.
 *  The run must be the same length, at the same place, of the same kind, on both sides. */
const cmpFrame = (exp, mine, p) => {
  const cascadeAt = (list, i) => {
    const e = list[i];
    if (!e || e.type !== 'DELETED' || typeof e.recordId !== 'string') return 0;
    let n = 1; while (list[i + n] && list[i + n].type === 'DELETED' && list[i + n].metadataName === e.metadataName && typeof list[i + n].recordId === 'string') n += 1;
    return n;
  };
  for (let i = 0; i < exp.length; ) {
    const n = cascadeAt(exp, i);
    if (n >= 2) {
      const m = cascadeAt(mine, i);
      if (m !== n || mine[i].metadataName !== exp[i].metadataName) return `${p}[${i}]: a cascade of ${n} DELETED ${exp[i].metadataName} events at the reference, ${m} ours`;
      const d = cmpSet(exp.slice(i, i + n), mine.slice(i, i + n), `${p}[${i}..${i + n - 1}]`, `frame events: DELETED ${exp[i].metadataName}`, (x) => x.recordId);
      if (d) return d;
      i += n;
    } else { const d = cmp(exp[i], mine[i], `${p}[${i}]`); if (d) return d; i += 1; }
  }
  return null;
};
/** null when equal under the masks, else the first path that differs. Lists are compared in order, except the set-compared paths `setOf` names;
 *  objects key for key, key order included. */
const cmp = (exp, mine, p = '', setOf = null) => {
  if (Array.isArray(exp) || Array.isArray(mine)) {
    if (!Array.isArray(exp) || !Array.isArray(mine)) return `${p}: ${typeof exp} against ${typeof mine}`;
    if (exp.length !== mine.length) return `${p}: ${exp.length} items at the reference, ${mine.length} ours`;
    const label = setOf ? setOf(p) : null;
    if (label === FRAME_SET) return cmpFrame(exp, mine, p);
    const keyed = (v) => v && typeof v === 'object' && !Array.isArray(v) && typeof v.id === 'string';
    if (label && exp.every(keyed) && mine.every(keyed)) return cmpSet(exp, mine, p, label, (x) => x.id);
    for (let i = 0; i < exp.length; i++) { const d = cmp(exp[i], mine[i], `${p}[${i}]`, setOf); if (d) return d; }
    return null;
  }
  if (exp && typeof exp === 'object') {
    if (!mine || typeof mine !== 'object') return `${p}: an object at the reference, ${JSON.stringify(mine)} ours`;
    const ke = Object.keys(exp); const km = Object.keys(mine);
    for (const k of ke) if (!(k in mine)) return `${p}/${k}: missing in ours`;
    for (const k of km) if (!(k in exp)) return `${p}/${k}: not at the reference`;
    for (const k of ke) { const d = cmp(exp[k], mine[k], `${p}/${k}`, setOf); if (d) return d; }
    if (ke.join('\n') !== km.join('\n')) return `${p}: the keys are the same in another order (reference ${ke.slice(0, 6).join(',')}.. ours ${km.slice(0, 6).join(',')}..)`;
    return null;
  }
  if (typeof exp === 'string' && typeof mine === 'string') {
    if (exp === mine) return null;
    if (isTime(exp) && isTime(mine)) return null;
    if (UUID.test(exp) && UUID.test(mine) && !clientMade.has(exp) && bind(exp, mine)) return null;
    return `${p}: reference ${JSON.stringify(exp).slice(0, 120)}, ours ${JSON.stringify(mine).slice(0, 120)}`;
  }
  if (exp === mine) return null;
  return `${p}: reference ${JSON.stringify(exp)}, ours ${JSON.stringify(mine)}`;
};


/** For the views of this run: the nested lists whose order differs between the two sides (ids shortened, ours mapped back to the reference's ids), with the positions in the reference's order. */
const listsDiff = (refBody, oursBody) => {
  const out = [];
  const byId = (b) => new Map((b?.data?.getViews ?? []).map((v) => [v.id, v]));
  const rv = byId(refBody); const ov = byId(oursBody);
  for (const id of mineViews) {
    const a = rv.get(id); const b = ov.get(id);
    if (!a || !b) continue;
    for (const k of ['viewFields', 'viewGroups', 'viewFilters', 'viewFilterGroups', 'viewSorts']) {
      const ra = (a[k] ?? []).map((x) => x.id);
      const oa = (b[k] ?? []).map((x) => boundBack.get(x.id) ?? x.id);
      if (JSON.stringify(ra) !== JSON.stringify(oa)) out.push({ view: id.slice(0, 8), list: k, ref: ra.map((x) => x.slice(0, 4)).join(' '), ours: oa.map((x) => x.slice(0, 4)).join(' '), refPositions: (a[k] ?? []).map((x) => x.position).join(' ') });
    }
  }
  return out;
};

// ---- tallies ------------------------------------------------------------------------------------------------------------------------------------
const mk = () => ({ steps: 0, answers: { equal: 0, byName: 0, notCompared: 0, different: 0 }, hashes: { compared: 0, equal: 0, different: 0 }, reads: { compared: 0, equal: 0, different: 0, notCompared: 0 }, frames: { compared: 0, equal: 0, different: 0, notCompared: 0, events: 0 }, full: { compared: 0, equal: 0, different: 0, notCompared: 0 } });
const chains = {};
const chainOf = (name) => (chains[name] ??= mk());
const notCompared = [];
const differences = [];
const notCoveredWhy = new Map();
const nc = (where, id, why) => { notCompared.push({ where, case: id, why }); notCoveredWhy.set(why, (notCoveredWhy.get(why) ?? 0) + 1); };

// ---- the reads of the state --------------------------------------------------------------------------------------------------------------------------
const slotsOf = async (side, who, reads = READS.list) => {
  const slots = {};
  for (const rd of reads) {
    const r = await side.gql(tok(side, who), rd.query, rd.variables, { route: '/metadata', operationName: rd.name });
    slots[rd.slot] = { status: r.status, body: r.body, sha: sha(r.body) };
  }
  return slots;
};
const hashesOf = (body) => Object.fromEntries((body?.data?.minimalMetadata?.collectionHashes ?? []).map((h) => [h.collectionName, h.hash]));
const compareSnapshots = (a, b, cachedList) => finalGate(a, b, MINMETA.slot, cachedList);
const lastHashes = { ref: {}, ours: {} };
const last = { ref: null, ours: null };

// ---- the streams of the second session ---------------------------------------------------------------------------------------------------------------
const openStream = async (side) => {
  if (side.paced) await L.paceOnce();
  const streamId = uuid();
  const frames = [];
  const payload = JSON.stringify({ operationName: 'OnEventSubscription', query: SUBSCRIPTION, variables: { eventStreamId: streamId } });
  const st = { frames, status: null, closed: false };
  let buf = '';
  st.req = http.request({ host: side.target.hostname, port: side.target.port, path: '/metadata', method: 'POST', agent: false,
    headers: { host: side.host, origin: side.origin, accept: 'text/event-stream', 'content-type': 'application/json', authorization: `Bearer ${tok(side, 'admin2')}`, 'content-length': Buffer.byteLength(payload) } }, (res) => {
    st.status = res.statusCode;
    res.setEncoding('utf8');
    res.on('data', (chunk) => {
      buf += chunk;
      let at;
      while ((at = buf.indexOf('\n\n')) >= 0) {
        const block = buf.slice(0, at); buf = buf.slice(at + 2);
        const data = block.split('\n').find((l) => l.startsWith('data: '));
        if (block.includes('event: next') && data) { try { frames.push(JSON.parse(data.slice(6).replace(streamId, '<eventStreamId>'))); } catch { /* a partial frame is never compared */ } }
      }
    });
    res.on('end', () => { st.closed = true; });
  });
  st.req.on('error', () => { st.closed = true; });
  st.req.end(payload);
  st.close = () => { try { st.req.destroy(); } catch { /* closed */ } };
  return st;
};
const streams = {};
const eventsOf = (s, from) => s.frames.slice(from).map((f) => f.data?.onEventSubscription?.metadataEvents ?? []).filter((e) => e.length);
const settle = async (marks) => {
  await sleep(900);
  let lastN = -1;
  for (let i = 0; i < 14; i++) {
    const n = streams.ref.frames.length + streams.ours.frames.length;
    if (n === lastN && i > 1) break;
    lastN = n; await sleep(450);
  }
  return { ref: eventsOf(streams.ref, marks.ref), ours: eventsOf(streams.ours, marks.ours) };
};

// ---- one gesture on both sides ------------------------------------------------------------------------------------------------------------------------
let window_ = null; // a reason this chain's state differs from here on (a write ours refused by name): reads and frames are not compared
const errLine = (r) => { const e = r?.body?.errors?.[0]; return e ? `${e.extensions?.code ?? '?'}: ${String(e.message).slice(0, 90)}` : 'ok'; };
const rootOf = (r) => { const d = r.body?.data; return d && typeof d === 'object' ? Object.values(d)[0] : undefined; };
let curChain = 'table';
const ALL_STEPS = [];

/**
 * Sends one document to the reference and to ours (the reference first), compares the answers, then (when anything was written)
 * the hashes that moved, FindMinimalMetadata and FindAllViews, and the frames of the second session. With `full` the 19 start-up reads.
 * Resolves the reference's { r, data, err }.
 */
const dual = async (id, title, docName, given, { full = false, read = false } = {}) => {
  const doc = D[docName];
  if (!doc) throw new Error(`no document ${docName}`);
  const variables = forRelease(given);
  guard(id, variables);
  const c = chainOf(curChain);
  c.steps += 1;
  const marks = { ref: streams.ref.frames.length, ours: streams.ours.frames.length };
  const r = await SIDES.ref.gql(tok(SIDES.ref, 'admin'), doc.query, variables, { route: '/metadata', operationName: docName });
  harvest(r.body);
  const o = await SIDES.ours.gql(tok(SIDES.ours, 'admin'), doc.query, subst(variables), { route: '/metadata', operationName: docName });
  const step = { id, chain: curChain, op: docName, ref: errLine(r), ours: errLine(o) };
  console.log(`  ${id}: reference ${step.ref}; ours ${step.ours}`);
  // 1. the answers
  if (o.body?.errors?.[0]?.extensions?.code === 'eck_unsupported') {
    c.answers.byName += 1; step.answers = 'by name';
    window_ = `${id}: ${String(o.body.errors[0].message).slice(0, 100)}`;
    nc('state', id, `a write ours refused by name (${String(o.body.errors[0].message).replace(UUIDS, '<id>').slice(0, 80)}); the reference accepted it, so the two states differ from here on`);
  } else {
    const d = r.status === o.status ? cmp(r.body, o.body, '', /^\s*mutation\b/.test(doc.query) ? setOfAnswer : null) : `HTTP ${r.status} at the reference, ${o.status} ours`;
    if (!d) { c.answers.equal += 1; step.answers = 'equal'; } else if (window_) { c.answers.notCompared += 1; step.answers = 'not compared'; nc('answer', id, 'the state differs after a write ours refused by name'); } else { c.answers.different += 1; step.answers = 'different'; differences.push({ chain: curChain, case: id, what: 'answer', why: d, ref: JSON.stringify(r.body).slice(0, 300), ours: JSON.stringify(o.body).slice(0, 300) }); }
  }
  const wrote = !r.body?.errors && !o.body?.errors;
  if (read) { ALL_STEPS.push(step); return { r, data: rootOf(r), err: r.body?.errors?.[0] ?? null }; }
  // 2. the frames of the second session
  const got = await settle(marks);
  if (window_) { c.frames.notCompared += 1; nc('frames', id, 'the state differs after a write ours refused by name'); step.frames = 'not compared'; } else {
    c.frames.compared += 1; c.frames.events += got.ref.reduce((n, f) => n + f.length, 0);
    const d = cmp(got.ref, got.ours, '', setOfFrames);
    if (!d) { c.frames.equal += 1; step.frames = `equal (${got.ref.length} frames, ${got.ref.reduce((n, f) => n + f.length, 0)} events)`; } else { c.frames.different += 1; step.frames = 'different'; differences.push({ chain: curChain, case: id, what: 'frames', why: d, ref: JSON.stringify(got.ref).slice(0, 400), ours: JSON.stringify(got.ours).slice(0, 400) }); }
  }
  // 3. the state after
  if (wrote || full) {
    if (full) {
      const sr = await slotsOf(SIDES.ref, 'admin'); const so = await slotsOf(SIDES.ours, 'admin');
      const mr = movedOn('ref', sr, step); const mo = movedOn('ours', so, step);
      checkHashes(c, id, step, mr, mo);
      if (window_) { c.full.notCompared += 1; nc('19 reads', id, 'the state differs after a write ours refused by name'); } else {
        const bad = [];
        for (const rd of READS.list.filter((x) => !startDrift.has(x.slot))) { const d = cmpRead(rd, sr[rd.slot].body, so[rd.slot].body); if (d) bad.push({ slot: rd.slot, why: d }); }
        c.full.compared += 1;
        if (bad.length) step.lists = listsDiff(sr[ALLVIEWS.slot].body, so[ALLVIEWS.slot].body);
        if (!bad.length) { c.full.equal += 1; step.full = 'equal'; } else { c.full.different += 1; step.full = `different: ${bad.map((b) => b.slot).join(', ')}`; differences.push({ chain: curChain, case: id, what: '19 reads', why: bad.map((b) => `${b.slot} ${b.why}`).slice(0, 4).join(' | ') }); }
        c.reads.compared += 1; c.reads[bad.some((b) => b.slot === MINMETA.slot || b.slot === ALLVIEWS.slot) ? 'different' : 'equal'] += 1;
      }
      last.ref = sr; last.ours = so;
    } else {
      const rd = [MINMETA, ALLVIEWS];
      const sr = await slotsOf(SIDES.ref, 'admin', rd); const so = await slotsOf(SIDES.ours, 'admin', rd);
      const mr = movedOn('ref', sr, step); const mo = movedOn('ours', so, step);
      checkHashes(c, id, step, mr, mo);
      if (window_) { c.reads.notCompared += 1; nc('FindAllViews / FindMinimalMetadata', id, 'the state differs after a write ours refused by name'); step.reads = 'not compared'; } else {
        const bad = [];
        for (const x of rd) { const d = cmpRead(x, sr[x.slot].body, so[x.slot].body); if (d) bad.push({ slot: x.slot, why: d }); }
        c.reads.compared += 1;
        if (bad.length) step.lists = listsDiff(sr[ALLVIEWS.slot].body, so[ALLVIEWS.slot].body);
        if (!bad.length) { c.reads.equal += 1; step.reads = 'equal'; } else { c.reads.different += 1; step.reads = `different: ${bad.map((b) => b.slot).join(', ')}`; differences.push({ chain: curChain, case: id, what: 'reads', why: bad.map((b) => `${b.slot} ${b.why}`).join(' | ') }); }
      }
    }
  }
  ALL_STEPS.push(step);
  return { r, data: rootOf(r), err: r.body?.errors?.[0] ?? null };
};
const movedOn = (side, s, step) => {
  const { moved, appeared, last: seen } = movedSince(lastHashes[side], hashesOf(s[MINMETA.slot].body), side === 'ref');
  lastHashes[side] = seen;
  if (appeared.length) step.hashesAppeared = appeared;
  return moved;
};
const checkHashes = (c, id, step, mr, mo) => {
  if (window_) { step.hashes = 'not compared'; nc('hashes', id, 'the state differs after a write ours refused by name'); return; }
  c.hashes.compared += 1;
  if (JSON.stringify(mr) === JSON.stringify(mo)) { c.hashes.equal += 1; step.hashes = `equal [${mr.join(',')}]`; } else { c.hashes.different += 1; step.hashes = 'different'; differences.push({ chain: curChain, case: id, what: 'hashes moved', why: `reference [${mr.join(',')}], ours [${mo.join(',')}]` }); }
};

// ---- the run: before, clean-up, after ----------------------------------------------------------------------------------------------------------------------
const proof = { ref: {}, ours: {} };
const runStart = async () => {
  for (const side of SIDE_LIST) {
    const key = await slotsOf(side, 'key');
    const admin = await slotsOf(side, 'admin');
    proof[side.name].before = { key, admin };
  }
  last.ref = proof.ref.before.admin; last.ours = proof.ours.before.admin;
  lastHashes.ref = hashesOf(last.ref[MINMETA.slot].body); lastHashes.ours = hashesOf(last.ours[MINMETA.slot].body);
  // the control of the whole comparison: the 19 reads before any write, reference against ours
  const bad = [];
  for (const rd of READS.list) for (const who of ['key', 'admin']) { const d = cmpRead(rd, proof.ref.before[who][rd.slot].body, proof.ours.before[who][rd.slot].body); if (d) bad.push({ slot: rd.slot, who, why: d }); }
  for (const b of bad) if (b.slot !== MINMETA.slot && b.slot !== ALLVIEWS.slot) { startDrift.set(b.slot, b.why); nc('19 reads', b.slot, `differs before the first write (${b.who}): ${b.why.slice(0, 160)}`); }
  proof.baseline = { compared: READS.list.length * 2, different: bad.length, first: bad.slice(0, 6) };
  console.log(`baseline: the 19 start-up reads as key and as admin, reference against ours: ${bad.length} different of ${READS.list.length * 2}`);
  for (const b of bad.slice(0, 6)) console.log(`  ${b.who} ${b.slot}: ${b.why}`);
};
const runEnd = async (leftover) => {
  for (const side of SIDE_LIST) {
    const key = await slotsOf(side, 'key');
    const admin = await slotsOf(side, 'admin');
    const rowsKey = compareSnapshots(proof[side.name].before.key, key, side.name === 'ref' && !CONTROL);
    const rowsAdmin = compareSnapshots(proof[side.name].before.admin, admin, side.name === 'ref' && !CONTROL);
    proof[side.name].after = { leftoverViews: leftover[side.name], keyReads: rowsKey, adminReads: rowsAdmin };
    const same = (rows) => rows.filter((x) => x.same).length;
    console.log(`state ${side.name}: key ${same(rowsKey)}/${rowsKey.length} reads equal, admin ${same(rowsAdmin)}/${rowsAdmin.length}`);
    for (const row of [...rowsKey.map((x) => ({ ...x, who: 'key' })), ...rowsAdmin.map((x) => ({ ...x, who: 'admin' }))].filter((x) => !x.same)) console.log(`  DIFFERS (${row.who}) ${row.slot}: ${row.differences} paths: ${row.collapsed.slice(0, 5).join('; ')}`);
  }
};

// ---- clean-up ------------------------------------------------------------------------------------------------------------------------------------------------
const listViews = async (side, who) => { const r = await side.gql(tok(side, who), D.GetViewList.query, {}, { route: '/metadata', operationName: 'GetViewList' }); return r.body?.data?.getViews ?? null; };
// what keeps the run's final proof from being whole (WP-064 stage 3, part J): each is a line of the report and a non-zero exit
const proofProblems = [];
const destroyAll = async (side) => {
  const attempts = [];
  const ids = new Set(mineViews);
  for (const who of ['admin', 'key']) {
    if (!side.sess[who]) { proofProblems.push(`${side.name}: clean-up: no session of ${who} to list the views with`); continue; }
    const vs = await listViews(side, who);
    if (!vs) { proofProblems.push(`${side.name}: clean-up: the views could not be listed as ${who}`); continue; }
    for (const v of vs) if (String(v.name).startsWith(PREFIX)) { ids.add(v.id); mineViews.add(v.id); allowed.add(v.id); }
  }
  const idsOurSide = [...ids];
  for (const id of idsOurSide) {
    // on ours the ids of the views are the same (client-made)
    for (const who of ['admin', 'key']) {
      if (!side.sess[who]) continue;
      const r = await side.gql(tok(side, who), D.DestroyView.query, { id }, { route: '/metadata', operationName: 'DestroyView' });
      attempts.push({ id, who, ok: r.body?.data?.destroyView === true, error: r.body?.errors?.[0]?.message?.slice(0, 80) ?? null });
      if (r.body?.data?.destroyView === true) break;
    }
  }
  let left = 0; const leftIds = [];
  for (const who of ['admin', 'key']) {
    const vs = side.sess[who] ? await listViews(side, who) : null;
    if (!vs) { proofProblems.push(`${side.name}: after the clean-up the views could not be listed as ${who}`); continue; }
    for (const v of vs) if (String(v.name).startsWith(PREFIX)) { left += 1; leftIds.push({ id: v.id, who, deletedAt: v.deletedAt }); }
  }
  for (const id of idsOurSide) {
    const g = await side.gql(tok(side, 'admin'), D.GetView.query, { id }, { route: '/metadata', operationName: 'GetView' });
    if (g.body?.data?.getView) { left += 1; leftIds.push({ id, who: 'getView', deletedAt: g.body.data.getView.deletedAt }); }
  }
  fs.writeFileSync(path.join(OUT, `cleanup.${side.name}.json`), `${JSON.stringify({ run: RUN, views: idsOurSide.length, attempts, leftover: leftIds }, null, 2)}\n`);
  if (left) console.error(`  LEFT ON ${side.name}: ${JSON.stringify(leftIds)}`);
  return left;
};

// ---- the context ----------------------------------------------------------------------------------------------------------------------------------------------------
const X = { obj: {}, src: {} };
const discover = async () => {
  const q = 'query Objects { objects(paging:{first:1000}) { edges { node { id nameSingular fieldsList { id name type isActive isNullable isSystem options } } } } }';
  const a = await SIDES.ref.gql(tok(SIDES.ref, 'admin'), q, {}, { route: '/metadata', operationName: 'Objects' });
  const objs = a.body?.data?.objects?.edges?.map((e) => e.node) ?? [];
  for (const n of ['person', 'company', 'opportunity']) {
    const o = objs.find((x) => x.nameSingular === n);
    if (!o) throw new Error(`object ${n} not found`);
    X.obj[n] = { id: o.id, f: Object.fromEntries(o.fieldsList.map((f) => [f.name, f])) };
  }
  const v = await SIDES.ref.gql(tok(SIDES.ref, 'admin'), `query SourceViews { getViews { id name objectMetadataId type key ${OLD_VIEW_ROWS ? 'visibility' : 'isPrivate'} viewFields { fieldMetadataId position isVisible isCanonical size aggregateOperation viewFieldGroupId } } }`, {}, { route: '/metadata', operationName: 'SourceViews' });
  const views = v.body?.data?.getViews ?? [];
  const pick = (obj, pred) => views.find((w) => w.objectMetadataId === X.obj[obj].id && pred(w));
  X.src.person = pick('person', (w) => w.key === 'INDEX' && w.type === 'TABLE')?.viewFields ?? [];
  X.src.company = pick('company', (w) => w.key === 'INDEX' && w.type === 'TABLE')?.viewFields ?? [];
  X.src.opportunity = pick('opportunity', (w) => w.type === 'KANBAN')?.viewFields ?? [];
  X.src.opportunityTable = pick('opportunity', (w) => w.key === 'INDEX' && w.type === 'TABLE')?.viewFields ?? [];
  if (!X.src.person.length || !X.src.opportunity.length) throw new Error('source views to copy fields from not found');
};
const F = (obj, name) => X.obj[obj].f[name]?.id;
const arr = (x) => (Array.isArray(x) ? x : []);
const sortedFields = (fields) => [...fields].sort((a, b) => a.position - b.position);
let viewNo = 0;
const mkView = async (caseBase, { obj = 'person', type = 'TABLE', visibility = 'WORKSPACE', mainGroupBy, fields = true, tag = '', full = false } = {}) => {
  const id = newViewId('admin');
  viewNo += 1;
  const name = `${MARK}-${viewNo}${tag ? `-${tag}` : ''}`;
  const input = { id, name, icon: type === 'KANBAN' ? 'IconLayoutKanban' : 'IconTable', key: null, type, objectMetadataId: X.obj[obj].id, visibility, ...(mainGroupBy ? { mainGroupByFieldMetadataId: mainGroupBy } : {}) };
  const c = await dual(`${caseBase}.createView`, `createView ${type} on ${obj}`, 'CreateView', { input }, { full: full && !fields });
  const out = { id, view: c.data, fields: [] };
  if (c.err) return out;
  if (fields) {
    const src = type === 'KANBAN' ? X.src.opportunity : obj === 'opportunity' ? X.src.opportunityTable : X.src[obj] ?? [];
    const inputs = src.map((f) => ({ id: fresh(), fieldMetadataId: f.fieldMetadataId, position: f.position, isVisible: f.isVisible, isCanonical: f.isCanonical, size: f.size, aggregateOperation: f.aggregateOperation, viewFieldGroupId: f.viewFieldGroupId, viewId: id }));
    const m = await dual(`${caseBase}.createManyViewFields`, `createManyViewFields: the copy of the source view's ${inputs.length} fields`, 'CreateManyViewFields', { inputs }, { full });
    out.fields = arr(m.data);
  }
  return out;
};
const fieldUpdate = (f, patch) => ({ input: { id: f.id, update: { aggregateOperation: f.aggregateOperation ?? null, isVisible: f.isVisible, position: f.position, size: f.size, ...patch } } });
const upField = async (id, title, f, patch, opts) => { const x = await dual(id, title, 'UpdateViewField', fieldUpdate(f, patch), opts); if (x.data) Object.assign(f, x.data); return x; };
const midpointBefore = (sorted, target) => { const i = sorted.findIndex((f) => f.id === target.id); return i <= 0 ? target.position - 1 : target.position - (target.position - sorted[i - 1].position) / 2; };

// =====================================================================================================================================
// the plan: the `gestures` part of the observation tool, on both sides. Differences from the plan of the observation:
//  * the two concurrent pairs of the frontend (swap of two columns, two sorts added, two sorts destroyed) are sent one after the other
//    in the order the recording shows: which of two racing writes lands first is a race on the reference, not a rule;
//  * the two UNLISTED steps (a view turned UNLISTED and back) are not run: decision 2 refuses an UNLISTED view by name here, the
//    reference accepts it, and the two sides cannot be run in step from there (listed under "not compared").
// =====================================================================================================================================
const plan = async () => {
  await discover();
  // ---- table on person ---------------------------------------------------------------------------------------------------------------
  curChain = 'table';
  const T = await mkView('G.tbl', { obj: 'person', full: true });
  const visible = () => sortedFields(T.fields.filter((f) => f.isVisible));
  const f3 = visible()[2];
  if (f3) {
    await upField('G.field.hide', 'hide a column', f3, { isVisible: false }, { full: true });
    await upField('G.field.show', 'show the column again', f3, { isVisible: true });
  }
  const vs = visible();
  if (vs.length >= 5) {
    const moved = vs[4];
    const pos = midpointBefore(vs, vs[1]);
    await upField('G.field.move-drag', `move a column before the second one: position ${pos}`, moved, { position: pos });
    const [a, b] = [vs[2], vs[3]];
    const [pa, pb] = [a.position, b.position];
    const x1 = await dual('G.field.move-swap.1', 'swap two columns: first of two UpdateViewField', 'UpdateViewField', fieldUpdate(a, { position: pb }));
    const x2 = await dual('G.field.move-swap.2', 'swap two columns: second of two UpdateViewField', 'UpdateViewField', fieldUpdate(b, { position: pa }));
    if (x1.data) Object.assign(a, x1.data);
    if (x2.data) Object.assign(b, x2.data);
    await upField('G.field.resize', 'resize a column (size 250)', vs[3], { size: 250 });
    await upField('G.field.aggregate-set', "set a column's footer aggregate", vs[3], { aggregateOperation: 'COUNT_NOT_EMPTY' });
    await upField('G.field.aggregate-clear', "clear a column's footer aggregate (null)", vs[3], { aggregateOperation: null });
  }
  const have = new Set(T.fields.map((f) => f.fieldMetadataId));
  const absent = Object.values(X.obj.person.f).find((f) => f.isActive && !f.isSystem && !have.has(f.id))?.name;
  if (absent) {
    const lastPos = Math.max(0, ...T.fields.map((f) => f.position));
    const c = await dual('G.field.create-hidden-then-shown', `show a field that has no view field yet (${absent})`, 'CreateManyViewFields', { inputs: [{ id: fresh(), fieldMetadataId: F('person', absent), viewId: T.id, isVisible: true, isCanonical: true, size: 100, position: lastPos + 1 }] }, { full: true });
    T.fields.push(...arr(c.data));
  } else console.log('  (no field of person without a view field: G.field.create-hidden-then-shown not run, as in the observation)');
  await dual('G.field.create-lookup', 'add a lookup column', 'CreateManyViewFields', { inputs: [{ id: fresh(), fieldMetadataId: F('person', 'company'), viewId: T.id, isVisible: true, isCanonical: false, size: 100, position: 99, relationTargetFieldMetadataId: F('company', 'name') }] });

  const upView = (id, title, input, opts) => dual(id, title, 'UpdateView', { id: T.id, input }, opts);
  await upView('G.view.rename', 'rename a view', { name: `${MARK}-${viewNo}-renamed` }, { full: true });
  await upView('G.view.icon', 'change the icon of a view', { icon: 'IconStar' });
  await upView('G.view.compact-on', 'compact mode on', { isCompact: true });
  await upView('G.view.compact-off', 'compact mode off', { isCompact: false });
  await upView('G.view.open-in', '"open in" as a view option', { openRecordIn: 'RECORD_PAGE' });
  await upView('G.view.any-field-filter', 'the search-in-all-fields value saved on the view', { anyFieldFilterValue: 'berlin' });
  await upView('G.view.any-field-filter-clear', 'the search-in-all-fields value cleared', { anyFieldFilterValue: null });
  await upView('G.view.position', 'change the position of a view', { position: 7 });
  nc('plan', 'G.view.visibility-unlisted / G.view.visibility-workspace', 'not run: an UNLISTED view is refused by name here (decision 2) and accepted by the reference, so the two sides could not be run in step after it');
  await upView('G.view.multi', 'several properties in one UpdateView (name, icon, isCompact)', { name: `${MARK}-${viewNo}-multi`, icon: 'IconList', isCompact: true });
  await upView('G.view.compact-reset', 'compact off again', { isCompact: false });

  const s1 = await dual('G.sort.create', 'add a sort', 'CreateViewSort', { input: { id: fresh(), fieldMetadataId: F('person', 'jobTitle'), viewId: T.id, direction: 'ASC', subFieldName: null } }, { full: true });
  if (s1.data) await dual('G.sort.update-direction', 'change the direction', 'UpdateViewSort', { input: { id: s1.data.id, update: { direction: 'DESC', subFieldName: null } } });
  const s2 = await dual('G.sort.create-two.1', 'two sorts added: first', 'CreateViewSort', { input: { id: fresh(), fieldMetadataId: F('person', 'createdAt'), viewId: T.id, direction: 'ASC', subFieldName: null } });
  const s3 = await dual('G.sort.create-two.2', 'two sorts added: second', 'CreateViewSort', { input: { id: fresh(), fieldMetadataId: F('person', 'name'), viewId: T.id, direction: 'ASC', subFieldName: 'firstName' } });
  for (const [i, s] of [s2, s3].filter((s) => s.data).entries()) await dual(`G.sort.destroy-two.${i + 1}`, 'sort removed', 'DestroyViewSort', { input: { id: s.data.id } });

  const filterIn = (fieldName, value, operand, extra = {}) => ({ id: fresh(), fieldMetadataId: F('person', fieldName), viewId: T.id, value, operand, subFieldName: null, relationTargetFieldMetadataId: null, ...extra });
  const f1 = await dual('G.filter.create', 'add a filter (text, CONTAINS)', 'CreateViewFilter', { input: filterIn('jobTitle', 'engineer', 'CONTAINS') }, { full: true });
  if (f1.data) {
    await dual('G.filter.update', 'change a filter', 'UpdateViewFilter', { input: { id: f1.data.id, update: { value: 'manager', operand: 'DOES_NOT_CONTAIN', positionInViewFilterGroup: null, viewFilterGroupId: null, subFieldName: null, relationTargetFieldMetadataId: null } } });
    await dual('G.filter.destroy', 'remove a filter', 'DestroyViewFilter', { input: { id: f1.data.id } });
  }
  await dual('G.filter.create-relation', 'a relation filter', 'CreateViewFilter', { input: filterIn('company', { isCurrentWorkspaceMemberSelected: false, selectedRecordIds: [fresh()] }, 'IS') });
  await dual('G.filter.create-date', 'a date filter', 'CreateViewFilter', { input: filterIn('createdAt', 'PAST_1_WEEK;;UTC', 'IS_RELATIVE') });

  const mkGroup = (id, parent, op, pos) => ({ input: { id, viewId: T.id, parentViewFilterGroupId: parent, logicalOperator: op, positionInViewFilterGroup: pos } });
  const g1 = await dual('G.group.create-root', 'advanced filter: the root group (AND)', 'CreateViewFilterGroup', mkGroup(fresh(), undefined, 'AND', 0), { full: true });
  const g2 = g1.data ? await dual('G.group.create-child', 'advanced filter: a child group (OR)', 'CreateViewFilterGroup', mkGroup(fresh(), g1.data.id, 'OR', 2)) : null;
  const inG = async (name, group, field, value, pos) => (group?.data ? dual(name, `a filter inside a group (position ${pos})`, 'CreateViewFilter', { input: filterIn(field, value, 'CONTAINS', { viewFilterGroupId: group.data.id, positionInViewFilterGroup: pos }) }) : null);
  const fa = await inG('G.group.filter-a', g1, 'jobTitle', 'a', 0);
  const fb = await inG('G.group.filter-b', g1, 'intro', 'b', 1);
  const fc = await inG('G.group.filter-c-in-child', g2, 'jobTitle', 'c', 0);
  if (g1.data) await dual('G.group.update-root', 'change the root group to OR', 'UpdateViewFilterGroup', { id: g1.data.id, input: { parentViewFilterGroupId: null, logicalOperator: 'OR', positionInViewFilterGroup: 0 } });
  if (fb?.data) await dual('G.group.destroy-filter-b', 'remove one filter of a group', 'DestroyViewFilter', { input: { id: fb.data.id } });
  if (g2?.data) {
    await dual('G.group.destroy-child-group', 'remove a group that holds a filter (a cascade)', 'DestroyViewFilterGroup', { id: g2.data.id }, { full: true });
    void fc;
  }

  // ---- duplicate ---------------------------------------------------------------------------------------------------------------------------------
  curChain = 'table (duplicate)';
  const Dup = await mkView('G.dup', { obj: 'person', tag: 'copy', fields: false });
  if (Dup.view) {
    const mapId = new Map();
    const inputs = T.fields.map((f) => ({ id: fresh(), fieldMetadataId: f.fieldMetadataId, position: f.position, isVisible: f.isVisible, isCanonical: f.isCanonical, size: f.size, aggregateOperation: f.aggregateOperation, viewFieldGroupId: f.viewFieldGroupId, viewId: Dup.id }));
    await dual('G.dup.createManyViewFields', `duplicate: the ${inputs.length} fields of the source, new ids`, 'CreateManyViewFields', { inputs }, { full: true });
    if (g1.data) {
      const ng = fresh(); mapId.set(g1.data.id, ng);
      await dual('G.dup.createViewFilterGroup', 'duplicate: the root group', 'CreateViewFilterGroup', { input: { id: ng, viewId: Dup.id, parentViewFilterGroupId: undefined, logicalOperator: 'OR', positionInViewFilterGroup: 0 } });
    }
    if (fa?.data) await dual('G.dup.createViewFilter', 'duplicate: the filter', 'CreateViewFilter', { input: { id: fresh(), fieldMetadataId: fa.data.fieldMetadataId, viewId: Dup.id, value: fa.data.value, operand: fa.data.operand, viewFilterGroupId: mapId.get(fa.data.viewFilterGroupId), positionInViewFilterGroup: fa.data.positionInViewFilterGroup, subFieldName: null, relationTargetFieldMetadataId: null } });
    if (s1.data) await dual('G.dup.createViewSort', 'duplicate: the sort', 'CreateViewSort', { input: { id: fresh(), fieldMetadataId: s1.data.fieldMetadataId, viewId: Dup.id, direction: 'DESC' } });
    await dual('G.dup.destroy', 'delete a view as the frontend does: DestroyView', 'DestroyView', { id: Dup.id }, { full: true });
  }

  // ---- board on opportunity ---------------------------------------------------------------------------------------------------------------------
  curChain = 'board';
  const stage = F('opportunity', 'stage');
  const K = await mkView('G.kan', { obj: 'opportunity', type: 'KANBAN', mainGroupBy: stage, full: true });
  console.log(`  G.kan: createView answered ${arr(K.view?.viewGroups).length} view groups (the server made them)`);
  let gStage = null;
  for (const [n, fieldName, title] of [['owner', 'owner', 'group by Owner'], ['poc', 'pointOfContact', 'group by Point of Contact'], ['stage', 'stage', 'group by Stage again']]) {
    const x = await dual(`G.kan.groupby-${n}`, `board: ${title}`, 'UpdateView', { id: K.id, input: { mainGroupByFieldMetadataId: F('opportunity', fieldName) } }, { full: n === 'owner' });
    if (n === 'stage') gStage = x;
  }
  // the groups as the last UpdateView answered them (the observation read them with GetViewGroups: a read by viewId this gateway does not serve)
  const groups = sortedFields(arr(gStage.data?.viewGroups));
  if (groups.length >= 3) {
    const g = groups[1];
    await dual('G.kan.group-hide', 'board: hide a group', 'UpdateManyViewGroups', { inputs: [{ id: g.id, update: { isVisible: false, position: g.position, fieldValue: g.fieldValue } }] }, { full: true });
    await dual('G.kan.group-show', 'board: show it again', 'UpdateManyViewGroups', { inputs: [{ id: g.id, update: { isVisible: true, position: g.position, fieldValue: g.fieldValue } }] });
    const order = [groups[2], groups[0], groups[1], ...groups.slice(3)];
    await dual('G.kan.group-reorder', 'board: reorder groups (every changed group)', 'UpdateManyViewGroups', { inputs: order.map((gr, i) => ({ id: gr.id, update: { isVisible: gr.isVisible, position: i, fieldValue: gr.fieldValue } })).filter((x, i) => order[i].position !== i) });
  }
  await dual('G.kan.group-add', 'board: add a group by hand', 'CreateManyViewGroups', { inputs: [{ id: fresh(), fieldValue: 'NO_SUCH_STAGE', isVisible: true, position: 99, viewId: K.id }] });
  await dual('G.kan.opt-hide-empty', 'board option: hide empty groups', 'UpdateView', { id: K.id, input: { shouldHideEmptyGroups: true } }, { full: true });
  await dual('G.kan.opt-load-limit', 'board option: groupLoadLimit', 'UpdateView', { id: K.id, input: { groupLoadLimit: 25 } });
  await dual('G.kan.opt-tabs', 'board option: show groups as tabs', 'UpdateView', { id: K.id, input: { shouldDisplayGroupsAsTabs: true } });
  await dual('G.kan.opt-column-width', 'board option: kanbanColumnWidth', 'UpdateView', { id: K.id, input: { kanbanColumnWidth: 320 } });
  await dual('G.kan.opt-aggregate', 'board option: the aggregate of each column', 'UpdateView', { id: K.id, input: { kanbanAggregateOperation: 'SUM', kanbanAggregateOperationFieldMetadataId: F('opportunity', 'amount') } });
  await dual('G.kan.opt-aggregate-clear', 'board option: aggregate cleared', 'UpdateView', { id: K.id, input: { kanbanAggregateOperation: null, kanbanAggregateOperationFieldMetadataId: null } });
  await dual('G.kan.to-table', 'switch the board to a table', 'UpdateView', { id: K.id, input: { type: 'TABLE', icon: 'IconTable', mainGroupByFieldMetadataId: null } }, { full: true });
  nc('plan', 'G.kan.groups-now / G.kan.groups-after-table', 'not run: GetViewGroups (a read of the groups by viewId) is not a document the frontend sends and is refused by name here; the groups are taken from the answers of UpdateView and compared in FindAllViews');
  await dual('G.kan.to-board', 'switch the table back to a board', 'UpdateView', { id: K.id, input: { type: 'KANBAN', icon: 'IconLayoutKanban', mainGroupByFieldMetadataId: stage } }, { full: true });
  await dual('G.kan.groupby-null', 'remove the group-by (null) while the view stays a board', 'UpdateView', { id: K.id, input: { mainGroupByFieldMetadataId: null } });
  await dual('G.kan.destroy', 'destroy the board', 'DestroyView', { id: K.id }, { full: true });

  // ---- companies ---------------------------------------------------------------------------------------------------------------------------------------
  curChain = 'company';
  const C = await mkView('G.cmp', { obj: 'company' });
  const cf = sortedFields(C.fields.filter((f) => f.isVisible))[2];
  if (cf) await upField('G.cmp.field-hide', 'hide a column on a company table', cf, { isVisible: false });
  await dual('G.cmp.destroy', 'destroy the company view', 'DestroyView', { id: C.id });

  // ---- the table of person last ---------------------------------------------------------------------------------------------------------------------------
  curChain = 'table';
  await dual('G.tbl.destroy', 'destroy the table (it holds fields, a sort, a filter group and a filter)', 'DestroyView', { id: T.id }, { full: true });
};

// ---- main ------------------------------------------------------------------------------------------------------------------------------------------------------------------
let died = null;
const leftover = { ref: 0, ours: 0 };
const cleanupAll = async () => { for (const side of SIDE_LIST) { try { leftover[side.name] = await destroyAll(side); } catch (e) { console.error(`clean-up failed on ${side.name}: ${e.message}`); leftover[side.name] = -1; } } };
const main = async () => {
  console.log(`run ${RUN}: ${CONTROL ? 'CONTROL (both sides ours)' : 'the reference against ours'}; marker ${MARK}; ${READS.distinct} start-up reads`);
  try {
    await openSessions();
    // a run that died leaves views behind: destroy them first
    for (const side of SIDE_LIST) { const n = await destroyAll(side); if (n) throw new Error(`${n} view(s) of an earlier run are still on ${side.name}`); }
    await runStart();
    streams.ref = await openStream(SIDES.ref); streams.ours = await openStream(SIDES.ours);
    await sleep(2500);
    console.log(`streams: reference ${streams.ref.status}, ours ${streams.ours.status}`);
    if (streams.ref.status !== 200 || streams.ours.status !== 200) throw new Error('a stream did not open');
    await plan();
    await sleep(500);
  } catch (e) { died = e; console.error(`DIED: ${e.stack ?? e}`); } finally {
    for (const s of Object.values(streams)) s.close();
    await cleanupAll();
    try {
      if (proof.ref.before && proof.ours.before) await runEnd(leftover);
      else proofProblems.push('the start-up reads before the first write were not taken: there is no final comparison');
    } catch (e) { console.error(`final state read failed: ${e.message}`); proofProblems.push(`the final state read failed: ${e.message}`); }
    for (const side of SIDE_LIST) {
      const after = proof[side.name]?.after;
      if (!after) continue;
      for (const [who, rows] of [['key', after.keyReads], ['admin', after.adminReads]]) {
        for (const r of rows.filter((x) => !x.same && !x.expected)) proofProblems.push(`${side.name}: the ${who} read ${r.slot} differs after the run beyond the hash tokens: ${r.collapsed.slice(0, 4).join('; ')}`);
      }
    }
    await closeSessions();
  }
  const sum = Object.values(chains).reduce((t, c) => { t.steps += c.steps; for (const k of ['answers', 'hashes', 'reads', 'frames', 'full']) for (const [kk, v] of Object.entries(c[k])) t[k][kk] = (t[k][kk] ?? 0) + v; return t; }, mk());
  const report = {
    run: RUN, control: CONTROL, note: CONTROL ? 'a control run: both sides are our gateways' : 'view-live-twin.mjs: the reference (' + new URL(REFERENCE_URL).host + ') against our gateway, side by side',
    total: sum, setCompared: { note: 'compared as sets of rows by id (each row as text); every other list in order', paths: setCompared }, chains, baseline: proof.baseline,
    notCompared, notComparedReasons: [...notCoveredWhy], differences, steps: ALL_STEPS,
    startUpReads: { ref: proof.ref.after && { keyReads: proof.ref.after.keyReads.filter((x) => !x.same), adminReads: proof.ref.after.adminReads.filter((x) => !x.same) }, ours: proof.ours.after && { keyReads: proof.ours.after.keyReads.filter((x) => !x.same), adminReads: proof.ours.after.adminReads.filter((x) => !x.same) } },
    leftover, proofProblems, referenceRequests: L.stats.requests, referenceRetries: L.stats.retries, failedSignIns: { reference: L.stats.failedSignIns, ours: oursFailedSignIns },
    bindings: bound.size,
  };
  for (const s of secretList) if (JSON.stringify(report).includes(s)) throw new Error('a secret is in the report');
  fs.writeFileSync(path.join(OUT, `view-live-twin.${RUN}.json`), `${JSON.stringify(report, null, 2)}\n`);
  const summary = opt('summary', '');
  if (summary) fs.writeFileSync(path.resolve(summary), `${JSON.stringify({ ...report, steps: ALL_STEPS.map((s) => ({ id: s.id, chain: s.chain, op: s.op, answers: s.answers, hashes: s.hashes, reads: s.reads, full: s.full, frames: s.frames })) }, null, 2)}\n`);
  console.log(`set-compared paths: ${Object.entries(setCompared).map(([k, v]) => `${k} ${v.lists} lists / ${v.rows} rows`).join('; ') || 'none'}`);
  console.log(JSON.stringify({ total: sum, baseline: proof.baseline, chains: Object.fromEntries(Object.entries(chains).map(([k, c]) => [k, c])) }, null, 1));
  console.log(`not compared: ${notCompared.length}; differences: ${differences.length}; left on the reference ${leftover.ref}, ours ${leftover.ours}; reference requests ${L.stats.requests}, failed sign-ins ${L.stats.failedSignIns}`);
  for (const d of differences.slice(0, 12)) console.log(`  DIFFERENT ${d.case} (${d.what}): ${d.why}`);
  for (const p of proofProblems) console.log(`  PROOF MISSING: ${p}`);
  process.exit(died || differences.length || leftover.ref || leftover.ours || proof.baseline?.different || proofProblems.length ? 1 : 0);
};
process.on('SIGINT', async () => { console.error('interrupted: cleaning up'); try { for (const s of Object.values(streams)) s.close(); await cleanupAll(); } catch { /* best effort */ } await closeSessions(); process.exit(130); });
main();
