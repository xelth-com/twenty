// Extra util.inspect rows (js-util-inspect-extra.json): the classes js-util-inspect.json does not
// cover - long multi-line strings (the " +\n" splitter), strings over maxStringLength, arrays over
// maxArrayLength, column grouping with wide / combining / zero-width characters, integer-like key
// order, odd keys, and deep seeded random structures. Self-contained (does not need upstream.cjs).
//   node gen_inspect_extra.js            -> ../js-util-inspect-extra.json  (GOLDEN_DIR overrides the folder)
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const util = require('util');

const C = (n) => String.fromCharCode(n);
const CP = (n) => String.fromCodePoint(n);
const NL = C(10);

function enc(v) {
  if (v === undefined) return { $js: 'undefined' };
  if (typeof v === 'number') {
    if (Number.isNaN(v)) return { $js: 'NaN' };
    if (v === Infinity) return { $js: 'Infinity' };
    if (v === -Infinity) return { $js: '-Infinity' };
    if (Object.is(v, -0)) return { $js: '-0' };
    return v;
  }
  if (v === null || typeof v !== 'object') return v;
  if (Array.isArray(v)) return v.map(enc);
  const o = {};
  for (const [k, x] of Object.entries(v)) Object.defineProperty(o, k, { value: enc(x), enumerable: true, writable: true, configurable: true });
  return o;
}
function obj(entries) { // own keys in the given order (JS still orders integer-like keys first)
  const o = {};
  for (const [k, x] of entries) Object.defineProperty(o, k, { value: x, enumerable: true, writable: true, configurable: true });
  return o;
}
function rng(name) {
  let a = crypto.createHash('sha256').update(name).digest().readUInt32LE(0) >>> 0;
  const rnd = () => { a |= 0; a = (a + 0x6d2b79f5) | 0; let t = Math.imul(a ^ (a >>> 15), 1 | a); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
  const pick = (arr) => arr[Math.floor(rnd() * arr.length)];
  const int = (n) => Math.floor(rnd() * n);
  return { rnd, pick, int };
}

const r = rng('js-util-inspect-extra');
const vals = [];
const add = (v) => vals.push(v);

// ---- long strings with newlines, at several nesting depths
const lines = (n, w) => Array.from({ length: n }, (_, i) => 'line' + i + 'x'.repeat(w)).join(NL);
for (const n of [1, 2, 3, 5]) for (const w of [0, 3, 10, 40, 80, 100]) {
  const s = lines(n, w);
  add(s); add(s + NL); add([s]); add({ key: s }); add({ a: { b: s } }); add([[s]]); add([s, s]);
}
for (const len of [15, 16, 17, 18, 60, 70, 71, 72, 73, 74, 75, 76, 77, 78, 80]) {
  add('y'.repeat(len)); add({ k: 'y'.repeat(len) }); add(['y'.repeat(len)]);
  add('y'.repeat(len - 1) + NL + 'z'); add({ k: 'y'.repeat(len - 1) + NL + 'z' });
}
// ---- strings over maxStringLength (10000)
for (const n of [9999, 10000, 10001, 10002, 12345]) { add('q'.repeat(n)); add({ k: 'q'.repeat(n) }); add(('r'.repeat(99) + NL).repeat(Math.ceil(n / 100)).slice(0, n)); }
add(CP(0x1f600).repeat(5001)); // 10002 UTF-16 units: the cut falls between two pairs
add('a' + CP(0x1f600).repeat(5000)); // 10001 units: the cut falls inside a surrogate pair (a lone surrogate remains)
// ---- arrays: over maxArrayLength, grouping, numbers vs strings
for (const n of [5, 6, 7, 8, 9, 10, 12, 20, 26, 27, 50, 99, 100, 101, 102, 150, 250]) {
  add(Array.from({ length: n }, (_, i) => i));
  add(Array.from({ length: n }, (_, i) => i * 1.5 - 7));
  add(Array.from({ length: n }, (_, i) => 'item' + i));
  add(Array.from({ length: n }, (_, i) => (i % 3 === 0 ? i : 'v' + i)));
  add(Array.from({ length: n }, (_, i) => (i % 2 ? null : true)));
  add({ list: Array.from({ length: n }, (_, i) => i * 1000003) });
  add([[Array.from({ length: n }, (_, i) => i)]]);
}
add(Array.from({ length: 30 }, (_, i) => 'x'.repeat(i)));
add(Array.from({ length: 12 }, (_, i) => (i === 5 ? 'a long entry that is far longer than all of the others combined, really' : 's' + i)));
// ---- column grouping with wide, combining, zero-width, ambiguous characters
const widths = ['日本語', '한국어', 'ｆｕｌｌ', 'ｱｲｳ', CP(0x1f600), CP(0x1f468) + C(0x200d) + CP(0x1f469), 'e' + C(0x301), 'é', C(0x5d0) + C(0x5d1), CP(0x1f1e9) + CP(0x1f1ea), C(0xfffd), C(0xa0), 'a' + C(0x200b) + 'b', C(0xe01) + C(0xe31), 'ａｂ', 'Ω', C(0x2160), CP(0x20000), 'abc', 'k', '', CP(0x1f3fb), CP(0x1f44d) + CP(0x1f3fd), C(0xad), C(0x2e80), C(0xa960)];
for (let i = 0; i < 40; i++) {
  const n = 7 + r.int(20);
  add(Array.from({ length: n }, () => r.pick(widths) + (r.int(3) === 0 ? 'x'.repeat(r.int(8)) : '')));
}
for (const w of widths) add(Array.from({ length: 10 }, () => w));
// ---- key order and odd keys
add(obj([['b', 1], ['1', 2], ['0', 3], ['a', 4], ['10', 5], ['2', 6], ['01', 7], ['-1', 8], ['4294967294', 9], ['4294967295', 10], ['1.5', 11]]));
add(obj([['__proto__', 1], ['a', 2]]));
add(obj([['__proto__', { x: 1 }]]));
add(obj([["it's", 1], ['"q"', 2], ['`', 3], ['a b', 4], ['', 5], ['日本', 6], ['é', 7], ['$', 8], ['_', 9], ['a1', 10], ['1a', 11], [NL, 12], ['a-b', 13], ["'\"", 14]]));
add(obj([['constructor', 1], ['toString', 2], ['hasOwnProperty', 3], ['length', 4], ['name', 5]]));
// ---- seeded deep random structures
const keys = ['a', 'b', 'key', 'x1', '_y', '日本', 'a b', "o'k", '1', '22', '$z', 'é', 'longerPropertyName'];
const strs = ['', 'a', "it's", 'say "hi"', 'both \' and "', 'tick`s', '${x}', 'tab' + C(9) + 'x', 'nl' + NL + 'x', C(7), C(127), C(0x9f), 'ß日😀', 'x'.repeat(30), 'y'.repeat(75), 'z'.repeat(90) + NL + 'end', 'back' + C(92) + 'slash'];
const nums = [0, -0, 1, -1, 1.5, -2.5, 1e21, 1e-7, 123456789012345680000, 0.1, 255, 1e300, NaN, Infinity, -Infinity, 9007199254740993];
function gen(depth) {
  const k = r.int(depth <= 0 ? 4 : 9);
  if (k === 0) return r.pick(strs);
  if (k === 1) return r.pick(nums);
  if (k === 2) return r.pick([true, false, null]);
  if (k === 3) return undefined;
  if (k <= 5) return Array.from({ length: r.pick([0, 1, 2, 3, 6, 7, 8, 12, 30]) }, () => gen(depth - 1));
  const o = {}; const n = r.int(7);
  for (let i = 0; i < n; i++) Object.defineProperty(o, r.pick(keys) + (r.int(4) === 0 ? r.int(20) : ''), { value: gen(depth - 1), enumerable: true, writable: true, configurable: true });
  return o;
}
for (let i = 0; i < 400; i++) add(gen(1 + r.int(5)));

const rows = []; const seen = new Set();
for (const v of vals) {
  const input = enc(v);
  const key = JSON.stringify(input);
  if (seen.has(key)) continue; seen.add(key);
  rows.push({ input, output: util.inspect(v) });
}
const doc = { source: 'node built-in', function: 'util.inspect', produced: `node ${process.version}, by running the real code`, notes: 'extra classes for the util.inspect port: long multi-line strings, strings over 10000 units, arrays over 100 items, column grouping with wide/combining/zero-width characters, integer-like key order, odd keys, deep seeded random values (undefined/NaN/-0 nested are included and need a JsTree-capable port)', rows };
const head = JSON.stringify({ ...doc, rows: undefined }).slice(0, -1);
let text = head + ',"rows":[\n' + rows.map((x) => '  ' + JSON.stringify(x)).join(',\n') + '\n]}\n';
for (const cp of [0x2028, 0x2029, 0xfeff, 0x85]) text = text.split(C(cp)).join(C(92) + 'u' + cp.toString(16).padStart(4, '0'));
const out = process.env.GOLDEN_DIR || path.join(__dirname, '..');
fs.writeFileSync(path.join(out, 'js-util-inspect-extra.json'), text);
console.log('js-util-inspect-extra', rows.length, 'rows', (text.length / 1024).toFixed(0) + ' KB');
