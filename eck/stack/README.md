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

- **Seeding.** A fresh stack has no workspace. Creating the reference
  workspace reproducibly is the rest of `eck/docs/wp/WP-003`.
- The gateway is not part of this compose file.
