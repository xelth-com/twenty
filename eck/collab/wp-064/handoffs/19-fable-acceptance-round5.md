# Handoff 19 - Fable: acceptance round 5 of WP-064 (view editing) - stage 6, and the evidence gate

Date: 2026-11-24. Base commit: the tip of `eck-review` (= `eck`; `03911f10f3` is the merge of stage 6).

**Where you may read: only under `eck/`.** The upstream product's source (`packages/`) is not in this working copy on
purpose (parts of it are Enterprise-licensed); do not fetch anything outside `eck/` through git either.

## Question

Can WP-064 now be accepted? Round 4 (gpt-6.2-sol, `handoffs/18`) held on three small things and one evidence gate;
stage 6 was built from them and the gate was run. qwen4-max and grok-4.7 accepted in round 3.

**If your last reply was in round 2** (k3.1-pro, `handoffs/11-kimi-acceptance-r2-kimi.md`): three stages have been
merged since. Read the deltas in order - `handoffs/13-fable-acceptance-round3.md` (stage 4, built from your F11-1 and
the other round-2 findings), `handoffs/17-fable-acceptance-round4.md` (stage 5), then this one - and answer for your
round-2 findings as well as the questions below.

## Delta since the last review

Follows: `handoffs/18-codex-acceptance-r4.md` (F18-1, F18-2, F14-3 "partly", and the state-replay gate) and
`eck/collab/wp-064/state.md` ("Acceptance round 4" and "The evidence gate of round 4"). The specification of stage 6:
`eck/docs/wp/WP-064-view-editing.md`, "Stage 6". The worker's account: `eck/docs/notes/view-editing.md`, "Stage 6".
The diff is `03911f10f3^1..03911f10f3` (5 files; Rust: 3 files, about +110).

| Part | Findings | What changed | Where |
|---|---|---|---|
| A | F18-1 | In the scan of a document that does not parse, a backslash before LF or CR no longer skips it: a line end ends an ordinary string whatever stands before it (LF, CR and CRLF alike); block strings and comments keep their rules. | `crm-gateway/src/state.rs`; `crm-gateway/tests/routing.rs` (`a_backslash_before_a_line_end_does_not_hide_the_next_line`: single requests and batch members, with and without an upstream) |
| B | F18-2 | The cut and deadline check runs before every chunk of a stream, the opening comment and the first empty `next` included. | `crm-gateway/src/stream.rs`; two tests (cut, and deadline, before the first poll and between the first two chunks) |
| C | F14-3 | `view-live-twin.mjs` loads `perm-lib.mjs` by a dynamic import after `--self-check`, so the self-check runs in every environment; a real run still stops on the library's guard. | `corpus/tools/view-live-twin.mjs` |
| gate | - | **The state replay on the fresh base: 93 equal, 0 refused, 0 forwarded, 0 different.** A copy of the base imported on 2026-11-23 (records, then the state again until 11:22, nothing writing to the reference since), a gateway built from the merged stage 5 tree, `native-state-replay.mjs` against the reference and that gateway, run by the supervisor at 12:04 to 12:16. | `eck/collab/wp-064/state.md` |

## CURRENT invariants claimed

As in briefs 13 and 17, with these two in their final form:

1. With no upstream configured, no request can write the stale mark; with one, only a request that is really forwarded
   does. A document that names a view mutation outside its strings and comments is never forwarded, whether it
   parses or not; the scan recovers at every line end.
5. A stream sends nothing - not its opening chunks, not a frame, not a keepalive - once its session has ended, its
   deadline has passed or its registration has been cut, also when that happens while a liveness check is in flight;
   an overflowed stream is cut at once.

## Evidence

- A run by the supervisor on a gateway built from the merged stage 6 tree (every workspace crate cleaned first), no
  upstream, on a copy of the fresh base: an unterminated string ending in a backslash before LF, before CR and before
  CRLF, with `updateView` on the next line, is each refused by name as a document that names a view mutation; the
  same name inside a closed string or a comment of an unparseable document takes the ordinary missing-upstream
  refusal; a batch member with the broken string is refused; the recorded document is served; the state is still
  read; 0 stale marks.
- The worker's runs: the `crm-gateway` tests (lib 67, routing 8, identity 14, view_writes 16, commands 1, frontend 5,
  native 18, proxy 14, record 11, state 6, writes 5), `fmt`, `clippy -D warnings`, the `--self-check` in both of the
  reviewer's environments (4 ok), the twin against our gateway 564 / 358 / 126 / 80 / 0.
- Not run again, by decision: the browser run and the live twin (last run in stage 4; stage 6 changes a scan that
  only sees documents that do not parse, the first two chunks of a stream that has already ended, and a tool's
  import order).
- Honest gaps: the reviewers' requested fault-injection of an identity-store failure during the liveness check, and a
  crash between commit and publication, are not run (the second is recorded as not built).

## Questions

- **Q1.** F18-1, F18-2, F14-3: resolved, partly, or not - with file and line where it is not. (k3.1-pro: and each of
  your round-2 findings, and anything in stages 4 and 5.)
- **Q2.** Did stage 6 introduce a defect: the scan (another way to hide a view mutation's name in a document that does
  not parse - a block string that never ends, a comment, a unicode escape; or a false refusal); the check before the
  first chunks (a live stream that never starts)?
- **Q3.** Is the evidence gate met by the run described, or what is missing from it?

Answer by number, findings with file and line, most severe first. A verdict: ACCEPT, ACCEPT WITH FOLLOW-UPS, or HOLD.
