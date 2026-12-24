#!/usr/bin/env bash
# Puts main's compiled dependencies up as a file of the release `warm-dependencies` (decision 0253). It does the steps of
# a run in specs/tla/WarmDependencies.tla, which holds only while one runs at a time (.github/workflows/warm.yml).
#
#   tools/lib/warm-publish.sh there <name>   prints whether a whole file with this name is there: true or false
#   tools/lib/warm-publish.sh up <file>      sends the file under its own name, unless a whole one is there by now, and
#                                            leaves the newest three
#
# It names its own release by its tag and a file by its id in that release, so it reaches no release of Weft. It fails,
# and says which call, when GitHub refuses one. GITHUB_REPOSITORY names the repository. Needs `gh` and `jq`.
set -euo pipefail
usage="usage: tools/lib/warm-publish.sh there <name>|up <file>"
what=${1:?$usage} file=${2:?$usage}
name=$(basename "$file")
api=repos/${GITHUB_REPOSITORY:?}/releases
tag=warm-dependencies
keep=3

refused() { echo "::error::GitHub refused: gh $*" >&2; exit 1; }
github() { gh "$@" || refused "$@"; }

# The release's id, or nothing when there is no release yet. `gh` fails for that and for no answer alike.
find_release() {
  local answer
  answer=$(gh api "$api/tags/$tag") || [ "$(jq -r '.status?' <<<"$answer")" = 404 ] || refused api "$api/tags/$tag"
  jq -r '.id // empty' <<<"$answer"
}
# GitHub lists a file from its first byte on: it is whole once its state is `uploaded`.
list() { github api "$api/$id/assets?per_page=100"; }
is_there() { jq --arg name "$name" 'any(.name == $name and .state == "uploaded")' <<<"$files"; }
remove() {
  local gone
  for gone in $1; do github api -X DELETE "$api/assets/$gone"; done
}

id=$(find_release)
files='[]'
[ -z "$id" ] || files=$(list)
there=$(is_there)
case $what in
  there) echo "$there"; exit ;;
  up) ;;
  *) echo "$usage" >&2; exit 2 ;;
esac
if [ "$there" = true ]; then
  echo "$name is there already: nothing to do"
  exit
fi

if [ -z "$id" ]; then
  github release create "$tag" --repo "$GITHUB_REPOSITORY" --prerelease --latest=false \
    --title "Compiled dependencies of main" \
    --notes "Not a release of Weft: the compiled dependencies of main, which a cloud session starts with instead of compiling them."
  id=$(find_release)
fi
# What a run that was cut off while sending left under this name.
halves=$(jq -r --arg name "$name" '.[] | select(.name == $name) | .id' <<<"$files")
remove "$halves"
github release upload "$tag" "$file" --repo "$GITHUB_REPOSITORY"
files=$(list)
old=$(jq -r --argjson keep "$keep" \
  'map(select(.state == "uploaded")) | sort_by(.created_at, .id) | .[:-$keep][] | .id' <<<"$files")
remove "$old"
