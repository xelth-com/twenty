#!/usr/bin/env bash
# row-rule.sh: writes of records under a row rule, ours over an import of the disposable 3540 against 3540 itself (row-rule-twin.mjs); `ask` beside every round, its report is in the manifest
#   row-rule.sh prepare | ask   (ask: ours over a fresh copy of the store `prepare` imported, any number of times; the reference once, its
#   answers change its records and are kept in capture/rowrule/reference.json)
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
W=$ECK_W; L=$ECK_RUN/logs; O=$ECK_RUN/capture/rowrule; cd $ECK_RUN; B=$ECK_RUN/capture/writes/eck-crm-rowrule
t(){ local at=$1 key=$2; shift 2; sudo -n docker run --rm --network host --user $(id -u):$(id -g) -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=$at $LOCAL -v $ECK_SRC:/w:ro -v $W/private:/k:ro -v $O:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/row-rule-twin.mjs "$@" --password-file /k/demo-pw.txt --key-file /k/$key --cases /out/cases.json; }
if [ "$1" = prepare ]; then
rm -rf $O stores/hung $L/rowrule*; mkdir -p $O stores/hung; cp $ECK_TARGET/debug/crm-import $ECK_RUN/capture/crm-import-rowrule
LOCAL="-e ECK_PERM_HOST=$ECK_REF_DISPOSABLE_HOST" t $ECK_REF_DISPOSABLE ref-api-key.txt --prepare > $L/rowrule-prepare.log 2>&1 || exit 1
(echo "set search_path to workspace_1wgvd1injqtife6y4rvfbu3h5;"; grep "^SQL " $L/rowrule-prepare.log | cut -c5-) | sudo -n docker exec -i $ECK_REF_DISPOSABLE_PROJECT-db-1 psql -U postgres -d default > $L/rowrule-sql.log 2>&1
# an import refuses a reference that hides rows from the key. The channels chan2.sh hid are opened by their owners, through the API: only then the
# reference makes the rules of the callers again (a minute). A value that does not change makes nothing, so another one is set first.
c(){ for v in METADATA SHARE_EVERYTHING; do sudo -n docker run --rm --network host -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=$ECK_REF_DISPOSABLE -e ECK_PERM_HOST=$ECK_REF_DISPOSABLE_HOST -e ECK_DISPOSABLE=${ECK_REF_DISPOSABLE##*:} -v $ECK_SRC:/w:ro -v $W/private:/k:ro -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/channel-set.mjs --password-file /k/demo-pw.txt "$@" $v; done; }
(c jony.ive@apple.dev message 20202020-5ffe-4b32-814a-983d5e4911cd; c phil.schiler@apple.dev message 20202020-e2f1-49b5-85d2-5d3a3386990c; c tim@apple.dev message 20202020-e2f1-49b5-85d2-5d3a3386990d
 c jony.ive@apple.dev calendar 20202020-a40f-4faf-bb9f-c6f9945b8204) > $L/rowrule-channels.log 2>&1; sleep 75
i(){ capture/crm-import-rowrule "$@" --from $ECK_REF_DISPOSABLE --key-file $W/private/ref-api-key.txt --to stores/hung/store --rate 85 --release v2.74.0 --eck $ECK_SRC/eck > $L/rowrule-import$1.log 2>&1 || { echo "import $1 failed"; tail -3 $L/rowrule-import$1.log; exit 1; }; }
i --viewer-scoped $W/capture/viewer-scope.json; i --state-only; i --identity; echo prepared; exit 0
fi
[ -f $O/cases.json ] || { echo "no $O/cases.json: run prepare first"; exit 1; }
rm -f $L/rowrule.exit $O/ours.json; cp $ECK_TARGET/debug/eck-crm $B; sha256sum $B | cut -d" " -f1 > $O/binary.sha256
BASE=$ECK_RUN/stores/hung $ECK_BIN/gwup.sh rowrule $ECK_PORT_REPLAY $B & for i in $(seq 1 300); do (exec 3<>/dev/tcp/127.0.0.1/$ECK_PORT_REPLAY) 2>/dev/null && break; sleep 1; done
LOCAL="-e ECK_PERM_LOCAL=1 -e ECK_PERM_HOST=127.0.0.1:$ECK_PORT_REPLAY" t http://127.0.0.1:$ECK_PORT_REPLAY w-rowrule$ECK_TAG.txt --ask --out /out/ours.json
[ -f $O/reference.json ] || LOCAL="-e ECK_PERM_HOST=$ECK_REF_DISPOSABLE_HOST" t $ECK_REF_DISPOSABLE ref-api-key.txt --ask --out /out/reference.json
for p in $(eck_pids eck-crm-rowrule); do kill $p; done; wait
sudo -n docker run --rm --network none -v $ECK_SRC:/w:ro -v $O:/out:ro -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/row-rule-twin.mjs --compare /out/ours.json /out/reference.json > $O/report.txt 2>&1; X=$?; echo $X > $L/rowrule.exit; tail -1 $O/report.txt; exit $X
