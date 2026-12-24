#!/usr/bin/env bash
L=$HOME/eck-build/logs; rm -f $L/full-*.exit
$HOME/eck-build/perm-tests.sh --workspace; cp $L/perm-tests.log $L/full-tests.log; cp $L/perm-tests.exit $L/full-tests.exit
export PATH=$HOME/.cargo/bin:$PATH RUSTUP_TOOLCHAIN=1.97.0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=3 CARGO_PROFILE_DEV_DEBUG=line-tables-only CARGO_TARGET_DIR=$HOME/eck-build/sync-target
cd $HOME/eck-build/sync-src/eck; nice cargo clippy --workspace --all-targets -- -D warnings > $L/full-clippy.log 2>&1; echo $? > $L/full-clippy.exit
cargo fmt --all -- --check > $L/full-fmt.log 2>&1; echo $? > $L/full-fmt.exit
