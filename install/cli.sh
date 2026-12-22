#!/bin/sh
# Installs the weft command (decision 0060):
#   curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/install.sh | sh
# It picks the build for this system and processor, checks it against the release's SHA256SUMS, and puts `weft`
# in /usr/local/bin when it may write there, or ~/.local/bin.
#   WEFT_VERSION       the release to install (the one this script came with, unless set)
#   WEFT_INSTALL_DIR   the folder to put weft in
#   WEFT_RELEASES_URL  where releases are: <url>/v<version>/<file> (a mirror, or a folder as a file:// URL)
set -eu

fail() {
  echo "weft install: $*" >&2
  exit 1
}

# The release builds this script into itself as it is published; a copy from the repository is told which.
version="${WEFT_VERSION:-@WEFT_VERSION@}"
case "$version" in
  @*) fail "say which release to install: WEFT_VERSION=0.1.0" ;;
  v*) version="${version#v}" ;;
esac
releases="${WEFT_RELEASES_URL:-https://github.com/Weftsh/weft/releases/download}"
releases="${releases%/}"

case "$(uname -s)" in
  Linux) system=unknown-linux-musl ;;
  Darwin) system=apple-darwin ;;
  *) fail "weft runs on Linux and macOS, not $(uname -s)" ;;
esac
case "$(uname -m)" in
  x86_64 | amd64)
    # Releases ship a Linux x86_64 CLI; macOS is Apple Silicon only (decision 0216).
    [ "$system" = apple-darwin ] &&
      fail "weft's macOS CLI is for Apple Silicon (arm64), not Intel Macs"
    processor=x86_64
    ;;
  aarch64 | arm64) processor=aarch64 ;;
  *) fail "weft runs on x86-64 and arm64 processors, not $(uname -m)" ;;
esac
target="$processor-$system"
file="weft-cli-$version-$target.tar.gz"

command -v curl >/dev/null || fail "curl is needed to download weft, and it is not here"
if command -v sha256sum >/dev/null; then
  digest() { sha256sum "$1" | cut -d ' ' -f 1; }
elif command -v shasum >/dev/null; then
  digest() { shasum -a 256 "$1" | cut -d ' ' -f 1; }
else
  fail "sha256sum or shasum is needed to check the download, and neither is here"
fi

if [ -n "${WEFT_INSTALL_DIR:-}" ]; then
  dir="$WEFT_INSTALL_DIR"
elif [ -w /usr/local/bin ]; then
  dir=/usr/local/bin
else
  dir="$HOME/.local/bin"
fi

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT INT TERM
echo "Downloading weft $version for $target"
curl -fsSL "$releases/v$version/$file" -o "$tmp/$file" || fail "no $file in $releases/v$version"
curl -fsSL "$releases/v$version/SHA256SUMS" -o "$tmp/SHA256SUMS" || fail "no SHA256SUMS in $releases/v$version"
expected="$(awk -v name="$file" '$2 == name || $2 == "*" name { print $1 }' "$tmp/SHA256SUMS")"
[ -n "$expected" ] || fail "SHA256SUMS does not list $file, so it cannot be checked: nothing was installed"
actual="$(digest "$tmp/$file")"
[ "$actual" = "$expected" ] || fail "$file does not match its SHA256SUMS ($actual, not $expected): nothing was installed"
tar -xzf "$tmp/$file" -C "$tmp" weft || fail "$file holds no weft"

mkdir -p "$dir" || fail "cannot make $dir: set WEFT_INSTALL_DIR to a folder you may write to"
cp "$tmp/weft" "$dir/.weft.new" || fail "cannot write to $dir: set WEFT_INSTALL_DIR to a folder you may write to"
chmod 0755 "$dir/.weft.new"
mv -f "$dir/.weft.new" "$dir/weft"
echo "Installed $("$dir/weft" --version) as $dir/weft"
case ":$PATH:" in
  *":$dir:"*) ;;
  *) echo "$dir is not on your PATH: add it (export PATH=\"$dir:\$PATH\") or run $dir/weft" ;;
esac
echo "Next: weft --api <your control plane's address> login"
