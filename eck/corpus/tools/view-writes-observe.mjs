// WP-064a: what the reference does when a VIEW is written. Views are made, changed and destroyed on the reference (Twenty v2.59.3 at
// 127.0.0.1:3411, told its address is http://localhost:3410) exactly as the stock frontend does it, and every request and its whole answer
// is a recording under `contract/v2.59.3/view-writes/<part>/<case>.json` (the caller named in it, no credential).
//
//   node eck/corpus/tools/view-writes-observe.mjs --key-file <api key file> --part <part[,part..]|all> [--per-minute 45] [--out <dir>]
//        [--run <id>] [--scratch <dir>] [--dry]
//
// Parts:
//   schema     the server's view mutations, queries, input types and enums (introspection, one request)
//   gestures   Q1/Q3: the chains the frontend sends for each gesture, on views of this tool (table on person, board on opportunity)
//   mutations  Q2: every mutation of the server on views, once for real (what the server fills in) and the refusals word for word
//   refine     Q2: the view-field and filter probes again on a view that does not already hold the field, label-identifier rules, default operands
//   effects    Q3: what a view takes with it when it is destroyed or soft-deleted, what the reads show of a soft-deleted view
//   hashes     Q4: `collectionHashes` against writes: a read twice, create then destroy, a change and the change back, a refused write
//   events     Q4: the event stream of a SECOND signed-in session while Admin writes (every frame)
//   who        Q5: each mutation by Admin, Member, Guest, the demo user and the API key, on views of its own and of others
//   rest       Q6: the non-GET routes under /rest/metadata for views, one call each on a view of this tool
//   state      --label <name>: the 19 start-up reads as the API key, saved as digests (and in full under --scratch)
//   cleanup    finds and destroys every view named `eck-wp064a-*` (as each caller can see them)
//
// Rules the tool keeps (WP-064a brief): it writes ONLY views it created itself (named `eck-wp064a-<run>-<n>`, objects person, company,
// opportunity) and what belongs to them: every id a mutation names is checked against the set of this tool's own ids BEFORE the request is
// sent (`guard`), a view's id is written to the ledger before the request that makes it, every view is destroyed at the end (by its maker,
// then by Admin, then by the key) and counted, a run takes the 19 start-up reads before the first write and after the clean-up (`state/`)
// and names every path that differs. It never reads or writes a record, a field, an object, a role, a page layout or a navigation item.
// At most --per-minute requests a minute (shared hit file, perm-lib.mjs); a timeout or 5xx is waited out and repeated, never recorded;
// at most ten failed sign-ins; every session is signed out by its cookie.
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import http from 'node:http';
import { ECK, sleep, CONTRACT_VERSION, CONTRACT_DIR } from './lib.mjs';
import * as L from './perm-lib.mjs';
import { uuid, sha, corpusRequests, corpusFragments, viewToolReads, viewsRead, forRelease, visibilityOf, buildDocs, diffPaths, collapsePaths, FRONTEND_MUTATIONS, OTHER_MUTATIONS } from './view-writes-lib.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const flag = (n) => args.includes(`--${n}`);
const DRY = flag('dry');
// A soft-deleted row cannot be destroyed afterwards (observed: destroy*, get* and every list answer NOT_FOUND / nothing), so it would stay on the
// reference for good. Soft deletes of rows this tool made are therefore off unless asked for (--soft-deletes).
const SOFT = flag('soft-deletes');
const PART_ARG = opt('part', '');
const KEY_FILE = opt('key-file', '');
const OUT = path.resolve(opt('out', path.join(CONTRACT_DIR, 'view-writes')));
const SCRATCH = path.resolve(opt('scratch', path.join(os.tmpdir(), 'wp064a-snapshots')));
const RUN = opt('run', Date.now().toString(36).slice(-5));
const LEDGER = path.resolve(opt('ledger', path.join(os.tmpdir(), 'wp064a-ledger.jsonl')));
const LABEL = opt('label', '');
const PREFIX = opt('prefix', 'eck-wp064a-'); // WP-064 stage 2b-3 runs with --prefix eck-wp064b-
const MARK = `${PREFIX}${RUN}`;
L.setPerMinute(Number(opt('per-minute', '45')));
if (!PART_ARG) throw new Error('usage: view-writes-observe.mjs --key-file <file> --part <schema|gestures|mutations|effects|hashes|events|who|rest|state|cleanup|all> [--dry]');
fs.mkdirSync(SCRATCH, { recursive: true });

const reqs = corpusRequests();
const FR = corpusFragments(reqs);
const D = buildDocs(FR);
const READS = viewToolReads(reqs);
const MINMETA = READS.list.find((x) => x.name === 'FindMinimalMetadata');
const ALLVIEWS = viewsRead(READS.list);

// ---- files ------------------------------------------------------------------------------------------------------------------------
let partDir = '';
const setPart = (name) => { partDir = path.join(OUT, name); fs.mkdirSync(partDir, { recursive: true }); L.setOutDir(partDir); };
const saveJson = (rel, obj) => {
  const text = `${JSON.stringify(obj, null, 2)}\n`;
  for (const s of secretsSeen()) if (text.includes(s)) throw new Error(`${rel}: a secret is still in the text`);
  if (/eyJ[A-Za-z0-9_-]{5,}/.test(text) || /Bearer\s+[A-Za-z0-9_-]{16,}/.test(text)) throw new Error(`${rel}: a secret-shaped string is in the text`);
  const file = path.join(OUT, rel);
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, text);
};
const secretList = [];
const secretsSeen = () => secretList;
const registerSecret = (s) => { L.registerSecret(s); if (typeof s === 'string' && s.length >= 8) secretList.push(s); };

// ---- sessions -------------------------------------------------------------------------------------------------------------------------
const sess = {};
const openSessions = async (callers) => {
  if (DRY) return;
  for (const c of new Set(['admin', ...callers])) {
    if (c === 'key' || sess[c]) continue;
    const s = await L.signIn(L.CALLERS[c].email);
    if (!s.token) throw new Error(`sign-in of ${c} failed: ${s.error}`);
    registerSecret(s.token); registerSecret(s.cookie);
    sess[c] = s;
  }
  if (KEY_FILE && !sess.key) { const k = L.keyOf(KEY_FILE); registerSecret(k); sess.key = { token: k }; }
};
const closeSessions = async () => {
  for (const [c, s] of Object.entries(sess)) if (s.cookie) { try { await L.signOut(s); } catch (e) { console.error(`sign-out of ${c} failed: ${e.message}`); } delete sess[c]; }
};
const tok = (c) => { if (!sess[c]) throw new Error(`no session for ${c}`); return sess[c].token; };

// ---- the guard: the tool writes only what it made ----------------------------------------------------------------------------------------
const mineViews = new Set(); // view ids made by this tool (this run)
const owner = new Map(); // view id -> caller that made it
const allowed = new Set(); // every id a mutation may name: mine, their children, and ids no row has (fresh uuids)
const ID_KEYS = new Set(['id', 'viewId', 'viewFilterGroupId', 'parentViewFilterGroupId', 'viewFieldGroupId', 'widgetId']);
const fresh = () => { const id = uuid(); allowed.add(id); return id; };
const probe = (s) => { allowed.add(s); return s; }; // an id that names no row (a random uuid, a malformed string)
const newViewId = (who) => { const id = fresh(); mineViews.add(id); owner.set(id, who); if (!DRY) fs.appendFileSync(LEDGER, `${JSON.stringify({ run: RUN, id, who })}\n`); return id; };
const guard = (where, v) => {
  const walk = (x, key) => {
    if (Array.isArray(x)) { x.forEach((e) => walk(e, key)); return; }
    if (x && typeof x === 'object') { for (const [k, e] of Object.entries(x)) walk(e, k); return; }
    if (typeof x === 'string' && ID_KEYS.has(key) && !allowed.has(x)) throw new Error(`${where}: ${key}=${x} is not an id this tool made or generated`);
  };
  walk(v, '');
  const viewIdOf = (x) => (x && typeof x === 'object' ? [x.viewId, ...Object.values(x).filter((e) => e && typeof e === 'object').flatMap(viewIdOf)] : []);
  for (const vid of viewIdOf(v).filter(Boolean)) if (!mineViews.has(vid) && !PROBE_VIEWS.has(vid)) throw new Error(`${where}: viewId ${vid} is not a view of this tool`);
};
const PROBE_VIEWS = new Set(); // viewIds that name no row (a probe)
const probeView = () => { const id = fresh(); PROBE_VIEWS.add(id); return id; };
/** Children of this tool's views that an answer names: their ids may be written. */
const real = new Set(); // ids of rows that exist because this tool made them
const harvest = (body) => {
  const walk = (x) => {
    if (Array.isArray(x)) { x.forEach(walk); return; }
    if (!x || typeof x !== 'object') return;
    if (typeof x.id === 'string' && (mineViews.has(x.id) || mineViews.has(x.viewId))) { allowed.add(x.id); real.add(x.id); }
    Object.values(x).forEach(walk);
  };
  walk(body?.data);
};

// ---- one request, recorded -------------------------------------------------------------------------------------------------------------
const gqlAs = (who, query, variables, operationName) => {
  if (DRY) return Promise.resolve(fakeAnswer(operationName, variables));
  return L.gql(tok(who), query, variables, { route: '/metadata', operationName });
};
const fakeAnswer = (op, v) => {
  console.log(`  [dry] ${op} ${JSON.stringify(v).slice(0, 200)}`);
  const input = v?.input ?? v?.inputs?.[0] ?? {};
  const id = input.id ?? v?.id ?? uuid();
  return { status: 0, headers: {}, body: { data: { dry: { id, viewId: input.viewId, viewGroups: [], viewFields: [], viewFilters: [], viewSorts: [] } } }, ms: 0 };
};
const seqs = new Map();
const cid = (prefix) => { const n = (seqs.get(prefix) ?? 0) + 1; seqs.set(prefix, n); return `${prefix}.${String(n).padStart(2, '0')}`; };
const arr = (x) => (Array.isArray(x) ? x : []);
const rootOf = (r) => { const d = r.body?.data; return d && typeof d === 'object' ? Object.values(d)[0] : undefined; };

/** Sends one document of D as `who`, records the case under `id`; resolves { r, data } (data: the answer's root value). */
const send = async (who, id, title, docName, given, { tags = [], note, record = true } = {}) => {
  const variables = forRelease(given);
  const doc = D[docName];
  if (!doc) throw new Error(`no document ${docName}`);
  guard(id, variables);
  if (/^Delete/.test(docName) && !SOFT && JSON.stringify(variables).match(/[0-9a-f]{8}-[0-9a-f-]{27}/g)?.some((u) => real.has(u) || mineViews.has(u))) {
    console.log(`  ${id}: skipped (soft delete of a row of this tool; --soft-deletes to run it)`);
    saveJson(path.join(path.basename(partDir), `${id}.skipped.json`), { case: id, skipped: 'soft delete of a row this tool made: a soft-deleted row cannot be destroyed afterwards, so it would stay on the reference', request: { operationName: docName, variables } });
    return { r: { status: 0, body: null }, data: undefined, err: { message: 'skipped', extensions: { code: 'SKIPPED' } } };
  }
  const asked = { route: '/metadata', operationName: docName, query: doc.query, variables };
  const r = await gqlAs(who, doc.query, variables, docName);
  harvest(r.body);
  if (record && !DRY) L.record(id, who, title, asked, r, note, { tags: [docName, ...tags], frontendDocument: doc.frontend });
  return { r, data: rootOf(r), err: r.body?.errors?.[0] ?? null };
};
const errLine = (x) => (x.err ? `${x.err.extensions?.code ?? '?'}/${x.err.extensions?.subCode ?? ''}: ${String(x.err.message).slice(0, 110)}` : 'ok');

// ---- reads of the state: the 19 start-up reads ------------------------------------------------------------------------------------------
const snapshot = async (who) => {
  const slots = {};
  for (const rd of READS.list) {
    const r = DRY ? { status: 0, body: null } : await L.gql(tok(who), rd.query, rd.variables, { route: '/metadata', operationName: rd.name });
    slots[rd.slot] = { status: r.status, body: r.body, sha: sha(r.body), bytes: JSON.stringify(r.body ?? null).length };
  }
  return slots;
};
const digestOf = (slots) => {
  const out = {};
  for (const [slot, s] of Object.entries(slots)) {
    out[slot] = { status: s.status, sha: s.sha, bytes: s.bytes };
    if (slot === ALLVIEWS?.slot && s.body?.data?.getViews) out[slot].views = Object.fromEntries(s.body.data.getViews.map((v) => [v.id, sha(v)]));
    if (slot === MINMETA?.slot && s.body?.data?.minimalMetadata) out[slot].collectionHashes = Object.fromEntries(s.body.data.minimalMetadata.collectionHashes.map((h) => [h.collectionName, h.hash]));
  }
  return out;
};
const compareSnapshots = (a, b) => {
  const rows = [];
  for (const slot of Object.keys(b)) {
    if (a[slot]?.sha === b[slot].sha) { rows.push({ slot, same: true }); continue; }
    const d = diffPaths(a[slot]?.body, b[slot].body, 600);
    rows.push({ slot, same: false, differences: d.n, collapsed: collapsePaths(d.paths).slice(0, 24), first: d.paths.slice(0, 8) });
  }
  return rows;
};
const hashesOf = (slots) => Object.fromEntries((slots[MINMETA.slot]?.body?.data?.minimalMetadata?.collectionHashes ?? []).map((h) => [h.collectionName, h.hash]));

let lastFull = null; // the admin session's last full snapshot
let lastHashes = {};
const minimal = async () => {
  if (DRY) return { hashes: {}, views: [] };
  const r = await L.gql(tok('admin'), MINMETA.query, MINMETA.variables, { route: '/metadata', operationName: 'FindMinimalMetadata' });
  const m = r.body?.data?.minimalMetadata;
  return { hashes: Object.fromEntries((m?.collectionHashes ?? []).map((h) => [h.collectionName, h.hash])), views: m?.views ?? [] };
};
/** After a write: which collection hashes moved; with `full`, which of the 19 start-up reads answer differently than at the last full read. */
const checkpoint = async (id, { full = false, note } = {}) => {
  if (DRY) return null;
  const m = await minimal();
  const keys = new Set([...Object.keys(lastHashes), ...Object.keys(m.hashes)]);
  const hashesChanged = [...keys].filter((k) => lastHashes[k] !== m.hashes[k]).sort();
  const rec = { case: id, caller: 'admin (Admin, as the frontend reads)', note, hashesChanged, hashes: m.hashes, minimalViewsOfThisTool: m.views.filter((v) => mineViews.has(v.id)).map((v) => v.id) };
  lastHashes = m.hashes;
  if (full) {
    const s = await snapshot('admin');
    rec.changedReads = lastFull ? compareSnapshots(lastFull, s).filter((x) => !x.same) : null;
    rec.changedReadsNote = 'against the last full read of this run (admin session)';
    lastFull = s;
    lastHashes = hashesOf(s);
    rec.hashes = lastHashes;
  }
  saveJson(path.join(path.basename(partDir), `${id}.after.json`), rec);
  return rec;
};

// ---- the run: before, clean-up, after --------------------------------------------------------------------------------------------------
let before = null;
const runStart = async () => {
  if (DRY) return;
  before = await snapshot('key');
  fs.writeFileSync(path.join(SCRATCH, `${RUN}.before.key.json`), JSON.stringify(before));
  saveJson(`state/${RUN}.before.json`, { run: RUN, taken: new Date().toISOString(), caller: 'the API key', digest: digestOf(before) });
  lastFull = await snapshot('admin');
  lastHashes = hashesOf(lastFull);
  fs.writeFileSync(path.join(SCRATCH, `${RUN}.before.admin.json`), JSON.stringify(lastFull));
  baseAdmin = lastFull;
};
let baseAdmin = null;
const runEnd = async (leftover) => {
  if (DRY || !before) return;
  const after = await snapshot('key');
  fs.writeFileSync(path.join(SCRATCH, `${RUN}.after.key.json`), JSON.stringify(after));
  saveJson(`state/${RUN}.after.json`, { run: RUN, taken: new Date().toISOString(), caller: 'the API key', digest: digestOf(after) });
  const adminAfter = await snapshot('admin');
  const rowsKey = compareSnapshots(before, after);
  const rowsAdmin = compareSnapshots(baseAdmin, adminAfter);
  saveJson(`state/${RUN}.diff.json`, {
    run: RUN, leftoverViews: leftover, requestsThisRun: L.stats.requests,
    note: 'before = the 19 start-up reads before the first write; after = after the clean-up. A row is a read; `differences` counts paths.',
    keyReads: rowsKey, adminReads: rowsAdmin,
  });
  const same = (rows) => rows.filter((x) => x.same).length;
  console.log(`state: key ${same(rowsKey)}/${rowsKey.length} reads equal, admin ${same(rowsAdmin)}/${rowsAdmin.length}`);
  for (const row of [...rowsKey.map((x) => ({ ...x, who: 'key' })), ...rowsAdmin.map((x) => ({ ...x, who: 'admin' }))].filter((x) => !x.same)) console.log(`  DIFFERS (${row.who}) ${row.slot}: ${row.differences} paths: ${row.collapsed.slice(0, 5).join('; ')}`);
};

// ---- clean-up --------------------------------------------------------------------------------------------------------------------------
const listViews = async (who) => {
  if (DRY) return [];
  const r = await L.gql(tok(who), D.GetViewList.query, {}, { route: '/metadata', operationName: 'GetViewList' });
  return r.body?.data?.getViews ?? null;
};
/** Destroys every view of this run, and any view named like ours that a caller can see; resolves how many are left. */
const destroyAll = async ({ scan = false } = {}) => {
  if (DRY) return 0;
  const attempts = [];
  const ids = new Set(mineViews);
  const scanners = Object.keys(sess);
  if (scan) {
    for (const who of scanners) {
      const vs = await listViews(who);
      if (!vs) { console.error(`  cannot list views as ${who}`); continue; }
      for (const v of vs) if (String(v.name).startsWith(PREFIX) && v.id !== INDEX_VIEW) { ids.add(v.id); allowed.add(v.id); mineViews.add(v.id); if (!owner.has(v.id)) owner.set(v.id, who); }
    }
  }
  for (const id of ids) {
    const order = [owner.get(id), 'admin', 'key', ...scanners].filter((x, i, a) => x && sess[x] && a.indexOf(x) === i);
    for (const who of order) {
      const r = await L.gql(tok(who), D.DestroyView.query, { id }, { route: '/metadata', operationName: 'DestroyView' });
      attempts.push({ id, who, ok: r.body?.data?.destroyView === true, error: r.body?.errors?.[0]?.message?.slice(0, 80) ?? null });
      if (r.body?.data?.destroyView === true) break;
    }
  }
  // verify: nothing named like ours is left, as any caller can see (live or soft-deleted: the list shows what it shows)
  let left = 0;
  const leftIds = [];
  for (const who of scanners) {
    const vs = await listViews(who);
    if (!vs) continue;
    for (const v of vs) if (String(v.name).startsWith(PREFIX)) { left += 1; leftIds.push({ id: v.id, who, deletedAt: v.deletedAt }); }
  }
  for (const id of ids) {
    const g = await L.gql(tok('admin'), D.GetView.query, { id }, { route: '/metadata', operationName: 'GetView' });
    if (g.body?.data?.getView) { left += 1; leftIds.push({ id, who: 'getView', deletedAt: g.body.data.getView.deletedAt }); }
  }
  saveJson(`cleanup/${RUN}.${Date.now().toString(36)}.json`, { run: RUN, viewsOfThisRun: [...mineViews].length, attempts: attempts.map((a) => ({ ...a })), leftover: leftIds });
  if (left) console.error(`  LEFT ON THE REFERENCE: ${JSON.stringify(leftIds)}`);
  return left;
};

// ---- the context: object and field ids, the views to copy fields from ---------------------------------------------------------------------
const X = { obj: {}, src: {} };
const fakeField = () => ({ id: uuid(), type: 'TEXT' });
const discover = async () => {
  if (DRY) {
    for (const n of ['person', 'company', 'opportunity']) X.obj[n] = { id: uuid(), f: new Proxy({}, { get: (t, k) => (t[k] ??= fakeField()) }) };
    for (const n of ['person', 'company', 'opportunity']) X.src[n] = [];
    return;
  }
  const q = 'query Objects { objects(paging:{first:1000}) { edges { node { id nameSingular fieldsList { id name type isActive isNullable isSystem options } } } } }';
  const a = await L.gql(tok('admin'), q, {}, { route: '/metadata', operationName: 'Objects' });
  const objs = a.body?.data?.objects?.edges?.map((e) => e.node) ?? [];
  for (const n of ['person', 'company', 'opportunity']) {
    const o = objs.find((x) => x.nameSingular === n);
    if (!o) throw new Error(`object ${n} not found`);
    X.obj[n] = { id: o.id, f: Object.fromEntries(o.fieldsList.map((f) => [f.name, f])) };
  }
  const v = await L.gql(tok('admin'), `query SourceViews { getViews { id name objectMetadataId type key viewFields { fieldMetadataId position isVisible isCanonical size aggregateOperation viewFieldGroupId } } }`, {}, { route: '/metadata', operationName: 'SourceViews' });
  const views = v.body?.data?.getViews ?? [];
  const pick = (obj, pred) => views.find((w) => w.objectMetadataId === X.obj[obj].id && pred(w));
  X.src.person = pick('person', (w) => w.key === 'INDEX' && w.type === 'TABLE')?.viewFields ?? [];
  X.src.company = pick('company', (w) => w.key === 'INDEX' && w.type === 'TABLE')?.viewFields ?? [];
  X.src.opportunity = pick('opportunity', (w) => w.type === 'KANBAN')?.viewFields ?? [];
  X.src.opportunityTable = pick('opportunity', (w) => w.key === 'INDEX' && w.type === 'TABLE')?.viewFields ?? [];
  if (!X.src.person.length || !X.src.opportunity.length) throw new Error('source views to copy fields from not found');
};
const F = (obj, name) => X.obj[obj].f[name]?.id;

let viewNo = 0;
/**
 * Makes a view the way the frontend does (`useCreateViewFromCurrentView`): createView with a client-made id, then createManyViewFields
 * copying the fields of the source view (new ids). Resolves { id, view, fields, steps }. `fields: false` leaves the view without them.
 */
