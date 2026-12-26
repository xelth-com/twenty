#!/usr/bin/env bash
# screens.sh ref|ours admin|guest [flags of screen-walk.mjs]: a walk over the screens of the stock frontend, in one headless browser (docs/notes/screens.md).
# Through `wt.sh runfree <tree> <label> bash corpus/round/screens.sh ...`. `ref` is the read clone: nothing is written there (`--guard`).
# `ours` starts the built gateway over a filled copy of the base store and ends it; ECK_SCREENS_NAME is put behind the name of its directory. `screens.sh plan` looks up the records and writes out/screens/plan.json.
set -uo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
SIDE=$1; WHO=${2:-admin}; shift; [ $# -gt 0 ] && shift
declare -A MAIL=([admin]=jane.austen@apple.dev [guest]=phil.schiler@apple.dev [demo]=tim@apple.dev [member]=jony.ive@apple.dev)
: "${ECK_PORT_SCREENS:=3790}" "${ECK_SCREENS_STORE:=$ECK_W/stores/records-2740}"
O=$WT_TREE/out/screens; mkdir -p "$O" "$ECK_RUN/logs" "$ECK_RUN/capture/writes" "$ECK_RUN/stores/writes"; N=eck-screens$ECK_TAG
free=$(free -m | awk '/^Mem:/ {print $7}'); need=${ECK_FREE_MB:-6000}; [ "$free" -ge "$need" ] || { echo "only $free MB available, $need are needed: later"; exit 75; }
# the page loads 1,100 scripts, each through shared memory: with 1 GB some fail (net::ERR_INSUFFICIENT_RESOURCES) and the page stays empty
# no name but this machine's own is found: the page asks an outside service for the pictures of companies
printf '#!/bin/sh\nexec /ms-playwright/chromium_headless_shell-1194/chrome-linux/headless_shell --no-sandbox --disable-gpu --host-resolver-rules="MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1" "$@"\n' > "$O/chrome.sh"; chmod +x "$O/chrome.sh"
g=
if [ "$SIDE" = ours ]; then
  cp "$ECK_TARGET/debug/eck-crm" "$ECK_RUN/capture/writes/eck-crm-view"
  "$ECK_BIN/gwfront.sh" "$ECK_SCREENS_STORE" "$ECK_PORT_SCREENS" "${MAIL[admin]}" "${MAIL[guest]}" "${MAIL[member]}" > "$ECK_RUN/logs/screens-gw.log" 2>&1 & g=$!
  for _ in $(seq 1 600); do curl -s -o /dev/null "http://127.0.0.1:$ECK_PORT_SCREENS/" && break; kill -0 $g 2>/dev/null || { echo "the gateway ended:"; tail -5 "$ECK_RUN/logs/screens-gw.log"; exit 1; }; sleep 1; done
  set -- --base "http://127.0.0.1:$ECK_PORT_SCREENS" --out "/out/ours-$WHO${ECK_SCREENS_NAME:-}" "$@"
elif [ "$SIDE" = plan ]; then set -- --base http://localhost:3590 --out /out --guard --make-plan "$@"
else set -- --base http://localhost:3590 --out "/out/ref-$WHO" --guard "$@"; fi
trap 'sudo -n docker exec "$N" kill -TERM 1 2>/dev/null; [ -z "$g" ] || kill $g; exit 143' TERM INT
sudo -n docker run --rm --init --name "$N" --network host --user "$(id -u):$(id -g)" --memory "${ECK_BROWSER_MEM:-5500m}" --cpus 2 --cpuset-cpus 6,7 --cpu-shares 128 --shm-size "${ECK_BROWSER_SHM:-4g}" --ulimit nofile=65536:65536 \
  -e HOME=/tmp -e CHROME=/out/chrome.sh -e ECK_CONTRACT_VERSION=v2.74.0 -v "$ECK_SRC:/w:ro" -v "$ECK_W/private:/k:ro" -v "$O:/out" -w /w --entrypoint node mcr.microsoft.com/playwright:v1.56.0-noble \
  eck/corpus/tools/screen-walk.mjs --email "${MAIL[$WHO]}" --password-file /k/demo-pw.txt "$@" < /dev/null &
wait $!; X=$?
[ -z "$g" ] || { kill $g; wait $g 2>/dev/null; }
exit $X
