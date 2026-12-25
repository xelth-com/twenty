#!/usr/bin/env bash
# Fork invariant: this branch may only ADD files under eck/ on top of the
# upstream release named in eck/UPSTREAM_VERSION. Any change to an
# upstream-owned path must be listed in eck/fork-allowlist.txt with a reason,
# because every such path is a future merge conflict.
#
# Usage: eck/scripts/check-fork-diff.sh [<upstream-ref>]
# Exit 0 = invariant holds, 1 = violation, 2 = usage / environment error.
set -euo pipefail

cd "$(git rev-parse --show-toplevel)"

base="${1:-$(tr -d ' \r\n' < eck/UPSTREAM_VERSION)}"
if ! git rev-parse --verify --quiet "${base}^{commit}" > /dev/null; then
  echo "check-fork-diff: upstream ref '${base}' not found locally." >&2
  echo "  fetch it:  git fetch upstream tag ${base} --no-tags" >&2
  exit 2
fi

# Paths that differ between the upstream release and this branch.
changed="$(git diff --name-only "${base}" HEAD)"

# Allow-list: one path per line, '#' starts a comment.
allowed="$(sed -e 's/#.*$//' -e 's/[[:space:]]*$//' -e '/^$/d' eck/fork-allowlist.txt)"

# Everything outside eck/ that is not allow-listed. Done with two filters
# instead of a per-path loop: a comparison against the wrong ref lists
# thousands of paths, and one process per path takes minutes on Windows.
# With an empty allow-list the pattern is a single empty line, which under
# -x matches only empty lines, so -v keeps every real path.
violations="$(printf '%s\n' "${changed}" \
  | grep -v -e '^eck/' -e '^$' \
  | grep -vxFf <(printf '%s\n' "${allowed}") || true)"

if [ -n "${violations}" ]; then
  echo "check-fork-diff: FAIL - upstream-owned paths changed relative to ${base}:" >&2
  printf '%s\n' "${violations}" | sed 's/^/  /' >&2
  echo "Move the change under eck/, or add the path to eck/fork-allowlist.txt with a reason." >&2
  exit 1
fi

count="$(printf '%s\n' "${changed}" | grep -c . || true)"
echo "check-fork-diff: OK - ${count} changed path(s) relative to ${base}, all under eck/ or allow-listed."
