#!/bin/bash
# navtwin.sh: the runs of WP-075 in a tree of its own (WT_TREE, see wt.sh), our gateway over copies of a fresh import
#   navtwin.sh import <port> <store> <requests a minute>       the reference at <port> into stores/<store> (records, state, identity)
#   navtwin.sh restate <port> <store> <from> [<requests a minute>]   a copy of the import <from>, its state alone taken again
#   navtwin.sh ours <name> <port> <store> <parts> [<run id>]   the plan of navigation-writes-observe.mjs on our gateway, into out/<name>
#   navtwin.sh live <name> <parts> [<run id>] [<german user>]  the plan on the disposable reference 3540, into out/<name> (only items it makes)
#   navtwin.sh compare <reference dir> <name>                  navigation-twin.mjs, the report into out/<name>.report.json
#   navtwin.sh twin <port> <store>          live, ours and compare, then the part standard on ours against its recording: one job
#   navtwin.sh views <port> <store>         the recorded view cases (view-twin.mjs) and the INDEX series, each over a copy
#   navtwin.sh viewlive <port> <store> [<view set aside>] [<rate>]   the view live twin, ours against the disposable stack
#   (BIN: the gateway to take, default the last build of the tree)
#   navtwin.sh answers <port> <store> [<minutes>]              does every request get an answer: answer-loop.mjs over a copy
#   navtwin.sh replay <port> <store> <reference port>          native-state-replay.mjs, the state reads alone
T=${WT_TREE:?}; W=$HOME/eck-build; C=$T/src/eck; O=$T/out; L=$T/logs; S=$T/stores; mkdir -p $O $L $S; umask 077; set -o pipefail; E=(); NET=host; G=; ID=on; BAD=0
node_() { sudo -n docker run --rm --init --network $NET --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 "${E[@]}" -v $T/src:/w:ro -v $W/private:/k:ro -v $O:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 "$@" < /dev/null; }
up() { # <name> <port> <store>
  local r=$S/run-$1 b=$S/eck-crm-$1 k=$W/private/w-wp075-$1; rm -rf $r; cp -r $S/$3 $r; cp ${BIN:-$T/target/debug/eck-crm} $b
  $b key issue --store $r/store --name "My api key" --role 3e5532cc-55e1-4040-88b7-40980616bd60 > $k.out || exit 1
  awk '$1=="secret"{printf "%s", $2}' $k.out > $k.txt
  for u in jane.austen jony.ive phil.schiler tim scott.forstall; do $b user set-password --store $r/store --email $u@apple.dev < $W/private/demo-pw.txt > /dev/null 2>&1; done
  env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:$2 ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=$ID ECK_CRM_STARTUP=$ID ECK_CRM_NATIVE_WRITES=$ID ECK_CRM_PUBLIC_ORIGINS=http://127.0.0.1:$2 ECK_CRM_NATIVE_STORE=$r/store ECK_CRM_NATIVE_DEFINITIONS=$r/definitions.json $b > $L/gw-$1.log 2>&1 &
  G=$!; for i in $(seq 1 400); do (exec 3<>/dev/tcp/127.0.0.1/$2) 2>/dev/null && return 0; kill -0 $G 2>/dev/null || break; sleep 1; done
  echo "the gateway of $1 did not start"; tail -5 $L/gw-$1.log; exit 1
}
down() { kill $G; wait $G 2>/dev/null; echo "the gateway is down"; }
observe() { node_ eck/corpus/tools/navigation-writes-observe.mjs --lists "$@"; }
case "$1" in
import)
  [ ! -e $S/$3 ] || { echo "$S/$3 is there already"; exit 1; }; mkdir $S/$3; cp $T/target/debug/crm-import $S/crm-import
  i() { echo "import $* $(date -u +%T)"; $S/crm-import "$@" --from http://127.0.0.1:$P --key-file $W/private/ref-api-key.txt --to $S/$N/store --rate $R --release v2.74.0 --eck $C > $L/import-$N.log 2>&1 || { tail -5 $L/import-$N.log; exit 1; }; }
  P=$2; N=$3; R=$4; i --viewer-scoped $W/capture/viewer-scope.json; i --state-only; i --identity; echo imported;;
restate)
  [ ! -e $S/$3 ] || { echo "$S/$3 is there already"; exit 1; }; cp -r $4 $S/$3; cp $T/target/debug/crm-import $S/crm-import-$3
  $S/crm-import-$3 --state-only --from http://127.0.0.1:$2 --key-file $W/private/ref-api-key.txt --to $S/$3/store --rate ${5:-85} --release v2.74.0 --eck $C > $L/import-$3.log 2>&1; echo "restate: $?"; tail -5 $L/import-$3.log;;
