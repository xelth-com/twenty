// Shared helpers of the golden generators.
// Tagged JS values: see ../README.md. Never write a raw U+2028 / backslash-u escape in generator
// source through a shell here-document; build such characters with String.fromCharCode.
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');

const GOLDEN_DIR = process.env.GOLDEN_DIR || path.join(__dirname, '..');

// ---- tagged encoding -------------------------------------------------------------------
function enc(v) {
  if (v === undefined) return { $js: 'undefined' };
  if (typeof v === 'number') {
    if (Number.isNaN(v)) return { $js: 'NaN' };
    if (v === Infinity) return { $js: 'Infinity' };
    if (v === -Infinity) return { $js: '-Infinity' };
    if (Object.is(v, -0)) return { $js: '-0' };
    return v;
  }
  if (typeof v === 'function') return { $js: 'function' };
  if (v === null || typeof v !== 'object') return v;
  if (v instanceof Set) return { $js: 'Set', values: [...v].map(enc) };
  if (v instanceof Date) return { $js: 'Date', iso: v.toISOString() };
  if (Array.isArray(v)) return v.map(enc);
  const o = {};
  for (const [k, x] of Object.entries(v)) Object.defineProperty(o, k, { value: enc(x), enumerable: true, writable: true, configurable: true });
  return o;
}
function dec(v) {
  if (v === null || typeof v !== 'object') return v;
  if (Array.isArray(v)) return v.map(dec);
  if (typeof v.$js === 'string') {
    switch (v.$js) {
      case 'undefined': return undefined;
      case 'NaN': return NaN;
      case 'Infinity': return Infinity;
      case '-Infinity': return -Infinity;
      case '-0': return -0;
      case 'Set': return new Set(v.values.map(dec));
      case 'Date': return new Date(v.iso);
      case 'function': return () => {};
    }
  }
  const o = {};
  // an own "__proto__" key must stay an own property (plain assignment would set the prototype)
  for (const [k, x] of Object.entries(v)) Object.defineProperty(o, k, { value: dec(x), enumerable: true, writable: true, configurable: true });
  return o;
}

// ---- seeded random ---------------------------------------------------------------------
function rng(name) {
  let a = crypto.createHash('sha256').update(name).digest().readUInt32LE(0) >>> 0;
  const rnd = () => { a |= 0; a = (a + 0x6d2b79f5) | 0; let t = Math.imul(a ^ (a >>> 15), 1 | a); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t; return ((t ^ (t >>> 14)) >>> 0) / 4294967296; };
  const pick = (arr) => arr[Math.floor(rnd() * arr.length)];
  const int = (n) => Math.floor(rnd() * n);
  const str = (alpha, maxLen) => { const n = int(maxLen + 1); let s = ''; for (let i = 0; i < n; i++) s += pick(alpha); return s; };
  return { rnd, pick, int, str };
}

// ---- running upstream ------------------------------------------------------------------
function run(fn) {
  try {
    return { output: enc(fn()) };
  } catch (e) {
    const t = { message: String(e && e.message !== undefined ? e.message : e), code: e && e.code !== undefined ? String(e.code) : null, class: e && e.constructor ? e.constructor.name.replace(/[0-9]+$/, '') : null };
    if (e && e.userFriendlyMessage !== undefined) {
      const u = e.userFriendlyMessage;
      t.userFriendlyMessage = typeof u === 'string' ? u : u && u.message !== undefined ? u.message : null;
    }
    return { throws: t };
  }
}

function row(input, fn, extra = {}) {
  const r = run(fn);
  return { ...extra, input: enc(input), ...r };
}

function dedupe(rows) {
  const seen = new Set(); const out = [];
  for (const r of rows) { const k = JSON.stringify([r.function ?? null, r.fixture ?? null, r.input]); if (!seen.has(k)) { seen.add(k); out.push(r); } }
  return out;
}

