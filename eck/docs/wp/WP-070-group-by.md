# WP-070 - group-by served natively: a board shows its cards

Status: **accepted 2026-12-02** (acceptance round 4: k3.1-pro and grok-4.7 ACCEPT; glm-5.4 ACCEPT in round 2, its follow-ups done in stage 3b). Framed 2026-11-23. The draft of 2026-11-22 was read by a panel of four outside reviewers
(`eck/collab/wp-070/`: the brief, the four replies, `state.md` with what was taken from each). The decisions below are
the framed ones and are binding. Nothing is built. Stage 1 starts when WP-064 stage 3 is merged (one engine-building
package at a time).

## Objective

`<plural>GroupBy` - the record query behind every board, the figures on top of its columns, and the counts of a grouped
table and of group tabs - is answered by our engine as the reference answers it, and refused by name where the
recordings, or the form in which we store a value, do not settle the answer.

## What exists

- **The observation** (WP-070a): `eck/docs/upstream/15-group-by-observed.md` - six sections, 36 rules (section 7),
  nine open points (section 9); 790 recordings under `eck/contract/v2.59.3/group-by/`, classified in
  `twin-cases.json`: 118 refusals compared word for word (A), 202 exact answers (B), 388 answers whose groups are in no
  decided order (C), 55 whose records are in no decided order (D), 27 REST or list-against-group comparisons (E).
- **The engine's record path** (`crm-core`, `crm-exec`, `crm-store`, `crm-perm`, `crm-gateway`):
  - a group-by root is classified (`ResolverMethod::GroupBy`) and refused in `crm-gateway/src/native.rs` (only
    `FindMany | FindOne` are served), with a backstop in `crm-exec` (`prepare_root`);
  - the filter compiles to SurrealQL text and bindings with the fields it reads (`crm_core::filter::compile`); an
    order compiles to terms (`crm_core::order`); text is ordered **in Rust** by the reference's collation
    (`crm-collate`, `order::sort_by_text`); SELECT, RATING and DATE are not orderable in a list;
  - a node is planned and shaped by `crm_core::select` (`plan_node`, `shape_node`), relations loaded level by level in
    reads of their own (`Executor::load_around`); a cursor is `cursor_of`;
  - aggregates of a list are computed in SurrealQL; `sum`, `avg` and numeric `min` / `max` are refused by name; so are
    aggregates of list and JSON fields, because an empty array is stored as null;
  - the store has one reading call, `Store::read(query, bindings)`: one call is one read-only transaction, two calls
    are two snapshots; every statement carries a `LIMIT`;
  - permissions: `Executor::decide` over an `Access` (`OpKind::Aggregate` is "an aggregate or a group-by"); the
    store-call net (`crm-exec/tests/store_calls.rs`) proves that a request refused by permission or validation touches
    no table and that every touched table is in the audited `Access`;
  - ported from upstream's own (not Enterprise) sources and so far unused: `crm-port/src/group_by_args.rs` (the
    argument processor), `graphql_format_result.rs` (the group-by connection), `tail_zoned.rs` (time zones 1970-2100
    from data; its lookup is case-insensitive), `relative_date_filters.rs` (period starts, the first day of a week).
- **How a row is stored** (`crm_core::document`, `eck/docs/ARCHITECTURE.md` section 8): every key present; SELECT and
  RATING as text; MULTI_SELECT and ARRAY as arrays (**empty is stored as null**); DATE_TIME as fixed 27-character UTC
  text; DATE as `YYYY-MM-DD`; CURRENCY as `{amountMicros: number, currencyCode}` (a JSON number: an integer beyond
  2^53 is not exact); `''` and null of a text kept apart; a relation as its `<name>Id`.

## Decisions

1. **Serve what the recordings settle, for every object.** The rules are per field type and argument, not per object.
   A document outside the rules is refused by name. Nothing is special-cased for the frontend's documents.

