#!/usr/bin/env bash
# rest-twin.sh <port> <out name> [options of rest-twin.mjs]: the REST twin of the gateway on <port> and the read clone on 3590
W=$HOME/eck-build; PORT=$1; O=$WT_TREE/out/$2; shift 2; mkdir -p "$O"
exec sudo -n docker run --rm --name eck-rest-twin-$$ --network host --user "$(id -u):$(id -g)" --memory 1500m --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3590 -e ECK_REFERENCE_HOST=localhost:3590 \
  -v "$WT_TREE/src:/w:ro" -v "$W/private:/k:ro" -v "$W/stores/wp071-2740:/d:ro" -v "$O:/out" -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/rest-twin.mjs --definitions /d/definitions.json \
  --ids eck/contract/v2.74.0/rest/ids.json --recorded eck/contract/v2.74.0/rest --key-file /k/ref-api-key.txt --our-key-file /k/w-081-rest.txt --password-file /k/demo-pw.txt --ours "http://127.0.0.1:$PORT" --out /out "$@" < /dev/null
