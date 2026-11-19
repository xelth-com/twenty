// Golden data for the JS built-ins the ports lean on. Source of truth: this Node's own built-ins.
const util = require('util');
const { enc, dec, rng, row, writeGolden, CH } = require('./lib.js');

const hdr = (fn, extra = {}) => ({ source: 'node built-in', function: fn, extra });

// ---------- numeric strings: parseInt / parseFloat / Number -----------------------------------
const numAlpha = ['0', '1', '2', '7', '9', '.', 'e', 'E', '+', '-', 'x', 'X', 'b', 'o', 'a', 'f', ' ', CH.TAB, CH.LF, CH.CR, CH.NBSP, CH.BOM, CH.NEL, CH.LS, CH.ZWSP, CH.IDEO, 'Infinity', 'Infinityx', 'NaN', '_', ',', '00', '0x', '1e', 'e5'];
const numFixed = ['', ' ', '0', '-0', '+0', '1', '12', '12abc', '-12abc', '007', '99999999999999999999', '123456789012345678901234567890', '9007199254740993', '9223372036854775807', '9223372036854775808', '18446744073709551616',
  '0x10', '-0x10', '+0x10', '0X1F', '0x', '0xFFFFFFFFFFFFFFFFFF', '0b101', '0B11', '0o17', '0O7', '1e3', '1E3', '1e+3', '1e-3', '1e', '1e+', '.5', '5.', '.', '-.5e-2', '1.5e', '1.5e3x', '3.14abc', '-3.14', '+3.14', '1_000', '1,5',
  'Infinity', '-Infinity', '+Infinity', 'InfinityX', 'Infinityx', '-Infinityx', 'infinity', 'INFINITY', 'NaN', 'nan', 'abc', 'e5', '-', '+', '--1', '+-1', '1 2', ' 12 ', CH.TAB + '12' + CH.LF, CH.NBSP + '5', '5' + CH.NBSP, CH.BOM + '5', '5' + CH.BOM, CH.NEL + '5', '5' + CH.NEL, CH.LS + '5', CH.ZWSP + '5', CH.IDEO + '5',
  '1e1000', '-1e1000', '1e-1000', '0.0000001', '1e-7', '0.1', '0.30000000000000004', '4.35', '123456789.123456789', '1.7976931348623157e308', '1.7976931348623159e308', '5e-324', '2e-324', '0e0', '-0e0', '00', '0.0', '1.', '1.e3', '+.5', '-.5', '.e3', 'e', 'E3'];
function genNumStrings(name, extraFixed = []) {
  const r = rng(name); const out = [...numFixed, ...extraFixed];
  for (let i = 0; i < 900; i++) out.push(r.str(numAlpha, 7));
  for (let i = 0; i < 100; i++) { let s = ''; const n = 1 + r.int(30); for (let j = 0; j < n; j++) s += String(r.int(10)); out.push((r.rnd() < 0.2 ? '-' : '') + s); }
  return out;
}
{
  const ins = genNumStrings('js-parseInt');
  writeGolden('js-parseInt', hdr('parseInt(value) - no radix, exactly as upstream calls it (format-field-values.util.ts:30)', { notes: 'upstream never passes a radix' }), ins.map((s) => row(s, () => parseInt(s))));
}
{
  const ins = genNumStrings('js-parseFloat');
  writeGolden('js-parseFloat', hdr('parseFloat(value) (format-field-values.util.ts:33, parse-number-value.util.ts:19)'), ins.map((s) => row(s, () => parseFloat(s))));
}
{
  const r = rng('js-Number');
  const ins = genNumStrings('js-Number');
  const vals = [...ins, true, false, null, 0, 1, -1, 1.5, -0, NaN, Infinity, -Infinity, 1e21, 1e-7, [], [5], ['5'], [1, 2], [[]], [null], [undefined], [' 7 '], {}, { a: 1 }, undefined, 1e300, 2 ** 53];
  writeGolden('js-Number', hdr('Number(value) and unary +value (parse-limit/parse-depth use +query.limit; validate-numeric uses Number(value))'), vals.map((v) => row(v, () => Number(v))));
}

