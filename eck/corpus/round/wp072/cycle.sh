#!/usr/bin/env bash
# cycle.sh <modules of the integration tests>: one build slot for a whole cycle: clippy (which stops the cycle at a compile error), the unit tests,
# the named modules, the store-call net over a copy of the pinned import, the gateway's binary, the format,
# the surface map
W=$HOME/eck-build; T=(); for t in "$@"; do T+=("$t::"); done
cargo clippy --workspace --all-targets -- -D warnings; C=$?
[ $C = 0 ] || cargo check --workspace --lib --bins || exit 1
cargo test --workspace --no-fail-fast --lib; A=$?
[ ${#T[@]} = 0 ] || cargo test --workspace --no-fail-fast --test it -- "${T[@]}" || A=1
rm -rf $WT_TREE/stores/net; mkdir -p $WT_TREE/stores; cp -r $W/stores/wp071-2740 $WT_TREE/stores/net || exit 1
"$WT_TREE/target/debug/crm-import" --fill-definitions --to "$WT_TREE/stores/net/store" > "$WT_TREE/stores/net/fill.log" 2>&1 || { tail -5 "$WT_TREE/stores/net/fill.log"; exit 1; }
ECK_WP067_NET_STORE=$WT_TREE/stores/net cargo test -p crm-exec --test it store_calls:: -- --ignored --nocapture; N=$?
cargo build --workspace --bin eck-crm; B=$?
cargo fmt --all -- --check; F=$?
bash corpus/round/surface.sh; S=$?
echo "cycle: clippy $C, tests $A, net $N, build $B, fmt $F, surface $S"; [ "$C$A$N$B$F$S" = 000000 ]
