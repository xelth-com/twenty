#!/usr/bin/env bash
# layout-writes.sh <part,part|all> <out dir name> [more flags]: layout-writes-observe.mjs against the clone on 3740, which it changes. Run through wt.sh runfree.
# The tool cannot reach the database: it leaves its questions in <out>/.ask, answered here with read-only SQL.
set -uo pipefail
P=$1; O=$WT_TREE/out/$2; N=eck-layouts-$2-$$; mkdir -p "$O/.ask"; rm -f "$O"/.ask/*
answer() {
  local f b
  while :; do
    for f in "$O"/.ask/*.sql; do
      [ -f "$f" ] || continue
      b=${f%.sql}
      sudo -n docker exec -i -e PGOPTIONS='-c default_transaction_read_only=on' eck-crm-ref2740l-db-1 psql -U postgres -d default -At -v ON_ERROR_STOP=1 < "$f" > "$b.res" 2>&1
      echo $? > "$b.done"; rm -f "$f"; mv "$b.done" "$b.ok"
    done
    sleep 0.05
  done
}
answer & A=$!
# a stopped job takes only the docker client with it, not the container
trap 'sudo -n docker exec "$N" kill -TERM 1; kill $A; exit 143' TERM INT
sudo -n docker run --rm --init --name "$N" --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 --cpuset-cpus 6,7 --cpu-shares 128 \
  -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3740 -e ECK_REFERENCE_HOST=localhost:3740 -e ECK_GATEWAY_URL=http://localhost:3740 \
  -v "$WT_TREE/src:/w:ro" -v "$HOME/eck-build/private:/k:ro" -v "$O:/out" -w /w --entrypoint node twentycrm/twenty:v2.74.0 \
  eck/corpus/tools/layout-writes-observe.mjs --key-file /k/ref-api-key.txt --part "$P" --out /out "${@:3}" < /dev/null &
wait $!; X=$?
kill $A; exit $X
