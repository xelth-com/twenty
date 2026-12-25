#!/bin/bash
# navobs.sh: navigation-writes-observe.mjs against the disposable reference 3540 (writes only items it makes); usage: navobs.sh <arguments of the tool>
T=${WT_TREE:?}; O=$T/out/navigation-writes; mkdir -p $O
sudo -n docker run --rm --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3540 -e ECK_PERM_HOST=localhost:3540 -e ECK_PERM_MAX_PER_MINUTE=1500 \
  -v $T/src:/w:ro -v $HOME/eck-build/private:/k:ro -v $O:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/navigation-writes-observe.mjs --key-file /k/ref-api-key.txt --out /out --per-minute 1500 "$@"
