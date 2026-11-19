// ad-hoc: classify current failures of a golden file by a regexp on the input (usage: node analyze.js <file> <regexp-source>)
const fs = require('fs'); const path = require('path'); const { spawnSync } = require('child_process');
const [name, re] = process.argv.slice(2); const R = re === 'CRLS' ? new RegExp(String.fromCharCode(92,92) + 'r|' + String.fromCharCode(0x2028) + '|' + String.fromCharCode(0x2029)) : new RegExp(re);
const doc = JSON.parse(fs.readFileSync(path.join(__dirname, '..', 'golden', name + '.json'), 'utf8'));
const rows = doc.rows.filter((r) => r.expressible !== false);
const input = rows.map((r) => JSON.stringify({ file: name, function: r.function ?? null, input: r.input, fixture: r.fixture ? doc.fixtures[r.fixture] : null })).join('\n') + '\n';
const res = spawnSync('C:/Users/Dmytro/twenty-crm-r1/glm-review-target/debug/golden-replay.exe', [], { input, encoding: 'utf8', maxBuffer: 1 << 30 });
const outs = res.stdout.split('\n').filter(Boolean).map((l) => JSON.parse(l));
const canon = (v) => JSON.stringify(v, (k, x) => (x && typeof x === 'object' && !Array.isArray(x) && typeof x.$js !== 'string' ? Object.fromEntries(Object.entries(x).filter(([, y]) => !(y && y.$js === 'undefined')).sort()) : x));
let match = 0, mismatchIn = 0, mismatchOut = 0; const ex = [];
rows.forEach((r, i) => { const g = outs[i]; const ok = !g.unsupported && !g.panic && (r.throws ? g.throws && g.throws.message === r.throws.message : !g.throws && canon(r.output) === canon(g.output)); if (ok) { match++; return; } if (R.test(JSON.stringify(r.input))) mismatchIn++; else { mismatchOut++; if (ex.length < 4) ex.push({ in: JSON.stringify(r.input).slice(0, 140), g: JSON.stringify(r.output ?? r.throws).slice(0, 120), r: JSON.stringify(g).slice(0, 120) }); } });
console.log({ match, failMatchingRegex: mismatchIn, failOther: mismatchOut }); ex.forEach((e) => console.log(JSON.stringify(e)));
