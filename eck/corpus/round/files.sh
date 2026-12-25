#!/usr/bin/env bash
# files.sh <part,part|all> <out dir name> [more flags]: files-observe.mjs against the clone on 3700, which it changes. Run through wt.sh runfree.
# The tool cannot reach the database or the storage: it leaves requests in <out>/.ask, answered here with read-only SQL and listings.
set -uo pipefail
P=$1; O=$WT_TREE/out/$2; N=eck-files-$2-$$; mkdir -p "$O/.ask"; rm -f "$O"/.ask/*
STORE=/app/packages/twenty-server/.local-storage
answer() {
  local f b k n
  while :; do
    for f in "$O"/.ask/*.sql "$O"/.ask/*.disk "$O"/.ask/*.sha; do
      [ -f "$f" ] || continue
      b=${f%.*}; k=${f##*.}
      case $k in
        sql) sudo -n docker exec -i -e PGOPTIONS='-c default_transaction_read_only=on' eck-crm-ref2740f-db-1 psql -U postgres -d default -At -v ON_ERROR_STOP=1 < "$f" > "$b.res" 2>&1;;
        disk) sudo -n docker exec eck-crm-ref2740f-server-1 sh -c "find $STORE/20202020-1c25-4d02-bf25-6aeccf7ea419 $STORE/3b8e6458-5fc1-4e63-8563-008ccddaa6db \( -path '*/files-field*' -o -path '*/core-picture*' \) \( -type f -o -type d -empty \) -exec stat -c '%F|%s|%n' {} + | sed 's/^regular empty file/file/;s/^regular file/file/'" > "$b.res" 2>&1 < /dev/null;;
        sha) n=$(cat "$f"); case $n in *..*|*[!A-Za-z0-9._/-]*) echo "not a storage path" > "$b.res"; false;; *) sudo -n docker exec eck-crm-ref2740f-server-1 sha256sum "$STORE/$n" > "$b.res" 2>&1 < /dev/null;; esac;;
      esac
      echo $? > "$b.done"; rm -f "$f"; mv "$b.done" "$b.ok"
    done
    sleep 0.1
  done
}
answer & A=$!
# a stopped job takes only the docker client with it, not the container
trap 'sudo -n docker exec "$N" kill -TERM 1; kill $A; exit 143' TERM INT
sudo -n docker run --rm --init --name "$N" --network host --user "$(id -u):$(id -g)" --memory 2g --cpus 1 --cpuset-cpus 6,7 \
  -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3700 -e ECK_REFERENCE_HOST=localhost:3700 -e ECK_GATEWAY_URL=http://localhost:3700 \
  -v "$WT_TREE/src:/w:ro" -v "$HOME/eck-build/private:/k:ro" -v "$O:/out" -w /w --entrypoint node twentycrm/twenty:v2.74.0 \
  eck/corpus/tools/files-observe.mjs --key-file /k/ref-api-key.txt --part "$P" --out /out "${@:3}" < /dev/null &
wait $!; X=$?
kill $A; exit $X
