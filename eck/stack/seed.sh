#!/usr/bin/env bash
# Create the reference workspaces with upstream's own development seed - the
# data set upstream runs its integration tests against.
# Run on an EMPTY stack (after ./up.sh on fresh volumes). Takes about 2 minutes.
# Usage: ./seed.sh [--light]
#   --light   only the first workspace, no demo custom objects, 5 records per object
set -euo pipefail

cd "$(dirname "$0")"

existing="$(docker compose exec -T db psql -U postgres -d default -Atc 'select count(*) from core.workspace')"
if [ "${existing}" != "0" ]; then
  echo "seed.sh: the stack already has ${existing} workspace(s). Seeding is for an empty stack." >&2
  echo "  to start over:  docker compose down --volumes && ./up.sh && ./seed.sh" >&2
  exit 2
fi

docker compose exec -T server yarn command:prod workspace:seed:dev "$@" > seed.log 2>&1 || {
  echo "seed.sh: the seed command failed; last lines of seed.log:" >&2
  tail -n 20 seed.log >&2
  exit 1
}

echo "seed.sh: done. Workspaces:"
docker compose exec -T db psql -U postgres -d default -Atc \
  'select id || '"'"'  '"'"' || "displayName" from core.workspace order by "createdAt"'