ours)
  rm -rf $O/$2; mkdir $O/$2; up $2 $3 $4; E=(-e ECK_PERM_LOCAL=1 -e ECK_REFERENCE=http://127.0.0.1:$3 -e ECK_PERM_HOST=127.0.0.1:$3)
  for part in ${5//,/ }; do observe --ours --key-file /k/w-wp075-$2.txt --out /out/$2 --part $part --run ${6:-twin} | tail -20 || { echo "FAILED: the part $part on ours"; BAD=1; }; done; down; exit $BAD;;
live)
  case ,$3, in *,standard,*|*,all,*) echo "not the part standard"; exit 2;; esac
  rm -rf $O/$2; mkdir $O/$2; E=(-e ECK_REFERENCE=http://127.0.0.1:3540 -e ECK_PERM_HOST=localhost:3540 -e ECK_PERM_MAX_PER_MINUTE=1500)
  for part in ${3//,/ }; do observe --key-file /k/ref-api-key.txt --out /out/$2 --part $part --run ${4:-twin} --per-minute 1500 ${5:+--german $5} | tail -20 || { echo "FAILED: the part $part on the reference"; BAD=1; }; done; exit $BAD;;
compare) NET=none; node_ eck/corpus/tools/navigation-twin.mjs --reference $2 --ours /out/$3 --report /out/$3.report.json;;
twin)
  P=gestures,probes,who,identifiers,cascade,more
  bash $0 live twin-reference $P || BAD=1; bash $0 ours twin-ours $2 $3 $P || BAD=1; bash $0 compare /out/twin-reference twin-ours || BAD=1
  bash $0 ours twin-standard $2 $3 standard || BAD=1; bash $0 compare eck/contract/v2.74.0/navigation-writes twin-standard || BAD=1
  echo "navigation twin: $BAD"; exit $BAD;;
views)
  E=(-e ECK_PERM_LOCAL=1 -e ECK_PERM_HOST=127.0.0.1:$2 -e ECK_REFERENCE=http://127.0.0.1:$2)
  up rec $2 $3; node_ eck/corpus/tools/view-twin.mjs --key-file /k/w-wp075-rec.txt --out /out/views-rec; echo "view-twin: $?"; down
  up idx $2 $3; node_ eck/corpus/tools/view-index-replay.mjs --series I2; echo "view-index-replay: $?"; down;;
viewlive)
  up vlive $2 $3; E=(-e ECK_REFERENCE=http://127.0.0.1:3540 -e ECK_REFERENCE_HOST=localhost:3540)
  node_ eck/corpus/tools/view-live-twin.mjs --key-file /k/ref-api-key.txt --ours-key-file /k/w-wp075-vlive.txt --ours http://127.0.0.1:$2 --out /out/views-live --per-minute ${5:-58} ${4:+--aside $4}; echo "view-live-twin: $?"; down;;
replay)
  ID=off; up replay $2 $3; E=(-e ECK_REFERENCE=http://127.0.0.1:$4 -e ECK_REFERENCE_HOST=localhost:$4 -e ECK_GATEWAY_URL=http://localhost:$4)
  node_ eck/corpus/tools/native-state-replay.mjs --key-file /k/ref-api-key.txt --gateway 127.0.0.1:$2 --reference 127.0.0.1:$4 --per-minute 30 --startup --time --report /out/replay-report.json; echo "replay: $?"; down;;
answers)
  up answers $2 $3; E=(-e ECK_PERM_LOCAL=1 -e ECK_REFERENCE=http://127.0.0.1:$2 -e ECK_PERM_HOST=127.0.0.1:$2)
  node_ eck/corpus/tools/answer-loop.mjs --key-file /k/w-wp075-answers.txt --out /out/answer-loop.json --minutes ${4:-20} || BAD=1; down; echo "answers: $BAD"; exit $BAD;;
*) sed -n 2,15p $0; exit 2;;
esac
