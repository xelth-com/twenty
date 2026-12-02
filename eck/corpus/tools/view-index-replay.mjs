// WP-064 stage 2b-3: the recordings of the sanctioned observation on an INDEX view (`contract/v2.59.3/view-writes/index/`: updateView of name,
// icon and isCompact on the default view of `rocket`, each probe and its write-back) sent, as recorded and in the order they were sent, to OUR
// gateway as Admin, each answer compared with the recording (times masked, everything else key for key and in order).
// Run on a fresh copy of the store it also leaves the view where the reference's own writes left it (the same updates in the same order:
// the physical order of FindMinimalMetadata.views follows), so a live twin that follows it starts from equal reads.
//
//   ECK_PERM_LOCAL=1 ECK_PERM_HOST=127.0.0.1:3480 ECK_REFERENCE=http://127.0.0.1:3480 node eck/corpus/tools/view-index-replay.mjs
//
// Nothing is sent to the reference: the tool refuses to run unless the target is local.
//
// Two series (`--series`): `I` (the default: runs ix001 and ix002) and `I2` (stage 2b-3b, run ix003: the same three kinds with a second
// session listening). The rule of stage 2b-3b serves a write to an INDEX view only on a view that already holds the override entry
// `{name}` of the custom application (the event of a first override was never observed), so a base copy is SEEDED ONCE with series `I`
// by a gateway of stage 2b-3 (whose rule served the first rename); every copy of it is then replayed with series `I2` by the gateway of
// this stage, which must answer the six recorded requests equal and leave the view as it found it.
import fs from 'node:fs';
import path from 'node:path';
import http from 'node:http';
import crypto from 'node:crypto';
import { ECK, CONTRACT_DIR } from './lib.mjs';
import * as L from './perm-lib.mjs';

if (!L.LOCAL_TARGET) throw new Error('view-index-replay.mjs runs against OUR gateway only: set ECK_PERM_LOCAL=1, ECK_PERM_HOST and ECK_REFERENCE (never the reference)');
const DIR = path.join(CONTRACT_DIR, 'view-writes', 'index');
const ORDER = ['rename', 'rename.back', 'icon', 'icon.back', 'compact', 'compact.back'];
const argi = process.argv.indexOf('--series');
const SERIES = argi >= 0 ? process.argv[argi + 1] : 'I';
if (!['I', 'I2'].includes(SERIES)) throw new Error('--series is I or I2');
const isTime = (s) => typeof s === 'string' && /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d/.test(s);
const cmp = (a, b, p = '') => {
  if (Array.isArray(a) || Array.isArray(b)) {
    if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return `${p}: lists differ`;
    for (let i = 0; i < a.length; i++) { const d = cmp(a[i], b[i], `${p}[${i}]`); if (d) return d; }
    return null;
  }
  if (a && typeof a === 'object') {
    if (!b || typeof b !== 'object') return `${p}: object against ${JSON.stringify(b)}`;
    const ka = Object.keys(a); const kb = Object.keys(b);
    if (ka.join() !== kb.join()) return `${p}: keys ${ka.join(',')} against ${kb.join(',')}`;
    for (const k of ka) { const d = cmp(a[k], b[k], `${p}/${k}`); if (d) return d; }
    return null;
  }
  if (a === b || (isTime(a) && isTime(b))) return null;
  return `${p}: recorded ${JSON.stringify(a)}, ours ${JSON.stringify(b)}`;
};

