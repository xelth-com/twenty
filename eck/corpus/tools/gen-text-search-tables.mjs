// Writes `crates/crm-port/src/text_search_tables.rs`: the character classes Postgres' text search parser sees under en_US.utf8, its
// lower case, and the rules of the `unaccent` extension.
//
//   node eck/corpus/tools/gen-text-search-tables.mjs <classes.txt> <unaccent.rules> > eck/crates/crm-port/src/text_search_tables.rs
//
// `classes.txt` is measured on the image the reference runs on (postgres:16), for every character above U+007F, with the questions
// below; each answer is written as ranges under its heading (ALPHA, SPECIAL, SPACE: `first last`; LOWER: `character lower count`).
//   ALPHA    the first token of ts_parse('default', c||'b') has two characters
//   SPECIAL  not ALPHA, and the first token of ts_parse('default', 'a'||c||'b') has three
//   SPACE    c ~ '[[:space:]]'
//   LOWER    lower(c) <> c
// `unaccent.rules` is /usr/share/postgresql/16/tsearch_data/unaccent.rules of the same image.
import fs from 'node:fs';

const parts = { ALPHA: [], SPECIAL: [], SPACE: [], LOWER: [] };
let part = null;
for (const line of fs.readFileSync(process.argv[2], 'utf8').split('\n').map((l) => l.trim()).filter(Boolean)) {
  if (line in parts) part = parts[line];
  else if (part && /^\d+( \d+)+$/.test(line)) part.push(line.split(' ').map(Number));
}
if (parts.LOWER.some(([, , count]) => count !== 1)) throw new Error('a lower case of more than one character');
const hex = (n) => `0x${n.toString(16)}`;
const ranges = (name, list) => [`pub(crate) static ${name}: [(u32, u32); ${list.length}] = [`, ...list.map(([a, b]) => `    (${hex(a)}, ${hex(b)}),`), '];', ''];
const lower = [];
for (const [from, to] of parts.LOWER) {
  const last = lower.at(-1);
  if (last && last[1] === from - last[3] && to - from === last[2] ) last[1] = from;
  else if (last && last[0] === last[1] && to - from === last[2] && from - last[0] === 2) { last[1] = from; last[3] = 2; } else lower.push([from, from, to - from, 1]);
}
const rules = fs.readFileSync(process.argv[3], 'utf8').split('\n').filter(Boolean).map((l) => l.trim().split(/\s+/));
if (rules.some(([from]) => [...from].length !== 1)) throw new Error('a rule of more than one character');
rules.sort((a, b) => a[0].codePointAt(0) - b[0].codePointAt(0));
const out = [
  "//! Postgres 16's character classes and lower case under en_US.utf8 above U+007F, and the rules of its `unaccent` extension. Generated",
  '//! by `corpus/tools/gen-text-search-tables.mjs`, which says what was measured. Do not edit.', '',
  '// (first, last)', ...ranges('ALPHA', parts.ALPHA), '// (first, last)', ...ranges('SPECIAL', parts.SPECIAL), '// (first, last)', ...ranges('SPACE', parts.SPACE),
  '// (first, last, what is added, step)', `pub(crate) static LOWER: [(u32, u32, i32, u32); ${lower.length}] = [`, ...lower.map(([a, b, d, s]) => `    (${hex(a)}, ${hex(b)}, ${d}, ${s}),`), '];', '',
  `pub(crate) static UNACCENT: [(char, &str); ${rules.length}] = [`, ...rules.map(([from, to = '']) => `    ('\\u{${from.codePointAt(0).toString(16)}}', "${[...to].map((c) => (c === '"' || c === '\\' ? `\\${c}` : c.codePointAt(0) < 0x7f ? c : `\\u{${c.codePointAt(0).toString(16)}}`)).join('')}"),`), '];', '',
];
process.stdout.write(out.join('\n'));
