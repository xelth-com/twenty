# Handoff 03 - Meta Muse (muse): code-steps-3-to-7c-meta

Date: 2026-12-25 21:42 local. Author: Meta Muse (muse) (model muse-spark-1.3-contributor, effort max), muse-cli 1.5.5-R11585.1.
Reviewer: meta :: muse-spark-1.3-contributor [muse] (provider from roster, model from roster; engine muse (C:\Users\Dmytro\AppData\Local\Programs\muse\muse.cmd); provider fingerprint 1c6f62bb040d; harness muse-cli 1.5.5-R11585.1).
Preflight: ok: signed in (~/.config/muse/auth.json: providers.meta, mechanism oauth).
Effort: max sent (requested max, mapping muse-v1, by caps-v1: engine:muse, muse-spark-1.3-contributor; not confirmed by the provider). Consultation id: ffc44386-c1a6-4f77-bffb-4713fbe3c0c6.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: diff-review). Argv: `muse exec --json --prompt-file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-528275be217442939dbb680315de1068.txt --output-schema C:\Users\Dmytro\.codex\c3\schemas\consult-reply.v1.json --model muse-spark-1.3-contributor --reasoning-effort max --no-foreign-personal-context --disable-web-tools --disable-write --disable-shell --approval-mode never` (prompt from a file: --prompt-file).
Parent thread: (none - new thread). Result thread: `01a2aee6-55cb-78c2-84b7-9ed0338d05df` (source: events).
Brief: `eck/collab/wp-087-code/handoffs/01-claude-code-steps-3-to-7c.md` (sha256 b50d8aa2a141). Reviewed: 27ba4e210f, base 27ba4e210f58a36126f5ad00332354331f017f9b, tree sha256 fd51c4c92f90, 0 changed files.
Bridge outcome: usable reply. Wall time: 700.2 s. Tokens: not reported by muse.
Engine turns: 1 (each one a Muse Code subscription prompt); MSP schema_version 1.
Warnings: the brief names the git range `f5c194250d..233258d9f3`, but the muse reviewer has no shell to run git: pass -Diff f5c194250d..233258d9f3 so the change reaches it as a patch file; muse: warning: project MCP servers from .mcp.json, if any, are not loaded because the workspace is untrusted; restart with --trust-workspace to load them.
Timeout: 3600 s (the default of purpose diff-review); continuation after a timeout kill: up to 900 s.
Verdict: HOLD - Two /metadata read paths answer without the required final mark check (stale-only moves are invisible, the held-back read never rechecks), plus menu over-deletion and diff divergence. Findings: 0 blocker, 3 major, 3 minor, 2 note (F03-1..F03-8, tracked in `findings.json`). Structured reply: `handoffs/03-muse-code-steps-3-to-7c-meta.reply.json`.
Raw event stream: `handoffs/03-muse-code-steps-3-to-7c-meta.events.jsonl`.
Verbatim reply follows.

---

# WP-087 steps 3–7c review (diff `f5c194250d..233258d9f3`, crates)

Record/REST/start-up paths use `settled` correctly; the `/metadata` state-read loop does not. Findings below are ordered by severity.

## 1. Interleavings that break an invariant

