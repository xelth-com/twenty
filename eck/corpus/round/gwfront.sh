#!/usr/bin/env bash
# gwfront.sh <store dir> <port> [e-mail ...]: our gateway with the v2.74.0 frontend over a copy of the given store; the demo user and those named can sign in
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
W=$ECK_W; R=$ECK_RUN/stores/writes/front-$2; PORT=$2; B=$ECK_RUN/capture/eck-crm-front-$PORT; cp $ECK_RUN/capture/writes/eck-crm-view $B; rm -rf $R; cp -r $1 $R; eck_fill $R || exit 1
for m in tim@apple.dev "${@:3}"; do printf "%s\n" "$(cat $W/private/demo-pw.txt)" | $B user set-password --store $R/store --email $m > /dev/null 2>&1; done
F=$(dirname $(find $W/front-2.74.0 -name index.html | head -1))
exec env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:$PORT ECK_CRM_FRONT_DIR=$F ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=on ECK_CRM_STARTUP=on ECK_CRM_NATIVE_WRITES=on ECK_CRM_PUBLIC_ORIGINS=http://127.0.0.1:$PORT ECK_CRM_NATIVE_STORE=$R/store ECK_CRM_NATIVE_DEFINITIONS=$R/definitions.json $B
