#!/usr/bin/env bash
# Whether a release may be made from a commit, for the Release workflow's first job (decision 0215): what a release signs
# runs as root on every server, so it is what went through main's gates and reviews, and nothing but the changelog's section
# on top. A commit is taken when it is on main, or when it differs by CHANGELOG.md alone from the newest commit of main it
# holds. On main is on its first-parent line: one that came in inside a merged branch was never gated as main.
#
#   tools/lib/release-commit.sh <commit> <main>   <commit> by its full id, <main> main's newest commit
#   tools/lib/release-commit.sh <commit> any      any commit the repository has: a rehearsal on a work branch, with no key
#
# It fetches the commit from `origin`, and runs nothing of it. The clone needs main's history and no files.
# Exits 0 when it is taken, 1 when it is refused, saying which files differ, and 2 when it cannot tell.
set -euo pipefail
commit=${1-}
main=${2:?usage: tools/lib/release-commit.sh <commit> <main>|any}
refuse() { printf '::error::%s\n' "$1"; exit 1; }

[[ "$commit" =~ ^[0-9a-f]{40}$ ]] ||
  refuse "${commit:+${commit%%$'\n'*} is }not a commit's full id, 40 characters of 0-9 and a-f: say in \`commit\` which one to release"
[ "$(git rev-parse --is-shallow-repository)" = false ] || {
  echo "::error::this clone is too shallow to tell what is on main: git fetch --unshallow origin"
  exit 2
}
git fetch --quiet --no-tags --filter=tree:0 origin "$commit" || refuse "git did not get $commit from this repository (its answer is above)"
[ "$(git cat-file -t "$commit")" = commit ] || refuse "$commit is not a commit"
if [ "$main" = any ]; then
  echo "$commit is there, and nothing was asked of it: only a rehearsal without Weft's key may go on"
  exit 0
fi

held=$(git rev-list "$commit")
line=$(git rev-list --first-parent "$main")
base=$(awk 'NR == FNR { held[$1]; next } !found && $1 in held { print $1; found = 1 }' <(echo "$held") <(echo "$line"))
[ -n "$base" ] || refuse "$commit is not on main, and holds no commit of main"
if [ "$base" = "$commit" ]; then
  echo "$commit is on main"
  exit 0
fi
differ=$(git diff-tree -r --name-only --no-renames "$base" "$commit")
more=$(grep -vxF CHANGELOG.md <<<"$differ" || true)
[ -z "$more" ] ||
  refuse "$commit is not on main, and differs from $base, the newest commit of main it holds, by more than CHANGELOG.md: ${more//$'\n'/, }"
echo "$commit is $base of main, and nothing but CHANGELOG.md differs"
