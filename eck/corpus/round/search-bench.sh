#!/usr/bin/env bash
# search-bench.sh [debug|release] [runs]: the time of `search` with this tree's build: through the gateway (3622) over a copy of the import, then the
# executor alone over the same import filled up to 50,000 and 250,000 records. Needs the gateway and the example `search_bench` built.
# a debug build's `surrealkv-background` thread overflows the usual 2 MiB of stack now and then
export RUST_MIN_STACK=16777216
W=$HOME/eck-build; T=$WT_TREE; K=${1:-debug}; RUNS=${2:-10}; P=3622; R=$T/stores/bench; O=$T/out; mkdir -p $T/stores $T/logs $O
fresh() { rm -rf $R; cp -r $W/stores/wp071-2740 $R || exit 1; "$WT_TREE/target/debug/crm-import" --fill-definitions --to "$R/store" > "$R/fill.log" 2>&1 || { tail -5 "$R/fill.log"; exit 1; }; }
B=$O/eck-crm-bench; cp $T/target/$K/eck-crm $B || exit 1
fresh; printf "%s\n" "$(cat $W/private/demo-pw.txt)" | $B user set-password --store $R/store --email jane.austen@apple.dev 2>&1 | grep -q "^password set" || exit 1
env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:$P ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=on ECK_CRM_STARTUP=on ECK_CRM_NATIVE_WRITES=on ECK_CRM_PUBLIC_ORIGINS=http://127.0.0.1:$P ECK_CRM_NATIVE_STORE=$R/store ECK_CRM_NATIVE_DEFINITIONS=$R/definitions.json $B > $T/logs/search-bench-gateway.log 2>&1 &
G=$!; trap 'kill $G 2>/dev/null; rm -rf $B $R' EXIT
for i in $(seq 1 60); do (exec 3<>/dev/tcp/127.0.0.1/$P) 2>/dev/null && break; sleep 2; done
echo "== $K, the gateway over the demo store; load $(cut -d' ' -f1-3 /proc/loadavg)"
sudo -n docker run --rm --name eck-search-bench-$$ --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 --cpuset-cpus 6,7 --cpu-shares 128 -e ECK_CONTRACT_VERSION=v2.74.0 -v $T/src:/w:ro -v $W/private:/k:ro -v $O:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/search-bench.mjs --ours http://127.0.0.1:$P --password-file /k/demo-pw.txt --definitions /out/search-definitions.json --runs $RUNS < /dev/null || exit 1
kill $G; wait $G 2>/dev/null
for rows in 0 50000 250000; do
  echo "== $K, the executor over $rows records (0: the demo store as it is); load $(cut -d' ' -f1-3 /proc/loadavg)"
  fresh; $T/target/$K/examples/search_bench $R $O/search-definitions.json $rows $RUNS || exit 1
done
