#!/usr/bin/env bash
# What tools/second-tree.sh promises, on a made-up repository with one small crate: the tree it makes never passes on
# code that was built from the first one.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
fail() { echo "second-tree_test: $*" >&2; exit 1; }

# What this test was started with would lead cargo and git elsewhere: a target folder, or the commit whose hook runs it.
unset CARGO_TARGET_DIR CARGO_BUILD_TARGET_DIR CARGO_BUILD_BUILD_DIR
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)

dir=$(cd "$(mktemp -d)" && pwd -P)   # as cargo names it: a Mac's temporary folder is reached through a link
trap 'rm -rf "$dir"' EXIT
export CARGO_HOME=$dir/cargo-home   # so does a cargo config file of whoever runs it
first=$dir/first
mkdir -p "$first/src" "$first/tools"
cp "$ROOT/tools/second-tree.sh" "$first/tools/"
cp "$ROOT/rust-toolchain.toml" "$first/"
printf '[package]\nname = "small"\nversion = "0.0.0"\nedition = "2024"\n[workspace]\n' > "$first/Cargo.toml"
echo 'pub fn good() {}' > "$first/src/lib.rs"
echo 'fn main() {}' > "$first/src/main.rs"
printf '/target\n/Cargo.lock\n' > "$first/.gitignore"
cd "$first"
git init -q
git config user.name test
git config user.email test@example.com
git config commit.gpgsign false
git config core.hooksPath .git/hooks
git add . && git commit -qm good && git branch good
echo 'compile_error!("the second tree was built");' > src/lib.rs
git commit -qam bad && git branch bad
git checkout -q --detach good

builds() { (cd "$1" && cargo build -q --offline 2>&1); }
second() { bash tools/second-tree.sh "$@" 2>&1; }
trees() { git worktree list | wc -l; }

# No build to copy: a tree all the same.
out=$(second good "$dir/no-target") || fail "a first tree without target/: $out"
[ ! -e "$dir/no-target/target" ] || fail "a target/ came from nowhere"

# The first tree builds after the second is checked out and before its target/ is copied: the order that hides the fault.
# A tool keeps a program it built beside cargo's own.
mkdir -p .git/hooks
printf '#!/bin/sh\ntouch "%s/src/lib.rs" && cd "%s" && cargo build -q --offline && mkdir -p target/tool && cp target/debug/small target/tool/\n' "$first" "$first" > .git/hooks/post-checkout
chmod +x .git/hooks/post-checkout

# Without the touch the bad source passes, so what follows fails for this reason and no other.
cp tools/second-tree.sh "$dir/kept.sh"
grep -v 'touch -c' "$dir/kept.sh" > tools/second-tree.sh
! cmp -s "$dir/kept.sh" tools/second-tree.sh || fail "the script has no touch to leave out"
out=$(second bad "$dir/untouched") || fail "without the touch: $out"
out=$(builds "$dir/untouched") || fail "the bad source was to pass where nothing is touched: $out"
cp "$dir/kept.sh" tools/second-tree.sh

out=$(second bad "$dir/bad") || fail "a tree of 'bad': $out"
[ -d "$dir/bad/target/debug" ] || fail "the first tree's build was not copied"
[ -x target/debug/small ] && [ -x target/tool/small ] || fail "the first tree has no program that could be copied"
found=$(find "$dir/bad/target" -name small -type f ! -path '*/debug/build/*')
[ -z "$found" ] || fail "programs of the first tree, which run without asking cargo: $found"
[ "$(git -C "$dir/bad" rev-parse HEAD)" = "$(git rev-parse bad)" ] || fail "not at the commit asked for"
[ -z "$(git -C "$dir/bad" status --porcelain)" ] || fail "the new tree is not clean"
if out=$(builds "$dir/bad"); then fail "the second tree passed on the first one's build"; fi
grep -q 'the second tree was built' <<< "$out" || fail "failed for another reason: $out"

rm .git/hooks/post-checkout

# A copy that fails half way leaves no half target/, says so in one line, and the tree builds.
mkdir "$dir/stub"
printf '#!/bin/sh\nfor to; do :; done\nmkdir -p "$to/debug"\necho "cp: no space" >&2\necho "cp: no space" >&2\nexit 1\n' > "$dir/stub/cp"
chmod +x "$dir/stub/cp"
out=$(PATH="$dir/stub:$PATH" second good "$dir/half") || fail "a copy that fails: $out"
[ "$(grep -c 'no space' <<< "$out")" = 1 ] || fail "a failed copy is said in one line, got: $out"
[ -z "$(git -C "$dir/half" status --porcelain --ignored)" ] || fail "half a copy stayed"
out=$(builds "$dir/half") || fail "the tree does not build after a failed copy: $out"

# Refused, and nothing made.
before=$(trees)
refused() { # <what its answer says> <folder that must not be there> <argument>...
  local says=$1 folder=$2 out
  shift 2
  if out=$(second "$@"); then fail "not refused: $*"; fi
  grep -q -e "$says" <<< "$out" || fail "'$*' does not say '$says': $out"
  [ ! -e "$folder" ] || fail "'$*' left $folder"
  [ "$(trees)" = "$before" ] || fail "'$*' left a worktree"
}
refused usage "$dir/none"
refused usage "$dir/none" good
refused 'no commit' "$dir/none" no-such-ref "$dir/none"
CARGO_TARGET_DIR=$dir/shared refused 'unset CARGO_TARGET_DIR' "$dir/none" good "$dir/none"
CARGO_BUILD_TARGET_DIR=$dir/shared refused 'unset CARGO_BUILD_TARGET_DIR' "$dir/none" good "$dir/none"
CARGO_BUILD_BUILD_DIR=$dir/shared refused "into $dir/shared" "$dir/none" good "$dir/none"
for key in target-dir build-dir; do
  mkdir -p "$dir/$key/.cargo"
  printf '[build]\n%s = "shared"\n' "$key" > "$dir/$key/.cargo/config.toml"
  refused "into $dir/$key/shared" "$dir/$key/tree" good "$dir/$key/tree"
done
git checkout -q -b unreadable && echo '[' > Cargo.toml && git commit -qam unreadable && git checkout -q --detach good
refused 'does not say where' "$dir/none" unreadable "$dir/none"
mkdir "$dir/there" && echo mine > "$dir/there/file"
refused 'already' "$dir/none" good "$dir/there"
[ "$(ls -A "$dir/there")" = file ] && [ "$(cat "$dir/there/file")" = mine ] || fail "a folder that was there was changed"

echo "second-tree_test: ok"
