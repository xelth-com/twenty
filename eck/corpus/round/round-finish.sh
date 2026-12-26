#!/usr/bin/env bash
# round-finish.sh: which cases are served, and the manifest of the round
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
W=$ECK_W; L=$ECK_RUN/logs; cd $ECK_RUN; O=capture/round; rm -rf $O; mkdir -p $O/served
# the baselines of the round before stay with the shared inputs
OLD=/b/capture/old; OLD_MOUNT=; [ "$ECK_RUN" = "$W" ] || { OLD=/old; OLD_MOUNT="-v $W/capture/old:/old:ro"; }
D="sudo -n docker run --rm --network none --user $(id -u):$(id -g) -e ECK_CONTRACT_VERSION=v2.74.0 -v $ECK_SRC:/w:ro -v $ECK_RUN:/b:ro -v $ECK_RUN/$O:/o $OLD_MOUNT -w /w --entrypoint node twentycrm/twenty:v2.74.0"
R=eck/contract/v2.74.0/served
s(){ local k=$1 n=$2 old=$3 new=$4; shift 4; $D eck/corpus/tools/served-cases.mjs --kind $k --old $old --new $new --report /o/served/$n.json "$@" > $O/served/$n.log 2>&1; echo $? > $L/served-$n.exit; echo "$n exit $(cat $L/served-$n.exit)"; }
s group-by group-by eck/contract/v2.59.3/group-by/twin-baseline.json /b/logs/gb-all.json
s views views $OLD/view/view-twin-cases.json /b/capture/vtw/rec2/view-twin-cases.json --reasons $R/views.reasons.json
s records records $OLD/records-report.json /b/logs/records-report.json --reasons $R/records.reasons.json
s writes writes-main $OLD/writes-main.json /b/logs/writes-main.json
s writes writes-recorded $OLD/writes-recorded.json /b/logs/writes-recorded.json
s permissions permissions $OLD/perm /b/capture/ptwin --reasons $R/permissions.reasons.json
V=$(ls -t capture/vtw/live2/view-live-twin.*.json | head -1); cp $V $O/live-twin.json
grep "answered.*equal to the recording\|wrong\|cases" $L/vt-net.log | cut -c1-600 > $O/store-calls.txt
grep -E "^test result|Running|Doc-tests" $L/full-tests.log > $O/tests.txt; echo "clippy exit $(cat $L/full-clippy.exit); fmt exit $(cat $L/full-fmt.exit); features exit $(cat $L/full-features.exit); layout exit $(cat $L/full-layout.exit)" >> $O/tests.txt
$D eck/corpus/tools/round-manifest.mjs --binary /b/logs/final-binary.txt --started /b/logs/round.start --out /o/round.json state=/b/logs/replay-report.json,/b/logs/replay.exit records=/b/logs/records-report.json,/b/logs/records.exit permissions=/b/capture/ptwin/twin-per-caller.json,/b/logs/pt-twin.exit row-rules=/b/capture/rowrule/report.txt,/b/logs/rowrule.exit writes-main=/b/logs/writes-main.json,/b/logs/writes-main.exit writes-recorded=/b/logs/writes-recorded.json,/b/logs/writes-recorded.exit group-by=/b/logs/gb-all.json,/b/logs/gb-all.exit views=/b/capture/vtw/rec2/view-twin.json,/b/logs/vtw-rec2.exit live-views=/b/$V,/b/logs/vtw-live2.exit sign-in-main=/b/capture/signin/main.json,/b/logs/si-main.exit sign-in-late=/b/capture/signin/late.json,/b/logs/si-late.exit sign-in-throttle=/b/capture/signin/throttle.json,/b/logs/si-throttle.exit migration=/b/capture/evidence/final-verdict.json,/b/logs/ev-verdict.exit migration-replay=/b/capture/evidence/state-replay-2740e.json,/b/logs/ev-replay-same.exit first-boot=/b/capture/browser/fb/first-boot.json,/b/logs/br-fb.exit view-browser=/b/capture/browser/vb/view-browser.json,/b/logs/br-vb.exit view-race=/b/capture/browser/vl/view-browser.json,/b/logs/br-vl.exit groupby-browser=/b/capture/browser/gb/groupby-browser.json,/b/logs/br-gb.exit screens=/b/logs/screens-round.json,/b/logs/screens.exit tests=/o/tests.txt,/b/logs/full-tests.exit store-calls=/o/store-calls.txt,/b/logs/vt-net.exit
echo "manifest exit $?"
