#!/usr/bin/env bash
# twin.sh <name> <port> [-- <write-effects args>] : our gateway (this tree's build) over a fresh copy of the import against the clone 3480, the
# same writes to both, what each leaves behind compared (WP-073):
# read back over the API, and every row of every table either side touched. Runs in a worker's tree (WT_TREE); report and log in $WT_TREE/out.
set -u
W=$HOME/eck-build; N=$1; PORT=$2; shift 2; [ "${1:-}" = "--" ] && shift
OUT=$WT_TREE/out/twin-$N; R=$WT_TREE/stores/$N; S=$(cd "$(dirname "$0")" && pwd); mkdir -p "$OUT"
bash "$S/gateway.sh" "$N" "$PORT" > "$OUT/gateway.log" 2>&1 &
G=$!; trap 'kill -TERM $G 2>/dev/null; wait $G 2>/dev/null' EXIT
for _ in $(seq 1 900); do (exec 3<>/dev/tcp/127.0.0.1/"$PORT") 2>/dev/null && break; kill -0 $G 2>/dev/null || { cat "$OUT/gateway.log"; exit 1; }; sleep 1; done
BOX=$OUT/box; mkdir -p "$BOX"; rm -f "$BOX"/*; bash "$S/box.sh" "$BOX" > "$OUT/box.log" 2>&1 & BX=$!
sudo -n docker run --rm --name "eck-wp073-twin-$N" --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -v "$WT_TREE/src:/w:ro" -v "$W/private:/k:ro" -v "$R/definitions.json:/s/definitions.json:ro" -v "$OUT:/out" -w /w --entrypoint node twentycrm/twenty:v2.74.0 \
  eck/corpus/tools/write-effects.mjs --a http://127.0.0.1:3480 --host localhost:3480 --key-file /k/ref-api-key.txt --definitions /s/definitions.json \
  --b "http://127.0.0.1:$PORT" --b-key-file "/k/w-wp073-$N.txt" --b-key-id-file "/k/w-wp073-$N.id" --b-origin "http://127.0.0.1:$PORT" --password-file /k/demo-pw.txt --report /out/report.json --dump /out --box /out/box --whole /out/whole.jsonl "$@" < /dev/null
X=$?; touch "$BOX/stop"; wait $BX; kill -TERM $G; wait $G 2>/dev/null; trap - EXIT
"$WT_TREE/target/debug/examples/events" "$R/store" --since "$(cat "$R/since")" --dump "$OUT/events.jsonl" || exit 1
sudo -n docker run --rm --name "eck-wp073-whole-$N" --user "$(id -u):$(id -g)" --memory 2g --cpus 1 -v "$WT_TREE/src:/w:ro" -v "$R/definitions.json:/s/definitions.json:ro" -v "$OUT:/out" -w /w --entrypoint node twentycrm/twenty:v2.74.0 \
  eck/corpus/tools/write-effects-whole.mjs --whole /out/whole.jsonl --events /out/events.jsonl --definitions /s/definitions.json --report /out/whole-report.json < /dev/null
Y=$?; [ $X = 0 ] && [ $Y = 0 ]
