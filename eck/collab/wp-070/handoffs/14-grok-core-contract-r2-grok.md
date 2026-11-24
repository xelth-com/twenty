# Handoff 14 - Grok (grok): core-contract-r2-grok

Date: 2026-11-24 13:15 local. Author: Grok (grok) (model grok-4.7, effort high), grok-cli 1.0.77.
Reviewer: grok :: grok-4.7 [grok] (provider from roster, model from roster; engine grok (C:\Users\Dmytro\.grok\bin\grok.exe); provider fingerprint 8c4f8ce6de16; harness grok-cli 1.0.77).
Preflight: ok: signed in (usable reply 8 min ago).
Effort: high sent (requested xhigh, mapping grok-v1, by caps-v1: engine:grok, any model; not confirmed by the provider). Consultation id: a37645e9-a9a3-4975-b3df-edebfe600ea2.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: core-contract). Argv: `grok --prompt-file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-1848ee42cf7343ac8d158f97fe6dc88e.txt --output-format streaming-json -m grok-4.7 --reasoning-effort high --disable-web-search --tools read_file,list_dir,grep --disallowed-tools use_tool,search_tool,write,run_terminal_command --permission-mode dontAsk --no-subagents` (prompt from a file: --prompt-file).
Parent thread: (none - new thread). Result thread: `01a20d6e-91ff-75b2-b573-676c34efbf58` (source: events).
Brief: `eck/collab/wp-070/handoffs/10-fable-core-contract-r2.md` (sha256 0aec8856d482). Reviewed: 3c788dad31, base 3c788dad313765ad08e2c618c3cc953fcdcb8c96, tree sha256 335bff9d7d53, 0 changed files.
Bridge outcome: usable reply. Wall time: 880.5 s. Tokens: in 171152 (cached 2671104), out 58644, reasoning 50310.
Engine turns: 1 (each one a SuperGrok subscription prompt).
Warnings: routing: no lab known for #16 grok :: grok-4.7 [grok] (its model id has no known vendor prefix) - it counts as a lab of its own; give its roster entry a "lab".
Timeout: 2400 s (the default of purpose core-contract); continuation after a timeout kill: up to 900 s.
Verdict: ADVISE - Stage 1b closes the round-1 blockers, and stage 2 can be built on the engine after the digest includes every object a filter or an order reads. Findings: 0 blocker, 1 major, 0 minor, 0 note (F14-1, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/14-grok-core-contract-r2-grok.reply.json`.
Raw event stream: `handoffs/14-grok-core-contract-r2-grok.events.jsonl`.
Verbatim reply follows.

---

## Q1

- **F09-1 resolved.** A frontend case that is not `equal` fails the run (`groupby-verdict.mjs:215`), as does any credential failure (`:213`). The exit code is `failures.length` (`:216`).
- **F09-2 resolved.** `contradicts` (`crm-exec/src/group_by.rs:129`) drops an attempt whose loaded target is missing or soft-deleted. `run_group_by` allows two attempts (`:277`) and then returns `group-by (consistency)` (`:283`).
- **F09-3 resolved.** Every `data` key is compared, and unequal key lists differ (`groupby-compare.mjs:451`).
- **F09-4 partly.** A failed or incomplete digest voids the run (`groupby-verdict.mjs:171`, `:211`). A `different` case stays in `different` when its digest moves (`:193`). An object reached only through `filter` is still omitted (finding #1).
- **F09-5 unresolved.** The specification leaves it (`WP-070-group-by.md:189`). A self-relation dimension is refused (`crm-core/src/group_by.rs:479`). Selecting that relation still reads the object table in `load_level` (`crm-exec/src/lib.rs:1186`).
- **F09-6 resolved.** `sum` refuses a value that is not a whole number strictly below 2^53, and a sum of absolute values at or above 2^53 (`crm-core/src/group_by.rs:892`).
- **F09-7 unresolved.** An unknown `pageInfo` field errors at `select.rs:458` and an unknown node field at `select.rs:589`. Stage 2 is named to serve null (`WP-070-group-by.md:191`).

## Q2

**Retry.** States: probe, attempt, contradicted, answered, refused. `require_target_readable` runs before any read (`group_by.rs:272`). Each attempt reads the object table once (`:306`). Over the row cap or the byte budget refuses as `capacity` and does not retry (`:317`, `:332`). `check_targets` failing returns through `?` (`:278`) and does not retry; that is a `relation` refusal, with no groups returned. Relation loads that disagree return `Contradicted` and no `Root` (`:387`). Shaping runs only after that check (`:391`). The loop stops at two attempts. A second contradiction refuses as `consistency`. The retry does not add a second object-table read inside one attempt. `load_level` can still do that for a selected self-relation (F09-5).

**Projection.** `projection` (`:88`) emits `id`, the dimension, each sum's first key, and, when a node plan exists, the order keys and every node stored key or join key. `Typename` and `ToMany` add no parent column. I found no node stored key omitted from that match. The byte loop runs only after `Store::read` has built the full `Vec` (`:311`). Unselected keys are absent from the statement. The store allocation is still outside the budget (F07-9, F08-3).

**Permission.** The target probe is a `Read` with empty `pointed_at` (`access.rs:349`). A denial returns before `store.read`. `crm-exec/tests/group_by.rs:956` asserts an empty read list. Inactive and morph join columns are refused while planning (`crm-core/src/group_by.rs:488`).

**Comparator.** Tied neighbours form runs (`groupby-compare.mjs:336`, `:402`). Positions outside a run stay in order. A cursor is an endpoint only when it is the answer's own first or last edge (`:328`). I found no path that accepts a strict-key mismatch as equal. A named refusal is still not a difference; a frontend refusal fails in `judge`.

## Q3

The decision matches the gateway. `no_upstream` (`proxy.rs:388`) answers a non-GraphQL path with HTTP 404 and `native::refusal` (`native.rs:936`), whose message is `not served natively: ` plus the reason. `refusalByName` (`groupby-compare.mjs:288`) accepts that shape only, and the twin sets `rest` only for GET (`groupby-twin.mjs:219`). A 200, a second error, an extra key, non-null `data`, or a GraphQL response with 404 stays `different`. A data payload is not accepted. Any reason after the prefix counts as the same refusal, so a matching GET envelope is not compared with the recording. Those cases are recorded errors, and REST is out of scope (`WP-070-group-by.md:209`).

## Q4

**BUILD ON IT AFTER FIXES.** The one object read, the bounded retry, the target probe, and the sum gate are a sound base. Before stage 2 treats a green twin as proof, `objectsOfCase` has to include every record object a filter or an order reaches, including values passed in variables, and a query that does not parse has to void the run (finding #1). Stage 2 should then add typed dimension values and group order, then dates, and map an unknown node or `pageInfo` field to null (F09-7). A selected self-relation remains a second read of the object table (F09-5).

Not read here: `git diff` (the shell is disabled), whether SurrealDB still loads unselected columns under a projected statement, the F02–F06 paths, and a fresh 763-case twin. The worker's note says the full twin ran before the REST decision; the REST slice was repeated alone.


---

### Findings

- **F14-1** [major] `eck/corpus/tools/groupby-verdict.mjs:74`, `eck/corpus/tools/groupby-verdict.mjs:83`, `eck/docs/wp/WP-070-group-by.md:166`, `eck/contract/v2.59.3/group-by/filter/filter.relation.filter.json:23` - The stage 1b digest follows selections only, so a record object used solely as a filter or order target is never hashed. Item 6 also requires the filtered and ordered values the case reads. objectsOfCase adds the root and relations the selection reaches, ignores field arguments and request.variables, and on a parse failure returns an empty list. An empty list makes movement() check nothing, so an equal answer over a moved company.name stays equal and the run can exit 0. The must-serve board queries put their filters on opportunity fields and select company and pointOfContact, so this does not hide a move of those 24 cases. Trigger: A served case such as filter.relation.filter (group by stage, filter company.name like "A%", no company selection) runs while a company name that decides membership changes, and both sides return the new groups. The same hole exists when parseDocument throws, because the catch returns no objects. Evidence: read-code: objectsOfCase walks selections only. The GET branch returns the REST plural. parseDocument throwing returns []. Arguments and variables are never read.; read-code: judge voids an equal case only when one of its listed objects moved or failed. An empty object list cannot void the case, and drifted is not part of failures.; read-code: Item 6 says the digest covers the root and selected relations, and the grouped, aggregated, filtered and selected values, with a failed digest voiding the run.; read-code: The query filters by company.name and selects only totalCount and groupByDimensionValues. The selection walk has no company field. Verify: Load that recording in Node, call objectsOfCase, and confirm the result has no companies plural. Serve the case on both stubs with equal bodies while the company digest changes, and confirm judge returns exitCode 0. Remedy: Resolve variables and walk filter and order arguments. Add each record object those arguments reach. If parseDocument throws, void that case instead of digesting nothing.

### Prior findings

- F02-1 - not-checked - Not re-read in this stage 1b pass.
- F02-2 - not-checked - Not re-read in this stage 1b pass.
- F02-3 - not-checked - Not re-read in this stage 1b pass.
- F02-4 - not-checked - Not re-read in this stage 1b pass.
- F02-5 - not-checked - Not re-read in this stage 1b pass.
- F02-6 - not-checked - Not re-read in this stage 1b pass.
- F02-7 - not-checked - Not re-read in this stage 1b pass.
- F02-8 - not-checked - Not re-read in this stage 1b pass.
- F02-9 - not-checked - Not re-read in this stage 1b pass.
- F02-10 - not-checked - Not re-read in this stage 1b pass.
- F02-11 - not-checked - Not re-read in this stage 1b pass.
- F02-12 - not-checked - Not re-read in this stage 1b pass.
- F02-13 - not-checked - Not re-read in this stage 1b pass.
- F03-1 - not-checked - Not re-read in this stage 1b pass.
- F03-2 - not-checked - Not re-read in this stage 1b pass.
- F03-3 - not-checked - Not re-read in this stage 1b pass.
- F03-4 - not-checked - Not re-read in this stage 1b pass.
- F03-5 - not-checked - Not re-read in this stage 1b pass.
- F03-6 - not-checked - Not re-read in this stage 1b pass.
- F03-7 - not-checked - Not re-read in this stage 1b pass.
- F03-8 - not-checked - Not re-read in this stage 1b pass.
- F03-9 - not-checked - Not re-read in this stage 1b pass.
- F04-1 - not-checked - Not re-read in this stage 1b pass.
- F04-2 - not-checked - Not re-read in this stage 1b pass.
- F04-3 - not-checked - Not re-read in this stage 1b pass.
- F04-4 - not-checked - Not re-read in this stage 1b pass.
- F04-5 - not-checked - Not re-read in this stage 1b pass.
- F04-6 - not-checked - Not re-read in this stage 1b pass.
- F04-7 - not-checked - Not re-read in this stage 1b pass.
- F04-8 - not-checked - Not re-read in this stage 1b pass.
- F04-9 - not-checked - Not re-read in this stage 1b pass.
- F04-10 - not-checked - Not re-read in this stage 1b pass.
- F04-11 - not-checked - Not re-read in this stage 1b pass.
- F05-1 - not-checked - Not re-read in this stage 1b pass.
- F05-2 - not-checked - Not re-read in this stage 1b pass.
- F05-3 - not-checked - Not re-read in this stage 1b pass.
- F05-4 - not-checked - Not re-read in this stage 1b pass.
- F07-1 - fixed - tiesOf and runsOf keep only neighbouring tied positions unordered (groupby-compare.mjs:204, :336).
- F07-2 - fixed - digestOf hashes every column, soft-deleted rows included, and a failed digest is ok:false. A remaining filter-only gap is finding #1.
- F07-3 - fixed - credentialFailure covers 401, 403, UNAUTHENTICATED and token text, and judge fails the run on it (groupby-verdict.mjs:149, :213).
- F07-4 - fixed - compare walks every data key and compares key lists (groupby-compare.mjs:451).
- F07-5 - fixed - A deleted join target retries once and then refuses as consistency (crm-exec/src/group_by.rs:129, :277).
- F07-6 - fixed - Served sums are whole numbers whose absolute values add to less than 2^53 (crm-core/src/group_by.rs:892).
- F07-7 - fixed - A refusal requires the full envelope; REST 404 is a separate strict shape (groupby-compare.mjs:288).
- F07-8 - fixed - pageInfoForm marks a cursor only when it belongs to the answer's first or last edge (groupby-compare.mjs:328).
- F07-9 - still-open - The statement is a projection, but Store::read returns the full Vec before the byte loop (crm-exec/src/group_by.rs:311, :327).
- F07-10 - fixed - require_target_readable is a Read of the target before the first store call, and pointed_at is empty (access.rs:344).
- F07-11 - fixed - dimension refuses a join column unless the relation is active, ordinary and many-to-one (crm-core/src/group_by.rs:488).
- F08-1 - fixed - Same multi-root comparison as F07-4 (groupby-compare.mjs:451).
- F08-2 - fixed - Same frontend and credential exit rule as F09-1 (groupby-verdict.mjs:213).
- F08-3 - still-open - Whole documents are no longer selected; the 64 MiB check still follows the materialized store result (group_by.rs:88, :311).
- F08-4 - fixed - The digest is no longer id, updatedAt and deletedAt of three fixed objects. Filter-only relations remain finding #1.
- F09-1 - fixed - judge fails when any frontend case is not equal (groupby-verdict.mjs:215).
- F09-2 - fixed - The adopted retry replaces the earlier remedy of keeping the snapshot key (group_by.rs:129, :277).
- F09-3 - fixed - compare no longer stops at the first data value (groupby-compare.mjs:451).
- F09-4 - fixed - Movement no longer removes a difference, and a failed digest cannot look stable. Finding #1 is the remaining object-set gap.
- F09-5 - still-open - Left by decision at WP-070-group-by.md:189. load_level still reads a selected self-relation target (crm-exec/src/lib.rs:1186).
- F09-6 - fixed - sum refuses stored numbers at or beyond 2^53 and non-integers (crm-core/src/group_by.rs:892).
- F09-7 - still-open - Deferred to stage 2. Unknown pageInfo and node fields still error (select.rs:458, :589).

## Verdict: ADVISE

Stage 1b closes the round-1 blockers, and stage 2 can be built on the engine after the digest includes every object a filter or an order reads.

### Blockers

- **F02-1** (prior, not-checked) `eck/docs/wp/WP-070-group-by.md:53` - Separate transactions for group membership, record hydration and relations can return a response that combines incompatible row versions.
- **F02-2** (prior, not-checked) `eck/docs/wp/WP-070-group-by.md:72` - Sorting groups by raw value before an unordered cut can change the returned group membership, and an aggregate tie crossing a cut creates the same problem.
- **F02-3** (prior, not-checked) `eck/docs/wp/WP-070-group-by.md:47` - The proposed projection overflow refusal requires a table read, which conflicts with the fixed zero-table refusal invariant.
- **F03-1** (prior, not-checked) `eck/docs/wp/WP-070-group-by.md:45` - The projection and node reads can combine groups and aggregates from one store state with nodes from another, producing an answer that never represented one request snapshot.
- **F03-2** (prior, not-checked) `eck/docs/wp/WP-070-group-by.md:69` - The canonical store loses empty-versus-null information required by some recorded array aggregates, so Decision 6 cannot always compute the reference answer from its projection.
- **F05-1** (prior, not-checked) `eck/docs/wp/WP-070-group-by.md:72` - Decisions 7 and 3 substitute an engine order for an order the recordings call undefined, then cut. The resulting proper subset is a different answer: limits.none is class C and keeps 50 of 599 company-name groups, limits.people.email.default is class C and keeps 50 of 1,200 groups, and records.noorder.1 is class D and keeps an unordered page of 10 records. Set comparison does not make that subset contract-free.
- **F07-1** (prior, fixed) `eck/corpus/tools/groupby-compare.mjs:205` - A tie discards enforceable ordering constraints. One tied pair makes every group's edges unordered, and one tied group pair makes the entire group list unordered.
- **F07-2** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:128` - Equal pre- and post-run digest objects can represent failed, incomplete or weak reads. The twin also leaves the imported side outside its digest check.
- **F07-3** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:133` - The twin can exit successfully with required frontend cases refused or unrun. Its credential check also misses HTTP auth failures outside two GraphQL error strings.
- **F07-4** (prior, fixed) `eck/crates/crm-core/src/classify.rs:221` - The gateway executes distinct roots together while the success comparator checks only the first root. A recorded validation error in one root can also be combined with another root's record read and response.
- **F07-5** (prior, fixed) `eck/crates/crm-exec/src/group_by.rs:205` - A foreign-key group can expose its target ID while an edge's selected scalar key is null, because target validation and relation-based node shaping use separate reads.
- **F07-6** (prior, fixed) `eck/crates/crm-core/src/group_by.rs:865` - The integer sum gate proves exact arithmetic for the encountered local prefixes only. This leaves a reference-order risk for NUMBER and an independent provenance risk for amountMicros imported through a rounded number.
- **F07-7** (prior, fixed) `eck/corpus/tools/groupby-compare.mjs:275` - The oracle can classify a malformed or partially successful response as a valid named refusal before checking HTTP status or the refusal envelope.
- **F08-1** (prior, fixed) `eck/corpus/tools/groupby-compare.mjs:218` - A successful multi-root response whose first root is an array is classified and compared only through its first data value; a wrong later group-by root can be reported equal.
- **F08-2** (prior, fixed) `eck/corpus/tools/groupby-twin.mjs:227` - The twin can exit zero when mandatory frontend cases are refused or not run, so a successful process does not enforce the specification's must-serve requirement.
- **F09-1** (prior, fixed) `eck/corpus/tools/groupby-twin.mjs:271` - The twin exits 0 when every mismatch is an eck_unsupported refusal, so refusing the 24 must-serve frontend cases does not fail the run that stage 2 will treat as the proof.
- **F09-2** (prior, fixed) `eck/crates/crm-core/src/select.rs:1103` - Grouping by a join column and selecting that relation can show an edge whose own join key was nulled from a later target read, while groupByDimensionValues still holds the id from the object snapshot.
- **F12-1** (prior, not-checked) `eck/corpus/tools/groupby-twin.mjs:201` - A case recorded as class A receives no dependency digest even when its live reference answer has become a successful row-reading answer. If ours equals that live answer, the case remains equal despite movement, and recording drift is only reported, so the twin can certify an answer without the required before/after dependency evidence.

### Unproven scenarios

- The 763-case twin was not run again after the REST decision; the worker records only a later REST slice at exit 0.
- Whether SurrealDB still loads unselected columns when the statement projects keys.
- Whether filter.relation.filter is currently in the equal tally; companies are omitted from its digest either way.
- F02 through F06 were not re-read.
- The browser stage was not run.

### First-run checklist (observable)

_(none)_
