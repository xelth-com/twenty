#!/usr/bin/env bash
# round.sh <commit>: every oracle on one build, three lanes; the live twin starts from stores/live-2740 (implive.sh)
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
W=$ECK_W; L=$ECK_RUN/logs; cd $ECK_SRC/eck; export PATH=$HOME/.cargo/bin:$PATH RUSTUP_TOOLCHAIN=1.97.0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=3 CARGO_PROFILE_DEV_DEBUG=line-tables-only CARGO_TARGET_DIR=$ECK_TARGET; nice cargo build --workspace --bins > $L/round-build.log 2>&1 || exit 1
cd $ECK_RUN; rm -f $L/round.exit $L/screens.exit $L/fr-*.exit; echo "$1 $(sha256sum $ECK_TARGET/debug/eck-crm | cut -d" " -f1) $(cd $ECK_SRC/eck; find crates compat Cargo.toml Cargo.lock -type f | LC_ALL=C sort | xargs sha256sum | sha256sum | cut -d" " -f1)" > $L/final-binary.txt; touch $L/round.start
cp $ECK_TARGET/debug/eck-crm capture/writes/eck-crm-view
$ECK_BIN/implive.sh > $L/implive.log 2>&1
[ "$(cat $L/implive-identity.exit)" = 0 ] || { echo "no fresh import" > $L/round.exit; exit 1; }
(BASE=$ECK_RUN/stores/live-2740 $ECK_BIN/vlive2.sh; $ECK_BIN/writes.sh main $ECK_PORT_WRITES --sets many,seeded --objects person,company,task,note; $ECK_BIN/writes.sh recorded $ECK_PORT_WRITES --sets recorded; $ECK_BIN/signin.sh; echo 0 > $L/fr-a.exit) &
($ECK_BIN/laneB.sh; $ECK_BIN/replay.sh; echo 0 > $L/fr-b.exit) &
($ECK_BIN/ptwin.sh; $ECK_BIN/vrec2.sh; $ECK_BIN/evidence.sh; $ECK_BIN/brall.sh; $ECK_BIN/screens.sh round > $L/screens.log 2>&1; $ECK_BIN/net.sh; echo 0 > $L/fr-c.exit) &
wait; echo 0 > $L/round.exit
