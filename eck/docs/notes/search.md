# `search` served natively (WP-074)

The rules, and what the reference was seen to answer: `docs/upstream/22-search-observed.md`. This note: how it is built, what it was checked against, how long it
takes, what is refused.

## How it is built

- **`crates/crm-search`**, no I/O. The part of PostgreSQL's text search the reference uses: the default parser (`states.rs`, translated rule for rule), `to_tsvector` and
  `to_tsquery` of the configuration `simple`, `@@`, `ts_rank`, `ts_rank_cd` in the same 32-bit steps, `unaccent` with its own rule file. The files that port PostgreSQL code
  carry its copyright; the licence is `data/POSTGRESQL-LICENSE`. Beside it Twenty's own part: the text a record gives (`document.rs`), the words of an input (`input.rs`),
  the order and the cursor (`merge.rs`).
- **Letters** are a question of the database's locale (glibc 2.41, en_US.utf8). `data/letters.txt` holds what that Postgres answered for every character
  (`corpus/round/search-letters.sh`): which are letters, what their lower case is.
- **`crates/crm-exec/src/search.rs`**: the scope, the cursor, the permission of every object that is asked, then the reads. One SELECT an object, of the columns the
  vector, the label and the picture need; the vector is built and ranked in memory; nothing is stored, nothing is indexed.
- **What is searched** (which objects, which fields in which order, label and image field) is asked of the stored workspace state with each request, by the metadata API's own
  document (`SearchDefinitions::QUERY`). So `search` needs `ECK_CRM_NATIVE_STATE=on`; without it it is refused by name as before.
- An input of white space only reads `limit + 1` records an object, by id.

**What breaks a tie.** With equal ranks: the priority of the object, then its name, then the record's id, all known and unique, so the order is total. The reference sorts each
object in Postgres by `id` (a uuid, so by its bytes) and the merged list in JavaScript by the id's text; for lower-case hexadecimal both are the same order.

**A quirk of `ts_rank` that is ported and never seen through the API.** PostgreSQL drops the repeated words of a query after a sort that is not stable
(`sort_template.h`), so when a query holds a word both with and without `:*`, which of the two is kept depends on the steps of that sort, and the rank with it. The golden
pairs found it (171 of 22,353 different before the sort was ported, `src/sort.rs`). Twenty writes `:*` after every word, so no answer of `search` depends on it.

## What it was checked against

