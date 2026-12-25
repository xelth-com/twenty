#!/usr/bin/env bash
# fresh.sh <empty|birth|refusals|demo> <out name> [arguments of fresh-observe.mjs]: WP-082, on the disposable stack `ref2740n` (3750) whose database never had a workspace.
# The first call dumps that empty database (`$WT_TREE/stores/fresh/idle.dump`); `birth` and `refusals` put it back first, except with FRESH_AS_IT_IS=1.
# `demo <out name> --workspace <id>` reads the database of the demo installation (`ref2740r`) in read-only transactions: no request, nothing restored.
# On another empty stack: FRESH_STACK, FRESH_PORT, FRESH_PG, and a tree without `stores/fresh`. The stack is left with the workspace of the last run.
set -euo pipefail
W=$HOME/eck-build; T=${WT_TREE:?}; DO=$1; N=$2; shift 2; S=$T/stores/fresh; O=$T/out/fresh/$N; C=${FRESH_STACK:-eck-crm-ref2740n}; PORT=${FRESH_PORT:-3750}; PG=${FRESH_PG:-5752}
umask 077; mkdir -p "$S/log" "$O"
if [ "$DO" = demo ]; then
  sudo -n docker inspect -f '{{range .Config.Env}}{{println .}}{{end}}' eck-crm-ref2740r-server-1 | sed -nE "s#^PG_DATABASE_URL=(.*)@[^/]*/(.*)\$#\\1@127.0.0.1:5592/\\2#p" | tr -d '\n' > "$S/demo-db-url.txt"
  exec sudo -n docker run --rm --name eck-fresh --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 --cpuset-cpus 6,7 --cpu-shares 128 -e ECK_CONTRACT_VERSION=v2.74.0 -e PGOPTIONS='-c default_transaction_read_only=on' \
    -v "$T/src:/w:ro" -v "$S:/state:ro" -v "$O:/out" -w /w/eck --entrypoint node twentycrm/twenty:v2.74.0 corpus/tools/fresh-observe.mjs --db-url-file /state/demo-db-url.txt --out /out --do demo "$@" < /dev/null
fi
D() { sudo -n docker exec "$C-db-1" psql -U postgres -d default -v ON_ERROR_STOP=1 -At -c "$1" < /dev/null; }
R() { sudo -n docker exec "$C-redis-1" sh -c "$1" < /dev/null; }
[ -s "$S/db-url.txt" ] || sudo -n docker inspect -f '{{range .Config.Env}}{{println .}}{{end}}' "$C-server-1" | sed -nE "s#^PG_DATABASE_URL=(.*)@[^/]*/(.*)\$#\\1@127.0.0.1:$PG/\\2#p" | tr -d '\n' > "$S/db-url.txt"
if [ ! -s "$S/idle.dump" ]; then
  [ "$(D 'select (select count(*) from core."user") + (select count(*) from core.workspace)')" = 0 ]
  sudo -n docker exec "$C-db-1" pg_dump -U postgres -d default -Fc -n core -n 'workspace_*' < /dev/null > "$S/idle.part" && mv "$S/idle.part" "$S/idle.dump"
elif [ "$DO" != empty ] && [ -z "${FRESH_AS_IT_IS:-}" ]; then
  # The jobs of the workspace before must not run into the next one.
  for _ in $(seq 60); do [ "$(R "redis-cli --scan --pattern 'bull:*:active' | grep -v cron-queue | wc -l; redis-cli --scan --pattern 'bull:*:wait' | grep -v cron-queue | wc -l" | paste -sd+ | bc)" = 0 ] && break; sleep 5; done
  # In one transaction: the server is up, and a row it writes between the data and the indexes breaks a restore.
  for try in 1 2 3; do
    for s in $(D "select nspname from pg_namespace where nspname = 'core' or nspname like 'workspace\\_%'"); do D "drop schema \"$s\" cascade" > /dev/null 2>&1; done
    sudo -n docker exec -i "$C-db-1" pg_restore -U postgres -d default --single-transaction < "$S/idle.dump" && break
    [ "$try" -lt 3 ]
  done
  R "redis-cli --scan | grep -v '^bull:' | xargs -r redis-cli del"
  R "redis-cli --scan --pattern 'bull:*:delayed' | while read -r k; do echo \"\$k \$(redis-cli zcard \$k)\"; done"
  sleep 75 # the server keeps its signing key and its tables of workspaces in the process for a minute
fi
D 'select count(*) || $$ users, $$ || (select count(*) from core.workspace) || $$ workspaces$$ from core."user"'
START=$(date -u +%Y-%m-%dT%H:%M:%SZ); : > "$S/log/worker.log"
( while :; do sudo -n docker logs --since "$START" "$C-worker-1" > "$S/log/next" 2>&1 < /dev/null && mv "$S/log/next" "$S/log/worker.log"; sleep 3; done ) &
F=$!; trap 'kill $F 2>/dev/null || true' EXIT
sudo -n docker run --rm --name eck-fresh --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 --cpuset-cpus 6,7 --cpu-shares 128 -e ECK_CONTRACT_VERSION=v2.74.0 -e "ECK_REFERENCE=http://127.0.0.1:$PORT" -e "ECK_REFERENCE_HOST=localhost:$PORT" \
  -v "$T/src:/w:ro" -v "$S:/state:ro" -v "$O:/out" -w /w/eck --entrypoint node twentycrm/twenty:v2.74.0 \
  corpus/tools/fresh-observe.mjs --db-url-file /state/db-url.txt --worker-log /state/log/worker.log --out /out --do "$DO" "$@" < /dev/null
for id in $(D 'select id from core.workspace'); do
  sudo -n docker exec "$C-server-1" sh -c "cd /app/packages/twenty-server/.local-storage && find . -path '*$id*' -type f -exec stat -c '%s %n' {} +" < /dev/null | sort -k2 > "$O/files.txt" || true
done
sudo -n docker logs --since "$START" "$C-server-1" 2>&1 < /dev/null | sed 's/\x1b\[[0-9;]*m//g' | grep -E ' (ERROR|WARN) ' > "$S/log/server-$N.txt" || true
du -sh "$O"
