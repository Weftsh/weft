#!/usr/bin/env bash
# The sums tools/program-pins.sh holds Zola's archives to: the repository's whenever GitHub is asked, so that a
# WEFT_PINS_* left set never makes the suite `pins` pass on something else (issue 1473). Run by `cargo xtask check` and by
# hand.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "program-pins_test: $*" >&2; exit 1; }

# A gh and a curl that say they were asked: nothing here goes out. A Mac may lack sha256sum.
mkdir "$tmp/bin" "$tmp/pages"
printf '#!/bin/sh\necho "gh $*" >>"%s/asked"\necho "[]"\n' "$tmp" >"$tmp/bin/gh"
# shellcheck disable=SC2016
printf '#!/bin/sh\necho "curl $*" >>"%s/asked"\nwhile [ "$1" != -o ]; do shift; done\necho an archive >"$2"\n' "$tmp" >"$tmp/bin/curl"
chmod +x "$tmp/bin/gh" "$tmp/bin/curl"
if ! command -v sha256sum >/dev/null; then
  printf '#!/bin/sh\nexec shasum -a 256 "$@"\n' >"$tmp/bin/sha256sum"
  chmod +x "$tmp/bin/sha256sum"
fi
pins() { env PATH="$tmp/bin:$PATH" "$@" bash "$root/tools/program-pins.sh" 2>&1; } # <variable>=<value>...

# A trial setting without the two that make a trial: refused, by name, before anything is fetched.
: >"$tmp/sums"
sums=WEFT_PINS_SUMS="$tmp/sums" releases=WEFT_PINS_RELEASES="$tmp/pages" downloads=WEFT_PINS_DOWNLOADS="file://$tmp"
refused() { # <variable>=<value>...
  if said=$(pins "$@"); then fail "passed with only $*: $said"; fi
  grep -q 'WEFT_PINS_SUMS.*WEFT_PINS_RELEASES' <<<"$said" || fail "does not say why it refuses $*: $said"
  [ ! -e "$tmp/asked" ] || fail "fetched before it refused $*: $(cat "$tmp/asked")"
}
refused "$sums"
refused "$sums" WEFT_PINS_RELEASES=
refused "$releases"
refused "$downloads"
refused "$sums" "$downloads"
refused "$releases" "$downloads"

# With releases of the test's own it is held to that file: one that pins nothing, the right sum, and a wrong one.
archive=zola-v0.5.0-x86_64-unknown-linux-gnu.tar.gz
printf '[{"draft": false, "tag_name": "v0.5.0", "assets": [{"name": "%s"}]}]\n' "$archive" >"$tmp/pages/releases-1.json"
both=("$sums" "$releases")
said=$(pins "${both[@]}") || fail "a file that pins nothing: $said"
sum=$(echo an archive | PATH="$tmp/bin:$PATH" sha256sum | cut -d' ' -f1)
grep -qx "$sum  $archive" <<<"$said" || fail "does not print the line to add: $said"
echo "$sum  $archive" >"$tmp/sums"
said=$(pins "${both[@]}") || fail "the right sum: $said"
echo "${sum//[0-9]/a}  $archive" >"$tmp/sums"
if said=$(pins "${both[@]}"); then fail "took a wrong sum: $said"; fi
grep -q 'differs from what GitHub serves' <<<"$said" || fail "does not say that the sum differs: $said"
! grep -q '^gh' "$tmp/asked" || fail "asked GitHub for releases it was given: $(cat "$tmp/asked")"
echo "program-pins_test: ok"
