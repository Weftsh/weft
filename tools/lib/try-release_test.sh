#!/usr/bin/env bash
# try-release.sh against releases this makes in a folder of its own: packed as release.yml packs one, signed with a key
# made here, and spoiled in one way a case. Needs no network. Run by `cargo xtask check` and by hand.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "${tmp:?}"' EXIT
mkdir -p "$tmp/bin" "$tmp/stage" "$tmp/TMP"
real=$(command -v curl)
export TMPDIR="$tmp/TMP" SYSTEM=Linux FAILS="$tmp/fails" CALLS="$tmp/calls" CLOCK="$tmp/clock"
unset WEFT_VERSION WEFT_INSTALL_DIR GITHUB_ACTIONS

case=setup said=
fail() { printf 'try-release_test: %s: %s\n%s\n' "$case" "$1" "$said" >&2; exit 1; }

# An openssl that signs with Ed25519, which macOS's own does not.
for openssl in openssl /opt/homebrew/opt/openssl@3/bin/openssl /usr/local/opt/openssl@3/bin/openssl ""; do
  [ -n "$openssl" ] || fail "no openssl here makes an Ed25519 key (Homebrew's openssl@3 does)"
  ! "$openssl" genpkey -algorithm ed25519 -out "$tmp/weft.pem" 2>/dev/null || break
done
"$openssl" genpkey -algorithm ed25519 -out "$tmp/other.pem"
public_of() { "$openssl" pkey -in "$tmp/$1.pem" -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n'; }
weft=$(public_of weft) other=$(public_of other)

# The system each case is on, whichever this is; a curl that fails once at each address in $FAILS; and a
# clock that only `sleep` moves, so that nothing waits and a busy machine tries as often as a quiet one.
cat >"$tmp/bin/uname" <<'STUB'
#!/bin/sh
case "$SYSTEM$1" in Linux-m) echo x86_64 ;; Darwin-m) echo arm64 ;; *) echo "$SYSTEM" ;; esac
STUB
cat >"$tmp/bin/curl" <<STUB
#!/usr/bin/env bash
echo "\$*" >>"\$CALLS"
while read -r part; do
  case "\$*" in *"\$part"*)
    grep -vxF -- "\$part" "\$FAILS" >"\$FAILS.left" || true
    mv "\$FAILS.left" "\$FAILS"
    echo "curl: (56) Recv failure: Connection reset by peer" >&2
    exit 56 ;;
  esac
done <"\$FAILS"
exec "$real" "\$@"
STUB
printf '#!/bin/sh\necho $(($(cat "$CLOCK") + $1)) >"$CLOCK"\n' >"$tmp/bin/sleep"
printf '#!/bin/sh\ncat "$CLOCK"\n' >"$tmp/bin/date"
echo 0 >"$CLOCK"
chmod +x "$tmp/bin/"*
export PATH="$tmp/bin:$PATH"

