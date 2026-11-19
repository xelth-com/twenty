// Golden kind `deep`: strings built to break the rules of levels 2 and 4 (R4, R5 of the notes)
// where the other sets are thin. Six sets of 20000 distinct strings, lengths up to 64 code
// points. Deterministic: each set is generated from a PRNG seeded by its name.
//
//  A  long runs: 2..40 consecutive elements of the <SPECIAL> section (digits, symbols,
//     punctuation, marks, controls, unlisted code points), alone, between letters, at the start
//     and at the end of the text, and several runs in one text separated by one LATIN, GREC or
//     CYRIL letter or by one ideograph;
//  B  the end of a run varied: the same run ended by a letter of each forward section, by an
//     ideograph, by a collating element, by an unlisted code point, by the end of the text;
//     families that differ only in that, and only in the order of two marks deep inside a run;
//  C  ideographs: 1..60 before, between and after digits and marks, including families that
//     differ only in how many ideographs precede one weight;
//  D  prefixes of one another inside a run.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { rng, seedOf, SET_SIZE, SOURCES } from './lib.mjs';

export const DEEP_SETS = 6;
const MAX_CPS = 64;

const range = (a, b) => Array.from({ length: b - a + 1 }, (_, i) => a + i);
const chars = (cps) => cps.map((c) => String.fromCodePoint(c));

function contractionsOfTheTable() {
  const out = [];
  for (const line of readFileSync(join(SOURCES, 'iso14651_t1_common'), 'utf8').split('\n')) {
    const m = /^collating-element <[^>]+> from "((?:<U[0-9A-F]+>)+)"/.exec(line);
    if (m) out.push([...m[1].matchAll(/<U([0-9A-F]+)>/g)].map((x) => String.fromCodePoint(parseInt(x[1], 16))).join(''));
  }
  return out;
}

const DIGITS = [...'0123456789'];
const MARKS = chars(range(0x300, 0x36f));
const PUNCT = [...' !"#$%&\'()*+,-./:;<=>?@[]^_`{|}~'];
const WEIGHTED_SYMBOLS = [...'€£¥$²³¹½¼①②Ⅰ'];
const CONTROLS = chars(range(1, 31));
const UNLISTED = chars([0x378, 0x379, 0xe000, 0xe001, 0xf8ff, 0x20000, 0x2a6df, 0x10fffd, 0xf0000, 0xac00, 0xd7a3, 0xfffe, 0x1fffe, 0x3400]);
const LATIN = [...'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ'];
const GREC = chars(range(0x3b1, 0x3c9));
const CYRIL = chars(range(0x430, 0x44f));
const ENDERS_LETTER = [...LATIN, 'é', 'Ä', ...GREC, ...CYRIL, 'א', 'ب', 'ก', 'अ', 'ա', 'ა', 'Ａ', 'ß', 'æ'];
const CONTRACTIONS = contractionsOfTheTable();
const cpLen = (s) => [...s].length;

