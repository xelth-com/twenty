# Handoff 01 - Fable: acceptance of WP-064 (view editing served natively)

Date: 2026-11-22. Base commit: `19ac6e470d` (branch `eck-review` = `eck`). The package is the merge `ea243827bd`
(range `ea243827bd^1..ea243827bd`: 38 Rust files, +8,489 / -244, plus tools, recordings and notes).

**Where you may read: only under `eck/`.** This working copy is sparse on purpose: the upstream product's source
(`packages/`) is not in it, because parts of it are Enterprise-licensed and this engine is written without ever
opening them. Do not fetch anything outside `eck/` through git either (`git show`, `git cat-file`, a checkout).

## What this is

A fork of Twenty CRM whose engine (Rust + SurrealDB `=4.0.1`, under `eck/`) serves Twenty's stock frontend with no
Node, Postgres or Redis. Its law: **serve or refuse** - an answer equals what the reference server was recorded to
answer, or the request is refused by name (`eck_unsupported`); a wrong answer is the only failure. WP-064 lets a user
edit views (columns, table and board views, filters, sorts, groups): seventeen GraphQL mutations.

## Question

Can WP-064 be accepted as done: is the write path correct under concurrency and failure, is "serve or refuse" kept on
every input path, and do the oracles prove what the work plan claims (`eck/docs/WORKPLAN.md`, row `WP-064`)?

## Delta since the last review

First review of this task. No outside reviewer has seen any of it; the supervisor reviewed the store write and the
gateway route himself (stage 2b-2) and found nothing.

## CURRENT invariants claimed

1. **State format 2.** Views are flat rows (`crm_state_view_row`: kind, row id, `ord`, text) plus one control record
   (hash tokens, `next_ord`) and a mark (`generation`, `revision`, counts). A store of format 1 is refused at start.
   A row's `ord` is given at creation and never moves; the order of a view's children is not contract (decided:
   `eck/docs/wp/WP-064-view-editing.md`, "decisions after 2b-3b").
2. **One write = one transaction** (`crm-store/src/standalone.rs`, `write_state_change`; types in
   `crm-store/src/state.rs`): under the store's `apply_lock` it reads the mark, compares generation AND revision with
   what the caller built on, writes the rows, the control, the events and the mark with `revision + 1`. A mismatch or a
   `TransactionConflict` is `StateWriteError::Moved`; everything else is `Fault` (`classify_state_errors`).
3. **The gateway** (`crm-gateway/src/state/write.rs`, `state.rs`): view mutations are serialised by one lock; the write
   runs in a spawned task so that a dropped request cannot stop it half way; per attempt it applies the pure rule
   (`crm-views/src/apply.rs`) to the in-memory state, projects the answer, writes, swaps the in-memory state, then
   publishes the frames. `Moved` -> reload and apply again, at most `MAX_ATTEMPTS = 4`, then refused by name. `Fault`
   -> refused by name. The in-memory state is never ahead of the store; `current()` reloads when the stored generation
   or revision differs.
4. **Streams** (`crm-gateway/src/stream.rs`): one bounded channel per event stream; frames are published only after
   the commit; a full channel closes that stream alone.
5. **Serve or refuse:** one root per document; a document mixing a view mutation with anything else, a mutation shape
   no recording shows, the first override on an INDEX view, an UNLISTED view - refused by name. Who may: decided from
   the caller's role flags and readable objects as the reference was observed (`compat/view-rules.json`, derived from
   recordings by `corpus/tools/derive-view-rules.mjs`, never edited by hand).
6. No `unsafe`; no `unwrap` / `expect` / indexing on outside data; no secret in a log or an error.

## Evidence (numbers of the final build, each on a fresh store copy)

- `eck/docs/notes/view-editing.md` - sections "Stage 2b-1" .. "Stage 2b-4": how each oracle runs and what it gave.
- State replay 93 equal of 93; record replay 390 equal, 92 unsupported, 2 different (a known drift); twin against
  our gateway (`corpus/tools/view-twin.mjs`) 564 sent, 358 equal, 126 refused by name, 80 not compared, 0 different;
  live twin of a 71-step gesture plan against the reference (`view-live-twin.mjs`) 71 of 71 equal in answers, hashes,
  state reads and 156 frame events; a browser run with a second session (`view-browser.mjs`), 12 gestures, no reload.
- Tests: `crm-store/tests/state.rs` (the transaction; a stale revision and a stale generation are refused and change
  nothing - tested one after the other, **no test has two writers racing**), `crm-gateway/tests/view_writes.rs` (6),
  `crm-gateway/src/stream.rs` (8), `crm-state/tests/views_state.rs`, `crm-views` (the rule against 564 recorded cases).

## Known and decided - not findings

The first override on an INDEX view is refused; a board shows no cards (`<plural>GroupBy` refused by name - the next
package); on a second screen with the same view open a saved filter shows as an unsaved difference (the events equal
the reference's; not compared with the reference in a browser); the gateway died once on Windows error 1450 under
memory pressure; the engine listens on loopback only (identity follow-ups in `eck/docs/notes/identity.md`).

## Questions

- **Q1.** Is there an interleaving that yields a wrong answer, a lost or doubled event, or an in-memory state that
  differs from the store: two gateway processes on one store; an import (`crm-import`) while a write is in flight; a
  crash or a `Fault` between the commit and the swap or the publish; a client that disconnects mid-write; a `Moved`
  retry whose answer carries server-made ids from an earlier attempt?
- **Q2.** Is the classification right: can a failure that left the transaction PARTLY applied, or one whose outcome is
  unknown (a timeout after the commit was sent), be reported as `Moved` or `Fault` and then retried or refused wrongly?
- **Q3.** Is there an input that reaches a guess instead of a refusal: aliases, fragments, variables with defaults,
  a batched array, `@skip` / `@include`, the same mutation twice in one document, an id of another workspace or of a
  view the caller may not see?
- **Q4.** Streams: can a frame reach a session that may not see it (another workspace, an object the subscriber may
  not read); can two commits publish out of order; what does a slow or dead subscriber cost the writer?
- **Q5.** What do the oracles NOT show that the work plan's row claims or implies? Name the missing test first.
- **Q6.** Is anything in the format-2 state, the importer (`crm-state/src/viewimport.rs`) or the hash tokens unsafe to
  build the next package on?

Answer by number, findings with file and line, most severe first. A verdict: ACCEPT, ACCEPT WITH FOLLOW-UPS, or HOLD.
