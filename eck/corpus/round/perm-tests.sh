#!/usr/bin/env bash
export PATH=$HOME/.cargo/bin:$PATH RUSTUP_TOOLCHAIN=1.97.0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=3 CARGO_PROFILE_DEV_DEBUG=line-tables-only CARGO_TARGET_DIR=$HOME/eck-build/sync-target
cd $HOME/eck-build/sync-src/eck; L=$HOME/eck-build/logs; rm -f $L/perm-tests.exit; : > $L/perm-tests.log
nice cargo test --no-fail-fast "$@" >> $L/perm-tests.log 2>&1; echo $? > $L/perm-tests.exit
