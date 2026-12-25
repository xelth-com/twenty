#!/usr/bin/env bash
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
W=$ECK_W; L=$ECK_RUN/logs; cd $ECK_RUN; B=$ECK_RUN/capture/writes/eck-crm-view3; cp $ECK_RUN/capture/writes/eck-crm-view $B; rm -f $L/vtw-live2.exit
$ECK_BIN/gwup.sh vlive2 $ECK_PORT_VLIVE2 $B & for i in $(seq 1 400); do (exec 3<>/dev/tcp/127.0.0.1/$ECK_PORT_VLIVE2) 2>/dev/null && break; sleep 1; done
sudo -n docker run --rm --name eck-live2$ECK_TAG --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=$ECK_REF_CLONE -e ECK_REFERENCE_HOST=$ECK_REF_CLONE_HOST -v $ECK_SRC:/w:ro -v $W/private:/k:ro -v $ECK_RUN/capture/vtw:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/view-live-twin.mjs --key-file /k/ref-api-key.txt --ours-key-file /k/w-vlive2$ECK_TAG.txt --ours http://127.0.0.1:$ECK_PORT_VLIVE2 --out /out/live2 --per-minute ${ECK_PER_MINUTE:-58} < /dev/null > $L/vtw-live2.log 2>&1; echo $? > $L/vtw-live2.exit
pkill -f "${ECK_OURS}eck-crm-view3$"; wait; echo done
