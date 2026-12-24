#!/usr/bin/env bash
# vtest.sh <label> <cargo test args>
W=$HOME/eck-build; L=$W/logs; N=$1; shift; cd $W/sync-src/eck; rm -f $L/vt-$N.exit
export PATH=$HOME/.cargo/bin:$PATH RUSTUP_TOOLCHAIN=1.97.0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=3 CARGO_PROFILE_DEV_DEBUG=line-tables-only CARGO_TARGET_DIR=$W/sync-target
nice cargo test --no-fail-fast "$@" > $L/vt-$N.log 2>&1; echo $? > $L/vt-$N.exit
