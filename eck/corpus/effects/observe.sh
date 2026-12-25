#!/usr/bin/env bash
# observe.sh <record dir> <write-effects args>: the reference's side of the write effects, on the clone 3480 (WP-073). Runs in a worker's tree (WT_TREE).
W=$HOME/eck-build; OUT=$1; shift; mkdir -p "$OUT"
sudo -n docker run --rm --name eck-wp073-observe --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -v "$WT_TREE/src:/w:ro" -v "$W/private:/k:ro" -v "$W/stores/wp071-2740/definitions.json:/s/definitions.json:ro" -v "$OUT:/out" -w /w --entrypoint node twentycrm/twenty:v2.74.0 \
  eck/corpus/tools/write-effects.mjs --a http://127.0.0.1:3480 --host localhost:3480 --key-file /k/ref-api-key.txt --definitions /s/definitions.json --record /out "$@" < /dev/null
