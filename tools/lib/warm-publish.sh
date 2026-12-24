#!/usr/bin/env bash
# Puts main's compiled dependencies up as a file of the release `warm-dependencies` (decision 0253). It does the steps of
# a run in specs/tla/WarmDependencies.tla, which holds only while one runs at a time (.github/workflows/warm.yml).
#
#   tools/lib/warm-publish.sh there <name>          prints whether a whole archive with this name is there with the
#                                                   whole bundle of its attestation: true or false
#   tools/lib/warm-publish.sh up <file> <bundle>    sends the archive under its own name and the bundle as
#                                                   `<name>.jsonl`, unless both are there by now, and leaves the newest
#                                                   three archives with theirs
#
# Whoever finds an archive can check it, wherever this is cut off: a bundle is sent before its archive, and an archive is
# removed before its bundle. The one kind without a bundle is from before there were any, and is replaced.
#
# It names its own release by its tag and a file by its id in that release, so it reaches no release of Weft. It fails,
# and says which call, when GitHub refuses one. GITHUB_REPOSITORY names the repository. Needs `gh` and `jq`.
set -euo pipefail
usage="usage: tools/lib/warm-publish.sh there <name>|up <file> <bundle>"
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
is_there() {
  jq --arg name "$name" 'map(select(.state == "uploaded") | .name) | [$name, $name + ".jsonl"] - . == []' <<<"$files"
}
send() { github release upload "$tag" "$1" --repo "$GITHUB_REPOSITORY"; }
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
  up) bundle=${3:?$usage} ;;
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
# What is there under this name: of a run that was cut off, or an archive from before there were bundles.
left=$(jq -r --arg name "$name" \
  '(.[] | select(.name == $name)), (.[] | select(.name == $name + ".jsonl")) | .id' <<<"$files")
remove "$left"
# A file is sent under the name it has here.
cp "$bundle" "$file.jsonl"
send "$file.jsonl"
send "$file"
files=$(list)
old=$(jq -r --argjson keep "$keep" '
  (map(select(.name | endswith(".jsonl") | not))) as $archives
  | ($archives | map(select(.state == "uploaded")) | sort_by(.created_at, .id) | .[:-$keep]) as $old
  | (($archives - $old) | map(.name + ".jsonl")) as $stay
  | $old[], (.[] | select((.name | endswith(".jsonl")) and (.name | IN($stay[]) | not)))
  | .id' <<<"$files")
remove "$old"
