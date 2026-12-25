#!/usr/bin/env bash
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
W=$ECK_W; L=$ECK_RUN/logs; R=$ECK_RUN/stores/records-2740; rm -f $L/records.exit
rm -rf $R; cp -r $W/stores/wp071-2740 $R; eck_fill $R || exit 1; cp $ECK_TARGET/debug/eck-crm $ECK_RUN/capture/eck-crm-records
PW=$(grep -oP "DEMO_PASSWORD = (process\.env\.\w+ \?\? )?.\K[^\x27\"]+" $ECK_SRC/eck/corpus/tools/lib.mjs | head -1); umask 077; printf "%s" "$PW" > $W/private/demo-pw.txt
printf "%s\n" "$PW" | $ECK_RUN/capture/eck-crm-records user set-password --store $R/store --email scott.forstall@apple.dev > /dev/null 2>&1
env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:$ECK_PORT_RECORDS ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=on ECK_CRM_STARTUP=on ECK_CRM_NATIVE_WRITES=on ECK_CRM_PUBLIC_ORIGINS=http://127.0.0.1:$ECK_PORT_RECORDS ECK_CRM_NATIVE_STORE=$R/store ECK_CRM_NATIVE_DEFINITIONS=$R/definitions.json "$@" $ECK_RUN/capture/eck-crm-records > $L/records-gateway.log 2>&1 &
G=$!; for i in $(seq 1 60); do (exec 3<>/dev/tcp/127.0.0.1/$ECK_PORT_RECORDS) 2>/dev/null && break; sleep 2; done
sudo -n docker run --rm --name eck-records$ECK_TAG --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=$ECK_REF_PINNED -e ECK_REFERENCE_HOST=$ECK_REF_PINNED_HOST -v $ECK_SRC:/w:ro -v $W/private:/k:ro -v $L:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/startup-twin.mjs --records --ours http://127.0.0.1:$ECK_PORT_RECORDS --password-file /k/demo-pw.txt --callers demo,admin,guest,member,impersonate-only --report /out/records-report.json < /dev/null > $L/records.log 2>&1
echo $? > $L/records.exit; kill $G