const mkView = async (who, caseBase, { obj = 'person', type = 'TABLE', visibility = 'WORKSPACE', mainGroupBy, extra = {}, fields = true, tag = '' } = {}) => {
  const id = newViewId(who);
  viewNo += 1;
  const name = `${MARK}-${viewNo}${tag ? `-${tag}` : ''}`;
  const input = { id, name, icon: type === 'KANBAN' ? 'IconLayoutKanban' : 'IconTable', key: null, type, objectMetadataId: X.obj[obj].id, visibility, ...(mainGroupBy ? { mainGroupByFieldMetadataId: mainGroupBy } : {}), ...extra };
  const c = await send(who, `${caseBase}.createView`, `createView ${type} on ${obj} as the frontend sends it`, 'CreateView', { input }, { tags: ['create'] });
  const out = { id, view: c.data, fields: [], steps: [c] };
  if (c.err) return out;
  if (fields) {
    const src = type === 'KANBAN' ? X.src.opportunity : obj === 'opportunity' ? X.src.opportunityTable : X.src[obj] ?? [];
    const inputs = src.map((f) => ({ id: fresh(), fieldMetadataId: f.fieldMetadataId, position: f.position, isVisible: f.isVisible, isCanonical: f.isCanonical, size: f.size, aggregateOperation: f.aggregateOperation, viewFieldGroupId: f.viewFieldGroupId, viewId: id }));
    const m = await send(who, `${caseBase}.createManyViewFields`, `createManyViewFields: the copy of the source view's ${inputs.length} fields`, 'CreateManyViewFields', { inputs }, { tags: ['create'] });
    out.fields = arr(m.data);
    out.steps.push(m);
  }
  return out;
};
const sortedFields = (fields) => [...fields].sort((a, b) => a.position - b.position);

// =====================================================================================================================================
// parts
// =====================================================================================================================================

const partSchema = async () => {
  setPart('schema');
  if (DRY) { console.log('  [dry] introspection of /metadata'); return; }
  const q = `query IntrospectionQuery { __schema { mutationType { fields { name args { name type { ...T } } type { ...T } } } queryType { fields { name args { name type { ...T } } type { ...T } } } types { kind name enumValues { name } inputFields { name type { ...T } defaultValue } fields { name type { ...T } } } } }
fragment T on __Type { kind name ofType { kind name ofType { kind name ofType { kind name ofType { kind name } } } } }`;
  const r = await L.gql(tok('key'), q, {}, { route: '/metadata', operationName: 'IntrospectionQuery' });
  const s = r.body?.data?.__schema;
  if (!s) throw new Error('introspection refused: ' + JSON.stringify(r.body?.errors?.[0] ?? r.body).slice(0, 200));
  const T = (t) => (t.kind === 'NON_NULL' ? `${T(t.ofType)}!` : t.kind === 'LIST' ? `[${T(t.ofType)}]` : t.name);
  const isView = (n) => /view/i.test(n) && !/^(previewMessage|gettingStarted|getAiSystem)/.test(n);
  const sig = (f) => ({ name: f.name, args: f.args.map((a) => `${a.name}: ${T(a.type)}`), returns: T(f.type) });
  const typeNames = s.types.map((t) => t.name).filter((n) => /^(Create|Update|Delete|Destroy|Upsert)View|^View|^MetadataEvent|^CollectionHash|^MinimalView|^AddQuerySubscription|^EventSubscription/.test(n));
  const types = {};
  for (const n of [...new Set(typeNames), 'AggregateOperations']) {
    const t = s.types.find((x) => x.name === n);
    if (!t) continue;
    types[n] = { kind: t.kind, ...(t.inputFields ? { inputFields: t.inputFields.map((f) => ({ name: f.name, type: T(f.type), default: f.defaultValue })) } : {}), ...(t.fields ? { fields: t.fields.map((f) => ({ name: f.name, type: T(f.type) })) } : {}), ...(t.enumValues ? { values: t.enumValues.map((e) => e.name) } : {}) };
  }
  const mutations = s.mutationType.fields.filter((f) => isView(f.name)).map(sig);
  saveJson('schema/view-schema.json', {
    note: 'Introspection of /metadata as the API key (Admin), ' + CONTRACT_VERSION + '. `frontendMutations` are the 17 files of twenty-front views/graphql/mutations; `otherMutations` are the rest the server offers for views.',
    frontendMutations: FRONTEND_MUTATIONS, otherMutations: OTHER_MUTATIONS,
    mutations, queries: s.queryType.fields.filter((f) => isView(f.name)).map(sig), types,
    totals: { mutationsOfServer: s.mutationType.fields.length, queriesOfServer: s.queryType.fields.length },
  });
  console.log(`schema: ${mutations.length} view mutations (${FRONTEND_MUTATIONS.length} of the frontend + ${OTHER_MUTATIONS.length}), ${Object.keys(types).length} types`);
};

const partState = async () => {
  setPart('state');
  const slots = await snapshot('key');
  fs.writeFileSync(path.join(SCRATCH, `${LABEL || 'state'}.key.json`), JSON.stringify(slots));
  if (!DRY) saveJson(`state/${LABEL || 'state'}.json`, { label: LABEL, taken: new Date().toISOString(), digest: digestOf(slots), distinctReads: READS.distinct, readsOfTheCorpus: READS.total });
  console.log(`state ${LABEL}: ${Object.keys(slots).length} reads`);
};

const partCleanup = async () => {
  // views of this tool that carry no marker name (a probe that left an unnamed view): --adopt <id>[,<id>]
  for (const id of opt('adopt', '').split(',').filter(Boolean)) { mineViews.add(id); allowed.add(id); owner.set(id, 'admin'); }
 const n = await destroyAll({ scan: true }); console.log(`cleanup: ${n} left`); return n; };


// ---- gestures (Q1, Q3, Q4) ---------------------------------------------------------------------------------------------------------------
const say = (id, x) => console.log(`  ${id}: ${errLine(x)}`);
/** One request of a gesture, recorded, then a checkpoint (hashes; with `full` the 19 reads). */
const step = async (who, id, title, docName, variables, { full = false, tags = [], note } = {}) => {
  const x = await send(who, id, title, docName, variables, { tags, note });
  say(id, x);
  if (!x.err && !DRY) await checkpoint(id, { full, note });
  return x;
};
/** The four-key update the frontend sends for a view field (corpus session 02: aggregateOperation, isVisible, position, size). */
const fieldUpdate = (f, patch) => ({ input: { id: f.id, update: { aggregateOperation: f.aggregateOperation ?? null, isVisible: f.isVisible, position: f.position, size: f.size, ...patch } } });
const upField = async (who, id, title, f, patch, opts) => {
  const x = await step(who, id, title, 'UpdateViewField', fieldUpdate(f, patch), opts);
  if (x.data) Object.assign(f, x.data);
  return x;
};
const midpointBefore = (sorted, target) => {
  const i = sorted.findIndex((f) => f.id === target.id);
  return i <= 0 ? target.position - 1 : target.position - (target.position - sorted[i - 1].position) / 2; // computeNewPositionOfDraggedRecord
};

const partGestures = async () => {
  setPart('gestures');
  await discover();
  const A = 'admin';

  // ---- table on person: the whole life of a view -----------------------------------------------------------------------------------------
  const T = await mkView(A, 'G.tbl', { obj: 'person' });
  if (T.view?.viewFields === undefined && !DRY) console.log('  note: createView answered without viewFields');
  await checkpoint('G.tbl.created', { full: true, note: 'after createView + createManyViewFields' });
  const visible = () => sortedFields(T.fields.filter((f) => f.isVisible));
  const f3 = visible()[2];
  if (f3 || DRY) {
    const hid = f3 ?? { id: fresh(), position: 3, size: 100, isVisible: true, aggregateOperation: null };
    await upField(A, 'G.field.hide', 'hide a column (UpdateViewField isVisible false)', hid, { isVisible: false }, { full: true, tags: ['hide'] });
    await upField(A, 'G.field.show', 'show the column again', hid, { isVisible: true }, { tags: ['show'] });
  }
  const vs = visible();
  if (vs.length >= 5) {
    // drag a column before another one: one UpdateViewField with the new position (computeNewPositionOfDraggedRecord)
    const moved = vs[4];
    const pos = midpointBefore(vs, vs[1]);
    await upField(A, 'G.field.move-drag', `move a column before the second one: position ${pos} (a fraction)`, moved, { position: pos }, { tags: ['move'] });
    // the menu "move left/right": two UpdateViewField swapping positions, sent together (Promise.all in the frontend)
    const [a, b] = [vs[2], vs[3]];
    const [pa, pb] = [a.position, b.position];
    const [x1, x2] = await Promise.all([
      send(A, 'G.field.move-swap.1', 'swap two columns: first of two concurrent UpdateViewField', 'UpdateViewField', fieldUpdate(a, { position: pb }), { tags: ['move', 'concurrent'] }),
      send(A, 'G.field.move-swap.2', 'swap two columns: second of two concurrent UpdateViewField', 'UpdateViewField', fieldUpdate(b, { position: pa }), { tags: ['move', 'concurrent'] }),
    ]);
    say('G.field.move-swap', x1); say('G.field.move-swap', x2);
    if (x1.data) Object.assign(a, x1.data);
    if (x2.data) Object.assign(b, x2.data);
    await checkpoint('G.field.move-swap', {});
    await upField(A, 'G.field.resize', 'resize a column (size 250)', vs[3], { size: 250 }, { tags: ['resize'] });
    await upField(A, 'G.field.aggregate-set', "set a column's footer aggregate", vs[3], { aggregateOperation: 'COUNT_NOT_EMPTY' }, { tags: ['aggregate'] });
    await upField(A, 'G.field.aggregate-clear', "clear a column's footer aggregate (null)", vs[3], { aggregateOperation: null }, { tags: ['aggregate'] });
  }
  // show a field that has no view field yet: the frontend makes it with createManyViewFields (a new id)
  const have = new Set(T.fields.map((f) => f.fieldMetadataId));
  const absent = Object.values(X.obj.person.f).find((f) => f.isActive && !f.isSystem && !have.has(f.id))?.name;
  if (absent) {
    const last = Math.max(0, ...T.fields.map((f) => f.position));
    const c = await step(A, 'G.field.create-hidden-then-shown', `show a field that has no view field yet (${absent}): createManyViewFields with one input`, 'CreateManyViewFields', { inputs: [{ id: fresh(), fieldMetadataId: F('person', absent), viewId: T.id, isVisible: true, isCanonical: true, size: 100, position: last + 1 }] }, { full: true, tags: ['create'] });
    T.fields.push(...arr(c.data));
  }
  // a lookup column: a second view field on the relation `company`, not canonical, with a target field of the related object
  await step(A, 'G.field.create-lookup', 'add a lookup column (isCanonical false, relationTargetFieldMetadataId)', 'CreateManyViewFields', { inputs: [{ id: fresh(), fieldMetadataId: F('person', 'company'), viewId: T.id, isVisible: true, isCanonical: false, size: 100, position: 99, relationTargetFieldMetadataId: F('company', 'name') }] }, { tags: ['create', 'lookup'] });

  // ---- view properties: one UpdateView each ----------------------------------------------------------------------------------------------
  const upView = (id, title, input, opts) => step(A, id, title, 'UpdateView', { id: T.id, input }, opts);
  await upView('G.view.rename', 'rename a view (UpdateView name)', { name: `${MARK}-${viewNo}-renamed` }, { full: true, tags: ['rename'] });
  await upView('G.view.icon', 'change the icon of a view', { icon: 'IconStar' }, { tags: ['icon'] });
  await upView('G.view.compact-on', 'compact mode on', { isCompact: true }, { tags: ['compact'] });
  await upView('G.view.compact-off', 'compact mode off', { isCompact: false }, { tags: ['compact'] });
  await upView('G.view.open-in', '"open in" as a view option (openRecordIn is in UpdateViewInput, not in the View type)', { openRecordIn: 'RECORD_PAGE' }, { tags: ['open-in'] });
  await upView('G.view.any-field-filter', 'the search-in-all-fields value saved on the view', { anyFieldFilterValue: 'berlin' }, { tags: ['anyFieldFilterValue'] });
  await upView('G.view.any-field-filter-clear', 'the search-in-all-fields value cleared', { anyFieldFilterValue: null }, { tags: ['anyFieldFilterValue'] });
  await upView('G.view.position', 'change the position of a view', { position: 7 }, { tags: ['position'] });
  await upView('G.view.visibility-unlisted', 'visibility UNLISTED (what "only me" sends)', { visibility: 'UNLISTED' }, { full: true, tags: ['visibility'] });
  await upView('G.view.visibility-workspace', 'visibility WORKSPACE again', { visibility: 'WORKSPACE' }, { tags: ['visibility'] });
  await upView('G.view.multi', 'several properties in one UpdateView (name, icon, isCompact)', { name: `${MARK}-${viewNo}-multi`, icon: 'IconList', isCompact: true }, { tags: ['multi'] });
  await upView('G.view.compact-reset', 'compact off again', { isCompact: false });

  // ---- sorts: the frontend creates, then updates, then destroys (useSaveRecordSortsToViewSorts) --------------------------------------------
  const s1 = await step(A, 'G.sort.create', 'add a sort (CreateViewSort, a new id)', 'CreateViewSort', { input: { id: fresh(), fieldMetadataId: F('person', 'jobTitle'), viewId: T.id, direction: 'ASC', subFieldName: null } }, { full: true, tags: ['sort'] });
  if (s1.data) await step(A, 'G.sort.update-direction', 'change the direction (UpdateViewSort)', 'UpdateViewSort', { input: { id: s1.data.id, update: { direction: 'DESC', subFieldName: null } } }, { tags: ['sort'] });
  const [s2, s3] = await Promise.all([
    send(A, 'G.sort.create-two.1', 'two sorts added together: first CreateViewSort', 'CreateViewSort', { input: { id: fresh(), fieldMetadataId: F('person', 'createdAt'), viewId: T.id, direction: 'ASC', subFieldName: null } }, { tags: ['sort', 'concurrent'] }),
    send(A, 'G.sort.create-two.2', 'two sorts added together: second CreateViewSort', 'CreateViewSort', { input: { id: fresh(), fieldMetadataId: F('person', 'name'), viewId: T.id, direction: 'ASC', subFieldName: 'firstName' } }, { tags: ['sort', 'concurrent', 'subFieldName'] }),
  ]);
  say('G.sort.create-two', s2); say('G.sort.create-two', s3);
  await checkpoint('G.sort.create-two', {});
  await Promise.all([s2, s3].filter((s) => s.data).map((s, i) => send(A, `G.sort.destroy-two.${i + 1}`, 'sort removed: DestroyViewSort (two together)', 'DestroyViewSort', { input: { id: s.data.id } }, { tags: ['sort', 'concurrent'] })));
  await checkpoint('G.sort.destroy-two', {});

  // ---- filters ---------------------------------------------------------------------------------------------------------------------------
  const filterIn = (fieldName, value, operand, extra = {}) => ({ id: fresh(), fieldMetadataId: F('person', fieldName), viewId: T.id, value, operand, subFieldName: null, relationTargetFieldMetadataId: null, ...extra });
  const f1 = await step(A, 'G.filter.create', 'add a filter (CreateViewFilter, text, CONTAINS)', 'CreateViewFilter', { input: filterIn('jobTitle', 'engineer', 'CONTAINS') }, { full: true, tags: ['filter'] });
  if (f1.data) {
    await step(A, 'G.filter.update', 'change a filter (UpdateViewFilter value and operand)', 'UpdateViewFilter', { input: { id: f1.data.id, update: { value: 'manager', operand: 'DOES_NOT_CONTAIN', positionInViewFilterGroup: null, viewFilterGroupId: null, subFieldName: null, relationTargetFieldMetadataId: null } } }, { tags: ['filter'] });
    await step(A, 'G.filter.destroy', 'remove a filter (DestroyViewFilter)', 'DestroyViewFilter', { input: { id: f1.data.id } }, { tags: ['filter'] });
  }
  await step(A, 'G.filter.create-relation', 'a relation filter (value is a JSON object of record ids)', 'CreateViewFilter', { input: filterIn('company', { isCurrentWorkspaceMemberSelected: false, selectedRecordIds: [fresh()] }, 'IS') }, { tags: ['filter', 'relation'] });
  await step(A, 'G.filter.create-date', 'a date filter (IS_RELATIVE; value is text)', 'CreateViewFilter', { input: filterIn('createdAt', 'PAST_1_WEEK;;UTC', 'IS_RELATIVE') }, { tags: ['filter', 'date'] });

  // ---- advanced filter: groups, as useSaveRecordFiltersAndGroupFiltersToViewFiltersAndGroupFilters sends them ---------------------------------
  const mkGroup = (id, parent, op, pos) => ({ input: { id, viewId: T.id, parentViewFilterGroupId: parent, logicalOperator: op, positionInViewFilterGroup: pos } });
  const g1 = await step(A, 'G.group.create-root', 'advanced filter: the root group (AND)', 'CreateViewFilterGroup', mkGroup(fresh(), undefined, 'AND', 0), { full: true, tags: ['filterGroup'] });
  const g2 = g1.data ? await step(A, 'G.group.create-child', 'advanced filter: a child group (OR) under the root', 'CreateViewFilterGroup', mkGroup(fresh(), g1.data.id, 'OR', 2), { tags: ['filterGroup', 'nested'] }) : null;
  const inG = async (name, group, field, value, pos) => (group?.data ? step(A, name, `a filter inside a group (positionInViewFilterGroup ${pos})`, 'CreateViewFilter', { input: filterIn(field, value, 'CONTAINS', { viewFilterGroupId: group.data.id, positionInViewFilterGroup: pos }) }, { tags: ['filter', 'filterGroup'] }) : null);
  const fa = await inG('G.group.filter-a', g1, 'jobTitle', 'a', 0);
  const fb = await inG('G.group.filter-b', g1, 'intro', 'b', 1);
  const fc = await inG('G.group.filter-c-in-child', g2, 'jobTitle', 'c', 0);
  if (g1.data) await step(A, 'G.group.update-root', 'change the root group to OR (UpdateViewFilterGroup)', 'UpdateViewFilterGroup', { id: g1.data.id, input: { parentViewFilterGroupId: null, logicalOperator: 'OR', positionInViewFilterGroup: 0 } }, { tags: ['filterGroup'] });
  if (fb?.data) await step(A, 'G.group.destroy-filter-b', 'remove one filter of a group (DestroyViewFilter)', 'DestroyViewFilter', { input: { id: fb.data.id } }, { tags: ['filter'] });
  // the frontend destroys only the group and "mirrors the DB cascade" in its own store: does the server remove the filter inside it?
  if (g2?.data) {
    await step(A, 'G.group.destroy-child-group', 'remove a group that holds a filter: DestroyViewFilterGroup only (the frontend mirrors a cascade)', 'DestroyViewFilterGroup', { id: g2.data.id }, { full: true, tags: ['filterGroup', 'cascade'] });
    if (fc?.data) { const r = await send(A, 'G.group.after-child-destroyed.filter', 'the filter that was in the destroyed group, read by id', 'GetViewFilter', { id: fc.data.id }, { tags: ['cascade', 'read'] }); say('G.group.after-child-destroyed.filter', r); }
    const lf = await send(A, 'G.group.after-child-destroyed.filters', 'all filters of the view after the group went', 'GetViewFilters', { viewId: T.id }, { tags: ['cascade', 'read'] }); say('G.group.after-child-destroyed.filters', lf);
  }
  void fa;

  // ---- duplicate (useCreateViewFromCurrentView with shouldCopyFiltersAndSortsAndAggregate) ----------------------------------------------------
  // T now has: a root group with one filter (a), a sort; copy it as the frontend does: view, fields, groups, filters (ids mapped), sorts
  const Dup = await mkView(A, 'G.dup', { obj: 'person', tag: 'copy', fields: false });
  if (Dup.view || DRY) {
    const mapId = new Map();
    const inputs = T.fields.map((f) => ({ id: fresh(), fieldMetadataId: f.fieldMetadataId, position: f.position, isVisible: f.isVisible, isCanonical: f.isCanonical, size: f.size, aggregateOperation: f.aggregateOperation, viewFieldGroupId: f.viewFieldGroupId, viewId: Dup.id }));
    await step(A, 'G.dup.createManyViewFields', `duplicate: the ${inputs.length} fields of the source, new ids`, 'CreateManyViewFields', { inputs }, { full: true, tags: ['duplicate'] });
    if (g1.data) {
      const ng = fresh(); mapId.set(g1.data.id, ng);
      await step(A, 'G.dup.createViewFilterGroup', 'duplicate: the root group, a new id', 'CreateViewFilterGroup', { input: { id: ng, viewId: Dup.id, parentViewFilterGroupId: undefined, logicalOperator: 'OR', positionInViewFilterGroup: 0 } }, { tags: ['duplicate'] });
    }
    if (fa?.data) await step(A, 'G.dup.createViewFilter', 'duplicate: the filter, a new id, the group id mapped', 'CreateViewFilter', { input: { id: fresh(), fieldMetadataId: fa.data.fieldMetadataId, viewId: Dup.id, value: fa.data.value, operand: fa.data.operand, viewFilterGroupId: mapId.get(fa.data.viewFilterGroupId), positionInViewFilterGroup: fa.data.positionInViewFilterGroup, subFieldName: null, relationTargetFieldMetadataId: null } }, { tags: ['duplicate'] });
    if (s1.data) await step(A, 'G.dup.createViewSort', 'duplicate: the sort, a new id', 'CreateViewSort', { input: { id: fresh(), fieldMetadataId: s1.data.fieldMetadataId, viewId: Dup.id, direction: 'DESC' } }, { tags: ['duplicate'] });
    const back = await send(A, 'G.dup.read-back', 'the duplicate, read whole', 'GetView', { id: Dup.id }, { tags: ['duplicate', 'read'] });
    say('G.dup.read-back', back);
    await step(A, 'G.dup.destroy', 'delete a view as the frontend does: DestroyView (children go with it, see effects)', 'DestroyView', { id: Dup.id }, { full: true, tags: ['destroy'] });
  }

  // ---- board on opportunity ---------------------------------------------------------------------------------------------------------------
  const stage = F('opportunity', 'stage');
  const K = await mkView(A, 'G.kan', { obj: 'opportunity', type: 'KANBAN', mainGroupBy: stage });
  await checkpoint('G.kan.created', { full: true, note: 'after createView KANBAN + createManyViewFields' });
  const groups0 = arr(K.view?.viewGroups);
  console.log(`  G.kan: createView answered ${groups0.length} view groups (the server made them)`);
  for (const [n, fieldName, title] of [['owner', 'owner', 'group by Owner (a relation)'], ['poc', 'pointOfContact', 'group by Point of Contact (a relation)'], ['stage', 'stage', 'group by Stage again']]) {
    await step(A, `G.kan.groupby-${n}`, `board: ${title}: UpdateView mainGroupByFieldMetadataId only (the corpus form)`, 'UpdateView', { id: K.id, input: { mainGroupByFieldMetadataId: F('opportunity', fieldName) } }, { full: n === 'owner', tags: ['groupBy'] });
  }
  const gl = await send(A, 'G.kan.groups-now', 'view groups of the board after the group-by went back to Stage', 'GetViewGroups', { viewId: K.id }, { tags: ['groupBy', 'read'] });
  say('G.kan.groups-now', gl);
  const groups = sortedFields(arr(gl.data));
  if (groups.length >= 3) {
    // hide a group: saveViewGroup sends isVisible, position, fieldValue through updateManyViewGroups
    const g = groups[1];
    await step(A, 'G.kan.group-hide', 'board: hide a group (UpdateManyViewGroups, one input)', 'UpdateManyViewGroups', { inputs: [{ id: g.id, update: { isVisible: false, position: g.position, fieldValue: g.fieldValue } }] }, { full: true, tags: ['group'] });
    await step(A, 'G.kan.group-show', 'board: show it again', 'UpdateManyViewGroups', { inputs: [{ id: g.id, update: { isVisible: true, position: g.position, fieldValue: g.fieldValue } }] }, { tags: ['group'] });
    // reorder: the frontend sends every group whose position changed (saveViewGroups)
    const order = [groups[2], groups[0], groups[1], ...groups.slice(3)];
    await step(A, 'G.kan.group-reorder', 'board: reorder groups (UpdateManyViewGroups, every changed group)', 'UpdateManyViewGroups', { inputs: order.map((gr, i) => ({ id: gr.id, update: { isVisible: gr.isVisible, position: i, fieldValue: gr.fieldValue } })).filter((x, i) => order[i].position !== i) }, { tags: ['group', 'reorder'] });
  }
  await step(A, 'G.kan.group-add', 'board: add a group by hand (CreateManyViewGroups; useAddRecordGroup)', 'CreateManyViewGroups', { inputs: [{ id: fresh(), fieldValue: 'NO_SUCH_STAGE', isVisible: true, position: 99, viewId: K.id }] }, { tags: ['group', 'create'] });
  await step(A, 'G.kan.opt-hide-empty', 'board option: hide empty groups', 'UpdateView', { id: K.id, input: { shouldHideEmptyGroups: true } }, { full: true, tags: ['option'] });
  await step(A, 'G.kan.opt-load-limit', 'board option: groupLoadLimit', 'UpdateView', { id: K.id, input: { groupLoadLimit: 25 } }, { tags: ['option'] });
  await step(A, 'G.kan.opt-tabs', 'board option: show groups as tabs', 'UpdateView', { id: K.id, input: { shouldDisplayGroupsAsTabs: true } }, { tags: ['option'] });
  await step(A, 'G.kan.opt-column-width', 'board option: kanbanColumnWidth', 'UpdateView', { id: K.id, input: { kanbanColumnWidth: 320 } }, { tags: ['option'] });
  await step(A, 'G.kan.opt-aggregate', 'board option: the aggregate of each column (kanbanAggregateOperation + field)', 'UpdateView', { id: K.id, input: { kanbanAggregateOperation: 'SUM', kanbanAggregateOperationFieldMetadataId: F('opportunity', 'amount') } }, { tags: ['option', 'aggregate'] });
  await step(A, 'G.kan.opt-aggregate-clear', 'board option: aggregate cleared', 'UpdateView', { id: K.id, input: { kanbanAggregateOperation: null, kanbanAggregateOperationFieldMetadataId: null } }, { tags: ['option', 'aggregate'] });
  await step(A, 'G.kan.to-table', 'switch the board to a table (type TABLE, mainGroupBy null, icon)', 'UpdateView', { id: K.id, input: { type: 'TABLE', icon: 'IconTable', mainGroupByFieldMetadataId: null } }, { full: true, tags: ['switch'] });
  const gt = await send(A, 'G.kan.groups-after-table', 'view groups after the switch to a table', 'GetViewGroups', { viewId: K.id }, { tags: ['switch', 'read'] });
  say('G.kan.groups-after-table', gt);
  await step(A, 'G.kan.to-board', 'switch the table back to a board (type KANBAN, mainGroupBy Stage)', 'UpdateView', { id: K.id, input: { type: 'KANBAN', icon: 'IconLayoutKanban', mainGroupByFieldMetadataId: stage } }, { full: true, tags: ['switch'] });
  await step(A, 'G.kan.groupby-null', 'remove the group-by (null) while the view stays a board', 'UpdateView', { id: K.id, input: { mainGroupByFieldMetadataId: null } }, { tags: ['groupBy'] });
  await step(A, 'G.kan.destroy', 'destroy the board', 'DestroyView', { id: K.id }, { full: true, tags: ['destroy'] });

  // ---- companies: the same on the other object ---------------------------------------------------------------------------------------------
  const C = await mkView(A, 'G.cmp', { obj: 'company' });
  const cf = sortedFields(C.fields.filter((f) => f.isVisible))[2];
  if (cf) await upField(A, 'G.cmp.field-hide', 'hide a column on a company table', cf, { isVisible: false }, { tags: ['hide'] });
  await step(A, 'G.cmp.destroy', 'destroy the company view', 'DestroyView', { id: C.id }, { tags: ['destroy'] });

  // ---- the table of person last: destroy it ------------------------------------------------------------------------------------------------
  await step(A, 'G.tbl.destroy', 'destroy the table (it holds fields, a sort, a filter group and a filter)', 'DestroyView', { id: T.id }, { full: true, tags: ['destroy'] });
};

