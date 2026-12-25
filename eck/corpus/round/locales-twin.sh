#!/usr/bin/env bash
# locales-twin.sh import|replay [locales] [port]: WP-083. import: the state of the read clone 3590 in every locale over a copy of the pinned import; replay: every state read of the corpus in every locale, the gateway on that store (no reference behind it) beside 3590. Run through wt.sh runfree after a build.
set -uo pipefail
W=$HOME/eck-build; T=$WT_TREE; S=$T/stores/locales; REF=http://127.0.0.1:3590; P=${3:-3650}; B=$CARGO_TARGET_DIR/debug; mkdir -p $T/stores $T/out/twin
case ${1:-} in
import)
  rm -rf $S; cp -r $W/stores/wp071-2740 $S
  $B/crm-import --state-only --from $REF --key-file $W/private/ref-api-key.txt --to $S/store --rate 1500 --release v2.74.0 --eck . || exit 1
  $B/crm-import --state-only --verify --from $REF --key-file $W/private/ref-api-key.txt --to $S/store --rate 1500 --release v2.74.0 --eck . ;;
replay)
  env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:$P ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_STORE=$S/store ECK_CRM_NATIVE_DEFINITIONS=$S/definitions.json $B/eck-crm > $T/out/twin/gateway.log 2>&1 &
  G=$!; for _ in $(seq 1 100); do (exec 3<>/dev/tcp/127.0.0.1/$P) 2>/dev/null && break; sleep 2; done
  sudo -n docker run --rm --init --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=$REF -e ECK_GATEWAY_URL=http://localhost:3590 \
    -v $T/src:/w:ro -v $W/private:/k:ro -v $T/out/twin:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 \
    eck/corpus/tools/native-state-replay.mjs --key-file /k/ref-api-key.txt --gateway 127.0.0.1:$P --reference 127.0.0.1:3590 --per-minute 1500 --limit-raised --max-diffs 3 --locales ${2:-all} --report /out/replay.json < /dev/null
  X=$?; kill $G; exit $X;;
*) echo "usage: locales-twin.sh import|replay [locales] [port]"; exit 2;;
esac
