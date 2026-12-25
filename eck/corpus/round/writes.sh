#!/usr/bin/env bash
# writes.sh <name> <port> <twin-write args>: the v2.74.0 gateway over a fresh copy of the import, twin-write.mjs against stack-2740 (3480)
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
W=$ECK_W; L=$ECK_RUN/logs; N=$1; PORT=$2; shift 2; R=$ECK_RUN/stores/writes/$N; B=$ECK_RUN/capture/writes/eck-crm-$N; rm -f $L/writes-$N.exit; rm -rf $R
cp -r $W/stores/wp071-2740 $R; eck_fill $R || exit 1; cp $ECK_TARGET/debug/eck-crm $B; umask 077
$B key issue --store $R/store --name "My api key" --role 3e5532cc-55e1-4040-88b7-40980616bd60 > $W/private/w-$N$ECK_TAG.out 2>$L/writes-$N-key.log || { cat $L/writes-$N-key.log; exit 1; }
awk "\$1==\"secret\"{printf \"%s\", \$2}" $W/private/w-$N$ECK_TAG.out > $W/private/w-$N$ECK_TAG.txt
printf "%s\n" "$(cat $W/private/demo-pw.txt)" | $B user set-password --store $R/store --email tim@apple.dev > /dev/null 2>&1; printf "%s\n" "$(cat $W/private/demo-pw.txt)" | $B user set-password --store $R/store --email scott.forstall@apple.dev >/dev/null 2>&1
env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:$PORT ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=on ECK_CRM_STARTUP=on ECK_CRM_NATIVE_WRITES=on ECK_CRM_PUBLIC_ORIGINS=http://127.0.0.1:$PORT ECK_CRM_NATIVE_STORE=$R/store ECK_CRM_NATIVE_DEFINITIONS=$R/definitions.json $B > $L/writes-$N-gateway.log 2>&1 &
G=$!; for i in $(seq 1 60); do (exec 3<>/dev/tcp/127.0.0.1/$PORT) 2>/dev/null && break; sleep 1; done
sudo -n docker run --rm --name eck-writes-$N$ECK_TAG --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=$ECK_REF_CLONE -e ECK_REFERENCE_HOST=$ECK_REF_CLONE_HOST -e ECK_TWIN_HIT_FILE=/hits/hits-${ECK_REF_CLONE##*:} -v $ECK_RUN/capture/writes:/hits -v $ECK_SRC:/w:ro -v $W/private:/k:ro -v $R:/s:ro -v $L:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/twin-write.mjs --a $ECK_REF_CLONE --b http://127.0.0.1:$PORT --host $ECK_REF_CLONE_HOST --b-origin http://127.0.0.1:$PORT --key-file /k/ref-api-key.txt --b-key-file /k/w-$N$ECK_TAG.txt --definitions /s/definitions.json --per-minute ${ECK_PER_MINUTE:-85} --report /out/writes-$N.json "$@" < /dev/null > $L/writes-$N.log 2>&1
X=$?; echo $X > $L/writes-$N.exit; kill -TERM $G; wait $G; exit $X
