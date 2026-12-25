#!/usr/bin/env bash
# br.sh <name> <port> <tool>: a browser run against our gateway on <port>, in a container with chromium
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
W=$ECK_W; L=$ECK_RUN/logs; N=$1; P=$2; T=$3; shift 3; rm -f $L/br-$N.exit
sudo -n docker run --rm --name eck-br-$N$ECK_TAG --network host --user "$(id -u):$(id -g)" --memory 6g --cpus 3 --shm-size 4g --ulimit nofile=65536:65536 -e HOME=/tmp -e CHROME=/out/shell.sh -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_GATEWAY_URL=http://127.0.0.1:$P -v $ECK_SRC:/w:ro -v $W/private:/k:ro -v $ECK_RUN/capture/browser:/out -w /w --entrypoint node mcr.microsoft.com/playwright:v1.56.0-noble eck/corpus/tools/$T --base http://127.0.0.1:$P --out /out/$N --password-file /k/demo-pw.txt "$@" < /dev/null > $L/br-$N.log 2>&1; echo $? > $L/br-$N.exit
