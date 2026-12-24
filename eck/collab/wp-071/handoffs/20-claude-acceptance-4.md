# Handoff 20 - Claude: fourth acceptance of eck-sync/v2.74.0

Date: 2026-12-24. Base commit: `296dc44561` (branch `eck-sync/v2.74.0`). You saw `3bde197f2b` and said HOLD (`handoffs/18`): RC1, and F18-1. The other reviewer accepted with findings (`handoffs/19`).

## Question

Do the fixes close your findings, and may `eck-sync/v2.74.0` now be merged into `eck`? Read only `eck/`. Do not contact any server.

## Delta since the last review

`git diff 3bde197f2b 296dc44561 -- eck/crates eck/compat eck/corpus/tools eck/corpus/round`. The decision on each finding: the last section of `state.md`.

- **RC1**: `git diff a3356e2093 3bde197f2b -- eck/crates eck/compat` was empty. The engine has changed since, so every oracle ran again, on `fc39f841ec`. `round.json` now also has `sources_sha256`, which you can make from the commit (the command is in the head of `corpus/tools/round-manifest.mjs`), and every report it names is committed.
- **F18-1**, measured: 576 write requests of five callers on rows that hang on an event or a message, by what the caller sees of it (`contract/v2.74.0/channel-visibility/writes-by-level.json`, tool `corpus/tools/channel-writes.mjs`).
  Participants and targets: the role decides, as the engine did. `callRecording`: you were right, the engine would have allowed writes the reference refuses. Every write of it is refused by name now (`derive-enforcement.mjs`, from the row rule the reference itself tells).
- **Found with it**: an `attachment` of a message is writable by no member, and the API does not tell that it has one. `crm-import` refuses to mark a store with an attachment that names no record (`target-not-told`, `crm-import/src/hidden.rs`).
- **F19-1, F19-3**: `rows-hidden` covers the objects of the mark a run extends, `crm-migrate` checks the upgraded seed itself, and a carried row that names a deleted one is refused (`crm-migrate/src/gate.rs`, `check_deleted`).
- **F18-4**: an update the role refuses still checks its targets. **F18-2, F18-3, F18-5, F18-6** and the rest of `handoffs/19`: texts, manifest, tools.

## CURRENT invariants claimed

- A request is answered natively as v2.74.0 answers it, or refused by name (`eck_unsupported`), given an import that `crm-import` marked.
- Every case served on v2.59.3 is served on v2.74.0, or is one of 189 lost cases with a reason (`docs/notes/v2.74.0-served.md`); 45 of them are the writes of `callRecording`.
- `crm-migrate` never writes the live store, takes only marked stores, refuses by name when the workspace wrote what the upgrade touches, reads, reshapes or deletes the target of, and leaves nothing behind on a refusal, or says what it could not remove.
- Sessions, credentials and the journal survive the migration, and a session opened before works after it.

## Evidence

One table, one build: `docs/notes/v2.74.0-oracles.md`. Two reports were made again on the same binary after the lanes; the note says why.

## Known and left open

- Card drag and "Load more" of a grouped table are refused by name (WP-072), side effects around a written record are missing (WP-073); both as on v2.59.3.
- A hidden message or event without a participant or a target escapes `rows-hidden`. The seeded workspace has none.
- The create of a `callRecording` on an event by a key was not asked; it is refused by name like the rest.
- F09-3 stays open: the rows an upgrade gives new ids to (K5) are counted on both sides, not paired.
- The lock of a store is looked at once, before the copy; the runbook says to stop the gateway first.

## Questions

- **Q1.** For each finding you raised: closed, or what is missing? Name the file and line.
- **Q2.** Do the new refusals open a path to a wrong answer, a wrong write or a lost row? Is there another object whose rows hang on an event or a message and whose writes were not measured?
- **Q3.** Is there a claim in `v2.74.0-oracles.md` the evidence does not carry?
- **Q4.** Merge now, or hold? Name what blocks.

Answer by number, under 700 words.
