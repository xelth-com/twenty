// Builds golden sets. Usage:  node build.mjs <kind> [--oracle] [from-set-number]
//   kind: chars | gen | corpus | alpha | stress | unicode | deep
// Without --oracle only the input is generated and counted; with it, the oracle is asked
// (at most 20000 strings per call) and the set files are written next to this directory.
import { join } from 'node:path';
import { oracleOrder, writeSet, GOLDEN } from './lib.mjs';
import { charSets } from './chars.mjs';
import { genSet } from './gen.mjs';

const GEN_SETS = 12;
const [kind, flag, from] = process.argv.slice(2);
const names = [];
let make;
if (kind === 'chars') {
  const r = charSets();
  console.log(`listed ${r.listed}, unlisted ${r.unlisted}`);
  r.sets.forEach((_, i) => names.push(`chars-${String(i).padStart(3, '0')}`));
  make = (i) => r.sets[i];
} else if (kind === 'gen') {
  for (let i = 0; i < GEN_SETS; i++) names.push(`gen-${String(i).padStart(3, '0')}`);
  make = (i) => genSet(names[i]);
} else if (kind === 'corpus') {
  const { corpusSets } = await import('./corpus.mjs');
  const sets = corpusSets();
  sets.forEach((_, i) => names.push(`corpus-${String(i).padStart(3, '0')}`));
  make = (i) => sets[i];
} else if (kind === 'alpha' || kind === 'stress') {
  const { stressSets } = await import('./stress.mjs');
  const sets = stressSets()[kind];
  sets.forEach((_, i) => names.push(`${kind}-${String(i).padStart(3, '0')}`));
  make = (i) => sets[i];
} else if (kind === 'unicode') {
  const { unicodeSets } = await import('./stress.mjs');
  const sets = unicodeSets();
  sets.forEach((_, i) => names.push(`unicode-${String(i).padStart(3, '0')}`));
  make = (i) => sets[i];
} else if (kind === 'deep') {
  const { deepSet, deepSet2, DEEP_SETS, DEEP2_SETS } = await import('./deep.mjs');
  for (let i = 0; i < DEEP_SETS + DEEP2_SETS; i++) names.push(`deep-${String(i).padStart(3, '0')}`);
  make = (i) => (i < DEEP_SETS ? deepSet(names[i]) : deepSet2(names[i]));
} else {
  throw new Error('unknown kind ' + kind);
}
let total = 0;
for (let i = Number(from || 0); i < names.length; i++) {
  const strings = make(i);
  total += strings.length;
  if (flag === '--oracle') {
    const order = oracleOrder(strings);
    writeSet(join(GOLDEN, `${names[i]}.json`), strings, order);
  }
  console.log(`${names[i]}: ${strings.length} strings${flag === '--oracle' ? ' (written)' : ''}`);
}
console.log(`${kind}: ${names.length} sets, ${total} strings in this run`);