const NODE = process.version;
// ---- rows that a JSON-only Rust API cannot reasonably be asked to take: marked optional with a reason
const anyTag = (v, tags) => v !== null && typeof v === 'object' && (Array.isArray(v) ? v.some((x) => anyTag(x, tags)) : (typeof v.$js === 'string' ? tags.includes(v.$js) : Object.values(v).some((x) => anyTag(x, tags))));
const nestedTag = (v) => v !== null && typeof v === 'object' && !(typeof v.$js === 'string') && anyTag(v, ['undefined', 'NaN', 'Infinity', '-Infinity', '-0']);
const arrUndef = (v) => v !== null && typeof v === 'object' && (Array.isArray(v) ? v.some((x) => (x !== null && typeof x === 'object' && x.$js === 'undefined') || arrUndef(x)) : Object.values(v).some(arrUndef));
const jsonLimit = (r) => { const t = JSON.stringify(r.input); return t.includes('1e999') || t.includes('ud800') || t.includes('[[[[[[[[[[[[[[[[[[[[[[[[[[[[[['); };
const NUMTAGS = ['NaN', 'Infinity', '-Infinity', '-0'];
const OPTIONAL_RULES = {
  'rest-pagination-params': (r) => (anyTag(r.input, NUMTAGS) ? 'an Express query value is never NaN, Infinity or -0' : null),
  'rest-flag-params': (r) => (anyTag(r.input, NUMTAGS) ? 'an Express query value is never NaN, Infinity or -0' : (arrUndef(r.input) ? 'undefined inside an array cannot occur in a query string' : (jsonLimit(r) ? 'JSON.parse accepts 1e999, lone surrogates and nesting over 128 that serde_json rejects: declare it, do not hand-roll a parser' : null))),
  'js-util-inspect': (r) => (nestedTag(r.input) ? 'undefined/NaN/-0 nested in an array or object cannot occur in the JSON domain' : null),
  'shared-isEmptyObject-isPlainObject': (r) => ((anyTag(r.input, NUMTAGS) || nestedTag(r.input)) ? 'only a top-level undefined (None) is required to be expressible; NaN/Infinity/-0 are not JSON' : null),
  'js-Number': (r) => (nestedTag(r.input) ? 'undefined nested in an array cannot occur in the JSON domain' : null),
};
function writeGolden(name, header, rows) {
  rows = dedupe(rows);
  if (OPTIONAL_RULES[name]) rows = rows.map((r) => { const why = OPTIONAL_RULES[name](r); return why ? { ...r, optional: true, why } : r; });
  const doc = { source: header.source, function: header.function, produced: `node ${NODE}, by running the real code`, ...header.extra, rows };
  const file = path.join(GOLDEN_DIR, name + '.json');
  fs.mkdirSync(GOLDEN_DIR, { recursive: true });
  // one row per line keeps diffs and `grep -c '"input"'` meaningful
  const head = JSON.stringify({ ...doc, rows: undefined }).slice(0, -1);
  const body = rows.map((r) => '  ' + JSON.stringify(r)).join(',\n');
  let text = head + ',"rows":[\n' + body + '\n]}\n';
  // JSON.stringify leaves U+2028/2029 (and BOM, NEL) raw; escape them so no tool can mangle the file
  for (const cp of [0x2028, 0x2029, 0xfeff, 0x85]) text = text.split(String.fromCharCode(cp)).join(String.fromCharCode(92) + 'u' + cp.toString(16).padStart(4, '0'));
  fs.writeFileSync(file, text);
  console.log(name.padEnd(46), String(rows.length).padStart(6), 'rows', (fs.statSync(file).size / 1024).toFixed(0) + ' KB');
  return rows.length;
}

const CH = {
  CR: String.fromCharCode(13), LF: String.fromCharCode(10), TAB: String.fromCharCode(9), VT: String.fromCharCode(11), FF: String.fromCharCode(12),
  NUL: String.fromCharCode(0), ESC: String.fromCharCode(27), BS: String.fromCharCode(92), LS: String.fromCharCode(0x2028), PS: String.fromCharCode(0x2029),
  NBSP: String.fromCharCode(0xa0), BOM: String.fromCharCode(0xfeff), NEL: String.fromCharCode(0x85), ZWSP: String.fromCharCode(0x200b), IDEO: String.fromCharCode(0x3000),
  EMOJI: String.fromCodePoint(0x1f600), LONE: String.fromCharCode(0xd800), DEL: String.fromCharCode(127), E_ACUTE: String.fromCharCode(0xe9), SZ: String.fromCharCode(0xdf), CJK: String.fromCharCode(0x65e5),
};

// true when the (already encoded or raw) input holds a value a JSON-only Rust port cannot express
function nonJson(v) {
  if (typeof v === 'function' || v instanceof Date) return true;
  if (v && typeof v === 'object' && !Array.isArray(v) && Object.getPrototypeOf(v) === null) return true;
  if (v && typeof v === 'object') return Object.values(v).some(nonJson);
  return false;
}

module.exports = { nonJson, enc, dec, rng, run, row, writeGolden, CH, GOLDEN_DIR, U: require(process.env.UPSTREAM_CJS || './upstream.cjs') };
