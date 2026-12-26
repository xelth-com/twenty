#!/usr/bin/env bash
# full-check.sh: the tests, clippy, the format, one feature set for every selection (scripts/check-features.sh), one test program a crate
# (scripts/tests-into-it.sh). A log and an exit file each, full-*; exits 1 when one of them failed.
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
L=$ECK_RUN/logs; rm -f $L/full-*.exit
$ECK_BIN/perm-tests.sh --workspace; cp $L/perm-tests.log $L/full-tests.log; cp $L/perm-tests.exit $L/full-tests.exit
export PATH=$HOME/.cargo/bin:$PATH RUSTUP_TOOLCHAIN=1.97.0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=3 CARGO_PROFILE_DEV_DEBUG=line-tables-only CARGO_TARGET_DIR=$ECK_TARGET
cd $ECK_SRC/eck; nice cargo clippy --workspace --all-targets -- -D warnings > $L/full-clippy.log 2>&1; echo $? > $L/full-clippy.exit
cargo fmt --all -- --check > $L/full-fmt.log 2>&1; echo $? > $L/full-fmt.exit
bash scripts/check-features.sh > $L/full-features.log 2>&1; echo $? > $L/full-features.exit
bash scripts/tests-into-it.sh --check > $L/full-layout.log 2>&1; echo $? > $L/full-layout.exit
grep . $L/full-*.exit; [ -z "$(grep -L '^0$' $L/full-*.exit)" ]
