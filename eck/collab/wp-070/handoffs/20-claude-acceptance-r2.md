# Handoff 20 - Claude: acceptance of WP-070, round 2 (after stage 3)

Date: 2026-12-01. Base commit: the tip of `eck-review` (= `eck` with this brief, the twin's baseline and the record of the
verification). The package range is `d9509c322b^1..fa6b427b79`; this round reviews what changed since round 1:
`0d24740956..fa6b427b79` (stage 3, five commits, 21 files) plus the baseline file.

**Where you may read: only under `eck/`.** The upstream product's source (`packages/`) is not in this working copy on
purpose (parts of it are Enterprise-licensed); do not fetch anything outside `eck/` through git either.

## Question

Round 1 (handoffs 15 to 18) held: the package's own evidence was incomplete, the twin could call one kind of wrong order
equal, and the zone rule rested on a sample. Stage 3 answered each point. **Can WP-070 now be accepted?**

## Delta since round 1

The binding text is `eck/docs/wp/WP-070-group-by.md`, section "Stage 3"; the worker's account is `eck/docs/notes/group-by.md`,
section "Stage 3", and the supervisor's verification is at its end.

- **A** (F17-2, F18-1): a pair of neighbours is tied only when every order key is KNOWN for both; a key the answer does not show
  makes the pair "not tied" and the order is compared exactly (`corpus/tools/groupby-compare.mjs`, `tiesOf`, `orderPlan`). The
  twin tries to learn hidden keys by a second read-only request (`learnRequest`, `learnedFrom`). **Found in the live run: the
  learning never succeeds** - the reference ignores aliases inside a group's selection (a probe of `order.opp.agg.sum.asc`
  with `eckDims: groupByDimensionValues eckKey0: sumAmountAmountMicros` answered both under their field names), so
  `learnedFrom` cannot pair the groups and returns null; every such case is compared in exact order (27 cases, 12 equal,
  15 refused by name, 0 different). Our engine refuses an alias inside a group by name (`crm-core/src/group_by.rs`, the
  selection of a group).
- **B** (F16-7): the report names the reference (origin and a hash of its `/client-config`); `--baseline` fails the run when a
  case equal in the last accepted run is not equal now; the baseline was written by today's clean full run:
  `eck/contract/v2.59.3/group-by/twin-baseline.json`, 500 cases.
- **C** (F16-2, F16-3, F16-6, F17-3, F18-2): a DAY / WEEK / MONTH / QUARTER / YEAR bucket of a DATE_TIME in a zone that ever
  changes its offset is served only when every instant of the request lies more than two hours from a bucket boundary
  (`crm-core/src/group_by/date.rs`, `bucket`, `MARGIN_SECONDS`); fixed-offset zones are exempt (`is_fixed`); the names
  DAY_OF_THE_WEEK / MONTH_OF_THE_YEAR / QUARTER_OF_THE_YEAR of a DATE_TIME are refused until a probe pins the reference's
  database zone (a DATE keeps them); the unstable-zone list is re-derived by a test over every year 2022-2035
  (`corpus/tools/groupby-zones-lib.mjs`, `groupby-zones.test.mjs`; `Pacific/Easter` added).
- **D** (F16-8): `offsetForRecords` with a fraction whose whole part is 0 is refused by name.
- **E** (part of F16-4): not done - the cursor of a record whose order key the node does not select stays refused by name.
- **F** (F16-1, F17-1): the browser run (`corpus/tools/groupby-browser.mjs`, report `docs/notes/group-by-browser/groupby-browser.json`)
  and today's full verification on the merged tree (numbers below).

## CURRENT invariants claimed

1. One read of the object's table per request (a projection); grouping, cut, ranking, window and aggregates in Rust; relations
   of the nodes as for a list.
2. An undecided cut (groups or records) is refused by name.
3. Every reference sentence comes from `compat/group-by-rules.json`, derived from the recordings (`derive-groupby-rules.mjs --check`
   passes); the recorded order of checks; no internal error or database-revealing sentence copied.
4. Permissions decided before the first store call; a refusal by permission or validation touches no table (store-call net).
5. `sum` / `avg` only where exact; a dimension value only where the stored form gives the reference's raw value; a date bucket
   only where no tz release between 2022a and 2025b can move it.
6. The twin cannot call a wrong answer equal: every root, the full refusal envelope, ties only on known equal keys, digests that
   void the run, must-serve cases, and now a baseline that turns a served-to-refused change into a failure.

## Evidence (2026-12-01, on `fa6b427b79`, a Sonnet verification worker, reference v2.59.3 at 127.0.0.1:3411)

