#!/bin/bash
# releases.sh <tree> <out> [<a release before's four programs>]: <tree> as two releases, 0.2.0 and 0.2.1, packed and
# signed as the Release workflow does, with a key made here that stands for Weft's: what the `installs` area puts on a
# server (WALK_RELEASES=<out>). Two builds of its own, so it takes minutes; <tree>'s own debug programs are put back.
#
#   <out>/bin/<version>   the programs            <out>/www/v<version>   what a server downloads
#
# Beside them: 0.2.2, signed with another key; 0.2.3, whose archive is not the one its sums name; 0.2.4, with no
# signature; and, given the programs of the release before, 0.1.0, signed with nothing, as `main` was built by hand.
set -euo pipefail
TREE=$(cd "$1" && pwd); mkdir -p "$2"; OUT=$(cd "$2" && pwd); BEFORE=${3:-}
CARGO=${WALK_CARGO:-cargo}
umask 022
for key in weft other; do [ -f "$OUT/$key.pem" ] || (umask 077; openssl genpkey -algorithm ed25519 -out "$OUT/$key.pem"); done
PUB=$(openssl pkey -in "$OUT/weft.pem" -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n')
echo "$PUB" > "$OUT/weft.pub"
D=$TREE/target/debug
ALL="weft weft-agent weft-router weft-control-plane"
mkdir -p "$OUT/bin/plain" && for b in $ALL; do cp -p "$D/$b" "$OUT/bin/plain/"; done
back() { for b in $ALL; do cp -p "$OUT/bin/plain/$b" "$D/"; done; }
trap back EXIT
build() { # <version> <package>...
  local version=$1 b; shift
  (cd "$TREE" && WEFT_VERSION=$version WEFT_RELEASE_PUBLIC_KEY=$PUB $CARGO build "${@/#/-p}")
  mkdir -p "$OUT/bin/$version"
  for b in $ALL; do cp "$D/$b" "$OUT/bin/$version/"; strip "$OUT/bin/$version/$b"; done
}
build 0.2.0 weft-control-plane weft-agent weft-router weft-cli
build 0.2.1 weft-agent weft-router
TARGET=$(uname -m)-unknown-linux-musl
pack() { # <archive> <folder> <file>...
  tar --sort=name --owner=0 --group=0 --numeric-owner -C "$2" -czf "$1" "${@:3}"
}
publish() { # <version> <programs> <key>
  local out=$OUT/www/v$1 fill="s|@WEFT_VERSION@|$1|g; s|@WEFT_RELEASE_PUBLIC_KEY@|$PUB|g"
  mkdir -p "$out"
  pack "$out/weft-$1-$TARGET.tar.gz" "$2" weft-agent weft-router
  (rm -rf "$OUT/cp" && mkdir "$OUT/cp" && cp "$2/weft-control-plane" "$2/weft" "$OUT/cp/" && cp -r "$TREE/web/dashboard/out" "$OUT/cp/dashboard")
  pack "$out/weft-control-plane-$1-$TARGET.tar.gz" "$OUT/cp" weft-control-plane weft dashboard
  pack "$out/weft-cli-$1-$TARGET.tar.gz" "$2" weft
  sed "$fill" "$TREE/install/cli.sh" > "$out/install.sh"
  sed "$fill" "$TREE/install/self-host.sh" > "$out/self-host.sh"
  (cd "$out" && sha256sum -- *.tar.gz > SHA256SUMS)
  [ -z "$3" ] || openssl pkeyutl -sign -inkey "$OUT/$3.pem" -rawin -in "$out/SHA256SUMS" -out "$out/SHA256SUMS.sig"
}
publish 0.2.0 "$OUT/bin/0.2.0" weft
publish 0.2.1 "$OUT/bin/0.2.1" weft
publish 0.2.2 "$OUT/bin/0.2.1" other
publish 0.2.3 "$OUT/bin/0.2.1" weft
for f in "$OUT"/www/v0.2.3/*.tar.gz; do printf x >> "$f"; done
publish 0.2.4 "$OUT/bin/0.2.1" ""
if [ -n "$BEFORE" ]; then mkdir -p "$OUT/bin/0.1.0" && cp "$BEFORE"/weft* "$OUT/bin/0.1.0/" && publish 0.1.0 "$OUT/bin/0.1.0" ""; fi
rm -rf "$OUT/cp"
echo "releases in $OUT: $(ls "$OUT/www" | tr '\n' ' ')"