2. **One read, one snapshot, for everything the answer needs of the object's own rows.** A single statement reads, for
   the rows the filter matches: the record id; the stored values the grouping needs; those the selected aggregates
   need; and, when `edges` are selected, the keys of `orderByForRecords` and every key the node plan reads. Grouping,
   bucketing, aggregates, the order of the groups, the cut, the ranking of the records and their window are made in
   Rust from that one result. **There is no second read of the object's table**: a card cannot appear in a column its
   own value contradicts, and a count cannot describe another moment than the cards under it.
   - Relations of the nodes are loaded by the list's own loader in its own reads, exactly as for a list. That a
     related record can be newer than the row that points at it is a property of every list answer today; the
     group-by inherits exactly that and no more.
   - Budgets: at most 50,000 matching rows (the list's text-order cap) and a stated budget of projected bytes. Beyond
     either the request is refused by name. This is a **capacity refusal after a read the caller was allowed**, as the
     list's text-order cap already is; a refusal by permission or validation still touches no table, and the net tells
     the two apart.

3. **A cut that the given order does not decide is refused by name.** The reference's order without `orderBy` is a
   hash order, and its order of records without `orderByForRecords` is physical: neither is a function of the rows.
   - Groups: when there are more groups than the effective `limit`, the answer is served only if `orderBy` orders the
     groups totally at the cut (no tie across the boundary). Otherwise: refused by name.
   - Records: when a group has records outside the window, the window is served only if `orderByForRecords` orders
     them totally at both edges of the window. Otherwise: refused by name.
   - With no cut, our own order is used (groups ascending by the dimension's raw value, nulls first; records in the
     list's default order) and is not contract: such answers are compared as sets.

4. **Records are ranked in Rust by the list's rules.** Text keys by the list's own function (`order::sort_by_text`,
   `crm-collate`); the other kinds by a typed comparison with the null placement the direction word says; `id` last,
   as the list does. Every kind of key is proved by a recording with a decided order, or refused by name. The window is
   rule 21's rank window (`offsetForRecords` -1, 1.5, null, beyond Int as recorded), ten records, the same number for
   every group. The cursor is the list's; `hasNextPage` and `hasPreviousPage` are `false`; a selection of `pageInfo`
   without `edges` has null cursors, as recorded.

5. **The port parses; a gate keyed to recorded behaviour decides.** `crm-port`'s `group_by_args` is the parser and
   first validator, not permission to serve what it accepts. Refused by name unless a recording shows the answer: a
   composite or a relation given as a Boolean (the reference fails those), explicit `unnest`, `includeRecords`, a
   relation's sub-field (it needs a join; the foreign key `<name>Id` is served), two dimensions beyond the recorded
   combinations. Every sentence of a refusal, with its envelope (status, code, sub-code, the absence of `path` and
   `locations`), comes from a data file derived from the recordings - none is a literal in the code. The order of the
   checks is the recorded one: the order refusals of rule 19 come before the permission check.

6. **Leniency only where recorded** (rule 2): an unknown field at the root of a group, in a node or in `pageInfo` is
   `null`, no sub-selection is `{}`; `edges { <unknown> }` is the recorded failure. Any other malformed document is
   refused by name.

7. **The dimension value is made from the stored value by a rule per field type, and refused where the stored form
   cannot give the reference's raw value**: a MULTI_SELECT as the array literal only when every option is a bare word
   (no recording shows the quoting); `amountMicros` and other bigints as a decimal string only when the stored number
   is an exact integer; an empty array against null is not told apart by the store, so a grouping or an aggregate that
   depends on it is refused.

8. **Dates.** DAY, WEEK, MONTH, QUARTER and YEAR of a DATE_TIME use the `timeZone` argument through `tail_zoned`;
   `DAY_OF_THE_WEEK`, `MONTH_OF_THE_YEAR`, `QUARTER_OF_THE_YEAR` and every bucket of a DATE do not use a zone (rules
   11, 12). The zone's spelling is checked by its own exact rule from the recordings before any arithmetic
   (`tail_zoned` alone would accept `europe/berlin`). An instant outside 1970-2100 in a named zone is refused by name.

9. **Aggregates per group are computed in Rust** from the same read: `totalCount`, the count and percentage family,
   `countUniqueValues`, `min`, `max`, `sum`, `avg`, with the value types of rule 28. `sum` and `avg` are accumulated
   exactly (decimal) and converted once at the end; where a stored value is not exactly representable the aggregate is
   refused by name. Aggregates of list and JSON fields stay refused, as in the list path. The plain
   `Aggregate<Plural>` query keeps refusing `sum` and `avg` (a follow-up).

10. **`limit`** follows rule 20; there is no cap of our own on the number of groups beyond decision 2's budgets.
    **`viewId`**: absent or `null` is served; a non-null UUID is refused by name (its effect with an ordinary filter
    is not observed); a non-UUID is the recorded refusal.

11. **Permissions as WP-067 enforces them**, decided before the first store call. A group-by is `OpKind::Aggregate`
    whether or not it selects edges. Named fields: the grouped fields, the aggregated fields, the fields of the nodes,
    and the fields of `orderByForRecords` **when edges are selected** (the recorded refusal names the field; without
    edges `orderByForRecords` is not looked at). Filtered fields: the filter's. The 65 group-by recordings of WP-067a
    and the 170 `who` recordings of WP-070a are the proof; the store-call net takes the group-by operations of the
    corpus into its cases.

12. **REST** (`/rest/<plural>/groupBy`) is not served and stays refused by name. **The calendar is not claimed**: its
    document is known from source only and no calendar view can be made on this engine yet; the date rules are proved
    by their own recordings.

13. **The oracle.**
    - A comparator, pinned before any engine code: a group is compared with its dimension values, its `totalCount`,
      every selected aggregate and its records; class B exactly, class C as a set of such groups, class D with the
      records of a group as a set; the classifier resolves variables (a board's position order given in a variable is
      a decided order). All 763 cases of classes A to D are counted, by class and by outcome: equal, refused by name
      (by reason), different, drifted.
    - The twin runs **live, side by side**, the reference and our gateway, reads only, on a store whose records were
      imported from the reference immediately before; a digest of the imported objects (ids and the values read) is
      taken from the reference before and after the run, and a run whose digests differ is void. The frozen recordings
      of 2026-11-22 are compared with the live reference answers to report drift, never adjusted.
    - An answer that is no function of the rows (an undecided cut) is refused by ours and never compared.
    - **Must be served, not refused:** the 24 replays of the frontend's documents (groups as a set, records exact),
      and the lists named in each stage.

## Stages

1. **The comparator and one board, end to end.** The comparator and the corrected classification; then the
   Opportunities and Tasks boards through the whole path - arguments, the one read, grouping by a SELECT and by a
   foreign key, `totalCount` and `sum`, records by `position`, shaping, permissions, the gateway route, the store-call
   net - with the 24 frontend replays served and equal, and a test that writes between two requests and inside one
   (a barrier at the store read) to prove decision 2.
2. **The rules in full.** Every dimension kind, dates, two dimensions, the order of groups, limits and cuts, filters,
   every aggregate, the validation answers, who may: the live twin over the 763 cases, 0 different.
3. **The browser, then the council.** With no Node: the Opportunities board "By Stage" and the Tasks board show their
   cards and figures; a column scrolls to its next window; a board sorted by a text field shows its cards; a card is
   dragged to another column and the board shows it there, and the board's write is either stored or refused by name (the
   stored move and a second session that shows it after asking again are WP-072's: stage 3b); a grouped table shows its
   counts. Then acceptance by the reviewer council.

## Stage 1b - the findings of the core-contract check (2026-11-24)

Three reviewers read stage 1 (`eck/collab/wp-070/`, handoffs 06 to 09); all three: build on it after fixes. The one
read of the object's table is a sound base; the oracle is not yet able to prove what it claims. Binding on stage 1b,
tools first (they need no compiler), then the engine:

**The oracle (`corpus/tools/groupby-compare.mjs`, `groupby-twin.mjs`):**
1. **The twin fails when a must-serve case is not served.** A frontend case that is refused, not run, or met a
   credential failure is a non-zero exit and a line in the report. A credential failure (an auth error in any form:
   GraphQL code, 401, 403) is never compared on either side and is counted apart.
2. **Every root is compared**, not only the first; the key sets of `data` must be equal.
3. **A refusal is a refusal only in its full envelope**: HTTP 200, one error, `eck_unsupported`, a non-empty reason,
   `data` null. Anything else is compared as an answer (and so is different).
4. **Ties keep what they do not tie**: an answer with a tied run is still compared in order outside the run (groups
   and records alike); only the members of the run are compared as a set.
5. **A page's cursors are its first and last edges' cursors**, also when the records are compared as a set.
6. **Movement is measured on what is read, and never hides a difference.** The digest covers, for every object a case
   reads (derived from the case: the root object and the objects of the relations it selects), the ids and the values
   the case reads (grouped, aggregated, filtered and selected fields), soft-deleted rows included. A digest read that
   fails or is incomplete makes the run VOID (non-zero exit), never "stable". A case that differs AND whose data moved
   is reported in both lists; it is not taken out of "different".
7. The comparator's own tests cover each of 1 to 6 with a made-up answer that must be reported as different (or the
   run as failed).

**The engine:**
8. **No answer contradicts itself.** When the dimension is a join column and the node selects that relation or that
   key, the node's key and relation must agree with its group's dimension value; a contradiction (a target that
   changed between the one read and the relation reads) makes the executor ask once more from the start, and on a
   second contradiction refuse by name. Test with a store wrapper that soft-deletes the target between the reads.
9. **The read is a projection.** The one read selects only the record id and the fields the grouping, the aggregates,
   the order and the node plan read; the byte budget is checked as rows are taken, so that a request over budget is
   refused before everything is held in memory.
10. **`sum` is served only where its value cannot depend on the order of addition or on a value rounded at the
    import**: every value an integer with absolute value below 2^53 (strictly), and the sum of the absolute values
    below 2^53. Otherwise refused by name (`group-by (aggregate)`); stage 2 may widen this only with a recording.
11. **A join column is a dimension only when it is the key of an active many-to-one relation that is not a
    morph relation**, and only when the caller may read the relation's target object (grouping reveals which targets
    exist). Everything else is refused by name unless a recording shows the answer.