// ---- effects (Q3): what goes with a view, what a soft-deleted view looks like ------------------------------------------------------------------
const partEffects = async () => {
  setPart('effects');
  await discover();
  const A = 'admin';
  const stage = F('opportunity', 'stage');

  // E1: a view with a child of every kind, destroyed: which children are still there afterwards?
  const K = await mkView(A, 'E.destroy', { obj: 'opportunity', type: 'KANBAN', mainGroupBy: stage });
  const kids = { viewFields: K.fields.map((f) => f.id), viewGroups: (K.view?.viewGroups ?? []).map((g) => g.id) };
  const mk = async (id, title, doc, vars) => { const x = await send(A, id, title, doc, vars, { tags: ['child'] }); say(id, x); return x.data; };
  const grp = await mk('E.destroy.group', 'a filter group', 'CreateViewFilterGroup', { input: { id: fresh(), viewId: K.id, logicalOperator: 'AND', positionInViewFilterGroup: 0 } });
  const filt = await mk('E.destroy.filter', 'a filter outside any group', 'CreateViewFilter', { input: { id: fresh(), fieldMetadataId: F('opportunity', 'name'), viewId: K.id, value: 'x', operand: 'CONTAINS', subFieldName: null } });
  const filtIn = grp ? await mk('E.destroy.filter-in-group', 'a filter inside the group', 'CreateViewFilter', { input: { id: fresh(), fieldMetadataId: F('opportunity', 'name'), viewId: K.id, value: 'y', operand: 'CONTAINS', viewFilterGroupId: grp.id, positionInViewFilterGroup: 0, subFieldName: null } }) : null;
  const sort = await mk('E.destroy.sort', 'a sort', 'CreateViewSort', { input: { id: fresh(), fieldMetadataId: F('opportunity', 'name'), viewId: K.id, direction: 'ASC' } });
  const vfg = await mk('E.destroy.field-group', 'a view field group', 'CreateViewFieldGroup', { input: { id: fresh(), name: 'eck-group', viewId: K.id, position: 0 } });
  if (vfg && K.fields[0]) await mk('E.destroy.field-in-field-group', 'a view field moved into the field group', 'UpdateViewField', { input: { id: K.fields[0].id, update: { viewFieldGroupId: vfg.id } } });
  const ids = { ...kids, viewFilters: [filt?.id, filtIn?.id].filter(Boolean), viewFilterGroups: [grp?.id].filter(Boolean), viewSorts: [sort?.id].filter(Boolean), viewFieldGroups: [vfg?.id].filter(Boolean) };
  console.log(`  E.destroy: children before: ${Object.entries(ids).map(([k, v]) => `${k} ${v.length}`).join(', ')}`);
  await checkpoint('E.destroy.before', { full: true });
  const d = await step(A, 'E.destroy.view', 'destroyView of a board that has fields, groups, a filter group, filters, a sort and a view field group', 'DestroyView', { id: K.id }, { full: true, tags: ['destroy'] });
  void d;
  const byId = { viewFields: 'GetViewField', viewGroups: 'GetViewGroup', viewFilters: 'GetViewFilter', viewFilterGroups: 'GetViewFilterGroup', viewSorts: 'GetViewSort', viewFieldGroups: 'GetViewFieldGroup' };
  for (const [kind, list] of Object.entries(ids)) {
    for (const [i, id] of list.slice(0, 2).entries()) { allowed.add(id); const x = await send(A, `E.destroy.after.${kind}.${i + 1}`, `${kind} child read by id after its view was destroyed`, byId[kind], { id }, { tags: ['cascade', 'read'] }); say(`E.destroy.after.${kind}`, x); }
  }
  const lists = [['viewFields', 'GetViewFields'], ['viewFilters', 'GetViewFilters'], ['viewFilterGroups', 'GetViewFilterGroups'], ['viewSorts', 'GetViewSorts'], ['viewGroups', 'GetViewGroups'], ['viewFieldGroups', 'GetViewFieldGroups']];
  for (const [kind, doc] of lists) { const x = await send(A, `E.destroy.after.list.${kind}`, `${kind} of the destroyed view, listed by viewId`, doc, { viewId: K.id }, { tags: ['cascade', 'read'] }); say(`E.destroy.after.list.${kind}`, x); }
  const gv = await send(A, 'E.destroy.after.getView', 'the destroyed view read by id', 'GetView', { id: K.id }, { tags: ['read'] });
  say('E.destroy.after.getView', gv);
  const again = await send(A, 'E.destroy.again', 'destroyView of the same view a second time', 'DestroyView', { id: K.id }, { tags: ['destroy'] });
  say('E.destroy.again', again);

  // E2: a soft delete (deleteView): the frontend never sends it; what do the reads show afterwards? (--soft-deletes only: the row cannot be destroyed)
  if (!SOFT) { console.log('  E.soft: not run (--soft-deletes)'); return; }
  const S = await mkView(A, 'E.soft', { obj: 'person', tag: 'soft' });
  const sf = await mk('E.soft.filter', 'a filter', 'CreateViewFilter', { input: { id: fresh(), fieldMetadataId: F('person', 'jobTitle'), viewId: S.id, value: 'q', operand: 'CONTAINS', subFieldName: null } });
  const ss = await mk('E.soft.sort', 'a sort', 'CreateViewSort', { input: { id: fresh(), fieldMetadataId: F('person', 'jobTitle'), viewId: S.id, direction: 'ASC' } });
  await checkpoint('E.soft.before', { full: true });
  const del = await step(A, 'E.soft.delete', 'deleteView (soft delete)', 'DeleteView', { id: S.id }, { full: true, tags: ['soft-delete'] });
  void del;
  const g1 = await send(A, 'E.soft.getView', 'getView of a soft-deleted view', 'GetView', { id: S.id }, { tags: ['soft-delete', 'read'] });
  say('E.soft.getView', g1);
  const lst = await send(A, 'E.soft.list', 'getViews, every view the caller can see (is the soft-deleted one in it?)', 'GetViewList', {}, { tags: ['soft-delete', 'read'], record: false });
  const mine = arr(lst.data).filter((v) => v.id === S.id);
  saveJson('effects/E.soft.list.json', { case: 'E.soft.list', caller: 'admin', totalViews: arr(lst.data).length, ofThisViewInList: mine, note: 'the whole list is large; only the entry of the soft-deleted view and the total are kept' });
  console.log(`  E.soft.list: ${arr(lst.data).length} views, soft-deleted one present: ${mine.length > 0}`);
  const m = await minimal();
  console.log(`  E.soft.minimalMetadata: soft-deleted view listed: ${m.views.some((v) => v.id === S.id)}`);
  for (const [kind, doc, id] of [['filter', 'GetViewFilter', sf?.id], ['sort', 'GetViewSort', ss?.id]]) if (id) { allowed.add(id); const x = await send(A, `E.soft.child-${kind}`, `${kind} of a soft-deleted view, read by id`, doc, { id }, { tags: ['soft-delete', 'read'] }); say(`E.soft.child-${kind}`, x); }
  for (const [kind, doc] of [['fields', 'GetViewFields'], ['filters', 'GetViewFilters'], ['sorts', 'GetViewSorts']]) { const x = await send(A, `E.soft.list-${kind}`, `${kind} of a soft-deleted view, listed by viewId`, doc, { viewId: S.id }, { tags: ['soft-delete', 'read'] }); say(`E.soft.list-${kind}`, x); }
  const up = await send(A, 'E.soft.update', 'updateView (rename) on a soft-deleted view', 'UpdateView', { id: S.id, input: { name: `${MARK}-soft-renamed` } }, { tags: ['soft-delete'] });
  say('E.soft.update', up);
  const del2 = await send(A, 'E.soft.delete-again', 'deleteView on a soft-deleted view', 'DeleteView', { id: S.id }, { tags: ['soft-delete'] });
  say('E.soft.delete-again', del2);
  const upf = S.fields[0] ? await send(A, 'E.soft.update-child', 'updateViewField on a field of a soft-deleted view', 'UpdateViewField', { input: { id: S.fields[0].id, update: { isVisible: false } } }, { tags: ['soft-delete'] }) : null;
  if (upf) say('E.soft.update-child', upf);
  const dst = await step(A, 'E.soft.destroy', 'destroyView of a soft-deleted view', 'DestroyView', { id: S.id }, { full: true, tags: ['soft-delete', 'destroy'] });
  void dst;
  const g2 = await send(A, 'E.soft.getView-after-destroy', 'getView after the soft-deleted view was destroyed', 'GetView', { id: S.id }, { tags: ['read'] });
  say('E.soft.getView-after-destroy', g2);
};

// ---- hashes (Q4) ---------------------------------------------------------------------------------------------------------------------------------
const partHashes = async () => {
  setPart('hashes');
  await discover();
  const A = 'admin';
  const snap = async (id, note) => { const m = await minimal(); saveJson(`hashes/${id}.json`, { case: id, note, hashes: m.hashes }); return m.hashes; };
  const changed = (a, b) => [...new Set([...Object.keys(a), ...Object.keys(b)])].filter((k) => a[k] !== b[k]).sort();
  if (DRY) { console.log('  [dry] hashes: reads, create+destroy, change and change back, refused write'); return; }
  // H1: a control: two full reads with nothing written between them: which of the 19 differ by themselves?
  const s1 = await snapshot('admin');
  const s2 = await snapshot('admin');
  saveJson('hashes/H.control-two-reads.json', { case: 'H.control-two-reads', caller: 'admin', note: 'two full reads of the 19 start-up reads with no write between them', differ: compareSnapshots(s1, s2).filter((x) => !x.same) });
  const h0 = await snap('H.0.start', 'collectionHashes at the start');
  const h0b = await snap('H.0.start-again', 'a second read of FindMinimalMetadata, nothing written');
  console.log(`  H.0: two reads, hashes changed: [${changed(h0, h0b)}]`);
  // H2: create a view and destroy it: does a hash come back?
  const V = await mkView(A, 'H.cd', { obj: 'person', tag: 'hash', fields: false });
  const h1 = await snap('H.1.created', 'after createView (no fields)');
  await send(A, 'H.cd.destroyView', 'destroyView of the view just made', 'DestroyView', { id: V.id }, { tags: ['destroy'] });
  const h2 = await snap('H.2.destroyed', 'after destroyView');
  console.log(`  H.cd: create changed [${changed(h0, h1)}]; destroy back to the start for [${Object.keys(h0).filter((k) => h0[k] === h2[k]).length}] of ${Object.keys(h0).length}; still different: [${changed(h0, h2)}]`);
  saveJson('hashes/H.cd.summary.json', { case: 'H.cd.summary', createChanged: changed(h0, h1), destroyChangedFromStart: changed(h0, h2), destroyChangedFromCreated: changed(h1, h2) });
  // H3: a change and the change back
  const W = await mkView(A, 'H.ab', { obj: 'person', tag: 'hash2', fields: false });
  const a0 = await snap('H.3.before', 'before the rename');
  await send(A, 'H.ab.rename-b', 'rename to B', 'UpdateView', { id: W.id, input: { name: `${MARK}-B` } }, { tags: ['rename'] });
  const a1 = await snap('H.3.renamed', 'after rename to B');
  await send(A, 'H.ab.rename-a', 'rename back to A', 'UpdateView', { id: W.id, input: { name: `${MARK}-${viewNo}-hash2` } }, { tags: ['rename'] });
  const a2 = await snap('H.3.renamed-back', 'after the rename back');
  await send(A, 'H.ab.rename-same', 'rename to the name it already has', 'UpdateView', { id: W.id, input: { name: `${MARK}-${viewNo}-hash2` } }, { tags: ['rename', 'noop'] });
  const a3 = await snap('H.3.noop', 'after an update that changes nothing');
  saveJson('hashes/H.ab.summary.json', { case: 'H.ab.summary', renameChanged: changed(a0, a1), backChangedFromStart: changed(a0, a2), backChangedFromB: changed(a1, a2), noopChanged: changed(a2, a3) });
  console.log(`  H.ab: rename [${changed(a0, a1)}]; back vs start [${changed(a0, a2)}]; noop [${changed(a2, a3)}]`);
  // H4: a refused write
  const bad = await send(A, 'H.refused', 'a refused updateView (unknown field type for type)', 'UpdateView', { id: W.id, input: { mainGroupByFieldMetadataId: F('company', 'name') } }, { tags: ['refused'] });
  say('H.refused', bad);
  const a4 = await snap('H.4.refused', 'after a refused write');
  console.log(`  H.refused: hashes changed [${changed(a3, a4)}]`);
  // H5: each kind of child write moves which collection? (one fresh write of each kind)
  const ex = await mkView(A, 'H.kinds', { obj: 'opportunity', type: 'KANBAN', mainGroupBy: F('opportunity', 'stage'), tag: 'kinds' });
  let prev = await snap('H.5.0', 'after making a board with fields');
  const kinds = [];
  const one = async (label, doc, vars) => { const x = await send(A, `H.kind.${label}`, `one write of kind ${label}`, doc, vars, { tags: ['kind'] }); say(`H.kind.${label}`, x); const h = await snap(`H.5.${label}`, `after ${label}`); kinds.push({ kind: label, error: x.err ? errLine(x) : null, changed: changed(prev, h) }); prev = h; return x.data; };
  await one('updateViewField', 'UpdateViewField', { input: { id: ex.fields[0]?.id ?? fresh(), update: { size: 321 } } });
  const sort = await one('createViewSort', 'CreateViewSort', { input: { id: fresh(), fieldMetadataId: F('opportunity', 'name'), viewId: ex.id, direction: 'ASC' } });
  await one('updateViewSort', 'UpdateViewSort', { input: { id: sort?.id ?? fresh(), update: { direction: 'DESC' } } });
  const fl = await one('createViewFilter', 'CreateViewFilter', { input: { id: fresh(), fieldMetadataId: F('opportunity', 'name'), viewId: ex.id, value: 'z', operand: 'CONTAINS', subFieldName: null } });
  const gr = await one('createViewFilterGroup', 'CreateViewFilterGroup', { input: { id: fresh(), viewId: ex.id, logicalOperator: 'OR', positionInViewFilterGroup: 1 } });
  const grp0 = (await send(A, 'H.kind.groups-read', 'view groups of the board', 'GetViewGroups', { viewId: ex.id }, { tags: ['read'] })).data;
  if (arr(grp0)[0]) await one('updateManyViewGroups', 'UpdateManyViewGroups', { inputs: [{ id: arr(grp0)[0].id, update: { isVisible: false } }] });
  await one('updateView-groupBy', 'UpdateView', { id: ex.id, input: { mainGroupByFieldMetadataId: F('opportunity', 'pointOfContact') } });
  await one('destroyViewFilter', 'DestroyViewFilter', { input: { id: fl?.id ?? fresh() } });
  await one('destroyViewFilterGroup', 'DestroyViewFilterGroup', { id: gr?.id ?? fresh() });
  await one('destroyView', 'DestroyView', { id: ex.id });
  saveJson('hashes/H.kinds.summary.json', { case: 'H.kinds.summary', note: 'which collection hashes (names of MinimalMetadata.collectionHashes) moved after one write of each kind', kinds });
};

// ---- mutations (Q2): every mutation of the server on views, once for real, then the refusals ----------------------------------------------------------
const adopt = (id, who) => { if (typeof id === 'string' && !mineViews.has(id)) { mineViews.add(id); allowed.add(id); owner.set(id, who); if (!DRY) fs.appendFileSync(LEDGER, `${JSON.stringify({ run: RUN, id, who, serverMade: true })}\n`); } };

