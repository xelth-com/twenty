# The executor orders by text (WP-053)

Written 2026-11-20. Everything below was run against the reference (stock Twenty v2.59.3, seeded demo workspace, through the
tunnel at `127.0.0.1:3411`) and a copy of the fresh import of WP-052 (`wp053-store`: 46,159 records after `timelineActivity` and
`workflowRun` were imported again, twice, see section 8). The gateway is on port 3420 (3430 for the twin-write run). Each section names
the binary it ran on.

## 1. What is built

A find-many whose `orderBy` holds a text term is answered in the reference's order (`TextOrder::Collate`, the gateway's default now;
`ECK_CRM_TEXT_ORDER=refuse` and `code-point` stay selectable):

1. **The shape served.** The text terms come first - one or more - then terms the database orders by itself (numbers, dates,
   booleans, ids), then the id tie-break. A text term after a term that is not text is refused by name
   (``orderBy` on the text field `x` after `y`: a text ordering is served only when the text fields come first ...`). A text term
   through a to-one relation (`company { name }`) is a text term like any other: its value is read through the join column (the
   same expression WP-049 uses for non-text terms), a record with no target or a soft-deleted one reads as null.
2. **One statement reads the keys**: `SELECT data.id AS crm_id, (<value>) AS crm_t0, ... FROM <table> WHERE <filter> ORDER BY <the
   remaining terms and the tie-break> LIMIT 50001`. The ordering text is exactly what `order` compiles for those terms
   (`order::to_sql_from`, numbered after the text terms so no column or binding name is used twice); the text terms'
   values are columns of their own. It is one read with the count.
3. **A stable sort in Rust** by the text terms (`order::sort_by_text`): each value becomes `crm_collate::sort_key`, a null is a null
   and `''` is the lowest text, direction and placement per term as WP-052's table says (`''`: `AscNullsFirst` nulls, `''`, values;
   `AscNullsLast` `''`, values, nulls; `DescNullsFirst` nulls, values, `''`; `DescNullsLast` values, `''`, nulls). Stable, so records
   equal in every text term stay in the database's order of the remaining terms.
4. **The window** (`offset`, `first`) is cut from the sorted ids; the page's documents are read in one statement by id
   (`WHERE data.id IN $ids`) and put into that order. Relations, `totalCount`, `pageInfo` and cursors are those of any other page.
5. **The limit.** More than `TEXT_ORDER_SCAN_MAX` = 50,000 matching records is refused by name (``ordering more than 50000 records
   of `people` by text needs a stored sort key, which is not built``) - never a sort of part of them. A request that shows no rows
   (only `totalCount`) reads no keys and is not refused for size. A text `crm_collate` does not cover (U+0000 only) refuses the
   request by name.

What counts as a text term is unchanged: the leaves `order` refused under `Refuse` (a text field, a text part of a composite).
Rich text (`bodyV2.markdown`) is a different kind (`rich text`) and stays refused, as is every select (enum order).

## 2. The corpus replay

`native-replay.mjs`, all 484 record reads of the corpus, on the import above, the default configuration (every marked object served,
`ECK_CRM_UNSERVED` unset, `ECK_CRM_TEXT_ORDER` unset), the release build `wp053-gw-final.exe` (SHA-256 beginning `8686f8e9c77ff7ea`), twice, in a row, after the store's timeline and workflow
runs were imported again (section 8):

```
run 1: replayed 484   equal 392   key_order 0   unsupported 92   different 0   errors 0
run 2: replayed 484   equal 392   key_order 0   unsupported 92   different 0   errors 0
```

The same two runs on a debug build of an earlier state of the code (`wp053-gw.exe`, `81aaa0f77158d830`, the page of a text ordering still
read by a scan, before the friendly-message step) gave the same numbers. A third pair, on the final binary and the store as it was before
the second re-import, differed in two requests, `FindManyWorkflowRuns` and `AggregateWorkflowRuns` (503 workflow runs on the reference, 381
in the store): the reference's own worker had added 122 of them for the twin-write runs in between. They are drift of the reference, not
of the code (section 8), and the figures above are after they were imported.

WP-052 had `374 equal / 110 refused`. **All 18 text-ordered requests are answered and equal** (`FindManyCompanies` 49 of 49,
`FindManyPeople` 60 of 60). The 92 refusals, by reason:

