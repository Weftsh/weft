#!/usr/bin/env bash
# A second tree of this repository, a git worktree, that never runs what was built from this one: `main` beside a change.
#
#   tools/second-tree.sh <ref> <folder>     git worktree remove --force <folder>   takes it away again
#
# It gets a `target/` of its own, copied from this tree's, so the dependencies are not compiled again. Cargo names a
# workspace crate's build by its place in the workspace, not by the folder that is in, and takes it as fresh when it is
# newer than the source: so every tracked file is dated now, after the copy, and Weft's own crates are built again.
# Only what cargo judges before it uses it is copied. A finished program (`target/debug/weft`) is not: `tools/e2e/up.sh`
# starts it as it finds it, so it is there once somebody has built it in the new tree.
set -euo pipefail
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)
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

# A cargo config file, above the folder or at home, can send builds elsewhere as well: cargo itself says where they go.
own=$(cd "$folder" && pwd -P)/target
undone() { git -C "$ROOT" worktree remove --force "$folder"; refuse "$@"; }
said=$(cd "$folder" && cargo metadata --no-deps --format-version 1) || undone "cargo does not say where it builds $folder"
elsewhere=$(python3 -I -c 'import json, sys
said = json.load(sys.stdin)
print(*{said[key] for key in ("target_directory", "build_directory") if said.get(key)} - {sys.argv[1]})' "$own" <<< "$said")
[ -z "$elsewhere" ] ||
  undone "cargo builds $folder into $elsewhere, not into a target/ of its own: take target-dir and build-dir out of the cargo config that is read there"

# Under another name until its files are dated: a run that is stopped half way leaves no `target/` that would be trusted.
part=$folder/target.part
trap 'rm -rf "$part"' EXIT
kept=()
if [ -d "$ROOT/target" ]; then
  # Cargo's lock marks each folder it builds in (`debug`, `<target>/release`). The cargo we pin keeps its builds in
  # `build`, older ones in `.fingerprint` and `deps` as well.
  while IFS= read -r -d '' lock; do
    for name in .fingerprint deps build incremental; do
      [ ! -d "$ROOT/target/${lock%/*}/$name" ] || kept+=("${lock%/*}/$name")
    done
  done < <(cd "$ROOT/target" && find . -maxdepth 4 -name .cargo-lock -print0)
fi
# Where the disk can, a copy that takes no room: GNU's cp and a Mac's each have a word of their own for it.
clone=--reflink=auto
[ "$(uname -s)" != Darwin ] || clone=-c
copy() {
  local name
  cd "$ROOT/target" || return
  for name in "${kept[@]}"; do
    mkdir -p "$part/${name%/*}" && cp -a "$clone" "$name" "$part/${name%/*}/" || return
  done
}
if [ ${#kept[@]} != 0 ]; then
  if why=$(copy 2>&1); then
    (cd "$folder" && git ls-files -z | xargs -0 touch -c --)
    mv "$part" "$folder/target"
  else
    echo "second-tree: target/ was not copied, so the first build compiles everything: ${why%%$'\n'*}" >&2
  fi
fi
echo "$folder is at ${sha:0:12} ($ref). No program is in its target/ yet: build there before you start one"