**The golden data** (`contract/v2.74.0/search/golden/`, answered by the reference's own Postgres, `tests/golden.rs`): 3,729 vectors, 10,158 queries, 22,353 pairs of a vector
and a query (match, `ts_rank_cd`, `ts_rank`), 750 composite values, and every character of Unicode as the parser reads it (271 lines of the sweep). 0 different.

**The crafted cases** (`round/search-twin.sh`, 672 cases, 724 answers a caller with the pages after the first; the frontend's 17 recorded searches are among them), each asked of
the read clone 3590 and of our gateway, the whole body compared:

| caller | asked | equal | of them with records | of them the same error | refused by name | different |
|---|---|---|---|---|---|---|
| demo | 724 | 669 | 397 | 45 | 55 | 0 |
| admin | 724 | 669 | 410 | 32 | 55 | 0 |
| member | 724 | 669 | 409 | 34 | 55 | 0 |
| guest | 724 | 669 | 409 | 34 | 55 | 0 |
| impersonate-only | 724 | 669 | 409 | 34 | 55 | 0 |

The 17 recorded searches are served and equal for every caller. The refused ones are the same 25 reasons for each, all in the table below.

**The generated cases** (`--generated`): 3,305 made of the 706 words the demo store's vectors hold: every word, prefixes of every length to 14, two and three words, the 90
words most records have (nearly every rank equal, three pages through the ties), words joined by a mark, emails, URLs, phone numbers, digits, letters with accents, words nobody
has, blanks, inputs of up to 3,000 characters. Dealt out among the five callers twice, so each case was asked by two of them (`--share 0`, `--share 1`):

| caller | first deal: asked | equal | second deal: asked | equal | with records |
|---|---|---|---|---|---|
| demo | 737 | 737 | 736 | 736 | 1,198 |
| admin | 735 | 735 | 737 | 737 | 1,193 |
| member | 734 | 734 | 735 | 735 | 1,183 |
| guest | 736 | 736 | 734 | 734 | 1,185 |
| impersonate-only | 736 | 736 | 736 | 736 | 1,191 |

Different 0, refused 0. In the first deal the loaded reference answered three long inputs with `Query read timeout`; asked again, they were equal (the tool now asks again by
itself, and counts what stays unanswered apart). These two runs were made with a build that did not yet have the ported sort of `ts_rank`, the refusal of two operators on one
field and the answer to U+0000; none of the generated cases has any of the three.

**The record replay** (`round/search-records.sh`, sessions 01 and 03 of the five callers): 624 requests, 430 equal, 194 refused by name, 0 different. These sessions hold no
`search`; the 17 recorded ones are in session 04 and are among the crafted cases.

## What is refused by name, and why

Each answers `eck_unsupported` with the reason in the message; nothing is guessed.

| refused | why |
|---|---|
| more records in the scope than `SEARCH_SCAN_MAX` (50,000) | needs a stored index, not built; see below |
| a member with a picture; an image field of files that holds one | the address is signed by the reference's own secret, for a time |
| an object the store does not serve, a withheld key, records scoped by the viewer | the rules of the records, the same as for a record read |
| a record of an object with a row rule whose ruled column is filled (`attachment`, `callRecording`) | whether the role may find it was never recorded |
| a search field, label or image field the role may not read | what the reference finds then was never recorded |
| `shortLink` in the scope | nobody may read it; the reference finds nothing for some callers and refuses others |
| another `x-locale` than the language of the stored state | the labels are stored in one language (lifted where the state answers in the caller's language) |
| in the filter: `is`, an id that is no UUID, an empty `in`, an empty or a null field, several operators for one field, a date-time of another form, any other field or operator | the reference answers with a validation or an internal error whose text is not ported, or drops one operator |
| `search` twice, beside another root field, with a directive or `__typename` at the root | the reference refuses most of them; the text for `search` is not ported |
| an input with half of a surrogate pair | the body is refused before its document is read, by the general refusal |
| `limit` that is no whole number, a missing input, a selection or an argument the type does not have | the reference's GraphQL validation answers; not ported |
| a cursor of `null`, a cursor with an odd spelling of a UUID | not read as the reference reads it |
| two search fields of an object at one position | the reference's order between them is not fixed |
| a refused object and a value the database refuses in one request | which error is answered depends on which query ends first |

## The bound, and the index that is not built

Every search reads the searched columns of every record in its scope, so the time grows with the records. The bound is 50,000 records a request
(`SEARCH_SCAN_MAX`, `Options::search_scan_max`): **a provisional number**, set before a release build could be timed. Above it the search is refused by name, never cut short.

The only times known are of a debug build beside other people's jobs (load 20 to 30 on 8 cores): a median of 2 to 5 seconds a search over a few objects of the demo store, 7 to 10 over
the frontend's 16: mostly the store's own work, one read for each object in the scope. **They are no basis for the decision**; a release build decides, see the next section.

## Timings owed

A release build was started on 2026-12-25 and killed for memory on `surrealdb-core` (its rustc held about 5 GB, all jobs together may use 8 GB). So nothing is known yet about
the time at 50,000 and 250,000 records. What to run, on a machine that does nothing else, in a tree `<tree>` made by `wt-push.sh`:

```bash
cd ~/eck-build/w/<tree>/src/eck
CARGO_TARGET_DIR=~/eck-build/w/<tree>/target cargo build --release --workspace --bin eck-crm --example search_bench
cd ~/eck-build && WT_MEM=6G ./wt.sh runfree <tree> search-bench bash $HOME/eck-build/w/<tree>/src/eck/corpus/round/search-bench.sh release 10
```

The script itself has not been run yet (it waits for that build). It measures 12 inputs 10 times each: through the gateway over the demo store (about 1,200 records, port 3622), then the executor alone over the demo store and over the same
store filled with copies of its own records to 50,000 and to 250,000, over person, company, opportunity, note and task. For each it prints p50, p95 and the longest, one search at a
time and five at once, the searches a second, and the highest memory of the process. It runs under its own memory limit because five searches at once hold five times the records.

To write down here: the machine and its load (the script prints it), and for each of the four stores p50 and p95 single, p50 and p95 with five at once, the highest memory.

**The rule proposed.** With `p95` the one of single searches in a release build:

1. The bound becomes the largest measured size whose p95 is at most 500 ms and whose five searches at once stay at or below 1,000 ms p95 and 2 GB of memory. When 50,000 records miss
   any of the three, the bound goes down in proportion (the time is linear in the records); when 250,000 keep all of them, it goes up to that.
2. The index package is due when a workspace that is to be served holds more searchable records than **half the bound** (today: 25,000), or when the p95 of `search` measured in service
   passes **500 ms**, whichever is first. Half, because the index takes a package to build and a workspace keeps growing meanwhile.
