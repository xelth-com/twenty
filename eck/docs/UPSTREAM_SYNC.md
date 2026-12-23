# Tracking upstream

This fork exists to keep absorbing Twenty releases indefinitely. Everything in
this file serves one property: **a new upstream release merges without
conflicts, and nothing we built silently breaks when it does.**

## Invariants

1. **The fork is an upstream release plus the `eck/` directory.** We do not
   edit upstream-owned files. `eck/scripts/check-fork-diff.sh` enforces this:
   it fails when any path outside `eck/` differs from the release named in
   `eck/UPSTREAM_VERSION`, unless the path is listed in
   `eck/fork-allowlist.txt` with a reason. The allow-list is empty and should
   stay empty; each entry is a merge conflict we agree to resolve by hand on
   every release.
2. **We track release tags, not `main`.** Upstream tags releases as
   `twenty/vX.Y.Z` (older releases used `vX.Y.Z`; that family stopped at
   `v2.9.0`). A release tag matches a published Docker image
   `twentycrm/twenty:vX.Y.Z`; an arbitrary commit of `main` matches nothing.
   **The image is published after the tag** - on 2026-11-18 the tag
   `twenty/v2.60.0` existed and the image did not. A release can be adopted
   when its image exists.
3. **The Node server and the frontend run from the official image** of the
   release in `eck/UPSTREAM_VERSION`. We read upstream source; we do not build
   it. The image already contains the built frontend
   (`eck/docs/upstream/04-inventory-license-ops.md`, "Runtime footprint").
   This stops being true only for a package we have had to patch, and patching
   is what invariant 1 forbids. The image is the **test reference** and the
   back end of development mode; it is never part of a deployment
   (ARCHITECTURE D3, D11). The built frontend inside it is what our service
   serves in production.
4. **Files marked `/* @license Enterprise */` are off limits**: not copied,
   not ported, not used as the reference for Rust code. See
   `eck/docs/ARCHITECTURE.md`, "Licensing".

## Branches and remotes

| Name | What it is | Who writes to it |
|---|---|---|
| remote `upstream` | `github.com/twentyhq/twenty`; push URL disabled | nobody |
| remote `origin` | `github.com/xelth-com/twenty`, our fork | us |
| `main` | mirror of `upstream/main`, fast-forward only | nobody; only `git merge --ff-only upstream/main` |
| `eck` | the integration branch: release tag + `eck/` | merges from work branches and from release tags |
| `eck-wp/<id>-<slug>` | one work package | one worker; merged into `eck`, then deleted |
| `eck-sync/<version>` | one upstream update in progress | whoever runs the update; merged into `eck`, then deleted |

`eck` moves forward by **merging** the next release tag, never by rebasing:
work branches are cut from it and a rebase would orphan them.

Fetch only what is needed. The upstream repository has hundreds of branches
and several tag families:

```sh
git fetch upstream main --no-tags
git fetch upstream tag twenty/v2.61.0 --no-tags
```

## Updating to a new release

Run from the repository root on a clean tree. `NEW` is the tag being adopted.

1. `git fetch upstream main --no-tags && git fetch upstream tag $NEW --no-tags`
2. `git checkout main && git merge --ff-only upstream/main`
3. `git checkout -b eck-sync/${NEW#twenty/} eck && git merge $NEW`
   The merge is conflict-free while invariant 1 holds. A conflict means the
   invariant was broken; fix that, do not resolve around it.
4. Write `$NEW` into `eck/UPSTREAM_VERSION`, then run
   `eck/scripts/check-fork-diff.sh`.
5. **Regenerate the contract snapshot** under `eck/contract/<version>/` (see
   below) and diff it against the previous version's snapshot.
6. Re-derive the fact files in `eck/docs/upstream/` for the areas the contract
   diff touches. Their header says which release they describe; a fact file
   describing an older release than `eck/UPSTREAM_VERSION` is a known gap, not
   a reference.
   **`06-what-node-needs-from-records.md` is re-derived for every release,
   whatever the diff says**, and the two lists made from it are updated:
   `eck/compat/node-owned-objects.toml` and
   `eck/compat/record-derived-fields.toml`. They govern development mode,
   where a Node server with empty record tables stands behind our service: a
   release that starts using another object inside Node, or adds a static
   field computed from records, breaks nothing visibly there - the symptom is
   an empty answer - so this cannot be left to the tests.
7. Start the reference stack on the new image. The image upgrades the database
   itself at start-up; upstream supports jumping across versions, so no
   intermediate releases are needed.
8. Let the reference's worker finish its queue first: the channel rules of an
   upgraded server are made by it, and until then the key is given no message
   and no event, without an error (`crm-import` refuses that, `rows-hidden`).
   Copy the reference workspace's records into our store with `crm-import`,
   then run the differential suite (`eck/docs/ARCHITECTURE.md`, D5) - our
   service against the reference, on the same data.
