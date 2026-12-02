# WP-070 - the council's record

## Framing round 1 (2026-11-22/23, panel 76850fd9: gpt-6.2-sol, k3.1-pro, qwen4-max, grok-4.7)

The draft (`eck/docs/wp/WP-070-group-by.md` at `f6fc0042fa`) was read by all four. What the supervisor took from them, and what he
did not:

| Point | Raised by | Decision |
|---|---|---|
| The projection and the records' read are two snapshots: a card moved in between is shown in its old column with its new value | all four (F02-1, F03-1, F04-3, F05-2) | **adopted**: one read carries everything the answer needs of the object's own rows; grouping, ranking and the window are made in Rust; no second read of that table (Qwen's option). A store-wide sequence guard with retries (Kimi) is not taken: any write anywhere would refuse a board under load |
| Our own order followed by a cut returns other groups (or other records) than the reference's | Sol F02-2, Grok F05-1 | **adopted**: a cut that the given order does not decide - groups beyond the limit with no total order, records beyond the window with no total order, a tie across either boundary - is refused by name |
| `id IN $ids` per group scans; statement count and time-outs | Sol F02-4, Kimi F03-4, Qwen | **moot**: no per-group statement any more; the 200-group refusal is dropped; a byte budget joins the row cap |
| The overflow refusal reads a table, against "a refused request touches no table" | Sol F02-3 | **clarified, not changed**: a permission or validation refusal touches no table; a capacity refusal follows a read the caller was allowed (the list's text-order cap already works so); the net tells the two apart |
| `offsetForRecords` -1, 1.5, null, beyond Int | Sol F02-5, Qwen F04-4 | **adopted**: the recorded rank window, in Rust |
| A `pageInfo`-only selection has null cursors | Sol F02-6 | **adopted** |
| The port accepts what the reference refuses (`{amount:true}`, `{owner:true}`, explicit `unnest`, `includeRecords`); the six order sentences are not ported | Sol F02-7, Kimi F03-6, Qwen F04-5, Grok F05-4 | **adopted**: the port parses, a gate keyed to recorded behaviour decides; every sentence comes from a data file derived from the recordings |
| `orderByForRecords`: a named field, and only when edges are selected; a group-by is `OpKind::Aggregate` also with edges | Sol F02-8, Grok F05-4 | **adopted** |
| The stored row is not the reference's raw value: empty arrays stored as null, `amountMicros` a float beyond 2^53, the array literal's quoting, dates that ignore the zone, the zone's exact spelling, the 1970-2100 window | Kimi F03-2, F03-7, Qwen F04-6, F04-9, F04-11, Grok F05-3 | **adopted**: each is a named refusal where the stored form cannot give the reference's value; the zone is checked by its own exact rule |
| `sum` / `avg`: how the numbers are added | Kimi F03-3, Qwen F04-2 | **adopted**: exact decimal accumulation and one conversion at the end; proved on the recorded figures, refused by name where a value is not exactly representable |
| Totals do not prove the data unchanged | all four | **adopted**: the twin runs live, side by side, on a fresh import, bracketed by digests; the frozen recordings report drift; an answer that is no function of the rows is never compared |
| 708 leaves class D out; "24 replays byte for byte" contradicts the classes; a wholesale refusal could pass | Sol F02-13, Kimi F03-5, Qwen F04-1 | **adopted**: 763 cases by class with a pinned comparator (a group is compared with its count, aggregates and records), the classifier resolves variables, and a list of cases that must be SERVED |
| A board sorted by a text field meets the text-order refusal | Sol F02-10, Kimi, Qwen F04-7, Grok | **adopted**: text is ranked in Rust by the list's own collation function |
| The calendar has no recorded document | Sol F02-11, Kimi F03-9, Qwen | **adopted as "not claimed"**: no calendar view can be made on this engine yet; the date rules are proved by their recordings |
| "A second session follows" against "live refetch is out of scope" | Sol F02-12, Qwen F04-8 | **adopted**: the second session sees the move after it asks again |
| Grouping by a relation's sub-field needs a join | Qwen F04-10, Grok | **adopted**: refused by name in this package; the foreign key is served |
| Start with one board slice end to end and a concurrent-write test, and pin the comparator first | Sol, Kimi, Qwen | **adopted**: the stages are reordered |

Open after the round: whether the list path itself should guard its root rows against its relation reads (it does not today; the
group-by inherits exactly that and no more).

## Core-contract check of stage 1 (2026-11-24, panel 2193fa43: gpt-6.2-sol, k3.1-pro, grok-4.7; brief `handoffs/06`)

All three: **build on it after fixes** (handoffs 07, 08, 09). qwen4-max was out (usage limit) and was not asked.

| Point | Raised by | Decision |
|---|---|---|
| The twin exits 0 when must-serve frontend cases are refused or not run; credential failures in other forms are compared | F07-3, F08-2, F09-1 | **adopted** -> stage 1b item 1 (confirmed: `groupby-twin.mjs` sets the exit code from "different" and "moved" only) |
| Only the first root of `data` is compared | F07-4, F08-1, F09-3 | **adopted** -> item 2 (confirmed: `groupby-compare.mjs` takes `roots[0]`) |
| A malformed response with `eck_unsupported` first counts as a refusal | F07-7 | **adopted** -> item 3 |
| One tie makes a whole list unordered | F07-1 | **adopted** -> item 4 |
| A middle edge's cursor accepted as a page endpoint | F07-8 | **adopted** -> item 5 |
| The digest reads ids, `updatedAt` and `deletedAt` of three fixed objects; a failed digest can look stable; a moved case leaves "different" | F07-2, F08-4, F09-4 | **adopted** -> item 6 (confirmed in `groupby-twin.mjs`) |
| A join-column group and its node's relation can disagree after a target is soft-deleted between the reads | F07-5, F09-2 | **adopted** -> item 8: detect, ask once more, then refuse |
| The one read is `SELECT data`; the byte budget is checked after everything is held | F07-9, F08-3 | **adopted** -> item 9 (confirmed: `crm-exec/src/group_by.rs`) |
| `sum`: order of addition, and an `amountMicros` rounded by the API at the import | F07-6, F09-6 | **adopted** -> item 10 (integers, each and the sum of absolute values below 2^53) |
| Target liveness learnt under an audit-only entry; inactive and morph join columns | F07-10, F07-11 | **adopted** -> item 11 |
| A self-relation of a node reads the object's table again | F09-5 | **not changed**: relations are loaded as for a list; invariant 1 is about the grouped and counted rows (worded so in the specification) |
| An unknown field in a node or `pageInfo` is refused although decision 6 allows `null` | F09-7 | **later**: a refusal is not a wrong answer; stage 2 serves it |

Next: stage 1b (`eck/docs/wp/WP-070-group-by.md`, "Stage 1b"), a Sonnet worker; then the same reviewers.

## Core-contract check round 2 (2026-11-24, after stage 1b `89fc009084`; brief `handoffs/10`)

gpt-6.2-sol stopped at its plan's 5-hour quota budget (partial kept, handoff 11); qwen4-max's monthly plan quota is
exhausted (handoff 13 is the failure). k3.1-pro (handoff 12) and grok-4.7 (handoff 14): **build on it after small fixes**
- the engine repairs of stage 1b are sound; no new engine defect.

| Point | Raised by | Decision |
|---|---|---|
| A recorded class A case digests nothing even when its live answer reads rows | F12-1 | adopted -> stage 2a item 12 |
| A non-frontend case that is not run does not fail the twin | F12-2 | adopted -> item 13 |
| The digest misses objects read only through a filter or an order; a parse failure means "nothing to check" | F14-1 | adopted -> item 14 |
| A validation-answer root and an executable root still run together (F07-4, partly) | k3.1-pro | adopted -> item 15 |

Next: stage 2a (`eck/docs/wp/WP-070-group-by.md`), a Sonnet worker; the four leftovers first.

## Acceptance round 1 (2026-11-24, after stage 2c `3d5e903e58`; brief `handoffs/15`)

Panel without the OpenAI reviewers (another session needs their week): glm-5.4 (handoff 16), k3.1-pro (17), grok-4.7
(18) - all three **HOLD**; deepseek failed on its plan's monthly quota. No reviewer found a wrong answer of the engine.

| Point | Raised by | Decision |
|---|---|---|
| The browser run and a full verification on the merged tree after 2c are missing | F16-1, F17-1, grok | adopted -> stage 3 F |
| An order key the answer does not show is treated as a tie, so reversed groups compare equal | F17-2, F18-1 | adopted -> stage 3 A |
| The zone list rests on four sampled years and is not re-derived by a test | F16-2, F16-6, F17-3, F18-2 | adopted -> stage 3 C (a two-hour margin around every bucket boundary, the list re-derived by a test) |
| The "of the" names of a DATE_TIME assume the database zone is UTC | F16-3 | adopted -> stage 3 C (pinned by a probe or refused) |
| Board sorts end in refusals | F16-4 | partly: E settles the cursor of an unselected order key; SELECT / RATING / DATE / relation sorts and edge ties stay refused (recorded) |
| The byte budget is counted after the store returned the rows | F16-5 | recorded: a streaming read is a store change |
| The report does not name the reference; a regression to "refused" passes green | F16-7 | adopted -> stage 3 B |
| `offsetForRecords` 0.5 | F16-8 | adopted -> stage 3 D |

## Stage 3 and its verification (2026-12-01)

Stage 3 (`c27c1820bb..fa6b427b79`, a Sonnet worker, 2026-11-24) answered round 1: A (a hidden order key is not a tie), B (the report names the reference;
a baseline turns served-to-refused into a failure), C (a two-hour margin around every date bucket boundary of a zone that changes its offset; the names of a
DATE_TIME refused; the zone list re-derived by a test over 2022-2035), D (`offsetForRecords` below 1 refused), F (the browser run). E stays refused.

The supervisor read the engine and tool changes and had the merged tree verified by a fresh run (numbers: `eck/docs/notes/group-by.md`, the last section):
every test of the changed crates, fmt, clippy clean; store-call net, record replay, view twin, first boot as before; **the live twin 500 equal, 263 refused,
0 different, 24/24 frontend; baseline committed (500 cases)**. Two findings of the run:
- the twin's learning of hidden order keys never succeeds, because the reference ignores aliases inside a group's selection; it falls back to exact order (strict);
- the state replay is 88/5: `FindMinimalMetadata.collectionHashes` on the reference lists what its cache holds at the moment (43, 35, 20 names seen), so it is
  no function of the state - a by-design comparison for WP-062 to record.

The ledger was reconciled with this record (every finding since F02 had stayed `proposed`): 63 verified, 2 superseded, 8 wontfix with reasons, 2 implemented
(the second session, not demonstrated because of the drag's write refusal).

Next: acceptance round 2 by the round-1 reviewers (glm-5.4, k3.1-pro, grok-4.7), brief `handoffs/20-claude-acceptance-r2.md`.

## Acceptance round 2 (2026-12-01, after stage 3 and its verification; brief `handoffs/20`)

The round-1 panel: glm-5.4 (handoff 21) **ACCEPT** with follow-ups, k3.1-pro (22) **HOLD**, grok-4.7 (23) **HOLD**. No reviewer found a wrong
answer of the engine; the holds are about the binding text and an unproven premise. The supervisor verified each point.

| Point | Raised by | Decision |
|---|---|---|
| The binding stage 3 F sentence (a dragged card is stored, a second session shows it after it asks again) is unmet; the browser tool hides steps 4-5 as a "known gap" and exits 0 | F22-1 (blocker), F21-1 | **amended deliberately**: the stored move and the second session move to a write-path package (WP-072): the stock `UpdateOneOpportunity` is refused because its selection reaches `calendarEvent.title`, whose true values the import key was not shown - nothing in group-by. The binding text says so (stage 3b); the tool may mark ONLY the checks that need the stored write, by the refusal's name |
| The tool masks every failed check of steps 4-5, also the two that need no write (the card shown in its new column, gone from the old); the committed report holds a second known gap ("Load more") that the committed tool never writes | F21-3 | **adopted**, confirmed: the last commit of stage 3 edited the report by hand (`knownGap` flags and the second entry). Stage 3b: the narrowed exemption, and the report regenerated by the committed tool on the accepted build |
| The two-hour margin rests on an unverified premise (the reference's 2022a rules differ from 2025b by at most an hour) | F23-1 (blocker), F21-4, F21-6, 22-RC3 | **adopted, and the premise is false in a stronger way**: the reference buckets in Postgres (`TO_CHAR(DATE_TRUNC(g, col, Z) AT TIME ZONE Z, 'YYYY-MM-DD')`, `get-group-by-expression.util.ts`, identical in v2.59.3 and v2.60.0) with the database's SYSTEM tzdata, **2026f** (`postgres:16`, Debian `2026f-0+deb13u1`, `--with-system-tzdata`); "2022a" was only the age of the NAME list (`IANA_TIME_ZONES` in twenty-shared). Probe: `America/Mexico_City`, 2023-06-15 05:30Z, DAY -> `2023-06-14` (2026f; 2022a would give the 15th). `tzdata-legacy` is not installed: `US/Alaska` and the like are accepted by the list and unknown to Postgres. Stage 3b: buckets from the reference's own zone data, proved by golden data from its own Postgres; the margin and the unstable list retired |
| The baseline guard: a missing file reads as "none" and a run stays green; a baseline of another reference is reused silently | F21-5 | adopted -> stage 3b |
| The state replay's 88/5: that stage 3 changed nothing of the state path is asserted, not shown | F21-2 | adopted -> stage 3b: the diff of stage 3 listed against the state path; `collectionHashes` compared by design in the state replay (the reason recorded) |
| The five untouched crates' tests and the browser run were not made on the accepted commit | F21-7 | adopted -> stage 3b, final runs |
| `drifted` does not fail the twin | grok (Q2) | not changed: the live reference is the comparison; drift of the frozen recordings is reported, by design |

Next: stage 3b (`eck/docs/wp/WP-070-group-by.md`), a Sonnet worker; then round 3 with the same reviewers.

## Stage 3b (2026-12-02, merged `284ff37691`)

A Sonnet worker (interrupted twice: an API outage, a reboot; every cut-off run started again whole) did items 1 to 5: buckets from the
reference's own tzdata 2026f with golden data from its own Postgres (1,934,000 buckets, 0 different), the drag amended to WP-072 and the
browser tool narrowed, the baseline guard, `collectionHashes` by design; every final run clean, the live twin 519 equal / 0 different, a new
baseline of 519 cases. The supervisor checked the one widening it looked like (weeks starting on SUNDAY / SATURDAY): they were served before
3b by calendar arithmetic, and 3b added a guard near offset changes - against the reference's expression it is the calendar week away from
a change; no golden data covers those two week starts yet (follow-up). Next: round 3, brief `handoffs/24-claude-acceptance-r3.md`.

## Acceptance round 3 (2026-12-02, after stage 3b; brief `handoffs/24`)

glm-5.4 did not answer (its 5-hour window was spent: handoff 25 is the failure); k3.1-pro (26) and grok-4.7 (27) **HOLD**, each on one small
blocker, with every engine finding of round 2 fixed (11 and 10 prior findings marked fixed). No wrong answer of the engine.

| Point | Raised by | Decision |
|---|---|---|
| The browser exemption is keyed to ANY refusal of the write in session 1, not to the drag step's own writes: an earlier refusal could exempt a drag that sent nothing or got an answer | F26-1 (blocker), F27-2 | adopted, fixed by the supervisor (`7eab19c0af`, `groupby-browser-verdict.mjs` `dragRefusal`): only the one step that recorded its writes, every write refused by name; tests for each case; the committed report judged again gives the same verdict |
| Stages item 3 and stage 3 F still carried the old second-session sentence beside the stage 3b amendment | F27-1 (blocker), F26-2 | adopted: both replaced in place |
| A comment named `US/Alaska` as unknown to the database; it goes through the alias map | F26-3 | fixed |

Next: round 4 with the same three once glm-5.4's window is back (brief `handoffs/28`).

## Acceptance round 4 - WP-070 ACCEPTED (2026-12-02; brief `handoffs/28`)

k3.1-pro (handoff 29) **ACCEPT** - both round-3 blockers fixed, one documentation slip (F29-1: the stage 3b text named `US/Alaska` as
unknown to the database; it reaches it through the alias map - corrected; a test already asserts it is served); grok-4.7 (30) **ACCEPT**, no
finding. glm-5.4 accepted in round 2 with follow-ups, all done in stage 3b; its 5-hour window was out for round 3 and it was not asked again.
(Correction to the round-2 table above: `US/Alaska` is served through the alias map; `Japan`, `Cuba` and the other 21 legacy names are the
ones the database does not know.)

**WP-070 is accepted**: the stock frontend's boards and grouped tables are served natively - every group-by answer equal to the reference's
(763 cases: 519 equal, 244 refused by name, 0 different; 24/24 frontend documents), the rest refused by name. Follow-ups, none blocking:
WP-072 (a dragged card's write is stored); golden data for weeks that start on SUNDAY / SATURDAY; the byte budget counted while rows stream
(a store change); the cursor of an unselected order key (stage 3 E); the twin's learning of hidden order keys under their own field names;
`collectionHashes` recorded as by design for WP-062; a relation's sub-field, `viewId` naming a view, `avg` of a quotient that does not
terminate, `countUniqueValues` of an instant or a composite - each refused by name today.
