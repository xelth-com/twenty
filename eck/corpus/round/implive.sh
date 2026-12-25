#!/usr/bin/env bash
# implive.sh: a fresh import of the clone 3480, for the live view twin
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
W=$ECK_W; L=$ECK_RUN/logs; ST=$ECK_RUN/stores/live-2740; C=$ECK_SRC/eck; B=$ECK_RUN/capture/crm-import-live; cp $ECK_TARGET/debug/crm-import $B; rm -rf $ST; mkdir -p $ST; rm -f $L/implive-*.exit
r() { local n=$1; shift; $B "$@" --from $ECK_REF_CLONE --key-file $W/private/ref-api-key.txt --to $ST/store --rate ${ECK_IMPORT_RATE:-600} --release v2.74.0 --eck $C > $L/implive-$n.log 2>&1; local x=$?; echo $x > $L/implive-$n.exit; echo "$n $x $(date -u +%T)"; return $x; }
# the records and the state are two imports: the definitions of both must say the same (WP-087)
c() { $B --check-definitions --to $ST/store > $L/implive-check.log 2>&1; local x=$?; echo $x > $L/implive-check.exit; echo "check $x $(date -u +%T)"; return $x; }
r records --viewer-scoped $W/capture/viewer-scope.json && r state --state-only && c && r identity --identity
