#!/usr/bin/env bash
# signin.sh: the sign-in twin, our v2.74.0 gateway against stack-2740 (3480): main, throttle, and late after 16 minutes
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
W=$ECK_W; L=$ECK_RUN/logs; cd $ECK_RUN; B=$ECK_RUN/capture/writes/eck-crm-signin; cp $ECK_TARGET/debug/eck-crm $B; rm -f $L/si-*.exit; rm -rf capture/signin; mkdir -p capture/signin $W/private/si-scratch$ECK_TAG; chmod 700 $W/private/si-scratch$ECK_TAG
$ECK_BIN/gwup.sh signin $ECK_PORT_SIGNIN $B & for i in $(seq 1 300); do (exec 3<>/dev/tcp/127.0.0.1/$ECK_PORT_SIGNIN) 2>/dev/null && break; sleep 1; done
t(){ sudo -n docker run --rm --name eck-si-$1$ECK_TAG --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=$ECK_REF_CLONE -e ECK_REFERENCE_HOST=$ECK_REF_CLONE_HOST -v $ECK_SRC:/w:ro -v $W/private:/k:ro -v $W/private/si-scratch$ECK_TAG:/s -v $ECK_RUN/capture/signin:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/sign-in-twin.mjs --phase $1 --b http://127.0.0.1:$ECK_PORT_SIGNIN --key-file /k/ref-api-key.txt --b-key-file /k/w-signin$ECK_TAG.txt --scratch /s --report /out/$1.json < /dev/null > $L/si-$1.log 2>&1; echo $? > $L/si-$1.exit; }
t main; sleep 960; t late; t throttle
rm -rf $W/private/si-scratch$ECK_TAG; for p in $(eck_pids eck-crm-signin); do kill $p; done; wait; echo done
