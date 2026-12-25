#!/usr/bin/env bash
# pages.sh <reference port> [per minute] [tool args]: the paging twin, our gateway on 3600
D=$(dirname "$0"); PORT=$1; M=${2:-1200}; shift 2
exec bash $D/gw.sh pages 3600 bash $D/tool.sh $PORT cursor-pages-twin.mjs --base http://127.0.0.1:$PORT --host localhost:$PORT --key-file /k/ref-api-key.txt --ours http://127.0.0.1:3600 --ours-key-file /p/pages.txt --per-minute $M --report /out/cursor-pages-$PORT.json "$@"
