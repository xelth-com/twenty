#!/usr/bin/env bash
# implive.sh: a fresh import of the clone 3480, for the live view twin
W=$HOME/eck-build; L=$W/logs; ST=$W/stores/live-2740; C=$W/sync-src/eck; B=$W/capture/crm-import-live; cp $W/sync-target/debug/crm-import $B; rm -rf $ST; mkdir -p $ST; rm -f $L/implive-*.exit
r() { local n=$1; shift; $B "$@" --from http://127.0.0.1:3480 --key-file $W/private/ref-api-key.txt --to $ST/store --rate 60 --release v2.74.0 --eck $C > $L/implive-$n.log 2>&1; local x=$?; echo $x > $L/implive-$n.exit; echo "$n $x $(date -u +%T)"; return $x; }
r records --viewer-scoped $W/capture/viewer-scope.json && r state --state-only && r identity --identity
