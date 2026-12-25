#!/usr/bin/env bash
# rest-all.sh: what WP-081 has to pass that needs a build, in one build slot; a line `step <name> <exit>` for each. The `-p` selections
# are the ones this tree has built before; a new one would build the database engine again.
bad=0; step() { local name=$1; shift; "$@"; local x=$?; echo "step $name $x"; [ $x = 0 ] || bad=1; }
cargo build -p crm-gateway --bin eck-crm || exit 1
cp "$CARGO_TARGET_DIR/debug/eck-crm" "$WT_TREE/out/eck-crm-rest"
step fmt cargo fmt --all -- --check
step gateway cargo test -p crm-gateway --no-fail-fast
step libs cargo test --workspace --lib --no-fail-fast
step engine-group-by cargo test --workspace --test group_by
step port cargo test -p crm-port --no-fail-fast
big=$WT_TREE/out/ts/big.jsonl
[ ! -f "$big" ] || step text-search-golden env ECK_TEXT_SEARCH_GOLDEN="$big" cargo test -p crm-port the_recorded_vectors -- --nocapture
step clippy cargo clippy --workspace --all-targets -- -D warnings
step net bash corpus/round/rest-net.sh
exit $bad
