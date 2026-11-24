# WP-064 - the council's record

## Acceptance round 1 (2026-11-22, panel 28c5a35c: gpt-6.2-sol, k3.1-pro, qwen4-max, grok-4.7)

Verdict of all four: **HOLD**. The supervisor's judgement, each finding verified before it was adopted:

| Group | Findings | Decision | How it was verified |
|---|---|---|---|
| A. A view mutation in a root fragment, a JSON batch, or any forwarded-class `/metadata` mutation with no upstream marks the stored state stale; every state read is then refused until a new import | F02-1, F03-1, F04-1, F05-1, F05-3 | **adopted, blocker** | a run on a scratch gateway (no upstream): the fragment document and the stock `createOneField` each wrote the stale mark; the next `getViews` was refused |
| B. The native route reads the rule's inputs from the variables by name without requiring that the document binds every argument and declares the recorded types | F02-2 | **adopted, blocker** | read: `crm-gateway/src/state/write.rs:188-198` checks only the arguments that are present; the fix must start from a failing test |
| C. A commit error that is not a conflict is a `Fault`: refused, no swap, no frames, though the commit may have landed | F02-3, F03-2, F04-2, F05-2 | **adopted** | read: `write.rs:297-315`, `standalone.rs:1122`, `1484` |
| D. No test has two writers racing; the `Moved` retry is tested only on an idempotent rename | F03-5, F04-3, F04-5 | **adopted** | read: `crm-store/tests/state.rs:424`, `crm-gateway/tests/view_writes.rs:541` |
| E. The caller's permissions are computed once, before the lock, and reused on every retry | F02-4 | **adopted** | read: `write.rs:137` |
| F. Every stream of the workspace receives every view event, whatever objects its subscriber may read; the reference's behaviour is not observed | F02-6, F03-4 | **adopted as "unsettled"**: observe first; until then such a stream is closed instead of fed or silently skipped | `eck/docs/upstream/14-view-writes-observed.md:814-820` leaves it open |
| G. A revoked or expired session can still receive queued frames | F02-7 | **adopted** | to be shown by a failing test |
| H. The guard of an evicted stream can unregister a new stream that reused its id | F02-8 | **adopted** | to be shown by a failing test |
| I. Neither the importer nor the write guard checks that a view row belongs to the workspace | F02-9 | **adopted** (fail closed) | read |
| J. The live twin can exit 0 without its final comparison | F02-10 | **adopted** | read |
| K. The importer and the reader accept a duplicate collection name, a missing control record, counts that differ from the mark, REST rows without an id or with one twice | F02-11, F02-12, F03-6 | **adopted** (fail closed) | read |
| L. A row removed and put again in one write would get a new `ord` | F04-4 | **adopted as a check**: prove no rule emits it, or fix it | - |
| M. An import that overlaps a view write | F02-5, F03-3 | **not reachable today**: a second process cannot open the embedded store while a gateway holds it; a requirement of a shared-store mode | a run: `eck-crm key list` on the running demonstration's store fails with os error 33 |

Known and kept: a process that dies between the commit and the publication loses the live announcement (reads stay correct); a replay of
stored events to streams belongs to the live-updates phase.

Next: stage 3 of WP-064 (`eck/docs/wp/WP-064-view-editing.md`, "Stage 3"), then acceptance round 2 with the same four reviewers.

## Acceptance round 2 (2026-11-23, after stage 3 `2982118be8`; brief `handoffs/06`)

Launched with `--mode fork` first: only qwen4-max could fork (the gpt-6.2-sol thread was too large to replay, the kimi engine has no
fork, grok was not started). The three were launched again with new threads; the brief names their round-1 replies.

| Reviewer | Verdict | New findings |
|---|---|---|
| qwen4-max (handoff 09) | ACCEPT, with follow-ups | F09-1 minor, F09-2 note |
| gpt-6.2-sol (handoff 10) | HOLD | F10-1, F10-2 blockers; F10-3, F10-4 major |
| k3.1-pro (handoff 11) | HOLD | F11-1 blocker (the same as F10-1); F09-1 called open |
| grok-4.7 (handoff 12) | ACCEPT | none |

All four call every round-1 finding of their own resolved, or resolved for the supported single-process mode. The supervisor's
judgement of the new ones:

| Finding | Decision | How it was verified |
|---|---|---|
| F10-2: an invalid response selection is served and written | **adopted, blocker** -> stage 4 part A | a run on a gateway built from stage 3: `updateView(...)` with no selection set answered `{"updateView":{}}` and renamed the view; a sub-selection on the scalar `name` was served and renamed it too |
| F10-1, F11-1: a frame can leave after a cut or an expiry that happens during the in-flight liveness check | **adopted** -> stage 4 part B | read: `crm-gateway/src/stream.rs` checks the cut flag before the await only; `identity.rs` takes the time before the lookup |
| F10-4: an overflowed stream still drains its queue after an invalidation of the workspace | **adopted** -> stage 4 part B: an overflowed stream is cut at once | read |
| F10-3: the live twin's final proof passes a reorder and a duplicate as "expected" | **adopted** -> stage 4 part C | the reviewer ran both fixtures against the comparator |
| F09-1: a directive on a variable definition is served and written | **rejected as stated** | a run: the document is refused (our parser cannot read it), the view keeps its name; grok reads the same from the parser's grammar. Stage 4 pins it by a test in both modes and refuses an unparseable document that names a view mutation |
| F09-2: `CommitFault` is compiled into the store | **kept as it is** | all four call it acceptable: one-shot, `None` by default, set only by tests |
| F02-9 "partly": the importer accepts a consistently foreign snapshot | **decided**: the key's workspace IS the import; the importer can only require one workspace | - |
| the state replay is 88 of 93 | **explained, not accepted as final**: 93 is expected again on the base WP-070 stage 1 imports | the five differ in `collectionHashes[i].hash` only |

