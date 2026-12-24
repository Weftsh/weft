#!/bin/sh
# Installs the weft command (decision 0060):
#   curl -fsSL https://github.com/Weftsh/weft/releases/latest/download/install.sh | sh
# It picks the build for this system and processor, checks it against the release's SHA256SUMS and those against Weft's
# signature (decision 0189), and puts `weft` in /usr/local/bin when it may write there, or ~/.local/bin. A Mac's build
# is added to a release once that is out, with sums of its own (decision 0216): until it is, a Mac gets the release before.
#   WEFT_VERSION       the release to install (the one this script came with, unless set)
#   WEFT_INSTALL_DIR   the folder to put weft in
#   WEFT_RELEASES_URL  where releases are: <url>/v<version>/<file> (a mirror, or a folder as a file:// URL)
#   WEFT_RELEASE_PUBLIC_KEY  the key they are signed with, for builds of your own (Weft's, unless set)
set -eu

fail() {
  echo "weft install: $*" >&2
  exit 1
}

# The key the release must be signed with (decision 0189), raw Ed25519 in hexadecimal: the one the release wrote into this
# script, or WEFT_RELEASE_PUBLIC_KEY for builds of your own. Nothing for a copy from the repository that is given none:
# its release is checked by its sums alone, and it says so. A published script without its key stops here.
release_key() {
  key="${WEFT_RELEASE_PUBLIC_KEY:-@WEFT_RELEASE_PUBLIC_KEY@}"
  case "$key" in
    @*)
      case "$came_with" in @*) return 0 ;; esac
      fail "this script came with Weft $came_with and without Weft's release key, so it can check nothing: nothing was installed"
      ;;
    *[!0-9A-Fa-f]*) key="" ;;
  esac
  [ "${#key}" -eq 64 ] || fail "the release key to check with is not 32 bytes in hexadecimal: nothing was installed"
  printf '%s' "$key"
}

# The release builds this script into itself as it is published; a copy from the repository is told which.
came_with="@WEFT_VERSION@"
version="${WEFT_VERSION:-$came_with}"
case "$version" in
  @*) fail "say which release to install: WEFT_VERSION=0.1.0" ;;
  v*) version="${version#v}" ;;
esac
releases="${WEFT_RELEASES_URL:-https://github.com/Weftsh/weft/releases/download}"
releases="${releases%/}"
key="$(release_key)"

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

# The highest release below this one that had a Mac build as this one was published, written in beside its version. A Mac
# gets it while this one has none yet (decision 0216), unless somebody said which release they want.
before="@WEFT_VERSION_BEFORE@"
case "$before" in @*) before="" ;; esac
if [ "$system" != apple-darwin ] || [ -n "${WEFT_VERSION:-}" ]; then before=""; fi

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

# The bytes a hexadecimal number names. printf's \x is not in every sh; its octal is.
bytes() {
  octal=$(printf '%s' "$1" | tr A-F a-f | awk '{
    digits = "123456789abcdef"
    for (i = 1; i < length($0); i += 2)
      printf "\\%03o", 16 * index(digits, substr($0, i, 1)) + index(digits, substr($0, i + 1, 1))
  }')
  printf "$octal"
}

# Whether `openssl` finds that the key signed the file: DER, Ed25519's fixed prefix and then the key's 32 bytes.
signed() { # <openssl> <key in hexadecimal> <file> <signature>
  bytes "302a300506032b6570032100$2" > "$tmp/key.der"
  "$1" pkeyutl -verify -pubin -keyform DER -inkey "$tmp/key.der" -rawin -in "$3" -sigfile "$4" >/dev/null 2>&1
}

# An openssl here that can check a signature, proven on one that is good (RFC 8032, section 7.1, test 2): macOS's own
# cannot, and says of every signature what it would of a bad one. Nothing when there is none.
checker() {
  printf r > "$tmp/good"
  bytes 92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da > "$tmp/good.sig"
  bytes 085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00 >> "$tmp/good.sig"
  for each in openssl /opt/homebrew/opt/openssl@3/bin/openssl /usr/local/opt/openssl@3/bin/openssl; do
    if signed "$each" 3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c "$tmp/good" "$tmp/good.sig"; then
      echo "$each"
      return 0
    fi
  done
}

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT INT TERM
later=
[ "$system" != apple-darwin ] ||
  later=": the Mac build follows a new release by a while, so try again later, or name the release before with WEFT_VERSION"

# Downloads this system's build of $version, and keeps how that went for `absent` and `not_downloaded`.
download() {
  file="weft-cli-$version-$target.tar.gz"
  echo "Downloading weft $version for $target"
  ended=0
  status="$(curl -fsSL -w '%{http_code}' "$releases/v$version/$file" -o "$tmp/$file" 2>"$tmp/curl")" || ended=$?
  return "$ended"
}
# Whether the build is not there, which a server that fails or cannot be reached does not say: a 404, or curl's 37 for a
# file:// it finds no file at.
absent() { [ "$status" = 404 ] || [ "$ended" -eq 37 ]; }
not_downloaded() {
  cat "$tmp/curl" >&2
  fail "no $file in $releases/v$version$later"
}

if ! download; then
  if [ -z "$before" ] || ! absent; then not_downloaded; fi
  echo "weft $version has no Mac build yet: it follows a new release by a while. This installs weft $before, the release" \
    "before; run the same command later to get $version."
  newest="$version"
  version="$before"
  if ! download; then
    absent || not_downloaded
    fail "neither weft $newest nor weft $version has a Mac build in $releases: try again later, or name another" \
      "release with WEFT_VERSION"
  fi
fi
# A release from before that, or builds of your own, may list the Mac's in SHA256SUMS.
sums=SHA256SUMS
if [ "$system" = apple-darwin ] &&
  curl -fsSL "$releases/v$version/SHA256SUMS.macos" -o "$tmp/SHA256SUMS.macos" 2>/dev/null; then
  sums=SHA256SUMS.macos
else
  curl -fsSL "$releases/v$version/SHA256SUMS" -o "$tmp/SHA256SUMS" || fail "no SHA256SUMS in $releases/v$version"
fi
if [ -z "$key" ]; then
  echo "this script was made without Weft's release key: $sums alone checks the release" >&2
elif openssl="$(checker)" && [ -z "$openssl" ]; then
  echo "no openssl here can check Weft's signature (macOS's own cannot, Homebrew's openssl@3 can): $sums alone" \
    "checks the release" >&2
else
  curl -fsSL "$releases/v$version/$sums.sig" -o "$tmp/$sums.sig" \
    || fail "$releases/v$version has no $sums.sig to check against Weft's signature: nothing was installed"
  signed "$openssl" "$key" "$tmp/$sums" "$tmp/$sums.sig" \
    || fail "$releases/v$version/$sums is not signed with Weft's release key: nothing was installed"
fi
expected="$(awk -v name="$file" '$2 == name || $2 == "*" name { print $1 }' "$tmp/$sums")"
[ -n "$expected" ] || fail "$sums does not list $file, so it cannot be checked: nothing was installed"
actual="$(digest "$tmp/$file")"
[ "$actual" = "$expected" ] || fail "$file does not match its $sums ($actual, not $expected): nothing was installed"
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
