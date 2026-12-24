#!/usr/bin/env bash
# ptwin.sh: the permission cases asked of our v2.74.0 gateway, compared with the recordings (perm-twin.mjs)
W=$HOME/eck-build; L=$W/logs; cd $W; B=$W/capture/writes/eck-crm-ptwin; cp sync-target/debug/eck-crm $B; rm -f $L/pt-*.exit; rm -rf capture/ptwin; mkdir -p capture/ptwin
./gwup.sh ptwin 3485 $B & for i in $(seq 1 300); do (exec 3<>/dev/tcp/127.0.0.1/3485) 2>/dev/null && break; sleep 1; done
D="sudo -n docker run --rm --network host --user $(id -u):$(id -g) --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3485 -e ECK_PERM_LOCAL=1 -e ECK_PERM_HOST=127.0.0.1:3485 -e ECK_PERM_GRAPHQL_ONLY=1 -v $W/sync-src:/w:ro -v $W/private:/k:ro -v $W/capture/ptwin:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0"
for p in core fields relations system system-extra system-many; do $D eck/corpus/tools/permissions-observe.mjs --key-file /k/w-ptwin.txt --out /out --ledger /out/ledger.jsonl --part $p < /dev/null > $L/pt-$p.log 2>&1; echo $? > $L/pt-$p.exit; done
$D eck/corpus/tools/perm-twin.mjs --ours /out --report /out/twin-per-caller.json < /dev/null > $L/pt-twin.log 2>&1; echo $? > $L/pt-twin.exit
for p in $(pgrep -x eck-crm-ptwin); do kill $p; done; wait; echo done
