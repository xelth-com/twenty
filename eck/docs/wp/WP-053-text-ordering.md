# WP-053  The executor orders by text

Phase: 2    Depends on: WP-048 (`crm-collate`), WP-037, WP-052 (empty text kept apart from null; the fresh import)    Executor: Sonnet worker

## Objective

A list ordered by a text field is answered natively, in the reference's
order, instead of being refused: the 18 corpus requests today, and every
"sort by name" a user clicks.

## What exists

- `crm-collate`: `sort_key(text)` gives bytes whose comparison is the
  reference's Postgres order (glibc 2.41, `en_US.utf8`), proved on 741,221
  golden strings (`eck/docs/notes/text-collation.md`). U+0000 is refused.
- `crm-core::order`: `TextOrder::Refuse` (the default) and `CodePoint` (a
  measuring aid). The database orders text by code points, so a text term
  cannot be put into the statement's `ORDER BY`.
- WP-052: the stored document keeps `""` apart from null, and says what the
  reference does with each under the four null placements.
- ARCHITECTURE D2: a table per object, no index below about 5,000 records.

## The design: order in Rust, read the page by id

For a find-many whose `orderBy` contains a text term, with
`TextOrder::Collate` (new):

1. **The shape that is served.** The text terms form the leading block of
   the ordering: one or more text terms first, then any terms the statement
   can order by itself (numbers, dates, booleans, ids - what `order` compiles
   today), then the tie-break the executor already appends. Any other shape
   (a text term after a non-text term) is refused by name and counted. A text
   term through a to-one relation (`company { name }`) is served the same
   way: its value is read through the join column, as WP-049 does for
   non-text terms.
2. **One statement reads the keys**: for every record matching the filter,
   its id and the value of each text term, in the order of the *remaining*
   terms and the tie-break - that order the database can produce. It carries
   a limit of `TEXT_ORDER_SCAN_MAX` + 1 (a constant, 50,000): more matching
   records than that is refused by name ("ordering N records by text needs a
   stored sort key, which is not built") - never a truncated sort.
3. **A stable sort in Rust** by the text terms: each value becomes its
   `sort_key`; direction and null placement per term as the reference does
   them, `""` being a value and null being null (WP-052's table). Stable, so
   records equal in every text term stay in the database's order of the
   remaining terms - which is exactly the order asked.
4. **The window** (`offset`, `first`) is cut from the sorted ids; the page's
   documents are read by id in one statement and put into that order;
   relations, `totalCount`, `pageInfo` and cursors as for any other page.
5. `sort_key` returning `NotCovered` for any value refuses the request by
   name. (It can only be U+0000, which the write path keeps out - below.)

`TextOrder::Collate` becomes the gateway's default once the acceptance holds;
`Refuse` and `CodePoint` stay selectable.

Which terms count as text is not redefined here: it is exactly the set
`order` refuses today under `TextOrder::Refuse`. If the reference turns out
to order one of them by something other than the plain column collation,
that term stays refused, with the pair that shows it.

## The write path and U+0000

Postgres text cannot hold U+0000, so the reference cannot store it. Ask the
reference what it answers to a create and to an update whose text value
contains U+0000 (a twin-write case each, in a plain text field and in a text
part of a composite) and make the native write path answer the same; if the
answer cannot be made exact, refuse by name. Either way no stored text
contains U+0000 afterwards.

## Later, and deliberately not here

Above the scan limit a text ordering needs its keys stored and indexed: the
on-demand index of D2 for a text field is a materialised sort key plus the
index over it, maintained by the store on write. That is its own package;
this one must not store keys.

## Deliverable

The code (`crm-core::order`, `crm-exec`, the gateway's switch); twin-write
cases for U+0000; `eck/compat/capabilities.toml` updated;
`eck/docs/notes/text-ordering.md`:

1. the corpus's text-ordered requests: answered equal / refused / different;
2. the probe below, per object and field;
3. the shapes refused, counted;
4. timings, release build: a text-ordered first page of People (about 1,200
   records) and of the largest imported table, beside the same page ordered
   by a non-text field and beside the reference.

## Acceptance

- Unit tests for the pure parts (null placement with `""` and null, several
  text terms with mixed directions, the stable tie); executed tests on a
  small store (a page in the middle of the sorted list; a term through a
  relation; the scan limit refusing; a refused shape); `fmt`;
  `clippy -D warnings`; `check-fork-diff.sh`.
- The corpus replay on the fresh import of WP-052, twice: `different 0`, and
  the text-ordered requests **answered**, not refused.
- **A probe that compares whole orders**, read-only: for `person`,
  `company`, `opportunity`, `note`, `task` and one object with more than
  5,000 records, for every text field and text part, under each of the four
  placements: the complete sequence of ids, page after page, from the
  reference and from us - equal or refused by name, `different 0`. Plus a
  filtered subset and a two-term ordering (two text terms; a text term then
  a date) per object.
- The twin-write run of WP-037 still `different 0`.

## Out of scope

Stored sort keys and indexes over them. Cursor pagination. Group-by. Search.
A second collation.
