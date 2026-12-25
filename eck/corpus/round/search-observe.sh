#!/usr/bin/env bash
# search-observe.sh <args of search-observe.mjs>: the reference's answers to `search`, into $WT_TREE/out/search. Asks the read clone 3590
# (its request limit is raised); REF_PORT=3460 for the pinned stack, which other work shares: a short run only, with a low --per-minute.
W=$HOME/eck-build; O=$WT_TREE/out/search; P=${REF_PORT:-3590}; mkdir -p $O
sudo -n docker run --rm --name eck-search-observe-$$ --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:$P -e ECK_REFERENCE_HOST=localhost:$P -v $WT_TREE/src:/w:ro -v $W/private:/k:ro -v $O:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/search-observe.mjs --password-file /k/demo-pw.txt --out /out "$@" < /dev/null
