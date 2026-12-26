#!/usr/bin/env bash
. "$(dirname "${BASH_SOURCE[0]}")/env.sh"
rm -rf $ECK_RUN/stores/net; cp -r $ECK_W/stores/wp071-2740 $ECK_RUN/stores/net; eck_fill $ECK_RUN/stores/net || exit 1
export ECK_WP067_NET_STORE=$ECK_RUN/stores/net
exec $ECK_BIN/vtest.sh net -p crm-exec --test it store_calls:: -- --ignored --nocapture
