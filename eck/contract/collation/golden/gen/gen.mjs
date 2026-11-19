// Golden kind 2: generated strings, lengths 0..16, in sets of 20000.
// Every set mixes: random strings over all pools, single-script strings, strings over a
// tiny alphabet (many prefixes and near-equals), and families of variants that differ in
// exactly one thing (case, accents, punctuation, spaces, an ignorable character, length).
// Deterministic: each set is generated from a PRNG seeded by its name.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { rng, seedOf, SET_SIZE, SOURCES } from './lib.mjs';

const range = (a, b) => Array.from({ length: b - a + 1 }, (_, i) => a + i);
const valid = (c) => c > 0 && !(c >= 0xd800 && c <= 0xdfff) && c <= 0x10ffff;
const chars = (cps) => cps.filter(valid).map((c) => String.fromCodePoint(c));

function tableFacts() {
  const common = readFileSync(join(SOURCES, 'iso14651_t1_common'), 'utf8').split('\n');
  const ignorable = [];
  const combining = [];
  const contractions = [];
  for (const line of common) {
    let m = /^<U([0-9A-F]+)> IGNORE;IGNORE;IGNORE;/.exec(line);
    if (m) ignorable.push(parseInt(m[1], 16));
    m = /^<U([0-9A-F]+)> IGNORE;<[A-Z0-9-]+>;/.exec(line);
    if (m) combining.push(parseInt(m[1], 16));
    m = /^collating-element <[^>]+> from "((?:<U[0-9A-F]+>)+)"/.exec(line);
    if (m) {
      const seq = [...m[1].matchAll(/<U([0-9A-F]+)>/g)].map((x) => String.fromCodePoint(parseInt(x[1], 16)));
      contractions.push(seq.join(''));
    }
  }
  return { ignorable: chars(ignorable), combining: chars(combining), contractions };
}

const FACTS = tableFacts();
const ASCII_LETTERS = [...'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ'];
const DIGITS = [...'0123456789'];
const PUNCT = [...' !"#$%&\'()*+,-./:;<=>?@[]^_`{|}~'];
const CONTROLS = chars(range(1, 31));
const LATIN_ACC = chars([...range(0xc0, 0x24f).filter((c) => c !== 0xd7 && c !== 0xf7), ...range(0x1e00, 0x1eff)]);
// the same letters as base + combining mark(s)
const LATIN_NFD = LATIN_ACC.map((c) => c.normalize('NFD')).filter((s) => [...s].length > 1);
const MARKS = chars(range(0x300, 0x36f));
const SCRIPTS = {
  greek: chars([...range(0x370, 0x3ff), ...range(0x1f00, 0x1fff)]),
  cyrillic: chars(range(0x400, 0x52f)),
  hebrew: chars(range(0x591, 0x5f4)),
  arabic: chars(range(0x600, 0x6ff)),
  devanagari: chars(range(0x900, 0x97f)),
  thai: chars(range(0xe01, 0xe5b)),
  cjk: chars([...range(0x4e00, 0x4e00 + 800), ...range(0x3400, 0x3400 + 100), ...range(0x9f00, 0x9fff)]),
  hangul: chars([...range(0xac00, 0xac00 + 600), ...range(0x1100, 0x11ff)]),
  kana: chars(range(0x3041, 0x30ff)),
  emoji: chars([...range(0x1f300, 0x1f64f), ...range(0x1f900, 0x1f9ff), ...range(0x2600, 0x27bf)]),
  unlisted: chars([
    ...range(0xe000, 0xe0ff),
    ...[0x378, 0x379, 0x38b, 0xfffe, 0xffff, 0x1fffe, 0xf0000, 0xffffd, 0x10fffd, 0x20000, 0x2a6df],
    ...[0xa7ff, 0xd7a4, 0xd7fc, 0xfdd0, 0x1e8c5, 0x2fe0, 0x1b300],
    ...range(0x16fe0, 0x16fe7),
  ]),
  symbols: chars([...range(0x2190, 0x23ff), ...range(0x2500, 0x25ff), ...range(0xa0, 0xbf), 0x2022, 0x2026, 0x2030, 0x20ac, 0x2122]),
  other: chars([...range(0x531, 0x586), ...range(0x10a0, 0x10ff), ...range(0x1200, 0x1248), ...range(0x1000, 0x1050), ...range(0xd80, 0xdff)]),
};
const SCRIPT_NAMES = Object.keys(SCRIPTS);

