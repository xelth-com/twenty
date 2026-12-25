#!/usr/bin/env bash
# rest-check.sh <port> <binary> <out name> [--records] [options of rest-twin.mjs]: one job that starts the gateway, runs the REST twin (and
# with --records the record replay) against it and stops it again
PORT=$1; BIN=$2; NAME=$3; shift 3; records=0; [ "${1:-}" != --records ] || { records=1; shift; }
here=$(dirname "$0"); mkdir -p "$WT_TREE/logs"
! (exec 3<>"/dev/tcp/127.0.0.1/$PORT") 2>/dev/null || { echo "port $PORT is taken"; exit 1; }
bash "$here/rest-up.sh" "$PORT" "$BIN" > "$WT_TREE/logs/rest-gateway.log" 2>&1 & G=$!
trap 'kill $G 2>/dev/null; wait $G 2>/dev/null' EXIT
for _ in $(seq 1 150); do (exec 3<>"/dev/tcp/127.0.0.1/$PORT") 2>/dev/null && break; kill -0 $G 2>/dev/null || { echo "the gateway did not start"; tail -3 "$WT_TREE/logs/rest-gateway.log"; exit 1; }; sleep 2; done
bad=0
bash "$here/rest-twin.sh" "$PORT" "$NAME" "$@" || bad=1; echo "step twin $bad"
[ $records = 0 ] || { bash "$here/rest-records.sh" "$PORT"; x=$?; echo "step records $x"; [ $x = 0 ] || bad=1; }
exit $bad