9. For every record capability that no longer matches: fix it. **A release is
   not adopted while a capability that is switched on fails on it.** Records
   live only in our store (ARCHITECTURE D2), so there is no upstream code to
   fall back on for them. Until the suite passes, production stays on the
   previous release - `eck` keeps its `UPSTREAM_VERSION` and its image tag -
   and the sync branch waits.
10. Add the version to the capability manifest, merge `eck-sync/...` into
    `eck`, delete the sync branch.

### What a deployment needs at a cut-over

A populated store is not re-imported at a new release: it is migrated by
`crm-migrate` (built with the release that needs it, WP-071 stage 2b), which
takes what upstream's own upgrade does to the store's **seed** and carries
over what the workspace wrote. A deployment therefore has to have:

1. **Its seed, kept**: the quiescent dump it was imported from and the import
   of that dump. `crm-import` records the seed in the store
   (`--seed-label`, `--seed-dump-sha256`). A store without a seed record is
   refused; `crm-import --record-seed` adds one afterwards only while nothing
   but the import has written to the store.
2. **A place to restore the dump and run the new release's image once,
   offline.** This is the only moment a deployment needs Node, Postgres and
   Redis; they serve nobody. Wait until every upgrade command is `completed`
   and the worker's non-cron queues are empty, then stop the worker and import
   the result: the **upgraded seed**.
3. **A moment without writers**, from the copy of the live store until the
   gateway is started on the new one: a later write to the old store is lost.
   Stop the gateway first: the migration refuses a store that an engine holds
   (`live-store-held`). If in doubt whether something was written after the
   copy, compare the report's `live_last_event` with the last event of the old
   store.
4. **Room for a second store.** The migration writes a new directory and never
   the live one. The old directory stays until the new release is accepted; it
   is the way back.

The migration refuses a store by name rather than guess, for instance when the
workspace changed something the upgrade also touches. So it is rehearsed on a
copy before the writers are stopped. After it, the upgraded dump and its import
are the seed of the next release and are kept in place of the old ones.

### What adopting a release waits for

A new release means a new frontend, and a frontend talks to our backend, not
to upstream's (ARCHITECTURE D11). So a release is adopted when everything
the new frontend asks of the backend, and that we have switched on, passes
against the new reference.

How long that takes depends on where the release changed things. The record
API is the part of upstream that changes least
(`eck/docs/upstream/03`, section 6): a release that touched only other areas
re-verifies in a day. Sign-in and the metadata API change most; from the
moment those are ours, a release that changes them waits until we have
followed. That is a permanent cost of owning the whole backend, stated in
ARCHITECTURE sections 15 and 16, and it is the reason the contract snapshot
and the recorded corpus are built before the capabilities are: they say
*what* moved before anyone has to find out the hard way.

Two things make it bearable. The standard objects are taken from each
release as data, not ported (ARCHITECTURE section 7). And upstream's pure
shared logic is rebuilt from their source at each release (ARCHITECTURE
section 11), so that part cannot fall behind.

## The contract snapshot

The parts of upstream our Rust code depends on are not its TypeScript; they
are three interfaces that we can dump and diff mechanically:

| File in `eck/contract/<version>/` | Source | Breaks |
|---|---|---|
| `graphql-records.sdl` | introspection of `/graphql` on a seeded workspace | the record API: request classification, input validation, result shaping |
| `graphql-metadata.sdl` | introspection of `/metadata` | sign-in and the metadata API, once they are ours |
| `core-schema.sql` | `pg_dump --schema-only` of the `core` schema | the importer, which reads definitions, users and roles out of a Twenty Postgres |
| `workspace-schema.sql` | `pg_dump --schema-only` of one seeded workspace schema | the importer, which reads records out of a Twenty Postgres |
| `standard-objects.json` | the object, field and view definitions of a freshly created workspace, exported as data | our own definitions: the difference between two releases' exports is the migration |
| `shared-exports.txt` | exported names of the `twenty-shared` modules we bundle | TypeScript-in-WASM modules |

A release whose snapshot is identical to the previous one in the parts a
capability reads cannot have broken that capability's inputs; the differential
suite then confirms behaviour. A release that changed them tells us exactly
what to re-verify before adopting it.

## What we do not do

- **We do not patch upstream TypeScript to call Rust.** It is the obvious way
  to "replace a heavy function", and it turns every release into hand-merging.
  Rust takes over at the network boundary instead.
- **We do not run a `main` snapshot in production.**
- **We do not keep long-lived work branches.** A branch that is merged is
  deleted; a branch that is not merged has its reason written in
  the plan (`.c3/ROADMAP.md`, local).
