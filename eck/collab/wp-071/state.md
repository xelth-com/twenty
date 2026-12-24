# WP-071 - the council's record

## Framing round 1 (2026-12-02, panel 8ba35a8e: gpt-6.2-astra, qwen4-max, grok-4.7, gemini-4-hydrogen-high; brief `handoffs/01`)

All four ADVISE (no blocker); they converge on every question. What the supervisor took (each claim about our code checked):

| Point | Raised by | Decision |
|---|---|---|
| One release per engine and deployment; target v2.65.1 (not a dual-release engine, not skipping ahead) | all four | **adopted**. At the end, the newest published image is measured again; if its gap classes are the same, its tag may be merged in place of v2.65.1 before cut-over |
| The sync branch must stay short: release-NEUTRAL changes (tool parameters, tool tolerance of changed answers, the importer and the gateway taking the release as data, selection generation) land on `eck` first, passing on v2.59.3; only release-specific engine changes live on the sync branch; WP-072 is not folded into it | 02 Q1, 03 Q1, 04 Q1 | **adopted**; WP-072 waits until the adoption is merged |
| The reference-against-reference diff as drafted cannot separate the release from moved data (the old reference keeps moving, 210 upgrade commands changed data) and would count schema-invalid documents as changed answers | F03-1, F04-1, F02-6, F05-5 | **adopted**: a **pinned pair from one quiescent snapshot** - both stacks restored from the same dump, one left on v2.59.3, one upgraded to v2.65.1, workers stopped during runs, digests before and after; three comparisons kept apart (frozen vs its release, v2.59.3 vs v2.65.1 on matched inputs, ours vs v2.65.1); classes SHAPE / VALUE / SCHEMA-INVALID / UNANSWERED (retried, kept in the denominator) / NONDET; a document valid on one schema only is classed, never counted as a changed answer |
| A loss of previously served cases can pass behind "0 different + refused by name", and a new baseline would freeze the loss | F02-1 | **adopted**: promotion requires every case served on v2.59.3 to be served on v2.65.1 or explained by a changed answer of the reference |
| Record writes are switched on and have no oracle in the draft | F02-2, F03-2, F04-2 | **adopted**: the write twin with read-back (`twin-write.mjs`) on the pinned v2.65.1 stack, in stage 4 |
| Tools still write to or read from `v2.59.3` paths (sign-in observation, permission twin); the sign-in twin crashes on a null refresh token; 27 reads went unanswered and were not retried | F02-3, F03-4, F05-6, F03-3 | **adopted** -> stage 1a |
| The importer reused v2.59.3's viewer-scope file | F02-4, F03-7 | **adopted**: re-measured on v2.65.1 (stage 1b) |
| A populated deployment holds native-only records and view edits: a format change must migrate a store in place, not re-import | F02-5 | **adopted**: stage 2 includes the state migration format 2 -> 3 of an existing store, proved on a store seeded with native-only records and an edited view (02-RC1) |
| The gateway compiles v2.59.3 contract files, `APP_VERSION` and a 38-key client config in as constants | F05-1 (checked: `crm-gateway/src/{state,startup,permissions,clientconfig}.rs`) | **adopted**: the release becomes data selected at start (stage 1a on `eck`, v2.59.3 behaviour unchanged) |
| `crm-import` and `crm-state` share the view row types, so the state import (stage 2) needs the v2.65.1 view rows (stage 6) | F05-2 | **adopted**: the v2.65.1 view row types move into stage 2; stage 6 is the view WRITES only |
| A non-empty `rowLevelPermissionRules` makes `crm-perm` refuse the whole role (checked: `crm-perm/src/lib.rs` `has_row_level`); the v2.65.1 upgrade logged hundreds of `create_rowLevelPermissionRule` | F04-3 | **adopted**: counted in stage 1b; caller permissions (stage 4's core) come before the People-table check of stage 3 |
| The new start-up operations were recorded against the reference's client config, which advertises `IS_AI_CHAT_INBOX_ENABLED`; ours advertises no public flag; refusal-safety cannot be measured before `GetCurrentUser` works | F04-4, F03-5, F02-7 | **adopted**: measured with OUR client config once `GetCurrentUser` is served; a caller-independent answer (presence `true`, authorizations `[]`) only with a two-caller test; otherwise refused by name, each refusal and all together injected in a browser run (02-RC2) |
| `UpdateTabPresence` is not in `startup::OWNED`, so in development mode its forwarding marks the state stale every ~30 s | F05-3 | adopted -> stage 3 |
| The two compat lists of UPSTREAM_SYNC step 6 do not exist | F04-6, F05-4 | adopted -> stage 1b, from fact file 06 (v2.65.1) |
| Formula fields: measure whether the workspace has any before deferring | F03-8 | adopted -> stage 1b |
| `webPushVapidPublicKey`, three new zone names | F05-7 | adopted -> stage 3 (client config), stage 5 (zones) |
| Doc 16 says the twin has no `--no-baseline` | F03-6 | noted: true of the tool the stage-0 worker ran (before stage 3b merged into the sync branch) |

Next: stage 1 (`eck/docs/wp/WP-071-upstream-v2.65.1.md`).

## Framing round 2 - stage 2b-2, the migration of a store (2026-12-02, panel dca39a9a: gpt-6.2-sol, qwen4-max, grok-4.7; brief `handoffs/06`)

gpt-6.2-astra was held for acceptance by its weekly reserve, gemini out until 2026-12-09. All three ADVISE; blockers F08-1, F08-2, F09-1, F09-2.
The evidence is `docs/upstream/18-v2.65.1-store-upgrade.md` (stage 2b-1). What the supervisor took (each claim about our code checked):

| Point | Raised by | Decision |
|---|---|---|
| Not A (re-implementing the upgrade): K4 (one role per user-workspace, a `v5` hash) and K1 (channel columns from core tables) cannot be derived, so A refuses every store with members or turns into a re-import; it is paid again at every release | all three | **adopted** |
| Not a per-key three-way merge of the whole store (the brief's B): the engine does not author definitions or the non-view state, so their `updatedAt`, collection tokens, `$ord` and derived lists would conflict for nothing, and a natively destroyed record would come back from the upgraded seed | F08-1, F07 (framing), F09-1 | **adopted: substitute and carry.** The reference-owned part (definitions, every state entity but the view rows, roots, marks, control) is **substituted** from the import of the upgraded seed; the native part is **carried**: records, the six view row kinds, identity (users, memberships, passwords, sessions, keys). Nothing the engine does not author is merged |
| The native write surface is small and disjoint from this upgrade: record writes are on for six objects (`compat/capabilities.toml`: company, person, task, note, eckProbe, eckProbeReq), all among the 28 types the upgrade leaves equal; metadata writes are the view mutations only (`crm-gateway/src/state.rs`); no native user or member creation (`identity/ops.rs`); `workspaceMember`, `workflowRun`, `timelineActivity` and the channel associations have writes off | F07-2, grok (checked) | **adopted as the gate**: per release, *(what the workspace can write) x (types the upgrade touches)* must be empty except where a rule is proved; a native row or change on an upgrade-touched type, or on an input an upgrade rule reads (F09-1: e.g. a changed channel), refuses the **store** by name before anything is written. K1 for a new association and K4 for a native member are unreachable today and are refusals if met |
| Records: a seed row the workspace did not change takes the upgraded seed's row (U2, U3, U4 ride along); a changed or native-only row of an untouched type is kept as it is (`$rev` included); a seed row absent from the store was destroyed natively and stays gone; rows of removed objects are dropped (their tables too, F07-5) | F08-1, F08-2, F07-5 | **adopted** |
| View rows: three-way by id, base = the seed's rows; the keys the upgrade changed come from the upgraded seed, the keys the workspace changed from the store, reshaped (U5: `visibility` -> `isPrivate`, ...); a key both changed, an upgrade-deleted row the workspace edited, a native row on a removed object or field (U1 cascade), a natively deleted row the upgrade changed: **refused by name**; rows the upgrade created come from the upgraded seed; the order of the upgraded seed for its rows, the rule for native rows stated and proved | F09-7, F07-5, F08 Q2 | **adopted**; doc 18 section 4.2 is corrected (preservation has these exceptions) |
| A missing row in the upgraded seed is not evidence of a deletion: an unreadable object, a withheld field or an undrained queue look the same | F09-2 | **adopted**: coverage (unreadable objects, withheld fields, viewer scope) of both seed imports is compared first; a coverage loss refuses the store; the upgraded seed is imported only after its worker drained once (round 1, decision 3) |
| The seed: the quiescent dump AND its import (format N, the merge base). The store records its seed: the seed's id (dump digest, source, release, importer contract digest, time), the event sequence at the end of the import (the watermark between imported and native events) and per-object id sets or digests; today's import mark has none of it (`crm-store/src/mark.rs`) | F07-3, F08-4, F09-2 | **adopted**; the upgraded dump and its unmerged import become the next release's seed. Release-neutral, so it lands on `eck` too. A store without a recorded seed is refused by the migration (the demonstration store is re-seeded: nothing is deployed) |
| A deployment needs, at each cut-over, a place to restore its seed and run the release's image once, offline (no Node serves anything) | F09-8, qwen (to choose) | **adopted as a deployment precondition** (into `UPSTREAM_SYNC.md` and the cut-over runbook of stage 7); the owner may revise it |
| Cut-over is copy-and-swap: the migration writes a NEW store directory, never the live one; the result is validated, then a completion marker is written last; a store without it is refused at start; the old directory stays for rollback; writers are fenced during cut-over | F09-4, F08 (grok Q1) | **adopted** |
| The comparer does not compare sessions, credentials or the event journal (it counts them); the proof needs continuity invariants (sessions, password and key hashes, event origin / sequence / content) checked privately, never printed | F09-5, F08-3 | **adopted** |
| The comparer must pair newly generated rows by a one-to-one id map applied to every reference (children, roots), not pair within a type and compare raw values | F09-6 | **adopted** |
| Doc 18 section 5's rule "records equal including `$rev`" is wrong for edited stores (a native write bumps `$rev`; an import gives 1) | F07-1 | **adopted**: `$rev` compared against the store's own, not the expected store's |
| The proof: an **edit twin** on a THIRD restore of the dump (the pinned stacks and `wp071q-store` stay as they are): the same native edits made by the `eck` engine on a copy of the seed import and through the v2.59.3 API on the restore; a **pre-upgrade control** (the restore imported and compared with our edited store before any upgrade: the engine-vs-Node differences listed first); the restore upgraded by the v2.65.1 image (worker drained) and imported = the expected store; ours migrated and compared with the id map. Edits = exactly the served native writes (record create / update / soft-delete / restore / destroy on the write-on objects; a standard view edited, a custom view with children, a LIST view) plus refusal cases (a native view on a removed object; a change on an upgrade-touched type made in a test store). Also: the old directory untouched, a refused run leaves no servable directory, a second run is idempotent, a crash on each side of activation | F07-4, F08-2, F09 RC1-RC3 | **adopted**; the supervisor sets up the third restore (`stack-2593t`) |
| The migration must not write view rows through `crm-views::apply` (release-gated until stage 6) | F07-6 | adopted |
| A later release that touches a write-on type fires the gate; then a proved rule for that type, or a replay of the native changes into an old-image restore that upstream upgrades | F09 Q1 (alternative), F07 (unproven) | noted for the next release |

Next: stage 2b-2 in two parts - 2b-2a (the seed record, the migration tool, its unit tests, the unedited proof on the pinned pair) and 2b-2b
(the edit twin, cut-over failures, continuity).

## Acceptance round 1 on v2.74.0 (2026-12-23, panel d847c20b: Fable, MiniMax; brief `handoffs/10`)

Grok failed (balance). Both reviewers: HOLD, no redesign. Each point was checked in the code first; every one held at least in part.

| Point | Raised by | Decision |
|---|---|---|
| No sign-in oracle on v2.74.0 | F12-1 | **adopted**: `sign-in-twin.mjs`, all phases, reports in `contract/v2.74.0/sign-in` |
| Four oracles older than the last engine change | F12-2, F13-2 | **adopted**: every oracle run again on one binary, named by its commit |
| "5,558 cases" tests the rule, not the gateway | F12-3 | **adopted**: 4,168 cases asked of the gateway per caller. It found a wrong write: a create that points at a record the role cannot read was done, v2.74.0 refuses it. The crate test and the twin had both let it pass; both now fail on such a case |
| "Served before, served now" had no comparison | F12-4 | **adopted**: `served-cases.mjs`. 141 permission cases are lost, each with a reason; nothing else |
| White space of a label | F12-5 | **adopted**: recorded (16 cases), the rule follows JavaScript |
| `crm-migrate`: held store, removed ids in a merged row, report path and leftovers, types without proof, inputs of an upgrade command | F12-6, F12-7, F13-7, F12-11, F12-13, F13-6 | **adopted**, each with a test |
| Sessions through a cut-over shown only with none | F12-8, F13-4 | **adopted**: opened on the old release, carried, used, on the reference and on ours. It found that a password set after the import made the migration refuse the store; fixed |
| Reads of `message` and `calendarEvent` by the role alone | F12-9, F13-1 | **no change of the engine**: the key that imports is shown what a stranger is shown, hidden fields are withheld and refused by name, and the level that hides rows (`NONE`) does not exist on v2.59.3. A check before an import from a v2.74.0 stack is written down (`v2.74.0-permissions.md`, "Channels") |
| The migrated edited store was never asked | F12-10 | **adopted**: replayed against the reference that was edited and upgraded. The expected store: 92 of 92. The migrated one differs in ids and instants the upgrade makes at random; the K5 rows are named as not compared |
| The table "without edits" was older than the tool | F12-12 | **adopted**: run again, 0 differ |
| A view row without `overrides` | F13-3 | **explained**: the control, taken before any upgrade, has the same difference (WP-073) |
| 78 cases not compared, no list | F13-5 | **adopted**: listed, one reason |

The 46 framing findings have their statuses now.

## Acceptance round 2 on v2.74.0 (2026-12-23, panel 4cd1c5d1: MiniMax, Fable; replies `handoffs/15`, `16`)

Both HOLD, no redesign. Each point was checked in the code or on a stack first.

| Point | Raised by | Decision |
|---|---|---|
| The store-call net never ran on v2.74.0 and passed silently without its store | F16-1, F02-3 | **adopted**: ported, part of the round; without the store it is `ignored`, asked for without one it fails |
| A read of `message` and `calendarEvent` rests on a precondition nothing enforces | F15-1, F16-3, F04-3, F09-3 | **adopted, and worse than told**: measured with `SUBJECT`, `METADATA` and `NONE`, and with rules half made by a worker short of memory: the key is given 0 of 600 messages and no error. The import now refuses to mark a store when a shown row names one that was not (`rows-hidden`) |
| Live view twin exits 1 | F15-2, F16-2 | **adopted**: run on a store imported from the clone it is compared with |
| `connect` / `disconnect` refused | F15-3 | **nothing lost**: v2.59.3 refused them by name too; the module header said otherwise and is corrected |
| `UPGRADE_INPUTS` is kept by hand | F15-4, F16-4 | **adopted**: every command of the hop was read (`docs/upstream/21`). The eight names were right; four types written only where a row holds a certain value are added, and a type without a seed row whose stored fields the upgrade changes is refused (`native-record-on-reshaped-type`) |
| Reports name no build | F15-5, F16-5 | **adopted**: `round-manifest.mjs`, written by the script that runs the round |
| Tools default to v2.59.3; a partial run of the permission twin passes | F16-6 | **adopted**: the default is `REFERENCE_VERSION`; a case not asked fails the run |
| Served cases compared by operation | F16-7 | **adopted**: refusals only the new release gives are listed; a case not asked needs a reason |
| Two refusals beyond the recorded combination | F16-8 | **measured**: the reference gives a missing target the answer of an existing one; ours does now for a create, an update stays by name |

**Found while measuring F16-8**: Guest may change a `calendarEventParticipant` and a `calendarEventTarget` whose event hangs on a calendar channel Guest sees. Our engine answered "Record is not editable",
which is recorded only for rows on no channel. Now refused by name for these two and `callRecording`.

The round after these fixes: `docs/notes/v2.74.0-oracles.md` (commit `a3356e2093`). The live twin showed one more fault of its tool: a collection the reference listed for the first time was taken for a moved one. Fixed in the tool.

**Left open: F09-3.** Permissions are compared per caller and channel-dependent fields are refused by name, but the K5 rows of an upgrade (98 content items, 132 view rows, 14 roots) are counted and not paired.
MiniMax called it open, Fable did not check it.

## Acceptance round 3 on v2.74.0 (2026-12-24, panel 4b3211e6: MiniMax HOLD, Fable ACCEPT; replies `handoffs/18`, `19`)

MiniMax held for the claim that the engine of the round is the one of the branch (RC1: `git diff a3356e2093 3bde197f2b -- eck/crates eck/compat` was empty) and for F18-1. Each point was checked in the code or on a stack first.

| Point | Raised by | Decision |
|---|---|---|
| Writes of the parts of an event by a role with the right, by what the caller sees of the channel | F18-1, F19-2 | **measured, 576 requests** (`channel-visibility/writes-by-level.json`). Participants and targets: the role decides, as the engine did. `callRecording` of an event: no member may create, delete, restore or destroy it and an update needs the whole event; the engine would have done all of it. Every write of it is refused by name now |
| A row that names a row the upgrade deleted | F19-3 | **adopted**: `native-record-names-deleted-row`. Of the options and nullability of stored fields, one option goes on this hop, on a type that is an input |
| The hidden-row check looks at one run, the mark covers several | F19-1 | **adopted**: a run is checked with the objects of the mark it extends, and `crm-migrate` checks the upgraded seed itself (`rows-hidden`) |
| An update the role refuses skips the objects it points at | F18-4 | **adopted**: an unsettled target is a refusal by name; the recorded answer of a refused update stays |
| `--mark-only` | F18-5 | **kept, stated**: it replaces the mark and checks the objects it is given; 48 objects of the real store, nothing refused |
| The replay with exit 1; the summary of doc 21; the baseline of `connect` | F18-2, F19-5, F18-3, F19-8, F18-6 | **adopted**: the round compares that replay with the committed one, the texts are corrected |
| The browser is not in the manifest; the manifest does not prove its build | F19-4, F19-6 | **adopted**: three browser reports in the round; `sources_sha256`, which anybody can make from the commit; the scripts are in `corpus/round` |
| A refusal whose share rose is not listed | F19-7 | **adopted** in `served-cases.mjs`; a listed refusal still needs no reason |
| Clause (b) of the store-call net says more than it checks | F19-9 | **adopted**: the header names the exception |

**Found while measuring F18-1**: an `attachment` of a message has the same rule, no member may write it, and the API does not tell its `targetMessage`. The engine cannot know, so the importer refuses a store with an attachment that
names no record (`target-not-told`). The seed has none.
(**Wrong**, see round 4: the API does tell `targetMessage`, the guard caught nothing and is gone.)

The round after these fixes: `docs/notes/v2.74.0-oracles.md` (commit `fc39f841ec`), 0 different. 45 more permission cases are refused by name than before, all writes of `callRecording`.
One lane failed at first: a script took exit files of the round before for its own and killed its gateway. The script is fixed, the oracle was run again on the same binary.

## Acceptance round 4 on v2.74.0 (2026-12-24, MiniMax alone: HOLD; reply `handoffs/21`)

MiniMax held for F21-1. Each point was checked first; the first one turned out worse than it was told.

| Point | Raised by | Decision |
|---|---|---|
| An attachment that hangs on a message and on another record passes the import guard, and a member may then write it | F21-1 | **true, and the guard was void.** My claim of round 3 was wrong: the metadata API does tell `targetMessage`. It is a branch of a morph relation, which the page's `fieldsList` leaves out and `fields` has, so I looked in the wrong list. The guard is removed. The rule of `attachment` names its field again (`contract/v2.74.0/permissions/row-rule-fields.json`, recorded from the API), and a member's write of a record under a row rule is decided by the record: a row whose field is set is refused by name, the others go by the role; the key is not held to the rule, as on the reference. A write that sets the field itself stays refused by name for everybody |
| Every write of `callRecording` is refused by name, also of a recording on no event, which was measured | F21-2 | **adopted**, by the same check: the role decides for a recording on no event. The 45 cases lost in round 3 are served again |
| The manifest names basenames; the replay report of the state row is nowhere | F21-3 | **adopted**: `round-manifest.mjs --place` writes the path of each report in the repository and fails for one that is not tracked; the state row's report is `contract/v2.74.0/round/replay-report.json`; `tests.txt` carries the exits of clippy and fmt. The twin of the row rules is a report of the manifest too |
| The second replay is not named in the table | noted in the reply | **adopted**: `state-replay-migrated.txt` is named in the row of the migrated store, with the reference it asked (3460, which has no edits) |

Measured for it on the disposable stack (3540): `channel-visibility/writes-by-level.json` now asks the creates too (600 requests: nobody, the key neither, may create a recording on an event or an attachment on a message), and
`corpus/round/row-rule.sh` asks 100 writes of records under the two rules of ours and of the reference: 61 equal, 39 by name, 0 different (`v2.74.0-permissions.md`). No member write of an attachment of a message and a task is done, here as there.

**What the first round after these fixes found** (`8fe61627fc`), both before anything was pushed:

1. My fix refused every member write of an attachment by name: the gateway's own stored `fieldsList` lacks the morph branch too, so the rule found no field. `served-cases` caught it (24 cases lost without a reason). `Intrinsics::with_fields` now resolves the
   field of a rule from the definitions (`731d1250d1`).
2. The browser run failed: a table view made in one session opened blank in the other. It is a race of the page of v2.74.0, which reads all views again when a view arrives by event and puts the answer over its columns; an answer made before the columns
   and given after their events wipes them. The reference is exposed too (a clone: none of 6 turns undisturbed, 2 of 3 with that answer held for 3 s); its frames leave 0.1 to 0.3 s after the commit, ours left at once, and ours was blank in 3 turns of 17.
   Two changes in the gateway (`b5ce0749bf`, `6b7b432b4e`): a state read overtaken by a view write is made again (after four in a row, the fifth with the view writes held back), and the frames of a view write leave 150 ms after its commit, in order. The change is
   release-neutral in code; only the page of v2.74.0 needs it, so it lands with this branch. A reader with no context (an Opus worker) reviewed the first version and found six points, all adopted with a test each: the answer was copied after the look, frames
   queued before a cut survived it, a dropped state counted as not newer, a reread skipped the stale refusal, and two tests could pass with the feature broken. The browser tool fails a blank table again and `view-browser --loop 20` is a lane of the round (`view-race`).

**The round on `6b7b432b4e`** (binary `b977adc110c14f4e…`, sources `d391bf0f…`; `full-check.sh` and `round.sh` side by side, 2026-12-24 11:23 to 13:33 UTC; `docs/notes/v2.74.0-oracles.md`, `contract/v2.74.0/round.json` with the place of every report), 0 different anywhere:

- 2,073 tests, 0 failed; clippy and fmt clean. State 92 of 92. Record reads 430 equal, 194 by name of 624. Writes 1,206 equal, 195 by name of 1,401. Group-by 555 and 258 of 813. Recorded view writes 428, 113 by name, 78 not compared of 619.
  Live view twin, sign-in and the migrated store as in round 3.
- Permission cases of the gateway: 2,529 equal, 1,513 by name, 126 not compared of 4,168. Against round 3 that is 50 more equal: the writes of a recording are answered again. The rule over its 5,558 cases: 0 different, 163 unsettled (214). Store-call net: 0 wrong of 4,503.
- The two row rules, ours against the disposable stack: 100 writes, 61 equal, 39 by name, 0 different. Every member write of an attachment that hangs on a message and a task is refused by name (the reference refuses the four single writes and its update-many changes no row).
- Served on v2.59.3: 144 lost (189 in round 3), each with a reason, none without.
- Browser: first boot, 12 gestures, 7 steps, and the view made in one session and opened in the other 20 times: no table blank (3 of 17 before the two changes, on the same kind of build).
- `refusals.sh` beside the round: the five stores the migration must refuse are refused, nothing left behind (not in the manifest).

Not measured, and said in the notes: the many-forms of the parts of an event or a message on a channel.

## Acceptance round 5 on v2.74.0 (2026-12-24, MiniMax alone: ACCEPT; reply `handoffs/23`)

MiniMax accepted: F21-1 to F21-3 closed, no blocker. Three points, each checked against the code, each true.

| Point | Raised by | Decision |
|---|---|---|
| "No answer is older than a view write committed before it was ready" says more than the code: the look compares the state in memory, which a write swaps after its commit in the store | F23-1 | **true, reworded** (`v2.74.0-browser.md`): no answer is older than a view write that was in place when the read looked, and the delay of the frames is counted from the swap. What the page needs holds: the frames are queued after the swap, so an answer whose look saw none is ready before that write's 150 ms begin. No engine change |
| A read overtaken four times in a row waits for the lock of the view writes, which a write holds through its store write | F23-2 | **written down, not changed**: one write bounds the wait and both sides take the locks in the same order. A timed fallback would bring the blank table back in that very case. To look at again with WP-073 |
| The reason of the lost case `S.callRecording.write.update.guest` names the channel rule, where the twin shows "Record is not editable" for a recording on no event | F23-3 | **true, amended**: the case has a reason of its own; `served-cases` made again: 144 lost, none without a reason, only that reason changed |

Its requested checks. RC1, run here: `git diff 6b7b432b4e HEAD -- eck/crates eck/compat` is empty and the hash of the sources made from the commit is the manifest's. RC2 and RC3 are conceded by reading the code; no test was added. RC4: read, amended.
RC5 (delete-many, restore-many and destroy-many of a hung record, asked of the reference) was not run: any write that reaches a hung row is refused by name here, so it bears on how much is refused, not on a wrong answer (`v2.74.0-permissions.md` says so).

Its unproven list names two gateway processes on one store. A store is held by one engine (its lock, which `crm-migrate` also refuses by name), so there is one process.

Found while checking, raised by nobody: `sources_sha256` covers `crates`, `compat` and the two Cargo files, but the build also embeds files of `contract/` (`js-golden`, and of the release `client-config.json`, `schema/metadata.json` and
`schema/full-selection`). None of them changed since `6b7b432b4e` (`git diff` over those paths is empty). The recipe of the hash takes them in at the next round.

**Decision**: accepted. `eck-sync/v2.74.0` goes into `eck` by fast-forward, the demonstration moves to v2.74.0, and the v2.59.3 reference stays until the first clean week. Open as before: WP-072, WP-073, F09-3.
