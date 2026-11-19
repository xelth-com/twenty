# WP-007  Record the first corpus

Phase: 0    Depends on: WP-003, WP-005, WP-006    Executor: driver

Status: blocked on WP-003.

## Objective

Produce the first differential corpus by driving the stock frontend through
the gateway on the reference stack, and prove phase 0 by replaying it with
zero differences.

## Read first

- `eck/docs/ARCHITECTURE.md` - section 13, phase 0.
- `eck/stack/README.md`, `eck/corpus/FORMAT.md`.
- `eck/docs/wp/WP-006-differential-tester.md` - command line.

## Deliverable

```
eck/corpus/<version>/01-navigation.jsonl
eck/corpus/<version>/02-table-views.jsonl
eck/corpus/<version>/03-record-pages.jsonl
eck/corpus/<version>/04-search-and-filters.jsonl
eck/corpus/<version>/05-kanban-and-groups.jsonl
eck/corpus/<version>/README.md      what was clicked for each file, in order
eck/corpus/ignore.toml              ignore rules, each with a reason (may be empty)
```

## Specification

Start the gateway with recording on, against the freshly reset and seeded
reference stack, open the frontend **at the gateway's address**, sign in as
the demo user, and perform one scripted session per file. Restart the gateway
between sessions so each file is one recording; rename the recorder's output
to the names above.

| File | Session |
|---|---|
| `01-navigation` | sign in; open each item of the left navigation once; open the settings home |
| `02-table-views` | People and Companies tables: scroll far enough to load a second page; sort by two different columns, ascending and descending; show a hidden column; hide one |
| `03-record-pages` | open three people and three companies; on each open every tab of the record page (timeline, tasks, notes, files, emails, calendar) |
| `04-search-and-filters` | global search with three terms; on People apply a text filter, a date filter, a relation filter (company), and one combined filter with two conditions |
| `05-kanban-and-groups` | Opportunities as a board; drag nothing; switch the grouping field; open a view with aggregates in the footer if one exists, otherwise add a count aggregate to a table view |

**Do not create, edit or delete records** during recording. The corpus must
be replayable any number of times against a reset stack with the same result.
The few mutations the frontend sends on its own (for example recording that a
view was opened) are fine; the tester skips them.

If the frontend does not work through the gateway - anything that works at
Node's own address and not at the gateway's - stop. That is a defect in
WP-002, and reporting it precisely (the request, both responses) is this
package's most valuable possible outcome.

## Acceptance

1. Each file has at least 30 lines.
2. `grep -rIiE 'sess_|bearer |"cookie"|"authorization"' eck/corpus` finds
   nothing.
3. On a reset and seeded stack:
   `crm-difftest --corpus eck/corpus/<version>/*.jsonl --a <node> --b <gateway> --cookie-file ... --origin ...`
   exits `0` with `different 0   errors 0`. Paste the summary line into the
   report.
4. Run it a second time without resetting: the same summary. (A corpus that
   differs between runs contains something non-deterministic; find it and
   either remove that request or add an ignore rule with the reason.)

## Out of scope

Automating the browser session (a later package, once the manual sessions
have shown which screens matter). Recording any stack that holds real data.
