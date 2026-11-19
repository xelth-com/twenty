// Replays every golden file through a Rust harness and reports how many rows the CURRENT Rust fails.
//   node replay.js [file-substring ...]        (env: HARNESS = path of golden-replay.exe)
// Rows with "expressible": false are skipped; rows with "optional": true are counted separately;
// files with status "informational" are reported but never required.
const fs = require('fs');
const path = require('path');
const { spawnSync } = require('child_process');
const HARNESS = process.env.HARNESS || 'C:/Users/Dmytro/twenty-crm-r1/glm-review-target/debug/golden-replay.exe';
const DIR = process.env.GOLDEN_DIR || path.join(__dirname, '..', 'golden');
const SHOW = Number(process.env.SHOW || 0);

const isUndef = (v) => v && typeof v === 'object' && v.$js === 'undefined';
function canon(v) {
  if (Array.isArray(v)) return v.map(canon);
  if (v && typeof v === 'object') {
    if (typeof v.$js === 'string') return v;
    const o = {};
    for (const k of Object.keys(v).sort()) if (!isUndef(v[k])) o[k] = canon(v[k]);
    return o;
  }
  return v;
}
const same = (a, b) => JSON.stringify(canon(a)) === JSON.stringify(canon(b));

function matches(file, golden, got, informational) {
  if (got.unsupported !== undefined) return false;
  if (got.panic) return false;
  if (golden.throws) {
    if (!got.throws) return false;
    if (informational) return true;
    if (golden.throws.message !== got.throws.message) return false;
    if (golden.throws.code && golden.throws.code !== got.throws.code) return false;
    if (golden.throws.userFriendlyMessage !== undefined && got.throws.userFriendlyMessage !== undefined && golden.throws.userFriendlyMessage !== got.throws.userFriendlyMessage) return false;
    return true;
  }
  if (got.throws) return false;
  if (informational) return true;
  return same(golden.output, got.output);
}

function replayFile(name) {
  const doc = JSON.parse(fs.readFileSync(path.join(DIR, name + '.json'), 'utf8'));
  const informational = doc.status === 'informational';
  const rows = doc.rows.filter((r) => r.expressible !== false);
  const skipped = doc.rows.length - rows.length;
  const input = rows.map((r) => JSON.stringify({ file: name, function: r.function ?? null, input: r.input, fixture: r.fixture ? doc.fixtures[r.fixture] : null })).join('\n') + '\n';
  const res = spawnSync(HARNESS, [], { input, encoding: 'utf8', maxBuffer: 1 << 30 });
  if (res.status !== 0) throw new Error('harness failed: ' + res.stderr.slice(0, 500));
  const outs = res.stdout.split('\n').filter(Boolean).map((l) => JSON.parse(l));
  let fail = 0, failOptional = 0, unsupported = 0, panics = 0; const samples = []; const byFn = {};
  rows.forEach((r, i) => {
    const got = outs[i];
    if (matches(name, r, got, informational)) return;
    const optional = r.optional === true;
    if (optional) failOptional++; else fail++;
    if (got.unsupported !== undefined && !optional) unsupported++;
    if (got.panic) panics++;
    const k = r.function || '-'; byFn[k] = byFn[k] || [0, 0]; byFn[k][1]++;
    if (!optional && samples.length < SHOW) samples.push({ input: JSON.stringify(r.input).slice(0, 160), golden: JSON.stringify(r.output ?? r.throws).slice(0, 160), got: JSON.stringify(got).slice(0, 160) });
  });
  rows.forEach((r) => { const k = r.function || '-'; byFn[k] = byFn[k] || [0, 0]; byFn[k][0]++; });
  return { name, total: doc.rows.length, replayed: rows.length, skipped, optional: rows.filter((r) => r.optional).length, fail, failOptional, unsupported, panics, informational, byFn, samples };
}

const only = process.argv.slice(2);
const names = fs.readdirSync(DIR).filter((f) => f.endsWith('.json')).map((f) => f.slice(0, -5)).filter((n) => !only.length || only.some((o) => n.includes(o)));
const results = names.map(replayFile);
console.log('file'.padEnd(38) + 'rows'.padStart(6) + 'skip'.padStart(6) + 'opt'.padStart(5) + ' | FAIL(required)'.padStart(18) + ' unrepl panic  fail(opt)');
for (const x of results) console.log(x.name.padEnd(38) + String(x.total).padStart(6) + String(x.skipped).padStart(6) + String(x.optional).padStart(5) + ' | ' + String(x.fail).padStart(15) + String(x.unsupported).padStart(7) + String(x.panics).padStart(6) + String(x.failOptional).padStart(10) + (x.informational ? '  (informational)' : ''));
if (process.env.BYFN) for (const x of results) { console.log('\n' + x.name); for (const [k, [t, f]] of Object.entries(x.byFn)) console.log('   ' + k.padEnd(48) + f + ' / ' + t); }
if (SHOW) for (const x of results) if (x.samples.length) { console.log('\n== ' + x.name); x.samples.forEach((s) => console.log(JSON.stringify(s))); }
fs.writeFileSync(path.join(__dirname, '..', 'CURRENT_FAILURES.json'), JSON.stringify(Object.fromEntries(results.map((x) => [x.name, { rows: x.total, skippedNotExpressible: x.skipped, optional: x.optional, failRequired: x.fail, unreplayableWithCurrentApi: x.unsupported, panics: x.panics, failOptional: x.failOptional, informational: x.informational }])), null, 1));