**Decided, not changed:** the relations of the nodes - also of the same object - are loaded by the list's loader in
their own reads, exactly as for a list (invariant 1 is about the rows that are grouped and counted). An unknown field
in a node or in `pageInfo` stays refused by name in stage 1b (decision 6 allows the recorded `null`; stage 2 serves it).

Acceptance of stage 1b: each fix from a test (or a tool check) that fails before it; the live twin's 24 frontend
cases served and equal under the stricter oracle, 0 different, the other cases counted by outcome; the store-call net
0 wrong; the tests of the changed crates; then the same reviewers.

## Stage 2a - the core-contract leftovers, then the dimensions, the group order and the aggregates (2026-11-24)

Round 2 of the core-contract check (handoffs 10 to 14; two reviewers answered, two were out of quota): the engine
repairs of stage 1b are sound; build stage 2 after closing four small things. They come FIRST in stage 2a:

12. A case whose LIVE reference answer reads rows gets its dependency digest whatever its recorded class (today a
    recorded class A case digests nothing, even when the live answer has become a row-reading one).
13. A selected case that is not run fails the twin, frontend or not.
14. The digest also covers the objects a case reads only through its filter or its order (from the arguments and the
    variables); a document the digest cannot parse makes the run void, never "nothing to check".
15. A document that mixes a root answered by a validation error with an executable root is refused by name before any
    store call (or answered in the recorded composed form, if a recording shows it).

