#!/usr/bin/env bash
# state-rights-twin.sh import | up <port> | ask <port> <report name> [options of state-rights-twin.mjs] | frontend <port>: the twin of state-rights.sh, on the disposable stack on 3540 after its `prepare`.
# import: the settings and the people of 3540 over a copy of the records row-rule.sh imported ($ECK_W/stores/hung). up: this tree's gateway over a copy of that, until its job is stopped,
# with a key of each role the observation made. ask: every question on both. frontend: the start-up of four callers and the state replay as the pinned key, against the same two.
set -uo pipefail
W=$HOME/eck-build; T=${WT_TREE:?}; S=$T/stores/rights-import; R=$T/stores/rights; K=$W/private/wp-100; B=$T/target/debug; umask 077
case ${1:-} in
import)
  [ ! -d "$S" ] || rm -r "$S"; cp -r "$W/stores/hung" "$S"
  for what in "--state-only --locales de-DE,fr-FR" --identity; do
    "$B/crm-import" $what --from http://127.0.0.1:3540 --key-file "$W/private/ref-api-key.txt" --to "$S/store" --rate 600 --release v2.74.0 --eck "$T/src/eck" > "$S/import${what%% *}.log" 2>&1 || { echo "import $what failed"; tail -5 "$S/import${what%% *}.log"; exit 1; }
    tail -2 "$S/import${what%% *}.log"
  done ;;
up)
  [ ! -d "$R" ] || rm -r "$R"; cp -r "$S" "$R"
  "$B/crm-import" --fill-definitions --to "$R/store" > "$R/fill.log" 2>&1 || { tail -5 "$R/fill.log"; exit 1; }
  role() { sed -n "/\"roles\"/,/}/s/.*\"$1\": \"\([0-9a-f-]*\)\".*/\1/p" "$T/stores/state-rights/made.json"; }
  for k in key:3e5532cc-55e1-4040-88b7-40980616bd60 "key-none:$(role key-none)" "key-one:$(role key-one)"; do
    "$B/eck-crm" key issue --store "$R/store" --name "Twin ${k%%:*}" --role "${k#*:}" 2> "$R/key.log" | awk '$1=="secret"{printf "%s", $2}' > "$K/ours-${k%%:*}.txt"
    [ -s "$K/ours-${k%%:*}.txt" ] || { echo "no key ${k%%:*}"; tail -3 "$R/key.log"; exit 1; }
  done
  for u in jane.austen jony.ive phil.schiler tim scott.forstall; do "$B/eck-crm" user set-password --store "$R/store" --email "$u@apple.dev" < "$W/private/demo-pw.txt" > /dev/null 2>&1 || { echo "no password for $u"; exit 1; }; done
  exec env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:$2 ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=on ECK_CRM_STARTUP=on ECK_CRM_NATIVE_WRITES=on \
    ECK_CRM_PUBLIC_ORIGINS=http://127.0.0.1:$2 ECK_CRM_NATIVE_STORE="$R/store" ECK_CRM_NATIVE_DEFINITIONS="$R/definitions.json" "$B/eck-crm" ;;
ask)
  P=$2; N=$3; shift 3; mkdir -p "$T/out/rights-twin"
  exec sudo -n docker run --rm --name eck-state-rights-twin --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 --cpuset-cpus 6,7 --cpu-shares 128 \
    -e ECK_CONTRACT_VERSION=v2.74.0 -e ECK_REFERENCE=http://127.0.0.1:3540 -e ECK_REFERENCE_HOST=localhost:3540 -v "$T/src:/w:ro" -v "$W/private:/k:ro" -v "$T/out/rights-twin:/out" -w /w \
    --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/state-rights-twin.mjs --private /k --ours "http://127.0.0.1:$P" --report "/out/$N.json" "$@" < /dev/null ;;
frontend)
  P=$2; mkdir -p "$T/out/rights-twin"
  tool() { sudo -n docker run --rm --name eck-state-rights-twin --network host --user "$(id -u):$(id -g)" --memory 1g --cpus 1 --cpuset-cpus 6,7 --cpu-shares 128 -e ECK_CONTRACT_VERSION=v2.74.0 \
    -e ECK_REFERENCE=http://127.0.0.1:3540 -e ECK_REFERENCE_HOST=localhost:3540 -e ECK_GATEWAY_URL=http://localhost:3540 -v "$T/src:/w:ro" -v "$W/private:/k:ro" -v "$T/out/rights-twin:/out" -w /w \
    --entrypoint node twentycrm/twenty:v2.74.0 "$@" < /dev/null; }
  tool eck/corpus/tools/startup-twin.mjs --ours "http://127.0.0.1:$P" --password-file /k/demo-pw.txt --callers member,guest,impersonate-only,admin --per-minute 600 --report /out/startup.json; a=$?
  tool eck/corpus/tools/native-state-replay.mjs --key-file /k/ref-api-key.txt --b-key-file /k/wp-100/ours-key.txt --gateway "127.0.0.1:$P" --reference 127.0.0.1:3540 --limit-raised --per-minute 600 --startup --report /out/replay.json; b=$?
  echo "start-up twin exit $a, state replay exit $b"; exit $((a | b)) ;;
*) echo "usage: state-rights-twin.sh import | up <port> | ask <port> <name> [options] | frontend <port>"; exit 2 ;;
esac
