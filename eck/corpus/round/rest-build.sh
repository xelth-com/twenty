#!/usr/bin/env bash
# rest-build.sh: the gateway, then the tests of the text search port and of the REST routes, in one build slot
cargo build -p crm-gateway --bin eck-crm || exit 1
cargo test -p crm-port text_search; a=$?
big=$WT_TREE/out/ts/big.jsonl
[ ! -f "$big" ] || ECK_TEXT_SEARCH_GOLDEN=$big cargo test -p crm-port the_recorded_vectors -- --nocapture || a=1
cargo test -p crm-gateway rest; b=$?
exit $((a || b))
