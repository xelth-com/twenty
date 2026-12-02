# Handoff 26 - Kimi (kimi): acceptance-r3-kimi

Date: 2026-12-02 01:42 local. Author: Kimi (kimi) (model kimi-code/k3.1-pro, effort tier in the model id), kimi-cli (version unknown).
Reviewer: kimi :: kimi-code/k3.1-pro [kimi] (provider from roster, model from roster; engine kimi (C:\Users\Dmytro\.kimi-code\bin\kimi.exe); provider fingerprint 282da20c8e15; harness kimi-cli (version unknown)).
Preflight: ok: signed in (~/.kimi-code/credentials) - Kimi Code plan (managed oauth).
Effort: nothing sent (requested high, mapping model-tier, by caps-v1: engine kimi, the tier is part of the model id; not confirmed by the provider). Consultation id: c37eb17b-7a1b-480a-b2d0-9304bb310c29.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `kimi -p Your brief is the file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-40c452474a274b32ad1ee331bcea2526.txt. Read it completely first, then follow it; answer in the format it requires. --output-format stream-json -m kimi-code/k3.1-pro` (a pointer to the prompt file, inline in argv: --prompt).
Isolation: the reviewer ran in a throwaway git worktree `C:\Users\Dmytro\AppData\Local\Temp\c3-kimi-wt-32ee8eec177946dda94325f2ff5d5957` of HEAD a789a20d4364cb210d53e05a361532027afd2c18 (removed after the run).
Parent thread: (none - new thread). Result thread: `session_55b0804e-0f4a-41d5-a8f5-e387faed9326` (source: events).
Brief: `eck/collab/wp-070/handoffs/24-claude-acceptance-r3.md` (sha256 7aaa6573031c). Reviewed: a789a20d43, base a789a20d4364cb210d53e05a361532027afd2c18, tree sha256 d65e22bc1070, 0 changed files.
Bridge outcome: usable reply. Wall time: 584.7 s. Tokens: not reported by kimi.
Engine turns: 1.
Warnings: the brief names the git range `b760832df2..207ddf6fe2`, but the kimi reviewer has no shell to run git: pass -Diff b760832df2..207ddf6fe2 so the change reaches it as a patch file; upper tier missed: the required entries fill all 3 seats - purpose acceptance owes a seat to a weighty entry, keeping out #1 openai :: gpt-6.2-astra, #4 ZAI-claude :: glm-5.3-flash [claude], #5 mimo-claude :: mimo-v2.6-pro [claude], #11 kimi :: kimi-code/kimi-for-coding [kimi], #13 alibaba-claude :: qwen4-max [claude].
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s.
Verdict: HOLD - The engine-side round-2 holds are addressed, but the browser verdict can still exempt a failed drag because of an unrelated earlier refusal, so its green result is not yet a reliable acceptance gate. Findings: 1 blocker, 0 major, 2 minor, 0 note (F26-1..F26-3, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/26-kimi-acceptance-r3-kimi.reply.json`.
Raw event stream: `handoffs/26-kimi-acceptance-r3-kimi.events.jsonl`.
Verbatim reply follows.

---

## Q1. Group-by answers

I found no wrong served answer in the paths reviewed. `ReferenceZones` applies the alias map before lookup; unknown and unmodelled names remain refusals; fixed-offset abbreviations are represented from Postgres probes rather than ICU rules. The golden test compares every served bucket against reference-Postgres data and restricts refusal reasons. The SUNDAY/SATURDAY guard is conservative and consistent with the now-quoted SQL away from offset changes. Four ordinary shifted-week cases are also in the committed live-twin baseline. Generated golden coverage near transitions remains absent, but the engine refuses those cases rather than guessing.

## Q2. Twin and browser verdicts

The baseline fixes are sound: missing baselines and reference/origin or client-config mismatches now fail as specified, and the tests exercise both.

**Finding #1 (blocker): the browser can still call a failed drag a pass.** `judgeBrowserReport` takes any `UpdateOneOpportunity ... eck_unsupported` from all of session 1. It does not use step 4's `saw.mutations`, although the runner records exactly the mutations sent by that drag. Thus an earlier refused opportunity write can exempt a later drag that sent no write or received a different answer; failed write-dependent checks then disappear from `report.failed` and the tool exits 0. This violates the binding condition that *the drag's write* was refused by name.

The committed report itself is internally consistent: its drag-specific mutation is the named refusal, both non-write checks pass, exactly six checks are exempt, and `groupByFailures` is empty. This is a future-run false-pass defect, not evidence that the committed report was hand-edited.

## Q3. Moving persistence to WP-072

The package decision is acceptable: the optimistic board move is group-by evidence, while the stock write fails on `calendarEvent.title`, explicitly outside group-by. The stored move and second-session verification belong to WP-072.

**Finding #2 (minor):** the amendment leaves the old mandatory second-session sentences at WP lines 147 and 285, despite line 319 saying the sentence “now reads” differently. The later section is an explicit override, so this does not block by itself, but the original text should be amended to avoid reactivating the requirement accidentally.

## Q4. Other acceptance issues

**Finding #3 (minor):** `zones.rs:9` incorrectly names `US/Alaska` as unknown to the database; the committed alias data maps it to `America/Anchorage`, and lookup serves it. Correct the comment.

No additional engine blocker was found. Verdict: **HOLD for finding #1**, then rerun the browser gate.

Reading was limited to the named documents and the date/zone, browser, twin, state-replay, data and report paths. I did not read every hunk of all 32 changed files or upstream source, and ran no commands under the consultation rules.

## Requested checks

- **RC1 — finding #1.** Working directory: repository root; read-only; budget 1 minute. Run: `node --input-type=module -e 'import {judgeBrowserReport} from "./eck/corpus/tools/groupby-browser-verdict.mjs"; const r={mutations:{"session 1":["UpdateOneOpportunity 200 eck_unsupported: earlier"]},steps:[{step:"4 drag",saw:{mutations:[]},checks:[{what:"card",ok:true},{what:"write",ok:false,needsWrite:true}]}]}; console.log(JSON.stringify({exit:judgeBrowserReport(r),failed:r.failed,exemptions:r.exemptions}));'` Observation settling it: `exit:0` and `failed:[]` despite the drag-specific mutation list being empty.
- **RC2 — shifted-week follow-up.** Working directory: `eck`; reference-database read-only permission; budget 30 minutes. Evaluate the quoted SUNDAY/SATURDAY SQL at transitions and neighboring instants, then compare engine results. Any served differing bucket is a new engine defect; named refusals near transitions are expected.
- **RC3 — after finding #1 is fixed.** Working directory: repository root; workspace-write permission for the browser's fresh store/output; budget 15 minutes. Add the stale-refusal regression test and rerun the real browser procedure. The normal refused-drag report must retain six exemptions, while no drag write or a different drag-write outcome must produce a nonzero exit.

---

### Findings

- **F26-1** [blocker] `eck/corpus/tools/groupby-browser-verdict.mjs:18`, `eck/corpus/tools/groupby-browser.mjs:276`, `eck/docs/wp/WP-070-group-by.md:320` - The browser exemption is keyed to any matching refusal anywhere in session 1 rather than the mutation sent by the drag, so an unrelated earlier refusal can mask a drag that sent no write or received a non-refusal answer. Trigger: Session 1 records an earlier UpdateOneOpportunity eck_unsupported refusal; a later drag has passing display checks but failed write-dependent checks and sends no write or receives ok/a different error. Evidence: read-code: The judge finds a refusal in the session-wide mutation list and exempts every failing needsWrite check without inspecting the drag's recorded mutations.; read-code: The runner separately records the drag-specific mutations in rec.saw.mutations, but that field is not consumed by the verdict.; read-code: Tests cover a present or absent global refusal, but not an earlier unrelated refusal combined with an absent or different drag-specific outcome. Verify: Run RC1: a report with an earlier session refusal and saw.mutations empty currently returns exit 0 with no failed steps. Remedy: Determine exemption eligibility exclusively from step 4's drag-specific mutation slice, require the relevant UpdateOneOpportunity to have the named refusal, and reject ambiguous or additional drag-write outcomes. Add regression tests for stale refusal plus absent, successful, and differently failing drag writes.
- **F26-2** [minor] `eck/docs/wp/WP-070-group-by.md:147`, `eck/docs/wp/WP-070-group-by.md:285`, `eck/docs/wp/WP-070-group-by.md:319` - The stage-3b amendment says the drag sentence now requires only display and a stored-or-named-refusal write, but both original binding passages still require a second session to show the move. Trigger: A reader or acceptance runner follows Stages item 3 or stage 3 F without inferring that the later stage-3b section overrides them. Evidence: read-code: The two old second-session requirements remain verbatim while the later section supplies their replacement. Verify: After the documentation fix, inspect both original passages and confirm they contain the amended requirement and WP-072 ownership. Remedy: Replace the old sentences in place and retain a short stage-3b note recording the scope decision.
- **F26-3** [minor] `eck/crates/crm-exec/src/zones.rs:9`, `eck/compat/group-by-zone-names.json:662` - The zone-module comment incorrectly lists US/Alaska as unknown to the container database even though it is served through the deprecated-alias map. Trigger: A maintainer relies on the module documentation when reviewing refused names or changing alias handling. Evidence: read-code: The comment names US/Alaska as unknown, while lookup resolves aliases before consulting the zone table.; read-code: US/Alaska maps to America/Anchorage. Verify: Check the corrected comment against the alias entry and ReferenceZones.lookup behavior. Remedy: Use an actually unknown unaliased name such as Japan or Cuba in the comment and state explicitly that US/* aliases are resolved first.

### Prior findings

- F02-12 - fixed - Fixed for WP-070 by the explicit scope amendment; persisted second-session freshness is now WP-072 evidence and remains unproven there.
- F04-8 - fixed - The later binding text removes second-session refetch from WP-070 rather than implying it is provided by the existing SSE path.
- F21-1 - fixed - The stored move and second session were deliberately reassigned to WP-072; the remaining stale original wording is finding #2.
- F21-2 - fixed - The state replay now has an explicit shape-only collectionHashes rule and the committed final account reports 93/0/0/0.
- F21-3 - fixed - Display checks are mandatory, Load more is tool-generated, and the report is consistent. The distinct stale-refusal correlation defect is finding #1.
- F21-4 - fixed - The two-hour premise and margin were retired in favor of the reference database's own 2026f zone data.
- F21-5 - fixed - Missing-baseline and different-reference guards are implemented and covered by tests.
- F21-6 - fixed - The is_fixed exemption was retired with the old margin; fixed zones now use reference-probed offsets.
- F21-7 - fixed - Committed notes record the full test and oracle set on the final build; this consultation did not independently rerun them.
- F22-1 - fixed - The original unmet binding sentence was amended and only write-dependent checks are eligible for exemption; finding #1 covers the remaining correlation hole.
- F23-1 - fixed - The 2022a premise was replaced by reference-derived 2026f data and extensive reference-Postgres golden comparisons.

## Verdict: HOLD

The engine-side round-2 holds are addressed, but the browser verdict can still exempt a failed drag because of an unrelated earlier refusal, so its green result is not yet a reliable acceptance gate.

### Blockers

- **F26-1** `eck/corpus/tools/groupby-browser-verdict.mjs:18`, `eck/corpus/tools/groupby-browser.mjs:276`, `eck/docs/wp/WP-070-group-by.md:320` - The browser exemption is keyed to any matching refusal anywhere in session 1 rather than the mutation sent by the drag, so an unrelated earlier refusal can mask a drag that sent no write or received a non-refusal answer. Verify: Run RC1: a report with an earlier session refusal and saw.mutations empty currently returns exit 0 with no failed steps. Remedy: Determine exemption eligibility exclusively from step 4's drag-specific mutation slice, require the relevant UpdateOneOpportunity to have the named refusal, and reject ambiguous or additional drag-write outcomes. Add regression tests for stale refusal plus absent, successful, and differently failing drag writes.
- **F22-1** (prior, fixed) `eck/corpus/tools/groupby-browser.mjs:407` - The browser runner exits 0 after required stage-3 drag and second-session checks fail: any failed steps 4–5 accompanied by the stock write refusal are marked knownGap and removed from report.failed, although the binding acceptance requires the browser run including those scenarios.
- **F23-1** (prior, fixed) `eck/crates/crm-core/src/group_by/date.rs:538` - Invariant 5 is not met. A DAY/WEEK/MONTH/QUARTER/YEAR bucket of a DATE_TIME is served from the 2025b table whenever the zone has no 2025b transition, or whenever the 2025b bucket is unchanged at t-7201s and t+7200s. That matches tzdata 2022a only if every offset disagreement is at most one hour. A larger disagreement after a multi-hour fall-back, or any disagreement on a fixed zone near local midnight, can be served on the wrong local date. isStable never reads 2022a, and the 2022a diff was not run. The live twin's 0 different covers the corpus instants only.

### Unproven scenarios

- SUNDAY/SATURDAY DATE_TIME weeks near offset transitions lack generated reference-Postgres golden coverage; ordinary shifted weeks are covered by four live-twin baseline cases, and near-transition cases are intentionally refused.
- This read-only consultation did not independently re-derive the zdump/Postgres captures or rerun the final workspace tests and live oracles.
- Persisted drag behavior, second-session requery after a stored move, and grouped-table cursor pagination remain outside WP-070 and were not proven here.

### First-run checklist (observable)

- [ ] The golden zone test logs 494 zones, 386,800 instants, 1,932,305 equal buckets and 1,695 named refusals, with no 'other' refusal class and a passing test result.
- [ ] The live twin logs 763 results: 519 equal, 244 refused, and zero different, void, drifted, credential failures and not-run cases; frontend is 24/24 equal.
- [ ] The live twin identifies the expected reference origin and client-config hash, uses the committed 519-case baseline, reports zero regressions, and prints RESULT: ok.
- [ ] The state replay prints TOTAL 93 requests, 93 equal, zero refused, forwarded and different, with the five expected FindMinimalMetadata collectionHashes by-design comparisons visible.
- [ ] The record replay prints 484 replayed: 392 equal, 92 unsupported, zero different and zero errors; the view twin prints 564/358/126/80 with zero different and zero checkpoint/event differences.
- [ ] The store-call net prints 4,663 cases, 2,665 equal to the recording and zero wrong; first boot without Node visibly shows 80 People rows.
- [ ] The browser report has seven steps and failed=[], but also shows the card in Screening and absent from New as unexempt true checks, exactly six needsWrite exemptions tied to the drag-specific refusal, and empty groupByFailures for both sessions.
- [ ] If the drag sends no write or its write receives anything other than the named refusal, the browser run must list step 4 as failed and exit nonzero; an earlier session refusal must not change that outcome.
- [ ] All workspace tests, fmt, clippy -D warnings, Node tool tests and the fork guard report success; exit code 0 alone is insufficient without these observable counts and refusal details.