Then, from the reasons stage 1 refuses with (dimension 245, aggregate 87, group-order 27, cut 30 of the 631):
16. **Every dimension kind of rule 4** that the stored form can give exactly (rule 5 and decision 7): TEXT, NUMBER,
    BOOLEAN, RATING, UUID, ARRAY, MULTI_SELECT (bare words only), the sub-fields of a composite; empty versus NULL as
    rule 6; an option without records absent (rule 7). Each kind proved by its recordings (`dims.*`).
17. **The order of the groups** (rules 15 to 19): `orderBy` on the dimension and on an aggregate, the direction words
    and the null placement, text by the reference's collation, SELECT as text; and with it the cuts that the order now
    decides (decision 3).
18. **The other aggregates** (rule 28): the count and percentage family, `countUniqueValues`, `min`, `max`, `avg`,
    with their value types; `avg` under the same exactness rule as `sum`, or refused.
Not in 2a: dates and time zones, two dimensions (stage 2b); `viewId`, an unknown field in a node or `pageInfo`, the
rest of the validation answers (stage 2c).

Acceptance of stage 2a: each item from a test or tool check that fails before it; the live twin over the 763 cases with
the stricter oracle: the 24 frontend cases served and equal, 0 different, the run not void, and the counts by class
and reason showing which refusals became answers; the store-call net 0 wrong; the tests of the changed crates.

