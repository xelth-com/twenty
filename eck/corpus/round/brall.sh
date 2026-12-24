#!/usr/bin/env bash
cd $HOME/eck-build
for n in ${*:-vb gb fb vl}; do S=stores/wp071-2740
case $n in vb) set -- vb 3491 view-browser.mjs;; vl) set -- vl 3491 view-browser.mjs --loop 20;; gb) set -- gb 3492 groupby-browser.mjs;; fb) set -- fb 3489 first-boot.mjs; S=stores/edit/migrated3;; esac
./gwfront.sh $HOME/eck-build/$S $2 > logs/br-gw-$1.log 2>&1 & g=$!
for i in $(seq 1 500); do curl -s -o /dev/null http://127.0.0.1:$2/ && break; sleep 1; done
./br.sh "$@"; kill $g; wait $g; done
