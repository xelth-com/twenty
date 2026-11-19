# Text order: the reference's collation as a sort key (WP-048)

Written 2026-11-19/20. The crate is `eck/crates/crm-collate`; the golden sets are
`eck/contract/collation/golden/`; the source tables are `eck/contract/collation/glibc-2.41/`.
Everything below that says how the collation behaves was settled by asking the reference's
Postgres (`tools/pg-collate.sh order`); the question is named with each rule. Nothing was
taken from a description of glibc and none of its code was read or copied.

**The result in one line:** `sort_key(a) < sort_key(b)` for every pair of 541,221 golden
strings in 30 sets, replayed twice, no pair differs; the 18 text-ordered requests of the
corpus are in order; the only text refused is one that contains U+0000.

## 1. How the order is formed

A text becomes four sequences of weights, one per level, and its own bytes. Two texts are
compared level 1 first, then 2, 3, 4, then by bytes; a sequence that is a prefix of another is
the smaller. (The crate writes the four sequences, each ended by a 0 byte, and then the text's
UTF-8 bytes into one byte string, with an order-preserving encoding of the weights.)

**R1. Weights are the order of definition in the files.** A weight is the number of the place
at which its symbol is defined, counted over the bare-symbol lines of the weight-assignment part
and the item lines of the `order_start` sections alike, in file order, one counter for all levels
(`gen.rs`; the numbers are made dense per level for the table). `IGNORE` is an empty list; a
quoted list of symbols is a list of weights. Asked: every code point the table lists, as a
one-character string (`chars-000..002`, 50,710 strings): the first replay differed in one pair only,
which was the unlisted-character rule R3; with R3 none. The `ifdef DIACRIT_BACKWARD` of the LATIN
section is not defined by the reference (the `else` branch is read, LATIN is forward at level 2): asked with
`ba{301}`, `b{301}a`, `{301}ba` and the 6 orders of two letters and a mark, which come out as plain forward (R5).

**R2. Collating elements are matched longest first.** The 868 `collating-element` lines (Thai and Lao
vowels, Cyrillic short i, `l` with a middle dot, Arabic hamza forms, Tai Viet, ...) are matched as one
element when the text contains their code points in a row, longest match first; otherwise one code point
is one element. Asked: the generated sets mix in all 868 sequences (`gen-000..011`, `stress`), no pair differs.
No normalization is done: `e` + U+0301 and U+00E9 are different texts (and sort differently only at level 4).

**R3. A code point the table does not list is one element per UTF-8 byte.** Each byte is ignorable at
levels 1 to 3 and carries, at level 4, the weight of U+0001; it is read as an element of the
`<SPECIAL>` section (R5). Asked, with the oracle's answers on small sets:
- `{U+0378}b` sorts between `a` and `b` (one probe on `{378}b`, `a`, `b`, `{20000}z`, `z`, `{378}1`, `0`, `1{378}`,
  `a1`): the code point has no level-1 weight.
- the singles `{U+0001}`, `{U+0378}`, `{U+0002}` come in this order and U+0378 sits exactly between U+0001 and
  U+0002 among the 31 control characters: its weight is U+0001's.
- the 2-byte `{U+0378}`, the 3-byte `{U+3400}` and the 4-byte `{U+20000}`, with `{U+0001}` repeated, give the order
  `{1} < {1}{1} < {378} < {1}{1}{1} < {1}{378} < {378}{1} < {3400} < {1}{1}{1}{1} < {20000} < {378}{2} < {1}{2} < {2}`:
  strings of equal numbers of elements tie at level 4 and the bytes decide; this is `tests/rules.rs`.
- `a{20000}b < a{3400}b < a{AC00}b < ... < a{378}b < a b < ab`: more bytes first, as the weight is smaller than a letter's.
- whether the bytes are read as elements of the backward section (R5) was settled on all 3,906 strings of length
  up to 5 over { `0`, U+0301, U+0300, U+0378, `a` } (`alpha-001`): read forward, 740 adjacent pairs differ; read backward, none.
