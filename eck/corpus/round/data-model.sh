#!/usr/bin/env bash
# data-model.sh <part,part|all> <out dir name>: data-model-observe.mjs against the clone on 3560, which it changes. Run through wt.sh runfree.
set -uo pipefail
P=$1; O=$WT_TREE/out/$2; mkdir -p "$O"
# a stopped job takes only the docker client with it, not the container
trap 'sudo -n docker exec "eck-dm-$2" kill -TERM 1; exit 143' TERM INT
sudo -n docker run --rm --init --name "eck-dm-$2" --network host --user "$(id -u):$(id -g)" --memory 2g --cpus 1 --cpuset-cpus 6,7 --cpu-shares 128 \
  -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3560 -e ECK_PERM_HOST=localhost:3560 -e ECK_REFERENCE_HOST=localhost:3560 -e ECK_GATEWAY_URL=http://localhost:3560 \
  -v "$WT_TREE/src:/w:ro" -v "$HOME/eck-build/private:/k:ro" -v "$O:/out" -w /w --entrypoint node twentycrm/twenty:v2.74.0 \
  eck/corpus/tools/data-model-observe.mjs --key-file /k/ref-api-key.txt --part "$P" --out /out "${@:3}" < /dev/null &
wait $!
