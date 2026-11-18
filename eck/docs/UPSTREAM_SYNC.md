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
3. **The Node server and the frontend run from the official image** of the
   release in `eck/UPSTREAM_VERSION`. We read upstream source; we do not build
   it. The image already contains the built frontend
   (`eck/docs/upstream/04-inventory-license-ops.md`, "Runtime footprint").
   This stops being true only for a package we have had to patch, and patching
   is what invariant 1 forbids.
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
7. Start the reference stack on the new image. The image upgrades the database
   itself at start-up; upstream supports jumping across versions, so no
   intermediate releases are needed.
8. Run the differential suite (`eck/docs/ARCHITECTURE.md`, "Differential
   testing") against the new stack.
9. For every capability that no longer matches Node: fix it, or set it to
   `proxy` for this version in the compatibility manifest. **Shipping a
   release never waits for a Rust fix** - the Node code serves the request in
   the meantime.
10. Add the version to the manifest's supported list, merge `eck-sync/...`
    into `eck`, delete the sync branch.

### Why step 9 is always available

The gateway decides per request whether Rust or Node answers it, and Node is
the default. On start-up it compares the version of the Node server it fronts
with the versions its native code was verified against. An unverified version
puts every capability in `proxy` mode: the deployment behaves exactly like
stock Twenty, only through one more hop. This is the mechanism behind "if our
version lags, their modules do the work", and it is why adopting a release is
never blocked on us.

## The contract snapshot

The parts of upstream our Rust code depends on are not its TypeScript; they
are three interfaces that we can dump and diff mechanically:

| File in `eck/contract/<version>/` | Source | Breaks |
|---|---|---|
| `graphql-records.sdl`, `graphql-metadata.sdl` | introspection of the two GraphQL endpoints on a seeded workspace | request classification, result shaping |
| `core-schema.sql`, `workspace-schema.sql` | `pg_dump --schema-only` of the `core` schema and one seeded workspace schema | metadata loader, SQL generation |
| `shared-exports.txt` | exported names of the `twenty-shared` modules we bundle | TypeScript-in-WASM modules |

A release whose snapshot is identical to the previous one in the parts a
capability reads cannot have broken that capability's inputs; the differential
suite then confirms behaviour. A release that changed them tells us exactly
which capability to re-verify before trusting it.

## What we do not do

- **We do not patch upstream TypeScript to call Rust.** It is the obvious way
  to "replace a heavy function", and it turns every release into hand-merging.
  Rust takes over at the network boundary instead.
- **We do not run a `main` snapshot in production.**
- **We do not keep long-lived work branches.** A branch that is merged is
  deleted; a branch that is not merged has its reason written in
  `eck/docs/WORKPLAN.md`.
