#!/usr/bin/env bash
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
export PATH=$HOME/.cargo/bin:$PATH RUSTUP_TOOLCHAIN=1.97.0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=3 CARGO_PROFILE_DEV_DEBUG=line-tables-only CARGO_TARGET_DIR=$ECK_TARGET
cd $ECK_SRC/eck; L=$ECK_RUN/logs; rm -f $L/perm-tests.exit; : > $L/perm-tests.log
nice cargo test --no-fail-fast "$@" >> $L/perm-tests.log 2>&1; echo $? > $L/perm-tests.exit
