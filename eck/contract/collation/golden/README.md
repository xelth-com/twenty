# Golden sets of the text collation (WP-048)

Each file is `{"strings": [...], "order": [...]}`: `strings` are texts without U+0000 (Postgres
text cannot hold it), and `order` is what the reference's Postgres answered when asked to
sort them: the **1-based** line numbers of `strings` in the order Postgres sorts them, strings
equal byte for byte keeping their input order. It was asked with
`tools/pg-collate.sh order` (hex of the UTF-8 bytes, one string per line, at most 20,000 lines
a call, two seconds between calls).

The Rust tests (`eck/crates/crm-collate/tests/golden.rs`) sort the indices by
`(sort_key, index)` and must get `order` exactly, twice. **A golden file is never edited,
filtered or regenerated to fit the code**: a row that looks wrong is an open question, with
the pair, in `eck/docs/notes/text-collation.md`.

| files | what | strings |
|---|---|---|
| `chars-000..002` | every code point the three source tables give a weight to, as a one-character string (50,710; U+0000 left out) and 5,000 code points they do not list (unassigned, private use, supplementary planes, assigned but unlisted), shuffled | 55,710 |
| `gen-000..011` | generated strings of length 0 to 16 mixing ASCII, digits, punctuation, Latin with diacritics precomposed and as base + combining mark, Greek, Cyrillic, Hebrew, Arabic, Devanagari, Thai, CJK, Hangul, kana, emoji, control characters, collating elements, ignorable and unlisted code points; families that differ only in case, accents, punctuation, spaces, an ignorable character, or that are prefixes of one another | 240,000 |
| `corpus-000..001` | every distinct string value of the recorded answers of `eck/corpus/v2.59.3/*.jsonl` | 21,656 |
| `alpha-000..002` | every string over a small alphabet (digit, combining mark, space, letters, an ideograph, an unlisted code point), up to length 4 or 5 | 23,855 |
| `stress-000..001` | random strings over mixed symbols, the second with a third of them ideographs | 40,000 |
| `deep-000..009` | built to break the rules of levels 2 and 4: runs of 2 to 40 elements of the backward section alone, between letters, at the ends and several in one text; the same run ended by a letter of each forward section, an ideograph, a collating element, an unlisted code point or the end of the text; two marks swapped deep inside a run; 1 to 60 ideographs before, between and after weights (sets 6-9: more than 20 of them before a long run, and the same ideographs with a few weights at different places); prefixes of one another inside a run; lengths up to 64 | 200,000 |
| `unicode-000..007` | strings of 1 to 3 (sets 0-3) or 1 to 6 (sets 4-7) code points, half drawn from the listed code points and half from all of Unicode | 160,000 |

## How they were made

The inputs come from the generators in `gen/` (Node, no dependencies, seeded: the same
command makes the same strings):

```
node gen/build.mjs chars            # kinds: chars | gen | corpus | alpha | stress | unicode | deep
node gen/build.mjs chars --oracle   # asks the oracle and writes the files
```

`gen/lib.mjs` holds the oracle call (it refuses more than 20,000 strings and waits 2.2 s
between calls; `PG_COLLATE=path` overrides the wrapper's path) and the seeded generator.
`gen/probe.mjs` and `gen/keys.mjs` are the ad-hoc aids used while finding the rules.
