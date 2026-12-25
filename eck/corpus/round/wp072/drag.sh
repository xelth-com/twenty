#!/usr/bin/env bash
# drag.sh <clone port>: the stock drag mutation on a clone made for writes and on our gateway, port 3603
D=$(dirname "$0"); P=${1:-3480}
exec bash $D/gw.sh drag 3603 bash $D/tool.sh $P drag-mutation-twin.mjs --base http://127.0.0.1:$P --host localhost:$P --key-file /k/ref-api-key.txt --ours http://127.0.0.1:3603 --ours-key-file /p/drag.txt --per-minute 85 --report /out/drag-mutation.json
