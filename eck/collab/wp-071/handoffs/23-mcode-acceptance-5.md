# Handoff 23 - MiniMax (mcode): acceptance-5

Date: 2026-12-24 15:28 local. Author: MiniMax (mcode) (model MiniMax-M4, effort max), mcode 0.8.8.
Reviewer: minimax :: MiniMax-M4 [mcode] (provider from -Provider, model from -Model; engine mcode (C:\Users\Dmytro\AppData\Roaming\npm\mcode.cmd); provider fingerprint 7ea2d561f637; harness mcode 0.8.8).
Preflight: ok: signed in (env MINIMAX_API_KEY set).
Roster: C:\Users\Dmytro\.codex\codex-consult-roster.json - entry 15 of 39 for -Provider minimax (engine applied).
Effort: max sent (requested max, mapping mcode-v1, by caps-v1: engine:mcode, any model; not confirmed by the provider). Consultation id: 24fbca90-347a-4ef1-9888-30d78b581eaf.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `mcode exec --model minimax/MiniMax-M4 --effort max --permission smart --no-ptc --output-format stream-json --input -` (prompt on stdin).
Isolation: the reviewer ran in a throwaway git worktree `C:\Users\Dmytro\AppData\Local\Temp\c3-kimi-wt-0e0093ce2b3d464f89bbc5aff64a4c63` of HEAD 57a832e691163aab25a464ace25dd7d2ad4e4c51 (removed after the run).
Parent thread: (none - new thread). Result thread: `mvs_b7bbcfadb66e495ba0ed61c60ff2d44f` (source: events).
Brief: `eck/collab/wp-071/handoffs/22-claude-acceptance-5.md` (sha256 78aa233752e8). Reviewed: 57a832e691, base 57a832e691163aab25a464ace25dd7d2ad4e4c51, tree sha256 0f7d529ba384, 0 changed files.
Bridge outcome: usable reply. Wall time: 773.7 s. Tokens: in 83319 (cached 2914892), out 53196, reasoning 0.
Engine turns: 1.
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s.
Verdict: ACCEPT - The three findings of handoff 21 are closed in substance and measured (row-rule twin: 100 writes, 61 equal, 39 by name, 0 different), and both gateway changes are bounded and lock-ordered, so only a wording gap in one invariant, one latency coupling and one reason text remain — none of them blocks the merge. Findings: 0 blocker, 0 major, 2 minor, 1 note (F23-1..F23-3, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/23-mcode-acceptance-5.reply.json`.
Raw event stream: `handoffs/23-mcode-acceptance-5.events.jsonl`.
Verbatim reply follows.

---

**Q1 — F21-1 to F21-3**

- **F21-1 closed.** `target-not-told` no longer exists under `eck/crates`. The attachment rule names its field again (`compat/permission-intrinsics.json:124-126`, recorded in `contract/v2.74.0/permissions/row-rule-fields.json:5-15`: `targetMessage`, join column `targetMessageId`). The engine decides on the row: `crm-exec/src/access.rs:159-187` (sessions only, the key exempt as measured) and `crm-exec/src/write.rs:1119,1137-1147` — one row with a non-null column refuses the whole write by name, inside the retry loop and before `apply`. A write that names the field is refused for everybody (`crm-perm/src/enforce.rs:977-990`; `access.rs:75-91` maps the join column to that field). The morph branch comes from the definitions (`crm-perm/src/lib.rs:302-311`, `crm-gateway/src/permissions.rs:38-40`). Twin: `row-rule-twin/report.txt:51-65` (hung attachment: reference refuses, ours by name) and `:91-95` (key equal).
- **F21-2 closed for four callers.** A recording on no event goes by the role for admin, member, demo and key (`report.txt:6-10,16-20,36-40,46-50`). Guest's update of that row is still not served: the reference answers "Record is not editable" (`report.txt:26`), which `served/permissions.reasons.json:7` does not say (finding #3). The note itself is right (`v2.74.0-permissions.md:136`).
- **F21-3 closed.** `corpus/tools/round-manifest.mjs:53-60` writes each report's repository path and exits 1 when it is not tracked; `contract/v2.74.0/round.json:11` names `contract/v2.74.0/round/replay-report.json`, which exists; `:32` names the row-rule report; `round/tests.txt:161` carries `clippy exit 0; fmt exit 0`; `oracles.md:25` names the second replay and its reference.

**Q2 — no wrong write, no lost or misordered frame, no endless request; two residuals**

Every mutation of an existing row goes through `change` (`write.rs:751-813`); `upsert` is refused by name (`write.rs:863-870`); creates fall under the enforcement clause; the row is read whole (`write.rs:1284`), so the column cannot be absent; there are only two kinds of caller (`enforce.rs:276-279`). The reread loop is bounded — four answers, the fifth under the view-write lock (`state.rs:567-600`); both sides take `writing` before `loaded`, so no deadlock; frames are queued under the lock in commit order and handed over by one task (`state/write.rs:380-415`). Residuals: finding #1 (the look sees only the in-memory swap) and finding #2 (a read overtaken three times now waits for the running view write).

**Q3 — claims the evidence does not carry**

- `v2.74.0-browser.md:30` ("No answer is older than a write committed before it was ready") is stronger than the code — finding #1.
- `oracles.md:3` (nothing in `crates/` or `compat/` changed after `6b7b432b4e`) cannot be checked without a shell — RC1.
- `browser.md:24-25` rests on an artificial 3-second hold, and `0 blank of 20` is a sample; both are disclosed as such.
- Carried: `oracles.md:12` by `tests.txt:161`; `oracles.md:16` by the report's own counts (`report.txt:101`).

**Q4 — ACCEPT.** No blocker. Findings #1–#3 are minor and can be written down; F09-3 stays open as the brief says. Not read: the delta as hunks (no shell), `crm-import/src/hidden.rs`, `crm-views` rows, identity ops, `capabilities.toml`, docs 18–21.

## Requested checks

- **RC1** (Q3), repository root, read-only: `git diff 6b7b432b4e b36d0c80c0 --stat -- eck/crates eck/compat`, then in `eck/` the `find crates compat Cargo.toml Cargo.lock -type f | LC_ALL=C sort | xargs sha256sum | sha256sum` of `round-manifest.mjs:5`. Settles it: no output, and the hash equals `sources_sha256` `d391bf0f…`. 2 minutes.
- **RC2** (finding #1), workspace-write, `eck/`: in `crm-gateway/tests/view_writes.rs` add a case that holds the commit task between `write_state_change` and `swap` while a read stands at `ReadStage::Looked`. Settles it: whether the answer returned is the older one. 30 minutes.
- **RC3** (finding #2), a disposable stack, read-only on it: delay the store's state write by 5 s, send a view write and three more while a state read is overtaken. Settles it: whether the read waits for the running view write. 20 minutes.
- **RC4** (finding #3), repository root, read-only: read `contract/v2.74.0/served/permissions.reasons.json:7` beside `contract/v2.74.0/permissions/row-rule-twin/report.txt:26`. Settles it: whether the reason names the answer the twin measured for the event-less row. 1 minute.
- **RC5** (unproven), the disposable stack 3540, read-only on it: as Member send `deleteMany`, `restoreMany` and `destroyMany` of an attachment on a message and of a recording on an event, ours and the reference. Settles it: whether the reference writes rows that ours refuses by name. 20 minutes.

---

### Findings

- **F23-1** [minor] `eck/crates/crm-gateway/src/state.rs:252`, `eck/crates/crm-gateway/src/state/write.rs:304`, `eck/docs/notes/v2.74.0-browser.md:30`, `eck/collab/wp-071/handoffs/22-claude-acceptance-5.md:31` - The claimed invariant "no state answer is older than a view write committed before the answer was ready" is stronger than the code: `newer_than` compares only the in-memory `loaded` with the mark the answer was made from, and a view write swaps the memory only after its store commit, so a write committed between the answer and the look (or between the commit and the swap) is invisible to the look and the older answer is returned. What keeps that answer ahead of the frames is the 150 ms delay, not the look. Trigger: A state read whose answer is made, or whose look falls, between a view write's store commit and its in-memory swap. Evidence: read-code: `moved` is computed from `self.loaded` against `read`; when they are equal the function returns `Ok(None)` without asking the store, so the answer is returned.; read-code: The commit task awaits `store.write_state_change` and only then calls `swap` (which updates `loaded`) and `publish`.; read-code: The note states the invariant in the strong form and lists as residual only an answer that needs longer to reach the page than the frames of a write committed after it was made. Verify: RC2: hold the commit task between `write_state_change` and `swap` while a read stands at `ReadStage::Looked` and see whether the returned answer is the older one. Remedy: Either reword the invariant to "no answer is older than a view write whose in-memory swap landed before the look; the frames leave 150 ms after the commit", or make the look compare against the store mark.
- **F23-2** [note] `eck/crates/crm-gateway/src/state.rs:585`, `eck/crates/crm-gateway/src/state/write.rs:204`, `eck/crates/crm-gateway/src/state/write.rs:302` - A state read that is overtaken three times now blocks on the view-write lock, and a view write holds that lock across the caller computation, the state read and the store write; a slow or hanging store write therefore delays such a state read, and a state reload made under the lock delays view writes. The wait is bounded by one write and there is no lock-order inversion (`writing` before `loaded` on both sides), so it is latency, not a deadlock. Trigger: A store write that takes long (or never answers) while a state read is overtaken by view writes three times in a row. Evidence: read-code: At `rereads == MAX_REREADS` the read takes `self.writing.lock().await` and then makes the last answer under it.; read-code: `run_view_write` takes `writing` with `lock_owned` before computing the caller and reading the state, and the spawned commit task holds it to the end of the store write, the swap and the publish. Verify: RC3: delay the store's state write by 5 s and measure the latency of a state read that is overtaken three times. Remedy: Bound the wait (a timed `try_lock`, then answer from the newest state without the lock) and say in the note that a state read may wait for the running view write.
- **F23-3** [minor] `eck/contract/v2.74.0/served/permissions.reasons.json:7`, `eck/contract/v2.74.0/permissions/row-rule-twin/report.txt:26`, `eck/compat/permission-intrinsics.json:748`, `eck/crates/crm-perm/src/enforce.rs:698` - The reason recorded for the lost case `S.callRecording.write.update.guest` says the new rule is "whoever sees the calendar channel may update it, whatever the role; only rows on no channel are recorded", but the twin shows that the reference refuses a guest's update of a recording on no event with "Record is not editable", which the role does not explain. The engine refuses by name (`role-else-unsettled`), so nothing wrong is written, but the reason a reader of the served report gets does not describe the row the recordings hold. Trigger: A reader who checks why the guest update of `callRecording` is lost against the committed twin. Evidence: read-code: Guest: hung update is `done 1` on the reference, free update is `RECORD_NOT_EDITABLE`, and free delete/restore/destroy are `PERMISSION_DENIED` on both sides.; read-code: The reason names only the channel rule and the absence of recorded rows on a channel.; read-code: `update` is `role-else-unsettled`, so a role without the right is refused by name whatever the row. Verify: RC4: read the reason beside `report.txt:26`; the reason should name the measured answer for the event-less row. Remedy: Amend the reason to say that the reference refuses a guest's update of a recording on no event with "Record is not editable", which the role does not explain, and that the engine refuses it by name.

### Prior findings

- F02-4 - fixed - As in handoff 21 (viewer-scope.json is a per-release artefact read by parameter); not re-read this round.
- F02-6 - not-checked - docs/upstream/19 and 20 were not read.
- F03-1 - fixed - Every row of v2.74.0-oracles.md:13-25 names the pinned stack 3460, 3480 or 3540 (read this round).
- F03-7 - fixed - As in handoff 21; not re-read this round.
- F04-1 - fixed - The rows name pinned stacks (read this round); doc 19 was not read.
- F04-6 - fixed - New this round: eck/compat/node-owned-objects.toml and eck/compat/record-derived-fields.toml both exist (glob); their contents were not read.
- F05-1 - fixed - New this round: crm-gateway/src/release.rs:1-39 takes the release from eck/REFERENCE_VERSION and contract_text! includes contract/<release>/…; clientconfig.rs:17 uses it as APP_VERSION and :119-124 asserts 38 keys equal to the reference's. A comment at identity/project.rs:3 still names contract/v2.59.3/schema/metadata.json.
- F05-2 - not-checked - crm-views rows and crm-import state were not read.
- F05-3 - not-checked - `UpdateTabPresence` no longer occurs anywhere in crm-gateway/src (grep), so that half no longer applies as written; GetCurrentUser, ROLES_QUERY and permission_json were not re-read.
- F05-4 - not-checked - The two boundary files now exist under eck/compat (glob); the second half of the claim (record-path behaviours of fact file 06 against Stages 2-7) was not re-read.
- F05-7 - not-checked - clientconfig.rs:119-124 asserts 38 keys equal to the reference's, webPushVapidPublicKey among them (ours null), so the 39-key claim does not hold for this release; the IANA_TIME_ZONES half was not read.
- F07-2 - not-checked - identity/ops.rs and capabilities.toml were not read.
- F07-5 - not-checked - crm-storediff/src/load.rs and the migration's cascade rules were not read.
- F07-6 - not-checked - The reshape path of crm-migrate and crm-views::apply were not read.
- F09-3 - still-open - Brief:42 and v2.74.0-oracles.md:25: the rows an upgrade gives new ids to are counted on both sides, not paired.
- F09-4 - not-checked - The activation path of crm-migrate was not read.
- F09-7 - not-checked - viewmerge.rs and doc 18's preservation rules were not read.

## Verdict: ACCEPT

The three findings of handoff 21 are closed in substance and measured (row-rule twin: 100 writes, 61 equal, 39 by name, 0 different), and both gateway changes are bounded and lock-ordered, so only a wording gap in one invariant, one latency coupling and one reason text remain — none of them blocks the merge.

### Blockers

_(none)_

### Unproven scenarios

- That the merged tree's crates and compat equal the round's engine 6b7b432b4e (sources_sha256 d391bf0f…): no shell in this consultation, so neither the diff nor the hash was computed (RC1).
- The many-forms delete, restore and destroy of a record under a row rule: the twin asked only update-many; ours refuses by name when any row has the field set and the reference's answer for the other three is unmeasured (RC5).
- A view write committed between a state read's answer and its look, or between its store commit and its in-memory swap (finding #1).
- The residual page race: 0 blank of 20 is a sample, and an answer that needs longer than 150 ms to reach the page still loses to the frames.
- Two gateway processes on one store: the look sees only this process's swaps, and the frames go to the writing process's streams.
- Not read: the delta as hunks (no shell), crm-import/src/hidden.rs, crm-views rows, identity ops, capabilities.toml, crm-migrate, crm-storediff, docs 18-21.

### First-run checklist (observable)

- [ ] crm-import prints the mark for a workspace holding an attachment on a message and a task (no target-not-told), and the gateway starts on that store.
- [ ] A member's updateAttachment on that attachment is answered eck_unsupported naming targetMessageId; on an attachment on no message it is done 1; the key's write of the hung attachment is done 1.
- [ ] updateCallRecording on a recording on no event is done 1 for admin, member, demo and key; a guest's delete, restore and destroy of it are PERMISSION_DENIED; update-many of callRecording is eck_unsupported naming the missing rule.
- [ ] A create that names targetMessage, targetMessageId or calendarEvent is refused by name for the key as well.
- [ ] The log shows `a view write committed`, then at least 150 ms later `the frames of a view write published`, in the order of the commits; after `the outcome of a view write is unknown` no frame line follows and every stream of the workspace is closed.
- [ ] No state read is answered from a revision older than the last committed view write at the moment of its look; view-browser.mjs --loop 20 prints no blank table.
- [ ] The round manifest prints no NOT TRACKED and no OLDER THAN THE ROUND, and every file it names hashes in the repository.
- [ ] crm-migrate refuses the five stores it must refuse and leaves nothing behind; continuity prints equal counts of crm_auth_session, crm_auth_login_token and crm_auth_attempt on both sides.