export function genSet(name) {
  const rand = rng(seedOf(name));
  const pick = (a) => a[Math.floor(rand() * a.length)];
  const int = (a, b) => a + Math.floor(rand() * (b - a + 1));
  const seen = new Set();
  const out = [];
  const add = (s) => {
    if (out.length >= SET_SIZE) return;
    const cps = [...s];
    if (cps.length > 16) s = cps.slice(0, 16).join('');
    if (seen.has(s)) return;
    seen.add(s);
    out.push(s);
  };
  const atom = (kind) => {
    switch (kind) {
      case 0:
      case 1: return pick(ASCII_LETTERS);
      case 2: return pick(DIGITS);
      case 3: return pick(PUNCT);
      case 4: return pick(LATIN_ACC);
      case 5: return pick(LATIN_NFD);
      case 6: return pick(MARKS);
      case 7: return pick(CONTROLS);
      case 8: return pick(FACTS.ignorable);
      case 9: return pick(FACTS.combining);
      case 10: return pick(FACTS.contractions);
      default: return pick(SCRIPTS[pick(SCRIPT_NAMES)]);
    }
  };
  const randomString = (maxLen, kinds) => {
    const n = int(0, maxLen);
    let s = '';
    for (let i = 0; i < n; i++) s += atom(pick(kinds));
    return s;
  };
  const ALLK = range(0, 11);
  const LATINK = [0, 0, 0, 1, 1, 2, 3, 3, 4, 5, 6, 8, 10];
  const smallAlphabet = () => {
    const k = int(2, 6);
    const alpha = [];
    for (let i = 0; i < k; i++) alpha.push(atom(pick([0, 0, 1, 3, 4, 5, 6, 8, 10, 11])));
    const n = int(0, 7);
    let s = '';
    for (let i = 0; i < n; i++) s += pick(alpha);
    return s;
  };
  const baseWord = () => {
    const n = int(1, 7);
    let s = '';
    for (let i = 0; i < n; i++) s += atom(pick([0, 0, 0, 1, 1, 2, 4, 5, 10]));
    return s;
  };
  const flipCase = (s, at) => {
    const cs = [...s];
    const c = cs[at];
    const u = c.toUpperCase();
    const l = c.toLowerCase();
    cs[at] = c === l ? ([...u].length === 1 ? u : c) : l;
    return cs.join('');
  };
  const family = () => {
    const base = baseWord();
    const cs = [...base];
    add(base);
    const kinds = int(3, 8);
    for (let k = 0; k < kinds; k++) {
      const m = int(0, 9);
      const at = cs.length ? int(0, cs.length - 1) : 0;
      const ins = (str, pos) => {
        const a = [...cs];
        a.splice(pos, 0, str);
        return a.join('');
      };
      switch (m) {
        case 0: if (cs.length) add(flipCase(base, at)); break; // case only
        case 1: add(ins(pick([' ', ' ', '-', '_', '.', ',', "'", '/']), int(0, cs.length))); break; // punctuation only
        case 2: add(' ' + base); add(base + ' '); add(ins(' ', int(0, cs.length))); break; // spaces
        case 3: add(ins(pick(FACTS.ignorable), int(0, cs.length))); break; // ignorable character
        case 4: if (cs.length) { const a = [...cs]; a[at] = pick(LATIN_ACC); add(a.join('')); } break; // accent, precomposed
        case 5: if (cs.length) { const a = [...cs]; a[at] = a[at] + pick(MARKS); add(a.join('')); } break; // accent, combining
        case 6: add(cs.slice(0, int(0, cs.length)).join('')); break; // prefix
        case 7: add(base + atom(pick(ALLK))); break; // extension
        case 8: add(ins(pick(CONTROLS), int(0, cs.length))); break;
        default: { // swap one letter for an accented form of the same base letter
          if (cs.length) {
            const c = cs[at];
            const p = [...LATIN_ACC, ...LATIN_NFD].filter((x) => x.normalize('NFD')[0] === c);
            if (p.length) { const a = [...cs]; a[at] = pick(p); add(a.join('')); }
          }
        }
      }
    }
  };
  while (out.length < SET_SIZE) {
    const r = rand();
    if (r < 0.22) add(randomString(16, ALLK));
    else if (r < 0.40) add(randomString(16, LATINK));
    else if (r < 0.50) {
      const sc = SCRIPTS[pick(SCRIPT_NAMES)];
      const n = int(0, 16);
      let s = '';
      for (let i = 0; i < n; i++) s += rand() < 0.15 ? atom(pick([0, 2, 3])) : pick(sc);
      add(s);
    } else if (r < 0.65) add(smallAlphabet());
    else family();
  }
  return out;
}
