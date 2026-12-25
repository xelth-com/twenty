#!/usr/bin/env bash
# chart-data-browser.sh <out dir name> [more flags]: the page of the clone on 3740 in a headless browser, chart-data-browser.mjs. The page has nine minutes, the object made before it as many as its indexes take. Through wt.sh runfree.
set -uo pipefail
O=$WT_TREE/out/$1; N=eck-charts-browser-$$; mkdir -p "$O"
free=$(free -m | awk '/^Mem:/ {print $7}'); need=${ECK_FREE_MB:-6000}; [ "$free" -ge "$need" ] || { echo "only $free MB available, $need are needed: later"; exit 75; }
trap 'sudo -n docker exec "$N" kill -TERM 1; exit 143' TERM INT
timeout 1500 sudo -n docker run --rm --init --name "$N" --network host --user "$(id -u):$(id -g)" --memory 2g --cpus 1 --cpuset-cpus 6,7 --cpu-shares 128 --shm-size 512m --ulimit nofile=65536:65536 \
  -e HOME=/tmp -e CHROME=/chrome.sh -e ECK_SETTLE_FACTOR=4 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3740 -e ECK_REFERENCE_HOST=localhost:3740 -e ECK_GATEWAY_URL=http://localhost:3740 \
  -v "$HOME/eck-build/capture/browser/shell.sh:/chrome.sh:ro" -v "$WT_TREE/src:/w:ro" -v "$HOME/eck-build/private:/k:ro" -v "$O:/out" -w /w --entrypoint node mcr.microsoft.com/playwright:v1.56.0-noble \
  eck/corpus/tools/chart-data-browser.mjs --key-file /k/ref-api-key.txt --password-file /k/demo-pw.txt --out /out "${@:2}" < /dev/null &
wait $!
