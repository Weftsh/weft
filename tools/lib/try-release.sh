#!/usr/bin/env bash
# Installs a release that is out the way a person does, into an empty home folder, and checks what they rely on: the
# installer checked the signature, `weft` answers the version, the sums are signed with Weft's key, and every file they
# name is there and matches. A Mac is held to the files a Mac gets (decision 0216). It writes only in a folder it makes,
# and ends with 1 and a last line that names the step, the command and what it said. The Release workflow runs it on what
# it published; by hand, WEFT_RELEASE_PUBLIC_KEY is the key a published install.sh holds.
#   --latest             take the installer from the address the documents give, not from the version's own
#   WEFT_RELEASES_URL    where releases are, as install.sh has it (a file:// URL of a folder, for the test)
#   TRY_RELEASE_SECONDS  how long a download that fails is tried again (60)
# Usage: WEFT_RELEASE_PUBLIC_KEY=<hex> tools/lib/try-release.sh <version> [--latest]
set -euo pipefail

command='' said=''
# <step> [<what is wrong>]: the last line, which GitHub also shows on the run's own page.
fail() {
  local mark=''
  [ "${GITHUB_ACTIONS:-}" != true ] || mark="::error::"
  printf '%s\n' "${mark}try-release: $1: ${command:+$command: }$(printf '%s' "${2:-$said}" | tr -s '\n' ' ')" >&2
  exit 1
}

version=${1:-}
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ && $# -le 2 && "${2:---latest}" = --latest ]] ||
  fail usage "tools/lib/try-release.sh <version, such as 0.1.0> [--latest]"
key=${WEFT_RELEASE_PUBLIC_KEY:-}
[[ "$key" =~ ^[0-9A-Fa-f]{64}$ ]] ||
  fail key "WEFT_RELEASE_PUBLIC_KEY is not a raw Ed25519 public key in hex (64 digits)"
releases=${WEFT_RELEASES_URL:-https://github.com/Weftsh/weft/releases/download}
releases=${releases%/}
from="$releases/v$version"
[ -z "${2:-}" ] || from="${releases%/download}/latest/download"
sums=SHA256SUMS
[ "$(uname -s)" != Darwin ] || sums=SHA256SUMS.macos

tmp=$(mktemp -d)
trap 'rm -rf "${tmp:?}"' EXIT

# Whether install.sh found no Mac archive in this release. It then installs the release before, and ends well.
fell_back() { [[ "$said" == *"has no Mac build yet"* ]]; }
# Whether what a command said is of a download that failed. install.sh takes a Mac's sums that it could not download for
# sums that are not there, and then finds its archive missing in the others.
undelivered() { [[ "$said" == *"curl: ("* || "$said" == *"SHA256SUMS does not list"* ]] || fell_back; }
# <step> <command>...: runs it, again while a download fails, and keeps what it said in $said.
try() {
  local step=$1 until ended
  until=$(($(date +%s) + ${TRY_RELEASE_SECONDS:-60}))
  shift
  while true; do
    ended=0
    "$@" >"$tmp/said" 2>&1 || ended=$?
    said=$(cat "$tmp/said")
    if [ "$ended" = 0 ] && ! fell_back; then return; fi
    if ! undelivered || [ "$(date +%s)" -ge "$until" ]; then fail "$step"; fi
    printf '%s\n' "$said" "Trying again in 5 seconds"
    sleep 5
  done
}
fetch() { # <step> <file of the release>: into $tmp/<file>
  command="curl -fsSL $releases/v$version/$2"
  try "$1" curl -fsSL "$releases/v$version/$2" -o "$tmp/$2" --connect-timeout 10
}

# Without the key and the version this was given: install.sh takes either over the one its release wrote into it.
as_a_person() {
  rm -rf "${tmp:?}/home"
  mkdir "$tmp/home"
  curl -fsSL "$from/install.sh" |
    env -u WEFT_RELEASE_PUBLIC_KEY -u WEFT_VERSION HOME="$tmp/home" TMPDIR="$tmp" \
      WEFT_INSTALL_DIR="$tmp/home/.local/bin" sh
}
command="curl -fsSL $from/install.sh | sh"
echo "$command"
try install as_a_person
printf '%s\n' "$said"
[[ "$said" != *"checks the release"* ]] || fail install

command="weft --version"
said=$(HOME="$tmp/home" "$tmp/home/.local/bin/weft" --version 2>&1) || fail version
[ "$said" = "weft $version" ] || fail version "$said, not weft $version"

fetch signature "$sums"
fetch signature "$sums.sig"
# An openssl that can check one, which macOS's own cannot, shown by one it makes itself.
openssl=''
for each in openssl /opt/homebrew/opt/openssl@3/bin/openssl /usr/local/opt/openssl@3/bin/openssl; do
  if "$each" genpkey -algorithm ed25519 -out "$tmp/own.pem" 2>/dev/null &&
    "$each" pkeyutl -sign -rawin -inkey "$tmp/own.pem" -in "$tmp/$sums" -out "$tmp/own.sig" 2>/dev/null; then
    openssl=$each
    break
  fi
done
command="openssl pkeyutl -verify of $sums"
[ -n "$openssl" ] || fail signature "no openssl here can (macOS's own cannot, Homebrew's openssl@3 can)"
# A raw Ed25519 public key after the header that says it is one.
# shellcheck disable=SC2059 # the format is the key's bytes, each written \xNN, checked to be hex above
printf "$(sed 's/../\\x&/g' <<<"302a300506032b6570032100$key")" >"$tmp/key.der"
said=$("$openssl" pkeyutl -verify -pubin -keyform DER -inkey "$tmp/key.der" -rawin -in "$tmp/$sums" \
  -sigfile "$tmp/$sums.sig" 2>&1) || fail signature "$said: not signed with WEFT_RELEASE_PUBLIC_KEY"
echo "$sums is signed with Weft's release key"

digest() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d ' ' -f 1; }
count=0
while read -r sum file; do
  fetch files "$file"
  actual=$(digest "$tmp/$file")
  [ "$actual" = "$sum" ] || fail files "$file does not match its $sums ($actual, not $sum)"
  echo "$file matches"
  count=$((count + 1))
done <"$tmp/$sums"
echo "try-release: weft $version installs from $from, and its $sums and the files it names ($count) are as they were signed"