No part of Unicode is "unlisted" in a way that behaves differently: assigned but unlisted code points (Hangul
syllables, CJK extensions), unassigned ones, private use, supplementary planes, noncharacters, U+FFFD-adjacent
ones are all in `chars-*`, `unicode-*` and `gen-*` and follow R3.

**R4. Level 4 is `forward,position`.** Every element with a level-4 weight (everything but the ideographs
U+4E00..U+9FA5 of `<HAN>`, whose weights are `IGNORE;IGNORE;IGNORE` after the first level) is compared as a pair
*(number of elements without a level-4 weight since the previous weight, plus one; the weight)*, the number
first, a smaller number sorting first. Asked: all 48 strings made of an ideograph, one or two spaces and `a`
in every order (the ideograph before a weight puts that weight later); `000 {U+4E2D}` before `000{U+4E2D}{U+0378}`.
Without ideographs the number is always 1 and level 4 is plain.

**R5. Level 2: backward runs, with a loss.** The `<SPECIAL>` section is `backward` at level 2 (digits, symbols,
punctuation, spaces, control and format characters, combining marks, all unlisted bytes); every other section
is forward. The reference reads level 2 so:
1. a *run* is a maximal series of elements of the backward section; an element of any other section ends it;
2. a run is written out in reverse;
3. the leading elements of a run without a level-2 weight (spaces, controls) take no part in it;
4. when an element ends the run (not the end of the text), the *second* element read from the end of the run
   is lost, and so many more as there are *ideographs counted*: the ideographs that came while no run was
   pending, since the last time a run was written out or a forward element with a level-2 weight was met
   (an ideograph that ends a pending run does not count for that run, and starts the count again from 0);
   a run that the end of the text ends loses only the counted ones, not the second.