// ---------- String(number) / template-literal number formatting -----------------------------
{
  const r = rng('js-String-number');
  const nums = [0, -0, 1, -1, 0.5, 1.5, -2.5, 100, 123456789, 1e15, 1e20, 123456789012345680000, 1e21, -1e21, 1e22, 1.5e21, 1e300, 1.7976931348623157e308, 9007199254740991, 9007199254740992, 2 ** 63, 2 ** 64, -(2 ** 63), 12345678901234567890, 0.1, 0.1 + 0.2, 4.35, 1e-5, 1e-6, 0.000001, 0.0000001, 1e-7, 1.5e-7, 123e-9, 5e-324, 2.2250738585072014e-308, NaN, Infinity, -Infinity, 999999999999999900000, 1e21 - 1e5];
  for (let i = 0; i < 500; i++) {
    const k = r.int(5);
    if (k === 0) nums.push(r.int(2000000) - 1000000);
    else if (k === 1) nums.push((r.rnd() - 0.5) * Math.pow(10, r.int(30) - 10));
    else if (k === 2) nums.push(Math.pow(10, r.int(40) - 12) * (1 + r.int(9)));
    else if (k === 3) nums.push(Math.round(r.rnd() * 1e6) / Math.pow(10, r.int(10)));
    else nums.push(r.rnd() * Math.pow(2, r.int(80)));
  }
  writeGolden('js-String-number', hdr('String(number) / `${number}` (error messages interpolate numbers)', { notes: 'input is a number, tagged when NaN/Infinity/-0; output is the string' }), nums.map((n) => row(n, () => String(n))));
}

// ---------- util.inspect --------------------------------------------------------------------
{
  const r = rng('js-util-inspect');
  const strAlpha = ['a', 'b', 'c', ' ', "'", '"', '`', CH.BS, CH.LF, CH.TAB, CH.CR, CH.E_ACUTE, CH.CJK, CH.NUL, CH.ESC, CH.LS, 'x', '1', '{', '[', ',', CH.EMOJI, CH.DEL, CH.NBSP, CH.SZ];
  const keyPool = ['a', 'b', 'key', '$x', '_y', '1', '12', 'a-b', 'a b', '', CH.E_ACUTE, 'class', 'constructor', CH.CJK, '0x', 'a.b', 'Z', 'x1'];
  const numPool = [0, 1, -1, 42, 1.5, -2.5, 1e21, 1e-7, 123456789.123, 1e300, 5e-324, 0.1, 100, 2 ** 53, 2 ** 63, 12345678901234567890, 1e20, 999999999999999900000, 0.000001, -0, 7, 255, 65536];
  function gen(depth) {
    const x = r.rnd();
    if (depth > 4 || x < 0.35) {
      const k = r.rnd();
      if (k < 0.4) return r.str(strAlpha, 14);
      if (k < 0.7) return r.pick(numPool);
      if (k < 0.85) return r.pick([true, false]);
      return null;
    }
    if (x < 0.7) { const n = r.int(r.rnd() < 0.25 ? 32 : 7); return Array.from({ length: n }, () => gen(depth + 1)); }
    const n = r.int(6); const o = {}; for (let i = 0; i < n; i++) o[r.pick(keyPool)] = gen(depth + 1); return o;
  }
  const hand = ['', 'x', "it's", 'say "hi"', "it's \"q\"", "it's \"q\" `b`", 'a' + CH.TAB + 'b', 'a' + CH.CR + 'b', 'a' + CH.LF + 'b', 'a' + CH.BS + 'b', 'a' + CH.NUL + 'b', 'a' + CH.ESC + 'b', CH.E_ACUTE, CH.CJK + CH.EMOJI, 'x'.repeat(100), 'x'.repeat(200),
    0, -0, 1, 1.5, 1e21, 1e-7, 12345678901234567890, 2 ** 63, NaN, Infinity, -Infinity, true, false, null, undefined,
    [], {}, [[]], [{}], [1], [1, 2, 3], ['a'], ["it's"], [null], [undefined], [NaN], [-0],
    JSON.parse('{"__proto__":1}'), JSON.parse('{"a":{"__proto__":[1]}}'), { key: 'value' }, { $x: 1 }, { 'a-b': 1 }, { 1: 'a' }, { a: undefined }, { a: NaN },
    [1, 2, 3, 4, 5, 6], [1, 2, 3, 4, 5, 6, 7], Array.from({ length: 27 }, (_, i) => i), Array.from({ length: 101 }, (_, i) => i), ['a', 'b', 'c', 'd', 'e', 'f', 'g'], Array.from({ length: 8 }, (_, i) => 'item number ' + i),
    [[[1]]], [[[[1]]]], { a: { b: { c: 1 } } }, { a: { b: { c: { d: 1 } } } }, [{ a: [{ b: [1] }] }],
    { alpha: 'aaaaaaaaaaaa', beta: 'bbbbbbbbbbbbbb', gamma: 'cccccccccccccc', delta: 'dddddddddddd', e: 'eeeeee' }, { a: 'x'.repeat(100) }, ['x'.repeat(80)], ['x'.repeat(30), 'y'.repeat(30), 'z'.repeat(30)],
    { a: 1, b: [1, 2], c: { d: 'e' } }, [{ a: 1, b: 2 }, { a: 3, b: 4 }], ['a', 1, null, true, { k: 'v' }]];
  const vals = [...hand];
  const seenV = new Set(vals.map((v) => JSON.stringify(enc(v)))); for (let i = 0; seenV.size < 760 && i < 200000; i++) { const v = gen(0); const k = JSON.stringify(enc(v)); if (k.length < 500 && !seenV.has(k)) { seenV.add(k); vals.push(v); } }
  writeGolden('js-util-inspect', hdr("util.inspect(value) with default options, as upstream's validators interpolate it (import { inspect } from 'util')", { notes: 'inputs are JSON values plus tagged undefined/NaN/-0/Infinity; output is the exact string' }), vals.map((v) => row(v, () => util.inspect(v))));
}

