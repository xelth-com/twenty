#!/usr/bin/env bash
# tests-into-it.sh [--check]: the integration tests of a crate are one program, tests/it/main.rs with a module for each file
# (docs/notes/build.md). This moves what lies in the old place, tests/<name>.rs, and names it in main.rs. Run it after a merge
# that brought such a file, or a line of the old kind into a moved one. --check changes nothing and exits 1 when there is work.
# A test that needs a process of its own keeps its place and has a [[test]] in Cargo.toml.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
check=; [ "${1:-}" != --check ] || check=1
found=
note() { found=1; echo "tests-into-it: $*"; }

for crate in crates/*; do
  for path in "$crate"/tests/*; do
    [ -e "$path" ] || continue
    name=$(basename "$path" .rs)
    case "$path" in
      */it) continue;;
      *.rs) ! grep -q "^path = \"tests/$name\.rs\"" "$crate/Cargo.toml" || continue;;
      # a directory of modules goes along, one of data stays
      *) ls "$path"/*.rs > /dev/null 2>&1 || continue;;
    esac
    note "$path belongs in $crate/tests/it"
    [ -n "$check" ] || { mkdir -p "$crate/tests/it"; git mv "$path" "$crate/tests/it/" 2> /dev/null || mv "$path" "$crate/tests/it/"; }
  done
done

# A file one directory deeper: the shared helpers belong to the program, a path in it goes one step further up, one into another
# crate's tests one step further down. Prints the names of the files it changes (or would change).
rewrite='
  use File::Basename;
  my $dir;
  sub found { my ($path) = @_; (my $moved = $path) =~ s{/tests/(?!it/)}{/tests/it/};
    for my $new ($path, "../$path", $moved, "../$moved") { return $new if -e "$dir/$new" } return $path }
  for my $file (@ARGV) {
    open(my $in, "<:raw", $file) or die "$file: $!"; local $/; my $old = <$in>; close $in;
    my $new = $old; $dir = dirname($file);
    $new =~ s{^mod (\w+);}{ -e "$dir/$1.rs" || -e "$dir/$1/mod.rs" ? "use crate::$1;" : $& }gem if basename($dir) eq "it";
    $new =~ s{(include_(?:str|bytes)!\(\s*"|^\s*#\[path = ")([^"]+)}{ $1 . found($2) }gem;
    next if $new eq $old;
    print "$file\n"; next if $ENV{CHECK};
    open(my $out, ">:raw", $file) or die "$file: $!"; print $out $new; close $out;
  }'

for crate in crates/*; do
  it=$crate/tests/it; main=$it/main.rs; [ -d "$it" ] || continue
  [ -e "$main" ] || printf '%s\n\n' '//! The integration tests of this crate, one program: a module for each file (`eck/docs/notes/build.md`).' > "$main"
  while read -r path; do note "$path is written for the old place"; done < <(find "$it" -name '*.rs' ! -path "$main" -print0 | CHECK=$check xargs -0 perl -e "$rewrite")
  for path in "$it"/*.rs "$it"/*/mod.rs; do
    [ -e "$path" ] && [ "$path" != "$main" ] || continue
    name=$(basename "${path%/mod.rs}" .rs)
    grep -q "^mod $name;" "$main" || { note "$main does not name $name"; [ -n "$check" ] || echo "mod $name;" >> "$main"; }
  done
done

if [ -n "$found" ]; then
  [ -z "$check" ] || { echo "tests-into-it: run eck/scripts/tests-into-it.sh"; exit 1; }
  # rustfmt sorts the list of modules
  cargo fmt --all
fi
echo "tests-into-it: OK"
