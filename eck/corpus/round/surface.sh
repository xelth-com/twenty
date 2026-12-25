#!/usr/bin/env bash
# surface.sh [write]: the surface map of the gateway built in this tree; run by `wt.sh runfree <tree> surface bash corpus/round/surface.sh`
# from src/eck. Asks no reference and starts no gateway. With `write` the tables go into docs/notes/surface.md, else they are compared.
set -euo pipefail
E=$(cd "$(dirname "$0")/../.." && pwd); B=${CARGO_TARGET_DIR:?}/debug/eck-crm; O=${WT_TREE:?}/out; mkdir -p "$O"
"$B" surface > "$O/surface.json"
node_in() { sudo -n docker run --rm --network none --user "$(id -u):$(id -g)" --memory 1g --cpus 1 -v "$(dirname "$E"):/w" -v "$O:/out" -w /w --entrypoint node twentycrm/twenty:v2.74.0 "$@" < /dev/null; }
node_in eck/corpus/tools/capabilities.mjs --check
node_in eck/corpus/tools/surface-map.mjs --surface /out/surface.json --report /out/surface-map.json "--$([ "${1:-}" = write ] && echo write || echo check)"
