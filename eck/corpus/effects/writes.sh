#!/usr/bin/env bash
# writes.sh <name> <port> <twin-write args>: the write twin of corpus/round/writes.sh with this tree's gateway and tools (WP-073)
W=$HOME/eck-build; N=$1; PORT=$2; shift 2; OUT=$WT_TREE/out; R=$WT_TREE/stores/$N; mkdir -p "$OUT" "$OUT/hits"
bash "$(dirname "$0")/gateway.sh" "$N" "$PORT" > "$OUT/writes-$N-gateway.log" 2>&1 &
G=$!; trap 'kill -TERM $G 2>/dev/null; wait $G 2>/dev/null' EXIT
for _ in $(seq 1 900); do (exec 3<>/dev/tcp/127.0.0.1/"$PORT") 2>/dev/null && break; kill -0 $G 2>/dev/null || { cat "$OUT/writes-$N-gateway.log"; exit 1; }; sleep 1; done
sudo -n docker run --rm --name "eck-wp073-writes-$N" --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3480 -e ECK_REFERENCE_HOST=localhost:3480 -e ECK_TWIN_HIT_FILE=/out/hits/hits-3480 -v "$WT_TREE/src:/w:ro" -v "$W/private:/k:ro" -v "$R/definitions.json:/s/definitions.json:ro" -v "$OUT:/out" -w /w --entrypoint node twentycrm/twenty:v2.74.0 \
  eck/corpus/tools/twin-write.mjs --a http://127.0.0.1:3480 --b "http://127.0.0.1:$PORT" --host localhost:3480 --b-origin "http://127.0.0.1:$PORT" --key-file /k/ref-api-key.txt --b-key-file "/k/w-wp073-$N.txt" --definitions /s/definitions.json --report "/out/writes-$N.json" "$@" < /dev/null