| item | expected | got |
|---|---|---|
| crm-core lib / document_fixtures | 195 / 3 | 195 / 3 |
| crm-exec lib / exec / group_by / phone_golden / write | 4 / 46 (1 ign.) / 36 / 2 / 30 | the same |
| crm-gateway lib + 10 test targets | 67; 1/5/14/19/14/11/8/6/16/5 | the same |
| crm-port (stage 3 changed `tail_zoned.rs`) | pass | 1,086 passed |
| fmt; fork guard; secret search over the 21 files | clean | clean; OK; only the cookie NAME `twenty-session` |
| node tests compare / twin / zones; derive --check | pass | 30 / 24 / 6; as the recordings give |
| store-call net | 4,663 / 2,665 / 0 wrong | 4,663 / 2,665 / 0 wrong |
| record replay (demo user) | 392 / 92 / 0 | 392 / 92 / 0 |
| view twin | 564 / 358 / 126 / 80 / 0 | the same |
| first boot without Node | People, 80 rows | 80 rows |
| state replay | 93 / 0 / 0 / 0 | 88 / 0 / 0 / 5, also after a state re-import: the five are `FindMinimalMetadata` and differ only in `collectionHashes`, which on the reference lists the collections whose hash is in its cache at that moment (43 names recorded on 2026-11-19, 35 today; the hash tokens change when the cache is rebuilt) - no function of the workspace state; stage 3 touches neither the state nor its path |
| clippy -D warnings (core, exec, gateway, port) | clean | clean |
| **group-by live twin, 763 cases** | 24 frontend equal, 0 different | **500 equal, 263 refused by name, 0 different, 0 void, 0 drifted, 0 not run, 0 credential; 24/24 frontend; 919 requests to the reference** |

By class (equal / refused), stage 3 against 2c: A 91/27 (91/27), B 162/47 (164/41), C 247/154 (254/126), D 0/35 (10/50) - the
classes follow the reclassified recordings (A), and `(date)` refusals rose from 4 to 23 (C). Refused by reason: cut 106,
aggregate 47, relation 37, date 23, view 18, REST and unknown root 10, dimension 8, value 7, records-order 2, selection 1,
parse 1, list filter 3.

**Browser run** (stage 3 F, debug gateway, no Node): the Opportunities board by stage (five columns, figures equal to the sums,
ten cards each in `position` order); a column scrolled to its next window; the board sorted by Name; the Tasks board; a grouped
table's counts - pass. **Known gaps, refused by name, outside group-by:** a dragged card's stock `UpdateOneOpportunity` is refused
on the write path (its selection reaches `calendarEvent.title`, whose true values the import key was not shown), so the move is
not stored and a second session shows the old column; "Load more" in a grouped table asks the list for a cursor page, which the
list path refuses.

## Requested checks of round 1

| check | state | how |
|---|---|---|
| 16-RC1, 17-RC2 (part), 18-RC2 (part) | completed differently | the unstable list re-derived by `groupby-zones.test.mjs` over 2022-2035; near-boundary instants refused (`date_buckets.json`, 124 near instants refused, 1,185 equal to Intl) |
| 16-RC2 | superseded | the names of a DATE_TIME are refused now |
| 16-RC3, 17-RC2 (exhaustive 2022a diff) | not run | no 2022a data in the repository; the two-hour margin does not depend on it |
| 16-RC4, 17-RC3 | completed | the table above |
| 16-RC5, 17-RC4 | partly | the browser run above; the sort by an unshown field and the tie inside a column were not run |
| 17-RC1, 18-RC1 | completed | `groupby-compare.test.mjs`: the recorded case reversed is "different" |
| 17-RC5 | not run | F07-9 / F16-5 recorded as a follow-up (a streaming store read) |

## Open findings

F16-1 and F17-1 (the evidence) - proposed until this round; F02-12 / F04-8 implemented, not demonstrated (the second session,
see the known gap). Every other finding of this task is verified, superseded or wontfix with its reason
(`eck/collab/wp-070/findings.json`).

## Questions

- **Q1.** Is any group-by answer of the engine not the reference's? Name the input. In particular: can the two-hour margin
  (`date.rs`, `bucket`) serve a bucket that the reference's 2022a rules would put elsewhere?
- **Q2.** Can the twin, as it now runs (learning that never succeeds, exact order), still call a wrong answer equal, or does the
  baseline let a regression pass?
- **Q3.** Are E (left refused), the database-zone probe (left refused), the drag's write refusal and "Load more" acceptable as
  follow-ups outside this package, or does any of them block acceptance of "a board shows its cards"?
- **Q4.** Anything else that blocks acceptance.

Answer by number, findings with file and line, most severe first. A verdict: ACCEPT, ACCEPT WITH FOLLOW-UPS, or HOLD.
