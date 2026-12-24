#!/usr/bin/env bash
# evidence.sh: with the crm-migrate of the review: the store without edits, the edited store, its verdict, and its state against the reference that was edited and upgraded (3520)
W=$HOME/eck-build; L=$W/logs; E=$W/stores/edit; P=$W/stores/proof; O=$W/capture/evidence; B=$W/sync-target/debug; cd $W; rm -rf $O $L/ev-*; mkdir -p $O
s(){ local n=$1; shift; nice "$@" > $L/ev-$n.log 2>&1; local x=$?; echo $x > $L/ev-$n.exit; echo "$n exit $x $(date -u +%T)"; return $x; }
V="sudo -n docker run --rm --network none --user $(id -u):$(id -g) -v $W/sync-src:/w:ro -v $L:/l:ro -v $O:/o -w /w --entrypoint node twentycrm/twenty:v2.74.0"
rm -rf $P/upgraded $P/migrated $P/m2 $P/u2 $E/migrated3 $E/c-* $E/d-* $E/t-*; cp -r $W/stores/wp071-2740 $P/upgraded
s plain-migrate $B/crm-migrate --live $P/live --seed $P/seed --upgraded-seed $P/upgraded --out $P/migrated --report $O/plain-migrate.json &&
{ cp -r $P/migrated $P/m2; cp -r $P/upgraded $P/u2; s plain-diff $B/crm-storediff --a $P/m2 --b $P/u2 --a-label migrated --b-label imported --out $O/plain-diff.json --summary $O/plain-diff.txt; }
rm -rf $P/m2 $P/u2 $P/migrated
s migrate $B/crm-migrate --live $E/live --seed $P/seed --upgraded-seed $E/upgraded --out $E/migrated3 --report $O/migrate-report.json || exit 1
cp -r $E/migrated3 $E/c-m; cp -r $E/expected $E/c-expected
s final $B/crm-storediff --a $E/c-m --b $E/c-expected --live $E/live-kept --a-label migrated --b-label expected --out $O/final-report.json --summary $O/final-summary.txt
s verdict $V eck/corpus/tools/store-migration-verdict.mjs --control /l/fin-control.json --final /o/final-report.json --out /o/final-verdict.json
rm -rf $E/c-*; cp -r $E/migrated3 $E/t-m; G=$W/capture/eck-crm-ev; cp $W/sync-target/debug/eck-crm $G
env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:3497 ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_STORE=$E/t-m/store ECK_CRM_NATIVE_DEFINITIONS=$E/t-m/definitions.json $G > $L/ev-gateway.log 2>&1 &
K=$!; for i in $(seq 1 300); do (exec 3<>/dev/tcp/127.0.0.1/3497) 2>/dev/null && break; sleep 1; done
s replay sudo -n docker run --rm --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3520 -e ECK_REFERENCE_HOST=localhost:3520 -e ECK_GATEWAY_URL=http://localhost:3520 -v $W/sync-src:/w:ro -v $W/private:/k:ro -v $O:/o -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/native-state-replay.mjs --key-file /k/ref-api-key.txt --gateway 127.0.0.1:3497 --reference 127.0.0.1:3520 --per-minute 58 --report /o/state-replay-2740e.json
cmp -s $O/state-replay-2740e.json $W/sync-src/eck/contract/v2.74.0/store-migration/state-replay-2740e.json; echo $? > $L/ev-replay-same.exit
kill $K; wait; rm -rf $E/t-*; echo 0 > $L/ev-all.exit
