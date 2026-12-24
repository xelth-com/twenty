# Handoff 22 - Claude: fifth acceptance of eck-sync/v2.74.0

Date: 2026-12-24. Base commit: `b36d0c80c0` (branch `eck-sync/v2.74.0`). You saw `c648b143b4` and said HOLD (`handoffs/21`): F21-1, with F21-2 and F21-3 to be written down.

## Question

Do the fixes close F21-1 to F21-3, and may `eck-sync/v2.74.0` now be merged into `eck`? Read only `eck/`. Do not contact any server.

## Delta since the last review

`git diff 296dc44561 b36d0c80c0 -- eck/crates eck/compat eck/corpus/tools eck/corpus/round`. Four commits change the engine: `8fe61627fc`, `731d1250d1`, `b5ce0749bf`, `6b7b432b4e`. The decision on each finding: the last section of `state.md`.

- **F21-1: you were right, and my brief was wrong.** I wrote that the API does not tell `targetMessage`. It does: the field is a branch of a morph relation, which the page's `fieldsList` leaves out and the metadata API's `fields` has
  (`contract/v2.74.0/permissions/row-rule-fields.json`). So the guard `target-not-told` guarded nothing; it is removed. The engine looks at the row instead: a session's write of a record whose row-rule field is set is refused by name, the other
  rows go by the role, and the key is not held to the rule, as on the reference (`crm-exec/src/access.rs`, `column_of_row_rule`, used in `write.rs`; `crm-perm/src/lib.rs`, `Intrinsics::with_fields`). A write that sets such a field is refused by name for everybody.
- **RC2 and RC4, measured** (`corpus/round/row-rule.sh`, the disposable stack): an attachment on a message and a task and one on no message, a recording on an event and one on none; update, update-many, delete, restore and destroy by five
  callers, ours over an import of that stack against the stack: 100 writes, 61 equal, 39 by name, 0 different (`contract/v2.74.0/permissions/row-rule-twin/report.txt`, a report of the manifest; `docs/notes/v2.74.0-permissions.md`, "The twin of the
  two row rules"). No member write of the attachment on a message is done, here as there. The creates are in `channel-visibility/writes-by-level.json` (600 requests now).
- **F21-2**: adopted, by the same check: a recording on no event goes by the role, and the 45 cases are served again (144 lost now, not 189). Update-many of `callRecording` stays refused by name for every caller: no recording settles it.
- **F21-3 and RC3**: `round.json` has the repository path of every report (`round-manifest.mjs --place`, which fails for one that is not tracked). The state row is `contract/v2.74.0/round/replay-report.json`. The second replay is named in the row of the migrated store.
- **What the first round after these fixes found**, before anything was pushed (`state.md` has both): my fix refused every member write of an attachment, because the gateway's own field list lacks the morph branch too (`served-cases` caught it); and a
  browser lane failed, a view made in one session opened blank in the other. That is a race of the v2.74.0 page, which reads all views again on a view event and puts the answer over its columns; the reference is exposed too, measured on a clone
  (`docs/notes/v2.74.0-browser.md`). Two changes, `crm-gateway/src/state.rs` and `state/write.rs`: a state read overtaken by a view write is made again (after four in a row, the fifth with the view writes held back), and the frames of a view write leave
  150 ms after its commit, in the order of the writes, and are dropped when the streams were closed meanwhile. A reader with no context reviewed the first version; its six points are in `6b7b432b4e`, each with a test (`crm-gateway/tests/view_writes.rs`).
  `view-browser.mjs --loop 20` is a lane of the round now.

## CURRENT invariants claimed

- A request is answered natively as v2.74.0 answers it, or refused by name (`eck_unsupported`), given an import that `crm-import` marked.
- No session writes a record whose row-rule field is set, and no write sets such a field. The reference tells two such rules: `callRecording.calendarEvent`, `attachment.targetMessage`.
- No state answer is older than a view write committed before the answer was ready. The frames of view writes leave after the commit, in the order of the commits; none is sent to a stream opened after a cut.
- Every case served on v2.59.3 is served on v2.74.0, or is one of 144 lost cases with a reason (`docs/notes/v2.74.0-served.md`).
- Unchanged: `crm-migrate` never writes the live store, takes only marked stores, refuses by name what the upgrade touches, and leaves nothing behind on a refusal; sessions, credentials and the journal survive the migration.

## Evidence

One table, one build: `docs/notes/v2.74.0-oracles.md`, commit `6b7b432b4e`, 0 different in every row. RC1, run here: `git diff 6b7b432b4e b36d0c80c0 --stat -- eck/crates eck/compat` is empty, and the hash of the sources made from the commit is the manifest's
`sources_sha256`.

## Known and left open

- As before: card drag and "Load more" of a grouped table (WP-072), side effects around a written record (WP-073), F09-3 (the rows an upgrade gives new ids to are counted, not paired), the lock of a store looked at once, a hidden message or event
  without a participant or a target escaping `rows-hidden`.
- Refused by name or not measured, and said in the notes: update-many of `callRecording`; the many-forms of the parts of an event or a message on a channel.
- The view race: what stays is what the reference has too, an answer that needs longer to reach the page than the frames of a write committed after it was made. The 150 ms lie within what the reference's own frames took (0.1 to 0.3 s); they are a measured figure, not a proof.
- The replay reports name neither store nor reference in their header; the table names both in each row.
- The sessions row and the second replay are of 2026-12-23 and an earlier build; the note says what changed since.

## Questions

- **Q1.** F21-1, F21-2, F21-3: closed, or what is missing? Name the file and line.
- **Q2.** Does the row check, or either gateway change, open a path to a wrong answer, a wrong write, a lost or misordered frame, or a request that never ends?
- **Q3.** Is there a claim in `v2.74.0-oracles.md` or `v2.74.0-browser.md` the evidence does not carry?
- **Q4.** Merge now, or hold? Name what blocks.

Answer by number, under 700 words.
