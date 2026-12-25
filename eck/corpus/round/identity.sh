#!/usr/bin/env bash
# identity.sh <out name> [phases]: WP-077a. Puts the disposable stack `ref2740i` (3570) back to its starting state and runs identity-observe.mjs on it.
# The starting state is a dump made by the first call (IDENTITY_KEEP=1 leaves the stack as the last run left it: for trying a phase).
# `touch $WT_TREE/stores/identity/stop` ends a run after the current case. The stack's own Redis loses every key but the queues: its caches and throttles.
set -euo pipefail
W=$HOME/eck-build; T=${WT_TREE:?}; N=$1; PHASES=${2:-}; S=$T/stores/identity; O=$T/out/$N; C=eck-crm-ref2740i
umask 077; mkdir -p "$S/mail" "$O"; rm -f "$O"/*.json "$S/stop"
D() { sudo -n docker exec "$C-db-1" psql -U postgres -d default -v ON_ERROR_STOP=1 -At "$@" < /dev/null; }
[ -s "$S/db-url.txt" ] || sudo -n docker inspect -f '{{range .Config.Env}}{{println .}}{{end}}' "$C-server-1" | sed -nE 's#^PG_DATABASE_URL=(.*)@[^/]*/(.*)$#\1@127.0.0.1:5572/\2#p' | tr -d '\n' > "$S/db-url.txt"
if [ ! -s "$S/baseline.dump" ]; then
  sudo -n docker exec "$C-db-1" pg_dump -U postgres -d default -Fc -n core -n 'workspace_*' < /dev/null > "$S/baseline.part" && mv "$S/baseline.part" "$S/baseline.dump"
  { sudo -n docker exec -i "$C-db-1" pg_restore -a -f - < "$S/baseline.dump" | grep -oE '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}'; D -c "select nspname from pg_namespace where nspname like 'workspace%'"; } | sort -u > "$S/known-ids.txt"
elif [ -z "${IDENTITY_KEEP:-}" ]; then
  # In one transaction: the server is up, and a row it writes between the data and the indexes breaks a restore.
  for try in 1 2 3; do
    for s in $(D -c "select nspname from pg_namespace where nspname = 'core' or nspname like 'workspace\\_%'"); do D -c "drop schema \"$s\" cascade" > /dev/null 2>&1; done
    sudo -n docker exec -i "$C-db-1" pg_restore -U postgres -d default --single-transaction < "$S/baseline.dump" && break
    [ "$try" -lt 3 ]
  done
fi
wc -l "$S/known-ids.txt"
sudo -n docker exec "$C-redis-1" sh -c "redis-cli --scan | grep -v '^bull:' | xargs -r redis-cli del" < /dev/null
# The worker dies of a full heap now and then and needs minutes to come back.
for _ in $(seq 90); do sudo -n docker logs --since "$(sudo -n docker inspect -f '{{.State.StartedAt}}' "$C-worker-1")" "$C-worker-1" 2>&1 < /dev/null | grep 'Starting Nest application' > /dev/null && break; sleep 5; done
sleep 20
START=$(date -u +%Y-%m-%dT%H:%M:%SZ); : > "$S/mail/worker.log"
( while :; do sudo -n docker logs --since "$START" "$C-worker-1" > "$S/mail/next" 2>&1 < /dev/null && mv "$S/mail/next" "$S/mail/worker.log"; sleep 1; done ) &
F=$!; trap 'kill $F 2>/dev/null || true' EXIT
sudo -n docker run --rm --name eck-identity --network host --user "$(id -u):$(id -g)" --memory 1500m --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3570 -e ECK_REFERENCE_HOST=localhost:3570 \
  -v "$T/src:/w:ro" -v "$W/private:/k:ro" -v "$S:/state:ro" -v "$O:/out" -w /w/eck --entrypoint node twentycrm/twenty:v2.74.0 \
  corpus/tools/identity-observe.mjs --private /k --db-url-file /state/db-url.txt --mail-log /state/mail/worker.log --known /state/known-ids.txt --out /out ${PHASES:+--phase "$PHASES"} ${IDENTITY_GO_ON:+--go-on} < /dev/null
