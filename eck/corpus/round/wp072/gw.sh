#!/usr/bin/env bash
# gw.sh <name> <port> <command...>: our gateway (the tree's own build) over a fresh copy of the pinned import, for as long as the command runs.
# The key is $WT_TREE/private/<name>.txt; the demo accounts sign in with the demo password.
W=$HOME/eck-build; N=$1; PORT=$2; shift 2; R=$WT_TREE/stores/$N; K=$WT_TREE/private; umask 077; mkdir -p $WT_TREE/stores $K $WT_TREE/out $WT_TREE/logs
rm -rf "$R"; cp -r $W/stores/wp071-2740 "$R"
"$WT_TREE/target/debug/crm-import" --fill-definitions --to "$R/store" > "$R/fill.log" 2>&1 || { tail -5 "$R/fill.log"; exit 1; }
B=$WT_TREE/eck-crm-$N; cp $WT_TREE/target/debug/eck-crm $B
$B key issue --store $R/store --name "My api key" --role 3e5532cc-55e1-4040-88b7-40980616bd60 > $K/$N.out 2>$WT_TREE/logs/gw-$N-key.log || { cat $WT_TREE/logs/gw-$N-key.log; exit 1; }
awk '$1=="secret"{printf "%s", $2}' $K/$N.out > $K/$N.txt
for u in jane.austen jony.ive phil.schiler tim scott.forstall; do printf "%s\n" "$(cat $W/private/demo-pw.txt)" | $B user set-password --store $R/store --email $u@apple.dev > /dev/null 2>&1; done
env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:$PORT ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=on ECK_CRM_STARTUP=on ECK_CRM_NATIVE_WRITES=on ECK_CRM_PUBLIC_ORIGINS=http://127.0.0.1:$PORT ECK_CRM_NATIVE_STORE=$R/store ECK_CRM_NATIVE_DEFINITIONS=$R/definitions.json $B > $WT_TREE/logs/gw-$N.log 2>&1 &
G=$!; for i in $(seq 1 90); do (exec 3<>/dev/tcp/127.0.0.1/$PORT) 2>/dev/null && break; sleep 1; done
"$@"; X=$?; kill -TERM $G; wait $G; rm -f $K/$N.out; exit $X
