#!/usr/bin/env bash
# checks.sh: what WP-073 changed, built and tested in one go, for one build slot: the two tests of the effects first, then the binaries the
# twins need, then the other targets changed, clippy and the format. Prints one line per part; exits 1 when any failed.
bad=0
part() { local name=$1; shift; "$@"; local x=$?; echo "PART $name: exit $x"; [ $x = 0 ] || bad=1; }
part effects cargo test -p crm-exec --no-fail-fast --test effects --test side_effects -- --nocapture
part binaries cargo build -p crm-gateway --bins
part events cargo build -p crm-exec --example events
part surface bash corpus/round/surface.sh write
part exec cargo test -p crm-exec --no-fail-fast --lib --test write --test exec --test store_calls
part gateway cargo test -p crm-gateway --no-fail-fast --lib --test writes --test identity --test surface
part clippy cargo clippy --workspace --all-targets -- -D warnings
part format cargo fmt --all -- --check
exit $bad
