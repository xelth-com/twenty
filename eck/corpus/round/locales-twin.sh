#!/usr/bin/env bash
# locales-twin.sh import|verify|replay|migrated|refusals|old [locales] [port]: WP-083, our v2.74.0 state in every locale against a read-only reference (ECK_REF_PINNED).
# import: the state in every locale over a copy of the pinned import; replay: every state read of the corpus in every locale (corpus: every recorded request
# as it was, in English); migrated: replay on a store crm-migrate made of an unedited v2.65.1 store, then the view names on one made of the edited store (it imports);
# refusals: refused reads, sign-ins and event streams, a key and sessions, native identity on; old: a store without locales. LOCALES_STORE: another store.
# In a tree: wt.sh runfree <tree> <label> env ECK_REF_PINNED=http://127.0.0.1:3590 corpus/round/locales-twin.sh <mode>
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
set -uo pipefail
W=$ECK_W; L=$ECK_RUN/stores/locales; S=${LOCALES_STORE:-$L/new}; O=$ECK_RUN/capture/locales; REF=$ECK_REF_PINNED; H=$ECK_REF_PINNED_HOST; P=${3:-$ECK_PORT_REPLAY}; B=$ECK_TARGET/debug
SECRET=w-locales$ECK_TAG; mkdir -p $L $O; cd $ECK_SRC/eck || exit 1
V="sudo -n docker run --rm --init --network host --user $(id -u):$(id -g) --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=$REF -e ECK_GATEWAY_URL=http://$H -v $ECK_SRC:/w:ro -v $W/private:/k:ro -v $O:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0"
up() { for _ in $(seq 1 100); do (exec 3<>/dev/tcp/127.0.0.1/$P) 2>/dev/null && return; sleep 2; done; }
gateway() { env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:$P ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_STORE=$1/store ECK_CRM_NATIVE_DEFINITIONS=$1/definitions.json "${@:3}" $B/eck-crm > $O/$2.log 2>&1 & G=$!; up; }
down() { local x=$?; kill $G; wait $G 2>/dev/null; return $x; }
verify() { $B/crm-import --state-only --verify --from $REF --key-file $W/private/ref-api-key.txt --to $S/store --rate 1500 --release v2.74.0 --eck .; }
case ${1:-} in
verify) verify ;;
import)
  rm -rf $S; cp -r $W/stores/wp071-2740 $S
  $B/crm-import --state-only --from $REF --key-file $W/private/ref-api-key.txt --to $S/store --rate 1500 --release v2.74.0 --eck . || exit 1
  verify ;;
replay)
  gateway $S gateway
  $V eck/corpus/tools/native-state-replay.mjs --key-file /k/ref-api-key.txt --gateway 127.0.0.1:$P --reference ${REF#*://} --per-minute ${ECK_PER_MINUTE:-1500} --limit-raised --max-diffs 3 $([ "${2:-all}" = corpus ] || echo --locales ${2:-all}) --report /out/replay-${LOCALES_NAME:-}${2:-all}.json < /dev/null
  down; exit $? ;;
migrated)
  # copies: crm-migrate opens its three stores in place. The edited store goes with its own upgraded seed, whose state is imported again with its locales
  M=$L/migrated; X=0; Q=${2:-en,de-DE,fr-FR}; rm -rf $M; mkdir -p $M/proof $M/edit
  cp -r $S $M/proof/upgraded; cp -r $W/stores/edit/upgraded $M/edit/upgraded
  $B/crm-import --state-only --from $REF --key-file $W/private/ref-api-key.txt --to $M/edit/upgraded/store --rate 1500 --release v2.74.0 --eck . --locales $(echo $Q | sed 's/^en,//') || exit 1
  for kind in proof edit; do
    cp -r $W/stores/$kind/live $M/$kind/live; cp -r $W/stores/proof/seed $M/$kind/seed
    $B/crm-migrate --live $M/$kind/live --seed $M/$kind/seed --upgraded-seed $M/$kind/upgraded --out $M/$kind/out --report $O/migrate-$kind.json || exit 1
  done
  LOCALES_STORE=$M/proof/out LOCALES_NAME=migrated- bash $ECK_BIN/locales-twin.sh replay $Q $P || X=1
  gateway $M/edit/out names-gateway
  $V eck/corpus/tools/locales-migrated-names.mjs --key-file /k/ref-api-key.txt --gateway http://127.0.0.1:$P --reference $REF --locales $Q < /dev/null
  down || X=1
  rm -rf $M; exit $X ;;
old)
  # a store imported before the locales were: English as it was, every other locale refused by name
  S=$L/old; rm -rf $S; cp -r $W/stores/wp071-2740 $S; eck_fill $S || exit 1; LOCALES_STORE=$S LOCALES_NAME=old- exec bash $ECK_BIN/locales-twin.sh replay ${2:-en,de-DE} $P ;;
refusals)
  N=$L/refusals; rm -rf $N; cp -r $S $N; umask 077
  $B/eck-crm key issue --store $N/store --name "My api key" --role 3e5532cc-55e1-4040-88b7-40980616bd60 > $W/private/$SECRET.out 2> $O/key.log; awk '$1=="secret"{printf "%s", $2}' $W/private/$SECRET.out > $W/private/$SECRET.txt
  for u in tim phil.schiler; do printf "%s\n" "$(cat $W/private/demo-pw.txt)" | $B/eck-crm user set-password --store $N/store --email $u@apple.dev > /dev/null 2>&1 || exit 1; done
  # 35 locales of wrong passwords from one address: the limits of the engine are WP-065's test, not this one's
  gateway $N refusals-gateway ECK_CRM_NATIVE_IDENTITY=on ECK_CRM_STARTUP=on ECK_CRM_NATIVE_WRITES=on ECK_CRM_PUBLIC_ORIGINS=http://$H ECK_CRM_THROTTLE_PER_ACCOUNT=100000 ECK_CRM_THROTTLE_PER_ADDRESS=100000
  $V eck/corpus/tools/locales-refusals-twin.mjs --key-file /k/ref-api-key.txt --ours-key-file /k/$SECRET.txt --password-file /k/demo-pw.txt --ours http://127.0.0.1:$P --reference $REF --report /out/refusals.json $([ "${2:-all}" = all ] || echo --locales $2) ${LOCALES_OWN:+--own-locale $LOCALES_OWN} < /dev/null
  down; X=$?; rm -f $W/private/$SECRET.out $W/private/$SECRET.txt; exit $X ;;
*) echo "usage: locales-twin.sh import|verify|replay|migrated|refusals|old [locales] [port]"; exit 2;;
esac
