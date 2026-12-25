#!/usr/bin/env bash
# ptwin.sh: the permission cases asked of our v2.74.0 gateway, compared with the recordings (perm-twin.mjs)
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
W=$ECK_W; L=$ECK_RUN/logs; cd $ECK_RUN; B=$ECK_RUN/capture/writes/eck-crm-ptwin; cp $ECK_TARGET/debug/eck-crm $B; rm -f $L/pt-*.exit; rm -rf capture/ptwin; mkdir -p capture/ptwin
$ECK_BIN/gwup.sh ptwin $ECK_PORT_PTWIN $B & for i in $(seq 1 300); do (exec 3<>/dev/tcp/127.0.0.1/$ECK_PORT_PTWIN) 2>/dev/null && break; sleep 1; done
D="sudo -n docker run --rm --network host --user $(id -u):$(id -g) --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:$ECK_PORT_PTWIN -e ECK_PERM_LOCAL=1 -e ECK_PERM_HOST=127.0.0.1:$ECK_PORT_PTWIN -e ECK_PERM_GRAPHQL_ONLY=1 -v $ECK_SRC:/w:ro -v $W/private:/k:ro -v $ECK_RUN/capture/ptwin:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0"
for p in core fields relations system system-extra system-many; do $D eck/corpus/tools/permissions-observe.mjs --key-file /k/w-ptwin$ECK_TAG.txt --out /out --ledger /out/ledger.jsonl --part $p ${ECK_PER_MINUTE:+--per-minute $ECK_PER_MINUTE} < /dev/null > $L/pt-$p.log 2>&1; echo $? > $L/pt-$p.exit; done
$D eck/corpus/tools/perm-twin.mjs --ours /out --report /out/twin-per-caller.json < /dev/null > $L/pt-twin.log 2>&1; echo $? > $L/pt-twin.exit
for p in $(eck_pids eck-crm-ptwin); do kill $p; done; wait; echo done
