// Extra golden kinds, made after the first rules were found, to attack the interplay of
// ignorable characters, marks, digits, ideographs and unlisted code points:
//
//   alpha-000  every string of length 0..4 over { 0, U+0301, space, a }           (341)
//   alpha-001  every string of length 0..5 over { 0, U+0301, U+0300, U+0378, a }  (3906)
//   alpha-002  every string of length 0..5 over { 0, U+0301, space, U+4E2D, e-acute, U+0378, a } (19608)
//   stress-000 20000 random strings of length 0..8 over 23 mixed symbols
//   stress-001 20000 random strings of length 0..12 over 15 symbols, a third of them ideographs
//
// Deterministic: the random sets come from a PRNG seeded by a fixed number.
import { rng } from './lib.mjs';

function allStrings(alphabet, maxLen) {
  const out = [''];
  let cur = [''];
  for (let n = 1; n <= maxLen; n++) {
    const next = [];
    for (const s of cur) for (const c of alphabet) next.push(s + c);
    out.push(...next);
    cur = next;
  }
  return out;
}

function randomSet(seed, pool, maxLen, count = 20000) {
  const r = rng(seed);
  const set = new Set();
  while (set.size < count) {
    const n = Math.floor(r() * (maxLen + 1));
    let s = '';
    for (let i = 0; i < n; i++) s += pool[Math.floor(r() * pool.length)];
    set.add(s);
  }
  return [...set];
}

export function stressSets() {
  const U = '́', Y = '̀', N = '͸';
  return {
    alpha: [
      allStrings(['0', U, ' ', 'a'], 4),
      allStrings(['0', U, Y, N, 'a'], 5),
      allStrings(['0', U, ' ', '中', 'é', N, 'a'], 5),
    ],
    stress: [
      randomSet(777, ['0', '5', U, Y, '̂', ' ', '-', '/', '中', '文', 'a', 'A', 'é', 'é', '', N, 'α', 'я', '한', '­', '\u0001', 'ǆ', 'ß'], 8),
      randomSet(4242, ['中', '中', '中', '文', '0', U, Y, ' ', ' ', '-', N, 'a', 'b', 'é', '\u0001'], 12),
    ],
  };
}

// unicode-000..007: strings of 1..3 (sets 0-3) or 1..6 (sets 4-7) code points, each drawn
// half from the code points the tables list and half uniformly from all of Unicode
// (surrogates and U+0000 left out), 20000 distinct strings per set.
import { listedCodePoints } from './lib.mjs';

export function unicodeSets() {
  const listed = [...listedCodePoints()].filter((c) => c > 0);
  const r = rng(99);
  const anyCp = () => {
    if (r() < 0.5) return listed[Math.floor(r() * listed.length)];
    for (;;) {
      const c = 1 + Math.floor(r() * 0x10fffe);
      if (c < 0xd800 || c > 0xdfff) return c;
    }
  };
  const sets = [];
  for (let k = 0; k < 8; k++) {
    const set = new Set();
    const maxLen = k < 4 ? 3 : 6;
    while (set.size < 20000) {
      const n = 1 + Math.floor(r() * maxLen);
      let s = '';
      for (let i = 0; i < n; i++) s += String.fromCodePoint(anyCp());
      set.add(s);
    }
    sets.push([...set]);
  }
  return sets;
}
