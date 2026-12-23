# Handoff 10 - Claude: may eck-sync/v2.74.0 be merged into eck

Date: 2026-12-23. Base commit: `0a37f4599d` (branch `eck-sync/v2.74.0`). What it replaces: `eck` at `1328902bc7` (release v2.59.3).

## Question

Can `eck-sync/v2.74.0` be merged into `eck`, so that the engine's release becomes upstream v2.74.0? The merge is step 7 of
`eck/docs/wp/WP-071-upstream-v2.65.1.md` ("Binding", points 1 to 3, are the terms). The owner moved the target from v2.65.1 to v2.74.0 on 2026-12-22.
Read only `eck/`. Do not contact any server. Find what is wrong or unproven; do not restate what is right.

## Delta since the last review (framing round 2, `state.md`)

The migration was built as decided there (substitute and carry), then everything was measured again on v2.74.0: contract, corpus, permission matrix,
group-by, view writes. View writes the new frontend sends were recorded and are served.

## CURRENT invariants claimed

- A request is answered natively as v2.74.0 answers it, or refused by name (`eck_unsupported`). Never a guessed answer.
- Every case served on v2.59.3 is served on v2.74.0, or its loss is a changed answer of the reference (`docs/upstream/20-v2.74.0-changed-answers.md`).
- `crm-migrate` never writes the live store, refuses by name when the workspace wrote what the upgrade touches, and leaves nothing behind on a refusal.
- An imported view field has no `applicationId`; it is taken to be its view's (`crm-views/src/apply.rs`, `own_view_field`). Destroying, or changing the
  related field of, a column of another application is refused by name.

## Where to look

| What | Where |
|---|---|
| migration | `eck/crates/crm-migrate/src`, evidence `eck/contract/v2.74.0/store-migration`, `eck/docs/notes/v2.74.0-state.md` |
| view writes | `eck/crates/crm-views/src/{apply,rules,rows}.rs`, `eck/crates/crm-state/src/viewstate.rs`, `eck/compat/view-rules.json`, `eck/contract/v2.74.0/view-writes` |
| permissions | `eck/crates/crm-perm/src`, `eck/docs/notes/v2.74.0-permissions.md` |
| group-by | `eck/crates/crm-core/src/group_by` |
| ported functions | `eck/crates/crm-port/src`, `eck/docs/notes/v2.74.0-port-golden.md` |
| browser | `eck/docs/notes/v2.74.0-browser.md` and its reports |

The engine's difference: `git diff 1328902bc7 0a37f4599d -- eck/crates eck/compat`.

## Evidence (mine, not checked by anyone else)

| Oracle | Result |
|---|---|
| workspace tests, clippy, fmt | 2,050 passed, 0 failed; clean |
| state replay against the pinned v2.74.0 | 92 of 92 equal |
| record reads of five callers | 624: 430 equal (90 of them but for our cursors), 194 refused by name, 0 different |
| permission cases | 5,558, 0 different |
| write twin with read-back | 1,401 operations: 1,206 equal, 195 refused by name, 0 different |
| group-by twin | 813: 555 equal, 258 refused by name, 0 different |
| view writes over HTTP | 603: 412 equal, 113 refused by name, 78 not compared, 0 different; live twin of 71 gestures, 0 different |
| edited store migrated, against upstream's own upgrade of the same edits | 0 findings after one fix; five refusals by name leave nothing behind |
| browser on the new frontend, no Node | first boot on the migrated store; 12 view gestures; 7 board steps, 8 checks exempt |

The live view twin, the write twin, the record reads and the group-by twin ran before the last change of `crm-views` and `crm-state` (commit `eba782cb7f`); the
tests, the state replay, the recorded view writes and the browser runs after it.

## Known and left open

- Dragging a card is refused by name (`UpdateOneOpportunity`, WP-072) and "Load more" of a grouped table too; both as on v2.59.3.
- Not recorded on v2.74.0, so refused or not claimed: REST rows, edits of columns of standard views beyond the six INDEX cases, who may see messages and
  calendar events when channels are not shared, the operand `IS_BETWEEN`, the new selected-fields parser.
- Native record writes do not make the reference's side effects around the record (cascades to targets, timeline activities): WP-073, older than this work.
- The ledger still shows the 46 framing findings as proposed; what was decided on each is in `state.md`. I have not moved them.

## Questions

- **Q1.** Is there an input for which the engine gives a wrong answer or a wrong write on v2.74.0, rather than a refusal? Name the code and the input.
- **Q2.** Can `crm-migrate` lose or silently change something a workspace wrote? Name the row and the path.
- **Q3.** Which claim in the evidence table does the evidence not carry?
- **Q4.** Merge now, merge after named fixes, or hold? Say which findings block.

Answer by number, under 900 words. A finding needs a file and line.
