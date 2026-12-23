// WP-064 stage 3, part F: who receives a view event. Observes on the REFERENCE what a subscriber who may NOT read the object of a
// view is sent while another caller makes, renames and destroys a view of that object - a view this tool makes itself.
//
//   node eck/corpus/tools/view-reader-observe.mjs --key-file <the reference's api key> [--out <dir>] [--run <id>] [--per-minute 25]
//
// The subscriber is the demo user (`tim@apple.dev`, role "Object-restricted": `rocket` nothing, doc 14 section 5); the writer is Admin
// (Jane), who reads every object. Both open the event stream as the frontend opens it; Admin's own stream is the control (the writer's
// stream receives its own writes, doc 14 rule 13). Admin then makes ONE TABLE view on `rocket` (WORKSPACE-visible, the minimal input of
// `M.life.createView-minimal`, its id made by this tool and written to the ledger before the request), renames it, and destroys it; the
// frames of both streams after each write are kept. The demo user's `FindAllViews` is read after the create (does the view list show it?).
//
// Rules (the brief of WP-064 stage 3): the tool writes ONLY the view it makes (made, renamed, destroyed - never soft-deleted), nothing on
// any INDEX view, no record, role, member or other metadata; every id a mutation names is checked against the ids this tool made BEFORE the
// request is sent; the run ends with the clean-up (destroy by Admin, then by the key) and the before/after proof: the 19 start-up reads
// as the key and as Admin before the first write and after the clean-up, where only the hash tokens of `FindMinimalMetadata` may
// differ. At most --per-minute requests a minute reach the reference (the shared hit file of perm-lib.mjs counts every tool); at most
// ten failed sign-ins; every session is signed out by its cookie. The key and the tokens are read and kept inside the program, never
// printed or written (the recordings are scrubbed and checked by perm-lib's `record`). Exit 1 when anything of the proof is missing.
import fs from 'node:fs';
import path from 'node:path';
import http from 'node:http';
import { ECK, sleep, CONTRACT_DIR, REFERENCE_URL } from './lib.mjs';
import * as L from './perm-lib.mjs';
import { uuid, viewToolReads, corpusRequests, viewsRead, diffPaths, collapsePaths } from './view-writes-lib.mjs';

const args = process.argv.slice(2);
const opt = (name, dflt) => { const i = args.indexOf(`--${name}`); return i >= 0 ? args[i + 1] : dflt; };
const KEY_FILE = opt('key-file', '');
if (!KEY_FILE) throw new Error('--key-file <the reference api key file> is required');
if (L.LOCAL_TARGET) throw new Error(`this tool observes the reference at ${REFERENCE_URL} only`);
const REC = path.join(CONTRACT_DIR, 'view-writes');
const OUT = path.resolve(opt('out', path.join(REC, 'reader')));
const RUN = opt('run', Math.random().toString(36).slice(2, 7));
const PREFIX = 'eck-wp064c-';
const NAME = `${PREFIX}${RUN}-rocket`;
L.setPerMinute(Number(opt('per-minute', '25')));
L.setOutDir(OUT);

const doc = (file) => JSON.parse(fs.readFileSync(path.join(REC, file), 'utf8')).request.query;
const D = {
  CreateView: doc('mutations/M.life.createView-minimal.json'),
  UpdateView: doc('gestures/G.view.rename.json'),
  DestroyView: doc('gestures/G.cmp.destroy.json'),
};
const SUBSCRIPTION = JSON.parse(fs.readFileSync(path.join(REC, 'events', 'V.stream.admin.json'), 'utf8')).subscription;
const READS = viewToolReads(corpusRequests());
const FIND_ALL = viewsRead(READS.list);
const MINMETA = READS.list.find((r) => r.name === 'FindMinimalMetadata');
const GET_VIEW = 'query GetView($id: String!) { getView(id: $id) { id name __typename } }';

const KEY = L.keyOf(KEY_FILE);
L.registerSecret(KEY);
const sess = {};
const made = new Set();
const ledger = path.join(OUT, `F.ledger.${RUN}.json`);
const problems = [];
const gql = (who, query, variables, operationName) => L.gql(who === 'key' ? KEY : sess[who]?.token, query, variables, { route: '/metadata', operationName });
const guard = (id) => { if (!made.has(id)) throw new Error(`refused by the tool: ${id} is not a view this run made`); };

