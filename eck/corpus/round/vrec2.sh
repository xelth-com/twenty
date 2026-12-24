#!/usr/bin/env bash
# the recorded view cases again, and the INDEX series on a copy of its own
W=$HOME/eck-build; L=$W/logs; cd $W; B=$W/capture/writes/eck-crm-view2; cp $W/capture/writes/eck-crm-view $B
up(){ ./gwup.sh $1 $2 $B & for i in $(seq 1 400); do (exec 3<>/dev/tcp/127.0.0.1/$2) 2>/dev/null && return 0; sleep 1; done; return 1; }
run(){ local n=$1 port=$2; shift 2; rm -f $L/vtw-$n.exit; up $n $port; sudo -n docker run --rm --name eck-$n --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_PERM_LOCAL=1 -e ECK_PERM_HOST=127.0.0.1:$port -e ECK_REFERENCE=http://127.0.0.1:$port -v $W/sync-src:/w:ro -v $W/private:/k:ro -v $W/capture/vtw:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 "$@" < /dev/null > $L/vtw-$n.log 2>&1; echo $? > $L/vtw-$n.exit; }
rm -f $L/vtw-rec2.exit $L/vtw-idx.exit
run rec2 3484 eck/corpus/tools/view-twin.mjs --key-file /k/w-rec2.txt --out /out/rec2 & a=$!
run idx 3485 eck/corpus/tools/view-index-replay.mjs --series I2 & b=$!
while [ ! -e $L/vtw-rec2.exit ] || [ ! -e $L/vtw-idx.exit ]; do sleep 2; done; pkill -f "eck-crm-view2$"; wait; echo done
