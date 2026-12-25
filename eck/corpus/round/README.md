# The round: every oracle on one build

The scripts that ran the table of `docs/notes/v2.74.0-oracles.md` on the server, as they ran. They expect the layout of that machine: `~/eck-build` with
`sync-src/eck` (the sources), `sync-target` (the build), `stores/`, `capture/`, `logs/` and `private/` (passwords and keys, never here), and the reference
stacks on 3460 (pinned), 3480 (a clone, written to) and 3520 (edited, then upgraded).

- `full-check.sh`: tests, clippy, fmt.
- `round.sh <commit>`: builds, hashes the sources and the binary, imports the clone afresh (`implive.sh`), then runs three lanes.
- `round-finish.sh`: which cases are served, and `round.json` (`corpus/tools/round-manifest.mjs`).
  The scripts that wait for exit files remove those of an older round first. A report older than the start of the round fails the manifest.
  In the checkout, once the reports are taken in and staged, `round-manifest.mjs --place` writes where each one is and fails for one that is not tracked.
- `refusals.sh`: five stores the migration must refuse.
- `row-rule.sh`: writes of records that hang on an event or a message, ours over an import of the disposable stack (3540) against that stack.
  It opens the hidden channels there first: an import refuses a reference that hides rows from the key. `row-rule.sh ask` runs beside every round, once
  the build is there: its report is in the manifest, so a round without it fails at the finish.

Beside the round, `search` (WP-074); these run in a worker's tree (`$WT_TREE/src`, `$WT_TREE/target`):

- `search-observe.sh`: the reference's answers; `search-golden.sh`, `search-letters.sh`, `search-words.sh`: what its Postgres answers (SELECT only).
- `search-twin.sh`: every case, or with `--generated` a few thousand made of the store's words, as each caller, on both servers.
- `search-records.sh`: the record replay of `records.sh`; `search-bench.sh`: the time of one search by the number of records.

`sources_sha256` in `round.json` ties the build to the commit; `round-manifest.mjs` says how to make it from a checkout.
