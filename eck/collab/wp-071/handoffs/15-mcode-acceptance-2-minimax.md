# Handoff 15 - MiniMax (mcode): acceptance-2-minimax

Date: 2026-12-23 22:42 local. Author: MiniMax (mcode) (model MiniMax-M4, effort max), mcode 0.8.8.
Reviewer: minimax :: MiniMax-M4 [mcode] (provider from roster, model from roster; engine mcode (C:\Users\Dmytro\AppData\Roaming\npm\mcode.cmd); provider fingerprint 7ea2d561f637; harness mcode 0.8.8).
Preflight: ok: signed in (env MINIMAX_API_KEY set).
Effort: max sent (requested max, mapping mcode-v1, by caps-v1: engine:mcode, any model; not confirmed by the provider). Consultation id: a6243e8a-769c-4136-ae33-51d11345acec.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `mcode exec --model minimax/MiniMax-M4 --effort max --permission smart --no-ptc --output-format stream-json --input -` (prompt on stdin).
Isolation: the reviewer ran in a throwaway git worktree `C:\Users\Dmytro\AppData\Local\Temp\c3-kimi-wt-0730f552823345e8a4e417293abf6593` of HEAD cfae118a50d6296d93b356d00d8b16fbafe4bc93 (removed after the run).
Parent thread: (none - new thread). Result thread: `mvs_3961754df8924b28bd932bed83e0f4b1` (source: events).
Brief: `eck/collab/wp-071/handoffs/14-claude-acceptance-2-v2.74.0.md` (sha256 3e5e957ef218). Reviewed: cfae118a50, base cfae118a50d6296d93b356d00d8b16fbafe4bc93, tree sha256 d41a8c9c5b8a, 0 changed files.
Bridge outcome: usable reply. Wall time: 945.3 s. Tokens: in 96206 (cached 3739508), out 58171, reasoning 0.
Engine turns: 1.
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s.
Verdict: HOLD - The round-1 code findings are closed and nothing I read shows a wrong answer, a wrong write or a lost row, but the oracle table's build is not the branch head and that claim cannot be checked without a shell, and the brief's first invariant still omits the channel precondition its own note concedes. Findings: 0 blocker, 1 major, 3 minor, 1 note (F15-1..F15-5, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/15-mcode-acceptance-2-minimax.reply.json`.
Raw event stream: `handoffs/15-mcode-acceptance-2-minimax.events.jsonl`.
Verbatim reply follows.

---

**Q1 — round-1 findings, checked in the code.**

- **F12-3, the wrong write: closed.** `crm-perm/src/enforce.rs:39-42,315-322,728-756`; the table names only `create` (`compat/permission-intrinsics.json:567-569`); the recorded refusal is answered only after every other check passes and nothing is written (`crm-exec/src/write.rs:911-933`); every other kind is refused by name before any store call (`write.rs:1086-1104`). One over-reach: finding #3.
- **F12-5, the label: closed.** `crm-views/src/apply.rs:167-178` is JavaScript's white space (U+FEFF folds, U+0085 and U+200B do not); 16 cases recorded (`view-editing.md:1020`).
- **F12-7 / F13-7: closed.** `crm-migrate/src/viewmerge.rs:115-123` tests every key the workspace changed; `:206-222` checks every child's viewId.
- **F13-6: closed in code.** `crm-migrate/src/gate.rs:162-176` with `hop_v2_59_to_v2_74.rs:19-31`; the list's completeness is finding #4.
- **F13-3: closed.** The control shows the same row (`state.md:89-90`) and the 17 replay differences are printed with their paths (`state-replay-migrated.txt:10-26`).
- **F13-4 / F12-8: closed by evidence** (`state.md:78,92-106`).
- **F13-5: closed.** The 78 cases are named (`view-writes/twin/view-twin-cases.json`, 78 entries; `view-editing.md:1016`).
- **F12-1, F12-4, F12-10, F12-12: closed by rows** `oracles.md:17,20`, `v2.74.0-served.md`, `state.md:79-81`.
- **F12-6: adopted** (`state.md:110`); the lock is still probed once, before the copy (brief:35).
- **F12-2 / F13-2: closed on its face** (`oracles.md:3`), not checkable here (finding #5); the live twin still exits 1 (finding #2).
- **F12-9 / F13-1: not closed** — finding #1.
- F12-11, F12-13: adopted per `state.md:66`; not read.

**Q2 — no wrong answer, wrong write or lost row in the paths I read.**

- Clause 9: `settled_before_the_rule` (`write.rs:625-658`) cannot replace the target refusal, and a validation answer whose data points at an unreadable record is refused by name.
- `same_seed` (`crm-store/src/seed.rs:170-208`) leaves out only `set-password`, and the hash is still carried and compared (`state.md:68,78`). A record with a password step and no import step falls back to its moved time and is refused — the safe direction.
- The gate refuses rather than loses (`gate.rs:141-176`, `viewmerge.rs:107-188`).
- The one capability lost is finding #3.

**Q3 — claims the evidence does not carry.**

1. `oracles.md:3`: no crates or compat change after 1972634975 (finding #5).
2. `oracles.md:16`: the live view twin exits 1; two start-up reads differ (finding #2).
3. `state.md:104`: the login token was 16 minutes old on the reference and 5 minutes on ours, so its lifetime is not compared; `state.md:106`: failed sign-ins were not asked on the reference.
4. `state.md:87`: the K5 rows are counted, not compared.
5. `oracles.md:12`: the 5,558 row is the rule test, and 1,390 of those cases are REST and not served.

**Q4 — HOLD.** Nothing I read shows a wrong answer, a wrong write or a lost row on the seeded workspace, and the round-1 code findings are closed. Two things block: (a) RC1 must print an empty `git diff 1972634975 8378e46d6b -- eck/crates eck/compat`, because the table's build is not the branch head and the last review's blocker was exactly this; (b) the brief's invariant 1 must carry the channel precondition (finding #1). Findings #2 to #4 can ride with the branch if they are written into the open list.

## Requested checks

- **RC1** (findings #5, #2), repository root, read-only: `git diff 1972634975 8378e46d6b --stat -- eck/crates eck/compat`. Settles it: empty output, so the table describes the merged tree. Budget: one minute.
- **RC2** (finding #1), workspace-write on a scratch store, read-only on stack 3460: set one `messageChannel` to SUBJECT and one to NONE on a clone, import with the key, then ask `FindManyMessage` as the owner and as another member on ours and on the reference. Settles it: ours refuses by name or matches, and the import stops by itself on the NONE channel. Budget: one hour.
- **RC3** (finding #2), workspace-write: re-run `view-live-twin.mjs` on a freshly imported clone of 3480 with the build of 8378e46d6b. Settles it: exit 0, 0 different, the two start-up reads printed. Budget: 30 minutes.
- **RC4** (finding #3), workspace-write: one `createMany` with a `connect` by id as Admin, against the v2.74.0 gateway and against the v2.59.3 gateway. Settles it: whether a write served before is refused now. Budget: 15 minutes.
- **RC5** (finding #4), workspace-write: on a copy of the live store change one row of each of the eight `UPGRADE_INPUTS` names and of `messageChannel`, `calendarChannel`, `messageThread`, then run `crm-migrate`. Settles it: every type an upgrade command reads refuses by name. Budget: one hour.

---

### Findings

- **F15-1** [major] `eck/docs/notes/v2.74.0-permissions.md:99`, `eck/docs/notes/v2.74.0-permissions.md:105`, `eck/docs/notes/v2.74.0-permissions.md:108`, `eck/collab/wp-071/handoffs/14-claude-acceptance-2-v2.74.0.md:23`, `eck/docs/upstream/20-v2.74.0-changed-answers.md:108`, `eck/crates/crm-perm/src/lib.rs:719` - The Channels argument leaves the first invariant false for a workspace whose channels are not all shared: it rests on an unmeasured reading of an upstream util whose name says the API key is exempt from channel visibility, the join of the hidden per-member role with the assigned role was never looked into, and its only guard is a SQL count of NONE channels that no import or migration runs. The note itself concedes that an owner is then answered without rows, which is a wrong answer and not a refusal, and neither the invariant nor the open list of the brief carries the precondition. Trigger: An import or a cut-over of a workspace where a member's channel is not shared with everybody, or where any messageChannel or calendarChannel has visibility NONE. Evidence: read-code: Three bullets: the store holds what a stranger sees, a role that sees past the channels is refused, NONE must be counted as 0 before an import. The text says a channel set to NONE later hides rows from the key and its owner would then be answered without them.; read-code: Every member holds a hidden role with row-level rules on calendarEvent (2), inboxThread (5), inboxThreadParticipant (1) and message (1); how the server joins the two roles was not looked into; on the recorded reads the result is that of the assigned role alone.; read-code: No role holds a row-level rule; the rules every caller is told are made by the server from the visibility of channels, and the guest and the demo user each get others.; read-code: A role with any row-level permission is refused whole, so the hidden role can only be ignored, never applied.; read-code: The calendarEvent and message rules that list the caller's channels are not told to the caller.; read-code: Invariant 1 is stated without a precondition and the open list names card drag, side effects, the lock, renewToken and the uncompared cases, but not the channel shape. Verify: RC2: on a clone of 3460 set one messageChannel to SUBJECT and one to NONE, import with the key, then ask FindManyMessage as the owner and as another member on ours and on the reference; ours must refuse by name or match, and the import must stop by itself on the NONE channel. Remedy: Make the import and the migration run the NONE count and refuse by name; write the precondition into the brief's invariant 1 and open list; record one reference answer for a key on a channel that is not shared, so the premise is measured rather than read from a file name. Supersedes: F13-1.
- **F15-2** [minor] `eck/docs/notes/v2.74.0-oracles.md:16`, `eck/docs/notes/view-editing.md:1018`, `eck/docs/notes/view-editing.md:1014` - The only side-by-side oracle of view editing is reported with a non-zero exit: two start-up reads (the order of FindManyApplications and the checksum of the core SDK client) differed before the first write and are not compared further, attributed to a clone that had been written to since the import; the round-1 remedy of a fresh clone and exit 0 was not applied. Trigger: Reading the live view twin row of the evidence table as a pass. Evidence: read-code: The row reads: answers, moved hashes, reads and frames equal; exit 1 for two reads that differed before the first write.; read-code: 71 steps with reads 70 and frames 71; the twin exits 1 for one reason, the two start-up reads are named and not compared further, because the clone had been written to since the import. Verify: RC3: re-run view-live-twin.mjs on a freshly imported clone of 3480 with the build of 8378e46d6b; expect exit 0 and 0 different. Remedy: Re-run on a fresh clone and print the two reads' values in the row, or move the row to not compared with the two paths named.
- **F15-3** [minor] `eck/crates/crm-exec/src/access.rs:636`, `eck/crates/crm-exec/src/access.rs:633`, `eck/crates/crm-exec/src/write.rs:16`, `eck/crates/crm-exec/src/write.rs:917`, `eck/crates/crm-exec/src/write.rs:1513` - The clause-9 fix refuses by name every write whose data names a relation input (connect or disconnect), for every caller and role, not only where the role cannot read the target: write_access returns unsupported for any written key that is not a stored key, while the crate's own header still says connect by id and disconnect true are served, and no recording under eck/contract/v2.74.0 or eck/corpus contains such a write, so no oracle can see the loss. Trigger: Any create or update that sends a relation input such as pet: { connect: { where: { id } } } to the gateway with permissions on. Evidence: read-code: For a written key that is not a stored key the function returns unsupported, with the comment that a nested relation write was never recorded against a caller who cannot read that object.; read-code: gate_write is given written_keys of the raw items, before resolve_relations turns a relation input into a join column.; read-code: A relation's stored key is its join column, so the relation field's name is never a stored key.; read-code: The header says only relation inputs other than connect by id and disconnect true are refused, and resolve_relations implements both.; inferred: No match; eck/corpus holds only ignore.toml and FORMAT.md in this worktree, so the session recordings are not here and their content is unverified. Verify: RC4: send one createMany with a connect by id as Admin to the v2.74.0 gateway and to the v2.59.3 gateway; if the old one writes the record and the new one answers eck_unsupported, the case is lost and must appear in v2.74.0-served.md. Remedy: Ask the rule about the target of a relation input (target_of on the relation field) and refuse by name only where the role cannot read it, or state in the crate header and in v2.74.0-served.md that relation inputs are refused.
- **F15-4** [minor] `eck/crates/crm-migrate/src/hop_v2_59_to_v2_74.rs:19`, `eck/crates/crm-migrate/src/gate.rs:162`, `eck/crates/crm-migrate/src/gate.rs:166` - The input half of the gate is implemented, but the set of types an upgrade command reads is a hand-written list of eight v2.59.3 names with a test for one of them; nothing checks the list against what the upgrade commands read, so a type that is read by an upgrade command, is not touched and is not listed (a channel row, a message thread) is merged with native changes unchecked. Trigger: A native change on a record type an upgrade command reads that the list omits and whose own rows the upgrade leaves equal. Evidence: read-code: UPGRADE_INPUTS is eight names, each with the command that reads it in a comment.; read-code: touched is computed from row differences only; read_by_the_upgrade consults nothing but the list, and the refusal is raised only when the type is not touched.; read-code: The note names the refusal native-record-on-upgrade-input but does not say how the list was derived. Verify: RC5: on a copy of the live store change one row of each of the eight names and of messageChannel, calendarChannel and messageThread, then run crm-migrate; a type an upgrade command reads that passes is a gap. Remedy: Derive the list per release from the upgrade's own read set, or record it in the seed record with the command ids, and test every name.
- **F15-5** [note] `eck/docs/notes/v2.74.0-oracles.md:3`, `eck/collab/wp-071/handoffs/14-claude-acceptance-2-v2.74.0.md:3`, `eck/crates/crm-views/src/apply.rs:167` - The evidence table is anchored on commit 1972634975 while the branch head is 8378e46d6b, and the sentence that closes the round-1 blocker (later commits change tools, reports and notes, not crates or compat) is an assertion; the delta since the last review contains a crates change (the label folding), so the order of that change against 1972634975 decides whether the table describes the merged tree. Trigger: Accepting the table as the proof for 8378e46d6b. Evidence: read-code: The engine is commit 1972634975, a debug build, and later commits are said not to touch crates or compat.; read-code: The base commit is 8378e46d6b, the delta is 0a37f4599d..8378e46d6b, and the delta includes a label change in the engine.; read-code: The label folding is in crates, so it belongs to the delta under review.; inferred: The range could not be diffed, so the claim is unverified here. Verify: RC1: git diff 1972634975 8378e46d6b --stat -- eck/crates eck/compat must print nothing. Remedy: Print the empty diff in the note, or re-run the oracles on 8378e46d6b and name that commit.

### Prior findings

- F02-3 - fixed - Both named tools now resolve through CONTRACT_DIR (sign-in-observe.mjs:25, perm-twin.mjs:29); lib.mjs and crm-exec/tests/store_calls.rs:109 were not read, and the dry-run inventory of resolved inputs was not produced.
- F02-4 - fixed - viewer-scope.json is re-derived for v2.74.0 with one viewer-scoped object (v2.74.0-state.md:12) and coverage is compared by object id across the rename (state.md:67); checks.rs was not read.
- F02-6 - not-checked - doc 20:1-14 (pinned pair, digests, 0 unanswered) was not read.
- F03-1 - not-checked - doc 20:12 was not read; the pinned pair is claimed in v2.74.0-state.md:79-80.
- F03-7 - fixed - eck/contract/v2.74.0/viewer-scope.json exists and v2.74.0-state.md:12 names inboxThread as the one viewer-scoped object.
- F04-1 - fixed - Every oracle row names the pinned stack 3460 or 3480 (oracles.md:9-17); doc 19 was not read.
- F04-3 - still-open - crm-perm/src/lib.rs:719-721 still refuses a whole role that has row-level permissions, and the Channels note relies on that refusal; see finding #1.
- F04-6 - fixed - eck/compat/node-owned-objects.toml and record-derived-fields.toml both exist; their content was not read.
- F05-1 - not-checked - The only v2.59.3 literal left under crm-gateway/src is a comment at identity/project.rs:3 naming contract/v2.59.3/schema/metadata.json as the snapshot the projection walks; state.rs, startup.rs, permissions.rs and clientconfig.rs were not read.
- F05-2 - not-checked - crm-import and crm-state were not read; the migration reshapes view rows through hop_v2_59_to_v2_74 (viewmerge.rs:21,86).
- F05-3 - not-checked - No crate mentions UpdateTabPresence, so that half is moot on this branch; ROLES_QUERY and permission_json were not read.
- F05-4 - not-checked - Both compat files exist; formula fields and the inbox-naming flag were not read.
- F05-7 - not-checked - v2.74.0 has 38 client-config keys (v2.74.0-state.md:26, doc 19:64), so the 39-key claim is stale for this release; clientconfig.rs was not read.
- F07-2 - not-checked - checks.rs (stale mark, native identity) was not read.
- F07-5 - not-checked - gate.rs:177-182 lists the tables of removed types; crm-storediff/src/load.rs was not read.
- F07-6 - fixed - The migration reshapes through hop_v2_59_to_v2_74::reshape (viewmerge.rs:21,86); crm-views::apply is not on the path.
- F09-3 - still-open - The K5 rows (132 view rows, 98 content items, 14 roots) are still counted and not compared (state.md:87).
- F09-4 - not-checked - crm-migrate/src/lib.rs and build.rs (in-progress marker, leftovers, same_seed at build.rs:268) were not read.
- F09-7 - fixed - viewmerge.rs:107-188 refuses the conflict classes by name, including a row whose object the upgrade removes and the workspace edited (:133-142).

## Verdict: HOLD

The round-1 code findings are closed and nothing I read shows a wrong answer, a wrong write or a lost row, but the oracle table's build is not the branch head and that claim cannot be checked without a shell, and the brief's first invariant still omits the channel precondition its own note concedes.

### Blockers

_(none)_

### Unproven scenarios

- The session corpus (eck/corpus/v2.59.3, eck/corpus/v2.74.0) is not in this worktree, so nothing about what the frontends send was checked.
- oracles.md:3: that no commit after 1972634975 changed crates or compat (no shell in this consultation).
- The lifetime of a login token: compared at 16 minutes on the reference and 5 minutes on ours (v2.74.0-state.md:104); failed sign-ins before the cut-over were not asked on the reference (:106).
- The K5 rows of the inbox channel's views are counted, not compared (v2.74.0-state.md:87).
- crm-migrate/src/checks.rs, lib.rs and build.rs, crm-import, and crm-gateway/src/state.rs, startup.rs, clientconfig.rs and permissions.rs were not read.
- Whether the role entry of GetCurrentUser carries canAccessAllInboxChannels, which the reference answers true (currentUser.part-workspaceMember.session.json:48); no crate names it, so it may come from the imported role rows.
- The 172 cases that are not asked any more are named by object only (v2.74.0-served.md:15).
- The lock probe (once, before the copy) and the cut-over runbook were not read.

### First-run checklist (observable)

- [ ] crm-migrate prints touched, filled and removed types as in the evidence (timelineActivity, message, calendarChannelEventAssociation, workflowRun, attachment, messageChannelMessageAssociation, inboxThread | person, note, task, messageCampaign, pet, eckProbe | recordShare, accessGroup, workflowVersion) and rows_deleted 3.
- [ ] The result's seed record reads MIGRATION_COMPLETE from v2.59.3 to v2.74.0, keeps the import's steps, and the gateway starts on the result with no format or in-progress refusal.
- [ ] A store whose password was set after the import migrates without seed-differs, and the migrated store's password hash equals the live one.
- [ ] A refused run (held store, native change on calendarEvent, a kept view value naming a removed field) prints its refusal name and leaves nothing behind, or names what it could not remove.
- [ ] Continuity prints non-zero and equal crm_auth_session, crm_auth_login_token and crm_auth_attempt counts on both sides, equal password hashes, an equal crm_event count and an equal origin.
- [ ] crm-storediff of migrated against expected prints PASS with no view-row key marked only in B, and the state replay of the migrated store differs only on FindManyViews and FindMinimalMetadata paths of edited views.
- [ ] The write twin, the record reads of the five callers, the group-by twin, the sign-in twin and the live view twin print 0 different on the build of the merged commit, each with its commit hash, and the live view twin exits 0.
- [ ] A create that points at a record of an object the role cannot read answers the recorded relation-target refusal and writes nothing; the same as an update is refused by name (eck_unsupported).
- [ ] The first boot on the migrated store shows the People table with 80 rows, the named refusals and no console error.
