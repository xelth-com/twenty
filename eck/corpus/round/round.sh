#!/usr/bin/env bash
# round.sh <commit>: every oracle on one build, three lanes; the live twin starts from stores/live-2740 (implive.sh)
W=$HOME/eck-build; L=$W/logs; cd $W/sync-src/eck; export PATH=$HOME/.cargo/bin:$PATH RUSTUP_TOOLCHAIN=1.97.0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=3 CARGO_PROFILE_DEV_DEBUG=line-tables-only CARGO_TARGET_DIR=$W/sync-target; nice cargo build --workspace --bins > $L/round-build.log 2>&1 || exit 1
cd $W; rm -f $L/round.exit $L/fr-*.exit; echo "$1 $(sha256sum sync-target/debug/eck-crm | cut -d" " -f1) $(cd sync-src/eck; find crates compat Cargo.toml Cargo.lock -type f | LC_ALL=C sort | xargs sha256sum | sha256sum | cut -d" " -f1)" > $L/final-binary.txt; touch $L/round.start
cp sync-target/debug/eck-crm capture/writes/eck-crm-view
./implive.sh > $L/implive.log 2>&1
[ "$(cat $L/implive-identity.exit)" = 0 ] || { echo "no fresh import" > $L/round.exit; exit 1; }
(BASE=$W/stores/live-2740 ./vlive2.sh; ./writes.sh main 3496 --sets many,seeded --objects person,company,task,note; ./writes.sh recorded 3496 --sets recorded; ./signin.sh; echo 0 > $L/fr-a.exit) &
(./laneB.sh; ./replay.sh; echo 0 > $L/fr-b.exit) &
(./ptwin.sh; ./vrec2.sh; ./evidence.sh; ./brall.sh; ./net.sh; echo 0 > $L/fr-c.exit) &
wait; echo 0 > $L/round.exit
