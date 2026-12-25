#!/usr/bin/env bash
# the recorded view cases again, and the INDEX series on a copy of its own
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
W=$ECK_W; L=$ECK_RUN/logs; cd $ECK_RUN; B=$ECK_RUN/capture/writes/eck-crm-view2; cp $ECK_RUN/capture/writes/eck-crm-view $B
up(){ $ECK_BIN/gwup.sh $1 $2 $B & for i in $(seq 1 400); do (exec 3<>/dev/tcp/127.0.0.1/$2) 2>/dev/null && return 0; sleep 1; done; return 1; }
run(){ local n=$1 port=$2; shift 2; rm -f $L/vtw-$n.exit; up $n $port; sudo -n docker run --rm --name eck-$n$ECK_TAG --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_PERM_LOCAL=1 -e ECK_PERM_HOST=127.0.0.1:$port -e ECK_REFERENCE=http://127.0.0.1:$port -v $ECK_SRC:/w:ro -v $W/private:/k:ro -v $ECK_RUN/capture/vtw:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 "$@" < /dev/null > $L/vtw-$n.log 2>&1; echo $? > $L/vtw-$n.exit; }
rm -f $L/vtw-rec2.exit $L/vtw-idx.exit
run rec2 $ECK_PORT_VREC2 eck/corpus/tools/view-twin.mjs --key-file /k/w-rec2$ECK_TAG.txt --out /out/rec2 & a=$!
run idx $ECK_PORT_PTWIN eck/corpus/tools/view-index-replay.mjs --series I2 & b=$!
while [ ! -e $L/vtw-rec2.exit ] || [ ! -e $L/vtw-idx.exit ]; do sleep 2; done; pkill -f "${ECK_OURS}eck-crm-view2$"; wait; echo done
