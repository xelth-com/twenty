# Handoff 13 - Fable: acceptance round 3 of WP-064 (view editing) - stage 4, the findings of round 2

Date: 2026-11-23. Base commit: the tip of `eck-review` (= `eck`; `13c6b51043` is the merge of stage 4).

**Where you may read: only under `eck/`.** The upstream product's source (`packages/`) is not in this working copy on
purpose (parts of it are Enterprise-licensed); do not fetch anything outside `eck/` through git either.

## Question

Round 2 ended with two ACCEPT (qwen4-max, grok-4.7) and two HOLD (gpt-6.2-sol, k3.1-pro). Stage 4 was built from the
HOLD findings. Is each round-2 finding resolved, did stage 4 introduce a defect, and can WP-064 now be accepted?

## Delta since the last review

Follows: the round-2 replies `handoffs/09-claudecode-acceptance-r2-alibaba-claude.md`,
`10-codex-acceptance-r2-openai.md`, `11-kimi-acceptance-r2-kimi.md`, `12-grok-acceptance-r2-grok.md`, and the
supervisor's judgement of each finding in `eck/collab/wp-064/state.md` ("Acceptance round 2"). The specification of
stage 4: `eck/docs/wp/WP-064-view-editing.md`, "Stage 4". What the worker did, with the test that failed before each
fix: `eck/docs/notes/view-editing.md`, "Stage 4: the findings of acceptance round 2". The diff is
`13c6b51043^1..13c6b51043` (8 files; Rust: 7 files, +424 / -24).

| Part | Findings | What changed | Where |
|---|---|---|---|
| A | F10-2 | Before any rule is applied the response selection is checked against the schema: a composite has a selection set, a scalar or an enum has none, every selected field exists on its type (also `__typename`), at every level and through fragments; every fragment exists and can apply to its type; no alias, argument or directive below the root. Anything else is refused by name: no store call, no frame. | `crm-gateway/src/state/write.rs`; tests in `crm-gateway/tests/view_writes.rs` (ten invalid documents) |
| A | F09-1 | A document that does not parse (or whose operation cannot be chosen) and that names one of the thirty-three view mutations is refused by name in both modes: never forwarded, never a stale mark. (A directive on a variable definition is such a document: our parser cannot read it.) | `crm-gateway/src/state.rs`; tests in `crm-gateway/tests/routing.rs`, with and without an upstream |
| B | F10-1, F11-1 | After the liveness check returns, the cut flag and the deadline are looked at again before the frame goes out; the liveness check reads the clock after its store lookup. | `crm-gateway/src/stream.rs`, `identity.rs`; a test with a liveness future that can be paused |
| B | F10-4 | An overflowed stream is cut at once and sends nothing it had queued (a changed decision: the old overflow test expected a drain and was changed with it). | `stream.rs` |
| C | F10-3 | The live twin's final proof masks only the hash values of `FindMinimalMetadata` and then requires the before and after reads to be equal as whole documents (order and duplicates count); the path difference stays for the report. A `--self-check` runs the reviewer's two fixtures and two more. | `corpus/tools/view-live-twin.mjs` |

Decided, not built (in the specification): the importer cannot know which workspace it imports, so "rows of one
workspace only" is all it checks (F02-9); `CommitFault` stays compiled in (F09-2, called acceptable by all four); a
task that panics after the commit loses the live announcement like a process that dies there.

## CURRENT invariants claimed

1. With no upstream configured, no request can write the stale mark; with one, only a request that is really forwarded
   does. A document that names a view mutation is never forwarded, whether it parses or not.
2. A view mutation is served only when its document is the recorded shape AND its response selection is valid against
   the embedded schema; everything else is refused by name before any store call.
3. A view write returns OK only if the id of its change is in the mark; after any commit error the mark decides.
4. One writer at a time per process; the permissions of the caller are those of the attempt that writes.
5. A stream sends nothing once its session has ended or its registration has been cut - also when that happens while
   the liveness check of a dequeued frame is in flight; an overflowed stream is cut at once.
6. Recorded but not built: the live announcement of a write is lost when the process (or the task) dies between the
   commit and the publication (reads stay correct); cross-process delivery; an import overlapping a write in a
   shared store.

## Evidence

- A run by the supervisor on a gateway built from the merged stage 4 tree (every workspace crate cleaned first), no
  upstream, on the non-INDEX table view "All devices": `updateView(id: $id, input: $input)` with no selection set and
  with a sub-selection on the scalar `name` are each refused by name and the view keeps its name; the recorded
  selection is served; a directive on a variable definition is refused ("does not parse: it is not served, and not
  forwarded"); the seven documents of round 1 are still refused; 0 stale marks in the log.
- The worker's final runs, each on a fresh store copy, after a clean of every workspace crate: the `crm-gateway`
  tests (lib 63, identity 14, view_writes 14, routing 6, commands 1, frontend 5, native 18, proxy 14, record 11,
  state 6, writes 5); twin against our gateway 564 / 358 / 126 / 80 / 0 (every recorded document passes the new
  selection check); browser 12 gestures, two sessions, every check true, all 13 stock mutations served; live twin 71
  of 71 under the stricter proof (answers, hashes, reads, 156 frame events), nothing left on the reference.
- **An incident, and why the numbers above still stand.** For three hours of this stage two working copies built into
  one cargo target directory, and cargo took the other copy's artefacts for fresh. When it was found, every workspace
  crate was cleaned and the worker redid every result of the stage: the "fails before" runs on the merged sources
  with only the new tests, then the fixes, the tests, clippy, the binary and all three oracles. Nothing obtained
  before the clean is relied on.
- **Still not as expected:** the state replay on the old base store is 88 equal of 93 (the five differ only in hash
  tokens that the stage 3 and stage 4 runs moved on the reference). A fresh base is being imported by another
  package; until it is there, 93 is not shown.

## Questions

- **Q1.** For each round-2 finding (F09-1, F09-2, F10-1 to F10-4, F11-1): resolved, partly, or not - with file and line
  where it is not.
- **Q2.** Did stage 4 introduce a defect: the selection check (a document the stock frontend sends that is now
  refused, or an invalid one still served - through fragments, `__typename`, a list type, an interface); the
  unparseable-document rule (a false refusal of a document that names no view mutation but contains such a word in a
  string); the stream re-check (a frame lost for a live session, a busy loop, a deadline compared wrongly); the cut
  on overflow?
- **Q3.** Is the open state replay (88 of 93 until the fresh base) a reason to hold, or a follow-up to close when the
  base exists?

Answer by number, findings with file and line, most severe first. A verdict: ACCEPT, ACCEPT WITH FOLLOW-UPS, or HOLD.
