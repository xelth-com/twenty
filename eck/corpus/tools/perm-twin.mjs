// WP-067 acceptance, the twin per caller: the cases of `permissions-observe.mjs`, run against our gateway (`ECK_PERM_LOCAL=1
// ECK_PERM_HOST=<our public host:port> ECK_REFERENCE=<our gateway> ECK_PERM_GRAPHQL_ONLY=1 ... --out <dir>`), compared case by case with
// the recordings of the reference (`contract/v2.59.3/permissions/`, WP-067a), which are the reference's answers to the same requests.
//
//   node eck/corpus/tools/perm-twin.mjs --ours <dir> [--report <file>]
//
// Per case (the file name is the case: part, target, operation, caller), each answer is put in one class:
//   refused     a permission refusal (`FORBIDDEN`), or the fixed answer a table object gives before permission
//   validation  an error of the arguments (`INVALID_ARGS_DATA`, `INVALID_QUERY_INPUT`)
//   passed      anything else: answered, or an error of a later stage (a row not found, a required value missing): the caller got past
//               permission
//   notCompared the case is about the reference's fixture row and this engine refuses to create that row by name: our answer (`NOT_FOUND`) is true of
//               our store and the two cannot be compared; counted apart, never as equal and never as refused
//   equal       the same class; for `refused` and `validation` the same error entry (message, extensions, in the same key order) and the
//               same kind of `data` (an object with the root null, or null); for `passed` the text of a later-stage error is the data's
//               and the engine's, not the permission rule's, and is counted apart (`equalClass`: same class, the answers differ in text)
//   by name     ours was refused by name (`eck_unsupported`): a named difference, listed with its reason, never counted as equal
//   different   anything else: the only failure
// The reference's recording is `ok` when `ok` is true; the answers of a refused case are compared whole.
import fs from 'node:fs';
import path from 'node:path';
import { ECK, CONTRACT_DIR } from './lib.mjs';

const args = process.argv.slice(2);
const opt = (n, d) => { const i = args.indexOf(`--${n}`); return i >= 0 ? args[i + 1] : d; };
const OURS = path.resolve(opt('ours', ''));
const THEIRS = path.join(CONTRACT_DIR, 'permissions');
const DIRS = ['A-records', 'A-fields', 'A-relations', 'A-system'];

const entryOf = (j) => j.response?.body?.errors?.[0] ?? null;
const dataKind = (j) => { const d = j.response?.body?.data; return d === undefined ? 'absent' : d === null ? 'null' : 'object'; };
const tally = { equal: 0, equalClass: 0, byName: 0, notCompared: 0, different: 0, missing: 0 };
const notComparedReasons = new Map();
const classOf = (j) => {
  const e = entryOf(j);
  if (!e) return 'passed';
  const code = e.extensions?.code; const sub = e.extensions?.subCode;
  if (code === 'FORBIDDEN') return 'refused';
  if (code === 'BAD_USER_INPUT' && sub === 'BAD_REQUEST' && e.message.startsWith("Please use /deleteUserFromWorkspace")) return 'refused';
  if (sub === 'INVALID_ARGS_DATA' || sub === 'INVALID_QUERY_INPUT') return 'validation';
  return 'passed';
};
const byNameReasons = new Map();
const differences = [];
const sameClass = []; // past permission on both sides, the later-stage text differs: listed, never counted as equal
const perCaller = {};

