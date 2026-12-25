#!/usr/bin/env bash
# text-search-golden.sh <container> <texts, one JSON string a line> <out.jsonl>: what Postgres makes of each text (`to_tsvector('simple')`,
# `unaccent`). The container is a throwaway postgres:16 of your own, never one of the reference stacks.
C=$1; { printf 'create extension if not exists unaccent;\ncreate temp table t(n serial, j text);\ncopy t(j) from stdin with (format csv, delimiter E'"'\\\\x01'"', quote E'"'\\\\x02'"');\n'; cat "$2"; printf '\\.\n'
printf "select json_build_object('text', x, 'vector', to_tsvector('simple', x)::text, 'unaccent', unaccent(x))::text from (select n, j::json#>>'{}' as x from t) s order by n;\n"; } | sudo -n docker exec -i "$C" psql -U postgres -At -q -v ON_ERROR_STOP=1 > "$3"
wc -l "$2" "$3"