| requests | reason |
|--:|---|
| 41 | `agentChatThreadParticipants` selected in `workspaceMember`: records that depend on who asks (WP-052) |
| 37 | the relation to `agentChatThread` selected in `agentChatThreadTarget` (record pages, WP-052) |
| 6 | a files field that holds a value (signed url) |
| 5 | `agentChatThread` as a root (WP-052) |
| 2 | `calendarEvent.title` withheld from the importing key |
| 1 | a to-many relation with two records shown and no order stated |

## 3. Whole orders compared (the probe)

`eck/corpus/tools/order-probe.mjs`, read-only: for each object, every text field and text part, under each of the four placements, the
**complete sequence of ids**, page after page (200 a page, `offset`), from the reference and from the gateway; plus text terms through
the object's to-one relations (two placements), two text terms with mixed directions, a text term then `createdAt`, a filtered subset
(`ilike "%e%"` on another text leaf) in two placements, and the refused shape (a text term after `createdAt`). The reference's answers
are kept in a cache directory (one file per question) so a rerun asks it nothing twice. The gateway: the release build
release build `wp053-gw-final.exe`
(SHA-256 beginning `a320d467b1859353` for the probe runs, `8686f8e9c77ff7ea` after the friendly-message step of section 5, which touches
the write path only; the whole probe was run on the first, the filtered cases and the timings on the second).

Text leaves found: person 16, company 17, opportunity 4, note 4 (one is rich text), task 4 (one is rich text), timelineActivity 3 (the
largest imported table, 21,073 records, 106 pages a sequence). Every sequence below is the whole list: `totalCount` equal, `hasNextPage`
equal at every page, every id at every position equal. Reference requests: about 2,900 pages (the cache of a first, interrupted run is
included), each asked once.

The probe ran in pieces on one store; the table is their sum: the single, through-relation, two-text, text-then-date and refused-shape
cases of person, company, opportunity and timelineActivity from one run, those of note and task from a second (the first run had chosen a
rich-text leaf for their combined cases and the probe was changed to choose a plain one), and the filtered cases of all six from a third
(the first filter selected nothing or everything for some objects; the probe now looks for a leaf and a needle that select between 10% and
90% of the records, asking the gateway's own counts, e.g. `emails.primaryEmail ilike %n%` 849 of 1,200 people, `title ilike %a%` 975 of
1,800 notes, `linkedRecordCachedName ilike %a%` 6,258 of 21,073 timeline entries).

| object | case | sequences | equal | refused | different | records in the equal sequences |
|---|---|--:|--:|--:|--:|--:|
| person | single | 64 | 64 | 0 | 0 | 76,800 |
| person | through-relation | 2 | 2 | 0 | 0 | 2,400 |
| person | two-text | 2 | 2 | 0 | 0 | 2,400 |
| person | text-then-date | 2 | 2 | 0 | 0 | 2,400 |
| person | text-after-date | 1 | 0 | 1 | 0 | 0 |
| person | filtered | 2 | 2 | 0 | 0 | 1,698 |
| company | single | 68 | 68 | 0 | 0 | 40,732 |
| company | through-relation | 2 | 2 | 0 | 0 | 1,198 |
| company | two-text | 2 | 2 | 0 | 0 | 1,198 |
| company | text-then-date | 2 | 2 | 0 | 0 | 1,198 |
| company | text-after-date | 1 | 0 | 1 | 0 | 0 |
| company | filtered | 2 | 2 | 0 | 0 | 720 |
| opportunity | single | 16 | 16 | 0 | 0 | 2,400 |
| opportunity | through-relation | 6 | 6 | 0 | 0 | 900 |
| opportunity | two-text | 2 | 2 | 0 | 0 | 300 |
| opportunity | text-then-date | 2 | 2 | 0 | 0 | 300 |
| opportunity | text-after-date | 1 | 0 | 1 | 0 | 0 |
| opportunity | filtered | 2 | 2 | 0 | 0 | 148 |
| note | single | 16 | 12 | 4 | 0 | 21,600 |
| note | two-text | 2 | 2 | 0 | 0 | 3,600 |
| note | text-then-date | 2 | 2 | 0 | 0 | 3,600 |
| note | text-after-date | 1 | 0 | 1 | 0 | 0 |
| note | filtered | 2 | 2 | 0 | 0 | 1,950 |
| task | single | 16 | 12 | 4 | 0 | 21,600 |
| task | through-relation | 2 | 2 | 0 | 0 | 3,600 |
| task | two-text | 2 | 2 | 0 | 0 | 3,600 |
| task | text-then-date | 2 | 2 | 0 | 0 | 3,600 |
| task | text-after-date | 1 | 0 | 1 | 0 | 0 |
| task | filtered | 2 | 2 | 0 | 0 | 3,000 |
| timelineActivity | single | 12 | 12 | 0 | 0 | 252,876 |
| timelineActivity | two-text | 2 | 2 | 0 | 0 | 42,146 |
| timelineActivity | text-then-date | 2 | 2 | 0 | 0 | 42,146 |
| timelineActivity | text-after-date | 1 | 0 | 1 | 0 | 0 |
| timelineActivity | filtered | 2 | 2 | 0 | 0 | 12,516 |
| **all** | | **246** | **232** | **14** | **0** | **550,626** |