export function deepSet(name) {
  const rand = rng(seedOf(name));
  const pick = (a) => a[Math.floor(rand() * a.length)];
  const int = (a, b) => a + Math.floor(rand() * (b - a + 1));
  const han = () => String.fromCodePoint(int(0x4e00, 0x9fa5));
  const specialElem = () => {
    const r = rand();
    if (r < 0.3) return pick(DIGITS);
    if (r < 0.55) return pick(MARKS);
    if (r < 0.75) return pick(PUNCT);
    if (r < 0.82) return pick(CONTROLS);
    if (r < 0.92) return pick(UNLISTED);
    return pick(WEIGHTED_SYMBOLS);
  };
  const run = (min, max) => {
    const n = int(min, max);
    let s = '';
    for (let i = 0; i < n; i++) s += specialElem();
    return s;
  };
  const letter = () => pick(ENDERS_LETTER);
  const separator = () => (rand() < 0.5 ? pick([...LATIN, ...GREC, ...CYRIL]) : han());

  const seen = new Set();
  const out = [];
  const add = (s) => {
    if (out.length >= SET_SIZE || cpLen(s) > MAX_CPS || s.includes('\0') || seen.has(s)) return;
    seen.add(s);
    out.push(s);
  };

  // A: long runs in their surroundings
  const catA = () => {
    const kind = int(0, 5);
    const r = () => run(2, 40);
    switch (kind) {
      case 0: add(r()); break;
      case 1: add(letter() + r() + letter()); break;
      case 2: add(r() + letter()); break;
      case 3: add(letter() + r()); break;
      case 4: {
        let s = '';
        const n = int(2, 4);
        for (let i = 0; i < n; i++) s += (i ? separator() : '') + run(2, 14);
        add(s);
        break;
      }
      default: {
        let s = rand() < 0.5 ? letter() : '';
        const n = int(2, 4);
        for (let i = 0; i < n; i++) s += run(2, 12) + separator();
        add(s);
      }
    }
  };

  // B: what ends a run, and the order of two marks inside it
  const enders = () => [
    '', letter(), letter(), letter(), pick(LATIN), pick(GREC), pick(CYRIL), han(), pick(CONTRACTIONS), pick(UNLISTED), pick(CONTRACTIONS),
  ];
  const catB = () => {
    const pre = rand() < 0.5 ? '' : letter();
    const suf = rand() < 0.4 ? run(0, 3) + letter() : '';
    if (rand() < 0.5) {
      const base = run(2, 38);
      for (const e of enders()) add(pre + base + e + suf);
    } else {
      // two different marks side by side deep inside a long run, in both orders
      const left = run(1, 18), right = run(1, 18);
      const m1 = pick(MARKS);
      let m2 = pick(MARKS);
      while (m2 === m1) m2 = pick(MARKS);
      for (const e of enders()) {
        add(pre + left + m1 + m2 + right + e + suf);
        add(pre + left + m2 + m1 + right + e + suf);
      }
    }
  };

  // C: many ideographs
  const catC = () => {
    const kind = int(0, 3);
    if (kind === 0) {
      // how many ideographs precede one weight (and a run) - a family over the count
      const h = han();
      const body = run(1, 5) + (rand() < 0.7 ? letter() : '');
      const counts = [0, 1, 2, 3, int(4, 12), int(13, 25), int(26, 40), int(41, 60), int(1, 60)];
      for (const n of counts) add(h.repeat(n) + body);
      const mid = run(1, 3);
      for (const n of counts) add(letter() + mid + h.repeat(n) + body);
    } else if (kind === 1) {
      let s = '';
      const n = int(2, 5);
      for (let i = 0; i < n; i++) s += han().repeat(int(1, 12)) + run(1, 4);
      add(s);
      add(s + letter());
    } else if (kind === 2) {
      add(han().repeat(int(1, 60)) + run(1, 6) + han().repeat(int(0, 6)));
      add(run(1, 6) + han().repeat(int(1, 60)) + run(1, 6));
    } else {
      // distinct ideographs in a row, then weights
      let s = '';
      for (let i = int(1, 60); i > 0; i--) s += han();
      add(s + run(1, 4) + letter());
      add(s + ' ' + run(0, 2));
    }
  };

  // D: a text and its prefixes inside a run
  const catD = () => {
    const pre = rand() < 0.5 ? '' : letter();
    const full = pre + run(5, 50);
    const chars_ = [...full];
    const cuts = new Set([chars_.length]);
    for (let i = 0; i < 8; i++) cuts.add(int(Math.max(1, [...pre].length), chars_.length));
    for (const k of cuts) add(chars_.slice(0, k).join(''));
    if (rand() < 0.5) add(full + letter());
  };

  while (out.length < SET_SIZE) {
    const r = rand();
    if (r < 0.3) catA();
    else if (r < 0.6) catB();
    else if (r < 0.8) catC();
    else catD();
  }
  return out;
}

