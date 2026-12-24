# Handoff 17 - Claude: third acceptance of eck-sync/v2.74.0

Date: 2026-12-24. Base commit: `72831fffb3` (branch `eck-sync/v2.74.0`). The last review saw `8378e46d6b` and said HOLD (`handoffs/15`, `handoffs/16`).

## Question

Do the fixes close your findings, and may `eck-sync/v2.74.0` now be merged into `eck`? Read only `eck/`. Do not contact any server.

## Delta since the last review

`git diff 8378e46d6b 72831fffb3 -- eck/crates eck/compat eck/corpus/tools`. What was decided on each finding: the last section of `state.md`.

- **Rows the key was not shown** (F15-1, F16-3). Measured: it also happens without `NONE`, on a server whose worker has not made the channel rules. `crm-import/src/hidden.rs` refuses to mark
  a store in which a shown row names one that was not. The evidence: `contract/v2.74.0/channel-visibility`, the argument: `docs/notes/v2.74.0-permissions.md`, "Channels".
- **A wrong answer, found while probing F16-8.** An update of a `calendarEventParticipant`, `calendarEventTarget` or `callRecording` by a role without the right was told "Record is not editable". The reference
  does it where the caller sees the calendar channel. Now refused by name (`role-else-unsettled`, `crm-perm/src/enforce.rs`).
- **F16-8**: a create that points at a missing record of an unreadable object gets the recorded refusal, as the reference gives it (`crm-exec/src/write.rs`, `prepare_create`).
- **F15-4, F16-4**: every command of the hop was read (`docs/upstream/21`). `UPGRADE_INPUTS` has four more types; a type without seed rows whose stored fields the upgrade changes is refused.
- **F16-1**: the store-call net runs on v2.74.0 and is part of the round.
- **F15-2, F16-2**: the live twin runs on a store imported from the clone it is compared with. Its tool no longer takes a collection the reference lists for the first time for a moved one
  (`movedSince`, checked by `--self-check`).
- **F15-5, F16-5**: `contract/v2.74.0/round.json` names the build, and the hash, time and exit code of every report.
- **F16-6, F16-7**: the tools' default release, a case not asked, refusals only the new release gives.
- **F15-3**: rejected. v2.59.3 refuses the same inputs by name; the header that said otherwise is corrected.

## CURRENT invariants claimed

- A request is answered natively as v2.74.0 answers it, or refused by name (`eck_unsupported`), given an import that `crm-import` marked.
- Every case served on v2.59.3 is served on v2.74.0, or is one of 144 lost cases with a reason (`docs/notes/v2.74.0-served.md`).
- `crm-migrate` never writes the live store, takes only marked stores, refuses by name when the workspace wrote what the upgrade touches, reads or reshapes, and leaves nothing behind on a refusal, or says what it could not remove.
- Sessions, credentials and the journal survive the migration, and a session opened before works after it.

## Evidence

One table, one build: `docs/notes/v2.74.0-oracles.md`.

## Known and left open

- Card drag and "Load more" of a grouped table are refused by name (WP-072), side effects around a written record are missing (WP-073); both as on v2.59.3.
- A hidden message or event without a participant or a target escapes `rows-hidden`. The seeded workspace has none.
- F09-3 stays open: the rows an upgrade gives new ids to (K5: 98 content items, 132 view rows, 14 roots) are counted on both sides, not paired (`docs/notes/v2.74.0-state.md`).
- The lock of a store is looked at once, before the copy; the runbook says to stop the gateway first.
- `renewToken` is refused by name on both releases. The frontend does not call it.
- The cases not compared are listed with reasons.

## Questions

- **Q1.** For each finding you raised: closed, or what is missing? Name the file and line.
- **Q2.** Do the new refusals open a path to a wrong answer, a wrong write or a lost row?
- **Q3.** Is there a claim in `v2.74.0-oracles.md` the evidence does not carry?
- **Q4.** Merge now, or hold? Name what blocks.

Answer by number, under 700 words.
