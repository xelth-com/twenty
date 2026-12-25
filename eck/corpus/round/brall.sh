#!/usr/bin/env bash
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
cd $ECK_RUN
for n in ${*:-vb gb fb vl}; do S=$ECK_W/stores/wp071-2740
case $n in vb) set -- vb $ECK_PORT_BR_VIEW view-browser.mjs;; vl) set -- vl $ECK_PORT_BR_VIEW view-browser.mjs --loop 20;; gb) set -- gb $ECK_PORT_BR_GB groupby-browser.mjs;; po) set -- po $ECK_PORT_BR_GB page-open-loop.mjs;; fb) set -- fb $ECK_PORT_BR_FB first-boot.mjs; S=$ECK_RUN/stores/edit/migrated3;; esac
$ECK_BIN/gwfront.sh $S $2 > logs/br-gw-$1.log 2>&1 & g=$!
for i in $(seq 1 500); do curl -s -o /dev/null http://127.0.0.1:$2/ && break; sleep 1; done
$ECK_BIN/br.sh "$@"; kill $g; wait $g; [ "$(cat logs/br-$1.exit)" = 0 ] || X=1; done; exit ${X:-0}
