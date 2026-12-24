#!/usr/bin/env bash
# gwfront.sh <store dir> <port>: our gateway with the v2.74.0 frontend over a copy of the given store
W=$HOME/eck-build; R=$W/stores/writes/front-$2; PORT=$2; B=$W/capture/eck-crm-front-$PORT; cp $W/capture/writes/eck-crm-view $B; rm -rf $R; cp -r $1 $R
printf "%s\n" "$(cat $W/private/demo-pw.txt)" | $B user set-password --store $R/store --email tim@apple.dev > /dev/null 2>&1
F=$(dirname $(find $W/front-2.74.0 -name index.html | head -1))
exec env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:$PORT ECK_CRM_FRONT_DIR=$F ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=on ECK_CRM_STARTUP=on ECK_CRM_NATIVE_WRITES=on ECK_CRM_PUBLIC_ORIGINS=http://127.0.0.1:$PORT ECK_CRM_NATIVE_STORE=$R/store ECK_CRM_NATIVE_DEFINITIONS=$R/definitions.json $B
