#!/usr/bin/env bash
# screens.sh ref|ours admin|guest [flags of screen-walk.mjs]: a walk over the screens of the stock frontend, in one headless browser (docs/notes/screens.md).
# screens.sh round: ours, every route once, as admin and as guest; exit 1 when something is shown that compat/screens-known.toml does not name.
# screens.sh plan: looks up the records and writes out/screens/plan.json.
# Through `wt.sh runfree <tree> <label> bash corpus/round/screens.sh ...`. `ref` and `plan` ask the disposable reference (ECK_SCREENS_REF), never the pinned one:
# the page sends no write (`--guard`), but a page of an application makes the server generate its SDK client and change `core.application`.
# `ours` starts the built gateway over a filled copy of the base store and ends it; ECK_SCREENS_NAME is put behind the name of its directory.
set -uo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
SIDE=$1; WHO=${2:-admin}; shift; [ $# -gt 0 ] && shift
declare -A MAIL=([admin]=jane.austen@apple.dev [guest]=phil.schiler@apple.dev [demo]=tim@apple.dev [member]=jony.ive@apple.dev)
: "${ECK_SCREENS_STORE:=$ECK_W/stores/records-2740}" "${ECK_SCREENS_REF:=http://$ECK_REF_DISPOSABLE_HOST}"
O=${WT_TREE:-$ECK_RUN}/out/screens; mkdir -p "$O" "$ECK_RUN/logs" "$ECK_RUN/capture/writes" "$ECK_RUN/stores/writes"; N=eck-screens$ECK_TAG; IMAGE=mcr.microsoft.com/playwright:v1.56.0-noble
free=$(free -m | awk '/^Mem:/ {print $7}'); need=${ECK_FREE_MB:-6000}; [ "$free" -ge "$need" ] || { echo "only $free MB available, $need are needed: later"; exit 75; }
# the page loads 1,100 scripts, each through shared memory: with 1 GB some fail (net::ERR_INSUFFICIENT_RESOURCES) and the page stays empty
# no name but this machine's own is found: the page asks an outside service for the pictures of companies
printf '#!/bin/sh\nexec /ms-playwright/chromium_headless_shell-1194/chrome-linux/headless_shell --no-sandbox --disable-gpu --host-resolver-rules="MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1" "$@"\n' > "$O/chrome.sh"; chmod +x "$O/chrome.sh"
g=; trap 'sudo -n docker exec "$N" kill -TERM 1 2>/dev/null; [ -z "$g" ] || kill $g; exit 143' TERM INT
gateway() {
  cp "$ECK_TARGET/debug/eck-crm" "$ECK_RUN/capture/writes/eck-crm-view"
  "$ECK_BIN/gwfront.sh" "$ECK_SCREENS_STORE" "$ECK_PORT_SCREENS" "${MAIL[admin]}" "${MAIL[guest]}" "${MAIL[member]}" > "$ECK_RUN/logs/screens-gw.log" 2>&1 & g=$!
  for _ in $(seq 1 600); do curl -s -o /dev/null "http://127.0.0.1:$ECK_PORT_SCREENS/" && return; kill -0 $g 2>/dev/null || { echo "the gateway ended:"; tail -5 "$ECK_RUN/logs/screens-gw.log"; exit 1; }; sleep 1; done
}
walk() { # <who> [flags]
  local who=$1; shift
  sudo -n docker run --rm --init --name "$N" --network host --user "$(id -u):$(id -g)" --memory "${ECK_BROWSER_MEM:-5500m}" --cpus 2 --cpuset-cpus 6,7 --cpu-shares 128 --shm-size "${ECK_BROWSER_SHM:-4g}" --ulimit nofile=65536:65536 \
    -e HOME=/tmp -e CHROME=/out/chrome.sh -e ECK_CONTRACT_VERSION=v2.74.0 -v "$ECK_SRC:/w:ro" -v "$ECK_W/private:/k:ro" -v "$O:/out" -w /w --entrypoint node $IMAGE \
    eck/corpus/tools/screen-walk.mjs --email "${MAIL[$who]}" --password-file /k/demo-pw.txt "$@" < /dev/null & wait $!
}
OURS=http://127.0.0.1:$ECK_PORT_SCREENS X=0
case $SIDE in
  round)
    gateway; for who in admin guest; do walk $who --base "$OURS" --out "/out/round-$who" --round --fresh || X=1; done
    sudo -n docker run --rm --network none --user "$(id -u):$(id -g)" -e ECK_CONTRACT_VERSION=v2.74.0 -v "$ECK_SRC:/w:ro" -v "$O:/out" -w /w --entrypoint node $IMAGE \
      eck/corpus/tools/screens-known.mjs --walk admin=/out/round-admin/walk.jsonl --walk guest=/out/round-guest/walk.jsonl --out /out/screens-round.json || X=1
    cp "$O/screens-round.json" "$ECK_RUN/logs/screens-round.json"; echo $X > "$ECK_RUN/logs/screens.exit" ;;
  ours) gateway; walk $WHO --base "$OURS" --out "/out/ours-$WHO${ECK_SCREENS_NAME:-}" "$@"; X=$? ;;
  plan) walk $WHO --base "$ECK_SCREENS_REF" --out /out --guard --make-plan "$@"; X=$? ;;
  *) walk $WHO --base "$ECK_SCREENS_REF" --out "/out/ref-$WHO" --guard "$@"; X=$? ;;
esac
[ -z "$g" ] || { kill $g; wait $g 2>/dev/null; }
exit $X
