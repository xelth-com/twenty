# The reference stack

Stock Twenty, unmodified, from the official image: Postgres 16, Redis, the
Twenty server and its worker. It exists to be **compared against and recorded
from** - it is what "what does Twenty do here?" is answered by.

**It never holds real data.** Only seeded demo records. A recording of its
traffic contains its data.

## Run it

```sh
cp .env.example .env      # then fill in the two secrets; see the comments in the file
./up.sh                   # starts everything, waits until the server is healthy
```

`up.sh` takes the image tag from `../UPSTREAM_VERSION` unless `.env` sets
`TAG`. Upstream publishes a release's git tag before its image; until the
image exists, set `TAG` to the newest published release and remove the line
again afterwards.

| What | Where (on the host that runs it) |
|---|---|
| Twenty: frontend and API | `http://127.0.0.1:3410` |
| Postgres | `127.0.0.1:5442`, user `postgres`, database `default` |
| Redis | `127.0.0.1:6389` |

Everything is bound to the loopback interface. From a workstation, reach it
through an SSH tunnel, for example
`ssh -L 3410:127.0.0.1:3410 <host>`, and open `http://localhost:3410` - which
is why `SERVER_URL` in `.env` is that address.

## Seed it

```sh
./seed.sh                 # on an empty stack; about two minutes
```

This runs upstream's own development seed, `workspace:seed:dev`, which the
production image contains. It is the data set upstream runs its integration
tests against, so their test fixtures and ours describe the same records.

| What it creates (measured on v2.59.3) | |
|---|---|
| Workspaces | `Apple` (`20202020-1c25-4d02-bf25-6aeccf7ea419`) and `YCombinator` (`3b8e6458-5fc1-4e63-8563-008ccddaa6db`) |
| In `Apple` | 1,200 people, 599 companies, 150 opportunities, 1,800 notes, 1,800 tasks, 1,005 workspace members; 86 objects defined |
| Sign-in | the demo account from upstream's own documentation: `tim@apple.dev`, password `tim@apple.dev` |

With multi-workspace mode off, as here, the server resolves every request to
the `Apple` workspace.

Not yet established: whether two seeds of two fresh stacks produce identical
records - part of the seed generates users at random. Until that is checked,
treat a recorded corpus as valid for the stack it was recorded on.

An API key for a workspace, for tools that cannot sign in:
`docker compose exec -T server yarn command:prod workspace:generate-api-key --help`.

## Everyday commands

```sh
docker compose ps
docker compose logs --tail 80 server
docker compose down            # stop, keep the data
docker compose down --volumes  # stop and DELETE the data: the reset
docker stats --no-stream       # memory per container
```

After a reset, `./up.sh` initialises an empty database again.

## Changing the Twenty version

Change `../UPSTREAM_VERSION` (or `TAG` in `.env`) and run `./up.sh`. The
server upgrades its database on start-up; upstream supports jumping across
versions.

## Not done yet

- Whether seeding is reproducible record for record (above).
- The gateway is not part of this compose file.
