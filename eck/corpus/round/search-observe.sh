#!/usr/bin/env bash
# search-observe.sh <args of search-observe.mjs>: the reference's answers to `search`, into $WT_TREE/out/search. Asks the read clone 3590
# (the pinned data, never written to; its request limit is raised); REF_PORT for another one.
W=$HOME/eck-build; O=$WT_TREE/out/search; P=${REF_PORT:-3590}; mkdir -p $O
sudo -n docker run --rm --name eck-search-observe-$$ --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 --cpuset-cpus 6,7 --cpu-shares 128 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:$P -e ECK_REFERENCE_HOST=localhost:$P -v $WT_TREE/src:/w:ro -v $W/private:/k:ro -v $O:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/search-observe.mjs --password-file /k/demo-pw.txt --out /out "$@" < /dev/null