Next: stage 4 (`eck/docs/wp/WP-064-view-editing.md`, "Stage 4"), then acceptance round 3 - with new threads (`--mode new`).

## Acceptance round 3 (2026-11-23, after stage 4 `13c6b51043`; brief `handoffs/13`, new threads)

k3.1-pro was out (its plan's usage limit, back at 13:01) and is asked then with the same brief; the package is not called accepted
before its reply.

| Reviewer | Verdict | New findings |
|---|---|---|
| gpt-6.2-sol (handoff 14) | HOLD | F14-1 blocker; F14-2, F14-3 minor; and the state replay not yet 93 on a fresh base |
| qwen4-max (handoff 15) | ACCEPT | F15-1 minor, F15-2 note |
| grok-4.7 (handoff 16) | ACCEPT | F16-1 minor, F16-2 note |

All three call every round-2 finding resolved. The supervisor's judgement of the new ones:

| Finding | Decision | How it was verified |
|---|---|---|
| F14-1: the selection check enters a named fragment once per path - exponential work on a fragment graph with shared descendants, before the caller's permissions are computed | **adopted** -> stage 5 part A, together with a bound on the nesting depth | read: `crm-gateway/src/state/write.rs`, `validate_selection` pushes every spread not on the current path and remembers nothing |
| F15-1, F16-1: one empty keepalive can leave after the end (the timer branch has no second look) | **adopted** -> stage 5 part B | read: `stream.rs`, the timer branch |
| F14-2: a view mutation's name in a string or a comment of an unparseable document makes it refused | **adopted** -> stage 5 part C (a refusal by name is never a wrong answer, but the rule should read names only) | read |
| F14-3: `--self-check` checks the target and makes the output directory first | **adopted** -> stage 5 part D | read |
| F15-2, F16-2: the comment on `Streams::publish` describes the old drain | **adopted** -> stage 5 part D | read |
| the state replay is 88 of 93 on the old base | **open** until the fresh base of WP-070 stage 1 exists and shows 93 | - |

Recorded for the hardening before any non-loopback use: a maximum body size and nesting depth before a document is parsed (the
parser itself recurses).

Next: stage 5 (`eck/docs/wp/WP-064-view-editing.md`, "Stage 5"), then the reviewers who held (gpt-6.2-sol, and k3.1-pro with brief 13
plus the stage 5 delta) read it again.

## Acceptance round 4 (2026-11-23, after stage 5 `08038b9b9c`; brief `handoffs/17`)

gpt-6.2-sol (handoff 18): **HOLD**. Every round-3 finding resolved (F14-3 partly). New: F18-1 (called a blocker: the scan of an
unparseable document skips a bare line end after a backslash in an unterminated string, so a view mutation's name on the next line
can be missed and the document forwarded - a routing invariant, no execution on the reference shown), F18-2 minor (the first two
chunks of a stream are sent without the cut and deadline check; older than stage 5). The supervisor adopted all three into stage 6
(`eck/docs/wp/WP-064-view-editing.md`, "Stage 6"): read in `crm-gateway/src/state.rs` (the backslash branch advances two bytes) and
`stream.rs` (`Step::Comment`, `Step::Next`). The evidence gate stays: the state replay 93 / 0 / 0 / 0 on the fresh base, with the
merged build, before any further run writes to the reference. k3.1-pro is asked after 13:01 with brief 17.

## The evidence gate of round 4: the state replay on the fresh base (2026-11-23, 12:04 to 12:16)

Run by the supervisor: a copy of `wp070-store` (records imported 06:55 to 07:25, the state imported again until 11:22:56, nothing
writing to the reference since), a gateway built from the merged stage 5 tree (`08038b9b9c`, every workspace crate cleaned before
the build), a key issued in the copy with the Admin role, `native-state-replay.mjs` against the reference and that gateway:
**93 equal, 0 refused, 0 forwarded, 0 different** (`FindMinimalMetadata.views` compared as sets: 5 lists, 395 rows). The copy, the
gateway and the key were removed afterwards; the log is kept outside the repository.

All work stopped at about 12:30 that day (the account's usage limit) and resumed on 2026-11-24 at 09:00.

## Acceptance round 5 (2026-11-24, after stage 6 `03911f10f3`; brief `handoffs/19`)

| Reviewer | Verdict | New findings |
|---|---|---|
| gpt-6.2-sol (handoff 20) | **ACCEPT** | F20-1, F20-2 minor |
| k3.1-pro (handoff 21) | **ACCEPT** (with follow-ups) | none |

With qwen4-max and grok-4.7 (ACCEPT in round 3, their minor findings closed in stage 5) **all four reviewers have accepted WP-064.**
The evidence gate is called met by both; k3.1-pro notes that the state replay ran on the merged stage 5 tree, not stage 6 (stage 6
does not touch state reads) - the verification run on the merged tree of 2026-11-24 repeats it.

Follow-ups, none blocking, carried in the work plan:
- F20-1: the no-upstream batch assertion of `a_backslash_before_a_line_end_does_not_hide_the_next_line` should require the
  refusal to name the view mutation.
- F20-2: a subscription authenticated before a sign-out and registered after its sweep can still send the two empty opening
  chunks; revalidate the session after registering.
- From earlier rounds, recorded and not built: a process or task that dies between the commit and the publication loses the live
  announcement; cross-process delivery and an import overlapping a write in a shared store; the generated-id comparison in the
  retry fixture; `CommitFault` behind a cargo feature; a maximum body size and nesting depth before a document is parsed.

Five rounds, three fix stages after the first hold (stages 3 to 6), 47 findings in the ledger.
