#!/bin/bash
# navobs-standard.sh: the part `standard` of navigation-writes-observe.mjs, with what the database of 3540 holds before, during (`overrides`) and after it (SELECT only)
T=${WT_TREE:?}; O=$T/out/navigation-writes/db; mkdir -p $O
q(){ timeout "${2:-60}" sudo -n docker exec -i eck-crm-ref2740s-db-1 psql -U postgres -d default -At <<< "$1"; }
ALL='set default_transaction_read_only=on; select row_to_json(n) from core."navigationMenuItem" n order by "workspaceId", id'
q "$ALL" > $O/rows-before.jsonl || exit 1
q "set default_transaction_read_only=on; select json_build_object('t', now(), 'rows', coalesce(json_agg(json_build_object('id', id, 'isActive', \"isActive\", 'name', name, 'conditionalAvailability', \"conditionalAvailability\", 'overrides', overrides) order by id), '[]')) from core.\"navigationMenuItem\" where overrides is not null
\\watch i=0.3 c=1000" 420 > $O/overrides-watch.raw & W=$!
bash $T/src/eck/corpus/round/navobs.sh --part standard; R=$?
wait $W
q "$ALL" > $O/rows-after.jsonl
exit $R