**Stale served (finding #1).** R1 takes `Current(rev N, fresh)`; R2's forwarded mutation calls `mark_state_stale` (no revision change); R1 reads its answer, then `newer_than` sees loaded gen/rev unchanged and returns `None`, so R1 answers pre-stale state as fresh. Breaks "reads the mark once more… stale differs → made again".

**Held-back read never rechecks (finding #2).** After `MAX_REREADS`, `state.rs:801-814` takes `writing`, refreshes once, reads the answer (store I/O inside), then `break`s with no second `newer_than`. A store-level model change or stale mark landing during that read is answered unchecked — the exact renamed-key-reads-null corruption §2.2 warns about.

**Menu over-deletion (finding #3).** R deletes record X (commit N); W creates item I→X (commit N+1); the background task reads N+1 and removes I too, since it deletes by record id. Whether a post-delete item survives depends on whether a pre-delete item existed — inconsistent.

## 2. Second moment / missing last check

The missing checks are #1 and #2 above (record paths recheck via `is_still`, which reads the store mark each time). Second moments: post-verdict localisation reads a fresh `Current` after `settled`'s check (#6, negligible impact); `role_id_of` reads the live identity store while rights come from `Current`'s snapshot (#7, accepted boundary, noted).

## 3. Absent vs null

Filters (`NONE OR NULL`), order (`crm_v` columns, `KeyRow: None`), cursors/page args (`None | Null`), group-by, and search vectors all treat absent as null. **Diffs do not (#4):** `changed()` iterates only `after` keys, so dropping a key yields no diff entry while nulling it does — `updatedFields`/`diff` diverge.

## 4. Lock / memo

**Lock (#5):** `current()` holds `loaded.write()` across `snapshot.ensure_objects(...).await` (48 objects of store I/O); every request's `current()`/`newer_than()` and every commit's `swap()` block on it. No deadlock (store path takes no gateway lock), but a real contention window. Memos are sound: `computed`/`search` are per-snapshot, `HeldTexts` is keyed by `(generation, model_revision)`; only test-only `Models::Given` shares a snapshot across models.

## 5. Test that passes with its fault

**#8:** `the_items_of_a_deleted_record_go_while_the_model_changes` asserts `models_built()` counts, but every reload in it coincides with a model change, so the "only" direction (same-model reload reuses the snapshot, `state.rs:466-485`) is unproven — deleting the reuse branch keeps it green.

## Not read

No shell/diff, so I read files directly and did not verify the range stat. Not read: `standalone.rs` `apply`/`change_model` bodies (stamp check placement in-tx taken from `unmoved` + tests), `write_state_change` kind gate (taken from tests), `crm-state/{edit,copies}.rs`, `startup.rs` stream paths, `navigation.rs` diff fn, `cursor.rs`.

## Requested checks

- RC1 (finding #8): delete the `held`/reuse branch in `eck/crates/crm-gateway/src/state.rs:466-485` so reload always builds, run `cargo test -p crm-gateway --test model_moves the_items_of_a_deleted_record_go_while_the_model_changes` from repo root (needs workspace-write, ~5 min); passes = reuse unproven.
- RC2 (finding #1): with `test-hooks`, hook `ReadStage::Made` to call `mark_state_stale`, issue a served `/metadata` query, observe whether the answer is served (bug) or refused/unserved (fixed) (needs read-only + test run, ~10 min).
- RC3 (finding #4): unit-call `changed()` in `eck/crates/crm-views/src/apply.rs` with before `{"a":1,"b":2}`, after `{}` vs after `{"b":null}`; different diffs confirm the divergence (read-only, ~5 min).

---

### Findings

- **F03-1** [major] `eck/crates/crm-gateway/src/state.rs:424`, `eck/crates/crm-gateway/src/state.rs:785`, `eck/crates/crm-store/src/standalone.rs:1050` - A /metadata state read served from a pre-stale Current is not remade when the store is marked stale mid-read, because newer_than only consults the in-memory loaded generation/revision and mark_state_stale moves neither. Trigger: Request takes Current(rev N, fresh); a concurrent forwarded mutation marks state stale (no revision change); the read's newer_than returns None and the pre-stale outcome is answered. Evidence: read-code: newer_than returns None without any store read when loaded gen/rev match; stale is only noticed if a newer Current is fetched for another reason.; read-code: mark_state_stale only SETs data.stale; revision/generation untouched.; read-code: The record path (is_still) rereads the store mark every attempt, so only the /metadata loop has this hole. Verify: Hook ReadStage::Made to mark stale, issue a served /metadata query, and check the answer is refused/remade rather than served (RC2). Remedy: In the /metadata read loop, reread the store mark (or call current() and compare generation, model_revision and stale) after the answer is made, before serving it — the same check settled performs.
- **F03-2** [major] `eck/crates/crm-gateway/src/state.rs:801` - The held-back /metadata read (after MAX_REREADS, with view writes held back) answers without any post-read mark check, violating the outermost-entry recheck before answering. Trigger: Three rereads exhaust; the request takes the writing lock, refreshes, reads its answer (texts, identifiers via store I/O), while a store-level model change or stale mark lands mid-read; the answer is served unchecked. Evidence: read-code: Held-back branch: lock, newer_than, read, at(HeldBack), break outcome — no newer_than after the final read, unlike the normal loop at lines 789-800. Verify: Review the branch and add a post-read newer_than; reproduce with a rename landing during the HeldBack read (test hook). Remedy: After the held-back read, run newer_than once more (still under the lock); on a newer mark, either serve the refreshed read or refuse by name instead of serving the unchecked outcome.
- **F03-3** [major] `eck/crates/crm-gateway/src/native.rs:825`, `eck/crates/crm-gateway/src/state/deleted_records.rs:53` - Background removal of a deleted record's menu items deletes items created after the delete, and does so inconsistently depending on whether a pre-delete item for that record existed. Trigger: Request deletes record X; before the spawned removal task reads, a view write creates item I pointing at X; removal reads the newer state and removes I too because it deletes by record id. If no pre-delete item existed, X is absent from the removal set and I survives — same item, different fate. Evidence: read-code: menu_follows computes the removal set from the request's (old) Current, filtered to deleted ids.; read-code: remove_items_of reads a fresh Current and calls without_items_of(records) which removes all current items of those record ids, regardless of when created. Verify: Delete a record, create a menu item for it before the removal task runs, and check whether the new item survives in both variants (with/without a pre-existing item). Remedy: Capture the item ids present at delete time (not just record ids) and remove only those ids; leave items created after the delete alone.
- **F03-4** [minor] `eck/crates/crm-views/src/apply.rs:133` - View-update diffs treat absent and null differently: removing a key produces no diff entry while setting it to null does, so diff/updatedFields diverge for the absent-vs-null pair. Trigger: A view row update that drops key K (absent in after) versus one that sets K to null: the first yields no entry for K, the second yields {before, after:null}. Evidence: read-code: changed() iterates only over after's keys; keys present in before but absent in after are never compared or reported. Verify: Call changed() with before {a:1,b:2}, after {} versus after {b:null}, and compare the diffs (RC3); check whether view writes can drop keys to confirm reachability. Remedy: Iterate the union of before/after keys (minus updatedAt), treating a missing key as null on either side.
- **F03-5** [minor] `eck/crates/crm-gateway/src/state.rs:456` - StateServing::current holds the loaded write lock across snapshot.ensure_objects store I/O, blocking every request's fast-path current()/newer_than() and every commit's swap() for the duration. Trigger: Any reload that builds a new snapshot (import, model change): the write guard acquired at line 456 is held through the awaited ensure_objects at line 482 (one store round-trip per object) until the swap at line 486. Evidence: read-code: loaded.write() guard spans snapshot build and ensure_objects().await; readers (newer_than read lock, current fast path) and swap() all need the same RwLock. Verify: Instrument or review lock hold time during a reload with many objects; confirm all gateway requests stall meanwhile. Remedy: Build the snapshot and run ensure_objects before taking the write lock (or drop to a re-check pattern: prepare outside, then lock only to install if the mark still matches).
- **F03-6** [note] `eck/crates/crm-gateway/src/proxy.rs:113`, `eck/crates/crm-gateway/src/native.rs:371` - /graphql answers carrying friendly messages are localised with a second, post-settled Current: locale_of reads the store (mark + member row) after settled's final mark check, so the locale comes from a later moment than the answer. Trigger: Any natively answered /graphql verdict containing friendly text: settled checks the mark, then proxy calls native.locale_of which takes a fresh current() and member row before answering. Evidence: read-code: Verdict produced by handle_request (settled inside), then locale_of called on the verdict before responding.; read-code: locale_of takes a fresh state.current() rather than reusing the request's Current. Verify: Code inspection suffices; impact is negligible since only the member locale string is read (workspaceMember is a standard object). Remedy: Thread the request's Current (or just its locale decision) out of the settled attempt for localisation, or accept and document the second-moment locale.
- **F03-7** [note] `eck/crates/crm-gateway/src/native.rs:308`, `eck/crates/crm-gateway/src/state/rights.rs:110` - Rights mix a live identity-store lookup with the request's Current: role_id_of reads the current membership row from the live store while permissions are computed from the Current's snapshot, so a role reassignment mid-request yields rights from two moments. Trigger: Membership role reassigned after flags_held/computed read the role id but before/without a state mark change: settled's mark recheck cannot see the identity-store move. Evidence: read-code: role_id_of reads membership_by_id from the live identity store on every call, unversioned by the state mark.; read-code: computed_by combines that live role id with current.snapshot.computed(). Verify: Confirm by design discussion that cross-store (identity vs state) atomicity is out of scope; no code check can close it without versioning memberships. Remedy: Document the boundary; optionally re-read the role id after the final mark check and refuse on change for sensitive paths.
- **F03-8** [minor] `eck/crates/crm-gateway/tests/model_moves.rs:614`, `eck/crates/crm-gateway/src/state.rs:466` - The test asserting 'only a change of the model builds one' would pass even if every reload rebuilt the snapshot, because every reload in the test coincides with a model change and the same-model reuse branch is never exercised. Trigger: Delete the snapshot-reuse branch (state.rs:466-485) so reload always builds: models_built() counts in the test stay 1 then 2, since no test path reloads across a view-only revision bump. Evidence: read-code: Asserts models_built()==1 after a rename+delete and ==2 after a second rename; all reloads follow renames.; read-code: Reuse branch (same generation+model_revision keeps the Arc) exists but no test reloads with same model and newer revision. Verify: Disable the reuse branch and run the test; green confirms the gap (RC1). Remedy: Add a case committing a view-rows-only state change directly in the store (bypassing the gateway swap) followed by a read, asserting models_built() does not increase.

### Prior findings

_(none)_

## Verdict: HOLD

Two /metadata read paths answer without the required final mark check (stale-only moves are invisible, the held-back read never rechecks), plus menu over-deletion and diff divergence.

### Blockers

_(none)_

### Unproven scenarios

- Cross-process writer interleavings: the writing lock is per-process, so held-back reads and swaps assume gateway-only writers; concurrent writers from another process were not exercised.
- apply's stamp comparison happening inside the store transaction under a concurrent model change (functional tests are single-threaded).
- Executor leaving on ModelMoved at once with no internal retry (no test counts store apply attempts per outer attempt).
- View writes ever dropping (vs nulling) keys, which decides reachability of the diff absent/null divergence.

### First-run checklist (observable)

- [ ] Log shows 'the model is made from the workspace state' with expected object/served counts and low build ms at startup.
- [ ] No burst of eck_written_answer_unread or eck_model_moved on the first steady-state traffic (a storm means the final-check or stamp logic misfires).
- [ ] models_built-equivalent (snapshot rebuilds) stays flat under view-only writes and steps only on model changes.
