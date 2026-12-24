#!/usr/bin/env bash
rm -rf $HOME/eck-build/stores/net; cp -r $HOME/eck-build/stores/wp071-2740 $HOME/eck-build/stores/net
export ECK_WP067_NET_STORE=$HOME/eck-build/stores/net
exec ./vtest.sh net -p crm-exec --test store_calls -- --ignored --nocapture
