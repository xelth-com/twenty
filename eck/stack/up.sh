#!/usr/bin/env bash
# Start the reference stack and wait until the Twenty server is healthy.
# Usage: ./up.sh            (run from eck/stack/, or from a copy of that directory
#                            with UPSTREAM_VERSION one level above it)
# Exit 0 = healthy, 1 = did not become healthy, 2 = configuration error.
set -euo pipefail

cd "$(dirname "$0")"

if [ ! -f .env ]; then
  echo "up.sh: no .env here. Copy .env.example to .env and fill it in." >&2
  exit 2
fi

# Read only the variables we check; the file is not sourced, so it cannot run code.
get() { sed -n "s/^$1=//p" .env | tail -n 1 | tr -d '\r'; }

for name in SERVER_URL PG_DATABASE_PASSWORD ENCRYPTION_KEY; do
  value="$(get "$name")"
  if [ -z "$value" ] || [ "$value" = "replace_me" ]; then
    echo "up.sh: $name is missing or still a placeholder in .env." >&2
    echo "  PG_DATABASE_PASSWORD:  openssl rand -hex 32" >&2
    echo "  ENCRYPTION_KEY:        openssl rand -base64 32" >&2
    exit 2
  fi
done

TAG="$(get TAG)"
if [ -z "$TAG" ]; then
  if [ ! -f ../UPSTREAM_VERSION ]; then
    echo "up.sh: TAG is not set in .env and ../UPSTREAM_VERSION does not exist." >&2
    exit 2
  fi
  TAG="$(tr -d ' \r\n' < ../UPSTREAM_VERSION)"
  TAG="${TAG#twenty/}"
fi
export TAG
echo "up.sh: image twentycrm/twenty:$TAG"

docker compose up -d

port="$(get NODE_HOST_PORT)"; port="${port:-3410}"
echo "up.sh: waiting for http://127.0.0.1:$port/healthz (the first start initialises the database; allow several minutes)"
for _ in $(seq 1 120); do
  if curl -fsS --max-time 3 "http://127.0.0.1:$port/healthz" > /dev/null 2>&1; then
    echo "up.sh: healthy"
    exit 0
  fi
  sleep 5
done

echo "up.sh: not healthy after 10 minutes. Look at: docker compose logs --tail 80 server" >&2
exit 1
