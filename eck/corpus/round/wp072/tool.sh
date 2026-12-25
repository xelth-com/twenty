#!/usr/bin/env bash
# tool.sh <reference port> <tool.mjs> <args>: a node tool of corpus/tools in the reference's image: /w sources, /k shared key files, /p this tree's keys, /out reports
W=$HOME/eck-build; PORT=$1; TOOL=$2; shift 2; mkdir -p $WT_TREE/out $WT_TREE/private $WT_TREE/stores
exec sudo -n docker run --rm --name eck-wp072-tool-$$ --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_TWIN_HIT_FILE=/out/hits-$PORT -e ECK_REFERENCE=http://127.0.0.1:$PORT -e ECK_REFERENCE_HOST=localhost:$PORT -e ECK_GATEWAY_URL=http://localhost:$PORT -v $WT_TREE/src:/w:ro -v $W/private:/k:ro -v $WT_TREE/private:/p:ro -v $WT_TREE/stores:/s:ro -v $WT_TREE/out:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/$TOOL "$@" < /dev/null
