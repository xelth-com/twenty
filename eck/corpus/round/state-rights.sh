#!/usr/bin/env bash
# state-rights.sh <prepare|observe|flags|clean> [options]: who may read which root of the workspace state (corpus/tools/state-rights.mjs), asked of the
# disposable stack on 3540, on which `prepare` makes three roles, three keys, a webhook and an invitation, and `clean` takes them back. Answers go to $WT_TREE/out/state-rights.
set -euo pipefail
W=$HOME/eck-build; T=${WT_TREE:?}; S=$T/stores/state-rights; O=$T/out/state-rights; umask 077
mkdir -p "$S" "$O" "$W/private/wp-100"
exec sudo -n docker run --rm --name "eck-state-rights-$1" --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 --cpuset-cpus 6,7 --cpu-shares 128 \
  -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3540 -e ECK_REFERENCE_HOST=localhost:3540 \
  -v "$T/src:/w:ro" -v "$W/private:/k:ro" -v "$W/private/wp-100:/k/wp-100" -v "$S:/state" -v "$O:/out" -w /w --entrypoint node twentycrm/twenty:v2.74.0 \
  eck/corpus/tools/state-rights.mjs "$@" --private /k --state /state --out /out < /dev/null
