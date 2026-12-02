# Handoff 28 - Claude: acceptance of WP-070, round 4 (the round-3 blockers)

Date: 2026-12-02. Base commit: the tip of `eck-review` (= `eck`, `383271377f`). This round reviews `7eab19c0af` only.

**Where you may read: only under `eck/`.** Do not fetch anything outside `eck/` through git.

## Question

Round 3 (handoffs 26, 27) held on two small points; everything else of round 2 was marked fixed by both reviewers. They are fixed in
`7eab19c0af`. **Can WP-070 now be accepted?**

## Delta since round 3

- **F26-1 / F27-2 - the browser exemption.** `eck/corpus/tools/groupby-browser-verdict.mjs`: the refusal that may exempt checks now comes only
  from the drag step's own writes (`dragRefusal`: the one step that recorded `saw.mutations`; at least one write; every write refused by name).
  A refusal elsewhere in the session never counts; no write, an answered write, another error or a mix give no exemption; two steps that
  recorded writes give none either. Tests (`groupby-browser-verdict.test.mjs`, 9 pass): an earlier refusal with each of those drag outcomes;
  exactly one recording step; and **the committed report judged again** by the new verdict: 0 failed steps, the same 6 exemptions, all on
  steps 4 and 5, each with the drag's own refusal. The tests fail on the round-3 module (it exempts on a session-wide refusal and has no
  `dragRefusal`).
- **F27-1 / F26-2 - the binding text.** `eck/docs/wp/WP-070-group-by.md`, "Stages" item 3 and stage 3 F: the second-session sentence is
  replaced in place by the amended one ("a card dragged to another column is shown there by the board, and the board's write is either
  stored or refused by name"; the stored move and a second session that shows it are WP-072's). No sentence of the file asks for a second
  session any more except the stage 3b record of the amendment.
- **F26-3.** `eck/crates/crm-exec/src/zones.rs`: the module comment names `Japan` and `Cuba` as unknown to the database and says that `US/*`
  names reach it through the alias map first (comment only; `cargo fmt --check` clean).

Nothing else changed since round 3: the engine, the twin, the baseline (519) and the evidence of `handoffs/24` stand.

## CURRENT invariants claimed

As in `handoffs/24`, plus: the browser run's exit code is 0 only when every check that needs no write passes and every exempted check
needs a stored write that the drag step itself sent and that was refused by name.

## Questions

- **Q1.** Are F26-1 / F27-2 and F27-1 / F26-2 fixed?
- **Q2.** Anything else that blocks acceptance.

Answer by number, findings with file and line. A verdict: ACCEPT, ACCEPT WITH FOLLOW-UPS, or HOLD.