const partMutations = async () => {
  setPart('mutations');
  await discover();
  const A = 'admin';
  const stage = F('opportunity', 'stage');
  const results = [];
  const run = async (id, title, doc, vars, tags = []) => {
    const x = await send(A, id, title, doc, vars, { tags });
    if (doc === 'CreateView' && x.data?.id) adopt(x.data.id, A);
    results.push({ case: id, doc, outcome: errLine(x) });
    say(id, x);
    return x;
  };

  // ---- fixtures: two ordinary views of this tool (a table on person, a board on opportunity), one more of each object ------------------------------------
  const V = await mkView(A, 'M.fix.table', { obj: 'person', tag: 'fixtureA' });
  const VB = await mkView(A, 'M.fix.table-b', { obj: 'person', tag: 'fixtureB', fields: false });
  const VC = await mkView(A, 'M.fix.company', { obj: 'company', tag: 'fixtureC' });
  const K = await mkView(A, 'M.fix.board', { obj: 'opportunity', type: 'KANBAN', mainGroupBy: stage, tag: 'fixtureK' });
  const vf = V.fields[0];
  const textVf = V.fields.find((f) => f.fieldMetadataId === F('person', 'jobTitle')) ?? V.fields[1];
  const groups = arr(K.view?.viewGroups);
  const s0 = (await run('M.fix.sort', 'a sort to refer to', 'CreateViewSort', { input: { id: fresh(), fieldMetadataId: F('person', 'jobTitle'), viewId: V.id, direction: 'ASC' } }, ['fixture'])).data;
  const f0 = (await run('M.fix.filter', 'a filter to refer to', 'CreateViewFilter', { input: { id: fresh(), fieldMetadataId: F('person', 'jobTitle'), viewId: V.id, value: 'a', operand: 'CONTAINS', subFieldName: null } }, ['fixture'])).data;
  const g0 = (await run('M.fix.group', 'a filter group to refer to', 'CreateViewFilterGroup', { input: { id: fresh(), viewId: V.id, logicalOperator: 'AND', positionInViewFilterGroup: 0 } }, ['fixture'])).data;
  const gB = (await run('M.fix.group-b', 'a filter group of the other person view', 'CreateViewFilterGroup', { input: { id: fresh(), viewId: VB.id, logicalOperator: 'AND', positionInViewFilterGroup: 0 } }, ['fixture'])).data;
  const fg0 = (await run('M.fix.field-group', 'a view field group to refer to', 'CreateViewFieldGroup', { input: { id: fresh(), name: 'eck-fixture', viewId: V.id, position: 0 } }, ['fixture'])).data;
  const before = {};
  if (!DRY) for (const v of [V, VB, VC, K]) { const g = await L.gql(tok(A), D.GetView.query, { id: v.id }, { route: '/metadata', operationName: 'GetView' }); before[v.id] = sha(g.body?.data?.getView); }
  await checkpoint('M.fixtures', { full: true });

  // ---- life: each mutation once, with what the server fills in when a value is left out -------------------------------------------------------------------
  const life = async (id, title, doc, vars, tags = []) => run(`M.life.${id}`, title, doc, vars, ['life', ...tags]);
  const v3 = await life('createView-minimal', 'createView with only the required values: no id, no type, no position', 'CreateView', { input: { name: `${MARK}-min`, icon: 'IconList', objectMetadataId: X.obj.person.id } });
  if (v3.data?.id) {
    const nf = F('person', 'jobTitle');
    const a = await life('createViewField-minimal', 'createViewField with fieldMetadataId and viewId only', 'CreateViewField', { input: { fieldMetadataId: nf, viewId: v3.data.id } });
    await life('createManyViewFields-no-ids', 'createManyViewFields without ids (the server makes them)', 'CreateManyViewFields', { inputs: [F('person', 'intro'), F('person', 'whatsapp')].map((fieldMetadataId) => ({ fieldMetadataId, viewId: v3.data.id, position: 5, size: 120 })) });
    if (a.data) {
      await life('updateViewField-partial', 'updateViewField with one value', 'UpdateViewField', { input: { id: a.data.id, update: { size: 77 } } });
      await life('deleteViewField', 'deleteViewField (soft)', 'DeleteViewField', { input: { id: a.data.id } });
      await life('getViewField-after-delete', 'the field read by id after deleteViewField', 'GetViewField', { id: a.data.id }, ['read']);
      await life('destroyViewField-after-delete', 'destroyViewField of a soft-deleted field', 'DestroyViewField', { input: { id: a.data.id } });
    }
    const b = await life('createViewField-2', 'a second field to destroy while live', 'CreateViewField', { input: { fieldMetadataId: F('person', 'performanceRating'), viewId: v3.data.id, id: fresh() } });
    if (b.data) await life('destroyViewField-live', 'destroyViewField of a live field', 'DestroyViewField', { input: { id: b.data.id } });
    const s = await life('createViewSort-minimal', 'createViewSort without id and direction', 'CreateViewSort', { input: { fieldMetadataId: F('person', 'jobTitle'), viewId: v3.data.id } });
    if (s.data) {
      await life('updateViewSort', 'updateViewSort', 'UpdateViewSort', { input: { id: s.data.id, update: { direction: 'DESC' } } });
      await life('deleteViewSort', 'deleteViewSort (soft)', 'DeleteViewSort', { input: { id: s.data.id } });
      await life('getViewSort-after-delete', 'the sort read by id after deleteViewSort', 'GetViewSort', { id: s.data.id }, ['read']);
      await life('destroyViewSort-after-delete', 'destroyViewSort of a soft-deleted sort', 'DestroyViewSort', { input: { id: s.data.id } });
    }
    const fl = await life('createViewFilter-minimal', 'createViewFilter without id and operand', 'CreateViewFilter', { input: { fieldMetadataId: F('person', 'jobTitle'), viewId: v3.data.id, value: 'x' } });
    if (fl.data) {
      await life('deleteViewFilter', 'deleteViewFilter (soft)', 'DeleteViewFilter', { input: { id: fl.data.id } });
      await life('getViewFilter-after-delete', 'the filter read by id after deleteViewFilter', 'GetViewFilter', { id: fl.data.id }, ['read']);
      await life('destroyViewFilter-after-delete', 'destroyViewFilter of a soft-deleted filter', 'DestroyViewFilter', { input: { id: fl.data.id } });
    }
    const fgm = await life('createViewFilterGroup-minimal', 'createViewFilterGroup with viewId only', 'CreateViewFilterGroup', { input: { viewId: v3.data.id } });
    if (fgm.data) {
      await life('updateViewFilterGroup', 'updateViewFilterGroup', 'UpdateViewFilterGroup', { id: fgm.data.id, input: { logicalOperator: 'OR' } });
      await life('deleteViewFilterGroup', 'deleteViewFilterGroup (soft)', 'DeleteViewFilterGroup', { id: fgm.data.id });
      await life('getViewFilterGroup-after-delete', 'the group read by id after deleteViewFilterGroup', 'GetViewFilterGroup', { id: fgm.data.id }, ['read']);
      await life('destroyViewFilterGroup-after-delete', 'destroyViewFilterGroup of a soft-deleted group', 'DestroyViewFilterGroup', { id: fgm.data.id });
    }
    const vfgm = await life('createViewFieldGroup-minimal', 'createViewFieldGroup with name and viewId', 'CreateViewFieldGroup', { input: { name: 'eck-g', viewId: v3.data.id } });
    await life('createManyViewFieldGroups', 'createManyViewFieldGroups', 'CreateManyViewFieldGroups', { inputs: [{ name: 'eck-g2', viewId: v3.data.id, position: 2 }, { name: 'eck-g3', viewId: v3.data.id, position: 3 }] });
    if (vfgm.data) {
      await life('updateViewFieldGroup', 'updateViewFieldGroup', 'UpdateViewFieldGroup', { input: { id: vfgm.data.id, update: { name: 'eck-g-renamed', isVisible: false } } });
      await life('deleteViewFieldGroup', 'deleteViewFieldGroup (soft)', 'DeleteViewFieldGroup', { input: { id: vfgm.data.id } });
      await life('destroyViewFieldGroup-after-delete', 'destroyViewFieldGroup of a soft-deleted group', 'DestroyViewFieldGroup', { input: { id: vfgm.data.id } });
    }
    await life('deleteView', 'deleteView (soft) of the minimal view', 'DeleteView', { id: v3.data.id });
    await life('destroyView-after-delete', 'destroyView of the soft-deleted view', 'DestroyView', { id: v3.data.id });
  }
  // groups on the board
  const gv = await life('createViewGroup', 'createViewGroup on the board (no id)', 'CreateViewGroup', { input: { fieldValue: 'ECK_EXTRA_1', viewId: K.id } });
  await life('createManyViewGroups-no-ids', 'createManyViewGroups without ids', 'CreateManyViewGroups', { inputs: [{ fieldValue: 'ECK_EXTRA_2', viewId: K.id, position: 20 }, { fieldValue: 'ECK_EXTRA_3', viewId: K.id, position: 21 }] });
  if (gv.data) {
    await life('updateViewGroup', 'updateViewGroup', 'UpdateViewGroup', { input: { id: gv.data.id, update: { isVisible: false, position: 30 } } });
    await life('deleteViewGroup', 'deleteViewGroup (soft)', 'DeleteViewGroup', { input: { id: gv.data.id } });
    await life('getViewGroup-after-delete', 'the group read by id after deleteViewGroup', 'GetViewGroup', { id: gv.data.id }, ['read']);
    await life('destroyViewGroup-after-delete', 'destroyViewGroup of a soft-deleted group', 'DestroyViewGroup', { input: { id: gv.data.id } });
  }
  await life('upsertViewWidget-no-widget', 'upsertViewWidget without widgetId (refused before any lookup)', 'UpsertViewWidget', { input: { view: { type: 'TABLE' } } });
  await checkpoint('M.life.end', { full: true });

  // ---- probes: the refusals -------------------------------------------------------------------------------------------------------------------------------
  const pr = (id, title, doc, vars) => run(`M.probe.${id}`, title, doc, vars, ['probe']);
  const person = X.obj.person.id;
  const base = (extra) => ({ input: { id: fresh(), name: `${MARK}-probe`, icon: 'IconList', objectMetadataId: person, type: 'TABLE', ...extra } });
  const asView = (extra) => { const v = base(extra); mineViews.add(v.input.id); owner.set(v.input.id, A); return v; };
  // createView
  await pr('createView.missing-name', 'createView without name', 'CreateView', { input: { id: fresh(), icon: 'IconList', objectMetadataId: person } });
  await pr('createView.missing-icon', 'createView without icon', 'CreateView', { input: { id: fresh(), name: `${MARK}-p`, objectMetadataId: person } });
  await pr('createView.missing-object', 'createView without objectMetadataId', 'CreateView', { input: { id: fresh(), name: `${MARK}-p`, icon: 'IconList' } });
  await pr('createView.name-number', 'createView with a number as name', 'CreateView', { input: { id: fresh(), name: 5, icon: 'IconList', objectMetadataId: person } });
  await pr('createView.unknown-object', 'createView of an object that does not exist', 'CreateView', asView({ objectMetadataId: fresh() }));
  await pr('createView.object-not-uuid', 'createView with objectMetadataId that is not a uuid', 'CreateView', asView({ objectMetadataId: 'not-a-uuid' }));
  await pr('createView.kanban-no-groupby', 'a KANBAN view without mainGroupByFieldMetadataId', 'CreateView', asView({ objectMetadataId: X.obj.opportunity.id, type: 'KANBAN' }));
  await pr('createView.table-with-groupby', 'a TABLE view with mainGroupByFieldMetadataId', 'CreateView', asView({ objectMetadataId: X.obj.opportunity.id, mainGroupByFieldMetadataId: stage }));
  await pr('createView.kanban-groupby-text', 'a KANBAN view grouped by a text field', 'CreateView', asView({ objectMetadataId: X.obj.opportunity.id, type: 'KANBAN', mainGroupByFieldMetadataId: F('opportunity', 'name') }));
  await pr('createView.kanban-groupby-other-object', 'a KANBAN view grouped by a field of another object', 'CreateView', asView({ objectMetadataId: X.obj.opportunity.id, type: 'KANBAN', mainGroupByFieldMetadataId: F('company', 'name') }));
  await pr('createView.second-index', 'a second view with key INDEX on person', 'CreateView', asView({ key: 'INDEX' }));
  await pr('createView.duplicate-id', 'createView with the id of a view that exists (this tool\'s)', 'CreateView', { input: { id: V.id, name: `${MARK}-dupid`, icon: 'IconList', objectMetadataId: person } });
  await pr('createView.same-name', 'createView with the name of an existing view', 'CreateView', asView({ name: V.view?.name ?? `${MARK}-1` }));
  await pr('createView.empty-name', 'createView with an empty name', 'CreateView', asView({ name: '' }));
  await pr('createView.position-taken', 'createView with the position of an existing view', 'CreateView', asView({ position: V.view?.position ?? 0 }));
  await pr('createView.bad-type', 'createView with a type that is not in the enum', 'CreateView', asView({ type: 'BOARD' }));
  await pr('createView.bad-visibility', 'createView with a visibility that is not in the enum', 'CreateView', asView({ visibility: 'PRIVATE' }));
  await pr('createView.unknown-input-field', 'createView with an input field that does not exist', 'CreateView', asView({ foo: 1 }));
  await pr('createView.calendar-no-field', 'a CALENDAR view without calendarFieldMetadataId', 'CreateView', asView({ type: 'CALENDAR' }));
  // updateView
  await pr('updateView.unknown-id', 'updateView of an id no view has', 'UpdateView', { id: fresh(), input: { name: 'x' } });
  await pr('updateView.id-not-uuid', 'updateView with an id that is not a uuid', 'UpdateView', { id: probe('not-a-uuid'), input: { name: 'x' } });
  await pr('updateView.empty-input', 'updateView with an empty input', 'UpdateView', { id: V.id, input: {} });
  await pr('updateView.isCompact-string', 'updateView with a string for isCompact', 'UpdateView', { id: V.id, input: { isCompact: 'yes' } });
  await pr('updateView.table-to-kanban-no-groupby', 'a table made a KANBAN without a group-by', 'UpdateView', { id: V.id, input: { type: 'KANBAN' } });
  await pr('updateView.type-calendar-no-field', 'a table made a CALENDAR without a calendar field', 'UpdateView', { id: V.id, input: { type: 'CALENDAR' } });
  await pr('updateView.groupby-other-object', 'group-by a field of another object', 'UpdateView', { id: K.id, input: { mainGroupByFieldMetadataId: F('company', 'name') } });
  await pr('updateView.groupby-text', 'group-by a text field', 'UpdateView', { id: K.id, input: { mainGroupByFieldMetadataId: F('opportunity', 'name') } });
  await pr('updateView.groupby-unknown', 'group-by a field that does not exist', 'UpdateView', { id: K.id, input: { mainGroupByFieldMetadataId: fresh() } });
  await pr('updateView.name-null', 'name null', 'UpdateView', { id: V.id, input: { name: null } });
  await pr('updateView.name-empty', 'name empty', 'UpdateView', { id: V.id, input: { name: '' } });
  await pr('updateView.position-string', 'position as a string', 'UpdateView', { id: V.id, input: { position: 'first' } });
  await pr('updateView.input-id-differs', 'input.id different from the id argument', 'UpdateView', { id: V.id, input: { id: fresh(), name: `${MARK}-idmix` } });
  await pr('updateView.aggregate-field-unknown', 'kanbanAggregateOperationFieldMetadataId that does not exist', 'UpdateView', { id: K.id, input: { kanbanAggregateOperation: 'SUM', kanbanAggregateOperationFieldMetadataId: fresh() } });
  await pr('updateView.aggregate-sum-on-text', 'SUM over a text field', 'UpdateView', { id: K.id, input: { kanbanAggregateOperation: 'SUM', kanbanAggregateOperationFieldMetadataId: F('opportunity', 'name') } });
  await pr('updateView.bad-visibility', 'visibility not in the enum', 'UpdateView', { id: V.id, input: { visibility: 'PRIVATE' } });
  await pr('updateView.icon-empty', 'icon empty', 'UpdateView', { id: V.id, input: { icon: '' } });
  await pr('updateView.groupLoadLimit-negative', 'groupLoadLimit -1', 'UpdateView', { id: K.id, input: { groupLoadLimit: -1 } });
  await pr('updateView.groupLoadLimit-float', 'groupLoadLimit 2.5 (an Int)', 'UpdateView', { id: K.id, input: { groupLoadLimit: 2.5 } });
  await pr('updateView.kanbanColumnWidth-zero', 'kanbanColumnWidth 0', 'UpdateView', { id: K.id, input: { kanbanColumnWidth: 0 } });
  await pr('updateView.openRecordIn-bad', 'openRecordIn not in the enum', 'UpdateView', { id: V.id, input: { openRecordIn: 'TAB' } });
  // destroyView / deleteView
  await pr('destroyView.unknown-id', 'destroyView of an id no view has', 'DestroyView', { id: fresh() });
  await pr('destroyView.not-uuid', 'destroyView with an id that is not a uuid', 'DestroyView', { id: probe('not-a-uuid') });
  await pr('destroyView.empty-id', 'destroyView with an empty id', 'DestroyView', { id: probe('') });
  await pr('deleteView.unknown-id', 'deleteView of an id no view has', 'DeleteView', { id: fresh() });
  // view fields
  const free = (n) => F('person', n);
  await pr('createViewField.unknown-view', 'createViewField on a view that does not exist', 'CreateViewField', { input: { fieldMetadataId: free('intro'), viewId: probeView() } });
  await pr('createViewField.unknown-field', 'createViewField of a field that does not exist', 'CreateViewField', { input: { fieldMetadataId: fresh(), viewId: V.id } });
  await pr('createViewField.other-object-field', 'createViewField of a field of another object', 'CreateViewField', { input: { fieldMetadataId: F('company', 'name'), viewId: V.id } });
  await pr('createViewField.same-field-canonical', 'the same field twice in one view (isCanonical true)', 'CreateViewField', { input: { fieldMetadataId: vf?.fieldMetadataId ?? free('name'), viewId: V.id, isCanonical: true } });
  await pr('createViewField.same-field-noncanonical', 'the same field twice in one view (isCanonical false)', 'CreateViewField', { input: { fieldMetadataId: vf?.fieldMetadataId ?? free('name'), viewId: V.id, isCanonical: false } });
  await pr('createViewField.position-taken', 'a new field at a position another field has', 'CreateViewField', { input: { fieldMetadataId: free('workPreference'), viewId: V.id, position: vf?.position ?? 0 } });
  await pr('createViewField.size-negative', 'size -5', 'CreateViewField', { input: { fieldMetadataId: free('performanceRating'), viewId: V.id, size: -5 } });
  await pr('createViewField.size-string', 'size as a string', 'CreateViewField', { input: { fieldMetadataId: free('whatsapp'), viewId: V.id, size: 'big' } });
  await pr('createViewField.aggregate-sum-on-text', 'a SUM aggregate on a text field', 'CreateViewField', { input: { fieldMetadataId: free('intro'), viewId: V.id, aggregateOperation: 'SUM' } });
  await pr('createViewField.field-group-unknown', 'viewFieldGroupId that does not exist', 'CreateViewField', { input: { fieldMetadataId: free('previousCompanies'), viewId: V.id, viewFieldGroupId: fresh() } });
  await pr('createViewField.missing-view', 'createViewField without viewId', 'CreateViewField', { input: { fieldMetadataId: free('intro') } });
  await pr('createViewField.relation-target-unknown', 'relationTargetFieldMetadataId that does not exist', 'CreateViewField', { input: { fieldMetadataId: free('company'), viewId: V.id, isCanonical: false, relationTargetFieldMetadataId: fresh() } });
  await pr('createViewField.lookup-of-non-relation', 'relationTargetFieldMetadataId on a field that is not a relation', 'CreateViewField', { input: { fieldMetadataId: free('jobTitle'), viewId: V.id, isCanonical: false, relationTargetFieldMetadataId: F('company', 'name') } });
  await pr('createViewField.duplicate-id', 'createViewField with the id of an existing view field', 'CreateViewField', { input: { id: vf?.id ?? fresh(), fieldMetadataId: free('previousCompanies'), viewId: V.id } });
  await pr('createManyViewFields.empty', 'createManyViewFields with no inputs', 'CreateManyViewFields', { inputs: [] });
  await pr('createManyViewFields.valid-and-invalid', 'two inputs: a valid one and one with an unknown field (is the valid one kept?)', 'CreateManyViewFields', { inputs: [{ id: fresh(), fieldMetadataId: free('caredForPets'), viewId: V.id }, { id: fresh(), fieldMetadataId: fresh(), viewId: V.id }] });
  await pr('createManyViewFields.same-field-twice', 'two inputs naming the same new field', 'CreateManyViewFields', { inputs: [{ id: fresh(), fieldMetadataId: free('avatarFile'), viewId: V.id }, { id: fresh(), fieldMetadataId: free('avatarFile'), viewId: V.id }] });
  await pr('createManyViewFields.two-views', 'two inputs for two different views', 'CreateManyViewFields', { inputs: [{ id: fresh(), fieldMetadataId: free('timelineActivities'), viewId: V.id }, { id: fresh(), fieldMetadataId: free('timelineActivities'), viewId: VB.id }] });
  await pr('updateViewField.unknown-id', 'updateViewField of an id no view field has', 'UpdateViewField', { input: { id: fresh(), update: { size: 1 } } });
  await pr('updateViewField.empty-update', 'updateViewField with an empty update', 'UpdateViewField', { input: { id: vf?.id ?? fresh(), update: {} } });
  await pr('updateViewField.size-string', 'size as a string', 'UpdateViewField', { input: { id: vf?.id ?? fresh(), update: { size: 'wide' } } });
  await pr('updateViewField.aggregate-sum-on-text', 'a SUM aggregate on a text column', 'UpdateViewField', { input: { id: textVf?.id ?? fresh(), update: { aggregateOperation: 'SUM' } } });
  await pr('updateViewField.aggregate-bad-enum', 'an aggregate that is not in the enum', 'UpdateViewField', { input: { id: vf?.id ?? fresh(), update: { aggregateOperation: 'MEDIAN' } } });
  await pr('updateViewField.field-group-unknown', 'viewFieldGroupId that does not exist', 'UpdateViewField', { input: { id: vf?.id ?? fresh(), update: { viewFieldGroupId: fresh() } } });
  await pr('updateViewField.position-null', 'position null', 'UpdateViewField', { input: { id: vf?.id ?? fresh(), update: { position: null } } });
  await pr('updateViewField.isVisible-null', 'isVisible null', 'UpdateViewField', { input: { id: vf?.id ?? fresh(), update: { isVisible: null } } });
  await pr('updateViewField.size-negative', 'size -1', 'UpdateViewField', { input: { id: vf?.id ?? fresh(), update: { size: -1 } } });
  await pr('updateViewField.not-uuid', 'updateViewField with an id that is not a uuid', 'UpdateViewField', { input: { id: probe('not-a-uuid'), update: { size: 1 } } });
  await pr('destroyViewField.unknown-id', 'destroyViewField of an id no view field has', 'DestroyViewField', { input: { id: fresh() } });
  await pr('deleteViewField.unknown-id', 'deleteViewField of an id no view field has', 'DeleteViewField', { input: { id: fresh() } });
  // sorts
  await pr('createViewSort.unknown-view', 'createViewSort on a view that does not exist', 'CreateViewSort', { input: { fieldMetadataId: free('jobTitle'), viewId: probeView() } });
  await pr('createViewSort.unknown-field', 'createViewSort of a field that does not exist', 'CreateViewSort', { input: { fieldMetadataId: fresh(), viewId: V.id } });
  await pr('createViewSort.other-object-field', 'createViewSort of a field of another object', 'CreateViewSort', { input: { fieldMetadataId: F('company', 'name'), viewId: V.id } });
  await pr('createViewSort.same-field-twice', 'a second sort on a field that is already sorted', 'CreateViewSort', { input: { fieldMetadataId: free('jobTitle'), viewId: V.id, direction: 'DESC' } });
  await pr('createViewSort.subfield-on-text', 'subFieldName on a text field', 'CreateViewSort', { input: { fieldMetadataId: free('intro'), viewId: V.id, subFieldName: 'firstName' } });
  await pr('createViewSort.subfield-bogus', 'a subFieldName the composite field does not have', 'CreateViewSort', { input: { fieldMetadataId: free('name'), viewId: V.id, subFieldName: 'nope' } });
  await pr('createViewSort.composite-without-subfield', 'a sort on a composite field without subFieldName', 'CreateViewSort', { input: { fieldMetadataId: free('emails'), viewId: V.id } });
  await pr('createViewSort.bad-direction', 'a direction that is not in the enum', 'CreateViewSort', { input: { fieldMetadataId: free('whatsapp'), viewId: V.id, direction: 'UP' } });
  await pr('createViewSort.duplicate-id', 'createViewSort with the id of an existing sort', 'CreateViewSort', { input: { id: s0?.id ?? fresh(), fieldMetadataId: free('whatsapp'), viewId: V.id } });
  await pr('createViewSort.relation-field', 'a sort on a relation field', 'CreateViewSort', { input: { fieldMetadataId: free('company'), viewId: V.id } });
  await pr('updateViewSort.unknown-id', 'updateViewSort of an id no sort has', 'UpdateViewSort', { input: { id: fresh(), update: { direction: 'ASC' } } });
  await pr('updateViewSort.empty-update', 'updateViewSort with an empty update', 'UpdateViewSort', { input: { id: s0?.id ?? fresh(), update: {} } });
  await pr('updateViewSort.direction-null', 'direction null', 'UpdateViewSort', { input: { id: s0?.id ?? fresh(), update: { direction: null } } });
  await pr('updateViewSort.subfield-bogus', 'a subFieldName on a text field', 'UpdateViewSort', { input: { id: s0?.id ?? fresh(), update: { subFieldName: 'nope' } } });
  await pr('destroyViewSort.unknown-id', 'destroyViewSort of an id no sort has', 'DestroyViewSort', { input: { id: fresh() } });
  await pr('deleteViewSort.unknown-id', 'deleteViewSort of an id no sort has', 'DeleteViewSort', { input: { id: fresh() } });
  // filters
  const flt = (extra) => ({ input: { fieldMetadataId: free('jobTitle'), viewId: V.id, value: 'v', operand: 'CONTAINS', subFieldName: null, ...extra } });
  await pr('createViewFilter.unknown-view', 'createViewFilter on a view that does not exist', 'CreateViewFilter', flt({ viewId: probeView() }));
  await pr('createViewFilter.unknown-field', 'createViewFilter of a field that does not exist', 'CreateViewFilter', flt({ fieldMetadataId: fresh() }));
  await pr('createViewFilter.other-object-field', 'createViewFilter of a field of another object', 'CreateViewFilter', flt({ fieldMetadataId: F('company', 'name') }));
  await pr('createViewFilter.missing-value', 'createViewFilter without a value (value is required)', 'CreateViewFilter', { input: { fieldMetadataId: free('jobTitle'), viewId: V.id, operand: 'CONTAINS' } });
  await pr('createViewFilter.operand-omitted', 'createViewFilter without an operand', 'CreateViewFilter', { input: { fieldMetadataId: free('intro'), viewId: V.id, value: 'v' } });
  await pr('createViewFilter.bad-operand', 'an operand that is not in the enum', 'CreateViewFilter', flt({ operand: 'LIKE' }));
  await pr('createViewFilter.contains-on-boolean', 'CONTAINS on a boolean field', 'CreateViewFilter', { input: { fieldMetadataId: F('company', 'visaSponsorship'), viewId: VC.id, value: 'true', operand: 'CONTAINS', subFieldName: null } });
  await pr('createViewFilter.is-before-on-text', 'IS_BEFORE on a text field', 'CreateViewFilter', flt({ operand: 'IS_BEFORE', value: '2026-01-01' }));
  await pr('createViewFilter.is-relative-on-text', 'IS_RELATIVE on a text field', 'CreateViewFilter', flt({ operand: 'IS_RELATIVE', value: 'PAST_1_WEEK;;UTC' }));
  await pr('createViewFilter.is-on-date-with-text', 'IS on a date field with a value that is not a date', 'CreateViewFilter', { input: { fieldMetadataId: free('createdAt'), viewId: V.id, value: 'tomorrow-ish', operand: 'IS', subFieldName: null } });
  await pr('createViewFilter.greater-than-on-text', 'GREATER_THAN_OR_EQUAL on a text field', 'CreateViewFilter', flt({ operand: 'GREATER_THAN_OR_EQUAL', value: '3' }));
  await pr('createViewFilter.is-empty-with-value', 'IS_EMPTY with a value', 'CreateViewFilter', flt({ operand: 'IS_EMPTY', value: 'x' }));
  await pr('createViewFilter.is-empty-null-value', 'IS_EMPTY with value null', 'CreateViewFilter', flt({ operand: 'IS_EMPTY', value: null }));
  await pr('createViewFilter.value-number', 'a number as the value of a text filter', 'CreateViewFilter', flt({ value: 42 }));
  await pr('createViewFilter.value-object', 'an object as the value of a text filter', 'CreateViewFilter', flt({ value: { a: 1 } }));
  await pr('createViewFilter.group-unknown', 'viewFilterGroupId that does not exist', 'CreateViewFilter', flt({ viewFilterGroupId: fresh() }));
  await pr('createViewFilter.group-of-other-view', 'viewFilterGroupId of a group in another view', 'CreateViewFilter', flt({ viewFilterGroupId: gB?.id ?? fresh() }));
  await pr('createViewFilter.subfield-bogus', 'a subFieldName the field does not have', 'CreateViewFilter', { input: { fieldMetadataId: free('name'), viewId: V.id, value: 'v', operand: 'CONTAINS', subFieldName: 'zzz' } });
  await pr('createViewFilter.position-string', 'positionInViewFilterGroup as a string', 'CreateViewFilter', flt({ positionInViewFilterGroup: 'first' }));
  await pr('createViewFilter.duplicate-id', 'createViewFilter with the id of an existing filter', 'CreateViewFilter', flt({ id: f0?.id ?? fresh() }));
  await pr('createViewFilter.relation-no-target', 'a filter on a relation with a value that is not a record selection', 'CreateViewFilter', { input: { fieldMetadataId: free('company'), viewId: V.id, value: 'plain text', operand: 'IS', subFieldName: null } });
  await pr('updateViewFilter.unknown-id', 'updateViewFilter of an id no filter has', 'UpdateViewFilter', { input: { id: fresh(), update: { value: 'z' } } });
  await pr('updateViewFilter.empty-update', 'updateViewFilter with an empty update', 'UpdateViewFilter', { input: { id: f0?.id ?? fresh(), update: {} } });
  await pr('updateViewFilter.operand-mismatch', 'a text filter made IS_BEFORE', 'UpdateViewFilter', { input: { id: f0?.id ?? fresh(), update: { operand: 'IS_BEFORE' } } });
  await pr('updateViewFilter.other-object-field', 'a filter pointed at a field of another object', 'UpdateViewFilter', { input: { id: f0?.id ?? fresh(), update: { fieldMetadataId: F('company', 'name') } } });
  await pr('updateViewFilter.group-unknown', 'viewFilterGroupId that does not exist', 'UpdateViewFilter', { input: { id: f0?.id ?? fresh(), update: { viewFilterGroupId: fresh() } } });
  await pr('updateViewFilter.value-null', 'value null', 'UpdateViewFilter', { input: { id: f0?.id ?? fresh(), update: { value: null } } });
  await pr('destroyViewFilter.unknown-id', 'destroyViewFilter of an id no filter has', 'DestroyViewFilter', { input: { id: fresh() } });
  await pr('deleteViewFilter.unknown-id', 'deleteViewFilter of an id no filter has', 'DeleteViewFilter', { input: { id: fresh() } });
  // filter groups
  await pr('createViewFilterGroup.unknown-view', 'createViewFilterGroup on a view that does not exist', 'CreateViewFilterGroup', { input: { viewId: probeView() } });
  await pr('createViewFilterGroup.unknown-parent', 'a parent group that does not exist', 'CreateViewFilterGroup', { input: { viewId: V.id, parentViewFilterGroupId: fresh() } });
  await pr('createViewFilterGroup.parent-in-other-view', 'a parent group of another view', 'CreateViewFilterGroup', { input: { viewId: V.id, parentViewFilterGroupId: gB?.id ?? fresh() } });
  await pr('createViewFilterGroup.bad-operator', 'a logicalOperator that is not in the enum', 'CreateViewFilterGroup', { input: { viewId: V.id, logicalOperator: 'XOR' } });
  await pr('createViewFilterGroup.operator-not', 'logicalOperator NOT', 'CreateViewFilterGroup', { input: { viewId: V.id, logicalOperator: 'NOT' } });
  const selfId = fresh();
  await pr('createViewFilterGroup.parent-is-self', 'a group that is its own parent', 'CreateViewFilterGroup', { input: { id: selfId, viewId: V.id, parentViewFilterGroupId: selfId } });
  await pr('createViewFilterGroup.missing-view', 'createViewFilterGroup without viewId', 'CreateViewFilterGroup', { input: { logicalOperator: 'AND' } });
  await pr('createViewFilterGroup.duplicate-id', 'createViewFilterGroup with the id of an existing group', 'CreateViewFilterGroup', { input: { id: g0?.id ?? fresh(), viewId: V.id } });
  await pr('updateViewFilterGroup.unknown-id', 'updateViewFilterGroup of an id no group has', 'UpdateViewFilterGroup', { id: fresh(), input: { logicalOperator: 'OR' } });
  await pr('updateViewFilterGroup.parent-is-self', 'a group made its own parent', 'UpdateViewFilterGroup', { id: g0?.id ?? fresh(), input: { parentViewFilterGroupId: g0?.id ?? fresh() } });
  await pr('updateViewFilterGroup.parent-unknown', 'a parent group that does not exist', 'UpdateViewFilterGroup', { id: g0?.id ?? fresh(), input: { parentViewFilterGroupId: fresh() } });
  await pr('updateViewFilterGroup.empty-input', 'updateViewFilterGroup with an empty input (the default operator AND applies?)', 'UpdateViewFilterGroup', { id: g0?.id ?? fresh(), input: {} });
  await pr('updateViewFilterGroup.input-id-differs', 'input.id different from the id argument', 'UpdateViewFilterGroup', { id: g0?.id ?? fresh(), input: { id: fresh(), logicalOperator: 'OR' } });
  await pr('destroyViewFilterGroup.unknown-id', 'destroyViewFilterGroup of an id no group has', 'DestroyViewFilterGroup', { id: fresh() });
  await pr('destroyViewFilterGroup.not-uuid', 'destroyViewFilterGroup with an id that is not a uuid', 'DestroyViewFilterGroup', { id: probe('not-a-uuid') });
  await pr('deleteViewFilterGroup.unknown-id', 'deleteViewFilterGroup of an id no group has', 'DeleteViewFilterGroup', { id: fresh() });
  // groups of a board
  const gr0 = groups[0];
  await pr('createViewGroup.on-table', 'createViewGroup on a view that is a table (no group-by)', 'CreateViewGroup', { input: { fieldValue: 'X', viewId: V.id } });
  await pr('createViewGroup.unknown-view', 'createViewGroup on a view that does not exist', 'CreateViewGroup', { input: { fieldValue: 'X', viewId: probeView() } });
  await pr('createViewGroup.duplicate-value', 'a second group with a fieldValue the view already has', 'CreateViewGroup', { input: { fieldValue: gr0?.fieldValue ?? 'NEW', viewId: K.id } });
  await pr('createViewGroup.not-an-option', 'a fieldValue that is no option of the field', 'CreateViewGroup', { input: { fieldValue: 'NOT_A_STAGE', viewId: K.id } });
  await pr('createViewGroup.position-taken', 'a group at a position another group has', 'CreateViewGroup', { input: { fieldValue: 'ECK_POS', viewId: K.id, position: gr0?.position ?? 0 } });
  await pr('createViewGroup.missing-value', 'createViewGroup without fieldValue', 'CreateViewGroup', { input: { viewId: K.id } });
  await pr('createViewGroup.duplicate-id', 'createViewGroup with the id of an existing group', 'CreateViewGroup', { input: { id: gr0?.id ?? fresh(), fieldValue: 'ECK_ID', viewId: K.id } });
  await pr('createManyViewGroups.empty', 'createManyViewGroups with no inputs', 'CreateManyViewGroups', { inputs: [] });
  await pr('createManyViewGroups.same-value-twice', 'two inputs with the same new fieldValue', 'CreateManyViewGroups', { inputs: [{ fieldValue: 'ECK_TWICE', viewId: K.id }, { fieldValue: 'ECK_TWICE', viewId: K.id }] });
  await pr('updateViewGroup.unknown-id', 'updateViewGroup of an id no group has', 'UpdateViewGroup', { input: { id: fresh(), update: { isVisible: false } } });
  await pr('updateViewGroup.empty-update', 'updateViewGroup with an empty update', 'UpdateViewGroup', { input: { id: gr0?.id ?? fresh(), update: {} } });
  await pr('updateViewGroup.field-other-object', 'fieldMetadataId of a field of another object', 'UpdateViewGroup', { input: { id: gr0?.id ?? fresh(), update: { fieldMetadataId: F('company', 'name') } } });
  await pr('updateViewGroup.duplicate-value', 'fieldValue of another group of the same view', 'UpdateViewGroup', { input: { id: gr0?.id ?? fresh(), update: { fieldValue: groups[1]?.fieldValue ?? 'X' } } });
  await pr('updateManyViewGroups.empty', 'updateManyViewGroups with no inputs', 'UpdateManyViewGroups', { inputs: [] });
  if (gr0) await pr('updateManyViewGroups.valid-and-unknown', 'two inputs: a valid one and an unknown id (is the valid one applied?)', 'UpdateManyViewGroups', { inputs: [{ id: gr0.id, update: { isVisible: false } }, { id: fresh(), update: { isVisible: false } }] });
  const after = gr0 ? await send(A, 'M.probe.updateManyViewGroups.valid-and-unknown.readback', 'the group of the valid input, read back', 'GetViewGroup', { id: gr0.id }, { tags: ['read'] }) : null;
  if (after) say('M.probe.updateManyViewGroups.valid-and-unknown.readback', after);
  await pr('destroyViewGroup.unknown-id', 'destroyViewGroup of an id no group has', 'DestroyViewGroup', { input: { id: fresh() } });
  await pr('deleteViewGroup.unknown-id', 'deleteViewGroup of an id no group has', 'DeleteViewGroup', { input: { id: fresh() } });
  // field groups
  await pr('createViewFieldGroup.unknown-view', 'createViewFieldGroup on a view that does not exist', 'CreateViewFieldGroup', { input: { name: 'x', viewId: probeView() } });
  await pr('createViewFieldGroup.duplicate-name', 'a second field group with the same name in one view', 'CreateViewFieldGroup', { input: { name: 'eck-fixture', viewId: V.id } });
  await pr('createViewFieldGroup.missing-name', 'createViewFieldGroup without name', 'CreateViewFieldGroup', { input: { viewId: V.id } });
  await pr('updateViewFieldGroup.unknown-id', 'updateViewFieldGroup of an id no group has', 'UpdateViewFieldGroup', { input: { id: fresh(), update: { name: 'y' } } });
  await pr('updateViewFieldGroup.empty-update', 'updateViewFieldGroup with an empty update', 'UpdateViewFieldGroup', { input: { id: fg0?.id ?? fresh(), update: {} } });
  await pr('destroyViewFieldGroup.unknown-id', 'destroyViewFieldGroup of an id no group has', 'DestroyViewFieldGroup', { input: { id: fresh() } });
  await pr('deleteViewFieldGroup.unknown-id', 'deleteViewFieldGroup of an id no group has', 'DeleteViewFieldGroup', { input: { id: fresh() } });
  // widgets: only what is refused before any widget is looked for
  await pr('upsertViewWidget.unknown-widget', 'upsertViewWidget for a widget that does not exist', 'UpsertViewWidget', { input: { widgetId: fresh() } });

  // ---- the fixtures after the probes: did a refused request leave anything behind? ---------------------------------------------------------------------
  const unchanged = {};
  if (!DRY) for (const v of [V, VB, VC, K]) { const g = await L.gql(tok(A), D.GetView.query, { id: v.id }, { route: '/metadata', operationName: 'GetView' }); unchanged[v.id] = { before: before[v.id], after: sha(g.body?.data?.getView), same: before[v.id] === sha(g.body?.data?.getView) }; }
  saveJson('mutations/M.probes.summary.json', { case: 'M.probes.summary', caller: 'admin', note: 'one row per probe: the outcome in one line (code/subCode: message head). `fixturesAfterProbes`: digest of each fixture view before the life block and after the probes (the life block and any probe that succeeded change them).', probes: results, fixturesAfterProbes: unchanged });
  await checkpoint('M.probes.end', { full: true });
  console.log(`mutations: ${results.length} cases; succeeded: ${results.filter((x) => x.outcome === 'ok' && x.case.includes('.probe.')).map((x) => x.case.replace('M.probe.', '')).join(', ') || 'none'}`);
};


