#!/usr/bin/env bash
# Extends a signed release's SHA256SUMS with new files already in the folder, then re-signs
# (decision 0216). Keeps every hash that was already listed for its name, so weft-agent's
# check of a Linux archive against the first publish stays valid after macOS CLI assets land.
# Usage: tools/release/extend-sums.sh <dist-dir> <signing-key.pem> <public-key-hex>
set -euo pipefail

dir=${1:?usage: tools/release/extend-sums.sh <dist-dir> <signing-key.pem> <public-key-hex>}
key=${2:?}
public_hex=${3:?}

cd "$dir"
[ -f SHA256SUMS ] || {
  echo "extend-sums: SHA256SUMS is missing in $dir" >&2
  exit 1
}
[ -f SHA256SUMS.sig ] || {
  echo "extend-sums: SHA256SUMS.sig is missing in $dir" >&2
  exit 1
}

echo "$public_hex" | grep -Eq '^[0-9A-Fa-f]{64}$' || {
  echo "extend-sums: public key must be 64 hex digits" >&2
  exit 1
}

keys="$(mktemp -d)"
trap 'rm -rf "$keys"' EXIT

# A raw Ed25519 public key after the SPKI header that says it is one (same encoding as release.yml).
# shellcheck disable=SC2059 # the format is the key's bytes, each written \xNN, checked to be hex above
printf "$(sed 's/../\\x&/g' <<< "302a300506032b6570032100$public_hex")" |
  openssl pkey -pubin -inform DER -out "$keys/public.pem"
openssl pkeyutl -verify -pubin -inkey "$keys/public.pem" -rawin -in SHA256SUMS -sigfile SHA256SUMS.sig

# Snapshot each name's hash before we touch the file: those bytes must not change.
cp SHA256SUMS "$keys/before"
listed="$(awk '{ name=$2; sub(/^\*/,"",name); print name }' SHA256SUMS)"
new=""
for f in *; do
  case "$f" in
    # NOTES.md is rehearsal-only beside the packed files; never a release asset (decision 0216).
    SHA256SUMS | SHA256SUMS.sig | NOTES.md) continue ;;
  esac
  [ -f "$f" ] || continue
  echo "$listed" | grep -qxF "$f" && continue
  new="$new $f"
done
new=${new# }
[ -n "$new" ] || {
  echo "extend-sums: nothing new to add under $dir" >&2
  exit 1
}

# shellcheck disable=SC2086 # new is several file names on purpose
sha256sum -- $new >> SHA256SUMS
LC_ALL=C sort -k2,2 -o SHA256SUMS SHA256SUMS

# Every name that was already listed still has the same hash.
while read -r hash name; do
  name=${name#\*}
  now="$(awk -v n="$name" '$2 == n || $2 == "*" n { print $1; exit }' SHA256SUMS)"
  [ "$now" = "$hash" ] || {
    echo "extend-sums: hash for $name changed ($now, not $hash)" >&2
    exit 1
  }
done < "$keys/before"

public_of() { openssl pkey -in "$1" -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n'; }
public="$(public_of "$key")"
[ "$public" = "$(printf '%s' "$public_hex" | tr 'A-F' 'a-f')" ] || {
  echo "extend-sums: signing key is not the public half $public_hex" >&2
  exit 1
}
openssl pkeyutl -sign -inkey "$key" -rawin -in SHA256SUMS -out SHA256SUMS.sig
openssl pkeyutl -verify -pubin -inkey "$keys/public.pem" -rawin -in SHA256SUMS -sigfile SHA256SUMS.sig
sha256sum -c SHA256SUMS
