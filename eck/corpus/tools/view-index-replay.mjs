// WP-064 stage 2b-3: the recordings of the sanctioned observation on an INDEX view (`contract/v2.59.3/view-writes/index/`: updateView of name,
// icon and isCompact on the default view of `rocket`, each probe and its write-back) sent, as recorded and in the order they were sent, to OUR
// gateway as Admin, each answer compared with the recording (times masked, everything else key for key and in order).
// Run on a fresh copy of the store it also leaves the view where the reference's own writes left it (the same updates in the same order:
// the physical order of FindMinimalMetadata.views follows), so a live twin that follows it starts from equal reads.
//
//   ECK_PERM_LOCAL=1 ECK_PERM_HOST=127.0.0.1:3480 ECK_REFERENCE=http://127.0.0.1:3480 node eck/corpus/tools/view-index-replay.mjs
//
// Nothing is sent to the reference: the tool refuses to run unless the target is local.
import fs from 'node:fs';
import path from 'node:path';
import { ECK } from './lib.mjs';
import * as L from './perm-lib.mjs';

if (!L.LOCAL_TARGET) throw new Error('view-index-replay.mjs runs against OUR gateway only: set ECK_PERM_LOCAL=1, ECK_PERM_HOST and ECK_REFERENCE (never the reference)');
const DIR = path.join(ECK, 'contract', 'v2.59.3', 'view-writes', 'index');
const ORDER = ['rename', 'rename.back', 'icon', 'icon.back', 'compact', 'compact.back'];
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

const main = async () => {
  const s = await L.signIn(L.CALLERS.admin.email);
  if (!s.token) throw new Error(`sign-in: ${s.error}`);
  let equal = 0; const different = [];
  try {
    for (const name of ORDER) {
      const rec = JSON.parse(fs.readFileSync(path.join(DIR, `I.${name}.json`), 'utf8'));
      const r = await L.gql(s.token, rec.request.query, rec.request.variables, { route: '/metadata', operationName: rec.request.operationName });
      const d = r.status === rec.response.status ? cmp(rec.response.body, r.body) : `HTTP ${rec.response.status} recorded, ${r.status} ours`;
      if (d) different.push({ case: `I.${name}`, why: d }); else equal += 1;
      console.log(`  I.${name}: ${d ? `DIFFERENT ${d}` : 'equal'}`);
    }
  } finally { await L.signOut(s); }
  console.log(`index cases: ${ORDER.length} sent, ${equal} equal, ${different.length} different`);
  process.exit(different.length ? 1 : 0);
};
main().catch((e) => { console.error(String(e?.message ?? e)); process.exit(2); });