// ---- streams ---------------------------------------------------------------------------------------------------------------------------
const streams = {};
const openStream = async (who) => {
  await L.paceOnce();
  const streamId = uuid();
  const payload = JSON.stringify({ operationName: 'OnEventSubscription', query: SUBSCRIPTION, variables: { eventStreamId: streamId } });
  const st = { who, frames: [], status: null, closed: false, opened: Date.now() };
  let buf = '';
  st.req = http.request({ host: L.REFERENCE.hostname, port: L.REFERENCE.port, path: '/metadata', method: 'POST', agent: false,
    headers: { host: L.HOST, origin: L.ORIGIN, accept: 'text/event-stream', 'content-type': 'application/json', authorization: `Bearer ${sess[who].token}`, 'content-length': Buffer.byteLength(payload) } }, (res) => {
    st.status = res.statusCode;
    res.setEncoding('utf8');
    res.on('data', (chunk) => {
      buf += chunk;
      let at;
      while ((at = buf.indexOf('\n\n')) >= 0) {
        const block = buf.slice(0, at); buf = buf.slice(at + 2);
        const data = block.split('\n').find((l) => l.startsWith('data: '));
        if (block.includes('event: next') && data) {
          try { st.frames.push({ t: Date.now() - st.opened, data: JSON.parse(data.slice(6).split(streamId).join('<eventStreamId>')) }); } catch { /* a partial frame is not kept */ }
        }
      }
    });
    res.on('end', () => { st.closed = true; });
  });
  st.req.on('error', () => { st.closed = true; });
  st.req.end(payload);
  st.close = () => { try { st.req.destroy(); } catch { /* closed */ } };
  return st;
};
const eventsOf = (st, from) => st.frames.slice(from).map((f) => f.data?.data?.onEventSubscription?.metadataEvents ?? []).filter((e) => e.length);

// ---- the 19 start-up reads, for the before/after proof ----------------------------------------------------------------------------------
const snapshot = async (who) => {
  const out = {};
  for (const rd of READS.list) {
    const r = await gql(who, rd.query, rd.variables, rd.name);
    out[rd.slot] = { status: r.status, body: r.body };
  }
  return out;
};
// v2.74.0 lists the collections its cache holds at the moment, so the names and their number move as the tokens do
const HASH_TOKEN_PATH = /^\/data\/minimalMetadata\/collectionHashes(\[\d+\](\/(hash|collectionName))?)?: /;
const compare = (a, b) => {
  const rows = [];
  for (const slot of Object.keys(a)) {
    const d = diffPaths(a[slot].body, b[slot]?.body, 600);
    if (!d.n) { rows.push({ slot, same: true }); continue; }
    const expected = slot === MINMETA.slot && d.n === d.paths.length && d.paths.every((x) => HASH_TOKEN_PATH.test(x));
    rows.push({ slot, same: false, expected, differences: d.n, collapsed: collapsePaths(d.paths).slice(0, 12) });
  }
  return rows;
};

// ---- clean-up ----------------------------------------------------------------------------------------------------------------------------
const destroyMine = async () => {
  const attempts = [];
  for (const id of made) {
    for (const who of ['admin', 'key']) {
      if (who !== 'key' && !sess[who]) continue;
      const r = await gql(who, D.DestroyView, { id }, 'DestroyView');
      const ok = r.body?.data?.destroyView === true;
      attempts.push({ id, who, ok, error: r.body?.errors?.[0]?.message?.slice(0, 100) ?? null });
      if (ok) break;
    }
  }
  return attempts;
};
const leftOver = async () => {
  const left = [];
  const r = await gql('key', FIND_ALL.query, FIND_ALL.variables, FIND_ALL.name);
  const views = r.body?.data?.getViews;
  if (!Array.isArray(views)) { problems.push('after the clean-up the views could not be listed as the key'); return null; }
  for (const v of views) if (String(v.name).startsWith(PREFIX)) left.push(v.id);
  for (const id of made) {
    const g = await gql('key', GET_VIEW, { id }, 'GetView');
    if (g.body?.data?.getView) left.push(id);
  }
  return [...new Set(left)];
};

