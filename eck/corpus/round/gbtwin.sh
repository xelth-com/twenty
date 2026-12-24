#!/usr/bin/env bash
# gbtwin.sh <name> <args>: the group-by twin, the v2.74.0 gateway over a copy of the import against the pinned stack 3460
W=$HOME/eck-build; L=$W/logs; N=$1; shift; PORT=3493; R=$W/stores/gb-$N; B=$W/capture/eck-crm-gb; rm -f $L/gb-$N.exit; rm -rf $R; cp -r $W/stores/wp071-2740 $R; cp $W/sync-target/debug/eck-crm $B; umask 077
$B key issue --store $R/store --name "My api key" --role 3e5532cc-55e1-4040-88b7-40980616bd60 > $W/private/gb.out 2>$L/gb-key.log; awk "\$1==\"secret\"{printf \"%s\", \$2}" $W/private/gb.out > $W/private/gb.txt
printf "%s\n" "$(cat $W/private/demo-pw.txt)" | $B user set-password --store $R/store --email scott.forstall@apple.dev > /dev/null 2>&1
env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:$PORT ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=on ECK_CRM_STARTUP=on ECK_CRM_NATIVE_WRITES=on ECK_CRM_PUBLIC_ORIGINS=http://127.0.0.1:$PORT ECK_CRM_NATIVE_STORE=$R/store ECK_CRM_NATIVE_DEFINITIONS=$R/definitions.json $B > $L/gb-$N-gateway.log 2>&1 &
G=$!; for i in $(seq 1 60); do (exec 3<>/dev/tcp/127.0.0.1/$PORT) 2>/dev/null && break; sleep 1; done
sudo -n docker run --rm --name eck-gb-$N --network host --user "$(id -u):$(id -g)" --memory 1500m --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3460 -e ECK_REFERENCE_HOST=localhost:3460 -v $W/sync-src:/w:ro -v $W/private:/k:ro -v $L:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/groupby-twin.mjs --key-file /k/ref-api-key.txt --ours-key-file /k/gb.txt --ours http://127.0.0.1:$PORT --reference http://127.0.0.1:3460 --per-minute 85 --min-gap-ms 200 --report /out/gb-$N.json "$@" < /dev/null > $L/gb-$N.log 2>&1
X=$?; echo $X > $L/gb-$N.exit; kill -TERM $G; wait $G; exit $X