for (const dir of DIRS) {
  const mine = path.join(OURS, dir);
  if (!fs.existsSync(mine)) continue;
  for (const file of fs.readdirSync(mine).filter((f) => f.endsWith('.json') && !f.endsWith('.after.json')).sort()) {
    const ours = JSON.parse(fs.readFileSync(path.join(mine, file), 'utf8'));
    const theirsPath = path.join(THEIRS, dir, file);
    const caller = String(ours.caller).split(' ')[0];
    perCaller[caller] ??= { equal: 0, byName: 0, different: 0, missing: 0 };
    if (!fs.existsSync(theirsPath)) { tally.missing += 1; perCaller[caller].missing += 1; continue; }
    const theirs = JSON.parse(fs.readFileSync(theirsPath, 'utf8'));
    if (ours.tags?.api === 'rest') continue;
    const eo = entryOf(ours); const et = entryOf(theirs);
    const mine_ = ours.response?.body;
    if (eo?.extensions?.code === 'eck_unsupported' || mine_?.errors?.[0]?.extensions?.code === 'eck_unsupported') {
      tally.byName += 1; perCaller[caller].byName += 1;
      const reason = String(eo?.message ?? '').replace(/[0-9a-f]{8}-[0-9a-f-]{27}/g, '<id>').slice(0, 140);
      const k = `${theirs.tags?.op}: ${reason}`;
      byNameReasons.set(k, (byNameReasons.get(k) ?? 0) + 1);
      continue;
    }
    // a cell that needs the reference's fixture row, where our engine refuses to create that row by name (a record whose required relation is
    // empty): there is no row here to answer about; counted as refused by name, with that reason
    if (!eo && et === null && dir === 'A-system') { /* theirs answered and ours answered too: nothing to explain */ }
    if (eo && eo.extensions?.code === 'NOT_FOUND' && !et) {
      const fx = path.join(mine, `S.${theirs.tags?.target}.fixture.admin.json`);
      if (fs.existsSync(fx) && JSON.parse(fs.readFileSync(fx, 'utf8')).response?.body?.errors?.[0]?.extensions?.code === 'eck_unsupported') {
        // not refused: our gateway answers (NOT_FOUND, true of our store); the case cannot be compared, the row is not here
        tally.notCompared += 1; perCaller[caller].notCompared = (perCaller[caller].notCompared ?? 0) + 1;
        const k = `${theirs.tags?.op}: no fixture row of ${theirs.tags?.target} here (this engine refuses to create it: a required relation left empty); the reference's answer is about a row`;
        notComparedReasons.set(k, (notComparedReasons.get(k) ?? 0) + 1);
        continue;
      }
    }
    const co = classOf(ours); const ct = classOf(theirs);
    let same;
    if (co !== ct) same = false;
    else if (co === 'passed') {
      same = true;
      if (JSON.stringify(eo) !== JSON.stringify(et)) { sameClass.push({ case: file.replace(/.json$/, ''), target: theirs.tags?.target, op: theirs.tags?.op, ours: eo ? `${eo.extensions?.code}/${eo.extensions?.subCode}: ${eo.message}` : 'answered', theirs: et ? `${et.extensions?.code}/${et.extensions?.subCode}: ${et.message}` : 'answered' }); tally.equalClass += 1; perCaller[caller].equalClass = (perCaller[caller].equalClass ?? 0) + 1; continue; }
    } else same = JSON.stringify(eo) === JSON.stringify(et) && dataKind(ours) === dataKind(theirs);
    if (same) { tally.equal += 1; perCaller[caller].equal += 1; continue; }
    tally.different += 1; perCaller[caller].different += 1;
    differences.push({ case: file.replace(/\.json$/, ''), ours: eo ?? 'answered', theirs: et ?? 'answered' });
  }
}
console.log(JSON.stringify({ tally, perCaller }, null, 1));
console.log('not compared (no fixture row here), by operation:');
for (const [k, n] of [...notComparedReasons].sort((a, b) => b[1] - a[1])) console.log(`  ${n}  ${k.slice(0, 150)}`);
console.log('refused by name, by operation and reason:');
for (const [k, n] of [...byNameReasons].sort((a, b) => b[1] - a[1])) console.log(`  ${n}  ${k}`);
const bySame = new Map();
for (const s of sameClass) { const k = `${s.target} ${s.op} | ours: ${s.ours.replace(/[0-9a-f]{8}-[0-9a-f-]{27}/g, '<id>').slice(0, 110)} | theirs: ${s.theirs.replace(/[0-9a-f]{8}-[0-9a-f-]{27}/g, '<id>').slice(0, 110)}`; bySame.set(k, (bySame.get(k) ?? 0) + 1); }
console.log(`same class, other text: ${sameClass.length}`);
for (const [k, n] of [...bySame].sort((a, b) => b[1] - a[1])) console.log(`  ${n}  ${k}`);
console.log(`different: ${differences.length}`);
for (const d of differences.slice(0, 40)) console.log(`  ${d.case}\n    ours   ${JSON.stringify(d.ours).slice(0, 230)}\n    theirs ${JSON.stringify(d.theirs).slice(0, 230)}`);
const report = opt('report', '');
if (report) fs.writeFileSync(path.resolve(report), `${JSON.stringify({ tally, perCaller, byName: Object.fromEntries(byNameReasons), notCompared: Object.fromEntries(notComparedReasons), sameClass, differences }, null, 1)}\n`);
