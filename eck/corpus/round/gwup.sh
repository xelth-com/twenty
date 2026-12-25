#!/usr/bin/env bash
# gwup.sh <name> <port> <binary>: our v2.74.0 gateway over a fresh copy of the import, all five sign-ins and a key (private/w-<name>.txt)
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
W=$ECK_W; L=$ECK_RUN/logs; N=$1; PORT=$2; B=$3; R=$ECK_RUN/stores/writes/$N; umask 077
rm -rf $R; cp -r ${BASE:-$W/stores/wp071-2740} $R; eck_fill $R || exit 1
$B key issue --store $R/store --name "My api key" --role 3e5532cc-55e1-4040-88b7-40980616bd60 > $W/private/w-$N$ECK_TAG.out 2>$L/gwup-$N-key.log || { cat $L/gwup-$N-key.log; exit 1; }
awk "\$1==\"secret\"{printf \"%s\", \$2}" $W/private/w-$N$ECK_TAG.out > $W/private/w-$N$ECK_TAG.txt
for u in jane.austen jony.ive phil.schiler tim scott.forstall; do printf "%s\n" "$(cat $W/private/demo-pw.txt)" | $B user set-password --store $R/store --email $u@apple.dev > /dev/null 2>&1; done
exec env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:$PORT ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=on ECK_CRM_STARTUP=on ECK_CRM_NATIVE_WRITES=on ECK_CRM_PUBLIC_ORIGINS=http://127.0.0.1:$PORT ECK_CRM_NATIVE_STORE=$R/store ECK_CRM_NATIVE_DEFINITIONS=$R/definitions.json $B > $L/gwup-$N.log 2>&1
