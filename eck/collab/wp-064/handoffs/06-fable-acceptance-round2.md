# Handoff 06 - Fable: acceptance round 2 of WP-064 (view editing) - stage 3, your findings

Date: 2026-11-23. Base commit: the tip of `eck-review` (= `eck`; `2982118be8` is the merge of stage 3).

**Where you may read: only under `eck/`.** The upstream product's source (`packages/`) is not in this working copy on
purpose (parts of it are Enterprise-licensed); do not fetch anything outside `eck/` through git either.

## Question

Round 1 (handoffs 02 to 05) ended in HOLD from all four reviewers. Stage 3 was built from your findings. Is each
finding you raised resolved, did stage 3 introduce a new defect, and can WP-064 now be accepted?

## Delta since the last review

Follows: `handoffs/02-codex-acceptance-openai.md`, `03-kimi-acceptance-kimi.md`,
`04-claudecode-acceptance-alibaba-claude.md`, `05-grok-acceptance-grok.md`, and the supervisor's judgement of every
finding in `eck/collab/wp-064/state.md` (groups A to M). The specification of stage 3:
`eck/docs/wp/WP-064-view-editing.md`, "Stage 3". What the worker did, part by part, with the test that failed before
each fix: `eck/docs/notes/view-editing.md`, "Stage 3: the findings of acceptance round 1". The diff is
`2982118be8^1..2982118be8` (37 files; Rust: 19 files, about +2,300 / -130).

| Part | Findings | What changed | Where |
|---|---|---|---|
| A | F02-1, F03-1, F04-1, F05-1, F05-3 | With no upstream nothing is marked stale: what would be forwarded is refused by name before any write. Root fields are resolved through named and inline fragments; a view mutation found there goes to the native route and is refused by name (a shape no recording shows). A batch holding a view mutation is refused whole. | `crm-gateway/src/state.rs` (`route`, `forward_marked`, `resolved_roots`, `view_mutations_of`), `proxy.rs`; tests `crm-gateway/tests/routing.rs` |
| B | F02-2 | Only the recorded document shape is served: one mutation operation, one plain root field, the variable definitions and the arguments exactly the recorded ones, each argument bound to the variable of its name; the rule receives the bound arguments. The shapes are derived from the recordings into `compat/view-rules.json`. | `crm-gateway/src/state/write.rs` (`observed_document`), `corpus/tools/derive-view-rules.mjs` |
| C | F02-3, F03-2, F04-2, F05-2 | Each change carries its id into the mark in the same transaction. After **any** commit error the mark is read again: the id is there - landed; the mark is as expected - nothing landed (`Moved` for a conflict, the fault otherwise); moved otherwise - `Moved`; unreadable - `Unknown`: the answer says so by name, the in-memory state is dropped and the streams of the workspace are closed. | `crm-store/src/standalone.rs` (`commit_state`, `reconcile`, `classify_state_errors`), `crm-store/src/state.rs`, `write.rs`; fault injection `CommitFault` |
| D | F03-5, F04-3, F04-5 | Kept tests: many writers on one mark; two view writes at once, one a `createView`; a `Moved` retry of a `createView`. | `crm-store/tests/state.rs`, `crm-gateway/tests/view_writes.rs` |
| E | F02-4 | The caller is computed inside the lock, again on every attempt; the commit, the swap and the frames run in a task that owns the lock to its end. | `write.rs` (`run_view_write`) |
| F | F02-6, F03-4 | Observed on the reference: a subscriber who may not read the object of a view receives its events, identical to those Admin receives, and sees the view in `FindAllViews` and `getView`. The engine already did that; nothing changed. | `docs/upstream/14-view-writes-observed.md` rule 17, `contract/v2.59.3/view-writes/reader/` |
| G | F02-7 | Streams are cut at sign-out; a frame is sent only after the session is checked again; a stream ends at expiry; the liveness check says no when the identity store cannot be read. | `crm-gateway/src/stream.rs`, `identity.rs` |
| H | F02-8 | A registration has a serial; a guard removes only its own. | `stream.rs` |
| I | F02-9 | The write guard refuses a view of another workspace by name; the importer stops when view rows name two workspaces. | `crm-views/src/apply.rs`, `crm-state/src/viewimport.rs` |
| J | F02-10 | The live twin exits non-zero and lists the problems when its final proof is missing or differs beyond the hash tokens. | `corpus/tools/view-live-twin.mjs` |
| K | F02-11, F02-12, F03-6 | A missing control record, counts that differ from the mark, a duplicate hash collection stop the start or the import by name. A REST row without an id or listed twice was already refused where it is read (`ingest_rest`). | `crm-store/src/state.rs`, `crm-state/src/viewimport.rs` |
| L | F04-4 | A test over the effects of every recorded case: no write removes a row and puts it again. | `crm-views/tests/clauses.rs` |
| M | F02-5, F03-3 | **Not built, by decision**: a second process cannot open the embedded store while a gateway holds it (a run: os error 33), so an import cannot overlap a write today. Recorded as a requirement of a shared-store mode. | `eck/collab/wp-064/state.md` |

