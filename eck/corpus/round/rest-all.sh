#!/usr/bin/env bash
# rest-all.sh: everything WP-081 has to pass that needs a build, in one build slot; a line `step <name> <exit>` for each
bad=0; step() { local name=$1; shift; "$@"; local x=$?; echo "step $name $x"; [ $x = 0 ] || bad=1; }
cargo build -p crm-gateway --bin eck-crm || exit 1
cp "$CARGO_TARGET_DIR/debug/eck-crm" "$WT_TREE/out/eck-crm-rest"
step fmt cargo fmt --all -- --check
step tests cargo test -p crm-port -p crm-exec -p crm-gateway --no-fail-fast
big=$WT_TREE/out/ts/big.jsonl
[ ! -f "$big" ] || step text-search-golden env ECK_TEXT_SEARCH_GOLDEN="$big" cargo test -p crm-port the_recorded_vectors -- --nocapture
step net bash corpus/round/rest-net.sh
step clippy cargo clippy --workspace --all-targets -- -D warnings
exit $bad
