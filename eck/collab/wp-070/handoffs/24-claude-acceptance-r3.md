# Handoff 24 - Claude: acceptance of WP-070, round 3 (after stage 3b)

Date: 2026-12-02. Base commit: the tip of `eck-review` (= `eck`, `284ff37691`, plus this brief and the record). This round reviews stage 3b:
the merge `284ff37691` of `eck-wp/070-3b` (`b760832df2..207ddf6fe2`, 32 files).

**Where you may read: only under `eck/`.** The upstream product's source (`packages/`) is not in this working copy on purpose; do not fetch
anything outside `eck/` through git either. What the supervisor read of upstream for this round is quoted below.

## Question

Round 2 (handoffs 21-23): glm-5.4 accepted; k3.1-pro held on the drag sentence (F22-1), grok-4.7 on the zone premise (F23-1). Stage 3b
answered both and the other findings. **Can WP-070 now be accepted?**

## Delta since round 2

Binding text: `eck/docs/wp/WP-070-group-by.md`, section "Stage 3b"; the record of round 2: `eck/collab/wp-070/state.md`; the worker's account
with every number: `eck/docs/notes/group-by.md`, section "Stage 3b".

1. **Date buckets from the reference's own zone data** (F23-1, F21-4, F21-6). The supervisor established, and the worker re-checked, that the
   reference buckets a DATE_TIME in Postgres with the database's SYSTEM tzdata, **2026f** (`postgres:16`, Debian `tzdata 2026f-0+deb13u1`,
   `--with-system-tzdata`, session zone `Etc/UTC`), not with a 2022a release (that was only the age of the accepted NAME list,
   `IANA_TIME_ZONES` of twenty-shared). The expression, read by the supervisor in upstream's `get-group-by-expression.util.ts` (not
   Enterprise-marked; identical in v2.59.3 and v2.60.0), with `Z` = `DEPRECATED_IANA_TIME_ZONE_ALIASES[name] ?? name`:
   ```
   DAY|MONTH|QUARTER|YEAR: TO_CHAR(DATE_TRUNC('<g>', col, 'Z') AT TIME ZONE 'Z', 'YYYY-MM-DD')
   WEEK:   TO_CHAR(DATE_TRUNC('week', col, 'Z') AT TIME ZONE 'Z', 'YYYY-MM-DD')
     SUNDAY:   TO_CHAR((DATE_TRUNC('week', col + INTERVAL '1 day', 'Z') - INTERVAL '1 day') AT TIME ZONE 'Z', 'YYYY-MM-DD')
     SATURDAY: the same with '2 days'
   DAY_OF_THE_WEEK: TRIM(TO_CHAR(col, 'TMDay'))   MONTH_OF_THE_YEAR: TRIM(TO_CHAR(col, 'TMMonth'))   QUARTER_OF_THE_YEAR: TRIM(TO_CHAR(col, '"Q"Q'))
   ```
   Stage 3b: `compat/group-by-tzdata.json` derived from `zdump` in the reference's database container (521 zones, 494 served, 40,170
   changes); the names and aliases as data (`compat/group-by-zone-names.json`, 594 names, 74 aliases); **golden data from the reference's own
   Postgres**: 386,800 instants (every change of every served zone at -1 s, 0, +1 s, +-1 h, +-3 h; random instants; after 2037), 1,934,000
   buckets; the engine: 1,932,305 equal, 1,695 refused by name (instants within a day of the data's ends in a zone that changes offset),
   **0 different**. The two-hour margin, `is_fixed` as an exemption and the unstable list are retired. 27 of the 594 names are refused by
   name: 23 unknown to the database (no `tzdata-legacy`: `Cuba`, `Egypt`, `GB`, `Japan`, ...), 4 POSIX-rule names (`CST6CDT`, ...) whose
   database local time differs from zdump. Abbreviations that Postgres reads as fixed offsets (`CET`, `EST`, `HST`, ...) are served as such
   (proved by the golden data). The names of a DATE_TIME are served as the UTC date after a read-only probe of four records within an hour
   of UTC midnight (`compat/group-by-dbzone.json`).
   **Weeks that start on SUNDAY or SATURDAY** were served before stage 3b by plain calendar arithmetic; stage 3b serves them only where the
   zone's offset does not change within two days of the week's first midnight or of the instant (else refused by name). With the session in
   UTC, `+ INTERVAL '1 day'` and `- INTERVAL '1 day'` are 24 h; away from an offset change they are one local day, so the expression above is
   the calendar week. No golden data covers these two week starts (a follow-up).
2. **The drag, amended, not hidden** (F22-1, F21-1, F21-3). The stored move and the second session moved to WP-072 by an explicit change of
   the binding sentence (stage 3 F now: "a card dragged to another column is shown there by the board, and the board's write is either stored
   or refused by name"). The browser tool exempts only the checks that need the refused write; the card shown in its new column and gone from
   the old must pass (they do); "Load more" is an observation the tool writes; the report (`docs/notes/group-by-browser/groupby-browser.json`)
   is the committed tool's output on the accepted build.
3. **The baseline guard** (F21-5): a full run without the baseline file fails unless `--no-baseline`; a baseline of another reference (origin
   or `/client-config` hash) fails unless `--rebaseline`.
4. **The state replay** (F21-2): the diff of stage 3 lists no file of the state path; `FindMinimalMetadata.collectionHashes` is compared by
   design - its shape, not its content - with the reason beside the rule (`corpus/tools/native-state-replay.mjs`).

## Evidence: the final runs on the accepted build (2026-12-02)

| run | expected | got |
|---|---|---|
| every test of every crate of the workspace | pass | 0 failed (crm-core lib 199, crm-exec `group_by` 37, crm-exec lib 7, ...) |
| fmt; clippy `-D warnings` (core, exec, gateway, port); fork guard | clean | clean; clean; OK |
| node tests of the tools | pass | pass |
| store-call net | 4,663 / 2,665 / 0 wrong | 4,663 / 2,665 / 0 wrong |
| state replay | 93 / 0 / 0 / 0 | 93 / 0 / 0 / 0 |
| record replay (demo user) | 392 / 92 / 0 | 392 / 92 / 0 |
| view twin | 564 / 358 / 126 / 80 / 0 | the same |
| first boot without Node | People, 80 rows | 80 rows |
| browser run | no failed step | 7 steps, 0 failed, 6 checks exempted (all need the refused write) |
| **live twin, 763 cases, the committed baseline** | 0 regressions, 24/24 | **519 equal, 244 refused by name, 0 different, 0 void, 0 drifted, 0 not run; 24/24; baseline 500 equal, 0 regressed** |

By class (equal / refused): A 91 / 27, B 165 / 44, C 263 / 138, D 0 / 35. `(date)` refusals 23 -> 4 (all NONE of an instant); 19 date cases
moved from refused to equal (15 names of a DATE_TIME, 4 zone buckets); no case that was equal is refused. The new baseline (519 cases, a
clean second run) is committed. Deviation, reported by the worker: on the server it ran one read-only `grep` of the version line in the
container and a shell loop around the read-only `psql` calls, outside the two command forms the brief allowed.

## Open findings

F21-1 to F21-7, F22-1, F23-1: implemented (this round decides). F02-12 / F04-8: implemented, the second session is WP-072's now. Every
other finding: verified, superseded or wontfix with its reason (`findings.json`).

## Questions

- **Q1.** Is any group-by answer of the engine not the reference's? In particular: the zone table, the aliases, the abbreviations read as
  fixed offsets, the refused names, the SUNDAY / SATURDAY guard against the expression above.
- **Q2.** Can the twin or the browser tool still call a wrong answer or a failed step a pass?
- **Q3.** Is the amendment of stage 3 F (the stored move to WP-072) acceptable as a decision of the package, given that the write's refusal is
  by name and outside group-by?
- **Q4.** Anything else that blocks acceptance.

Answer by number, findings with file and line, most severe first. A verdict: ACCEPT, ACCEPT WITH FOLLOW-UPS, or HOLD.
