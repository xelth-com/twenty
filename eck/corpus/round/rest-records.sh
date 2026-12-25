#!/usr/bin/env bash
# rest-records.sh <port>: the record replay (as records.sh) of the gateway rest-up.sh runs on <port>; report in $WT_TREE/out/records
W=$HOME/eck-build; PORT=$1; O=$WT_TREE/out/records; mkdir -p "$O"
exec sudo -n docker run --rm --name eck-records-rest-$$ --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3590 -e ECK_REFERENCE_HOST=localhost:3590 \
  -v "$WT_TREE/src:/w:ro" -v "$W/private:/k:ro" -v "$O:/out" -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/startup-twin.mjs --records --ours "http://127.0.0.1:$PORT" --password-file /k/demo-pw.txt \
  --callers demo,admin,guest,member,impersonate-only --report /out/records-report.json < /dev/null
