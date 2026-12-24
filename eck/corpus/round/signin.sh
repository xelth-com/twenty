#!/usr/bin/env bash
# signin.sh: the sign-in twin, our v2.74.0 gateway against stack-2740 (3480): main, throttle, and late after 16 minutes
W=$HOME/eck-build; L=$W/logs; cd $W; B=$W/capture/writes/eck-crm-signin; cp sync-target/debug/eck-crm $B; rm -f $L/si-*.exit; rm -rf capture/signin; mkdir -p capture/signin private/si-scratch; chmod 700 private/si-scratch
./gwup.sh signin 3488 $B & for i in $(seq 1 300); do (exec 3<>/dev/tcp/127.0.0.1/3488) 2>/dev/null && break; sleep 1; done
t(){ sudo -n docker run --rm --name eck-si-$1 --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3480 -e ECK_REFERENCE_HOST=localhost:3480 -v $W/sync-src:/w:ro -v $W/private:/k:ro -v $W/private/si-scratch:/s -v $W/capture/signin:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/sign-in-twin.mjs --phase $1 --b http://127.0.0.1:3488 --key-file /k/ref-api-key.txt --b-key-file /k/w-signin.txt --scratch /s --report /out/$1.json < /dev/null > $L/si-$1.log 2>&1; echo $? > $L/si-$1.exit; }
t main; sleep 960; t late; t throttle
rm -rf private/si-scratch; for p in $(pgrep -x eck-crm-signin); do kill $p; done; wait; echo done
