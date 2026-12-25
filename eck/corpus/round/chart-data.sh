#!/usr/bin/env bash
# chart-data.sh <part,part|all> <out dir name>: chart-data-observe.mjs against the clone on 3740; the parts `own`, `language`, `saved` and `gone` write there. The others only read: R=3590 for them. Run through wt.sh runfree.
set -uo pipefail
P=$1; O=$WT_TREE/out/$2; N=eck-charts-$2-$$; R=${R:-3740}; mkdir -p "$O"
# a stopped job takes only the docker client with it, not the container
trap 'sudo -n docker exec "$N" kill -TERM 1; exit 143' TERM INT
sudo -n docker run --rm --init --name "$N" --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 --cpuset-cpus 6,7 --cpu-shares 128 \
  -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:$R -e ECK_REFERENCE_HOST=localhost:$R -e ECK_GATEWAY_URL=http://localhost:$R \
  -v "$WT_TREE/src:/w:ro" -v "$HOME/eck-build/private:/k:ro" -v "$O:/out" -w /w --entrypoint node twentycrm/twenty:v2.74.0 \
  eck/corpus/tools/chart-data-observe.mjs --key-file /k/ref-api-key.txt --part "$P" --out /out "${@:3}" < /dev/null &
wait $!
