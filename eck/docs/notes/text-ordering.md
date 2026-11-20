# The executor orders by text (WP-053)

Written 2026-11-20. Everything below was run against the reference (stock Twenty v2.59.3, seeded demo workspace, through the
tunnel at `127.0.0.1:3411`) and a copy of the fresh import of WP-052 (`wp053-store`: 44,964 records after `timelineActivity` and
`workflowRun` were imported again, see section 8). The gateway is on port 3420; the binaries are debug and release builds of the
commit named in each section.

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
`ECK_CRM_UNSERVED` unset, `ECK_CRM_TEXT_ORDER` unset), a debug build (`wp053-gw.exe`, SHA-256 beginning `81aaa0f77158d830`), twice:

```
run 1: replayed 484   equal 392   key_order 0   unsupported 92   different 0   errors 0
run 2: replayed 484   equal 392   key_order 0   unsupported 92   different 0   errors 0
```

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
`@@RELEASE_BINARY@@`.

@@PROBE_TABLE@@

## 4. The shapes refused, counted

@@REFUSED@@

**The scan limit.** `the_real_scan_limit_refuses_fifty_thousand_and_one_and_sorts_fifty_thousand` (`crm-exec/tests/exec.rs`, ignored by
default because it writes 100,000 rows; 88 s in a debug build): 50,000 matching people are sorted (`totalCount` 50,000, a page of
three), one more is refused with ``ordering more than 50000 records of `people` by text needs a stored sort key, which is not built``.
The ordinary tests run the same refusal with the limit set to 4 on five records (`Options::text_scan_max`), and the one at the limit
(four of four) is served. No imported object has more than 21,073 records, so the probe never reaches it.

## 5. U+0000

What the reference answers, asked by `eck/corpus/tools/nul-text.mjs` (recorded in `eck/contract/v2.59.3/nul-text/`, 100 requests and
answers: a create and an update, each followed by a read-back; every record made is destroyed and none is left):

| the NUL sits in | the answer (create and update alike) |
|---|---|
| a plain text (`eckProbe.fText`, `eckProbe.name`, `person.jobTitle`, `company.name`), alone, first, last, inside | `Data validation error.`, `INTERNAL_SERVER_ERROR`, no `subCode`; nothing is stored, an update leaves the value |
| the text part of a composite (`fFullName.firstName`, `fAddress.addressCity`, `person.name.firstName`) | the same |
| a link's label with a URL, a secondary link's label, an additional email, JSON, a list of text, rich text `markdown` | the same |
| a link's label **without** a URL | no error: the reference drops the label of a link that has no URL (`removeEmptyLinks`), NUL or not, and stores the empty link |
| a primary email, a phone number, a URL, a select value, a currency code, a UUID, a date, a number | that field's own validator answers first, quoting the text: `Invalid string value 'a\x00b' for email field ...`, `Provided phone number is invalid a<NUL>b`, `The URL of the link is not valid` ... (`BAD_USER_INPUT`) |
| an inline literal in the query text (`"a\u0000b"`) | `Data validation error.` as well |

What the native write path answers: the write path already refused a NUL in any value of a record after its own validators
(`Fail::Answer(gql_error("Data validation error.", "INTERNAL_SERVER_ERROR"))`, `contains_nul`, WP-037's guess). This package asked
the reference and compared: @@NUL_RESULT@@ No stored text contains U+0000 afterwards (the read-back of every H case says no record was made).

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

@@TIMINGS@@

## 8. Notes on the run

- The reference's own worker had added 16 `timelineActivity` and 5 `workflowRun` rows since the import (the first lines of this package's
  probe of U+0000 created and destroyed records, each leaves timeline entries). Only those two objects were imported again
  (`crm-import --objects timelineActivity,workflowRun`, 434 requests, 652 s); the mark kept format 2 (the run did not cover every object of
  the mark, and the mark already said 2).
- Tests: `crm-core` 15 text-order unit tests in `order.rs` (null placement with `''` and null, several text terms with mixed directions,
  the stable tie, the shape, the key read's text, a term through a relation), `crm-exec` 13 executed tests on a small store
  (a page in the middle of the sorted list, a term through a relation with a deleted and a missing target, the scan limit refusing, a refused shape,
  one key statement and one page statement, a count that shows no rows, a stored NUL), the ignored real-limit test above.

## 9. Where the specification was wrong or silent

- It says U+0000 "is refused by the crate" and the write path "keeps it out": the write path already did, by a guess; the reference's answers are in
  section 5, and they are not one answer: some fields answer with their own validator first.
- "Same order as `order` refuses today": a `Select` is refused for another reason (enum order) and stays refused; a rich text's `markdown` stays refused as rich text.
- A text term through a relation needs its own numbering in the statement (`to_sql_from`), else the key read's column and binding names collide with those of the remaining terms.
- The workplan lists capabilities as the supervisor's to switch; this package only edited the text of the two entries that named the text refusal and a header paragraph in `eck/compat/capabilities.toml`.