`different 0`. "through-relation" is the target's `name` through each to-one relation of the object (people: company; opportunities:
company, point of contact, and so on; tasks: assignee), in two placements; "two-text" and "text-then-date" are in two mixed direction pairs
each; the timeline's through-relation cases were left out (each repeats 106 pages and the relation code is the one of the other five
objects).

## 4. The shapes refused, counted

Of the 246 sequences of the probe, **14 are refused, all by name, none wrong**:

| sequences | shape | message |
|--:|---|---|
| 6 | a text term after a term that is not text (`createdAt`, then a text leaf), one per object | ``orderBy` on the text field `x` after `createdAt`: a text ordering is served only when the text fields come first, then the fields the database orders itself` |
| 8 | rich text (`bodyV2.markdown` of note and task, four placements each) | ``orderBy` on `bodyV2.markdown`, rich text` (refused before this package as well) |

In the corpus nothing is refused for ordering any more (WP-052 had 18). The other shapes that exist and were not met by any request:
more than 50,000 matching records (executed tests, below), a text term after a select or a boolean (the same message), a text that holds
U+0000 (a unit test; no stored text holds one).

**The scan limit.** `the_real_scan_limit_refuses_fifty_thousand_and_one_and_sorts_fifty_thousand` (`crm-exec/tests/exec.rs`, ignored by
default because it writes 100,000 rows; 88 s in a debug build): 50,000 matching people are sorted (`totalCount` 50,000, a page of
three), one more is refused with ``ordering more than 50000 records of `people` by text needs a stored sort key, which is not built``.
The ordinary tests run the same refusal with the limit set to 4 on five records (`Options::text_scan_max`), and the one at the limit
(four of four) is served. No imported object has more than 21,073 records, so the probe never reaches it.

## 5. U+0000

What the reference answers, asked by `eck/corpus/tools/nul-text.mjs` (recorded in `eck/contract/v2.59.3/nul-text/`, 264
files, one request and answer each: for each case a create, then an update of a record made without the NUL, each followed by a read-back
(the question about control characters, `--ctrl`, was asked three times as its list grew); every record made is destroyed and none is left):

| the NUL sits in | the answer (create and update alike) |
|---|---|
| a plain text (`eckProbe.fText`, `eckProbe.name`, `person.jobTitle`, `company.name`), alone, first, last, inside | `Data validation error.`, `INTERNAL_SERVER_ERROR`, no `subCode`; nothing is stored, an update leaves the value |
| the text part of a composite (`fFullName.firstName`, `fAddress.addressCity`, `person.name.firstName`) | the same |
| a link's label with a URL, a secondary link's label, an additional email, JSON, a list of text, rich text `markdown` | the same |
| a link's label **without** a URL | no error: the answer shows an empty label and nothing is rejected - the reference drops a link that has no URL (so the NUL never reaches the column; this reading is from `removeEmptyLinks` in the v2.60 source, a file that is not Enterprise, and from the answer; an ordinary label alone was not asked) |
| a primary email, a phone number, a URL, a select value, a currency code, a UUID, a date, a number | that field's own validator answers first, quoting the text: `Invalid string value 'a\x00b' for email field ...`, `Provided phone number is invalid a<NUL>b`, `The URL of the link is not valid` ... (`BAD_USER_INPUT`) |
| an inline literal in the query text (`"a\u0000b"`) | `Data validation error.` as well |

