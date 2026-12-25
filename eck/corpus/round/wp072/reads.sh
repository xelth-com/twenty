#!/usr/bin/env bash
# reads.sh <reference port> [per minute]: one after the other the paging twin, the replay of the callers' record reads and the replay of
# the workspace-state reads, each against our gateway over a fresh copy of the pinned import
D=$(dirname "$0"); P=${1:-3590}; M=${2:-1200}
bash $D/pages.sh $P $M; A=$?
bash $D/gw.sh records 3601 bash $D/tool.sh $P startup-twin.mjs --records --ours http://127.0.0.1:3601 --password-file /k/demo-pw.txt --callers demo,admin,guest,member,impersonate-only --per-minute $M --report /out/records-report.json; B=$?
bash $D/gw.sh replay 3602 bash $D/tool.sh $P native-state-replay.mjs --key-file /k/ref-api-key.txt --b-key-file /p/replay.txt --gateway 127.0.0.1:3602 --reference 127.0.0.1:$P --per-minute 60 --startup --time --report /out/replay-report.json; C=$?
echo "reads: pages $A, records $B, replay $C"; [ "$A$B$C" = 000 ]
