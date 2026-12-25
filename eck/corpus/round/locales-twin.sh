#!/usr/bin/env bash
# locales-twin.sh import|verify|replay|refusals|old [locales] [port]: WP-083. import: the state of the read clone 3590 in every locale over a copy of the pinned import; replay: every state read of the corpus in every locale, the gateway on that store (no reference behind it) beside 3590 (corpus: every recorded request as it was, in English); refusals: refused reads and sign-ins, a key and sessions, with native identity on. Run through wt.sh runfree after a build.
set -uo pipefail
W=$HOME/eck-build; T=$WT_TREE; S=${LOCALES_STORE:-$T/stores/locales}; REF=http://127.0.0.1:3590; P=${3:-3650}; B=$CARGO_TARGET_DIR/debug; mkdir -p $T/stores $T/out/twin
# the engine's own compaction threads overflow the default 2 MiB in a debug build
export RUST_MIN_STACK=16777216
verify() { $B/crm-import --state-only --verify --from $REF --key-file $W/private/ref-api-key.txt --to $S/store --rate 1500 --release v2.74.0 --eck .; }
case ${1:-} in
verify) verify ;;
import)
  rm -rf $S; cp -r $W/stores/wp071-2740 $S
  $B/crm-import --state-only --from $REF --key-file $W/private/ref-api-key.txt --to $S/store --rate 1500 --release v2.74.0 --eck . || exit 1
  verify ;;
replay)
  env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:$P ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_STORE=$S/store ECK_CRM_NATIVE_DEFINITIONS=$S/definitions.json $B/eck-crm > $T/out/twin/gateway.log 2>&1 &
  G=$!; for _ in $(seq 1 100); do (exec 3<>/dev/tcp/127.0.0.1/$P) 2>/dev/null && break; sleep 2; done
  sudo -n docker run --rm --init --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=$REF -e ECK_GATEWAY_URL=http://localhost:3590 \
    -v $T/src:/w:ro -v $W/private:/k:ro -v $T/out/twin:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 \
    eck/corpus/tools/native-state-replay.mjs --key-file /k/ref-api-key.txt --gateway 127.0.0.1:$P --reference 127.0.0.1:3590 --per-minute 1500 --limit-raised --max-diffs 3 $([ "${2:-all}" = corpus ] || echo --locales ${2:-all}) --report /out/replay-${2:-all}.json < /dev/null
  X=$?; kill $G; wait $G 2>/dev/null; exit $X;;
old)
  # a store imported before the locales were: English as it was, every other locale refused by name
  S=$T/stores/locales-old; rm -rf $S; cp -r $W/stores/wp071-2740 $S; LOCALES_STORE=$S exec bash $0 replay ${2:-en,de-DE} $P ;;
refusals)
  N=$T/stores/locales-refusals; rm -rf $N; cp -r $S $N; umask 077
  $B/eck-crm key issue --store $N/store --name "My api key" --role 3e5532cc-55e1-4040-88b7-40980616bd60 > $W/private/w-wp083.out 2> $T/out/twin/key.log; awk '$1=="secret"{printf "%s", $2}' $W/private/w-wp083.out > $W/private/w-wp083.txt
  for u in tim phil.schiler; do printf "%s\n" "$(cat $W/private/demo-pw.txt)" | $B/eck-crm user set-password --store $N/store --email $u@apple.dev > /dev/null 2>&1 || exit 1; done
  env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:$P ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=on ECK_CRM_STARTUP=on ECK_CRM_NATIVE_WRITES=on ECK_CRM_PUBLIC_ORIGINS=http://localhost:3590 ECK_CRM_NATIVE_STORE=$N/store ECK_CRM_NATIVE_DEFINITIONS=$N/definitions.json $B/eck-crm > $T/out/twin/refusals-gateway.log 2>&1 &
  G=$!; for _ in $(seq 1 100); do (exec 3<>/dev/tcp/127.0.0.1/$P) 2>/dev/null && break; sleep 2; done
  sudo -n docker run --rm --init --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=$REF -e ECK_GATEWAY_URL=http://localhost:3590 \
    -v $T/src:/w:ro -v $W/private:/k:ro -v $T/out/twin:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 \
    eck/corpus/tools/locales-refusals-twin.mjs --key-file /k/ref-api-key.txt --ours-key-file /k/w-wp083.txt --password-file /k/demo-pw.txt --ours http://127.0.0.1:$P --reference $REF --report /out/refusals.json $([ "${2:-all}" = all ] || echo --locales $2) < /dev/null
  X=$?; kill $G; wait $G 2>/dev/null; rm -f $W/private/w-wp083.out $W/private/w-wp083.txt; exit $X;;
*) echo "usage: locales-twin.sh import|verify|replay|refusals|old [locales] [port]"; exit 2;;
esac
