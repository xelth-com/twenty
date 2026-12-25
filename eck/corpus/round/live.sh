#!/usr/bin/env bash
# live.sh <part,part|all> <out dir name> [more flags]: live-observe.mjs against the clone on 3740, which it writes to. Run through wt.sh runfree.
set -uo pipefail
P=$1; O=$WT_TREE/out/$2; N=eck-live-$2-$$; mkdir -p "$O"
# a stopped job takes only the docker client with it, not the container
trap 'sudo -n docker exec "$N" kill -TERM 1; exit 143' TERM INT
sudo -n docker run --rm --init --name "$N" --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 --cpuset-cpus 6,7 --cpu-shares 128 \
  -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3740 -e ECK_REFERENCE_HOST=localhost:3740 -e ECK_GATEWAY_URL=http://localhost:3740 \
  -v "$WT_TREE/src:/w:ro" -v "$HOME/eck-build/private:/k:ro" -v "$O:/out" -w /w --entrypoint node twentycrm/twenty:v2.74.0 \
  eck/corpus/tools/live-observe.mjs --key-file /k/ref-api-key.txt --part "$P" --out /out "${@:3}" < /dev/null &
wait $!
