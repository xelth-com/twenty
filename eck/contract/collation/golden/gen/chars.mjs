// Golden kind 1: every code point the tables give a weight to, as a one-character
// string, plus 5000 code points they do not list; in shuffled sets of at most 20000.
// Deterministic: the shuffle and the sample come from a PRNG seeded by the set kind.
import { listedCodePoints, rng, seedOf, chunk, oracleOrder, writeSet, GOLDEN } from './lib.mjs';
import { join } from 'node:path';

export function charSets() {
  const listed = listedCodePoints();
  listed.delete(0); // Postgres text cannot hold U+0000
  const rand = rng(seedOf('chars'));
  const pool = { assigned: [], cnBmp: [], cnSup: [], co: [], rest: [] };
  const cn = /^\p{Cn}$/u, co = /^\p{Co}$/u;
  for (let cp = 1; cp <= 0x10ffff; cp++) {
    if (cp >= 0xd800 && cp <= 0xdfff) continue; // not valid in UTF-8
    if (listed.has(cp)) continue;
    const c = String.fromCodePoint(cp);
    if (co.test(c)) pool.co.push(cp);
    else if (cn.test(c)) (cp < 0x10000 ? pool.cnBmp : pool.cnSup).push(cp);
    else pool.assigned.push(cp);
  }
  const take = (arr, n) => {
    const a = arr.slice();
    const out = [];
    for (let i = 0; i < n && a.length; i++) {
      const j = Math.floor(rand() * a.length);
      out.push(a[j]);
      a[j] = a[a.length - 1];
      a.pop();
    }
    return out;
  };
  const unlisted = [
    ...take(pool.assigned, 1500),
    ...take(pool.cnBmp, 1000),
    ...take(pool.cnSup, 1000),
    ...take(pool.co, 1000),
  ];
  const have = new Set(unlisted);
  unlisted.push(...take([...pool.assigned, ...pool.cnBmp, ...pool.cnSup, ...pool.co].filter((c) => !have.has(c)), 500));
  const all = [...[...listed].sort((a, b) => a - b), ...unlisted.sort((a, b) => a - b)];
  // Fisher-Yates
  for (let i = all.length - 1; i > 0; i--) {
    const j = Math.floor(rand() * (i + 1));
    [all[i], all[j]] = [all[j], all[i]];
  }
  return { sets: chunk(all.map((cp) => String.fromCodePoint(cp))), listed: listed.size, unlisted: unlisted.length };
}

