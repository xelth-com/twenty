#!/usr/bin/env bash
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
cd $ECK_RUN; $ECK_BIN/records.sh; $ECK_BIN/gbtwin.sh all --cases all; echo 0 > logs/laneB.exit
