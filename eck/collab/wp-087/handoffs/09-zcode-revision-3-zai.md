# Handoff 09 - GLM (zcode): revision-3-zai

Date: 2026-12-25 13:52 local. Author: GLM (zcode) (model GLM-5.4, effort max), zcode 0.18.4.
Reviewer: zai :: GLM-5.4 [zcode] (provider from roster, model from roster; engine zcode (C:\Program Files\ZCode\resources\glm\zcode.cjs); provider fingerprint 2f5210acc5f3; harness zcode 0.18.4).
Preflight: ok: signed in (usable reply 0 min ago).
Effort: max sent (requested max, mapping zcode-v1, by caps-v1: engine:zcode, any model; not confirmed by the provider). Consultation id: 8d8128e4-fc3a-4123-81bd-c880855ef6d4.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: core-contract). Argv: `zcode --mode plan --disallowed-tools Write,Edit,Bash,TodoWrite,Skill --no-color --no-browser --output-format stream-json -p Your brief is the file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-67943e0629c140c182e7dcd0db9f092a.txt. Read it completely first, then follow it; answer in the format it requires.` (a pointer to the prompt file, inline in argv: -p).
Isolation: the reviewer ran in a throwaway git worktree `C:\Users\Dmytro\AppData\Local\Temp\c3-kimi-wt-3a21a73e169241babd7c0657507d4856` of HEAD 79ca54e1d521e7ea61e293f4139dacc84d609026 (removed after the run). The main working tree was dirty at launch; the reviewer saw the committed HEAD only.
Parent thread: (none - new thread). Result thread: `sess_440a2937-f3dc-4727-9215-c3be6f8447c4` (source: events).
Brief: `eck/collab/wp-087/handoffs/06-claude-revision-3.md` (sha256 ba895c747517). Reviewed: 79ca54e1d5, base 79ca54e1d521e7ea61e293f4139dacc84d609026, tree sha256 93b8e9e3ede8, 0 changed files.
Bridge outcome: usable reply. Wall time: 1140 s. Tokens: in 2664689 (cached 2352960), out 81127, reasoning 0.
Engine turns: 1.
Timeout: 3600 s (the default of purpose core-contract); continuation after a timeout kill: up to 900 s.
Verdict: ADVISE - The contract's form holds against the code, but two sentences must be added before WP-076 codes against section 3: who refuses a caller without the data-model permission, and the checks that make 'every copy of a definition' enforceable; the brief's verdict is ACCEPT WITH CHANGES. Findings: 0 blocker, 2 major, 3 minor, 2 note (F09-1..F09-7, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/09-zcode-revision-3-zai.reply.json`.
Raw event stream: `handoffs/09-zcode-revision-3-zai.events.jsonl`.
Verbatim reply follows.

---

**WP-087 revision 3, section 3: ACCEPT WITH CHANGES.** The one-transaction form, the two-layer call and the one-`Current` rule hold against the code. Two things must be written before WP-076 codes against section 3 (findings #1 and #2).

Read: the design and the 55 rules whole; `crm-gateway/src/state/write.rs:150-520`, `state/deleted_records.rs`, `crm-store/src/standalone.rs` (248-277, 545-620, 800-875, 1285-1342, 1690-1753), `crm-store/src/{lib,schema}.rs`, `crm-state/src/definitions.rs:40-337`, `viewstate.rs:140-180,744-785`, `crm-core/src/document.rs:95-155,261-281`, `crm-exec/src/write.rs:118-147,1868-1990`, `crm-views/src/lib.rs:86-160`. No shell, so no `git diff`. Not read: `permissions.rs`, `startup.rs`, `proxy.rs`, `rest.rs` (one line), `order.rs`, `mark.rs`, `native.rs` (grep only), `crm-import`, `crm-migrate`, `replace_state`.

### 1. Complete enough for two people? No

Missing, by weight:
- **Permission** (#1). `:216` "the caller's permissions" names no test, flag or words, and the plan also gets `ViewCaller.flags`. A member's `createOneField` (R51) gets whichever refusal a side remembers.
- **Checks for a forgotten copy** (#2, question 3).
- **`Move` with an empty `from`** (#3). `:252` covers "`to` not empty in a record whose `from` is not" only; the three-move swap stands on the other case.
- **"Empty" parts** (#3). `:246` against `:250`: is `{primaryEmail: ""}` empty? The stored empty composite is an object of null parts (`document.rs:261-280`).
- **Verdict shapes** (#4). `Unsupported`, `Moved`, `Store`, `Unknown`, `TooLarge`: no status, no body.
- **Check 4 and `effects`** (#5). `effects` builds as `Err` (`:64`) and then refuses every write.
- **Stale mid-flight** (#6). `mark_state_stale` takes no `writing` lock.

No contradiction found in the lock order: both write paths take `writing`, then `apply_lock`.

### 2. Decision 3

No counterexample that loses a value or changes an answer. A leftover is always `null` (a composite is a non-null object, and `Drop` takes it out); `Fill` treats null as empty, so a field recreated under the old name is filled or empty as R20 and R46 say; a restored store brings its own model; the mesh leaves empty keys out; forward and backward readers get one document because own events carry whole documents and are normalised.

What it hides: the refusal was the only loud sign of a forgotten `Move` or `Drop`. Now it shows only when a record holds a value under the old key (`write.rs:1957`, `document.rs:116`); on an all-null field it is silent, `--check-definitions` does not read records, and the event shows nothing. Accept it **with check 7 of finding #2**.

### 3. Is a forgotten copy caught by checks 1 to 5? No

They catch a dangling `$ref` (3) and a key the builder needs (2, 4). They pass:
- a `Field` put without its `Object.fieldsList` entry: never served, because the builder lists only what `fieldsList` names (`definitions.rs:226-242`); an `Object` outside root `objects` likewise (`:279-298`);
- a deleted field's view fields, filters and sorts left behind: the rows name it by a plain id (`viewstate.rs:133-139`) and check 3 speaks of `$ref`;
- `Plan.tables` forgotten: served with no table, so the first read is a statement error (`crm-store/src/lib.rs:17-22`);
- a rename or delete without its record edit.

`crm-state` holds no chart kind, so R45's charts need no exemption today.

**Cheap checks, over the next state the method already holds.** (6) *No orphan, no echo*: per kind, the entities equal those its lists and roots name; no id of a removed entity occurs anywhere, as `$ref` or as text; `tables` is derived, not owed. (7) *Rules mirror the model*: diff the record keys per object between the current and the next definitions document; a key gone needs `Drop` or `RemoveAll`, one born with a stored default needs `Fill`, a renamed `Field` needs `Move` from its old key, and no rule names as `from` or `key` a key the next model keeps.

### 4. Interleavings against one `change_model`
- **Record write**: before the commit its rows are in the transaction; after it, `ModelMoved`; after its own commit, `eck_written_answer_unread`. A last write that breaks a new condition fails it, as R39.
- **View write, the deletion's menu write**: both take `writing` first (`write.rs:289`, `deleted_records.rs:53`) and commit against the revision, so they are serialised. A `RemoveAll` that takes the menu items leaves the menu write a no-op (`:71`).
- **Role change (WP-077)**: a second `change_model`, serialised the same way; callers and permissions come anew per attempt and per stamp.
- **Not serialised**: `mark_state_stale` (#6), and check 5's `Store::indexes` against the background index builder. Every other write waits up to the limit of 3.6.
- `known_tables` is a cache of the process (`standalone.rs:254-270`): right for one gateway, wrong for two.

### 5. Earlier findings not really answered
- **F04-9**, part (4): the row of 3.5 is read and never checked against the definitions (#7).
- **F03-8**: six edges are pinned; the empty-`from` `Move` remains (#3).

The other 28 are answered in the text; none is built yet.

### Requested checks
- **RC1** (read-only, repository root, 2 min): `rg -n '"(fieldMetadataId|objectMetadataId|viewId)"' eck/crates/crm-state/src eck/crates/crm-views/src | head -n 60`. The output lists the holders of a plain id that check 6 must scan (finding #2).
- **RC2** (workspace-write, `eck/crates/crm-state`, 15 min): a test in `definitions.rs` adds a `Field` entity with every key of `FIELD_KEYS` and no `fieldsList` entry, then calls `definitions_document()`. `Ok` without the field shows that check 4 passes an orphan (finding #2).

---

### Findings

- **F09-1** [major] `eck/docs/wp/WP-087-definitions-from-state.md:216`, `eck/docs/wp/WP-087-definitions-from-state.md:171`, `eck/crates/crm-gateway/src/state/write.rs:58`, `eck/docs/upstream/24-data-model-writes-observed.md:239` - Section 3.2 says the method does "the caller's permissions" but names no test, no flag and no words for a model change, while the plan also receives a `ViewCaller` with `flags` and may answer `Refused` itself. The two sides cannot be written without talking: a member gets either the method's own refusal or the reference's `FORBIDDEN` / `PERMISSION_DENIED` (R51), by which side remembers to judge. Trigger: A member, a guest or an impersonate-only user sends `createOneField` or any other data-model mutation. Evidence: read-code: The method's list says only 'the caller's permissions, and who acts as the events name it'; no test, flag or words are named anywhere in section 3.; read-code: The signature hands the plan a `&ViewCaller`, which carries `flags`, so the plan can judge too.; read-code: `ViewCaller { kind, user_workspace_id, workspace_id, flags, readable_objects }`; today a caller the rule refuses gets `by_name('view writes are refused to this caller: ..')`, the engine's words.; read-code: R51: member, guest and impersonate-only get `FORBIDDEN` / `PERMISSION_DENIED` on every write. Verify: Ask the author of WP-076 and the author of the method to write, each without asking the other, the answer a member gets for `createOneField`; compare the two. Remedy: One sentence in 3.2: which side judges (the method, before the plan is called), by what test (a flag of `ViewCaller.flags` or the roles of R51), and with what words (`Refused { status: 403, body }` carrying `PERMISSION_DENIED`); the plan never judges the caller.
- **F09-2** [major] `eck/docs/wp/WP-087-definitions-from-state.md:229`, `eck/docs/wp/WP-087-definitions-from-state.md:221`, `eck/docs/wp/WP-087-definitions-from-state.md:181`, `eck/crates/crm-state/src/definitions.rs:226`, `eck/crates/crm-state/src/viewstate.rs:133`, `eck/crates/crm-store/src/lib.rs:17`, `eck/crates/crm-exec/src/write.rs:1957` - Checks 1 to 5 catch a dangling `$ref` and a key the builder needs, not a forgotten copy. Four mistakes pass them: (a) a put `Field` not added to its object's `fieldsList`, or an `Object` not added to root `objects`, is never served, because the builder lists only what those name; (b) a removed field's view fields, filters and sorts survive, because view rows name the field by a plain id and check 3 speaks of `$ref`; (c) an object made and left out of `Plan.tables` is served with no table, so its first read is a statement error; (d) a renamed or deleted `Field` with no `Move` or `Drop` leaves values under the old key, which read as null. After Decision 3, (d) is loud only where a record holds a value there. Trigger: WP-076's plan forgets one of the copies listed at line 229, the table, or the record edit of a rename or a delete. Evidence: read-code: `listed_fields()` walks `Object.fieldsList` and takes `ref_id(.., "Field")` of each entry; a Field entity that no object lists is never read into `fields`.; read-code: `listed_objects()` reads the edges of the root `objects` only.; read-code: The skeletons of a view field, a filter and a sort hold `fieldMetadataId` and `viewId` as plain strings, not as `$ref`.; read-code: 'A table must exist before it is read ... a SELECT from an object whose table was never defined is an error of that statement'; `apply` defines only the tables of its own batch (standalone.rs:831-844).; read-code: `assemble_update` clones the stored row and `canonicalize` refuses `UnknownKey`; with Decision 3 a null holder is no longer refused.; read-code: Checks 1 to 5 speak of `$ref`, of keys the builder needs and of the snapshot; none compares a list with the entities it should name, and none ties `tables` to the objects made.; ran-command: No matches: charts are not a kind of the state, so R45's exception is not needed for the check today. Verify: Run RC2: a `Field` entity that no `fieldsList` names, with every key the builder needs, gives `Ok` from `definitions_document()` without the field. Remedy: Add two checks to 'What it checks before anything is written'. (6) No orphan, no echo: for each definition kind, the set of entities of the next state equals the set its lists and roots name; no id of a removed entity occurs in any entity, root or view row, as `$ref` or as a plain string; `tables` is derived from the `Object` entities made and leaves `Plan`. (7) The rules mirror the model: diff the record keys of each object between the current and the next definitions document; a key that disappeared needs `Drop` or `RemoveAll`, one born with a stored default needs `Fill`, a `Field` whose stored key changed needs `Move` from its old key, and no rule names as `from` or `key` a key the next model keeps.
- **F09-3** [minor] `eck/docs/wp/WP-087-definitions-from-state.md:252`, `eck/docs/wp/WP-087-definitions-from-state.md:246`, `eck/crates/crm-core/src/document.rs:261` - Two rule edges are still open. (1) `Move` names `Occupied` only for "`to` not empty in a record whose `from` is not"; when `from` is empty and `to` holds a value, the function either overwrites it with null or keeps it, and the contract does not say which, although 'anyone gets the same new record' and the three-move swap are built on it. (2) 'Empty' says 'an object whose every part is empty' while `Fill` says `""` is a present value, so whether a composite with a `""` part is empty cannot be decided from the text. Trigger: A rename onto a key that holds a value no field owns (an imported row, or finding #2 d); a composite default over a record with a `""` part. Evidence: read-code: `Occupied` is named for 'to not empty in a record whose from is not' only.; read-code: 'Empty means absent, null, or an object whose every part is empty' stands beside 'a present value stays, `""` and `false` included'.; read-code: `canonical_composite` stores an absent or null composite as an object whose every part is null. Verify: The store tests of step 7a: `Move { from: <absent>, to: "x" }` over a document holding `x: 1`, and `Fill` over a composite with one `""` part. Remedy: Write both: '`Move` with an empty `from` leaves `to` as it is, and `to` not empty is `Occupied` whatever `from` holds' (or the opposite, but one of them), and 'a part is empty iff it is null or absent; `""` and `false` are values'.
- **F09-4** [minor] `eck/docs/wp/WP-087-definitions-from-state.md:185`, `eck/docs/wp/WP-087-definitions-from-state.md:197`, `eck/docs/wp/WP-087-definitions-from-state.md:139` - `ModelVerdict::Unsupported`, `Moved`, `Store`, `Unknown` and `Failed(TooLarge)` carry no status and no body; 2.4 gives words for the used-up loop only. Today a view write answers in the engine's words by `by_name`, `eck_unsupported` is 501 on REST, and an unknown outcome closes the streams. Section 3 does not say which of these a model change does, so WP-076 and the author of the method can differ on what a client sees. Trigger: Any verdict that is not `Done` or `Refused`. Evidence: read-code: Five variants that carry a `String` or a `ModelRefusal`, with no status and no body.; read-code: Words are given for the used-up loop only (`eck_model_moved`).; read-code: A view write answers `by_name` through `StateVerdict::Refused`; an unknown outcome drops `loaded` and closes the workspace's streams.; read-code: `eck_unsupported` is answered with 501 on REST. Verify: Compare the HTTP answer of a `change_model` that returns `Unsupported` with that of a view write that returns `Written::Unsupported`. Remedy: One sentence in 3.2: `Store`, `Unknown`, `Unsupported` and `Moved` answer as the view write's `by_name` does (`eck_unsupported` for `Unsupported` and `TooLarge`, `eck_model_moved` for `Moved`); `Unknown` drops state and snapshot and closes the streams as a view write does; `TooLarge` is refused with the number and the limit.
- **F09-5** [minor] `eck/docs/wp/WP-087-definitions-from-state.md:224`, `eck/docs/wp/WP-087-definitions-from-state.md:64`, `eck/crates/crm-exec/src/write.rs:133` - Check 4 passes when 'the next snapshot can be built, all parts of 2.1', but `effects` is a `Result` that counts as built when it is `Err`, and an `Err` refuses every write by name. A change that turns it from `Ok` to `Err` is therefore committed and leaves the workspace without writes. Trigger: A definition change whose state the effects reader cannot read. Evidence: read-code: `effects: Result<EffectRules, String>`; 'an `Err` refuses writes by name, not reads'.; read-code: Check 4: 'the next snapshot can be built, all parts of 2.1'; the `Result` is not mentioned.; read-code: `effects: Option<EffectRules>`: `None` means every write is refused by name.; assumed: That a definition change can make the reader fail was not traced. Verify: Build a snapshot by hand whose effects reader fails, then apply check 4's rule as written. Remedy: Add to check 4: 'and `effects` is `Ok` in the next snapshot whenever it is `Ok` in the current one; otherwise the change is refused by name'.
- **F09-6** [note] `eck/docs/wp/WP-087-definitions-from-state.md:237`, `eck/crates/crm-store/src/standalone.rs:1329`, `eck/crates/crm-store/src/standalone.rs:570` - `mark_state_stale` runs under `apply_lock` only, so it can land between step 1 and step 4 of a `change_model`. The store then answers `Fault` ('marked stale .. it is not written to'), which 3.2 maps to `Store(String)`. That is the right outcome, but the contract names neither the race nor the verdict. Trigger: A forwarded `/metadata` mutation while the state is not served, during a model change. Evidence: read-code: `mark_state_stale` runs one UPDATE under `apply_lock`; it takes no `writing` lock.; read-code: A moved generation or revision answers `Moved`; a stale mark answers `Fault(Unavailable('.. marked stale since ..: it is not written to'))`.; read-code: The transaction reads the mark's stale flag; what a stale mark maps to is not written. Verify: Under `test-hooks`, stop a `change_model` between steps 1 and 4, call `mark_state_stale`, release it, and read the verdict. Remedy: One clause in 3.2: 'a mark gone stale between 1 and 4 is `Store(..)`, not `Moved`; nothing was written'.
- **F09-7** [note] `eck/docs/wp/WP-087-definitions-from-state.md:307`, `eck/docs/wp/WP-087-definitions-from-state.md:342` - The row of 3.5 is read at start-up and at reload but never checked against the definitions: a `made` id with no `Object` entity, a `removed` id that is still defined, or a `withheld` entry of an unknown object pass silently, while the import mark's objects are checked. Trigger: A hand-edited or half-restored `crm_state_control:model`. Evidence: read-code: The row is read with the state; no validation of `made`, `removed` or `withheld` against the definitions is named in 3.5, 4 or 7.; assumed: That no other step validates it; only grepped. Verify: Start the gateway on a store whose row names a `made` id with no entity. Remedy: One sentence in 4: 'start-up and reload refuse a `made` or `removed` id that is not an `Object` of the definitions, and a `withheld` entry of an unknown object'.

### Prior findings

- F03-1 - fixed - Answered in 2.2 and 2.3: the caller is computed under the lock from the attempt's Current. Design only; not built.
- F03-2 - fixed - Answered in 3.5: the served lists live in a row of their own, which a view write does not rebuild.
- F03-3 - fixed - Answered in 2.4: two closed lists by kind; a kind on neither is refused by name.
- F03-4 - fixed - Answered in 3.5: the importer refuses every writing mode on a store with the row. `crm-storediff`, named in section 4 as a reader of the file, is in neither list.
- F03-5 - fixed - Answered in 3.7: one `model` event per change and object.
- F03-6 - fixed - Answered in 3.5: `withheld` of the row, moved by `Move`, cut by `Drop`.
- F03-7 - fixed - Answered in 2.4: `model_revision` is optional and reads as 0.
- F03-8 - fixed - Six edges are pinned in 3.3; the empty-`from` `Move` and the empty part remain (finding #3).
- F03-9 - fixed - Answered in 2.2 and section 5: the outer entry makes the request again; the test expects the new model.
- F03-10 - fixed - Answered in 4 and 7: format 6 is built, the fill takes 4 or 5, crm-migrate refuses a store with the row of 3.5.
- F04-1 - fixed - Answered in 3.4: orders by `IF v = NONE THEN NULL ELSE v END`; the oracles run over a copy with every second null key removed.
- F04-2 - fixed - Answered in 2.4: `stale` is in the stamp that `apply` compares.
- F04-3 - fixed - Answered in 2.2 and 2.4: the outer entry checks the mark after its last store read; a committed request answers `eck_written_answer_unread`.
- F04-4 - fixed - Answered in 2.2: one Current per request, `Callers::view_caller(&Current)`.
- F04-5 - fixed - Answered by the withdrawal of the phases (3.6): one transaction, soft-deleted rows included.
- F04-6 - fixed - Answered in 3.2 to 3.5: lists in `MapValues`, `uuid` refused by name, `NoNulls {path}`, a withheld `Move`, `known_tables` after the commit.
- F04-7 - fixed - Answered in 3.5 and 2.3: a row of its own; the swap replaces only the revision it was made from.
- F04-8 - fixed - Answered in 3.7: `EventKind::Model` makes every `match` decide; told to nobody until U5.
- F04-9 - still-open - Parts (1) to (3) are answered in 4 and 7. Part (4) is half: `made`, `removed` and `withheld` of the row of 3.5 are read but not validated against the definitions (finding #7).
- F04-10 - fixed - Answered in 2.2, Reload: an older mark in the same generation does not load; a newer one reuses the snapshot's Arc.
- F05-1 - fixed - Answered by the withdrawal of the phases.
- F05-2 - fixed - Answered in 2.4: `ExecError::ModelMoved` leaves the executor at once; the outer loop makes the request again, 4 attempts.
- F05-3 - fixed - Answered in 2.1 and 2.2: the snapshot is built from the State; `ask` goes.
- F05-4 - fixed - Answered in 2.4 and 3.5: the key reads as 0; a store without the row reads as three empty lists.
- F05-5 - fixed - Answered in 3.7 and section 6: one event per object, no client is told, judged by kind.
- F05-6 - fixed - Answered in 3.4: the order mend, events normalised, the hash rule on both sides of the mesh.
- F05-7 - fixed - Answered by the withdrawal of the phases; 3.8 has the three rows that remain.
- F05-8 - fixed - Answered in 3.3: each refusal by name, `NoNulls {path}`, several paths as `taken_index`, `TooLarge`.
- F05-9 - fixed - Answered in 4, 3.5 and 7: records-only stores fail at start with the command; the importer refuses; the second Store owes the method.
- F05-10 - fixed - Answered in 2.2: the outer entry makes a read again when it spans a change.

## Verdict: ADVISE

The contract's form holds against the code, but two sentences must be added before WP-076 codes against section 3: who refuses a caller without the data-model permission, and the checks that make 'every copy of a definition' enforceable; the brief's verdict is ACCEPT WITH CHANGES.

### Blockers

- **F04-1** (prior, fixed) `eck/docs/wp/WP-087-definitions-from-state.md:160` - WP-087 §3.3 and Q2 claim an absent key is ordered as null (`order.rs:394`) and propose verifying Q2 by stripping all null keys from a store copy. In SurrealDB 4.0.0, `NONE` sorts strictly before `NULL` (`docs/notes/surrealdb-4-observed.md:45-48`). In `crm-core/src/order.rs:377-397`, `natural` directions (`AscNullsFirst`, `DescNullsLast`) emit `ORDER BY {value} {dir}, data.id ASC`, and `!natural` directions (`AscNullsLast`, `DescNullsFirst`, line 394) emit `ORDER BY crm_o0 {dir}, {value} {dir}, data.id ASC`. Whenever old records with an absent key (`NONE`, including soft-deleted/restored rows because `write.rs:1168-1190` skips `canonicalize`) coexist with new or updated records holding explicit `null` (`NULL` via `document.rs:133-143`), SurrealDB partitions all `NONE` rows from all `NULL` rows before applying the `data.id ASC` tie-breaker. Stripping all nulls from every row removes every `NULL`, so mixed `NONE`+`NULL` never occurs and the proposed oracle check misses the bug. Q2 also leaves `docs/ARCHITECTURE.md:401-404` (WMS mesh hashing missing vs null differently) unresolved.
- **F04-2** (prior, fixed) `eck/docs/wp/WP-087-definitions-from-state.md:136` - WP-087 §2.3 guards `Store::apply` only by checking `WriteBatch.model = Option<(generation, model_revision)>` against the state mark, ignoring `StateMark.stale`. Because `StandaloneStore::mark_state_stale` (`standalone.rs:1309-1317`) sets `crm_state_mark:current.data.stale` without changing `generation` or `model_revision`, an authenticated record write already in flight commits against a stale model, violating §2.2's promise to refuse authenticated record requests when the state is stale (unlike `write_state_change`, which rejects `mark.stale.is_some()` inside its transaction at `standalone.rs:571-576`).
- **F04-5** (prior, fixed) `eck/docs/wp/WP-087-definitions-from-state.md:186` - Three-phase `change_model` (§§3.5–3.6) has three state-machine/crash defects: (1) §3.5 step 3 re-checks conditions (`NoDuplicates`, `NoNulls`) at `publish`, contradicting §3.6's "Always forward: the change was accepted when `announce` committed" run synchronously before `TcpListener::bind` (`main.rs:177`); a condition broken during `fill` leaves no rollback path and crash-loops startup on restart. (2) §3.5 writes shadow keys "into keys the old model does not know" during `fill` while serving the old model; any concurrent `Update` copies `row.before` (`write.rs:1832`) and calls `canonicalize(old_object, &doc)` inside `finish()` (`write.rs:1907`, `document.rs:113-116`), rejecting the shadow key as `ShapeError::UnknownKey` (and similarly during `drop` unless dropped keys are stripped before `canonicalize`). (3) `Kind::SoftDelete` and `Kind::Restore` (`write.rs:1168-1190`) bypass `finish()` completely, so they neither maintain shadow keys during `fill` nor drop old keys during `drop`. Also unspecified: who resumes `pending` if `announce` commits and returns `StateWriteError::Unknown` in a live process.
- **F05-1** (prior, fixed) `eck/docs/wp/WP-087-definitions-from-state.md:233` - The three-phase form can strand an accepted change: announce commits (change accepted, always forward), but publish rechecks NoDuplicates/NoNulls with no abort path, so concurrent writes during fill can make publish fail forever.

### Unproven scenarios

- That a definition change can turn `effects` from `Ok` to `Err` (finding #5): the effects reader was not traced.
- What `Store::indexes` costs per object under the `writing` lock (check 5), and what SurrealDB does when a rule rewrites an indexed key while the background index builder runs on that table.
- Every holder of a Field or Object id as plain text outside view rows (`Role.objectPermissions`, the conditions of `CommandMenuItem`, `Application.content`): not enumerated (RC1).
- Two gateways sharing one store: I assumed one process holds a store, since `known_tables` is a cache of the process.
- That anything reads the log backwards today: 3.7's sentence about `Drop` suggests a reader; none was looked for.

### First-run checklist (observable)

_(none)_
