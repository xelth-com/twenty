#!/usr/bin/env bash
# refusals.sh: six stores crm-migrate must refuse on this hop, each with nothing left behind
W=$HOME/eck-build; L=$W/logs; E=$W/stores/edit; P=$W/stores/proof; D=$W/tools-edit; O=$L/refusals.txt; cd $W; : > $O
export PATH=$HOME/.cargo/bin:$PATH RUSTUP_TOOLCHAIN=1.97.0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=3 CARGO_PROFILE_DEV_DEBUG=line-tables-only CARGO_TARGET_DIR=$W/sync-target
(cd sync-src/eck && nice cargo build -p crm-migrate --example store_edit) > $L/refusals-build.log 2>&1 || { echo "build failed"; exit 1; }
X=$W/sync-target/debug/examples/store_edit; G0=$W/eck-target/debug/eck-crm
probe(){ # <store> <case>: a native view write through the v2.59.3 gateway
  local R=$E/$1; env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:3498 ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=on ECK_CRM_NATIVE_WRITES=on ECK_CRM_PUBLIC_ORIGINS=http://127.0.0.1:3498 ECK_CRM_NATIVE_STORE=$R/store ECK_CRM_NATIVE_DEFINITIONS=$R/definitions.json $G0 > $L/refusals-gw-$1.log 2>&1 &
  local G=$!; for i in $(seq 1 60); do (exec 3<>/dev/tcp/127.0.0.1/3498) 2>/dev/null && break; sleep 1; done
  sudo -n docker run --rm --name eck-refusal --network host --user "$(id -u):$(id -g)" -e ECK_CONTRACT_VERSION=v2.59.3 -v $W/sync-src:/w:ro -v $W/private:/k:ro -v $P/seed:/s:ro -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/refusal-probes.mjs --case $2 --definitions /s/definitions.json --b http://127.0.0.1:3498 --b-host 127.0.0.1:3498 --b-key-file /k/live-key.txt < /dev/null
  kill -TERM $G; wait $G 2>/dev/null; }
run(){ echo "=== $1"; $W/sync-target/debug/crm-migrate --live $E/r-$1 --seed $P/seed --upgraded-seed $E/upgraded --out $E/r-$1-out > $L/refusals-$1.log 2>&1; echo "exit $?"; grep -v "^ *$" $L/refusals-$1.log | tail -3 | cut -c1-600; echo "left behind: $(ls -d $E/r-$1-out* $E/r-$1/.work $E/r-$1/*.migrating 2>/dev/null | wc -l)"; }
V=e0d17000-0000-4000-8000-0000000000f1
{ for n in object list run noseed stale; do rm -rf $E/r-$n $E/r-$n-out*; cp -r $E/live-kept $E/r-$n; done
echo "== the stores"; probe r-object removed-object; probe r-list list-view
$X make-view-list --store $E/r-list $V; $X workflow-run-change --store $E/r-run; $X drop-seed-record --store $E/r-noseed; $X stale-state-mark --store $E/r-stale
for n in object list run noseed stale; do run $n; done; echo REFUSALS-DONE; } >> $O 2>&1
rm -rf $E/r-*
