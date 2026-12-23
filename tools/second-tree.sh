#!/usr/bin/env bash
# A second tree of this repository, a git worktree, that never runs what was built from this one: `main` beside a change.
#
#   tools/second-tree.sh <ref> <folder>     git worktree remove --force <folder>   takes it away again
#
# It gets a `target/` of its own, copied from this tree's, so the dependencies are not compiled again. Cargo names a
# workspace crate's build by its place in the workspace, not by the folder that is in, and takes it as fresh when it is
# newer than the source: so every tracked file is dated now, after the copy, and Weft's own crates are built again.
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
refuse() { echo "second-tree: $*" >&2; exit 1; }

[ $# = 2 ] && [ -n "$1" ] && [ -n "$2" ] || refuse "usage: tools/second-tree.sh <ref> <folder>"
for name in CARGO_TARGET_DIR CARGO_BUILD_TARGET_DIR; do
  [ -z "${!name+set}" ] || refuse "unset $name first: with it the new tree has no target/ of its own, and runs this one's code"
done
ref=$1 folder=$2
case $folder in /*) ;; *) folder=$PWD/$folder ;; esac
if [ -e "$folder" ] || [ -L "$folder" ]; then refuse "$folder is there already"; fi
sha=$(git -C "$ROOT" rev-parse --verify --quiet --end-of-options "$ref^{commit}") || refuse "no commit is called '$ref'"
git -C "$ROOT" worktree add --quiet --detach "$folder" "$sha"

# Under another name until its files are dated: a run that is stopped half way leaves no `target/` that would be trusted.
part=$folder/target.part
trap 'rm -rf "$part"' EXIT
if [ -d "$ROOT/target" ]; then
  if why=$(cp -a --reflink=auto "$ROOT/target/." "$part" 2>&1); then
    (cd "$folder" && git ls-files -z | xargs -0 touch -c --)
    mv "$part" "$folder/target"
  else
    echo "second-tree: target/ was not copied, so the first build compiles everything: ${why%%$'\n'*}" >&2
  fi
fi
echo "$folder is at ${sha:0:12} ($ref)"
