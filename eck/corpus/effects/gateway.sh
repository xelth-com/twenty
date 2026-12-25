#!/usr/bin/env bash
# gateway.sh <name> <port>: this tree's gateway over a fresh copy of the import ($WT_TREE/stores/<name>), with a key and the members' sign-ins
W=$HOME/eck-build; N=$1; PORT=$2; R=$WT_TREE/stores/$N; K=$W/private/w-wp073-$N; umask 077
B=$WT_TREE/stores/eck-crm-$N; mkdir -p "$WT_TREE/stores"; cp "$WT_TREE/target/debug/eck-crm" "$B" || exit 1
case "$R" in "$W"/w/*/stores/?*) rm -rf "$R" ;; *) echo "not a store of a worker's tree: $R"; exit 1 ;; esac
cp -r "$W/stores/wp071-2740" "$R"
"$WT_TREE/target/debug/crm-import" --fill-definitions --to "$R/store" > "$R/fill.log" 2>&1 || { tail -5 "$R/fill.log"; exit 1; }
"$B" key issue --store "$R/store" --name "My api key" --role 3e5532cc-55e1-4040-88b7-40980616bd60 > "$K.out" || exit 1
awk '$1=="secret"{printf "%s", $2}' "$K.out" > "$K.txt"; awk '$1=="id"{printf "%s", $2}' "$K.out" > "$K.id"
for u in jane.austen jony.ive phil.schiler tim scott.forstall; do printf "%s\n" "$(cat "$W/private/demo-pw.txt")" | "$B" user set-password --store "$R/store" --email "$u@apple.dev" > /dev/null 2>&1; done
# the last event of the import, read once (minutes): the same for every copy
SINCE=$WT_TREE/stores/since-wp071-2740
[ -s "$SINCE" ] || { "$WT_TREE/target/debug/examples/events" "$R/store" | sed -n 's/.* to \([0-9]*\)).*/\1/p' | head -1 > "$SINCE.part" && [ -s "$SINCE.part" ] && mv "$SINCE.part" "$SINCE"; }
[ -s "$SINCE" ] || { echo "the last event of the import is not known"; exit 1; }
cp "$SINCE" "$R/since"
exec env -u ECK_CRM_UPSTREAM ECK_CRM_LISTEN=127.0.0.1:"$PORT" ECK_CRM_UNSERVED=refuse ECK_CRM_NATIVE_STATE=on ECK_CRM_NATIVE_IDENTITY=on ECK_CRM_STARTUP=on ECK_CRM_NATIVE_WRITES=on ECK_CRM_PUBLIC_ORIGINS=http://127.0.0.1:"$PORT" ECK_CRM_NATIVE_STORE="$R/store" ECK_CRM_NATIVE_DEFINITIONS="$R/definitions.json" "$B"
