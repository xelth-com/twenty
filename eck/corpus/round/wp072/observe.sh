#!/usr/bin/env bash
# observe.sh <port> <tool.mjs> <args>: a read-only node tool of corpus/tools against the reference on <port>; its reports go to the tree's out/
W=$HOME/eck-build; PORT=$1; TOOL=$2; shift 2; mkdir -p $WT_TREE/out
exec sudo -n docker run --rm --name eck-wp072-observe-$$ --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_TWIN_HIT_FILE=/out/hits-$PORT -e ECK_REFERENCE=http://127.0.0.1:$PORT -e ECK_REFERENCE_HOST=localhost:$PORT -v $WT_TREE/src:/w:ro -v $W/private:/k:ro -v $WT_TREE/out:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/$TOOL --base http://127.0.0.1:$PORT --host localhost:$PORT --key-file /k/ref-api-key.txt "$@" < /dev/null
