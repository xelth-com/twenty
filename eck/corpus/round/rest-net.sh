#!/usr/bin/env bash
# rest-net.sh: the store-call net (as net.sh) of this tree, over its own copy of the import
R=$WT_TREE/stores/net; mkdir -p "$WT_TREE/stores"; [ ! -d "$R" ] || rm -r "$R"; cp -r "$HOME/eck-build/stores/wp071-2740" "$R"
export ECK_WP067_NET_STORE=$R
exec cargo test -p crm-exec --test store_calls -- --ignored --nocapture