// ---- refine (Q2): the view-field probes of `mutations` again, on a view that does not already hold the field ------------------------------------------
// In `mutations` the fixture view held the 14 fields of the source view, so several probes on fields that were already in it ran into "already
// exists" first, and the probes on its first field ran into the rules of the label-identifier field. Here the view starts empty and every probe
// names a field that is not in it.
const partRefine = async () => {
  setPart('mutations');
  await discover();
  const A = 'admin';
  const results = [];
  const run = async (id, title, doc, vars) => { const x = await send(A, `M2.${id}`, title, doc, vars, { tags: ['probe', 'refine'] }); results.push({ case: `M2.${id}`, doc, outcome: errLine(x) }); say(`M2.${id}`, x); return x; };
  const P = await mkView(A, 'M2.fix.table', { obj: 'person', fields: false, tag: 'refineA' });
  const VB = await mkView(A, 'M2.fix.table-b', { obj: 'person', fields: false, tag: 'refineB' });
  const fieldIn = (view, n, pos, extra = {}) => ({ id: fresh(), fieldMetadataId: F('person', n), viewId: view, position: pos, isVisible: true, isCanonical: true, size: 100, ...extra });
  const many = await send(A, 'M2.fix.fields', 'the view starts with the label field and three more', 'CreateManyViewFields', { inputs: [fieldIn(P.id, 'name', 0), fieldIn(P.id, 'jobTitle', 1), fieldIn(P.id, 'intro', 2), fieldIn(P.id, 'performanceRating', 3)] }, { tags: ['fixture'] });
  say('M2.fix.fields', many);
  const by = Object.fromEntries(arr(many.data).map((f) => [f.fieldMetadataId, f]));
  const label = by[F('person', 'name')], job = by[F('person', 'jobTitle')], intro = by[F('person', 'intro')];
  // creation, each on a field the view does not have
  await run('createViewField.size-negative', 'a new field with size -5', 'CreateViewField', { input: fieldIn(P.id, 'whatsapp', 10, { size: -5 }) });
  await run('createViewField.size-zero', 'a new field with size 0', 'CreateViewField', { input: fieldIn(P.id, 'workPreference', 11, { size: 0 }) });
  await run('createViewField.position-taken', 'a new field at the position of jobTitle (1)', 'CreateViewField', { input: fieldIn(P.id, 'phones', 1) });
  await run('createViewField.position-negative', 'a new field at position -3', 'CreateViewField', { input: fieldIn(P.id, 'emails', -3) });
  await run('createViewField.aggregate-sum-on-links', 'SUM aggregate on a LINKS field', 'CreateViewField', { input: fieldIn(P.id, 'linkedinLink', 12, { aggregateOperation: 'SUM' }) });
  await run('createViewField.aggregate-count-on-relation', 'COUNT aggregate on a relation field', 'CreateViewField', { input: fieldIn(P.id, 'caredForPets', 13, { aggregateOperation: 'COUNT' }) });
  await run('createViewField.duplicate-id', 'a new field with the id of an existing view field', 'CreateViewField', { input: fieldIn(P.id, 'previousCompanies', 14, { id: job?.id ?? fresh() }) });
  await run('createViewField.invisible', 'a new field created hidden', 'CreateViewField', { input: fieldIn(P.id, 'company', 15, { isVisible: false }) });
  // the label-identifier field
  await run('label.second-view-label-high', 'the label field alone at position 5', 'CreateViewField', { input: fieldIn(VB.id, 'name', 5) });
  await run('label.field-below-label', 'a field below the label field (position 1 < 5)', 'CreateViewField', { input: fieldIn(VB.id, 'jobTitle', 1) });
  await run('label.update-hide', 'hide the label field', 'UpdateViewField', { input: { id: label?.id ?? fresh(), update: { isVisible: false } } });
  await run('label.update-move-up', 'move the label field to position 10', 'UpdateViewField', { input: { id: label?.id ?? fresh(), update: { position: 10 } } });
  await run('label.update-other-below', 'move another field below the label field (position -1)', 'UpdateViewField', { input: { id: job?.id ?? fresh(), update: { position: -1 } } });
  await run('label.update-size', 'resize the label field', 'UpdateViewField', { input: { id: label?.id ?? fresh(), update: { size: 321 } } });
  // update, on a field that is not the label field
  await run('updateViewField.size-negative', 'size -1', 'UpdateViewField', { input: { id: job?.id ?? fresh(), update: { size: -1 } } });
  await run('updateViewField.position-null', 'position null', 'UpdateViewField', { input: { id: job?.id ?? fresh(), update: { position: null } } });
  await run('updateViewField.isVisible-null', 'isVisible null', 'UpdateViewField', { input: { id: job?.id ?? fresh(), update: { isVisible: null } } });
  await run('updateViewField.aggregate-sum-on-text', 'SUM aggregate on a text field', 'UpdateViewField', { input: { id: intro?.id ?? fresh(), update: { aggregateOperation: 'SUM' } } });
  await run('updateViewField.aggregate-count-true-on-text', 'COUNT_TRUE aggregate on a text field', 'UpdateViewField', { input: { id: intro?.id ?? fresh(), update: { aggregateOperation: 'COUNT_TRUE' } } });
  await run('updateViewField.aggregate-null-after', 'the aggregate cleared again', 'UpdateViewField', { input: { id: intro?.id ?? fresh(), update: { aggregateOperation: null } } });
  const gOther = (await send(A, 'M2.fix.group-other', 'a view field group in the other view', 'CreateViewFieldGroup', { input: { id: fresh(), name: 'eck-other', viewId: VB.id } }, { tags: ['fixture'] })).data;
  await run('updateViewField.group-of-other-view', 'viewFieldGroupId of a group in another view', 'UpdateViewField', { input: { id: job?.id ?? fresh(), update: { viewFieldGroupId: gOther?.id ?? fresh() } } });
  // operands left out: which default does the server pick for each field type?
  for (const n of ['createdAt', 'performanceRating', 'emails', 'workPreference', 'name']) {
    await run(`createViewFilter.operand-default.${n}`, `a filter on ${n} (${X.obj.person.f[n]?.type}) without an operand`, 'CreateViewFilter', { input: { fieldMetadataId: F('person', n), viewId: P.id, value: n === 'createdAt' ? '2026-01-01T00:00:00.000Z' : 'x', ...(n === 'name' ? { subFieldName: 'firstName' } : {}) } });
  }
  await run('createViewFilter.name-without-subfield', 'a filter on the composite name without subFieldName', 'CreateViewFilter', { input: { fieldMetadataId: F('person', 'name'), viewId: P.id, value: 'x', operand: 'CONTAINS' } });
  await run('createViewFilter.workspace-member-variable', 'a relation filter with a variable value', 'CreateViewFilter', { input: { fieldMetadataId: F('person', 'company'), viewId: P.id, value: '{{CURRENT_WORKSPACE_MEMBER}}', operand: 'IS' } });
  saveJson('mutations/M2.probes.summary.json', { case: 'M2.probes.summary', caller: 'admin', note: 'the view-field probes again on a view that did not hold the field (see the comment in the tool), the label-identifier rules, the default operand by field type', probes: results });
  await checkpoint('M2.end', { full: true });
};

