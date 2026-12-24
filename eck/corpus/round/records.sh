#!/usr/bin/env bash
W=$HOME/eck-build; L=$W/logs; R=$W/stores/records-2740; rm -f $L/records.exit
rm -rf $R; cp -r $W/stores/wp071-2740 $R; cp $W/sync-target/debug/eck-crm $W/capture/eck-crm-records
PW=$(grep -oP "DEMO_PASSWORD = (process\.env\.\w+ \?\? )?.\K[^\x27\"]+" $W/sync-src/eck/corpus/tools/lib.mjs | head -1); umask 077; printf "%s" "$PW" > $W/private/demo-pw.txt
printf "%s\n" "$PW" | $W/capture/eck-crm-records user set-password --store $R/store --email scott.forstall@apple.dev > /dev/null 2>&1
env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:3495 ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=on ECK_CRM_STARTUP=on ECK_CRM_NATIVE_WRITES=on ECK_CRM_PUBLIC_ORIGINS=http://127.0.0.1:3495 ECK_CRM_NATIVE_STORE=$R/store ECK_CRM_NATIVE_DEFINITIONS=$R/definitions.json "$@" $W/capture/eck-crm-records > $L/records-gateway.log 2>&1 &
G=$!; for i in $(seq 1 60); do (exec 3<>/dev/tcp/127.0.0.1/3495) 2>/dev/null && break; sleep 2; done
sudo -n docker run --rm --name eck-records --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3460 -e ECK_REFERENCE_HOST=localhost:3460 -v $W/sync-src:/w:ro -v $W/private:/k:ro -v $L:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/startup-twin.mjs --records --ours http://127.0.0.1:3495 --password-file /k/demo-pw.txt --callers demo,admin,guest,member,impersonate-only --report /out/records-report.json < /dev/null > $L/records.log 2>&1
echo $? > $L/records.exit; kill $G
