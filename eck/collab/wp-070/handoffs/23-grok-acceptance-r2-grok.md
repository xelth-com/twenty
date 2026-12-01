# Handoff 23 - Grok (grok): acceptance-r2-grok

Date: 2026-12-01 19:42 local. Author: Grok (grok) (model grok-4.7, effort high), grok-cli 1.0.92.
Reviewer: grok :: grok-4.7 [grok] (provider from roster, model from roster; engine grok (C:\Users\Dmytro\.grok\bin\grok.exe); provider fingerprint 8c4f8ce6de16; harness grok-cli 1.0.92).
Preflight: ok: signed in (~/.grok/auth.json) - subscription (grok.com oauth).
Effort: high sent (requested high, mapping grok-v1, by caps-v1: engine:grok, any model; not confirmed by the provider). Consultation id: a637bf50-064e-4edf-b398-1784f914ee57.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `grok --prompt-file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-cf5ad7698c6342fab78cdf997ecc38be.txt --output-format streaming-json -m grok-4.7 --reasoning-effort high --disable-web-search --tools read_file,list_dir,grep --disallowed-tools use_tool,search_tool,write,run_terminal_command --permission-mode dontAsk --no-subagents` (prompt from a file: --prompt-file).
Parent thread: (none - new thread). Result thread: `01a232de-5082-7821-8c33-40b212923905` (source: events).
Brief: `eck/collab/wp-070/handoffs/20-claude-acceptance-r2.md` (sha256 eb71ef541a15). Reviewed: 2c65105736, base 2c651057362cd2fab2ea9d9110403994c4a20a6c, tree sha256 5d9d4d3ebf9a, 0 changed files.
Bridge outcome: usable reply. Wall time: 795.2 s. Tokens: in 185010 (cached 994816), out 42583, reasoning 36986.
Engine turns: 1 (each one a SuperGrok subscription prompt).
Warnings: the brief names the git range `d9509c322b^1..fa6b427b79`, but the grok reviewer has no shell to run git: pass -Diff d9509c322b^1..fa6b427b79 so the change reaches it as a patch file; upper tier missed: the required entries fill all 3 seats - purpose acceptance owes a seat to a weighty entry, keeping out #1 openai :: gpt-6.2-astra, #4 ZAI-claude :: glm-5.3-flash [claude], #5 mimo-claude :: mimo-v2.6-pro [claude], #11 kimi :: kimi-code/kimi-for-coding [kimi], #13 alibaba-claude :: qwen4-max [claude].
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s.
Verdict: HOLD - No served corpus answer was shown to differ from the reference and a board does show its cards, but the two-hour margin does not prove invariant 5 against tzdata 2022a. Findings: 1 blocker, 0 major, 0 minor, 0 note (F23-1, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/23-grok-acceptance-r2-grok.reply.json`.
Raw event stream: `handoffs/23-grok-acceptance-r2-grok.events.jsonl`.
Verbatim reply follows.

---

## Verdict

**HOLD.** No served corpus answer was shown to differ from the reference, and a board does show its cards. Invariant 5 is not proven: the two-hour margin can still serve a bucket that tzdata 2022a would place on another date.

## Q1

No named input. The 2026-12-01 twin report is 500 equal, 263 refused by name, 0 different, 0 void, 0 drifted, with `(date)` refusals rising from 4 to 23. I did not re-run it.

The margin is not a proof for every other instant. `bucket` (`eck/crates/crm-core/src/group_by/date.rs:538`) runs the check only when `is_fixed` is false. `is_fixed` (`eck/crates/crm-port/src/tail_zoned.rs:143`) means the 2025b table has no transition, and those zones are served on local midnight. Every other zone is served when the 2025b bucket at `t-7201s` and at `t+7200s` equals the bucket at `t` (`date.rs:540`). That stays on the same local date as 2022a when the offset disagreement is at most one hour, including a one-hour fall-back, because 7201 seconds is strict. It does not when the disagreement is larger: after a two-hour fall-back the UTC gap exceeds two hours while civil time is still within that disagreement of midnight, so the 2022a date can be the previous day. The one-hour bound is stated as a fact (`date.rs:482-483`, `eck/docs/wp/WP-070-group-by.md:273-274`). Nothing in the tree checks it.

`isStable` (`eck/corpus/tools/groupby-zones-lib.mjs:36-41`) compares 2021 with 2022–2035 inside the 2025b file only. A correction that is the same in every one of those years, or that only rewrites 1970–2020, is still served. `Antarctica/Troll` is accepted (`eck/compat/group-by-zones.json:219`) and is absent from `unstable` (`:597-628`). The 2022a diff (16-RC3) was not run.

## Q2

The old tie can no longer call a wrong order equal. A neighbour is tied only when every order key is known and equal (`tiesOf`, `eck/corpus/tools/groupby-compare.mjs:223-237`). A hidden key forces an in-place compare (`compareGroups`, `:563-566`). Learning fails closed: the reference ignores `eckKey` / `eckDims`, `learnedFrom` returns null, and the note records 27/27 `not learnable`, 12 equal, 15 refused, 0 different. The engine refuses an alias on a group (`eck/crates/crm-core/src/group_by.rs:357-361`).

On a full run (`--cases all` and no `--only`, `groupby-twin.mjs:238`) a baseline name that is not `equal` fails (`groupby-verdict.mjs:249-254`). The file has 500 names and client-config sha256 `430a09abca1f15d2f7f895d01c2e5ec733cdcf1b9ce95a85b22bcfa54cd5be40`. It does not store bodies. `drifted` is counted and then left out of `failures` (`:241`, `:254-262`), so exit 0 does not mean the frozen recordings still match. A run that is not full does not fail a baseline case it skipped (`:251`).

## Q3

They do not block "a board shows its cards". Steps 1, 2, 3, 6 and 7 are `ok: true`, both `groupByFailures` are empty, and the figures match the store. E is the binding sentence's allowed result ("or left refused", `WP-070-group-by.md:280-281`); the Name sort passed. `DAY_OF_THE_WEEK`, `MONTH_OF_THE_YEAR` and `QUARTER_OF_THE_YEAR` of a DATE_TIME are refused (`date.rs:310-315`). The drag write is `UpdateOneOpportunity` refused on `calendarEvent.title`; the store stays `NEW`; session 2 after reload still shows New (`groupby-browser.json` steps 4 and 5). "Load more" is the list argument `after`. `groupby-browser.mjs:410-417` sets `knownGap` and still exits 0. That blocks only the sentence "the dragged card is stored and the second session shows it".

## Q4

The margin is the block (finding 1). The state replay's 88/0/0/5 against 93/0/0/0 is the notes' `FindMinimalMetadata` / `collectionHashes` account; that path was not read. `git diff` could not be run.

## Not read

`git diff` (shell disabled); `tail_tz.json` transition values; the group-by executor; store-call and concurrent-write tests; the 763 recordings; SSE code under `packages/` (out of scope).

## Requested checks

RC1. Working directory `eck`. Permission: read-only if tzdata 2022a is already on disk, otherwise workspace-write to unpack it. Compare every accepted, non-unstable zone's offset in tzdata 2022a with `crates/crm-port/data/tail_tz.json` from 1970-01-01 through 2100-01-01, including each transition and the instants 7201 seconds after each local midnight. Settles finding 1: any instant where the offsets differ and `bucket` would still return Ok is a served wrong bucket; none means the margin held for this data. Budget: 1 hour.

---

### Findings

- **F23-1** [blocker] `eck/crates/crm-core/src/group_by/date.rs:538`, `eck/crates/crm-core/src/group_by/date.rs:483`, `eck/crates/crm-port/src/tail_zoned.rs:143`, `eck/corpus/tools/groupby-zones-lib.mjs:36`, `eck/compat/group-by-zones.json:219`, `eck/docs/wp/WP-070-group-by.md:273` - Invariant 5 is not met. A DAY/WEEK/MONTH/QUARTER/YEAR bucket of a DATE_TIME is served from the 2025b table whenever the zone has no 2025b transition, or whenever the 2025b bucket is unchanged at t-7201s and t+7200s. That matches tzdata 2022a only if every offset disagreement is at most one hour. A larger disagreement after a multi-hour fall-back, or any disagreement on a fixed zone near local midnight, can be served on the wrong local date. isStable never reads 2022a, and the 2022a diff was not run. The live twin's 0 different covers the corpus instants only. Trigger: A DATE_TIME grouped by DAY (or WEEK, MONTH, QUARTER, YEAR) in an accepted non-unstable zone, at an instant whose 2022a offset differs from the 2025b offset by more than one hour and whose 2025b bucket is unchanged across the two-hour probes, or in a zone with an empty 2025b transition list at an instant within that disagreement of local midnight. Evidence: read-code: bucket skips the margin when is_fixed is true, and otherwise refuses only when the port bucket at t-7201s or t+7200s differs or the probe falls outside the table.; read-code: is_fixed is transitions.is_empty() on the 2025b table. The comment says no tz release can move such a boundary.; read-code: isStable compares yearSig(2021) and January/July offsets with 2022-2035, all taken from the same port file. The comment equates the 2021 column with what 2022a knew.; read-code: Antarctica/Troll is accepted and is not in unstable, so lookup serves it and only the margin guards it.; read-code: 16-RC3, the exhaustive 2022a diff, is recorded as not run, with the reason that the two-hour margin does not depend on it.; inferred: The twin's 0 different shows the served corpus instants matched the live reference. It does not sample every 1970-2100 instant of every accepted zone. Verify: Run RC1. Any served instant whose 2022a local date differs is a confirmation. An empty diff means this finding's trigger does not occur in the two databases. Remedy: Diff tzdata 2022a against tail_tz.json for every accepted zone over 1970-2100. Refuse by name any zone whose offsets differ, or keep the margin only where the measured delta is at most one hour and stop exempting is_fixed unless that zone's constant offset is identical. Do not treat invariant 5 as shown until that diff is in the tree. Supersedes: F17-3, F18-2.

### Prior findings

- F02-12 - still-open - The spec now says the second session shows the card after it asks again (WP-070-group-by.md:147 and :285) and leaves automatic refetch out of scope (:306). The browser did reload session 2; the card stayed in New because UpdateOneOpportunity was refused, so membership and figures after a stored move were not verified.
- F04-8 - still-open - The acceptance text no longer requires the SSE refetch; session 2 is specified to ask again, and the run records that it did not update by itself. The same reload still showed New, so the verify step (requery after a stored move) did not pass. The native SSE emitter was not re-read; packages/ is out of scope.

## Verdict: HOLD

No served corpus answer was shown to differ from the reference and a board does show its cards, but the two-hour margin does not prove invariant 5 against tzdata 2022a.

### Blockers

- **F23-1** `eck/crates/crm-core/src/group_by/date.rs:538`, `eck/crates/crm-core/src/group_by/date.rs:483`, `eck/crates/crm-port/src/tail_zoned.rs:143`, `eck/corpus/tools/groupby-zones-lib.mjs:36`, `eck/compat/group-by-zones.json:219`, `eck/docs/wp/WP-070-group-by.md:273` - Invariant 5 is not met. A DAY/WEEK/MONTH/QUARTER/YEAR bucket of a DATE_TIME is served from the 2025b table whenever the zone has no 2025b transition, or whenever the 2025b bucket is unchanged at t-7201s and t+7200s. That matches tzdata 2022a only if every offset disagreement is at most one hour. A larger disagreement after a multi-hour fall-back, or any disagreement on a fixed zone near local midnight, can be served on the wrong local date. isStable never reads 2022a, and the 2022a diff was not run. The live twin's 0 different covers the corpus instants only. Verify: Run RC1. Any served instant whose 2022a local date differs is a confirmation. An empty diff means this finding's trigger does not occur in the two databases. Remedy: Diff tzdata 2022a against tail_tz.json for every accepted zone over 1970-2100. Refuse by name any zone whose offsets differ, or keep the margin only where the measured delta is at most one hour and stop exempting is_fixed unless that zone's constant offset is identical. Do not treat invariant 5 as shown until that diff is in the tree.

### Unproven scenarios

- Every accepted zone's 2022a offset against tail_tz.json for 1970-2100, including Antarctica/Troll's transition sizes (tail_tz.json was not opened; it is one line).
- A second session after a write that actually stores the new stage, and the figures after that requery.
- A board sorted by a field the card does not show, and a tie at the edge of a column of more than ten cards.
- That the browser report finished 2026-11-24 was produced from fa6b427b79.
- The state-replay claim that the five FindMinimalMetadata diffs are only collectionHashes and are independent of workspace state.

### First-run checklist (observable)

- [ ] Twin stdout contains `different: 0`, `drifted: 0` (drift is not part of the exit code), `RESULT: ok`, `baseline: 500 cases equal, 0 regressed`, frontend 24 equal, credential failures 0, and reference client-config sha256 430a09abca1f15d2f7f895d01c2e5ec733cdcf1b9ce95a85b22bcfa54cd5be40. No line starts with `regression:`.
- [ ] Browser report: steps 1, 2, 3, 6 and 7 have "ok": true, and both groupByFailures arrays are empty. Exit 0 with steps 4 and 5 "knownGap": true does not show a stored move or a second session that followed one.
- [ ] If state replay is included: the only non-equals are five FindMinimalMetadata responses, and the only differing field is collectionHashes.
