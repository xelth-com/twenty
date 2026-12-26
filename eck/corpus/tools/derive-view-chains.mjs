// WP-064 stage 2a: derives the chains behind `crates/crm-state/tests/it/chains.rs` - for each run (a part of the observation:
// gestures, mutations, effects, events) the mutations in the order the tool ran them, with the checkpoints (the `*.after.json`
// files: the hashes after a write, and for a "full" one the difference of the 19 start-up reads against the last full read) placed
// among them - into `crates/crm-state/tests/chains/chains.json`:
//
//   { note, parts: { <part>: [ { write: <case name> } | { checkpoint: <id>, file: <part>/<id>.after.json } ... ] } }
//
//   node eck/corpus/tools/derive-view-chains.mjs [--write] [--check]
//
// A checkpoint is placed where the tool's source makes it: `step(...)` checkpoints right after the case of the same id, a bare
// `checkpoint('<id>'` call by the line of its literal (the same method as the order of the cases themselves: view-rules-lib.mjs).
// Offline: committed files only. The recordings are not copied: the test reads each by its file.
import fs from 'node:fs';
import path from 'node:path';
import { ECK, CONTRACT_VERSION } from './lib.mjs';
import { REC, TOOL, PARTS, readJson, recordings, planOrder, isMutation } from './view-rules-lib.mjs';

const WRITE = process.argv.includes('--write');
const CHECK = process.argv.includes('--check');
const DIR = path.join(ECK, 'crates', 'crm-state', 'tests', 'chains');
const fail = (m) => { throw new Error(m); };

const src = fs.readFileSync(TOOL, 'utf8').split('\n');
const all = recordings();
const out = {};
for (const part of ['gestures', 'mutations', 'effects', 'events', 'frontend']) {
  const cases = all.filter((c) => c.part === part);
  const { ordered, keys, range } = planOrder(cases);
  const items = [];
  ordered.forEach((c, i) => { if (isMutation(c.op)) items.push({ key: keys[i], write: c.case }); });
  const byCase = new Map(ordered.map((c, i) => [c.case, keys[i]]));
  const files = fs.readdirSync(path.join(REC, part)).filter((f) => f.endsWith('.after.json'));
  for (const f of files) {
    const j = readJson(path.join(REC, part, f));
    if (!j.hashes) continue; // a read after a write (E.destroy.after.getView ...), not a checkpoint
    const id = f.replace(/\.after\.json$/, '');
    let key = null;
    if (byCase.has(id) && isMutation(ordered[[...byCase.keys()].indexOf(id)].op)) { const k = byCase.get(id); key = [k[0], k[1], 0.5]; }
    if (!key) {
      for (const fn of PARTS[part]) {
        const [a, b] = range[fn];
        for (let i = a; i < b && !key; i++) {
          for (const q of ["'", '"', '`']) { const at = src[i].indexOf(`checkpoint(${q}${id}${q}`); if (at >= 0) { key = [i, at, 0]; break; } }
        }
      }
    }
    if (!key) fail(`${part}: the checkpoint ${id} cannot be placed`);
    items.push({ key, checkpoint: id, file: `${part}/${f}` });
  }
  items.sort((x, y) => {
    const d = x.key[0] - y.key[0] || x.key[1] - y.key[1] || x.key[2] - y.key[2];
    if (d) return d;
    return (x.write ?? x.checkpoint) < (y.write ?? y.checkpoint) ? -1 : 1;
  });
  // a `step` checkpoint follows ITS case at once (several cases of one source line - a loop - have one key)
  for (const cp of items.filter((x) => x.checkpoint && x.key[2] === 0.5)) {
    items.splice(items.indexOf(cp), 1);
    items.splice(items.findIndex((x) => x.write === cp.checkpoint) + 1, 0, cp);
  }
  out[part] = items.map(({ key, ...rest }) => rest);
}
const text = `${JSON.stringify({ note: `derived by eck/corpus/tools/derive-view-chains.mjs from contract/${CONTRACT_VERSION}/view-writes/: do not edit, run it again`, parts: out })}\n`;
const file = path.join(DIR, 'chains.json');
if (WRITE) {
  fs.mkdirSync(DIR, { recursive: true });
  fs.writeFileSync(file, text);
  console.log(`wrote chains.json: ${Object.entries(out).map(([p, v]) => `${p} ${v.filter((x) => x.write).length} writes, ${v.filter((x) => x.checkpoint).length} checkpoints`).join('; ')}`);
} else if (CHECK) {
  const have = fs.existsSync(file) ? fs.readFileSync(file, 'utf8') : '';
  if (have !== text) { console.error('chains.json differs from what the recordings give: run with --write'); process.exit(1); }
  console.log('tests/chains equals what the recordings give');
} else {
  for (const [p, v] of Object.entries(out)) console.log(p, v.length, v.slice(0, 12).map((x) => x.write ?? `[${x.checkpoint}]`).join(' '));
}
