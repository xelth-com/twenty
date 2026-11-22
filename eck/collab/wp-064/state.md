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
