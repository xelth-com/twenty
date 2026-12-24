# Handoff 21 - MiniMax (mcode): acceptance-4

Date: 2026-12-24 07:22 local. Author: MiniMax (mcode) (model MiniMax-M4, effort max), mcode 0.8.8.
Reviewer: minimax :: MiniMax-M4 [mcode] (provider from -Provider, model from -Model; engine mcode (C:\Users\Dmytro\AppData\Roaming\npm\mcode.cmd); provider fingerprint 7ea2d561f637; harness mcode 0.8.8).
Preflight: ok: signed in (usable reply 16 min ago).
Roster: C:\Users\Dmytro\.codex\codex-consult-roster.json - entry 15 of 39 for -Provider minimax (engine applied).
Effort: max sent (requested max, mapping mcode-v1, by caps-v1: engine:mcode, any model; not confirmed by the provider). Consultation id: 820efa2b-c1f5-4362-a1dd-a061c6641023.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `mcode exec --model minimax/MiniMax-M4 --effort max --permission smart --no-ptc --output-format stream-json --input -` (prompt on stdin).
Isolation: the reviewer ran in a throwaway git worktree `C:\Users\Dmytro\AppData\Local\Temp\c3-kimi-wt-4d1a86ac637c46a0ac0a806acd48f0ad` of HEAD c648b143b49f84c7416751dff0ea9e8c987ac857 (removed after the run).
Parent thread: (none - new thread). Result thread: `mvs_18ec08e2f0254f049f6880e35929c42b` (source: events).
Brief: `eck/collab/wp-071/handoffs/20-claude-acceptance-4.md` (sha256 cc9eb477836c). Reviewed: c648b143b4, base c648b143b49f84c7416751dff0ea9e8c987ac857, tree sha256 1d7f8d509774, 0 changed files.
Bridge outcome: usable reply. Wall time: 656.3 s. Tokens: in 102280 (cached 2264208), out 42538, reasoning 0.
Engine turns: 1.
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s.
Verdict: HOLD - The measured fix closes F18-1 and the other findings of handoffs/18, but the new target-not-told guard still lets a marked store answer a write of an attachment of a message that the reference refuses to every member. Findings: 0 blocker, 1 major, 2 minor, 0 note (F21-1..F21-3, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/21-mcode-acceptance-4.reply.json`.
Raw event stream: `handoffs/21-mcode-acceptance-4.events.jsonl`.
Verbatim reply follows.

---

**Q1 - the findings of handoffs/18**

- **F18-1 closed.** `contract/v2.74.0/channel-visibility/writes-by-level.json` (576 requests) measures create, update, update-many, delete, restore and destroy of `calendarEventParticipant` (:6-173), `calendarEventTarget` (:174-341) and `messageParticipant` (:511-678) at every level: a role with the right writes whatever it sees of the event or message, and Guest is refused the same way at every level, so `compat/permission-intrinsics.json:680-741` is right as it stands. `callRecording` keeps no rule for any write (:742-761) and `crm-perm/src/enforce.rs:678-686` refuses by name when the table has no rule.
- **F18-2 closed, one loose end.** `docs/notes/v2.74.0-oracles.md:23` names the replay, the 43 differences and the exit 1; `contract/v2.74.0/round.json:82-87` is the comparison, and `corpus/round/evidence.sh:17-18` shows its exit is a `cmp` against the committed report. The second replay (`store-migration/state-replay-migrated.txt`, 17 differences, view names) is still not named in the table, and the report header still names no store and no reference.
- **F18-3 closed** (`docs/upstream/21-v2.59.3-to-v2.74.0-upgrade-commands.md:15` says twelve names); section 5 on `stored` not re-read.
- **F18-4 closed as decided.** `crm-perm/src/enforce.rs:1075` answers unsupported for an unsettled target even when the root is refused; the recorded unreadable-target answer stays (:1073).
- **F18-5 closed as stated.** `crm-import/src/main.rs:96` checks the objects the replaced mark names; `docs/notes/native-reads-all-objects.md:40` says so.
- **F18-6 closed.** `docs/notes/v2.74.0-served.md:22` names our own v2.59.3 engine as the baseline.

**Q2 - the new refusals**

`target-not-told` opens a path to a wrong write (finding #1): it refuses only an attachment whose relation columns are all empty (`crm-import/src/hidden.rs:65-85`), while `attachment` carries a dozen targets (`contract/v2.74.0/permissions/A-system/S.attachment.rest.one.member.json:21`). An attachment that hangs on a message and on a task passes, the store is marked, and a member may then write a row the reference refuses to every member (`writes-by-level.json:721-741`). The `callRecording` refusal is safe but wider than the measurement (finding #2). `rows-hidden` of the mark (`hidden.rs:141-160`) and `check_deleted` (`crm-migrate/src/gate.rs:112-139`, pointers of every untouched type at :255) close F19-1 and F19-3. No other system object hangs on an event or a message. Unmeasured: the many-forms and the `member` cell at some levels.

**Q3 - claims the evidence does not carry**

- `oracles.md:4` "every report it names is in the repository": `replay-report.json` (the state row, 92 equal) is nowhere under `eck/`, and the live-views report is committed under another name (`view-writes/live-twin/reference-against-ours.json`, run 3hc9v) - finding #3.
- `oracles.md:3` "later commits change tools, reports and notes, not crates or compat": no shell here - RC1.
- `oracles.md:11` "clippy; fmt clean": only `tests.txt` is in the manifest (`round.json:106-111`).
- `oracles.md:24` "each with a reason": the reason of the `callRecording` losses (`served/permissions.reasons.json:2`) is contradicted by the new measurement - finding #2.

**Q4 - HOLD.** One blocker: finding #1. Findings #2 and #3 can ride if they are written down. Not read: docs 18-20, the crm-gateway bodies, crm-views rows, identity ops, viewmerge, capabilities, doc 21 section 5, and the delta as hunks.

## Requested checks

- **RC1** (Q3), repository root, read-only: `git diff fc39f841ec 296dc44561 --stat -- eck/crates eck/compat`, then in `eck/` the `find crates compat Cargo.toml Cargo.lock -type f | LC_ALL=C sort | xargs sha256sum | sha256sum` of `round-manifest.mjs:5`. Settles it: no output, and the hash equals `sources_sha256`. 2 minutes.
- **RC2** (finding #1), workspace-write on a disposable v2.74.0: as the key create an attachment with `targetMessageId` and `targetTaskId` both set, import it, then as Member `updateAttachment`. Settles it: the reference refuses, ours must not write. 30 minutes.
- **RC3** (finding #3), repository root, read-only: `git ls-files eck | grep -E 'replay-report|view-live-twin'`. Settles it: the state report is not committed. 1 minute.
- **RC4** (finding #2), the same disposable stack, read-only on it: as Member `updateCallRecording` on a recording that hangs on no event. Settles it: the reference answers done, ours `eck_unsupported`. 20 minutes.

---

### Findings

- **F21-1** [major] `eck/crates/crm-import/src/hidden.rs:65`, `eck/crates/crm-import/src/hidden.rs:80`, `eck/crates/crm-import/src/hidden.rs:169`, `eck/docs/notes/v2.74.0-permissions.md:128`, `eck/contract/v2.74.0/permissions/A-system/S.attachment.rest.one.member.json:21` - The new target-not-told check refuses only an attachment row whose relation columns are all empty, so a store holding an attachment that hangs on a message and on another record is marked, and the engine then lets a member with the right update, delete, restore or destroy it, where the reference refuses every member write of an attachment that has a message. Trigger: A workspace with an attachment whose targetMessageId and one more target (task, note, person, company, dashboard, ...) are both set; crm-import marks the store; a member writes the row. Evidence: read-code: without_a_target keeps a row only when every relation join column of the object is null, so one non-null target column makes the row pass.; read-code: The attachment record carries targetTaskId, targetNoteId, targetPersonId, targetCompanyId, targetOpportunityId, targetDashboardId, targetMessageId, targetRocketId, targetPetId, targetPetCareAgreementId, targetEmploymentHistoryId, targetEckProbeId, targetDeviceId, targetEckProbeReqId and targetInboxThreadId.; read-code: On the reference an update of an attachment of a message is answered 'Record is not editable' to admin, member and demo at every level; only the key may write it.; read-code: The note says the API does not tell targetMessage, so the engine cannot know, and that the import refuses a store with an attachment that names no record. Verify: RC2: on a disposable v2.74.0 create as the key an attachment with targetMessageId and targetTaskId both set, import it with crm-import, then send updateAttachment as Member on ours and on the reference. Remedy: Refuse every attachment row whose targetMessage the API does not tell (today that is every attachment row), or refuse the object while the row rule's predicate field is unknown; otherwise write the precondition into invariant 1 and the open list of the brief.
- **F21-2** [minor] `eck/compat/permission-intrinsics.json:746`, `eck/contract/v2.74.0/served/permissions.reasons.json:2`, `eck/docs/notes/v2.74.0-served.md:16`, `eck/contract/v2.74.0/channel-visibility/writes-by-level.json:342`, `eck/docs/notes/v2.74.0-permissions.md:127` - Every write of callRecording is refused by name, including of a row that hangs on no event, although the new measurement settles that case (the role decides: admin, member and demo done, Guest refused), so the lost cases of callRecording carry a reason the committed evidence contradicts. Trigger: A marked store holding a callRecording without a calendarEvent (the row rule of the object exists for exactly those rows); a member updates or deletes it. Evidence: read-code: At level none the reference answers create and update of a callRecording by role: admin, member, demo and key done, guest refused.; read-code: callRecording has no rule for any write kind, only read, so every write is refused by name whatever the row holds.; read-code: The reason given for the lost writes of callRecording is that the recordings hold only rows without one, so the rule is not derived - the new file does hold them.; read-code: The note admits the refusal covers a recording without an event because the table does not look at the row. Verify: RC4: as Member send updateCallRecording on a recording that hangs on no event, on ours and on the reference. Remedy: Derive the rule for rows whose calendarEvent is empty (the field id is in the intrinsics) and refuse by name only the rows that hang on an event, or correct the reason in permissions.reasons.json and served.md to say the engine cannot tell which rows hang on an event.
- **F21-3** [minor] `eck/docs/notes/v2.74.0-oracles.md:4`, `eck/contract/v2.74.0/round.json:10`, `eck/corpus/tools/round-manifest.mjs:22` - The note says every report round.json names is in the repository, but the state row's replay-report.json exists nowhere under eck/, the live-views report is committed under another name, and the manifest records only the basename of the file it hashed, so a reader cannot hash the committed files against it. Trigger: A reader who checks the state row (92 equal) or the live view twin row against the committed files. Evidence: inferred: No file named replay-report.json or view-live-twin*.json exists under eck/; the only replay reports are the store-migration ones.; read-code: The committed live twin report is run 3hc9v, the run the manifest names as view-live-twin.3hc9v.json, under a different file name.; read-code: The manifest writes path.basename(report) and checks only that the file is newer than the round start; it never checks that the file is committed. Verify: RC3: `git ls-files eck | grep -E 'replay-report|view-live-twin'` in the repository root. Remedy: Commit the state replay report, and let the manifest write the repository path of each report and fail when that path is not tracked.

### Prior findings

- F02-4 - fixed - contract/v2.74.0/viewer-scope.json exists and crm-import/src/main.rs:84-87 reads the viewer-scope file by parameter.
- F02-6 - not-checked - docs/upstream/19 and 20 were not read this round.
- F03-1 - fixed - Every row of v2.74.0-oracles.md:12-21 names the pinned stack 3460 or 3480.
- F03-7 - fixed - Same evidence as F02-4: the viewer-scope file is a per-release artefact.
- F04-1 - fixed - The rows name pinned stacks; doc 19 was not read, so the claim that the old reference did not move rests on the table.
- F04-6 - not-checked - eck/compat was not searched for the two boundary lists this round.
- F05-1 - not-checked - The crm-gateway bodies (state.rs, startup.rs, permissions.rs, clientconfig.rs) were not read.
- F05-2 - not-checked - crm-views/src/rows.rs and crm-import/src/state.rs were not read.
- F05-3 - not-checked - crm-gateway/src/startup.rs was not read.
- F05-4 - not-checked - The boundary files and the formula/inbox-naming behaviours were not read.
- F05-7 - not-checked - contract/v2.74.0/client-config.json exists; its key count and the zone names were not checked.
- F07-2 - not-checked - identity/ops.rs and capabilities.toml were not read.
- F07-5 - not-checked - crm-migrate/src/gate.rs:160-171 refuses a table no definitions name and :239-244 lists the tables of removed types; crm-storediff/src/load.rs was not read.
- F07-6 - not-checked - The reshape path of crm-migrate was not read.
- F09-3 - still-open - Brief:36 and state.md:97: the K5 rows are counted on both sides, not paired.
- F09-4 - not-checked - The activation path of crm-migrate was not read.
- F09-7 - not-checked - viewmerge.rs was not read.
- F19-2 - fixed - writes-by-level.json measures create, update, update-many, delete, restore and destroy of the three objects on a channel; the many-forms and some member cells remain unmeasured.
- F19-5 - fixed - oracles.md:23 explains the exit 1 and round.json:82-87 is the byte comparison against the committed report (corpus/round/evidence.sh:17-18); the replay's own exit code is not in the manifest.
- F19-8 - fixed - docs/upstream/21-...:15 now says the list has twelve names.

## Verdict: HOLD

The measured fix closes F18-1 and the other findings of handoffs/18, but the new target-not-told guard still lets a marked store answer a write of an attachment of a message that the reference refuses to every member.

### Blockers

_(none)_

### Unproven scenarios

- Whether the merged tree equals the round's engine fc39f841ec: no shell in this consultation, so the diff and sources_sha256 were not computed (RC1).
- The many-forms (createMany, softDeleteMany, restoreMany, destroyMany, upsert) of the parts of an event or a message on a channel, and the member cell missing at some levels of writes-by-level.json.
- An attachment that hangs on a message and on another record: neither measured on the reference nor refused by the import (finding #1).
- Whether the state replay report of the round (92 equal) can be reproduced from a committed file (finding #3).
- The sessions row is from 2026-12-23 and an earlier build (v2.74.0-oracles.md:5).
- The K5 rows of an upgrade stay counted, not paired (F09-3).
- Not read: docs 18-20, the crm-gateway bodies, crm-views rows, identity ops, viewmerge, capabilities, doc 21 section 5, and the delta as hunks.

### First-run checklist (observable)

- [ ] crm-import on a workspace with an attachment that hangs on a message and on another record prints target-not-told and writes no crm_import_mark; on the seeded workspace it prints the mark and the seed record.
- [ ] The permission twin prints different: 0, notAsked: 0 and 4,168 cases, and lists the writes of callRecording under refused by name.
- [ ] A member's update of a part of a calendar event on a channel it cannot see is answered as the role answers, and the store-call net prints that a refused request touched no table.
- [ ] The store-call net prints 4503 cases ... 0 wrong with ECK_WP067_NET_STORE set, never skipped.
- [ ] crm-migrate prints its touched, filled, removed and unproven lists, refuses with native-record-names-deleted-row when a carried row names a row the upgrade deleted, and a refused run leaves nothing behind or names what it could not remove.
- [ ] The state replay of the migrated store prints 92 requests, 49 equal, 43 different, every printed path an id, a universalIdentifier or an updatedAt, and the round prints migration-replay: exit 0 (the comparison with the committed report).
- [ ] The round manifest lists its 18 reports with a hash, a time and an exit code, prints no OLDER THAN THE ROUND, and every file it names can be hashed in the repository.
- [ ] Continuity prints equal counts of crm_auth_session, crm_auth_login_token and crm_auth_attempt on both sides, equal password hashes and an equal origin.
