#!/usr/bin/env bash
# rest-observe.sh [options of rest-observe.mjs]: what the read clone on 3590 answers under /rest, into $WT_TREE/out/rest (reads and sign-ins only)
W=$HOME/eck-build; O=$WT_TREE/out/rest; mkdir -p "$O"
exec sudo -n docker run --rm --name eck-rest-observe-$$ --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3590 -e ECK_REFERENCE_HOST=localhost:3590 \
  -v "$WT_TREE/src:/w:ro" -v "$W/private:/k:ro" -v "$W/stores/wp071-2740:/d:ro" -v "$O:/out" -w /w --entrypoint node twentycrm/twenty:v2.74.0 \
  eck/corpus/tools/rest-observe.mjs --definitions /d/definitions.json --key-file /k/ref-api-key.txt --password-file /k/demo-pw.txt --out /out "$@" < /dev/null
