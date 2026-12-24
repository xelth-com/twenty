#!/usr/bin/env bash
# native-state-replay.mjs: the gateway over a copy of the imported store against the pinned stack 3460
W=$HOME/eck-build; L=$W/logs; R=$W/stores/replay-2740; rm -f $L/replay.exit
while systemctl --user is-active --quiet eck-state; do sleep 15; done
[ "$(cat $L/import-identity.exit)" = 0 ] || { echo "no identity"; exit 1; }
while systemctl --user is-active --quiet eck-verify; do sleep 15; done
rm -rf $R; cp -r $W/stores/wp071-2740 $R; cp $W/sync-target/debug/eck-crm $W/capture/eck-crm
env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:3494 ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_STORE=$R/store ECK_CRM_NATIVE_DEFINITIONS=$R/definitions.json $W/capture/eck-crm > $L/replay-gateway.log 2>&1 &
G=$!; for i in $(seq 1 200); do (exec 3<>/dev/tcp/127.0.0.1/3494) 2>/dev/null && break; sleep 2; done
sudo -n docker run --rm --name eck-replay --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3460 -e ECK_REFERENCE_HOST=localhost:3460 -e ECK_GATEWAY_URL=http://localhost:3460 \
  -v $W/sync-src:/w:ro -v $W/private:/k:ro -v $W/logs:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/native-state-replay.mjs --key-file /k/ref-api-key.txt --gateway 127.0.0.1:3494 --reference 127.0.0.1:3460 --per-minute 30 --startup --time --report /out/replay-report.json < /dev/null > $L/replay.log 2>&1
echo $? > $L/replay.exit; kill $G
