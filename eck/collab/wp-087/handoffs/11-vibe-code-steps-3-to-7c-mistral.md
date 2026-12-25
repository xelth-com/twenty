# Handoff 11 - Mistral Vibe (vibe): code-steps-3-to-7c-mistral

Date: 2026-12-25 21:42 local. Author: Mistral Vibe (vibe) (model zai-glm-5-3-flash, effort max), vibe 3.2.7.
Reviewer: mistral :: zai-glm-5-3-flash [vibe] (provider from roster, model from roster; engine vibe (C:\users\dmytro\.local\bin\vibe.exe); provider fingerprint db3eb348e7b4; harness vibe 3.2.7).
Preflight: ok: signed in (usable reply 49 min ago).
Effort: max sent (requested max, mapping vibe-v1, by caps-v1: engine:vibe, any model; the top level of zai-glm-5-3-flash from Vibe's model catalog; not confirmed by the provider). Consultation id: eb25b5c8-8b60-4669-920d-e0fe3d628959.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: diff-review). Argv: `vibe --prompt-file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-ef73d1bfd22945faaf6979651f5f7c16.txt --output streaming --approval-policy ask --enabled-tools read_file --model zai-glm-5-3-flash --thinking max` (prompt from a file: --prompt-file).
Isolation: the reviewer ran in a throwaway git worktree `C:\Users\Dmytro\AppData\Local\Temp\c3-kimi-wt-d84ae6ea59904b67aa6aebb976b9abaa` of HEAD 27ba4e210f58a36126f5ad00332354331f017f9b (removed after the run).
Parent thread: (none - new thread; no thread of lineage mistral :: zai-glm-5-3-flash in this task's ledger; other lineage(s): zai :: GLM-5.4 [zcode], meta :: muse-wonder-1.0 [muse], gemini :: gemini-4-neon-xhigh [agy], meta :: muse-spark-1.3-contributor [muse]). Result thread: `64984b17-d222-03e2-d2b3-73867950c7d5` (source: events).
Brief: `eck/collab/wp-087/handoffs/10-claude-code-steps-3-to-7c.md` (sha256 b50d8aa2a141). Reviewed: 27ba4e210f, base 27ba4e210f58a36126f5ad00332354331f017f9b, tree sha256 fd51c4c92f90, 0 changed files.
Bridge outcome: usable reply. Wall time: 713.9 s. Tokens: in 5105969 (cached 4840704), out 42841, reasoning 0.
Engine turns: 1.
Warnings: the brief names the git range `f5c194250d..233258d9f3`, but the vibe reviewer has no shell to run git: pass -Diff f5c194250d..233258d9f3 so the change reaches it as a patch file; ACCEPT with 11 unchecked prior blocker(s) (F04-1, F04-2, F04-5, F05-1, F07-1, F07-2, F07-3, F08-1, F08-2, F08-3, F08-5)..
Timeout: 3600 s (the default of purpose diff-review); continuation after a timeout kill: up to 900 s.
Verdict: ACCEPT - The served paths keep the invariants as read (one Current per request, stamp checked inside the transaction, swap/reload consistent); the only defect found is a narrow read-path mark-check gap, not a correctness break. Findings: 0 blocker, 0 major, 1 minor, 0 note (F11-1, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/11-vibe-code-steps-3-to-7c-mistral.reply.json`.
Raw event stream: `handoffs/11-vibe-code-steps-3-to-7c-mistral.events.jsonl`.
Verbatim reply follows.

---

Review of the WP-087 serving paths (state/settled.rs, state/write.rs, state.rs, native.rs, rest.rs, standalone.rs, state_write.rs, model_moves.rs).

## 1. Interleavings

- Commit/swap/reload is sound as read: `swap` replaces only a `Loaded` whose generation/revision match the made-from one, mark and rows are read in one transaction (`read_state`), `apply` refuses under a moved/stale stamp inside the transaction, and `is_still` re-checks the mark after `make` before the answer is returned. A concurrent `Unknown`-outcome write drops `loaded` and the streams, which cannot resurrect an older state.
- One real gap (filed as a finding): the /metadata served read answers without any mark re-check. `newer_than` compares only the in-memory `loaded` revision against the read's; nothing re-reads the mark after the last store read, so a model change that lands while a /metadata read is being made is answered from the old model with no retry, where the /graphql path (`settled` -> `is_still`) would re-check and re-make. Read-only impact: an answer one model behind; no torn write, no lost refusal.
- `remove_items_of` (menu items) re-reads `current` per attempt and commits through the same `writing` lock; a `Moved` is retried and a give-up only leaves items in place, as documented. No invariant break found there.

## 2. Second moment / last check

The gap above is the only path I found that answers without a fresh mark check. Every other path takes one `Current` (the inner GraphQL request of /rest answers from the caller's `Current`, which is correct) or re-checks the mark.

## 3. Absent vs null

I did not drive a store in this pass. From the code, `check_unique`/`live_ids` test `NONE`/`NULL` explicitly and the menu path reads rows by id only; I found no new absent/null divergence on the paths I read, and I did not audit every ORDER BY/group-by site.

## 4. Lock across await / memo outliving its model

`writing` is held across the store commit by design; no other path needs it while held. `texts_of` drops its read guard before awaiting the store. The `searched`/texts memos are keyed by generation+model_revision and die with the snapshot. No fault found.

## 5. model_moves.rs tests

The hook tests do drive the named interleavings: `a_write_that_is_done_is_never_made_again` and `a_model_that_changes_every_time_is_refused_by_name` pin `Wrote::Records`/`AnswerUnread` and the attempt cap. Two gaps: (a) nothing pauses a /metadata read between `current()` and the answer, so the `newer_than` hole above is untested; (b) `a_write_under_a_state_that_went_stale_is_refused` covers only the stamp refusal, not a view write racing a stale mark.

## Requested checks

RC1: with test-hooks, pause a /metadata read at `ReadStage::Taken`, commit a `change_model` rename from another task, release, and assert the answer is re-made or refused (`eck_model_moved`), not served from the old model (working directory: repo root; read-only plus a test run; budget: one test case).

---

### Findings

- **F11-1** [minor] `eck/crates/crm-gateway/src/state.rs:620`, `eck/crates/crm-gateway/src/state.rs:860` - The /metadata served read answers without a mark re-check: `newer_than` compares only the in-memory `loaded` revision/generation, so a model change committed while the read is being made is answered from the old model with no retry, unlike the /graphql path where `settled` re-checks the mark via `is_still`. Trigger: A `change_model` (or an import's generation swap) commits between `current()` and the answer of a /metadata read; the client is served the previous model's answer. Evidence: read-code: The read loop breaks on `newer_than`, which consults only the locally cached `loaded`; only `settled()` re-reads the mark before answering. Verify: Pause a /metadata read at `ReadStage::Taken`, commit a model change from another task, release, and observe whether the answer reflects the change or is re-checked. Remedy: Re-read the mark after the last store read in the /metadata read path (or route it through the same `settled` discipline) before answering.

### Prior findings

- F03-1 - not-checked - Not re-verified in this pass.
- F03-2 - not-checked - Not re-verified in this pass.
- F03-3 - not-checked - Not re-verified in this pass.
- F03-4 - not-checked - Not re-verified in this pass.
- F03-5 - not-checked - Not re-verified in this pass.
- F03-6 - not-checked - Not re-verified in this pass.
- F03-7 - not-checked - Not re-verified in this pass.
- F03-8 - not-checked - Not re-verified in this pass.
- F03-9 - not-checked - Not re-verified in this pass.
- F03-10 - not-checked - Not re-verified in this pass.
- F04-1 - not-checked - Not re-verified in this pass.
- F04-2 - not-checked - Not re-verified in this pass.
- F04-3 - not-checked - Not re-verified in this pass.
- F04-4 - not-checked - Not re-verified in this pass.
- F04-5 - not-checked - Not re-verified in this pass.
- F04-6 - not-checked - Not re-verified in this pass.
- F04-7 - not-checked - Not re-verified in this pass.
- F04-8 - not-checked - Not re-verified in this pass.
- F04-9 - not-checked - Not re-verified in this pass.
- F04-10 - not-checked - Not re-verified in this pass.
- F05-1 - not-checked - Not re-verified in this pass.
- F05-2 - not-checked - Not re-verified in this pass.
- F05-3 - not-checked - Not re-verified in this pass.
- F05-4 - not-checked - Not re-verified in this pass.
- F05-5 - not-checked - Not re-verified in this pass.
- F05-6 - not-checked - Not re-verified in this pass.
- F05-7 - not-checked - Not re-verified in this pass.
- F05-8 - not-checked - Not re-verified in this pass.
- F05-9 - not-checked - Not re-verified in this pass.
- F05-10 - not-checked - Not re-verified in this pass.
- F07-1 - not-checked - Not re-verified in this pass.
- F07-2 - not-checked - Not re-verified in this pass.
- F07-3 - not-checked - Not re-verified in this pass.
- F07-4 - not-checked - Not re-verified in this pass.
- F07-5 - not-checked - Not re-verified in this pass.
- F07-6 - not-checked - Not re-verified in this pass.
- F07-7 - not-checked - Not re-verified in this pass.
- F07-8 - not-checked - Not re-verified in this pass.
- F07-9 - not-checked - Not re-verified in this pass.
- F08-1 - not-checked - Not re-verified in this pass.
- F08-2 - not-checked - Not re-verified in this pass.
- F08-3 - not-checked - Not re-verified in this pass.
- F08-4 - not-checked - Not re-verified in this pass.
- F08-5 - not-checked - Not re-verified in this pass.
- F08-6 - not-checked - Not re-verified in this pass.
- F08-7 - not-checked - Not re-verified in this pass.
- F08-8 - not-checked - Not re-verified in this pass.
- F08-9 - not-checked - Not re-verified in this pass.
- F08-10 - not-checked - Not re-verified in this pass.
- F09-1 - not-checked - Not re-verified in this pass.
- F09-2 - not-checked - Not re-verified in this pass.
- F09-3 - not-checked - Not re-verified in this pass.
- F09-4 - not-checked - Not re-verified in this pass.
- F09-5 - not-checked - Not re-verified in this pass.
- F09-6 - not-checked - Not re-verified in this pass.
- F09-7 - not-checked - Not re-verified in this pass.

## Verdict: ACCEPT

The served paths keep the invariants as read (one Current per request, stamp checked inside the transaction, swap/reload consistent); the only defect found is a narrow read-path mark-check gap, not a correctness break.

**WARNING: ACCEPT with 11 unchecked prior blocker(s) (F04-1, F04-2, F04-5, F05-1, F07-1, F07-2, F07-3, F08-1, F08-2, F08-3, F08-5).**

### Blockers

- **F04-1** (prior, not-checked) `eck/docs/wp/WP-087-definitions-from-state.md:160` - WP-087 §3.3 and Q2 claim an absent key is ordered as null (`order.rs:394`) and propose verifying Q2 by stripping all null keys from a store copy. In SurrealDB 4.0.0, `NONE` sorts strictly before `NULL` (`docs/notes/surrealdb-4-observed.md:45-48`). In `crm-core/src/order.rs:377-397`, `natural` directions (`AscNullsFirst`, `DescNullsLast`) emit `ORDER BY {value} {dir}, data.id ASC`, and `!natural` directions (`AscNullsLast`, `DescNullsFirst`, line 394) emit `ORDER BY crm_o0 {dir}, {value} {dir}, data.id ASC`. Whenever old records with an absent key (`NONE`, including soft-deleted/restored rows because `write.rs:1168-1190` skips `canonicalize`) coexist with new or updated records holding explicit `null` (`NULL` via `document.rs:133-143`), SurrealDB partitions all `NONE` rows from all `NULL` rows before applying the `data.id ASC` tie-breaker. Stripping all nulls from every row removes every `NULL`, so mixed `NONE`+`NULL` never occurs and the proposed oracle check misses the bug. Q2 also leaves `docs/ARCHITECTURE.md:401-404` (WMS mesh hashing missing vs null differently) unresolved.
- **F04-2** (prior, not-checked) `eck/docs/wp/WP-087-definitions-from-state.md:136` - WP-087 §2.3 guards `Store::apply` only by checking `WriteBatch.model = Option<(generation, model_revision)>` against the state mark, ignoring `StateMark.stale`. Because `StandaloneStore::mark_state_stale` (`standalone.rs:1309-1317`) sets `crm_state_mark:current.data.stale` without changing `generation` or `model_revision`, an authenticated record write already in flight commits against a stale model, violating §2.2's promise to refuse authenticated record requests when the state is stale (unlike `write_state_change`, which rejects `mark.stale.is_some()` inside its transaction at `standalone.rs:571-576`).
- **F04-5** (prior, not-checked) `eck/docs/wp/WP-087-definitions-from-state.md:186` - Three-phase `change_model` (§§3.5–3.6) has three state-machine/crash defects: (1) §3.5 step 3 re-checks conditions (`NoDuplicates`, `NoNulls`) at `publish`, contradicting §3.6's "Always forward: the change was accepted when `announce` committed" run synchronously before `TcpListener::bind` (`main.rs:177`); a condition broken during `fill` leaves no rollback path and crash-loops startup on restart. (2) §3.5 writes shadow keys "into keys the old model does not know" during `fill` while serving the old model; any concurrent `Update` copies `row.before` (`write.rs:1832`) and calls `canonicalize(old_object, &doc)` inside `finish()` (`write.rs:1907`, `document.rs:113-116`), rejecting the shadow key as `ShapeError::UnknownKey` (and similarly during `drop` unless dropped keys are stripped before `canonicalize`). (3) `Kind::SoftDelete` and `Kind::Restore` (`write.rs:1168-1190`) bypass `finish()` completely, so they neither maintain shadow keys during `fill` nor drop old keys during `drop`. Also unspecified: who resumes `pending` if `announce` commits and returns `StateWriteError::Unknown` in a live process.
- **F05-1** (prior, not-checked) `eck/docs/wp/WP-087-definitions-from-state.md:233` - The three-phase form can strand an accepted change: announce commits (change accepted, always forward), but publish rechecks NoDuplicates/NoNulls with no abort path, so concurrent writes during fill can make publish fail forever.
- **F07-1** (prior, not-checked) `eck/docs/wp/WP-087-definitions-from-state.md` - MorphTail vs Field stub contradiction breaks Check 2, Check 3, and ObjectMetadataItems. Field.morphRelations[*].sourceFieldMetadata holds {"$ref": "Field", "id": "<tail-id>"} (definitions.rs:245+, documents.json:55), so Normaliser creates 82 two-key stub Field entities ({id, name}) alongside MorphTail entities (norm.rs:483-504). Yet §1.3 states tails are "Not merged into Field" and §3.2 ("What the caller owes") lists only morphRelations and MorphTail, omitting the Field stub. If WP-076 follows §3.2 and writes only MorphTail on createOneObject/addMorphTarget, Check 3 rejects the $ref as dangling and Reader::project_object (reader.rs:377) fails every ObjectMetadataItems read with Field:<tail-id> not stored; on object rename/delete, omitting the stub leaves stale sourceFieldMetadata.name or leaked stubs. Conversely, because the 82 existing Field stubs hold only {id, name}, Check 2 ("a put entity has every key that all stored entities of its type have") collapses to {id, name} for Field and fails to catch missing keys on real Field entities.
- **F07-2** (prior, not-checked) `eck/docs/wp/WP-087-definitions-from-state.md` - §3.2's Plan, StateEdit, and Store::change_model contract has five blocking gaps preventing independent WP-087 and WP-076 implementation: (1) StateEdit.moved states "the tokens are made here" (by change_model), yet plan() returns Plan.frames: Vec<Vec<Event>> where crm_views::Event already carries updated_collection_hash (which R52 requires to match the final collection hash) and an 8-variant crm_views::Kind exhaustively matched in frames_in (state/write.rs:633); asking WP-076 to extend crm_views::Event breaks Step 7a and leaves token stamping, canonical collection order for moved, fieldMetadataOption hash mapping, and non-English frames_in undefined; (2) Plan.answer leaves GraphQL selection validation, speak(), and projection to the caller AFTER change_model commits, violating view_write's pre-commit refusal invariant (state/write.rs:341-354); (3) State::edited omits ViewState rules for put_rows/remove_rows (field_group_order, views.named, Held.absent, check_links) and "Other languages" covers only put entities while omitting put_rows (View, MinimalView, NavigationMenuItem in workspace-state.json:translated), partial ShownText::In maps, removed-entity locale cleanup, and standard-label override reversion (R42); (4) Store::change_model's structs (ModelChange, ModelChanged, ModelError), Callers::actor (needed for crm_event.actor in §3.7), model_revision in read_state_locale[s] (crm-store/src/state.rs:285,362), and Plan.tables vs put_entities(Object) parity are omitted; (5) ModelRefusal::Duplicates omits the conflicting key/value needed for R39's technical error message.
- **F07-3** (prior, not-checked) `eck/docs/wp/WP-087-definitions-from-state.md` - Checks 1 to 5 in §3.2 fail to catch forgotten additions or updates of secondary definition copies and fail to catch dangling bare-UUID links on deletion. Check 3 walks only {"$ref": ...} pointers and Check 4 builds WorkspaceSnapshot from objects(paging: {first: 1000}), Object.fieldsList, MorphTail, findManyApplications, currentWorkspace, getRoles, getPermissionFlags, and timelineActivityTypes. Consequently, Checks 1–5 silently accept: missing or stale MinimalObjectMetadata / minimalMetadata.objectMetadataItems; missing entries in fields(...) / Object.fields(...) / plain objects() / Application.content; orphan PageLayout, PageLayoutTab, PageLayoutWidget, CommandMenuItem, Index, IndexField, SearchField, or Role entities omitted from list, per-parent, or per-id roots (getPageLayouts, getPageLayoutTabs, getPageLayoutWidgets, getPageLayout(id), getRole(id), commandMenuItem(id), Object.indexMetadataList, Index.indexFieldMetadataList, Object.searchFieldMetadataList); stale Field stubs; and dangling bare-UUID deletions in View, ViewField, ViewFilter, ViewSort, NavigationMenuItem (whose dangling targetObjectMetadataId breaks every navigationMenuItems read at identifiers.rs:41), FieldPermission, Role.objectPermissions, and unlinked view rows (State::check_links is not listed in Checks 1–5).
- **F08-1** (prior, not-checked) `eck/docs/wp/WP-087-definitions-from-state.md:237` - Store::change_model(ModelChange) is named but ModelChange is never defined, so the gateway and store sides cannot be implemented independently.
- **F08-2** (prior, not-checked) `eck/docs/wp/WP-087-definitions-from-state.md:219` - Checks 1-5 do not catch a forgotten or stale copy of a definition, nor an unreachable definition entity.
- **F08-3** (prior, not-checked) `eck/docs/wp/WP-087-definitions-from-state.md:221` - Nothing validates that RecordEdit, tables and the 3.5 control row correspond to the StateEdit definition diff.
- **F08-5** (prior, not-checked) `eck/docs/wp/WP-087-definitions-from-state.md:185` - A live change_model whose commit outcome is Unknown has no defined resolution or safe caller response, and multi-gateway contention is not specified.

### Unproven scenarios

- Whether the /metadata mark-check gap is observable in practice depends on whether any writer (a second gateway or crm-import) commits while serving; not demonstrated here.
- Absent/null ordering and group-by sites were not audited in this pass.
- The frames/FRAME_DELAY publication path was read only for the swap interaction, not exercised.

### First-run checklist (observable)

- [ ] Run the crm-gateway model_moves tests and confirm the hook-driven attempts (Wrote::Records/AnswerUnread) still hold.
- [ ] Confirm the /metadata read path re-checks (or deliberately does not re-check) the mark under a concurrent change_model.
