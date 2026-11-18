# WP-004  Contract snapshot script

Phase: 0    Depends on: WP-003    Executor: driver

Status: blocked on WP-003.

## Objective

Dump, from the running reference stack, the three interfaces our Rust code
depends on, so that two upstream releases can be compared mechanically.

## Read first

- `eck/docs/UPSTREAM_SYNC.md` - "The contract snapshot".
- `eck/stack/README.md` (from WP-003) - how to reach the stack and sign in.
- `eck/docs/upstream/01-surface-auth-permissions-cache.md` - section 1 (the
  two GraphQL endpoints) and section 3 (how to obtain a token).

## Deliverable

```
eck/scripts/contract-snapshot.sh
eck/contract/<version>/graphql-records.sdl
eck/contract/<version>/graphql-metadata.sdl
eck/contract/<version>/core-schema.sql
eck/contract/<version>/workspace-schema.sql
eck/contract/<version>/shared-exports.txt
eck/contract/<version>/MANIFEST.txt
```

`<version>` is the content of `eck/UPSTREAM_VERSION` without the `twenty/`
prefix, for example `v2.60.0`.

## Specification

The script takes no arguments, reads connection settings from
`eck/stack/.env`, and writes the directory above. It must be **deterministic**:
run twice against an unchanged stack, it produces byte-identical files.

| File | How | Determinism |
|---|---|---|
| `graphql-records.sdl` | introspection query against `POST /graphql` as the seeded user, printed as SDL | types and fields sorted by name |
| `graphql-metadata.sdl` | the same against `POST /metadata` | same |
| `core-schema.sql` | `pg_dump --schema-only --schema=core --no-owner --no-privileges` | strip the dump's version and timestamp comment lines |
| `workspace-schema.sql` | the same for the seeded workspace's schema | same, and replace the workspace schema's actual name with the literal `workspace_REF` everywhere |
| `shared-exports.txt` | the exported names of `packages/twenty-shared/src/utils/index.ts`, one per line | sorted |
| `MANIFEST.txt` | upstream version, the commit of the tag, and the SHA-256 of each file above | - |

Use the tools already on the host (`curl`, `pg_dump` from the Postgres
container, a small script for the SDL printing). Do not add a Node dependency
to the repository; if the SDL printer needs a library, run it with a one-off
container or `npx` and say which in the script's header comment.

Never write a token, cookie or password into any output file.

## Acceptance

1. Run the script twice: `git status --porcelain eck/contract` is empty after
   the second run (nothing changed).
2. `graphql-records.sdl` contains the type `Person` and a query field
   `people`; `core-schema.sql` contains a `CREATE TABLE` for the object
   metadata table.
3. `grep -rIiE 'bearer |sess_|password' eck/contract` finds nothing.
4. `eck/scripts/check-fork-diff.sh` prints `OK`.

## Out of scope

Comparing two snapshots (a later package). Dumping data. Anything about Redis
key formats.
