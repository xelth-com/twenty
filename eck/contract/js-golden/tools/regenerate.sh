#!/bin/sh
# Regenerates the golden rows of the bundles that need nothing but upstream's code, inside upstream's own image (its node, its libraries).
#   docker run --rm --network none --user "$(id -u):$(id -g)" -v <dir>:/g --entrypoint sh twentycrm/twenty:<release> /g/eck/contract/js-golden/tools/regenerate.sh
# <dir> holds `packages/twenty-{server,shared}/src` of the release and `eck/{contract/js-golden,docs/enterprise-files.txt}`.
# Writes <dir>/out/*.json and <dir>/logs; `compare-golden.py <old dir> <new dir>` tells what a release changed.
G=/g; J=$G/eck/contract/js-golden; OUT=$G/out
rm -rf $OUT; mkdir -p $OUT $G/logs; cp $J/*.json $OUT/
export UPSTREAM=$G NODE_MODULES=/app/node_modules PIN_MODULES=/app/node_modules GOLDEN_DIR=$OUT
one() { timeout 200 node $1.js > $G/logs/$1.log 2>&1; echo "$1 $?"; }
part() { node build_part$1.js > $G/logs/build$1.log 2>&1; echo "build$1 $?"; for f in gen_part$1_*.js; do one ${f%.js} & done; wait; }
cd $J/tools; node build.js > $G/logs/build.log 2>&1; echo "build $?"
( for g in rest shared metadata validators url; do one gen_$g & done; wait; part 2 & part 3 & part 4 & wait ) &
( cd $J/tail-tools; export UPSTREAM_CJS=/tmp/rich_text.cjs EXTRA_ALIAS='{"date-fns":"/app/node_modules/date-fns"}'
  BUNDLE_ENTRY=bundle_rich_text.ts node build.js > $G/logs/build_rich_text.log 2>&1; echo "build_rich_text $?"; one gen_rich_text_field ) &
wait
# gen_dates also needs <dir>/eck/crates/crm-port/data/tail_tz.json
tail_one() {
  export UPSTREAM_CJS=/tmp/$1.cjs EXTRA_ALIAS="{\"date-fns\":\"/app/node_modules/date-fns\"$3}"
  BUNDLE_ENTRY=$1.ts node build.js > $G/logs/$1.log 2>&1 && one $2 || echo "$1 failed"
}
cd $J/tail-tools
C=src/engine/api BASE=$J/tail-tools/stub_q051_base.ts
tail_one bundle_q051 gen_rest_envelope ",\"@nestjs/common\":\"/app/node_modules/@nestjs/common\",\"$C/rest/core/handlers/rest-api-base.handler\":\"$BASE\",\"$C/common/common-query-runners/common-find-many-query-runner.service\":\"$BASE\",\"$C/rest/utils/workspace-query-runner-rest-api-exception-handler.util\":\"$BASE\"" &
tail_one bundle gen_dates & tail_one bundle_q046 gen_args_assertions & tail_one bundle_q053 gen_metadata_filter & tail_one bundle_q055 gen_view_filter &
wait
