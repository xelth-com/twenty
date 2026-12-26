# The round: every oracle on one build

The scripts that ran the table of `docs/notes/v2.74.0-oracles.md` on the server. `env.sh`, which each of them sources first, takes their places from the
environment; with nothing set they run in the layout of that machine: `~/eck-build` with `sync-src/eck` (the sources), `sync-target` (the build), `stores/`,
`capture/`, `logs/` and `private/` (passwords and keys, never here), and the reference stacks on 3460 (pinned), 3480 (a clone, written to), 3540 (disposable,
written to) and 3520 (edited, then upgraded).

| variable | default | in a tree (`WT_TREE` set) | what |
|---|---|---|---|
| `ECK_W` | `~/eck-build` | same | `private/`, the shared base stores and inputs |
| `ECK_SRC` | `$ECK_W/sync-src` | `$WT_TREE/src` | the directory that holds `eck/` |
| `ECK_TARGET` | `$ECK_W/sync-target` | `$WT_TREE/target` | cargo's target |
| `ECK_RUN` | `$ECK_W` | `$WT_TREE/run` | `stores/`, `capture/`, `logs/` of this run |
| `ECK_REF_PINNED`, `_CLONE`, `_DISPOSABLE`, `_EDITED` | ports 3460, 3480, 3540, 3520 on 127.0.0.1 | same | the references; each has `_HOST` (`localhost:<port>`) |
| `ECK_REF_DISPOSABLE_PROJECT` | `eck-crm-ref2740s` | same | its docker project (`row-rule.sh`) |
| `ECK_PORT_BASE` | 3480 | same | our gateways take `base + 3` to `base + 19`, the table is in `env.sh` |
| `ECK_TAG` | empty | empty | suffix of container names and of the key files under `private/` |
| `ECK_PER_MINUTE` | each script's own | same | handed to every tool that takes `--per-minute` |

Two runs side by side need their own `ECK_RUN`, `ECK_PORT_BASE` and `ECK_TAG`. A run directory other than `ECK_W` is filled with what it needs from
there (`logs/fin-control.json`, `capture/browser/shell.sh`). Base stores (`stores/wp071-2740`, and the `stores/edit` and `stores/proof` inputs that
`evidence.sh` and `refusals.sh` open in place) stay under `ECK_W`: do not run those two scripts twice at once. A round without `ECK_RUN` of its own
ends its gateways by process name, another run's too.

The base stores were imported with state format 4. Every script fills its copy (`eck_fill` in `env.sh`, `crm-import --fill-definitions`: format 6, WP-075 and WP-087), so
the bases stay as they are for trees that still read format 4; a base imported afresh is of format 6 and is only compared.

From a tree (`wt.sh` sets `WT_TREE`), one oracle, after a build:

```bash
cd ~/eck-build
./wt.sh run <tree> build cargo build --workspace --bins
./wt.sh runfree <tree> replay env ECK_TAG=-<tree> ECK_PORT_BASE=3660 ECK_REF_PINNED=http://127.0.0.1:3590 corpus/round/replay.sh
```

`wt.sh` starts the job through systemd, which does not pass the caller's variables on: that is why they go inside the command.
The whole round is `corpus/round/round.sh <commit>` and then `corpus/round/round-finish.sh`, with the same variables; it writes to the clone, so point
`ECK_REF_CLONE` at one you may write to, and have the baselines of the round before under `$ECK_W/capture/old`. `vrec2.sh`, `vlive2.sh` and `brall.sh` run
on their own only after `cp $ECK_TARGET/debug/eck-crm $ECK_RUN/capture/writes/eck-crm-view`.

- `full-check.sh`: tests, clippy, fmt, one feature set for every selection of packages, one test program a crate (`docs/notes/build.md`).
- `round.sh <commit>`: builds, hashes the sources and the binary, imports the clone afresh (`implive.sh`), then runs three lanes.
- `round-finish.sh`: which cases are served, and `round.json` (`corpus/tools/round-manifest.mjs`).
  The scripts that wait for exit files remove those of an older round first. A report older than the start of the round fails the manifest.
  In the checkout, once the reports are taken in and staged, `round-manifest.mjs --place` writes where each one is and fails for one that is not tracked.
- `refusals.sh`: five stores the migration must refuse.
- `row-rule.sh`: writes of records that hang on an event or a message, ours over an import of the disposable stack (3540) against that stack.
  It opens the hidden channels there first: an import refuses a reference that hides rows from the key. `row-rule.sh ask` runs beside every round, once
  the build is there: its report is in the manifest, so a round without it fails at the finish.
- `surface.sh`: what the gateway of a worker's tree answers of every operation of the frontend, against the tables of `docs/notes/surface.md`
  (`surface.sh write` puts them there). Asks no reference and starts no gateway.

- `locales-twin.sh`: the state in 35 locales, refusals, event streams and a migrated store against the read clone (`docs/notes/locales.md`); it needs a store of
  its own import (`locales-twin.sh import`, about ten minutes).
- `files.sh`, `files-browser.sh`: not part of the round. What stock Twenty does with files, observed on the clone on 3700, which they write to (`docs/upstream/28-files-observed.md`, section 12).
- `fresh.sh`: not part of the round. How stock Twenty makes a workspace on an empty database, observed on the disposable stack on 3750, which it empties and fills (`docs/upstream/30-fresh-workspace-observed.md`).
- `state-rights.sh`: not part of the round. Who may read which root of the workspace state, observed on the disposable stack on 3540, on which it makes roles, keys, a webhook
  and an invitation and takes them back with `clean` (`docs/upstream/31-state-rights-observed.md`).
- `state-rights-twin.sh`: the same questions asked of 3540 and of this tree's gateway over an import of it (`docs/notes/state-rights.md`). In a worker's tree, after `state-rights.sh prepare`.

Beside the round, `search` (WP-074); these run in a worker's tree (`$WT_TREE/src`, `$WT_TREE/target`):

- `search-observe.sh`: the reference's answers; `search-golden.sh`, `search-letters.sh`, `search-words.sh`: what its Postgres answers (SELECT only).
- `search-twin.sh`: every case, or with `--generated` a few thousand made of the store's words, as each caller, on both servers.
- `search-records.sh`: the record replay of `records.sh`; `search-bench.sh`: the time of one search by the number of records.

- `live.sh`, `live-browser.sh`: not part of the round. What stock Twenty sends on its event stream when records are written, observed on the clone on 3740, which they write to
  (`docs/upstream/29-live-updates-observed.md`, section 15).

`sources_sha256` in `round.json` ties the build to the commit; `round-manifest.mjs` says how to make it from a checkout.
