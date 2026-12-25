#!/usr/bin/env bash
# search-twin.sh <args of search-twin.mjs>: our gateway of this tree over a fresh copy of the pinned import, on 3620, against the read clone
# 3590 (REF_PORT for another), or with RECORDED=1 against the recordings of eck/contract. BUILD=release for that build.
# Report in $WT_TREE/out/$NAME.json.
# a debug build's `surrealkv-background` thread overflows the usual 2 MiB of stack now and then
export RUST_MIN_STACK=16777216
W=$HOME/eck-build; T=$WT_TREE; R=$T/stores/search; P=${PORT:-3620}; REF=${REF_PORT:-3590}; O=$T/out; NAME=${NAME:-search-twin}; mkdir -p $T/stores $T/logs $O
B=$O/eck-crm-$NAME; cp $T/target/${BUILD:-debug}/eck-crm $B || exit 1
rm -rf $R; cp -r $W/stores/wp071-2740 $R || exit 1
"$WT_TREE/target/debug/crm-import" --fill-definitions --to "$R/store" > "$R/fill.log" 2>&1 || { tail -5 "$R/fill.log"; exit 1; }
for u in jane.austen jony.ive phil.schiler tim scott.forstall; do printf "%s\n" "$(cat $W/private/demo-pw.txt)" | $B user set-password --store $R/store --email $u@apple.dev 2>&1 | grep -q "^password set" || { echo "no password for $u"; exit 1; }; done
env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:$P ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=on ECK_CRM_STARTUP=on ECK_CRM_NATIVE_WRITES=on ECK_CRM_PUBLIC_ORIGINS=http://127.0.0.1:$P ECK_CRM_NATIVE_STORE=$R/store ECK_CRM_NATIVE_DEFINITIONS=$R/definitions.json $B > $T/logs/$NAME-gateway.log 2>&1 &
G=$!; trap 'kill $G 2>/dev/null; rm -f $B' EXIT
for i in $(seq 1 60); do (exec 3<>/dev/tcp/127.0.0.1/$P) 2>/dev/null && break; sleep 2; done
sudo -n docker run --rm --name eck-$NAME-$$ --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 --cpuset-cpus 6,7 --cpu-shares 128 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:$REF -e ECK_REFERENCE_HOST=localhost:$REF -v $T/src:/w:ro -v $W/private:/k:ro -v $O:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/search-twin.mjs --ours http://127.0.0.1:$P --password-file /k/demo-pw.txt --report /out/$NAME.json ${RECORDED:+--recorded eck/contract/v2.74.0/search} "$@" < /dev/null
