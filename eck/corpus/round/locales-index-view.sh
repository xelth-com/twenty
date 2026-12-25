#!/usr/bin/env bash
# locales-index-view.sh <port> <database container>: a standard INDEX view renamed and renamed back (WP-083), its row in the database read (SELECT) in each state.
D=$2; O=$WT_TREE/out/locales; HERE=$(dirname "$0")
for step in before renamed back; do
  TOOL=locales-index-view.mjs bash $HERE/locales-observe.sh $1 --step $step --object dashboard || exit 1
  id=$(sed -n 's/^ "view": "\([0-9a-f-]*\)",$/\1/p' $O/index-view.json); [ ${#id} = 36 ] || exit 1
  sudo -n docker exec $D psql -U postgres -d default -At -c "BEGIN READ ONLY; SELECT json_build_object('id', id, 'name', name, 'icon', icon, 'isCompact', \"isCompact\", 'key', key, 'overrides', overrides, 'applicationId', \"applicationId\", 'universalIdentifier', \"universalIdentifier\") FROM core.view WHERE id = '$id'; COMMIT" | grep '^{' | tee $O/index-view-$step-row.json
done
