#!/usr/bin/env bash
# rest-up.sh <port> [binary]: this tree's gateway over a fresh copy of the v2.74.0 import in $WT_TREE/stores/rest, five sign-ins, an Admin key in
# private/w-081-rest.txt. Runs until its job is stopped.
W=$HOME/eck-build; PORT=$1; B=${2:-$WT_TREE/target/debug/eck-crm}; R=$WT_TREE/stores/rest; K=$W/private/w-081-rest; umask 077
mkdir -p "$WT_TREE/stores" "$WT_TREE/logs"; [ ! -d "$R" ] || rm -r "$R"; cp -r "$W/stores/wp071-2740" "$R"
"$WT_TREE/target/debug/crm-import" --fill-definitions --to "$R/store" > "$R/fill.log" 2>&1 || { tail -5 "$R/fill.log"; exit 1; }
"$B" key issue --store "$R/store" --name "My api key" --role 3e5532cc-55e1-4040-88b7-40980616bd60 > "$K.out" 2> "$WT_TREE/logs/rest-key.log" || { tail -3 "$WT_TREE/logs/rest-key.log"; exit 1; }
awk '$1=="secret"{printf "%s", $2}' "$K.out" > "$K.txt"
for u in jane.austen jony.ive phil.schiler tim scott.forstall; do "$B" user set-password --store "$R/store" --email "$u@apple.dev" < "$W/private/demo-pw.txt" > /dev/null 2>&1; done
exec env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:$PORT ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=on ECK_CRM_STARTUP=on ECK_CRM_NATIVE_WRITES=on \
  ECK_CRM_PUBLIC_ORIGINS=http://127.0.0.1:$PORT ECK_CRM_NATIVE_STORE="$R/store" ECK_CRM_NATIVE_DEFINITIONS="$R/definitions.json" "$B"