// the frames of a second signed-in session (series I2): the recorded frames carry the event of the write; times and the hash token are masked,
// every other key is compared as text, key order included
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const cmpEvent = (a, b, p = '') => {
  if (Array.isArray(a) || Array.isArray(b)) {
    if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return `${p}: lists differ`;
    for (let i = 0; i < a.length; i++) { const d = cmpEvent(a[i], b[i], `${p}[${i}]`); if (d) return d; }
    return null;
  }
  if (a && b && typeof a === 'object' && typeof b === 'object' && !Array.isArray(a)) {
    const ka = Object.keys(a); const kb = Object.keys(b);
    if (ka.join() !== kb.join()) return `${p}: keys ${ka.join(',')} against ${kb.join(',')}`;
    for (const k of ka) {
      if (k === 'updatedCollectionHash' && UUID.test(a[k]) && UUID.test(b[k])) continue;
      const d = cmpEvent(a[k], b[k], `${p}/${k}`); if (d) return d;
    }
    return null;
  }
  return cmp(a, b, p);
};
const openStream = (token, subscription) => {
  const frames = [];
  const streamId = crypto.randomUUID();
  const payload = JSON.stringify({ operationName: 'OnEventSubscription', query: subscription, variables: { eventStreamId: streamId } });
  const req = http.request({ host: L.REFERENCE.hostname, port: L.REFERENCE.port, path: '/metadata', method: 'POST', agent: false,
    headers: { host: L.HOST, origin: L.ORIGIN, accept: 'text/event-stream', 'content-type': 'application/json', authorization: `Bearer ${token}`, 'content-length': Buffer.byteLength(payload) } });
  let buf = '';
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
  });
  req.on('error', () => {});
  req.end(payload);
  return { frames, close: () => req.destroy() };
};

const main = async () => {
  const s = await L.signIn(L.CALLERS.admin.email);
  if (!s.token) throw new Error(`sign-in: ${s.error}`);
  let second = null; let stream = null;
  if (SERIES === 'I2') {
    second = await L.signIn(L.CALLERS.admin.email);
    if (!second.token) throw new Error(`sign-in of the second session: ${second.error}`);
    const subscription = JSON.parse(fs.readFileSync(path.join(DIR, '..', 'events', 'V.stream.admin.json'), 'utf8')).subscription;
    stream = openStream(second.token, subscription);
    await sleep(2500);
  }
  let equal = 0; const different = []; let framesEqual = 0; let framesDifferent = 0;
  try {
    for (const name of ORDER) {
      const rec = JSON.parse(fs.readFileSync(path.join(DIR, `${SERIES}.${name}.json`), 'utf8'));
      const from = stream ? stream.frames.length : 0;
      const r = await L.gql(s.token, rec.request.query, rec.request.variables, { route: '/metadata', operationName: rec.request.operationName });
      const d = r.status === rec.response.status ? cmp(rec.response.body, r.body) : `HTTP ${rec.response.status} recorded, ${r.status} ours`;
      if (d) different.push({ case: `${SERIES}.${name}`, why: d }); else equal += 1;
      let fr = '';
      if (stream) {
        await sleep(1500);
        const kind = name.split('.')[0]; const part = name.endsWith('.back') ? 'back' : 'probe';
        const rec2 = JSON.parse(fs.readFileSync(path.join(DIR, `${SERIES}.${kind}.events.json`), 'utf8'))[part].frames.filter((f) => f.event === 'next').map((f) => f.data?.data?.onEventSubscription?.metadataEvents ?? []).filter((e) => e.length);
        const got = stream.frames.slice(from).map((f) => f.data?.onEventSubscription?.metadataEvents ?? []).filter((e) => e.length);
        const fd = cmpEvent(rec2, got);
        if (fd) { framesDifferent += 1; different.push({ case: `${SERIES}.${name} (frames)`, why: fd }); } else framesEqual += 1;
        fr = `; frames ${fd ? `DIFFERENT ${fd}` : 'equal'}`;
      }
      console.log(`  ${SERIES}.${name}: ${d ? `DIFFERENT ${d}` : 'equal'}${fr}`);
    }
  } finally { if (stream) stream.close(); await L.signOut(s); if (second) await L.signOut(second); }
  console.log(`index cases: ${ORDER.length} sent, ${equal} equal, ${different.length} different${stream ? `; frames of a second session: ${framesEqual} equal, ${framesDifferent} different` : ''}`);
  process.exit(different.length ? 1 : 0);
};
main().catch((e) => { console.error(String(e?.message ?? e)); process.exit(2); });
