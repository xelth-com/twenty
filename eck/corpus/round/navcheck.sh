#!/bin/bash
# navcheck.sh [<test target> ...]: what WP-075 changed, built and tested in one job (cwd eck/): the gateway and the importer for the
# twins, the library tests and the named test targets (default: all it touches), clippy, the format
# --workspace narrowed by target: another -p selection resolves other features and builds the database engine again. PACKAGES keeps one
# that is already built in the tree, BUILD that of the binaries. The surface tables are
# written again into docs/notes/surface.md and copied to out/
C=${PACKAGES:---workspace}
T=${*:-navigation navigation_state roundtrip views_state recorded clauses chains corpus prune release_gate navigation_writes view_writes state migrate native writes identity proxy record routing frontend commands}
step() { echo "== $*"; "$@"; local code=$?; echo "== exit $code $(date -u +%T): $*"; return $code; }
bad=0
step cargo build ${BUILD---workspace} --bin eck-crm --bin crm-import || exit 1
step bash corpus/round/surface.sh write && cp docs/notes/surface.md ${WT_TREE:?}/out/ || bad=1
step cargo test $C --no-fail-fast --lib $(printf -- '--test %s ' $T) -- --nocapture || bad=1
step cargo clippy ${CLIPPY:---workspace} --all-targets -- -D warnings || bad=1
step cargo fmt --all -- --check || bad=1
exit $bad
