# Handoff 14 - Claude: second acceptance of eck-sync/v2.74.0

Date: 2026-12-23. Base commit: `82f3292175` (branch `eck-sync/v2.74.0`). The last review saw `0a37f4599d` and said HOLD (`handoffs/12`, `handoffs/13`).

## Question

Do the fixes close your findings, and may `eck-sync/v2.74.0` now be merged into `eck`? Read only `eck/`. Do not contact any server.

## Delta since the last review

`git diff 0a37f4599d 82f3292175 -- eck/crates eck/compat eck/corpus/tools`. What was decided on each finding: the last section of `state.md`.

- **A wrong write, found by your F12-3.** A create that points at a record of an object the role cannot read was made; v2.74.0 refuses it. Now one create with nothing
  else wrong gets the recorded refusal, every other kind of write in that situation is refused by name (`crm-perm/src/enforce.rs` clause 9, `crm-exec/src/write.rs`).
- **`crm-migrate`**: refuses a store an engine holds, a native change on a type an upgrade command reads (`UPGRADE_INPUTS`), a kept view value that names something removed.
- **Found while carrying real sessions**: `eck-crm user set-password` after the import made the store look like another seed and the migration refused it. `SeedRecord::same_seed`
  (`crm-store/src/seed.rs`) leaves that step out.
- A column label folds JavaScript's white space.
- No engine change for F12-9 / F13-1. The argument is in `docs/notes/v2.74.0-permissions.md`, "Channels": attack it.

## CURRENT invariants claimed

- A request is answered natively as v2.74.0 answers it, or refused by name (`eck_unsupported`).
- Every case served on v2.59.3 is served on v2.74.0, or is one of 141 lost cases with a reason (`docs/notes/v2.74.0-served.md`).
- `crm-migrate` never writes the live store, refuses by name when the workspace wrote what the upgrade touches or reads, and leaves nothing behind on a refusal, or says what it could not remove.
- Sessions, credentials and the journal survive the migration, and a session opened before works after it.

## Evidence

One table, one build: `docs/notes/v2.74.0-oracles.md`. Migration and sessions: `docs/notes/v2.74.0-state.md`.

## Known and left open

- Card drag and "Load more" of a grouped table are refused by name (WP-072), side effects around a written record are missing (WP-073); both as on v2.59.3.
- The lock of a store is looked at once, before the copy. A gateway started during the copy is not noticed; the runbook says to stop it first.
- `renewToken` is refused by name on both releases. The frontend does not call it.
- 126 permission cases and 78 view cases are not compared; both are listed with reasons.

## Questions

- **Q1.** For each finding you raised: closed, or what is missing? Name the file and line.
- **Q2.** Do the new refusals and `same_seed` open a path to a wrong answer, a wrong write or a lost row?
- **Q3.** Is there a claim in `v2.74.0-oracles.md` the evidence does not carry?
- **Q4.** Merge now, or hold? Name what blocks.

Answer by number, under 700 words.
