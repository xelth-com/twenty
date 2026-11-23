# Handoff 17 - Fable: acceptance round 4 of WP-064 (view editing) - stage 5, the findings of round 3

Date: 2026-11-23. Base commit: the tip of `eck-review` (= `eck`; `08038b9b9c` is the merge of stage 5).

**Where you may read: only under `eck/`.** The upstream product's source (`packages/`) is not in this working copy on
purpose (parts of it are Enterprise-licensed); do not fetch anything outside `eck/` through git either.

## Question

Round 3 (brief `handoffs/13`): two ACCEPT (qwen4-max, grok-4.7), one HOLD (gpt-6.2-sol, `handoffs/14`); k3.1-pro was
out and has not read stage 4 yet. Stage 5 was built from the round-3 findings. Is every finding resolved, did stage 5
introduce a defect, and can WP-064 now be accepted?

**If you did not answer round 3** (k3.1-pro): read brief `handoffs/13-fable-acceptance-round3.md` first - it is the
delta of stage 4 against your round-2 findings (`handoffs/11-kimi-acceptance-r2-kimi.md`) - then this one, and answer
both: your round-2 findings, and the questions below.

## Delta since the last review

Follows: `handoffs/14-codex-acceptance-r3-openai.md` (F14-1..3), `15-claudecode-acceptance-r3-alibaba-claude.md`
(F15-1, F15-2), `16-grok-acceptance-r3-grok.md` (F16-1, F16-2), and the supervisor's judgement in
`eck/collab/wp-064/state.md` ("Acceptance round 3"). The specification of stage 5:
`eck/docs/wp/WP-064-view-editing.md`, "Stage 5". The worker's account with the test that failed before each fix:
`eck/docs/notes/view-editing.md`, "Stage 5: the findings of acceptance round 3". The diff is
`08038b9b9c^1..08038b9b9c` (7 files; Rust: 5 files).

| Part | Findings | What changed | Where |
|---|---|---|---|
| A | F14-1 | `validate_selection` checks each named fragment once per (fragment, type, depth) and reuses the result; a fragment met again while it is being checked is refused as a cycle. A selection nested more than `MAX_SELECTION_DEPTH = 24` levels is refused by name (the recorded documents are 4 to 5 levels deep). | `crm-gateway/src/state/write.rs`; two tests in `crm-gateway/tests/view_writes.rs` (a ten-wide chain that must finish, the depth bound and the cycle) |
| B | F15-1, F16-1 | The keepalive branch looks at the cut flag and the deadline again after its liveness check, as the frame branch does: not even an empty keepalive leaves after the end. | `crm-gateway/src/stream.rs`; two tests with the liveness check paused on the timer branch |
| C | F14-2 | The scan of a document that does not parse skips comments, block strings, strings and numbers: only a name outside them counts as a view mutation. | `crm-gateway/src/state.rs`; a test in `crm-gateway/tests/routing.rs`, with and without an upstream |
| D | F14-3, F15-2, F16-2 | `view-live-twin.mjs --self-check` runs before any target check or directory is made; the comment on `Streams::publish` says an overflowed stream is cut at once. | `corpus/tools/view-live-twin.mjs`, `stream.rs` |

## CURRENT invariants claimed

As in brief 13 (items 1 to 6), with two sharpened:

2. A view mutation is served only when its document is the recorded shape AND its response selection is valid
   against the embedded schema AND no deeper than 24 levels; the check's work is bounded by the number of distinct
   (fragment, type, depth) triples; everything else is refused by name before any store call.
5. A stream sends nothing once its session has ended or its registration has been cut - a frame or a keepalive, also
   when the end comes while a liveness check is in flight; an overflowed stream is cut at once.

## Evidence

- A run by the supervisor on a gateway built from the merged stage 5 tree (every workspace crate cleaned first), no
  upstream, on the non-INDEX table view "All devices": a chain of fragments each spreading the next twice is answered
  in 0.4 to 0.7 s at 10, 16 and 22 levels (no growth with 2^n) and refused by the depth bound at 30 levels in 56 ms;
  forty nested inline fragments are refused by name; a fragment that contains itself is refused; the two invalid
  selections of round 2 are refused; the recorded selection through one fragment is served. 0 stale marks.
- The worker's runs after a clean of every workspace crate: the `crm-gateway` tests (lib 65, identity 14,
  view_writes 16, routing 7, commands 1, frontend 5, native 18, proxy 14, record 11, state 6, writes 5), `fmt`,
  `clippy -D warnings`, the `--self-check` (4 ok, no directory made), the twin against our gateway
  564 / 358 / 126 / 80 / 0.
- **Not run again, by decision:** the browser run and the live twin (their last runs are stage 4's; stage 5 changes
  nothing they exercise: a recorded document still passes the selection check - the twin shows it -, the keepalive
  change only affects a stream that has ended, the scan only a document that does not parse).
- **An incident of this stage:** the worker's first twin run went for three minutes to another worker's gateway on
  the same port (the supervisor's fault: two briefs named one port); it was stopped, the other store copy is
  discarded, and the twin that counts ran on the worker's own gateway, checked by its process id.
- **Still open:** the state replay is 88 equal of 93 on the old base (hash tokens moved on the reference by this
  package's own live runs); a fresh base is being imported by another package.

## Questions

- **Q1.** For each round-3 finding (F14-1 to F14-3, F15-1, F15-2, F16-1, F16-2): resolved, partly, or not - with file
  and line where it is not. (k3.1-pro: and each of your round-2 findings.)
- **Q2.** Did stage 5 introduce a defect: the memo of the selection check (a result reused where the type or the
  depth differs, a cycle no longer caught, a valid recorded document refused); the depth bound (too low for a stock
  document); the keepalive re-check (a live stream ended wrongly, a busy loop); the scan (a real view mutation's
  name missed after an unterminated string or comment, so that an unparseable view write is forwarded)?
- **Q3.** Is the open state replay a reason to hold, or a follow-up to close when the fresh base exists?

Answer by number, findings with file and line, most severe first. A verdict: ACCEPT, ACCEPT WITH FOLLOW-UPS, or HOLD.
