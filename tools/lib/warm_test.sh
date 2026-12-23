#!/usr/bin/env bash
# What tools/warm.sh promises, with a stand-in for the download: no network. It runs from a copy with no checkout around
# it, as a cloud environment's setup script does.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
fail() { echo "warm_test: $*" >&2; exit 1; }

# One release everywhere: gates.sh and warm.sh each hold their own copy, because each runs as one file alone.
pins() { grep -oE 'cargo-nextest [0-9.]+ +(x86_64|aarch64) +[0-9a-f]{64} [^ ]+\.tar\.gz' "$ROOT/$1"; }
[ "$(pins tools/warm.sh | wc -l)" = 2 ] || fail "warm.sh does not pin x86_64 and aarch64"
[ "$(pins tools/warm.sh)" = "$(pins tools/factory/gates.sh)" ] || fail "warm.sh and gates.sh pin different cargo-nextests"
release=$(pins tools/warm.sh | awk 'NR == 1 { print $2 }')

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
mkdir -p "$dir/stand-ins" "$dir/made" "$dir/tmp"

# A cargo-nextest that says it is the release given, and the archive GitHub serves with the pinned one in it.
nextest() { printf '#!/bin/sh\necho "cargo-nextest %s (0123abc 2026-12-14)"\n' "$1" >"$2" && chmod 755 "$2"; }
nextest "$release" "$dir/made/cargo-nextest"
tar -czf "$dir/archive" -C "$dir/made" cargo-nextest
cat >"$dir/stand-ins/curl" <<'CURL'
#!/usr/bin/env bash
echo "$*" >>"$FAKE/asked"
while [ "$1" != -o ]; do shift; done
[ ! -e "$FAKE/breaks-off" ] || { head -c 100 "$FAKE/archive" >"$2"; echo "curl: (18) transfer closed" >&2; exit 18; }
cp "$FAKE/archive" "$2"
CURL
printf '#!/bin/sh\n[ "$1" = -m ] && echo "${MACHINE:-x86_64}" || echo Linux\n' >"$dir/stand-ins/uname"
chmod +x "$dir/stand-ins/"*

sum=$(sha256sum "$dir/archive" | cut -d' ' -f1)
sed -E "s/[0-9a-f]{64}/$sum/" "$ROOT/tools/warm.sh" >"$dir/warm.sh"

# `warm <what its one line says> [<name>=<value>...]`: always one line, always success, nothing left behind.
bin=$dir/home/.cargo/bin
warm() {
  local says=$1 out
  shift
  : >"$dir/asked"
  out=$(cd / && env -u CARGO_HOME FAKE="$dir" HOME="$dir/home" TMPDIR="$dir/tmp" PATH="$dir/stand-ins:/usr/bin:/bin" "$@" \
    bash "$dir/warm.sh" 2>&1) || fail "it failed: $out"
  [ "$(wc -l <<<"$out")" = 1 ] || fail "not one line: $out"
  grep -q -e "$says" <<<"$out" || fail "it does not say '$says': $out"
  [ -z "$(ls -A "$dir/tmp")" ] || fail "it left $(ls -A "$dir/tmp") in the temporary folder"
}
holds() {
  [ "$(ls -A "$1")" = cargo-nextest ] || fail "$1 holds $(ls -A "$1"), not cargo-nextest alone"
  grep -q " $2 " <<<"$("$1/cargo-nextest")" || fail "$1 does not hold $2"
}
nothing() { [ -z "$(ls -A "$bin" 2>/dev/null)" ] || fail "something was installed: $(ls -A "$bin")"; }

# Nothing is installed when it cannot be the pinned one.
touch "$dir/breaks-off"
warm 'could not be downloaded.*transfer closed'
nothing
rm "$dir/breaks-off"
warm 'no ready-made cargo-nextest .*riscv64' MACHINE=riscv64
nothing
[ ! -s "$dir/asked" ] || fail "it downloaded for a system it pins nothing for"
cp "$dir/archive" "$dir/good" && echo changed >>"$dir/archive"
warm 'checksum'
nothing
mkdir -p "$bin" && nextest 0.9.1 "$bin/cargo-nextest"
warm 'checksum'
holds "$bin" 0.9.1
mv "$dir/good" "$dir/archive"

# Another version is replaced; the pinned one is left alone, with no download.
warm "cargo-nextest $release is now"
holds "$bin" "$release"
grep -q "github.com/nextest-rs/nextest/releases/download/cargo-nextest-$release/.*x86_64" "$dir/asked" || fail "asked: $(cat "$dir/asked")"
before=$(stat -c '%i %y' "$bin/cargo-nextest")
warm "cargo-nextest $release is already"
[ ! -s "$dir/asked" ] || fail "the second run downloaded"
[ "$(stat -c '%i %y' "$bin/cargo-nextest")" = "$before" ] || fail "the second run changed the binary"

# From nothing, and in the folder CARGO_HOME names.
warm "cargo-nextest $release is now" CARGO_HOME="$dir/other"
holds "$dir/other/bin" "$release"

# Cargo takes the first on the PATH when its own folder is on it, and its own folder first when it is not.
mkdir "$dir/early" && nextest 0.9.1 "$dir/early/cargo-nextest"
warm "is already in $bin" PATH="$dir/early:$dir/stand-ins:/usr/bin:/bin"
holds "$dir/early" 0.9.1
warm "is now in $dir/early" PATH="$dir/early:$dir/stand-ins:/usr/bin:/bin:$bin"
holds "$dir/early" "$release"

# No place to put it.
touch "$dir/file"
warm 'could not be installed' CARGO_HOME="$dir/file"

echo "warm_test: ok"
