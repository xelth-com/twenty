# WP-003  Reference stack

Phase: 0    Depends on: none    Executor: driver

Status: **blocked** until a host with a container runtime is named
(ARCHITECTURE section 14, question 1). Everything below can be prepared, but
not accepted, without one.

## Objective

Provide a repeatable way to start stock Twenty, at exactly the release in
`eck/UPSTREAM_VERSION`, with a seeded workspace. It has two uses
(ARCHITECTURE D3): the reference that every differential test compares
against, and - with the same compose file - the Node, Postgres and Redis that
serve the non-record surfaces in stage A.

## Read first

- `eck/docs/UPSTREAM_SYNC.md` - invariant 3.
- `eck/docs/upstream/04-inventory-license-ops.md` - "Runtime footprint",
  "Build, dev, test commands", "Upgrade mechanics".
- `packages/twenty-docker/docker-compose.yml` and
  `packages/twenty-docker/twenty/entrypoint.sh` (upstream's own compose file
  and start-up script - the model to follow).

## Deliverable

```
eck/stack/docker-compose.yml
eck/stack/.env.example
eck/stack/up.sh            start, wait until healthy
eck/stack/seed.sh          create the reference workspace and its data
eck/stack/README.md        how to run it, what is in it, how to reset it
```

## Specification

- **Services:** `db` (`postgres:16`), `redis` (pinned to a version tag, with
  `--maxmemory-policy noeviction` as upstream sets it), `server` and `worker`
  (both `twentycrm/twenty:<tag>`). The image tag is derived from
  `eck/UPSTREAM_VERSION` by dropping the `twenty/` prefix; `up.sh` computes
  it, the compose file takes it as `${TAG}` and has no default.
- **Ports** are published on `127.0.0.1` only: Node on 3000, Postgres on
  5432, Redis on 6379. Postgres and Redis are published because the gateway
  runs outside the compose network during development and reads both.
- **`SERVER_URL` is the gateway's origin** (`http://localhost:3400` by
  default), not Node's: the browser reaches the system through the gateway,
  and Node derives cookies, redirects and the workspace from that URL. Node
  must be told to trust the gateway as a proxy - find the configuration
  variable for that in upstream's configuration (it is listed as env-only in
  the fact file) and set it.
- **Secrets** (`ENCRYPTION_KEY`, `APP_SECRET`, the Postgres password) come
  from `eck/stack/.env`, which is git-ignored. `.env.example` lists every
  variable with a comment and no real value; `up.sh` refuses to start with a
  missing or placeholder value and prints the command to generate one.
- **Seeding.** The reference workspace must be the same every time. Establish
  which of these works with the production image, in this order, and
  implement the first that does:
  1. upstream's development seed command run inside the server container;
  2. a workspace created through the public sign-up API, which upstream
     pre-fills with demo records.
  Record in `README.md` which one was used and the credentials of the seeded
  user (they are demo credentials on a local stack, not secrets).
- **Reset** is one documented command that removes the volumes and re-seeds.
- **No real data, ever.** State in `README.md` that this stack exists to be
  recorded and compared, and must never hold a customer's records.

## Acceptance

On the named host:

1. `eck/stack/up.sh` exits 0 and `curl -fsS http://127.0.0.1:3000/healthz`
   succeeds.
2. After `eck/stack/seed.sh`, signing in with the documented demo user in a
   browser at Node's own address shows a workspace with people and companies.
3. Reset, `up.sh` and `seed.sh` again, twice: the row counts of the `person`
   and `company` tables in the workspace schema are identical in both runs.
4. `eck/scripts/check-fork-diff.sh` prints `OK`.

Report the memory use of each container at idle (`docker stats --no-stream`),
because that figure decides where this can run.

## Out of scope

The gateway is not part of the compose file yet. No production hardening, no
TLS, no backups. Do not build upstream packages.
