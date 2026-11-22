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