// ---- the run -----------------------------------------------------------------------------------------------------------------------------
const marks = [];
const mark = (label) => marks.push({ label, demo: streams.demo?.frames.length ?? 0, admin: streams.admin?.frames.length ?? 0 });
const summary = { run: RUN, note: 'view-reader-observe.mjs (WP-064 stage 3, part F): what a subscriber who may not read a view\'s object is sent', name: NAME };
let died = null;
const main = async () => {
  try {
    for (const who of ['admin', 'demo']) {
      const s = await L.signIn(L.CALLERS[who].email);
      if (s.error) throw new Error(`sign-in of ${who} failed: ${s.error}`);
      sess[who] = s;
    }
    const before = { key: await snapshot('key'), admin: await snapshot('admin') };
    const objects = before.key[MINMETA.slot].body?.data?.minimalMetadata?.objectMetadataItems ?? [];
    const rocket = objects.find((o) => o.nameSingular === 'rocket');
    if (!rocket) throw new Error('the reference has no object rocket');
    summary.rocket = rocket.id;
    // what the demo user is told of the objects: is rocket among them?
    const demoMinimal = await gql('demo', MINMETA.query, MINMETA.variables, MINMETA.name);
    summary.demoMinimalListsRocket = (demoMinimal.body?.data?.minimalMetadata?.objectMetadataItems ?? []).some((o) => o.id === rocket.id);
    for (const who of ['demo', 'admin']) streams[who] = await openStream(who);
    await sleep(3000);
    summary.streams = { demo: streams.demo.status, admin: streams.admin.status };
    if (streams.demo.status !== 200 || streams.admin.status !== 200) throw new Error(`a stream did not open: ${JSON.stringify(summary.streams)}`);
    mark('open');

    const id = uuid();
    made.add(id);
    fs.writeFileSync(ledger, `${JSON.stringify({ run: RUN, views: [...made] }, null, 2)}\n`);
    guard(id);
    const createVars = { input: { id, name: NAME, icon: 'IconList', objectMetadataId: rocket.id } };
    const c = await gql('admin', D.CreateView, createVars, 'CreateView');
    L.record('F.create', 'admin', 'Admin makes a TABLE view on rocket (the demo user may not read rocket)', { operationName: 'CreateView', query: D.CreateView, variables: createVars }, c);
    if (c.body?.data?.createView?.id !== id) throw new Error(`the view was not made: ${JSON.stringify(c.body?.errors?.[0] ?? c.body).slice(0, 200)}`);
    await sleep(4000);
    mark('create');
    // does the demo user's FindAllViews show the view?
    const all = await gql('demo', FIND_ALL.query, FIND_ALL.variables, FIND_ALL.name);
    const seen = (all.body?.data?.getViews ?? []).find((v) => v.id === id) ?? null;
    summary.demoFindAllViewsShowsTheView = Boolean(seen);
    L.record('F.demo.FindAllViews.view', 'demo', 'the demo user\'s FindAllViews after the create: the view of rocket, or null', { operationName: FIND_ALL.name, note: 'only the row of the view this tool made is kept' }, { status: all.status, headers: all.headers, body: { view: seen, errors: all.body?.errors ?? null } });
    const g = await gql('demo', GET_VIEW, { id }, 'GetView');
    L.record('F.demo.getView', 'demo', 'the demo user\'s getView of the view of rocket', { operationName: 'GetView', query: GET_VIEW, variables: { id } }, g);

    guard(id);
    const renameVars = { id, input: { name: `${NAME}-renamed` } };
    const u = await gql('admin', D.UpdateView, renameVars, 'UpdateView');
    L.record('F.rename', 'admin', 'Admin renames the view of rocket', { operationName: 'UpdateView', query: D.UpdateView, variables: renameVars }, u);
    await sleep(4000);
    mark('rename');

    guard(id);
    const x = await gql('admin', D.DestroyView, { id }, 'DestroyView');
    L.record('F.destroy', 'admin', 'Admin destroys the view of rocket', { operationName: 'DestroyView', query: D.DestroyView, variables: { id } }, x);
    if (x.body?.data?.destroyView === true) made.delete(id);
    await sleep(4000);
    mark('destroy');
    summary.before = before;
  } catch (e) { died = e; console.error(`DIED: ${e.message}`); }
  finally {
    for (const s of Object.values(streams)) s.close();
    // a view this run made and did not destroy yet (a run that died): destroyed now; the ledger keeps every id the run made
    const cleanup = await destroyMine();
    const left = await leftOver();
    summary.cleanup = { attempts: cleanup, leftOnTheReference: left };
    if (left === null || left.length) problems.push(`left on the reference: ${JSON.stringify(left)}`);
    if (summary.before && sess.admin) {
      const after = { key: await snapshot('key'), admin: await snapshot('admin') };
      const rows = { key: compare(summary.before.key, after.key), admin: compare(summary.before.admin, after.admin) };
      summary.proof = Object.fromEntries(Object.entries(rows).map(([w, r]) => [w, { equal: r.filter((x) => x.same).length, differing: r.filter((x) => !x.same).map(({ slot, expected, differences, collapsed }) => ({ slot, expected, differences, collapsed })) }]));
      for (const [w, r] of Object.entries(rows)) for (const d of r.filter((x) => !x.same && !x.expected)) problems.push(`the ${w} read ${d.slot} differs after the run beyond the collection hashes`);
    } else problems.push('no before/after proof');
    delete summary.before;
    for (const who of Object.keys(sess)) { try { if (!(await L.signOut(sess[who]))) problems.push(`the sign-out of ${who} was not confirmed`); } catch (e) { problems.push(`sign-out of ${who} failed: ${e.message}`); } }
  }
  // the frames: every next frame of both streams with its time, and the events after each write
  for (const who of ['demo', 'admin']) {
    const st = streams[who];
    if (!st) continue;
    L.record(`F.stream.${who}`, who, `the event stream of ${who} during the run`, { operationName: 'OnEventSubscription', query: SUBSCRIPTION, variables: { eventStreamId: '<eventStreamId>' } }, { status: st.status, headers: { 'content-type': 'text/event-stream' }, body: { frameCount: st.frames.length, frames: st.frames } });
  }
  summary.marks = marks;
  summary.events = {};
  for (let i = 1; i < marks.length; i++) {
    summary.events[marks[i].label] = {
      demo: streams.demo ? eventsOf(streams.demo, marks[i - 1].demo).slice(0, marks[i].demo - marks[i - 1].demo).map((evs) => evs.map((e) => `${e.type} ${e.metadataName} ${e.recordId}`)) : null,
      admin: streams.admin ? eventsOf(streams.admin, marks[i - 1].admin).slice(0, marks[i].admin - marks[i - 1].admin).map((evs) => evs.map((e) => `${e.type} ${e.metadataName} ${e.recordId}`)) : null,
    };
  }
  summary.died = died ? died.message : null;
  summary.problems = problems;
  summary.referenceRequests = L.stats.requests;
  summary.failedSignIns = L.stats.failedSignIns;
  L.record('F.summary', 'admin', 'the summary of the run', { run: RUN }, { status: 0, headers: {}, body: summary });
  console.log(JSON.stringify({ rocket: summary.rocket, demoMinimalListsRocket: summary.demoMinimalListsRocket, demoFindAllViewsShowsTheView: summary.demoFindAllViewsShowsTheView, events: summary.events, cleanup: summary.cleanup?.leftOnTheReference, proof: summary.proof && Object.fromEntries(Object.entries(summary.proof).map(([w, p]) => [w, `${p.equal} equal, differing ${p.differing.map((d) => `${d.slot}${d.expected ? ' (hash tokens)' : ''}`).join(', ')}`])), problems, requests: L.stats.requests, failedSignIns: L.stats.failedSignIns, died: summary.died }, null, 1));
  process.exit(died || problems.length ? 1 : 0);
};
process.on('SIGINT', async () => { console.error('interrupted: cleaning up'); for (const s of Object.values(streams)) s.close(); try { await destroyMine(); } catch { /* best effort */ } for (const who of Object.keys(sess)) { try { await L.signOut(sess[who]); } catch { /* best effort */ } } process.exit(130); });
main();