What the native write path answers: the write path already refused a NUL in any value of a record after its own validators
(`Fail::Answer(gql_error("Data validation error.", "INTERNAL_SERVER_ERROR"))`, `contains_nul`, WP-037's guess). This package asked
the reference and compared: the first twin run of the H cases (a create and an update in every plain text field and every text part of
`person`, `company`, `task`, `note` and the probe object) was `different 4`, all four the same: for an email the reference's
`userFriendlyMessage` shows the character where `message` shows `\x00`. Asked further (`nul-text.mjs --ctrl`, about two dozen requests, recorded): the
friendly message turns every `\xHH` and `\uHHHH` sequence of the inspected value back into its character, left to right, whatever
stands before the backslash (the text `a\x41b` shows as `'a\Ab'`), and leaves the named escapes (`\t`, `\n`, `\b`, `\f`, `\r`, `\\`);
U+0000, U+0001, U+000B, U+001B, U+007F, U+0085 and U+009F were seen. The `crm-port` validators keep the sequence (their golden rows
are upstream's own code, which does not do it): the step is the reference's later one, so `gql_error` in `crm-exec/src/write.rs` does it
for every friendly message (text without such a sequence is unchanged; seen on the email validator's messages, the only ones that quote
a value). Unit tests hold the recorded pairs. After that: H cases `sent 108, equal 102, refused 6, different 0`, read-backs different 0
(the 6 are rich text as Markdown, refused by name as in WP-037). No stored text contains U+0000 afterwards (the read-back of every H case says no record was made).

## 6. The import format

A store imported before WP-052 holds null where the reference holds `''`, and nothing told it from a new one. The mark now carries
`format` (`crm_store::IMPORT_FORMAT` = 2, written by the importer; a mark without it reads as 1) and native serving refuses to start on a
store whose format is below `MIN_NATIVE_IMPORT_FORMAT` = 2, with a message that says to import again (``the store at ... is import format
1, and this code needs format 2 or newer: a store imported before WP-052 holds null where the reference holds an empty text ... Import
again``). `crm-import` writes the current format whenever its run covers every object the mark lists (a full import, a full
`--verify`, and `--mark-only`, which replaces the objects and is the way an older store is re-marked); a run on a few objects of a
mark that lists others it did not touch keeps the older format, because it cannot vouch for them. Tests: `crm-store` unit
(`the_import_format_is_written_and_a_mark_without_it_is_the_old_format`) and executed (`the_import_format_of_a_mark_is_kept_through_the_store_and_a_reopen`),
`crm-import` (`the_mark_carries_the_import_format`: fresh, old kept by a partial run, current after a whole one and after `--mark-only`,
the viewer-scoped list kept), `crm-gateway` (`start_up_on_a_store_of_an_older_import_format_is_refused_and_says_to_import_again`,
`start_up_on_a_store_of_the_current_import_format_is_served`, and the config default). The fresh import taken before this item existed
was re-marked with `crm-import --mark-only --objects <the 39 imported> ` (`format 2, 39 objects, 44943 records`, the viewer-scoped
list kept).

## 7. Timings

`bench-native.mjs --text-order`, **release build** (`wp053-gw-final.exe`, built into its own target directory), median of 9 runs,
milliseconds, minimum and maximum in brackets. The reference is asked with the key through the tunnel from this machine (its figures
include the round trip), the gateway is on this machine with the store on disk; a page is 60 records with the selection of the corpus's
People table (People) or `id createdAt happensAt linkedRecordCachedName` (timeline). Other builds were running on the machine; the
maximum of "People, offset 600" is such an outlier (a first run of the same bench, before the timeline query was corrected, gave
72 [38-99] for it; the first-page rows of that run were 50, 58 and 67).

```
median of 9 runs, milliseconds (min-max in brackets)
request                                                               reference           native
People, first page by position (not text)                         242 [130-386]       63 [40-75]
People, first page by name.firstName (text)                       228 [174-377]      48 [36-742]
People, offset 600 by name.lastName (text)                        233 [173-295]     292 [53-679]
People, two text terms (lastName, firstName)                      196 [139-316]       53 [39-82]
Timeline (21,000), first page by createdAt (not text)              127 [95-182]    431 [406-465]
Timeline (21,000), first page by linkedRecordCachedName (text)      93 [77-236]    476 [462-506]
Timeline (21,000), offset 10000 by linkedRecordCachedName (text)    119 [100-211]    484 [461-526]
```

What it says. People (1,200 records): a text-ordered page costs what a page ordered by a number costs, 50-70 ms, and is faster than the
reference through the tunnel (the same page is 40 to 60 ms in a release build without an index, WP-036). The timeline (21,073 records,
the largest table): **a text-ordered first page takes about 475 ms, a page ordered by a date about 430 ms**, the reference 90-130 ms. Both
are a read of every row without an index; the text ordering adds the sort in Rust (a few tens of milliseconds for 21,000 keys) and
reads the 60 records of the page by record id (a `WHERE data.id IN` scan was seven times slower, measured, and was dropped). Under
ARCHITECTURE D2 an index of the object is for tables above about 5,000 records; the stored sort key that the scan limit asks for is the
same work for text, and is not in this package. The cost grows with the matching records, not with the page: a window at offset
10,000 costs the same as the first page.

## 8. Notes on the run

- The reference's own worker keeps adding `timelineActivity` and `workflowRun` rows (a change to a record leaves a timeline entry and
  starts workflow runs). Twice a comparison on those two objects drifted and only they were imported again, into the copy
  (`crm-import --objects timelineActivity,workflowRun`): after the first probe of U+0000 (16 and 5 rows, 434 requests, 652 s) and after the
  twin-write runs (1,073 and 122 rows, 459 requests, 626 s). The mark kept format 2 each time (the run did not cover every object of the
  mark, and the mark already said 2: the rule of `write_mark`). On no other object was any difference met.
- The twin-write run was made on a throwaway copy of the store (`wp053-twin-store`, writes on, port 3430): `sent 1401, equal 1217,
  refused 184, different 0; read-backs different 0` (882 records, equal 882), **twice**; `--sets recorded,many,seeded --objects
  person,company,task,note`, with the new U+0000 cases (section H of `twin-cases.mjs`) included; 56 destroy calls, none left on either
  side, none failed. The 184 refusals are WP-037's (152 rich text as Markdown, 9 `upsert`, 7 a files value, 4 and 1 unique values, ...).
  A first attempt stopped at the 250th step: the tunnel to the reference dropped for a few seconds and `twin-lib` gave up after twelve
  seconds. The 65 probe records it had made were found by their creation time (all between 07:50:54 and 07:52:29 UTC, the names of the
  recorded cases) and destroyed; the reference was then asked for any `person`, `company`, `task`, `note`, `eckProbe`, `eckProbeReq`
  created since 06:00 UTC, live or soft-deleted: 0. `twin-lib` now waits out a drop of up to three minutes.
- Tests: `crm-core` 7 new unit tests in `order.rs` (null placement with `''` and null, several text terms with mixed directions, the stable
  tie, the shape, the key read's text, a term through a relation, U+0000), `crm-exec` 9 new executed tests on a small store (a page in the
  middle of the sorted list with its total, a term through a relation with a deleted and a missing target, the scan limit refusing and one at
  the limit served, a refused shape, one key statement and one page statement, a count that shows no rows, a stored NUL, all four
  null placements, text then a number, a filter), 2 unit tests of the friendly message in `write.rs`, the ignored real-limit test; `crm-store`,
  `crm-import` and `crm-gateway` as in section 6. `cargo test -p crm-core -p crm-exec -p crm-store -p crm-import -p crm-gateway -p crm-collate
  -p crm-port -p crm-difftest`: 1,550 passed, 0 failed, 2 ignored; `cargo fmt --check`; `cargo clippy ... --all-targets -- -D warnings`;
  `eck/scripts/check-fork-diff.sh`: all clean.

## 9. Where the specification was wrong or silent

- It says U+0000 "is refused by the crate" and the write path "keeps it out": the write path already did, by a guess; the reference's answers are in
  section 5, and they are not one answer: some fields answer with their own validator first.
- "Same order as `order` refuses today": a `Select` is refused for another reason (enum order) and stays refused; a rich text's `markdown` stays refused as rich text.
- A text term through a relation needs its own numbering in the statement (`to_sql_from`), else the key read's column and binding names collide with those of the remaining terms.
- The workplan lists capabilities as the supervisor's to switch; this package only edited the text of the two entries that named the text refusal and a header paragraph in `eck/compat/capabilities.toml`.