sum() { if command -v sha256sum >/dev/null; then sha256sum -- "$@"; else shasum -a 256 -- "$@"; fi; }
sign() { "$openssl" pkeyutl -sign -rawin -inkey "$tmp/$2.pem" -in "$1" -out "$1.sig"; } # <file> <key>
seal() { # [<key>]: sums and signatures of what the release holds now, as `pack`, `sign` and `publish-macos` make them
  (cd "$release" && sum install.sh self-host.sh weft-cli-*-linux-musl.tar.gz >SHA256SUMS &&
    sum weft-cli-*-apple-darwin.tar.gz >SHA256SUMS.macos)
  sign "$release/SHA256SUMS" "${1:-weft}"
  sign "$release/SHA256SUMS.macos" "${1:-weft}"
}
pack() { # <what its program answers>
  printf '#!/bin/sh\necho "%s"\n' "$1" >"$tmp/stage/weft"
  chmod +x "$tmp/stage/weft"
  for each in x86_64-unknown-linux-musl aarch64-unknown-linux-musl aarch64-apple-darwin; do
    tar -czf "$release/weft-cli-$version-$each.tar.gz" -C "$tmp/stage" weft
  done
}
script() { # <the key it holds> [<the release before, which had a Mac build>]
  sed "s/@WEFT_VERSION@/$version/; s/@WEFT_RELEASE_PUBLIC_KEY@/$1/; s/@WEFT_VERSION_BEFORE@/${2:-}/" \
    "$here/../../install/cli.sh" >"$release/install.sh"
}
make() { # <version>: a good release of it, in $release, and the latest
  version=$1 release="$tmp/github/download/v$1"
  mkdir -p "$release" "$tmp/github/latest"
  echo "# installs Weft itself" >"$release/self-host.sh"
  script "$weft"
  pack "weft $1"
  seal
  ln -sfn "$release" "$tmp/github/latest/download"
}
begin() { case=$1; rm -rf "${tmp:?}/github"; : >"$FAILS"; : >"$CALLS"; make 1.2.3; }
ends() { # <exit status> [<argument>]...: what it said is in $said, its last line in $last
  local code=0 want=$1
  shift
  said=$(WEFT_RELEASES_URL="file://$tmp/github/download" WEFT_RELEASE_PUBLIC_KEY="${KEY-$weft}" \
    TRY_RELEASE_SECONDS="${FOR-0}" bash "$here/try-release.sh" "$@" 2>&1) || code=$?
  last=${said##*$'\n'}
  [ "$code" = "$want" ] || fail "it ended in $code, not $want"
  [ -z "$(ls -A "$TMPDIR")" ] || fail "it left something behind: $(ls -A "$TMPDIR")"
}
names() { for part; do grep -qF -- "$part" <<<"$last" || fail "its last line does not say: $part"; done; }

for SYSTEM in Linux Darwin; do
  sums=SHA256SUMS archive=weft-cli-1.2.3-x86_64-unknown-linux-musl.tar.gz
  [ "$SYSTEM" = Linux ] || sums=SHA256SUMS.macos archive=weft-cli-1.2.3-aarch64-apple-darwin.tar.gz

  begin "$SYSTEM: a good release"
  ends 0 1.2.3
  names "weft 1.2.3"
  grep -qF "download/v1.2.3/install.sh" "$CALLS" || fail "it did not take the version's own installer"
  : >"$CALLS"
  ends 0 1.2.3 --latest
  grep -qF "latest/download/install.sh" "$CALLS" || fail "it did not take the installer the documents name"
  # The caller's own words to install.sh are not a person's.
  WEFT_VERSION=9.9.9 ends 0 1.2.3

  case="$SYSTEM: a changed archive"
  printf x >>"$release/$archive"
  ends 1 1.2.3
  names "install: curl -fsSL" "$archive does not match its $sums"

  begin "$SYSTEM: changed sums"
  printf '%064d  more\n' 0 >>"$release/$sums"
  ends 1 1.2.3
  names "install: " "$sums is not signed with Weft's release key"

  begin "$SYSTEM: signed by another key"
  seal other
  ends 1 1.2.3
  names "install: " "$sums is not signed with Weft's release key"

  begin "$SYSTEM: signed by another key, which its installer holds"
  script "$other"
  seal other
  ends 1 1.2.3
  names "signature: " "pkeyutl -verify" "$sums" "not signed with WEFT_RELEASE_PUBLIC_KEY"

  begin "$SYSTEM: an installer that holds another key"
  script "$other"
  seal
  ends 1 1.2.3
  names "install: " "$sums is not signed with Weft's release key"

  begin "$SYSTEM: an installer without a key"
  script "@WEFT_RELEASE_PUBLIC_KEY@"
  seal
  ends 1 1.2.3
  names "install: " "without Weft's release key"

  begin "$SYSTEM: an installer that finds no openssl to check with"
  sed 's/for each in openssl .*; do/for each in false; do/' "$release/install.sh" >"$tmp/blind"
  ! cmp -s "$tmp/blind" "$release/install.sh" || fail "install/cli.sh looks for openssl in another way now"
  cp "$tmp/blind" "$release/install.sh"
  seal
  ends 1 1.2.3
  names "install: " "$sums alone checks the release"

  begin "$SYSTEM: no archive"
  rm "${release:?}/${archive:?}"
  ends 1 1.2.3
  names "install: " "no $archive in"

  begin "$SYSTEM: a program that answers another version"
  pack "weft 1.2.2"
  seal
  ends 1 1.2.3
  names "version: " "weft --version: weft 1.2.2, not weft 1.2.3"

  begin "$SYSTEM: another version is the latest"
  make 1.2.4
  ends 1 1.2.3 --latest
  names "version: " "weft 1.2.4, not weft 1.2.3"
  ends 0 1.2.3

  begin "$SYSTEM: downloads that fail once"
  # The installer, what it takes itself, and the sums as the script takes them after it.
  printf '%s\n' install.sh "$archive" "$sums -o" "$sums.sig" "$sums --connect-timeout" >"$FAILS"
  FOR=60 ends 0 1.2.3
  [ ! -s "$FAILS" ] || fail "these never failed: $(cat "$FAILS")"
done

SYSTEM=Darwin archive=weft-cli-1.2.3-aarch64-apple-darwin.tar.gz
# As every release is once one before it had a Mac build: its installer takes that one while its own is not there.
begin "Darwin: no archive, and an installer that takes the release before"
make 1.2.2
make 1.2.3
script "$weft" 1.2.2
seal
ends 0 1.2.3
rm "${release:?}/$archive"
: >"$CALLS"
FOR=10 ends 1 1.2.3
names "install: curl -fsSL" "weft 1.2.3 has no Mac build yet"
[ "$(grep -c "v1.2.3/install.sh" "$CALLS")" = 3 ] || fail "it was not tried again for as long as it was told"

SYSTEM=Linux
begin "a file no installer takes is missing"
rm "${release:?}/self-host.sh"
ends 1 1.2.3
names "files: curl -fsSL" "v1.2.3/self-host.sh" "curl: (37)"
begin "a file no installer takes is changed"
echo more >>"$release/self-host.sh"
ends 1 1.2.3
names "files: " "self-host.sh does not match its SHA256SUMS"
case="no such version, for as long as it is tried"
: >"$CALLS"
FOR=10 ends 1 1.2.9
[ "$(wc -l <"$CALLS")" -eq 3 ] || fail "it was not tried at 0, 5 and 10 seconds"
names "install: curl -fsSL" "v1.2.9/install.sh" "curl: (37)"

case="nothing to check with"
KEY="" ends 1 1.2.3
names "WEFT_RELEASE_PUBLIC_KEY"
case="no version"
ends 1 v1.2.3
names "usage: "