// ---- who (Q5): every kind of write by every caller ----------------------------------------------------------------------------------------------------
const CALLER_LIST = ['admin', 'member', 'guest', 'demo', 'key'];

const partWho = async () => {
  setPart('who');
  await discover();
  // what the reference says about each caller: roles and permission flags (read only)
  if (!DRY) {
    const roles = await L.gql(tok('admin'), 'query Roles { getRoles { id label isEditable canUpdateAllSettings canAccessAllTools canReadAllObjectRecords canUpdateAllObjectRecords canSoftDeleteAllObjectRecords canDestroyAllObjectRecords permissionFlags { flag } } }', {}, { route: '/metadata', operationName: 'Roles' });
    saveJson('who/W.roles.json', { case: 'W.roles', caller: 'admin', note: 'the workspace roles and their permission flags (no members)', roles: (roles.body?.data?.getRoles ?? []).map((r) => ({ ...r, permissionFlags: (r.permissionFlags ?? []).map((f) => f.flag) })), errors: roles.body?.errors ?? null });
    const flags = {};
    for (const c of CALLER_LIST.filter((x) => x !== 'key')) {
      const r = await L.gql(tok(c), 'query CurrentFlags { currentUser { id currentUserWorkspace { id permissionFlags } } }', {}, { route: '/metadata', operationName: 'CurrentFlags' });
      flags[c] = { userWorkspaceId: r.body?.data?.currentUser?.currentUserWorkspace?.id ?? null, permissionFlags: r.body?.data?.currentUser?.currentUserWorkspace?.permissionFlags ?? null, errors: r.body?.errors ?? null };
    }
    const kr = await L.gql(tok('key'), 'query KeyRoles { getApiKeyRoles { id label permissionFlags { flag } } }', {}, { route: '/metadata', operationName: 'KeyRoles' });
    flags.key = { roles: (kr.body?.data?.getApiKeyRoles ?? []).map((r) => ({ label: r.label, permissionFlags: (r.permissionFlags ?? []).map((f) => f.flag) })), errors: kr.body?.errors ?? null };
    saveJson('who/W.flags.json', { case: 'W.flags', note: 'what each caller is told: currentUser.currentUserWorkspace.permissionFlags (key: the roles of the key)', callers: flags });
  }
  const results = [];
  const go = async (who, id, title, doc, vars, tags = []) => { const x = await send(who, `W.${id}`, title, doc, vars, { tags: ['who', ...tags] }); results.push({ case: `W.${id}`, caller: who, doc, outcome: errLine(x) }); say(`W.${id}`, x); return x; };
  // a target: made by `maker` with the given visibility and three fields (the label field, jobTitle, intro); every operation of every caller gets a target of its own
  const target = async (maker, vis, tag, key) => {
    const id = newViewId(maker);
    const input = { id, name: `${MARK}-${tag}`, icon: 'IconTable', key: null, type: 'TABLE', objectMetadataId: X.obj.person.id, visibility: vis };
    const x = await go(maker, `t.${key}.createView`, `${maker} makes a ${vis} view (target ${tag})`, 'CreateView', { input }, ['setup']);
    if (x.err) return null;
    const fl = (n, pos) => ({ id: fresh(), fieldMetadataId: F('person', n), viewId: id, position: pos, isVisible: true, isCanonical: true, size: 100 });
    const m = await go(maker, `t.${key}.createManyViewFields`, `${maker} gives it three fields`, 'CreateManyViewFields', { inputs: [fl('name', 0), fl('jobTitle', 1), fl('intro', 2)] }, ['setup']);
    const fields = arr(m.data);
    return { id, maker, vis, job: fields.find((f) => f.fieldMetadataId === F('person', 'jobTitle')) };
  };
  // the operations a caller tries on a target, destroy last
  const ops = async (c, label, t) => {
    if (!t) { results.push({ case: `W.${c}.${label}`, caller: c, outcome: 'no target (it could not be made)' }); return; }
    const p = `${c}.${label}`;
    await go(c, `${p}.read`, `${c} reads the view (getView)`, 'GetView', { id: t.id }, ['read']);
    await go(c, `${p}.rename`, `${c} renames it`, 'UpdateView', { id: t.id, input: { name: `${MARK}-by-${c}` } }, ['update']);
    if (t.job) await go(c, `${p}.field`, `${c} resizes a column (jobTitle) of it`, 'UpdateViewField', { input: { id: t.job.id, update: { size: 211 } } }, ['update']);
    await go(c, `${p}.sort`, `${c} adds a sort to it`, 'CreateViewSort', { input: { id: fresh(), fieldMetadataId: F('person', 'jobTitle'), viewId: t.id, direction: 'ASC' } }, ['create']);
    await go(c, `${p}.filter`, `${c} adds a filter to it`, 'CreateViewFilter', { input: { id: fresh(), fieldMetadataId: F('person', 'jobTitle'), viewId: t.id, value: 'w', operand: 'CONTAINS', subFieldName: null } }, ['create']);
    if (t.vis === 'UNLISTED') await go(c, `${p}.share`, `${c} makes it WORKSPACE-visible`, 'UpdateView', { id: t.id, input: { visibility: 'WORKSPACE' } }, ['update', 'visibility']);
    await go(c, `${p}.destroy`, `${c} destroys it`, 'DestroyView', { id: t.id }, ['destroy']);
  };
  for (const c of CALLER_LIST) {
    console.log(`-- ${c}`);
    // views of its own: WORKSPACE and UNLISTED
    for (const vis of ['WORKSPACE', 'UNLISTED']) {
      const t = await target(c, vis, `own-${c}-${vis.toLowerCase()}`, `own.${c}.${vis.toLowerCase()}`);
      await ops(c, `own-${vis.toLowerCase()}`, t);
    }
    // views of others, one fresh target per kind: Admin's WORKSPACE and UNLISTED, the member's UNLISTED
    if (c !== 'admin') {
      await ops(c, 'admin-workspace', await target('admin', 'WORKSPACE', `aw-for-${c}`, `admin-workspace.for.${c}`));
      await ops(c, 'admin-unlisted', await target('admin', 'UNLISTED', `au-for-${c}`, `admin-unlisted.for.${c}`));
    }
    if (c !== 'member') await ops(c, 'member-unlisted', await target('member', 'UNLISTED', `mu-for-${c}`, `member-unlisted.for.${c}`));
    if (c !== 'member') await ops(c, 'member-workspace', await target('member', 'WORKSPACE', `mw-for-${c}`, `member-workspace.for.${c}`));
  }
  // who sees which of the views: each caller lists the views it can read, one made by each maker and kind left standing
  if (!DRY) {
    const keep = {};
    for (const [maker, vis] of [['admin', 'WORKSPACE'], ['admin', 'UNLISTED'], ['member', 'UNLISTED'], ['member', 'WORKSPACE'], ['guest', 'UNLISTED'], ['demo', 'UNLISTED'], ['key', 'WORKSPACE']]) keep[`${maker}.${vis}`] = await target(maker, vis, `seen-${maker}-${vis.toLowerCase()}`, `seen.${maker}.${vis.toLowerCase()}`);
    const seenBy = {};
    for (const c of CALLER_LIST) {
      const vs = await listViews(c);
      seenBy[c] = (vs ?? []).filter((v) => String(v.name).startsWith(`${MARK}-seen-`)).map((v) => ({ name: v.name.slice(MARK.length + 1), visibility: visibilityOf(v), createdByUserWorkspaceId: v.createdByUserWorkspaceId }));
      console.log(`  ${c} sees ${seenBy[c].length} of ${Object.values(keep).filter(Boolean).length} views left standing`);
    }
    saveJson('who/W.visible.json', { case: 'W.visible', note: 'views made by each maker (admin, member, guest, demo, key) with each visibility they could make; the list of views (getViews) each caller then gets, our `seen-*` views only', made: Object.fromEntries(Object.entries(keep).map(([k, v]) => [k, v ? v.vis : 'not made'])), seenBy });
    // one more kind of read: getView of each by each caller
    for (const c of CALLER_LIST) for (const [k, t] of Object.entries(keep)) if (t) await go(c, `seen.get.${c}.of.${k}`, `${c} reads by id the ${k} view`, 'GetView', { id: t.id }, ['read']);
  }
  saveJson('who/W.summary.json', { case: 'W.summary', note: 'one row per case: caller, outcome in one line', results });
  await checkpoint('W.end', { full: true });
};

// ---- events (Q4): what a second signed-in session is sent while Admin writes ------------------------------------------------------------------------------
const SUBSCRIPTION = 'subscription OnEventSubscription($eventStreamId: String!) {\n  onEventSubscription(eventStreamId: $eventStreamId) {\n    eventStreamId\n    objectRecordEventsWithQueryIds {\n      objectRecordEvent {\n        action\n        objectNameSingular\n        recordId\n        userId\n        workspaceMemberId\n        properties {\n          updatedFields\n          before\n          after\n          diff\n        }\n      }\n      queryIds\n    }\n    metadataEvents {\n      type\n      metadataName\n      recordId\n      updatedCollectionHash\n      properties {\n        updatedFields\n        before\n        after\n        diff\n      }\n    }\n    queueJobEvents {\n      jobId\n      state\n      attemptsMade\n      failedReason\n      progress\n      enqueuedAt\n      startedAt\n      finishedAt\n    }\n    __typename\n  }\n}';

/** Opens the frontend's event subscription (graphql-sse, one connection) as `who`; frames are kept with their time. */
const openStream = async (who) => {
  await L.paceOnce();
  const streamId = uuid();
  const t0 = Date.now();
  const frames = [];
  const body = JSON.stringify({ query: SUBSCRIPTION, operationName: 'OnEventSubscription', variables: { eventStreamId: streamId } });
  const state = { who, streamId, frames, status: null, closed: false, t0 };
  let buf = '';
  state.req = http.request({ host: L.REFERENCE.hostname, port: L.REFERENCE.port, path: '/metadata', method: 'POST', agent: false, headers: { host: L.HOST, origin: L.ORIGIN, accept: 'text/event-stream', 'content-type': 'application/json', 'content-length': Buffer.byteLength(body), authorization: `Bearer ${tok(who)}`, 'x-locale': 'en' } }, (res) => {
    state.status = res.statusCode;
    state.contentType = res.headers['content-type'];
    res.on('data', (c) => {
      buf += c.toString('utf8');
      let i;
      while ((i = buf.indexOf('\n\n')) >= 0) {
        const block = buf.slice(0, i);
        buf = buf.slice(i + 2);
        const ev = { t: Date.now() - t0 };
        for (const line of block.split('\n')) {
          if (line.startsWith(':')) ev.comment = line.slice(1).trim();
          else if (line.startsWith('event:')) ev.event = line.slice(6).trim();
          else if (line.startsWith('data:')) { const d = line.slice(5).trim(); try { ev.data = d === '' ? null : JSON.parse(d); } catch { ev.data = { notJson: d.slice(0, 300) }; } }
        }
        frames.push(ev);
      }
    });
    res.on('end', () => { state.closed = true; });
  });
  state.req.on('error', () => { state.closed = true; });
  state.req.end(body);
  state.close = () => { try { state.req.destroy(); } catch { /* closed */ } };
  return state;
};

const partEvents = async () => {
  setPart('events');
  await discover();
  const A = 'admin';
  if (DRY) { console.log('  [dry] events: streams of member, demo and admin; admin writes; frames recorded'); return; }
  const streams = [];
  for (const who of ['member', 'demo', 'admin']) streams.push(await openStream(who));
  await sleep(3000);
  console.log(`  streams: ${streams.map((s) => `${s.who} status ${s.status}, ${s.frames.length} frames`).join('; ')}`);
  const marks = [];
  const act = async (label, fn) => {
    const t = Date.now();
    const x = await fn();
    await sleep(2500);
    const row = { label, from: streams.map((s) => ({ who: s.who, atSend: t - s.t0 })), counts: Object.fromEntries(streams.map((s) => [s.who, s.frames.filter((f) => f.t >= t - s.t0).length])) };
    marks.push(row);
    console.log(`  ${label}: frames since: ${JSON.stringify(row.counts)}`);
    return x;
  };
  const S = (who, id, title, doc, vars, tags = []) => async () => { const x = await send(who, `V.${id}`, title, doc, vars, { tags: ['events', ...tags] }); say(`V.${id}`, x); return x; };
  const T = await act('createView WORKSPACE (no fields)', async () => mkView(A, 'V.tbl', { obj: 'person', fields: false, tag: 'evt' }));
  const fieldsRes = await act('createManyViewFields', S(A, 'tbl.fields', 'createManyViewFields on the view just made', 'CreateManyViewFields', { inputs: X.src.person.slice(0, 3).map((f) => ({ id: fresh(), fieldMetadataId: f.fieldMetadataId, position: f.position, isVisible: f.isVisible, isCanonical: f.isCanonical, size: f.size, viewId: T.id })) }, ['create']));
  const vfs = arr(fieldsRes.data);
  await act('updateView rename', S(A, 'tbl.rename', 'rename', 'UpdateView', { id: T.id, input: { name: `${MARK}-evt-renamed` } }, ['update']));
  if (vfs[1]) await act('updateViewField hide (a column that is not the label field)', S(A, 'tbl.hide', 'hide a column', 'UpdateViewField', { input: { id: vfs[1].id, update: { isVisible: false } } }, ['update']));
  const srt = await act('createViewSort', S(A, 'tbl.sort', 'add a sort', 'CreateViewSort', { input: { id: fresh(), fieldMetadataId: F('person', 'jobTitle'), viewId: T.id, direction: 'ASC' } }, ['create']));
  if (srt.data) await act('updateViewSort', S(A, 'tbl.sort-update', 'change the sort', 'UpdateViewSort', { input: { id: srt.data.id, update: { direction: 'DESC' } } }, ['update']));
  if (srt.data) await act('destroyViewSort', S(A, 'tbl.sort-destroy', 'remove the sort', 'DestroyViewSort', { input: { id: srt.data.id } }, ['destroy']));
  const grp = await act('createViewFilterGroup', S(A, 'tbl.group', 'filter group', 'CreateViewFilterGroup', { input: { id: fresh(), viewId: T.id, logicalOperator: 'AND', positionInViewFilterGroup: 0 } }, ['create']));
  if (grp.data) {
    await act('createViewFilter in group', S(A, 'tbl.filter', 'filter inside the group', 'CreateViewFilter', { input: { id: fresh(), fieldMetadataId: F('person', 'jobTitle'), viewId: T.id, value: 'e', operand: 'CONTAINS', viewFilterGroupId: grp.data.id, positionInViewFilterGroup: 0, subFieldName: null } }, ['create']));
    await act('destroyViewFilterGroup (cascade)', S(A, 'tbl.group-destroy', 'destroy the group that holds a filter', 'DestroyViewFilterGroup', { id: grp.data.id }, ['destroy', 'cascade']));
  }
  await act('destroyView table', S(A, 'tbl.destroy', 'destroy the table with its fields and sort', 'DestroyView', { id: T.id }, ['destroy']));
  const K = await act('createView KANBAN (the server makes the groups)', async () => mkView(A, 'V.kan', { obj: 'opportunity', type: 'KANBAN', mainGroupBy: F('opportunity', 'stage'), fields: false, tag: 'evtK' }));
  const kg = arr(K.view?.viewGroups)[1];
  if (kg) await act('updateManyViewGroups hide a group', S(A, 'kan.group-hide', 'hide a board group', 'UpdateManyViewGroups', { inputs: [{ id: kg.id, update: { isVisible: false, position: kg.position, fieldValue: kg.fieldValue } }] }, ['update']));
  await act('updateView group-by Owner (groups made again)', S(A, 'kan.groupby', 'change the group-by field', 'UpdateView', { id: K.id, input: { mainGroupByFieldMetadataId: F('opportunity', 'owner') } }, ['update', 'groupBy']));
  await act('destroyView board', S(A, 'kan.destroy', 'destroy the board', 'DestroyView', { id: K.id }, ['destroy']));
  const U = await act('createView UNLISTED by Admin', async () => mkView(A, 'V.unl', { obj: 'person', visibility: 'UNLISTED', fields: false, tag: 'evtU' }));
  await act('updateView on the UNLISTED view', S(A, 'unl.rename', 'rename the UNLISTED view', 'UpdateView', { id: U.id, input: { name: `${MARK}-evtU-renamed` } }, ['update']));
  await act('destroyView UNLISTED', S(A, 'unl.destroy', 'destroy the UNLISTED view', 'DestroyView', { id: U.id }, ['destroy']));
  // a write by someone else: does Admin's own stream, and the others', carry it?
  const M = await act('createView WORKSPACE by the member', async () => {
    const id = newViewId('member');
    return S('member', 'mem.create', 'the member creates a WORKSPACE view', 'CreateView', { input: { id, name: `${MARK}-evtM`, icon: 'IconTable', key: null, type: 'TABLE', objectMetadataId: X.obj.person.id, visibility: 'WORKSPACE' } }, ['create'])().then((x) => ({ ...x, id }));
  });
  if (M.id) await act('destroyView by the member', S('member', 'mem.destroy', 'the member destroys it', 'DestroyView', { id: M.id }, ['destroy']));
  await sleep(2000);
  for (const s of streams) s.close();
  await sleep(500);
  for (const s of streams) {
    const stream = { case: `V.stream.${s.who}`, caller: `${s.who} (${L.CALLERS[s.who].role})`, httpStatus: s.status, contentType: s.contentType ?? null, subscription: SUBSCRIPTION, eventStreamId: '<made by the tool>', frameCount: s.frames.length, frames: s.frames };
    saveJson(`events/V.stream.${s.who}.json`, JSON.parse(JSON.stringify(stream).split(s.streamId).join('<eventStreamId>')));
  }
  saveJson('events/V.marks.json', { case: 'V.marks', note: 'for each write of Admin (or the member), how many frames each stream received from the moment it was sent until 2.5 s later; times are ms since each stream opened', marks });
  await checkpoint('V.end', { full: false });
};

