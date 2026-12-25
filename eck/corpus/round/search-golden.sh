#!/usr/bin/env bash
# search-golden.sh: the golden data of crates/crm-search from a pinned reference's Postgres (SELECT only; REF_DB names the container, the read clone's by default), into $WT_TREE/out/golden.
O=$WT_TREE/out/golden; mkdir -p $O; set -e
tool() { sudo -n docker run --rm --name eck-search-golden-$$ --user "$(id -u):$(id -g)" --memory 1g --cpus 1 --cpuset-cpus 6,7 --cpu-shares 128 -v $WT_TREE/src:/w:ro -v $O:/out -w /w --entrypoint node twentycrm/twenty:v2.74.0 eck/corpus/tools/search-golden.mjs "$1" /out < /dev/null; }
ask() { sudo -n docker exec -i ${REF_DB:-eck-crm-ref2740r-db-1} psql -U postgres -d default -q -v ON_ERROR_STOP=0 -c 'set default_transaction_read_only = on' -f - < $O/$1.sql > $O/$1.out 2> $O/$1.err; }
tool ask; ask ask; tool pairs; ask pairs; tool assemble; wc -c $O/*
