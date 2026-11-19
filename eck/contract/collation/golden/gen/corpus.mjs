// Golden kind 3: every distinct string value found in the recorded answers of the corpus
// (eck/corpus/v2.59.3/*.jsonl), in seeded-shuffled sets of at most 20000.
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { CORPUS, chunk, rng, seedOf } from './lib.mjs';

export function corpusValues() {
  const seen = new Set();
  const walk = (v) => {
    if (typeof v === 'string') {
      if (!v.includes('\0')) seen.add(v);
    } else if (Array.isArray(v)) {
      for (const x of v) walk(x);
    } else if (v && typeof v === 'object') {
      for (const x of Object.values(v)) walk(x);
    }
  };
  for (const f of readdirSync(CORPUS).filter((n) => n.endsWith('.jsonl')).sort()) {
    for (const line of readFileSync(join(CORPUS, f), 'utf8').split('\n')) {
      if (!line.trim()) continue;
      const rec = JSON.parse(line);
      walk(rec.response && rec.response.body);
    }
  }
  // sorted first so the shuffle does not depend on the order of discovery
  return [...seen].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
}

export function corpusSets() {
  const values = corpusValues();
  const rand = rng(seedOf('corpus'));
  for (let i = values.length - 1; i > 0; i--) {
    const j = Math.floor(rand() * (i + 1));
    [values[i], values[j]] = [values[j], values[i]];
  }
  return chunk(values);
}
