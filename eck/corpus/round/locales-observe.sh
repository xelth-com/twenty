#!/usr/bin/env bash
# locales-observe.sh <port> <tool arguments...>: locales-observe.mjs against a reference (WP-083); the read clone is 3590. Run through wt.sh runfree.
P=$1; shift; T=$WT_TREE; mkdir -p $T/out/locales
sudo -n docker run --rm --init --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:$P -e ECK_GATEWAY_URL=http://localhost:$P \
  -v $T/src:/w:ro -v $HOME/eck-build/private:/k:ro -v $T/out/locales:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 \
  eck/corpus/tools/${TOOL:-locales-observe.mjs} --key-file /k/ref-api-key.txt --password-file /k/demo-pw.txt --out /out "$@" < /dev/null
