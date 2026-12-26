#!/usr/bin/env bash
# check-features.sh: whichever packages cargo is asked for, it gives every third-party crate the features the whole workspace
# gives it, so no selection compiles the database engine again (docs/notes/build.md). Offline, builds nothing, changes nothing.
# Exit 0 = one feature set, 1 = not, 2 = cargo itself failed. cargo-hakari: $ECK_HAKARI, else on the PATH, else skipped.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
export CARGO_NET_OFFLINE=true
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
bad=0; say() { echo "check-features: $*"; }

hakari=${ECK_HAKARI:-$(command -v cargo-hakari || ls "$HOME/eck-build/tools/bin/cargo-hakari" 2>/dev/null || true)}
if [ -z "$hakari" ]; then
  say "cargo-hakari is not installed: whether crates/workspace-hack is up to date was not looked at"
else
  "$hakari" hakari generate --diff || { bad=1; say "crates/workspace-hack is not up to date (or cargo fetch was never run): cargo hakari generate"; }
  "$hakari" hakari manage-deps --dry-run || { bad=1; say "a crate lacks its line of the feature set: cargo hakari manage-deps, or see docs/notes/build.md"; }
fi

made_for=$(sed -n 's/^platforms = \["\(.*\)"\]$/\1/p' .config/hakari.toml); host=$(rustc -vV | sed -n 's/^host: //p')
[ "$host" = "$made_for" ] || { say "the features themselves were not looked at: the set is made for $made_for, this is $host"; exit $bad; }

# Third-party packages with their features, one a line. The engine comes from vendor/, so only paths under crates/ are ours.
# Two views: everything, and what is compiled for the program alone - build scripts and macros have features of their own.
all=features; target=features,no-build,no-proc-macro
list() {
  cargo tree --locked --offline -e "$2" --prefix none -f '{p}|{f}' "${@:3}" > "$1.raw" 2> "$1.err" || { cat "$1.err" >&2; return 1; }
  grep '|' "$1.raw" | grep -vE '[/\\]crates[/\\][^/\\]*\)' | sed 's/ (\*)$//' | sort -u > "$1"
}
export -f list
for view in all target; do list "$work/ws.$view" "${!view}" --workspace || exit 2; done
members=$(for m in crates/*/Cargo.toml; do basename "$(dirname "$m")"; done)
for c in $members; do
  echo "$work/$c.all $all -p $c"; echo "$work/$c.target $target -p $c"; echo "$work/$c.build $all,no-dev -p $c"
done | xargs -P 4 -L 1 bash -c 'list "$@"' _ || exit 2

for c in $members; do
  comm -23 "$work/$c.target" "$work/ws.target" > "$work/d.target"
  # what only build scripts and macros have
  sort -u "$work/$c.all" "$work/$c.build" | comm -23 - "$work/ws.all" | comm -23 - "$work/d.target" > "$work/d.all"
  if [ -s "$work/d.target" ] || [ -s "$work/d.all" ]; then
    bad=1; hack=$(grep -oE '^workspace-hack[a-z-]*|^name = "workspace-hack[a-z-]*' "crates/$c/Cargo.toml" | sed 's/.*"//' | head -1)
    say "-p $c resolves other features than --workspace; ${hack:-(it names neither workspace-hack nor workspace-hack-pure)} does not give it:"
    for view in target all; do while IFS='|' read -r package has; do
      # the fullest variant of the workspace, less what this selection has
      full=$(grep -F "$package|" "$work/ws.$view" | cut -d'|' -f2 | awk '{ print length, $0 }' | sort -rn | head -1 | cut -d' ' -f2-)
      echo "    $([ $view = all ] && echo "build-dependencies: ")$package: $(comm -13 <(tr , '\n' <<< "$has" | sort) <(tr , '\n' <<< "$full" | sort) | paste -sd' ' -)"
    done < "$work/d.$view"; done
  fi
  if grep -q '^workspace-hack-pure\b' "crates/$c/Cargo.toml" && grep -E '^(surrealdb|surrealdb-core|tokio|rustls) v' "$work/$c.all"; then
    bad=1; say "$c takes the features of the pure crates and must not have the packages above"
  fi
done
[ $bad = 0 ] && say "OK - $(wc -w <<< "$members") crates, $(wc -l < "$work/ws.all") third-party packages with their features, one set for every selection"
exit $bad
