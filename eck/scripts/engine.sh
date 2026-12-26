#!/usr/bin/env bash
# engine.sh: the published surrealdb-core with patches/ applied, in vendor/ (ignored by git), where Cargo.toml takes it from.
# Run once before the first cargo command, and again when a patch changes; it does nothing when vendor/ is up to date.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
version=4.0.1
sum=35ebec6c74b50a9e980d56bba11d09e305a0e85e4c45bf74c833f86bf756e601
patch=patches/surrealdb-core-$version.patch
to=vendor/surrealdb-core
patched=$(tr -d '\r' < "$patch" | sha256sum | cut -d' ' -f1)
stamp="$sum $patched $(tr -d '\r' < "scripts/engine.sh" | sha256sum | cut -d' ' -f1)"
[ "$(cat "$to/.patched" 2>/dev/null || true)" != "$stamp" ] || exit 0
mkdir -p vendor
work=$(mktemp -d vendor/.engine.XXXXXX)
trap 'rm -rf "$work"' EXIT
held=$(ls "${CARGO_HOME:-$HOME/.cargo}"/registry/cache/*/surrealdb-core-$version.crate 2>/dev/null | head -1 || true)
if [ -n "$held" ]; then cp "$held" "$work/crate"; else
  curl -fsSL -o "$work/crate" "https://static.crates.io/crates/surrealdb-core/surrealdb-core-$version.crate"
fi
echo "$sum  $work/crate" | sha256sum -c --quiet
tar -xzf "$work/crate" -C "$work"
tr -d '\r' < "$patch" | patch -s -p1 --fuzz=0 -d "$work/surrealdb-core-$version"
# Cargo compiles a package from a path again when a file in it is newer than the last build, an hour for this one. So every copy of
# the same engine gets the same old times, and the patch gives its sum to a feature nobody turns on: another patch is another engine.
sed -i "s/^\[features\]\$/&\npatch-${patched:0:12} = []/" "$work/surrealdb-core-$version/Cargo.toml"
grep -q "^patch-${patched:0:12} = " "$work/surrealdb-core-$version/Cargo.toml"
echo "$stamp" > "$work/surrealdb-core-$version/.patched"
find "$work/surrealdb-core-$version" -exec touch -h -d '2026-01-01T00:00:00Z' {} +
rm -rf "$to"
mv "$work/surrealdb-core-$version" "$to"
echo "engine: surrealdb-core $version with $patch"