## CURRENT invariants claimed

1. With no upstream configured, no request can write the stale mark; with one, only a request that is really forwarded
   does.
2. A view mutation is served only in its recorded document shape; any other shape is refused by name; none is
   forwarded.
3. A view write returns OK only if the id of its change is in the mark; a refusal by name is returned only when the
   mark shows that nothing landed, or says in words that the outcome is unknown (and then nobody keeps the old state).
4. One writer at a time per process; the permissions of the caller are those of the attempt that writes.
5. A stream receives nothing after its session ended; a registration can only be removed by its own guard.
6. Recorded but not built: a process that dies between the commit and the publication loses the live announcement
   (reads stay correct); cross-process delivery; an import overlapping a write in a shared store.

## Evidence

- A run by the supervisor on a gateway built from the stage 3 branch, no upstream: a view mutation in a named and in an
  inline root fragment, the stock `createOneField`, a batch with and without a view mutation, `$input` declared and
  supplied but not bound, a wrong variable type - each refused by name, the state still read, 0 stale marks.
- Final runs: record replay 390 / 92 / 2; twin against our gateway 564 / 358 / 126 / 80 / 0; live twin against the
  reference 71 of 71 in answers, hashes, reads and frames; store-call net 4,645 / 2,658 / 0; browser 12 gestures, two
  sessions, every check true, all 13 mutations of the stock frontend served (so the recorded shapes are the real ones).
- **Not as expected:** the state replay is 88 equal of 93; the five differ only in `collectionHashes[i].hash` of
  `FindMinimalMetadata` (the runs of this stage moved those tokens on the reference after the base store was imported).
- Left on the reference: one session of the demo user that a failed tool start could not sign out (it expires).
- `CommitFault` is a fault-injection hook compiled into the store (`#[doc(hidden)]`, set only by tests).

## Questions

- **Q1.** For each finding you raised in round 1: resolved, partly, or not - with file and line where it is not.
- **Q2.** Did stage 3 introduce a defect: the lock now owned by a spawned task (a path that returns while holding or
  without releasing it, a deadlock, a write that survives a refusal); `reconcile` (a case where it says "landed" or
  "nothing landed" wrongly); `observed_document` (a document the stock frontend sends that is now refused, or one the
  reference rejects that is still served); the stream cuts (a live session cut wrongly)?
- **Q3.** Is `CommitFault` in production code acceptable as it stands, or must it be compiled out?
- **Q4.** Is anything in "recorded but not built" a reason to hold the package rather than a follow-up?

Answer by number, findings with file and line, most severe first. A verdict: ACCEPT, ACCEPT WITH FOLLOW-UPS, or HOLD.