// ---- rest (Q6) --------------------------------------------------------------------------------------------------------------------------------------------
const findId = (b) => { const w = (x) => { if (!x || typeof x !== 'object') return null; if (typeof x.id === 'string') return x.id; for (const v of Object.values(x)) { const r = w(v); if (r) return r; } return null; }; return w(b); };
const partRest = async () => {
  setPart('rest');
  await discover();
  const A = 'admin';
  const results = [];
  const rr = async (who, id, title, method, route, given, { trim = false, tags = [] } = {}) => {
    const body = forRelease(given);
    const idsInRoute = route.match(/[0-9a-f]{8}-[0-9a-f-]{27}/g) ?? [];
    if (method !== 'GET') for (const x of idsInRoute) if (!allowed.has(x)) throw new Error(`${id}: route names ${x}, not an id of this tool`);
    if (body) guard(id, body);
    if (DRY) { console.log(`  [dry] ${method} /rest${route} ${JSON.stringify(body ?? '').slice(0, 160)}`); return { r: { status: 0, body: null }, err: null, id: uuid() }; }
    const r = await L.call({ method, route: `/rest${route}`, token: tok(who), body });
    harvest({ data: r.body });
    // a view made over REST is a view of this tool, whatever the request was: it is destroyed at the end
    if (method === 'POST' && route === '/metadata/views' && typeof r.body?.id === 'string') adopt(r.body.id, who);
    const shown = trim ? { ...r, body: Array.isArray(r.body) ? { _trimmed: true, items: r.body.length } : r.body && typeof r.body === 'object' ? Object.fromEntries(Object.entries(r.body).map(([k, v]) => [k, Array.isArray(v) ? { _trimmed: true, items: v.length } : v && typeof v === 'object' && JSON.stringify(v).length > 4000 ? { _trimmed: true, keys: Object.keys(v).slice(0, 12) } : v])) : r.body } : r;
    L.record(id, who, title, { method, route: `/rest${route}`, ...(body ? { body } : {}) }, shown, undefined, { tags: ['rest', ...tags] });
    const out = { r, err: r.status >= 400 ? r.body : null, id: findId(r.body) };
    results.push({ case: id, caller: who, method, route: route.replace(/[0-9a-f]{8}-[0-9a-f-]{27}/g, ':id'), status: r.status });
    console.log(`  ${id}: ${r.status}`);
    return out;
  };
  // the routes, listed from the controllers (from source, not run) and then one call each on a view of this tool
  const T = await mkView(A, 'R.fix.table', { obj: 'person', tag: 'restT', fields: true });
  const K = await mkView(A, 'R.fix.board', { obj: 'opportunity', type: 'KANBAN', mainGroupBy: F('opportunity', 'stage'), tag: 'restK', fields: false });
  const tId = T.id;
  // views
  const vid = newViewId(A);
  const created = await rr(A, 'R.views.post', 'POST /rest/metadata/views', 'POST', '/metadata/views', { id: vid, name: `${MARK}-rest`, icon: 'IconTable', objectMetadataId: X.obj.person.id, type: 'TABLE', key: null, visibility: 'WORKSPACE' }, { tags: ['create'] });
  await rr(A, 'R.views.get-one', 'GET /rest/metadata/views/:id', 'GET', `/metadata/views/${vid}`, undefined, { tags: ['read'] });
  await rr(A, 'R.views.get-list', 'GET /rest/metadata/views (all views; the body is trimmed)', 'GET', '/metadata/views', undefined, { trim: true, tags: ['read'] });
  await rr(A, 'R.views.get-list-by-object', 'GET /rest/metadata/views?objectMetadataId=<person> (trimmed)', 'GET', `/metadata/views?objectMetadataId=${X.obj.person.id}`, undefined, { trim: true, tags: ['read'] });
  await rr(A, 'R.views.patch', 'PATCH /rest/metadata/views/:id', 'PATCH', `/metadata/views/${vid}`, { name: `${MARK}-rest-renamed` }, { tags: ['update'] });
  await rr(A, 'R.views.patch-empty', 'PATCH /rest/metadata/views/:id with an empty body', 'PATCH', `/metadata/views/${vid}`, {}, { tags: ['update'] });
  await rr(A, 'R.views.patch-unknown', 'PATCH /rest/metadata/views/:id of an id no view has', 'PATCH', `/metadata/views/${fresh()}`, { name: 'x' }, { tags: ['update', 'probe'] });
  await rr(A, 'R.views.post-bad', 'POST /rest/metadata/views without a name', 'POST', '/metadata/views', { id: fresh(), icon: 'IconTable', objectMetadataId: X.obj.person.id }, { tags: ['create', 'probe'] });
  if (SOFT) await rr(A, 'R.views.delete', 'DELETE /rest/metadata/views/:id', 'DELETE', `/metadata/views/${vid}`, undefined, { tags: ['destroy'] });
  const g = await send(A, 'R.views.after-delete.getView', 'getView of the view after the REST calls on it (REST DELETE only with --soft-deletes)', 'GetView', { id: vid }, { tags: ['read'] });
  say('R.views.after-delete.getView', g);
  const lst = await listViews(A);
  console.log(`  after the REST calls: in the list: ${(lst ?? []).some((v) => v.id === vid)}`);
  saveJson('rest/R.views.after-delete.list.json', { case: 'R.views.after-delete.list', caller: 'admin', note: 'the view of the REST calls: is it in getViews', entry: (lst ?? []).filter((v) => v.id === vid), getViewAnswer: g.data ?? null });
  // the children: one POST, PATCH, DELETE each
  const kids = [
    ['viewFields', { fieldMetadataId: F('person', 'intro'), viewId: tId, isVisible: true, size: 100, position: 50 }, { size: 222 }],
    ['viewSorts', { fieldMetadataId: F('person', 'jobTitle'), viewId: tId, direction: 'ASC' }, { direction: 'DESC' }],
    ['viewFilters', { fieldMetadataId: F('person', 'jobTitle'), viewId: tId, value: 'r', operand: 'CONTAINS' }, { value: 'rr' }],
    ['viewFilterGroups', { viewId: tId, logicalOperator: 'AND' }, { logicalOperator: 'OR' }],
    ['viewGroups', { fieldValue: 'ECK_REST', viewId: K.id, position: 40 }, { isVisible: false }],
  ];
  for (const [res, post, patch] of kids) {
    const c = await rr(A, `R.${res}.post`, `POST /rest/metadata/${res}`, 'POST', `/metadata/${res}`, { id: fresh(), ...post }, { tags: ['create'] });
    await rr(A, `R.${res}.get-list`, `GET /rest/metadata/${res} (trimmed)`, 'GET', `/metadata/${res}`, undefined, { trim: true, tags: ['read'] });
    if (c.id) {
      allowed.add(c.id);
      await rr(A, `R.${res}.get-one`, `GET /rest/metadata/${res}/:id`, 'GET', `/metadata/${res}/${c.id}`, undefined, { tags: ['read'] });
      await rr(A, `R.${res}.patch`, `PATCH /rest/metadata/${res}/:id`, 'PATCH', `/metadata/${res}/${c.id}`, patch, { tags: ['update'] });
      if (SOFT) await rr(A, `R.${res}.delete`, `DELETE /rest/metadata/${res}/:id`, 'DELETE', `/metadata/${res}/${c.id}`, undefined, { tags: ['destroy'] });
      const rd = await send(A, `R.${res}.after-delete`, `${res}: the row read by GraphQL after the REST calls on it`, { viewFields: 'GetViewField', viewSorts: 'GetViewSort', viewFilters: 'GetViewFilter', viewFilterGroups: 'GetViewFilterGroup', viewGroups: 'GetViewGroup' }[res], { id: c.id }, { tags: ['read'] });
      say(`R.${res}.after-delete`, rd);
    }
  }
  // a route that does not exist: viewFieldGroups has no controller
  await rr(A, 'R.viewFieldGroups.post', 'POST /rest/metadata/viewFieldGroups (no such controller in the source)', 'POST', '/metadata/viewFieldGroups', { name: 'x', viewId: tId }, { tags: ['probe'] });
  // the key: one cycle on a view of this tool
  if (!DRY) {
    const kid = newViewId('key');
    await rr('key', 'R.key.views.post', 'POST /rest/metadata/views as the API key', 'POST', '/metadata/views', { id: kid, name: `${MARK}-rest-key`, icon: 'IconTable', objectMetadataId: X.obj.person.id, type: 'TABLE', key: null, visibility: 'WORKSPACE' }, { tags: ['create'] });
    if (SOFT) await rr('key', 'R.key.views.delete', 'DELETE /rest/metadata/views/:id as the API key', 'DELETE', `/metadata/views/${kid}`, undefined, { tags: ['destroy'] });
  }
  saveJson('rest/R.summary.json', { case: 'R.summary', note: 'one row per REST call', results });
  await checkpoint('R.end', { full: true });
};

// =====================================================================================================================================
// main
// =====================================================================================================================================
// ---- settle (WP-064 stage 2b-3): what only the live reference settles ----------------------------------------------------------------------------
// (a) the hash row of a plain createManyViewFields on a view that exists; (b) the order of the DELETED events of the cascades other than a
// group-by change made on its own (a switch to a table, the group-by taken away, a filter group that holds two filters, a board that holds
// groups made later, whose positions are not the order they were made in); (c) the physical order of the nested lists after a multi-row write.
// A second session (the member) holds a stream; the frames each write put on it are recorded per case (`settle/<case>.frames.json`).
const listsOf = (v) => Object.fromEntries(['viewFields', 'viewGroups', 'viewFilters', 'viewFilterGroups', 'viewSorts'].map((k) => [k, arr(v?.[k]).map((x) => x.id)]));
const partSettle = async () => {
  setPart('settle');
  await discover();
  const A = 'admin';
  if (DRY) { console.log('  [dry] settle'); return; }
  const stream = await openStream('member');
  await sleep(2500);
  const framesSince = (n) => stream.frames.slice(n).filter((f) => f.event === 'next').map((f) => f.data?.data?.onEventSubscription?.metadataEvents ?? []).filter((e) => e.length);
  const go = async (id, title, docName, variables, { full = false, tags = [] } = {}) => {
    const n = stream.frames.length;
    const x = await step(A, id, title, docName, variables, { full, tags: ['settle', ...tags] });
    await sleep(2200);
    if (!x.err) saveJson(`settle/${id}.frames.json`, { case: id, caller: 'member (Member, a second session)', note: 'the metadataEvents of every frame the second session received after this write (empty frames left out)', frames: framesSince(n) });
    return x;
  };
  const order = async (id, after, viewId) => {
    const r = await L.gql(tok(A), ALLVIEWS.query, ALLVIEWS.variables, { route: '/metadata', operationName: ALLVIEWS.name });
    const lists = listsOf((r.body?.data?.getViews ?? []).find((v) => v.id === viewId));
    saveJson(`settle/${id}.lists.json`, { case: id, after, note: 'the nested lists of the view as FindAllViews answers them (ids, in the order the answer has them)', lists });
    return lists;
  };
  const stage = F('opportunity', 'stage');
  const mkIn = (f, viewId) => ({ id: fresh(), fieldMetadataId: f.fieldMetadataId, position: f.position, isVisible: f.isVisible, isCanonical: f.isCanonical, size: f.size, aggregateOperation: f.aggregateOperation, viewFieldGroupId: f.viewFieldGroupId, viewId });
  const viewInput = (id, tag, obj, type, extra = {}) => { viewNo += 1; return { input: { id, name: `${MARK}-${viewNo}-${tag}`, icon: type === 'KANBAN' ? 'IconLayoutKanban' : 'IconTable', key: null, type, objectMetadataId: X.obj[obj].id, visibility: 'WORKSPACE', ...extra } }; };

  // (a) a plain createManyViewFields on a view that exists
  const T = newViewId(A);
  await go('S.cmvf.createView', 'createView TABLE on person, no fields', 'CreateView', viewInput(T, 'cmvf', 'person', 'TABLE'), { full: true });
  const src = sortedFields(X.src.person);
  await go('S.cmvf.plain', 'createManyViewFields: five fields on the view that exists (a plain one)', 'CreateManyViewFields', { inputs: src.slice(0, 5).map((f) => mkIn(f, T)) }, { full: true });
  await order('S.ord.fields-created', 'S.cmvf.plain', T);
  await go('S.cmvf.one', 'createManyViewFields: one more field, plain (isCanonical true), on a view that has fields', 'CreateManyViewFields', { inputs: [mkIn(src[5], T)] }, { full: true });

  // (b) cascades on a board whose groups were not all made together
  const K = newViewId(A);
  await go('S.cas.createView', 'createView KANBAN with the group-by Stage (the server makes the groups)', 'CreateView', viewInput(K, 'cas', 'opportunity', 'KANBAN', { mainGroupByFieldMetadataId: stage }));
  let late = 0;
  const addLate = (id) => { late += 1; return go(id, 'two groups made by hand (createManyViewGroups): positions -1 and 2.5, after the others', 'CreateManyViewGroups', { inputs: [{ id: fresh(), fieldValue: `LATE_${late}_A`, isVisible: true, position: -1, viewId: K }, { id: fresh(), fieldValue: `LATE_${late}_B`, isVisible: true, position: 2.5, viewId: K }] }); };
  await addLate('S.cas.group-add-1');
  await go('S.cas.groupby-owner', 'group-by Owner: every group destroyed, new ones made', 'UpdateView', { id: K, input: { mainGroupByFieldMetadataId: F('opportunity', 'owner') } });
  await addLate('S.cas.group-add-2');
  await go('S.cas.groupby-null', 'the group-by taken away on a board that holds groups made later', 'UpdateView', { id: K, input: { mainGroupByFieldMetadataId: null } });
  await go('S.cas.groupby-stage', 'group-by Stage again', 'UpdateView', { id: K, input: { mainGroupByFieldMetadataId: stage } });
  await addLate('S.cas.group-add-3');
  await go('S.cas.to-table', 'switch the board to a table: the groups are destroyed', 'UpdateView', { id: K, input: { type: 'TABLE', icon: 'IconTable', mainGroupByFieldMetadataId: null } });
  const back = await go('S.cas.to-board', 'switch the table back to a board with the group-by Stage', 'UpdateView', { id: K, input: { type: 'KANBAN', icon: 'IconLayoutKanban', mainGroupByFieldMetadataId: stage } });
  // (c) a multi-row update: three groups in one UpdateManyViewGroups, in an order that is neither their positions' nor their ids'
  const gs = sortedFields(arr(back.data?.viewGroups));
  if (gs.length >= 5) {
    await order('S.ord.groups-before', 'S.cas.to-board', K);
    await go('S.ord.groups-reorder', 'UpdateManyViewGroups: three groups at once (positions 10, 11 and 5, in the input order third, second, fifth)', 'UpdateManyViewGroups', { inputs: [[gs[2], 10], [gs[1], 11], [gs[4], 5]].map(([g, p]) => ({ id: g.id, update: { isVisible: g.isVisible, position: p, fieldValue: g.fieldValue } })) });
    await order('S.ord.groups-after', 'S.ord.groups-reorder', K);
  }
  await addLate('S.cas.group-add-4');
  await go('S.cas.destroy-board', 'destroyView of a board that holds groups made later', 'DestroyView', { id: K }, { full: true });

  // (b) a filter group that holds two filters
  const T2 = newViewId(A);
  await go('S.cas.tbl.createView', 'createView TABLE on person, no fields', 'CreateView', viewInput(T2, 'cas-tbl', 'person', 'TABLE'));
  const grp = await go('S.cas.fg.create', 'a filter group', 'CreateViewFilterGroup', { input: { id: fresh(), viewId: T2, logicalOperator: 'AND', positionInViewFilterGroup: 0 } });
  if (grp.data) {
    await go('S.cas.fg.filter-1', 'a filter inside the group', 'CreateViewFilter', { input: { id: fresh(), fieldMetadataId: F('person', 'jobTitle'), viewId: T2, value: 'a', operand: 'CONTAINS', viewFilterGroupId: grp.data.id, positionInViewFilterGroup: 0, subFieldName: null } });
    await go('S.cas.fg.filter-2', 'a second filter inside the group', 'CreateViewFilter', { input: { id: fresh(), fieldMetadataId: F('person', 'intro'), viewId: T2, value: 'b', operand: 'CONTAINS', viewFilterGroupId: grp.data.id, positionInViewFilterGroup: 1, subFieldName: null } });
    await go('S.cas.fg.destroy', 'destroyViewFilterGroup of a group that holds two filters', 'DestroyViewFilterGroup', { id: grp.data.id }, { full: true });
  }
  await go('S.cas.tbl.destroy', 'destroyView of the table', 'DestroyView', { id: T2 });
  await sleep(1500);
  stream.close();
};

// ---- frontend (WP-071 stage 7): what the frontend of v2.74.0 sends and the plans above do not ---------------------------------------------------
// `useCreateViewFromCurrentView`, `useSaveCurrentViewFields`, `mapViewSortToCreateViewSortMutationVariables`, `useSaveRecordSortsToViewSorts`,
// `useDeleteRecordTableColumn`: the keys that are null, the label of a column, a sort by a field of a related record, a column destroyed. Each write
// has its answer, the hashes that moved and the frames a second session received, as the settle part.
/** The stream of a second session and `go`: one write, its checkpoint, and the frames that session received. */
const frontendRun = async () => {
  setPart('frontend');
  await discover();
  const A = 'admin';
  const stream = await openStream('member');
  await sleep(2500);
  const framesSince = (n) => stream.frames.slice(n).filter((f) => f.event === 'next').map((f) => f.data?.data?.onEventSubscription?.metadataEvents ?? []).filter((e) => e.length);
  const go = async (id, title, docName, variables, { full = false } = {}) => {
    const n = stream.frames.length;
    const x = await step(A, id, title, docName, variables, { full, tags: ['frontend'] });
    await sleep(2200);
    if (!x.err) saveJson(`frontend/${id}.frames.json`, { case: id, caller: 'member (Member, a second session)', note: 'the metadataEvents of every frame the second session received after this write (empty frames left out)', frames: framesSince(n) });
    return x;
  };
  const viewInput = (id, tag, obj, type, extra = {}) => { viewNo += 1; return { input: { id, name: `${MARK}-${viewNo}-${tag}`, icon: 'IconTable', key: null, type, objectMetadataId: X.obj[obj].id, anyFieldFilterValue: '', presetFilter: null, isPrivate: false, ...extra } }; };
  return { A, stream, go, viewInput };
};
const partFrontend = async () => {
  const { A, stream, go, viewInput } = await frontendRun();
  const fieldIn = (f, viewId, extra = {}) => ({ id: fresh(), fieldMetadataId: f.fieldMetadataId, position: f.position, isVisible: f.isVisible, isCanonical: f.isCanonical, size: f.size, aggregateOperation: f.aggregateOperation, viewFieldGroupId: f.viewFieldGroupId, relationTargetFieldMetadataId: null, relationScope: null, label: null, viewId, ...extra });
  const [companyName, companyEmployees] = [F('company', 'name'), F('company', 'employees')];

  const T = newViewId(A);
  await go('N.tbl.createView', 'the picker makes a table: presetFilter null, no group-by', 'CreateView', viewInput(T, 'tbl', 'person', 'TABLE', { mainGroupByFieldMetadataId: null }), { full: true });
  const src = sortedFields(X.src.person).slice(0, 5);
  const made = arr((await go('N.tbl.createManyViewFields', 'the columns copied: relationTargetFieldMetadataId, relationScope and label null', 'CreateManyViewFields', { inputs: src.map((f) => fieldIn(f, T)) }, { full: true })).data);

  const upd = (f, patch) => ({ input: { id: f.id, update: { aggregateOperation: f.aggregateOperation ?? null, isVisible: f.isVisible, position: f.position, size: f.size, ...patch } } });
  const column = made[2] ?? made[0];
  if (column) {
    await go('N.field.label-set', 'a column gets a label of its own', 'UpdateViewField', upd(column, { label: 'Our label' }), { full: true });
    await go('N.field.label-same', 'the same label again', 'UpdateViewField', upd(column, { label: 'Our label' }));
    await go('N.field.label-spaces', 'a label with spaces around it', 'UpdateViewField', upd(column, { label: '  spaced  ' }));
    await go('N.field.label-empty', 'an empty label', 'UpdateViewField', upd(column, { label: '' }));
    await go('N.field.label-clear', 'the label taken away (null)', 'UpdateViewField', upd(column, { label: null }));
    await go('N.field.label-long', 'a label of 300 characters', 'UpdateViewField', upd(column, { label: 'l'.repeat(300) }));
  }
  const look = arr((await go('N.field.create-lookup-label', 'a column with a field of the related record, labelled', 'CreateManyViewFields', { inputs: [{ id: fresh(), fieldMetadataId: F('person', 'company'), viewId: T, isVisible: true, isCanonical: false, size: 150, position: 20, relationTargetFieldMetadataId: companyName, relationScope: null, label: 'Firm' }] })).data)[0];
  if (look) {
    await go('N.field.lookup-target', 'the column shows another field of the related record', 'UpdateViewField', upd(look, { relationTargetFieldMetadataId: companyEmployees }), { full: true });
    await go('N.field.lookup-target-other-object', 'a field of an object that is not the related one', 'UpdateViewField', upd(look, { relationTargetFieldMetadataId: F('opportunity', 'name') }));
    await go('N.field.lookup-target-null', 'the column shows the related record itself', 'UpdateViewField', upd(look, { relationTargetFieldMetadataId: null }));
    await go('N.field.destroy-lookup', 'the column deleted (useDeleteRecordTableColumn)', 'DestroyViewField', { input: { id: look.id } }, { full: true });
  }
  if (made[4]) {
    await go('N.field.lookup-target-no-relation', 'a target on a column that is no relation', 'UpdateViewField', upd(made[4], { relationTargetFieldMetadataId: companyName }));
    await go('N.field.destroy-plain', 'an ordinary column destroyed', 'DestroyViewField', { input: { id: made[4].id } });
  }
  if (made[0]) await go('N.field.destroy-first', 'the first column destroyed (the label field of the object, when the view has it there)', 'DestroyViewField', { input: { id: made[0].id } });

  const sortIn = (field, extra = {}) => ({ input: { id: fresh(), fieldMetadataId: F('person', field), viewId: T, direction: 'ASC', subFieldName: null, relationTargetFieldMetadataId: null, ...extra } });
  const s1 = await go('N.sort.create', 'a sort: relationTargetFieldMetadataId null', 'CreateViewSort', sortIn('jobTitle'), { full: true });
  if (s1.data) await go('N.sort.update', 'its direction: relationTargetFieldMetadataId null', 'UpdateViewSort', { input: { id: s1.data.id, update: { direction: 'DESC', subFieldName: null, relationTargetFieldMetadataId: null } } });
  const s2 = await go('N.sort.create-relation', 'a sort by a field of the related record', 'CreateViewSort', sortIn('company', { relationTargetFieldMetadataId: companyName }), { full: true });
  if (s2.data) {
    await go('N.sort.update-relation', 'by another field of the related record', 'UpdateViewSort', { input: { id: s2.data.id, update: { direction: 'DESC', subFieldName: null, relationTargetFieldMetadataId: companyEmployees } } });
    await go('N.sort.destroy-relation', 'that sort removed', 'DestroyViewSort', { input: { id: s2.data.id } });
  }
  await go('N.sort.relation-without-target', 'a sort on a relation, no target', 'CreateViewSort', sortIn('company'));
  await go('N.sort.target-other-object', 'a target of an object that is not the related one', 'CreateViewSort', sortIn('company', { relationTargetFieldMetadataId: F('opportunity', 'name') }));
  await go('N.sort.target-no-relation', 'a target on a field that is no relation', 'CreateViewSort', sortIn('intro', { relationTargetFieldMetadataId: companyName }));
  await go('N.filter.create-relation-target', 'a filter on a field of the related record', 'CreateViewFilter', { input: { id: fresh(), fieldMetadataId: F('person', 'company'), viewId: T, value: 'a', operand: 'CONTAINS', subFieldName: null, relationTargetFieldMetadataId: companyName } });

  const Dup = newViewId(A);
  await go('N.dup.createView', 'duplicate: the settings of the source copied, null where it has none', 'CreateView', viewInput(Dup, 'dup', 'person', 'TABLE', { kanbanAggregateOperation: null, kanbanAggregateOperationFieldMetadataId: null, kanbanColumnWidth: null, groupLoadLimit: 8, shouldDisplayGroupsAsTabs: false, mainGroupByFieldMetadataId: null }), { full: true });
  await go('N.dup.preset-update', 'updateView with presetFilter null', 'UpdateView', { id: Dup, input: { presetFilter: null } });

  const K = newViewId(A);
  await go('N.kan.createView', 'the picker makes a board', 'CreateView', viewInput(K, 'kan', 'opportunity', 'KANBAN', { icon: 'IconLayoutKanban', mainGroupByFieldMetadataId: F('opportunity', 'stage') }), { full: true });
  const K2 = newViewId(A);
  await go('N.kan.duplicate', 'a board duplicated with its settings', 'CreateView', viewInput(K2, 'kan-dup', 'opportunity', 'KANBAN', { icon: 'IconLayoutKanban', kanbanAggregateOperation: 'SUM', kanbanAggregateOperationFieldMetadataId: F('opportunity', 'amount'), kanbanColumnWidth: 320, groupLoadLimit: 25, shouldDisplayGroupsAsTabs: true, mainGroupByFieldMetadataId: F('opportunity', 'stage') }), { full: true });
  for (const [id, v] of [['N.kan.destroy-duplicate', K2], ['N.kan.destroy', K], ['N.dup.destroy', Dup], ['N.tbl.destroy', T]]) await go(id, 'the view destroyed', 'DestroyView', { id: v }, { full: id === 'N.tbl.destroy' });
  await sleep(1500);
  stream.close();
};

