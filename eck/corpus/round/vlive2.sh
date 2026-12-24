#!/usr/bin/env bash
W=$HOME/eck-build; L=$W/logs; cd $W; B=$W/capture/writes/eck-crm-view3; cp $W/capture/writes/eck-crm-view $B; rm -f $L/vtw-live2.exit
./gwup.sh vlive2 3483 $B & for i in $(seq 1 400); do (exec 3<>/dev/tcp/127.0.0.1/3483) 2>/dev/null && break; sleep 1; done
sudo -n docker run --rm --name eck-live2 --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3480 -e ECK_REFERENCE_HOST=localhost:3480 -v $W/sync-src:/w:ro -v $W/private:/k:ro -v $W/capture/vtw:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/view-live-twin.mjs --key-file /k/ref-api-key.txt --ours-key-file /k/w-vlive2.txt --ours http://127.0.0.1:3483 --out /out/live2 --per-minute 58 < /dev/null > $L/vtw-live2.log 2>&1; echo $? > $L/vtw-live2.exit
pkill -f "eck-crm-view3$"; wait; echo done