// ---------- String.prototype.trim ------------------------------------------------------------
{
  const r = rng('js-string-trim');
  const ws = [' ', CH.TAB, CH.LF, CH.CR, CH.VT, CH.FF, CH.NBSP, CH.BOM, CH.NEL, CH.LS, CH.PS, CH.ZWSP, CH.IDEO, String.fromCharCode(0x1680), String.fromCharCode(0x2000), String.fromCharCode(0x200a), String.fromCharCode(0x202f), String.fromCharCode(0x205f), String.fromCharCode(0x180e), CH.NUL];
  const ins = ['', ' ', 'a', ' a ', CH.NEL + 'a' + CH.NEL, CH.BOM + 'a'];
  for (const w of ws) { ins.push(w); ins.push(w + 'a' + w); ins.push('a' + w + 'b'); }
  for (let i = 0; i < 200; i++) ins.push(r.str([...ws, 'a', 'b', ','], 6));
  writeGolden('js-string-trim', hdr('String.prototype.trim (parse-fields-rest-request.util.ts:34 trims every field name)'), ins.map((s) => row(s, () => s.trim())));
}

// ---------- JSON.parse (informational: see README, not part of the required fix list) ---------
{
  const r = rng('js-JSON-parse');
  const ins = ['', ' ', '[]', '{}', 'null', 'true', '1', '-0', '1e999', '-1e999', '1e-999', '[1e999]', '12345678901234567890', '1.0', '[1.0,1.5,-0,1e21]', '"a"', "'a'", '[1,]', '{"a":1,}', '{a:1}', '[NaN]', '[Infinity]', '{"a":1,"a":2}', '{"__proto__":1}', '{"__proto__":{"x":1}}',
    '"\\ud800"', '"\\udc00"', '"\\ud83d\\ude00"', '"' + CH.LS + '"', '"' + CH.LF + '"', '"a\\u0000b"', '[' + '['.repeat(200) + ']'.repeat(200) + ']', '[' + '['.repeat(50) + ']'.repeat(50) + ']', ' [1] ', '[1] x', '0123', '+1', '.5', '5.', '0x10', '"\\x41"', '"\\/"', 'not-valid-json', '{"a":[1,2,{"b":null}]}', '[true,false,null]', '{"1":1,"b":2,"0":3}'];
  const alpha = ['[', ']', '{', '}', ',', ':', '"', 'a', '1', ' ', 'null', 'true', '-', '.', 'e'];
  for (let i = 0; i < 250; i++) ins.push(r.str(alpha, 10));
  writeGolden('js-JSON-parse', hdr('JSON.parse(text) (aggregate / group_by / order_by / raw-json parsers)', { status: 'informational', notes: 'serde_json differs on 1e999, lone surrogates, depth > 128, -0, big integers; the fix list only asks for these to be declared' }), ins.map((s) => row(s, () => JSON.parse(s))));
}
