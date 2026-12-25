#!/usr/bin/env bash
# vtest.sh <label> <cargo test args>
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
W=$ECK_W; L=$ECK_RUN/logs; N=$1; shift; cd $ECK_SRC/eck; rm -f $L/vt-$N.exit
export PATH=$HOME/.cargo/bin:$PATH RUSTUP_TOOLCHAIN=1.97.0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=3 CARGO_PROFILE_DEV_DEBUG=line-tables-only CARGO_TARGET_DIR=$ECK_TARGET
nice cargo test --no-fail-fast "$@" > $L/vt-$N.log 2>&1; echo $? > $L/vt-$N.exit