## Stage 2a done (2026-11-24, merged `64ec8440b1`), and stage 2b

Stage 2a: the live twin over the 763 cases gave 0 different, 0 void, 0 drifted; equal 342 (stage 1b: 132), the 24
frontend cases equal; refused by name 421 (dimension 18, aggregate 46, group-order 18, cut 87 - the cut rose because
more dimensions now reach decision 3). Two corrections of the observation by its own recordings: RATING `min` / `max`
/ `avg` are the option's number (`RATING_4` gives 4), not null as rule 28 said; `countUniqueValues` of a DATE_TIME
counts microseconds on the reference while the import holds milliseconds - refused by name.

**Stage 2b** (the next worker): dates and time zones (decision 8, rules 9 to 14), two dimensions (rule 8), records
ordered by keys other than `position` (decision 4, the list's rules), ordering by an aggregate that is not selected
(where recorded), `avg` of a currency or a rating whose quotient does not terminate (only with a recording of the
reference's scale). Same acceptance as 2a. **Stage 2c**: `viewId`, an unknown field in a node or `pageInfo`, the
remaining validation sentences, who may; then the acceptance of the package by the council.

## Stage 2b done (2026-11-24, merged `a800951ae2`), and stage 2c

Live twin over the 763 cases: 0 different, 0 void, 0 drifted; equal 471 (2a: 342), the 24 frontend cases equal;
refused by name 292 (date 4, dimensions 3, records-order 2, cut 103 - the undecided cut grows as more is served).
Corrections and decisions from the recordings:
- **The reference's zone list is not the port's table**: 589 names probed (reads only), derived into
  `compat/group-by-zones.json`; a zone is served only if both know it spelled exactly. The reference's tz database is
  the 2022a release; the 30 zones whose rules changed since are refused by name (a wrong bucket near a local midnight
  is a wrong answer).
- NONE of a DATE_TIME is grouped by the microsecond on the reference (the import holds milliseconds): refused.
- `weekStartDay`: only the recorded values are served.
- An `orderBy` on an aggregate that is not selected is recorded for an admin only; the field is named in the
  permission check.

**Stage 2c** (the next worker): `viewId` (decision 10), an unknown field in a node or `pageInfo` (decision 6, rule 2),
the remaining validation sentences of section 4 of the observation, the `who` cases still refused, and an `avg` whose
quotient does not terminate only if a recording shows the reference's scale. Same acceptance. Then the acceptance of the
whole package by the council (without the OpenAI reviewers while their week is short).

## Stage 3 - the findings of the acceptance round (2026-11-24)

Three reviewers (glm-5.4, k3.1-pro, grok-4.7; `eck/collab/wp-070/handoffs/16-18`) found no wrong answer of the
engine, and all three held: the package's own evidence is incomplete, the twin can still call one kind of wrong order
equal, and the zone rule rests on a sample. Binding on stage 3:

A. **An order key the answer does not show is not a tie** (two reviewers; `order.opp.agg.sum.asc`). When `orderBy`
   names a value the selection does not hold, the twin learns it by a second read-only request to the reference that
   selects it; with the values, ties are known; if they cannot be learned, the groups are compared in exact order.
   A test: the right groups in reversed order must be "different".
B. **A regression cannot pass green**: the report names the reference it compared with; a case that was equal in the
   last accepted run (a baseline file the tool writes and the supervisor commits) and is now refused fails the run.
C. **Dates near a boundary are refused, not guessed.** A DAY, WEEK, MONTH, QUARTER or YEAR bucket of a DATE_TIME in a
   named zone is served only when every instant of the request lies more than two hours from a bucket boundary of that
   zone (computed with the port's data); otherwise refused by name. (Every rule change between the reference's tz
   release and the port's moves an offset by at most one hour.) The list of refused zones stays, and a test re-derives
   it from the data instead of trusting the committed file. **The "of the" names of a DATE_TIME** (`DAY_OF_THE_WEEK`,
   `MONTH_OF_THE_YEAR`, `QUARTER_OF_THE_YEAR`) are served only once the reference's database zone is pinned by a
   read-only probe of a record whose instant lies within an hour of UTC midnight; until then refused by name for a
   DATE_TIME (a DATE stays served).
D. `offsetForRecords` with a fraction whose whole part is 0 is refused until a recording shows it.
E. **The cursor of a record whose order key the node does not select**, for keys other than `position`: settled by a
   read-only probe and served as observed, or left refused.
F. **The evidence the package promised**: a verification of every oracle on the merged tree (as on 2026-11-24 after
   stage 1), and the browser run of "Stages" item 3 with no Node - the Opportunities board by stage and the Tasks board
   show their cards and column figures; a column scrolls to its next window; a board sorted by a text field shows its
   cards; a card dragged to another column is shown there by the board, and the board's write is either stored or refused
   by name (amended by stage 3b: the stored move and the second session are WP-072's); a grouped table shows its counts. Screenshots outside the repository; the tool's report in it.

Recorded, not built: the byte budget is counted after the store has returned the projected rows (the store's read
returns a whole result; a streaming read is a store change - a follow-up); a board sorted by a SELECT, a RATING, a
DATE or a relation's field stays refused (the list path does not order them either); ties at a window's edge stay an
undecided cut.

## Stage 3b - the findings of acceptance round 2 (2026-12-01)

Round 2 (`eck/collab/wp-070/handoffs/21-23`, the record in `state.md`): glm-5.4 accepts, k3.1-pro and grok-4.7 hold. No wrong answer of the
engine was found. Binding on stage 3b:

1. **Date buckets from the reference's own zone data** (F23-1, F21-4, F21-6). The reference computes a DAY / WEEK / MONTH / QUARTER / YEAR
   bucket of a DATE_TIME in Postgres - `TO_CHAR(DATE_TRUNC(<g>, <col>, Z) AT TIME ZONE Z, 'YYYY-MM-DD')`, Z the requested name after the
   deprecated-alias map, WEEK with the shifts of `weekStartDay` - with the database's system tzdata: **2026f** (`postgres:16`
   `sha256:dd2bf3ce...`, Debian `tzdata 2026f-0+deb13u1`, configured `--with-system-tzdata=/usr/share/zoneinfo`; session zone `Etc/UTC`;
   `tzdata-legacy` absent, so names such as `Japan` or `Cuba` are unknown to it; a `US/*` name reaches it through the alias map). The engine's group-by zone table therefore comes from that data,
   not from the port's ICU 2025b table:
   - `compat/group-by-tzdata.json`, derived by a committed script from `zdump` run in the reference's database container (read-only), for
     every name of the reference's accepted list after the alias map (`compat/group-by-zone-names.json`: the list `IANA_TIME_ZONES` and the
     map `DEPRECATED_IANA_TIME_ZONE_ALIASES` of twenty-shared at `twenty/v2.59.3`, as data, with their source); it records the tzdata version
     and the image. A name the container's tzdata does not know is refused by name (the reference fails inside the database there; that
     answer is never copied).
   - **Golden data from the reference's own database**: the bucket text for every transition of every served zone at -1 s, +0, +1 s,
     +-1 h, +-3 h, for random instants 1970-2100 and for instants after 2037 (the POSIX rule), computed by `SELECT` on constants in a
     read-only transaction in that container; the engine's test compares every one.
   - The two-hour margin, `is_fixed` as an exemption and the "unstable" list are retired for group-by: the bucket is exact. An instant
     outside the derived data is refused by name, as before.
   - **The names of a DATE_TIME** (DAY_OF_THE_WEEK, MONTH_OF_THE_YEAR, QUARTER_OF_THE_YEAR: `TO_CHAR(<col>, 'TMDay' | 'TMMonth' | '"Q"Q')`
     in the session zone): served once a read-only API probe of a record whose instant lies within an hour of UTC midnight shows the session
     zone (expected `Etc/UTC`, as the container says); refused by name otherwise.
2. **The drag is amended, not hidden** (F22-1, F21-1, F21-3). The stored move of a dragged card and the second session that shows it
   after asking again move to **WP-072** (the stock `UpdateOneOpportunity` is refused by name on the write path: its selection reaches
   `calendarEvent.title`, whose true values the import key was not shown). In stage 3 F the sentence now reads: "a card dragged to another
   column is shown there by the board, and the board's write is either stored or refused by name". The browser tool may exempt ONLY the
   checks that need a stored write (the write's answer, the figures after it, the stored stage, step 5), and only when the write was refused
   by name; the card shown in its new column and gone from the old must pass. "Load more" of a grouped table is written by the tool itself as
   an observation with the list's refusal. The report is regenerated by the committed tool on the accepted build - never edited by hand.
3. **The baseline guard** (F21-5): on a full run a missing baseline file fails the run unless `--no-baseline` is given; a baseline whose
   reference (origin and the hash of `/client-config`) differs from the run's fails the run unless `--rebaseline` is given.
4. **The state replay** (F21-2): the diff of stage 3 listed against the state path (crates `crm-state`, the gateway's state module, the
   state tools); `collectionHashes` of `FindMinimalMetadata` compared by design in `native-state-replay.mjs` - the shape (a list of
   `{collectionName, hash}` with non-empty strings) is checked, the content is not, because on the reference it lists what its cache holds at
   that moment (43, 35 and 20 names were seen) - with the reason written beside the rule.
5. **Final runs on the accepted build** (F21-7): every test of every crate (the five untouched by stage 3 too), fmt, clippy `-D warnings`,
   the fork guard; the store-call net; the state replay with item 4; the record replay; the view twin; first boot; the browser run (item 2);
   the live twin over 763 cases with the committed baseline (0 regressions), then a new baseline written by a clean run - the date cases that
   item 1 serves are expected to become equal.

## Acceptance (of the whole package)

- The live twin: 763 cases counted by class and outcome, 0 different; the must-serve lists served.
- The concurrent-write tests of stage 1.
- The store-call net with the group-by cases: 0 wrong.
- Every earlier oracle unchanged (state replay, record replay, the view twins, first boot).
- The browser run of stage 3.
- Tests, `fmt`, `clippy -D warnings`, the fork guard; no `unsafe`, no `unwrap` / `expect` / indexing on outside data.
- Acceptance by the council: not done on the supervisor's review alone.

## Out of scope

`sum` / `avg` in the plain aggregate query; REST; the calendar; the charts of dashboards (they use `/metadata` chart
queries, another package); automatic refetch of a board on a record event (the live-updates phase); `viewId` with a
filter; grouping by a relation's sub-field; row-level permissions.

## Open

- Whether the list path should guard its root rows against its relation reads (it does not today).
- The quoting of the array literal for an option that is not a bare word; the raw form of a bigint beyond 2^53 - both
  need a recording, and the second a way to import the raw value.
- A recorded calendar document.