Asked, in order:
- all 121 strings over { `0`, U+0301, space } (all backward): they order as whole reversed runs, no loss at the end of the text.
- all 341 over { `0`, U+0301, space, `a` } (`alpha-000`): found that `0 a` < ` 0a` < `0a` (and `0 A` < `0a`: the case
  of the letter cannot outrank the digit's lost weight), `0  a` regular, i.e. the loss reaches one element only; a table
  of "prefix p, then `0` + k spaces + a wide capital A, against `0a`" for 28 prefixes and k = 1 to 3 gave the loss window
  (k = 1 only; with an ideograph before: k = 1..2; with two: 1..3; a letter or a space before: unchanged; `0` or
  U+0301 before joins the run);
- strings with the marks separated by letters keep their order (`e{301}a{300}` < `e{300}a{301}`) but adjacent marks reverse
  (`e{300}{301}` < `e{301}{300}`) and plain letters with one mark are forward (`ba{301}` < `b{301}a` < `{301}ba`):
  the backward section only, as above;
- all 19,608 strings over { `0`, U+0301, space, U+4E2D, U+00E9, U+0378, `a` } up to length 5 (`alpha-002`), 20,000 random
  strings over 23 symbols (`stress-000`) and 20,000 with a third ideographs (`stress-001`): after the ideograph count was
  added to the rule, none differs.

This description is the *behaviour*, found and then proved on the sets, not a derivation: it looks like
the bookkeeping of how a backward pass is stepped (a lost element, the count of skipped elements carried
over), and a different statement that agrees on all the shapes tried (strings of up to 12 elements, up to 3 ideographs
in a row before a run, marks, digits, spaces, controls and unlisted bytes in every order) could exist. It is exact on every pair of the 541,221 golden strings and of 80,000 more
generated with fresh seeds that were not committed.

**R6. Ties.** All four levels equal: Postgres compares the two texts' bytes (`strcmp`), which is the tail of
the key. Strings equal byte for byte are one string.

## 2. Golden sets

30 files, 541,221 strings, 0 pairs differ, replayed twice by `cargo test -p crm-collate` (`golden.rs`, one test per
kind, each asserting how many sets and strings it replayed):

| kind | sets | strings |
|---|---|---|
| `chars` (every listed code point, 50,710; 5,000 unlisted) | 3 | 55,710 |
| `gen` (generated, length 0-16) | 12 | 240,000 |
| `corpus` (every distinct string of the recorded answers) | 2 | 21,656 |
| `alpha` (exhaustive small alphabets) | 3 | 23,855 |
| `stress` | 2 | 40,000 |
| `unicode` (random code points of all Unicode) | 8 | 160,000 |

Rows believed wrong: none. A first version of the rules (levels as plain sequences, no R3 to R5) differed in 1 pair of
`chars` and 600 of 20,000 of `gen-000`; each rule above came from the first differing pair of such a replay.

## 3. What returns `NotCovered`

| class | what | count |
|---|---|---|
| `U+0000` | a text that contains NUL (Postgres text cannot hold it, so no golden string does) | 1 code point; 0 of the 541,221 golden strings |

Nothing else: every other code point, listed or not, is placed by R1 to R5.

## 4. The corpus check

`tests/corpus_order.rs`. 147 recorded requests carry an `orderBy` variable; 18 order by a text field
(`name`, `name.firstName` + `name.lastName`, `linkedinLink.primaryLinkUrl`, `domainName.primaryLinkUrl`; people and
companies, ascending and descending); 17 of them were answered with rows (60 per page, or fewer), one with none.
In those 17: 499 pairs of consecutive rows compared (a composite is compared as a tuple: a later key decides only
between equal earlier keys; nulls left out; keys after the first non-text key, a position, not looked at), **0 out of
order**. The recorded order thus is the plain column collation and nothing else (e.g. `2020` < `[24]7.ai` < `3Pillar Global`:
punctuation does not count before the last level).

## 5. The `keys` aid

`pg-collate.sh keys` printed, for the 20 strings of the specification, an order that puts `résumé` right after the empty
string. Why: the key it prints is not made of weights of fixed width. The same letter `r` is `c4ac` in the key of
`resume` and `2c` in the keys of `résumé` and of `resume{U+4E2D}`: the bytes of a weight depend on the other characters of
the string, so the keys of two different strings are not comparable with each other. It was used only to see level by level
that `strcoll` (what Postgres uses) and `strxfrm` disagree: the quirks R4 and R5 are in `strcoll`'s order only; for `0 a` and
` 0a` the keys give the plain level-4 order while `order` gives the reverse. Nothing in the crate comes from `keys`.

## 6. Speed and size

Release build, one thread, this machine: `sort_key` on the 541,221 golden strings, **about 770,000 strings per second**
(8.5 MB/s of text; mean text 10.8 bytes, mean key 44.0 bytes); `compare` about 490,000 pairs per second; the table is read
once from the binary in 21 ms. The compiled table, `data/glibc-2.41-en_US.bin`, is **339,218 bytes** in the binary
(50,711 code points, 868 collating elements; the 20,902 ideographs are one record), decoded to memory on first use.
`cargo run -p crm-collate --release --example speed` prints them again.

## 7. In the specification

- `docs/WORKPLAN.md` has no section "Rules for every worker" (the rules came in the brief).
- Nothing else in the specification proved wrong; "the collation is not stated here on purpose" proved right: the first
  reading of the files (plain levels, `backward` at level 2) is wrong for strings with digits or marks, and `position`
  does more than the level-4 order.

## Open questions

- R5 is a description proved by sets, not a derivation; it is worth one more oracle run on any new class of text (long
  runs of marks, strings with 20 or more ideographs next to digits) before the executor relies on it for such text.
- The executor must decide what to do with a text that contains U+0000 (refuse, as here, or order it by bytes).