// Sets deep-006.. : the same material, but aimed at what the first six sets left thin: many
// ideographs in front of a long run (the count of R5 well above 20), and texts that differ only
// in where among N ideographs a few weights stand (R4's position number up to 60 with the
// level-1 sequence unchanged).
export const DEEP2_FIRST = DEEP_SETS;
export const DEEP2_SETS = 4;

export function deepSet2(name) {
  const rand = rng(seedOf(name));
  const pick = (a) => a[Math.floor(rand() * a.length)];
  const int = (a, b) => a + Math.floor(rand() * (b - a + 1));
  const han = () => String.fromCodePoint(int(0x4e00, 0x9fa5));
  const specialElem = () => {
    const r = rand();
    if (r < 0.3) return pick(DIGITS);
    if (r < 0.55) return pick(MARKS);
    if (r < 0.75) return pick(PUNCT);
    if (r < 0.82) return pick(CONTROLS);
    if (r < 0.92) return pick(UNLISTED);
    return pick(WEIGHTED_SYMBOLS);
  };
  const run = (min, max) => {
    const n = int(min, max);
    let s = '';
    for (let i = 0; i < n; i++) s += specialElem();
    return s;
  };
  const seen = new Set();
  const out = [];
  const add = (s) => {
    if (out.length >= SET_SIZE || cpLen(s) > MAX_CPS || s.includes('\0') || seen.has(s)) return;
    seen.add(s);
    out.push(s);
  };
  const ender = () => pick(['', pick(ENDERS_LETTER), pick(ENDERS_LETTER), pick(LATIN), pick(GREC), pick(CYRIL), han(), pick(CONTRACTIONS), pick(UNLISTED)]);

  // E: n ideographs, then a long run, then what ends it; n and the run length vary by one
  const catE = () => {
    const h = han();
    const n0 = int(18, 34);
    const body = run(24, 40);
    const b = [...body];
    for (const e of [ender(), ender(), ender(), '']) {
      for (const dn of [-2, -1, 0, 1, 2]) add(h.repeat(n0 + dn) + body + e);
      for (const cut of [b.length - 2, b.length - 1, b.length]) add(h.repeat(n0) + b.slice(0, cut).join('') + e);
      // the ideographs interleaved with one other element decide when the count restarts
      add(h.repeat(n0) + pick(LATIN) + body + e);
      add(h.repeat(n0 >> 1) + pick(DIGITS) + h.repeat(n0 >> 1) + body + e);
    }
  };

  // F: N ideographs with a few level-4-only weights (spaces, controls) or digits among them at
  // different places: the level-1 sequence is the same, only the position numbers differ
  const catF = () => {
    const N = int(8, 60);
    const items = [];
    for (let i = int(1, 4); i > 0; i--) items.push(rand() < 0.6 ? pick(PUNCT) : rand() < 0.5 ? pick(CONTROLS) : pick(DIGITS));
    const h = han();
    for (let v = 0; v < 10; v++) {
      const pos = items.map(() => int(0, N)).sort((x, y) => x - y);
      let s = '';
      let k = 0;
      for (let i = 0; i <= N; i++) {
        while (k < pos.length && pos[k] === i) s += items[k++];
        if (i < N) s += h;
      }
      add(s);
      add(s + pick(LATIN));
    }
  };

  // G: a long run split by ideographs: how many ideographs stand between two runs
  const catG = () => {
    const r1 = run(3, 14), r2 = run(3, 14), h = han();
    const t = ender();
    for (const n of [0, 1, 2, 3, int(4, 10), int(11, 25), int(26, 40)]) add(r1 + h.repeat(n) + r2 + t);
    for (const n of [1, 2, 5, int(6, 20)]) add(h.repeat(n) + r1 + h.repeat(n) + r2 + t);
  };

  while (out.length < SET_SIZE) {
    const r = rand();
    if (r < 0.4) catE();
    else if (r < 0.75) catF();
    else catG();
  }
  return out;
}