/** What becomes of the white space of a column's label, and what its longest length counts. */
const partFrontendLabels = async () => {
  const { A, stream, go, viewInput } = await frontendRun();
  const V = newViewId(A);
  await go('N.label.createView', 'a table for the labels', 'CreateView', viewInput(V, 'label', 'person', 'TABLE', { mainGroupByFieldMetadataId: null }));
  const labelled = (label) => ({ inputs: [{ id: fresh(), fieldMetadataId: F('person', 'jobTitle'), viewId: V, isVisible: true, isCanonical: true, size: 150, position: 3, label }] });
  const made = arr((await go('N.label.create-inner-spaces', 'a column made with a label with two spaces inside', 'CreateManyViewFields', labelled('My  title'))).data)[0];
  if (made) {
    const set = (label) => ({ input: { id: made.id, update: { aggregateOperation: null, isVisible: true, position: made.position, size: made.size, label } } });
    await go('N.label.inner-spaces', 'three spaces inside', 'UpdateViewField', set('a   b'));
    await go('N.label.only-spaces', 'spaces only', 'UpdateViewField', set('   '));
    await go('N.label.tab-newline', 'a tab and a line end inside', 'UpdateViewField', set('c\t\nd'));
    await go('N.label.no-break-space', 'a no-break space at the start and inside', 'UpdateViewField', set('\u00a0e\u00a0f'));
    await go('N.label.byte-order-mark', 'U+FEFF at both ends and inside', 'UpdateViewField', set('\ufeffg\ufeffh\ufeff'));
    await go('N.label.next-line', 'U+0085 at both ends and inside', 'UpdateViewField', set('\u0085i\u0085j\u0085'));
    await go('N.label.ideographic-space', 'U+3000 inside', 'UpdateViewField', set('k\u3000l'));
    await go('N.label.zero-width-space', 'U+200B inside', 'UpdateViewField', set('m\u200bn'));
    await go('N.label.sixty-and-spaces', '60 letters and ten spaces', 'UpdateViewField', set(`${'o'.repeat(60)}${' '.repeat(10)}`));
    await go('N.label.sixty-three', '63 letters', 'UpdateViewField', set('p'.repeat(63)));
    await go('N.label.sixty-four', '64 letters', 'UpdateViewField', set('q'.repeat(64)));
    await go('N.label.thirty-one-pairs', '31 letters outside the basic plane and one more', 'UpdateViewField', set(`${'\u{1d400}'.repeat(31)}r`));
    await go('N.label.thirty-two-pairs', '32 letters outside the basic plane', 'UpdateViewField', set('\u{1d400}'.repeat(32)));
  }
  await go('N.label.destroy', 'the view destroyed', 'DestroyView', { id: V });
  await sleep(1500);
  stream.close();
};

/** Filters as `useSaveRecordFiltersAndGroupFiltersToViewFiltersAndGroupFilters` writes them, with and without a field of the related record. */
const partFrontendFilters = async () => {
  const { A, stream, go, viewInput } = await frontendRun();
  const [companyName, companyEmployees] = [F('company', 'name'), F('company', 'employees')];
  const V = newViewId(A);
  await go('N.flt.createView', 'a table for the filters', 'CreateView', viewInput(V, 'flt', 'person', 'TABLE', { mainGroupByFieldMetadataId: null }));
  const filterIn = (field, operand, value, target = null) => ({ input: { id: fresh(), fieldMetadataId: F('person', field), viewId: V, value, operand, subFieldName: null, relationTargetFieldMetadataId: target } });
  const filterUp = (f, operand, value, target = null) => ({ input: { id: f.id, update: { value, operand, positionInViewFilterGroup: null, viewFilterGroupId: null, subFieldName: null, relationTargetFieldMetadataId: target } } });
  const plain = await go('N.flt.create', 'a filter: relationTargetFieldMetadataId null', 'CreateViewFilter', filterIn('jobTitle', 'CONTAINS', 'a'), { full: true });
  if (plain.data) {
    await go('N.flt.update', 'its value: every key the frontend sends', 'UpdateViewFilter', filterUp(plain.data, 'CONTAINS', 'b'));
    await go('N.flt.update-same', 'the same again', 'UpdateViewFilter', filterUp(plain.data, 'CONTAINS', 'b'));
  }
  const rel = await go('N.flt.create-target-number', 'a filter on a number of the related record', 'CreateViewFilter', filterIn('company', 'GREATER_THAN_OR_EQUAL', '10', companyEmployees), { full: true });
  if (rel.data) {
    await go('N.flt.update-target-value', 'its value', 'UpdateViewFilter', filterUp(rel.data, 'GREATER_THAN_OR_EQUAL', '20', companyEmployees));
    await go('N.flt.update-target', 'another field of the related record', 'UpdateViewFilter', filterUp(rel.data, 'CONTAINS', 'x', companyName));
    await go('N.flt.destroy-target', 'that filter removed', 'DestroyViewFilter', { input: { id: rel.data.id } });
  }
  await go('N.flt.target-operand', 'an operand the related field does not take', 'CreateViewFilter', filterIn('company', 'CONTAINS', 'x', companyEmployees));
  await go('N.flt.target-other-object', 'a target of an object that is not the related one', 'CreateViewFilter', filterIn('company', 'CONTAINS', 'x', F('opportunity', 'name')));
  await go('N.flt.target-no-relation', 'a target on a field that is no relation', 'CreateViewFilter', filterIn('intro', 'CONTAINS', 'x', companyName));
  await go('N.flt.destroy', 'the view destroyed', 'DestroyView', { id: V }, { full: true });
  await sleep(1500);
  stream.close();
};

// ---- index (WP-064 stage 2b-3, observed again in 2b-3b): the one sanctioned observation on an INDEX view ---------------------------------------------
// The specification's paragraph (WP-064, stage 2b): on ONE view with key INDEX, each kind of updateView the frontend sends that the corpus does
// not already show (rename, icon, compact, the board options that apply), each immediately written back to its recorded value; never
// destroyView, never a type or visibility change. The view is the default table of the custom object `rocket` ("All Rockets"), an object no
// other part uses. It is the ONLY id this part may name. None of the 38 INDEX views of this workspace is a board, so no board option applies.
//
// Stage 2b-3 (runs ix001, ix002) observed the three kinds and left an override on the view (a rename of an INDEX view is written into
// `overrides` / `universalOverrides`, keyed by the custom application; the base name stays). Stage 2b-3b (the supervisor's decision after the
// first live run) observes them once more, **with a second signed-in session listening to the event stream and the collection hashes read
// after each write**, to settle the event and the hash row of an INDEX write. The override of the first rename is now on the view, so a rename
// and its write-back leave the view exactly as found. Before each probe the tool states the expected after-state (**the view exactly as found:
// GraphQL view and flat row, overrides included, equal beyond `updatedAt`**) and checks it right after the write-back; anything else (another
// key, another value, an error answer, a failed write-back) stops everything at once: the second session is signed out and no further request
// is sent. No attempt is ever made to clear an override. The recordings are `index/I2.*`: the requests (`I2.<kind>`, `I2.<kind>.back`), the
// frames of the second session (`I2.<kind>.events.json`), the hash tokens before, after the probe and after the write-back
// (`I2.<kind>.hashes.json`), the state before each probe (`I2.<kind>.expected.json`) and the proof (`I2.summary.<kinds>.json`).
const INDEX_VIEW = '3d9c59e9-1ed6-48f2-bf86-78ca3adcd425';
const INDEX_ALLOWED_KEYS = new Set(['name', 'icon', 'isCompact']);
const partIndex = async () => {
  setPart('index');
  if (DRY) { console.log('  [dry] index'); return; }
  allowed.add(INDEX_VIEW); // the guard's only exception; deliberately NOT in mineViews: nothing may ever destroy it
  const A = 'admin';
  const kinds = opt('index-kinds', 'rename,icon,compact').split(',');
  let stream = null;
  const stop = async (why) => {
    console.error(`\n*** INDEX VIEW ${INDEX_VIEW}: ${why}\n*** STOPPED: no further request is sent. The view may differ from what it was; its values before are in index/I2.before.json.`);
    try { if (stream) stream.close(); } catch { /* closed */ }
    try { await closeSessions(); } catch { /* the sessions are the tool's own */ }
    process.exit(3);
  };
  const readWhole = async () => {
    const g = await L.gql(tok(A), D.GetView.query, { id: INDEX_VIEW }, { route: '/metadata', operationName: 'GetView' });
    const k = await L.rest(tok('key'), 'GET', `/metadata/views/${INDEX_VIEW}`);
    return { graphql: g.body?.data?.getView ?? null, rest: k.body?.data ?? k.body ?? null, restStatus: k.status };
  };
  const strip = (x) => JSON.parse(JSON.stringify(x ?? null, (k, v) => (k === 'updatedAt' ? undefined : v)));
  /** The expected after-state of a probe and its write-back: the view exactly as found, `updatedAt` excepted; null when it is. */
  const exactlyAsFound = (found, now) => {
    if (JSON.stringify(strip(now.graphql)) !== JSON.stringify(strip(found.graphql))) return 'the GraphQL view is not the view as found (beyond updatedAt)';
    if (JSON.stringify(strip(now.rest)) !== JSON.stringify(strip(found.rest))) return 'the flat row is not the row as found (beyond updatedAt; overrides included)';
    return null;
  };
  const changed = (x, y) => [...new Set([...Object.keys(x), ...Object.keys(y)])].filter((k) => x[k] !== y[k]).sort();
  const key0 = await snapshot('key'); const adm0 = await snapshot('admin');
  const start = await readWhole();
  const v0 = start.graphql;
  if (!v0 || v0.key !== 'INDEX' || v0.type !== 'TABLE' || visibilityOf(v0) !== 'WORKSPACE' || v0.deletedAt) throw new Error(`the view ${INDEX_VIEW} is not a live INDEX table of WORKSPACE visibility: nothing written`);
  saveJson('index/I2.before.json', { case: 'I2.before', note: 'the view as read before the first write of the second observation (stage 2b-3b): GraphQL (ViewFragment, as the frontend reads it) and the flat row (REST); the override of the first rename is on it', view: start.graphql, flatRow: start.rest });
  console.log(`  INDEX view ${INDEX_VIEW}: ${JSON.stringify(v0.name)}, ${v0.type}, ${visibilityOf(v0)}, icon ${v0.icon}, isCompact ${v0.isCompact}; overrides ${JSON.stringify(start.rest?.overrides ?? null)}`);
  // the second signed-in session, listening
  const s2 = await L.signIn(L.CALLERS.admin.email);
  if (!s2.token) throw new Error(`sign-in of the second session failed: ${s2.error}`);
  registerSecret(s2.token); registerSecret(s2.cookie);
  sess.admin2 = s2;
  stream = await openStream('admin2');
  await sleep(3000);
  console.log(`  second session's stream: status ${stream.status}`);
  if (stream.status !== 200) throw new Error('the event stream of the second session did not open: nothing written');
  const framesOf = (from) => JSON.parse(JSON.stringify(stream.frames.slice(from)).split(stream.streamId).join('<eventStreamId>'));
  const all = {
    rename: ['rename', { name: `Rockets (${MARK})` }, { name: v0.name }],
    icon: ['icon', { icon: 'IconStar' }, { icon: v0.icon }],
    compact: ['compact', { isCompact: !v0.isCompact }, { isCompact: v0.isCompact }],
  };
  const probes = kinds.map((k) => all[k]).filter(Boolean);
  const written = [];
  let hashes = (await minimal()).hashes;
  for (const [kind, probe, back] of probes) {
    for (const k of [...Object.keys(probe), ...Object.keys(back)]) if (!INDEX_ALLOWED_KEYS.has(k)) await stop(`the key ${k} is not one of the kinds this part may send`);
    const expectation = { kind, probe, writeBack: back, expect: 'after the write-back the view is exactly as found (I2.before.json): the GraphQL view and the flat row equal beyond updatedAt, overrides / universalOverrides included' };
    saveJson(`index/I2.${kind}.expected.json`, { case: `I2.${kind}.expected`, ...expectation, viewBefore: { graphql: start.graphql, flatRow: start.rest } });
    console.log(`  expected after I2.${kind}: ${expectation.expect}`);
    const from0 = stream.frames.length;
    const w = await send(A, `I2.${kind}`, `updateView ${kind} on the INDEX view (second observation, a second session listening)`, 'UpdateView', { id: INDEX_VIEW, input: probe }, { tags: ['index', kind, 'second-observation'] });
    written.push({ kind, probe: w.err ? `refused: ${errLine(w)}` : 'accepted' });
    say(`I2.${kind}`, w);
    if (w.err) await stop(`the probe ${kind} was answered with an error: ${errLine(w)}`);
    await sleep(2500);
    const from1 = stream.frames.length;
    const afterProbe = (await minimal()).hashes;
    // immediately written back
    const b = await send(A, `I2.${kind}.back`, `updateView ${kind} on the INDEX view: written back to the value read before (second observation)`, 'UpdateView', { id: INDEX_VIEW, input: back }, { tags: ['index', kind, 'back', 'second-observation'] });
    say(`I2.${kind}.back`, b);
    if (b.err || !b.data) await stop(`the write-back of ${kind} was not accepted: ${errLine(b)}`);
    for (const [k, v] of Object.entries(back)) if (b.data[k] !== v) await stop(`the write-back of ${kind} answered ${k}=${JSON.stringify(b.data[k])}, not ${JSON.stringify(v)}`);
    const now = await readWhole();
    const why = exactlyAsFound(start, now);
    if (why) await stop(`after the write-back of ${kind}: ${why}`);
    await sleep(2500);
    const afterBack = (await minimal()).hashes;
    saveJson(`index/I2.${kind}.events.json`, { case: `I2.${kind}.events`, note: 'the frames the second signed-in session received: from just before the probe until its hashes were read (probe), and from the write-back until its hashes were read (back); comment frames are the stream\'s keep-alive', view: INDEX_VIEW, probe: { request: { id: INDEX_VIEW, input: probe }, frames: framesOf(from0).slice(0, from1 - from0) }, back: { request: { id: INDEX_VIEW, input: back }, frames: framesOf(from1) } });
    saveJson(`index/I2.${kind}.hashes.json`, { case: `I2.${kind}.hashes`, note: 'the collection hashes (FindMinimalMetadata) read before the probe, after it, and after the write-back; moved = the collections whose token differs from the read before', before: hashes, afterProbe, afterBack, movedByProbe: changed(hashes, afterProbe), movedByBack: changed(afterProbe, afterBack) });
    console.log(`  I2.${kind}: hashes moved by the probe [${changed(hashes, afterProbe)}], by the write-back [${changed(afterProbe, afterBack)}]; frames with data: probe ${framesOf(from0).slice(0, from1 - from0).filter((f) => f.data).length}, back ${framesOf(from1).filter((f) => f.data).length}`);
    written[written.length - 1].hashesMovedByProbe = changed(hashes, afterProbe);
    written[written.length - 1].hashesMovedByBack = changed(afterProbe, afterBack);
    hashes = afterBack;
  }
  stream.close();
  const key1 = await snapshot('key'); const adm1 = await snapshot('admin');
  const rowsKey = compareSnapshots(key0, key1); const rowsAdm = compareSnapshots(adm0, adm1);
  const okPath = (p) => /updatedAt/.test(p) || /collectionHashes\[i\]\/hash/.test(p);
  const odd = [...rowsKey.map((x) => ({ ...x, who: 'key' })), ...rowsAdm.map((x) => ({ ...x, who: 'admin' }))].filter((x) => !x.same).map((x) => ({ who: x.who, slot: x.slot, differences: x.differences, paths: x.collapsed }));
  const bad = odd.filter((x) => x.paths.some((p) => !okPath(p)));
  for (const o of odd) console.log(`  differs (${o.who}) ${o.slot}: ${o.differences} paths: ${o.paths.join('; ')}`);
  const end = await readWhole();
  saveJson(`index/I2.summary.${kinds.join('-')}.json`, {
    case: `I2.summary.${kinds.join('-')}`, view: INDEX_VIEW, object: 'rocket', note: 'the proof of this run of the second observation: every probe left the view exactly as found (stated before each probe, checked after each write-back); the 19 start-up reads as the key and as admin, before and after, differ only in updatedAt and hash tokens',
    kinds: written, boardOptions: 'none apply: this view, like every INDEX view of the workspace, is a TABLE; the frontend sends board options on boards only',
    viewAtTheEndIsTheViewAsFound: exactlyAsFound(start, end) === null,
    startUpReadsThatDiffer: odd, onlyUpdatedAtAndHashTokens: bad.length === 0,
  });
  console.log(`  proof: every probe left the view exactly as found; start-up reads differ only in updatedAt and hash tokens: ${bad.length === 0}`);
  if (exactlyAsFound(start, end)) throw new Error('the view at the end is not the view as found');
  if (bad.length) throw new Error('a start-up read differs beyond updatedAt and hash tokens');
};

const PARTS = { frontend: partFrontend, 'frontend-filters': partFrontendFilters, 'frontend-labels': partFrontendLabels, settle: partSettle, index: partIndex, schema: partSchema, state: partState, cleanup: partCleanup, gestures: partGestures, mutations: partMutations, effects: partEffects, refine: partRefine, hashes: partHashes, events: partEvents, who: partWho, rest: partRest };
const WRITING = new Set(['frontend', 'frontend-filters', 'frontend-labels', 'settle', 'gestures', 'mutations', 'refine', 'effects', 'hashes', 'events', 'who', 'rest']);
const NEED = { frontend: ['member', 'key'], 'frontend-filters': ['member', 'key'], 'frontend-labels': ['member', 'key'], settle: ['member', 'key'], index: ['key'], refine: ['key'], schema: ['key'], who: ['member', 'guest', 'demo', 'key'], events: ['member', 'demo'], cleanup: ['member', 'guest', 'demo', 'key'], rest: ['key'], state: ['key'], gestures: ['key'], mutations: ['key'], effects: ['key'], hashes: ['key'] };
const ALL = ['schema', 'gestures', 'mutations', 'refine', 'effects', 'hashes', 'events', 'who', 'rest'];

const main = async () => {
  const parts = PART_ARG === 'all' ? ALL : PART_ARG.split(',').filter(Boolean);
  for (const p of parts) if (!PARTS[p]) throw new Error(`unknown part ${p}`);
  const writing = parts.some((p) => WRITING.has(p));
  const need = [...new Set(parts.flatMap((p) => NEED[p] ?? []))];
  console.log(`run ${RUN}: parts ${parts.join(', ')}${DRY ? ' (dry)' : ''}; marker ${MARK}; ${READS.distinct} distinct start-up reads behind the ${READS.total} of the corpus`);
  let leftover = 0;
  let died = null;
  try {
    await openSessions(need);
    if (writing || parts.includes('cleanup')) {
      // a run that died leaves views behind: find and destroy them first (the marker is the prefix `eck-wp064a-`)
      if (parts.includes('cleanup')) { /* done by the part itself */ } else if (!DRY && writing) { const n = await destroyAll({ scan: true }); if (n) throw new Error(`${n} view(s) of an earlier run are still there`); }
    }
    if (writing) await runStart();
    for (const p of parts) { console.log(`-- ${p}`); await PARTS[p](); }
  } catch (e) {
    died = e;
    console.error(`DIED: ${e.stack ?? e}`);
  } finally {
    if (writing && !DRY) { try { leftover = await destroyAll({ scan: true }); } catch (e) { console.error(`clean-up failed: ${e.message}`); leftover = -1; } }
    if (writing) { try { await runEnd(leftover); } catch (e) { console.error(`final state read failed: ${e.message}`); } }
    await closeSessions();
    console.log(`requests ${L.stats.requests}, retries ${L.stats.retries}, failed sign-ins ${L.stats.failedSignIns}, views of this run ${mineViews.size}, left on the reference ${leftover}`);
  }
  if (died || leftover) process.exit(1);
};
process.on('SIGINT', async () => { console.error('interrupted: cleaning up'); try { await destroyAll({ scan: true }); } catch { /* best effort */ } await closeSessions(); process.exit(130); });
main();
