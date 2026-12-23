#!/usr/bin/env bash
# warm-name.sh on a small made-up workspace. Run by `cargo xtask check` and by hand.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
# Run by a commit's hook, git would take the made-up trees for the one being committed.
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

fail() { echo "warm-name_test: $1" >&2; exit 1; }
name() { "$here/warm-name.sh" "$tmp/$1"; }
tree() {
  mkdir -p "$tmp/$1/.cargo" "$tmp/$1/crates/a/src" "$tmp/$1/crates/B"
  cd "$tmp/$1"
  echo 'channel = "1.0.0"' >rust-toolchain.toml
  echo '[alias]' >.cargo/config.toml
  echo 'version = 4' >Cargo.lock
  echo '[workspace]' >Cargo.toml
  echo 'name = "a"' >crates/a/Cargo.toml
  echo 'name = "b"' >crates/B/Cargo.toml
  echo 'fn main() {}' >crates/a/src/main.rs
  git init -q
  git add .
  cd "$tmp"
}

tree one
tree two
first=$(name one)
[[ "$first" =~ ^deps-$(uname -m)-[a-z]+[0-9.]*-[0-9a-f]{16}\.tar\.gz$ ]] || fail "not a name: $first"
[ "$(name two)" = "$first" ] || fail "the same tree in another folder has another name"
# In C, `B` comes before `a`; in English or Swedish, where the machine has them, after it.
for locale in C $(locale -a | grep -E '^(en_US|sv_SE)' || true); do
  [ "$(LC_ALL=$locale name one)" = "$first" ] || fail "another name under the locale $locale"
done
[ "$(GIT_DIR="$here/nowhere" name one)" = "$first" ] || fail "a git hook's variables changed the name"

echo '// more' >>"$tmp/two/crates/a/src/main.rs"
echo 'name = "c"' >"$tmp/two/crates/a/src/Cargo.toml"
[ "$(name two)" = "$first" ] || fail "a changed .rs file, or a manifest git does not track, changed the name"
for file in Cargo.lock rust-toolchain.toml .cargo/config.toml Cargo.toml crates/a/Cargo.toml; do
  cp "$tmp/two/$file" "$tmp/kept"
  echo '# more' >>"$tmp/two/$file"
  [ "$(name two)" != "$first" ] || fail "a changed $file kept the name"
  cp "$tmp/kept" "$tmp/two/$file"
done
[ "$(name two)" = "$first" ] || fail "put back as it was, the tree has another name"

git -C "$tmp/two" mv crates/a crates/d
[ "$(name two)" != "$first" ] || fail "a crate that moved kept the name"
git -C "$tmp/one" rm -qf Cargo.lock
if name one >"$tmp/out" 2>/dev/null; then fail "without a lockfile it still gave a name"; fi
[ ! -s "$tmp/out" ] || fail "it failed and printed a name"
