#!/usr/bin/env bash
# The sums tools/program-pins.sh holds Zola's archives to: the repository's whenever GitHub is asked, whatever a shell has
# set (issues 1473 and 1492), and a file of the test's own only with `--try`. Run by `cargo xtask check` and by hand.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "program-pins_test: $*" >&2; exit 1; }

# A gh and a curl that say they were asked: nothing here goes out. GitHub's releases are the test's. A Mac may lack sha256sum.
mkdir "$tmp/bin" "$tmp/pages"
archive=zola-v0.5.0-x86_64-unknown-linux-gnu.tar.gz
printf '[{"draft": false, "tag_name": "v0.5.0", "assets": [{"name": "%s"}]}]\n' "$archive" >"$tmp/pages/releases-1.json"
printf '#!/bin/sh\necho "gh $*" >>"%s/asked"\ncase "$2" in *"&page=1") cat "%s/pages/releases-1.json" ;; *) echo "[]" ;; esac\n' \
  "$tmp" "$tmp" >"$tmp/bin/gh"
# shellcheck disable=SC2016
printf '#!/bin/sh\necho "curl $*" >>"%s/asked"\nwhile [ "$1" != -o ]; do shift; done\necho an archive >"$2"\n' "$tmp" >"$tmp/bin/curl"
chmod +x "$tmp/bin/gh" "$tmp/bin/curl"
if ! command -v sha256sum >/dev/null; then
  printf '#!/bin/sh\nexec shasum -a 256 "$@"\n' >"$tmp/bin/sha256sum"
  chmod +x "$tmp/bin/sha256sum"
fi
pins() { PATH="$tmp/bin:$PATH" bash "$root/tools/program-pins.sh" "$@" 2>&1; } # <word>...
sum=$(echo an archive | PATH="$tmp/bin:$PATH" sha256sum | cut -d' ' -f1)

# Without --try GitHub is asked and zola.sums is what it is held to, though a file with the right sum is named: the
# archive is the only one GitHub serves here, so each one that zola.sums pins is missing.
echo "$sum  $archive" >"$tmp/sums"
pinned=$(grep -Ev '^[[:space:]]*(#|$)' "$root/crates/adapters/toolchains/src/zola.sums" | head -1)
[ -n "$pinned" ] || fail "zola.sums pins nothing"
sums=WEFT_PINS_SUMS="$tmp/sums" releases=WEFT_PINS_RELEASES="$tmp/pages" downloads=WEFT_PINS_DOWNLOADS="file://$tmp"
unmoved() { # <variable>=<value>...
  rm -f "$tmp/asked"
  if said=$(export "$@" && pins); then fail "passed with $*: $said"; fi
  grep -qxF -- "-$pinned" <<<"$said" || fail "is not held to zola.sums with $*: $said"
  grep -q '^gh api repos/getzola/zola/releases' "$tmp/asked" || fail "does not ask GitHub with $*: $(cat "$tmp/asked")"
  grep -q "^curl .* https://github.com/getzola/zola/releases/download/v0.5.0/$archive\$" "$tmp/asked" ||
    fail "does not fetch from GitHub with $*: $(cat "$tmp/asked")"
}
unmoved "$sums"
unmoved "$sums" WEFT_PINS_RELEASES=
unmoved "$releases"
unmoved "$downloads"
unmoved "$sums" "$downloads"
unmoved "$releases" "$downloads"
unmoved "$sums" "$releases"
unmoved "$sums" "$releases" "$downloads"

# Words that make no trial: refused with the usage, before anything is fetched.
rm -f "$tmp/asked"
refused() { # <word>...
  if said=$(pins "$@"); then fail "passed with the words '$*': $said"; fi
  grep -q '^usage: tools/program-pins.sh \[--try ' <<<"$said" || fail "does not say how it is used with '$*': $said"
  [ ! -e "$tmp/asked" ] || fail "fetched before it refused '$*': $(cat "$tmp/asked")"
}
refused --try
refused --try "$tmp/pages"
refused --try "$tmp/pages" "$tmp/sums" "file://$tmp" more
refused --try "$tmp/pages" "$tmp/gone"
refused --try "$tmp/gone" "$tmp/sums"
refused "$tmp/pages" "$tmp/sums"
refused --part

# With --try it is held to the file it is given: one that pins nothing, the right sum, a wrong one, and one it lacks.
: >"$tmp/sums"
trial=(--try "$tmp/pages" "$tmp/sums")
said=$(pins "${trial[@]}") || fail "a file that pins nothing: $said"
grep -qx "$sum  $archive" <<<"$said" || fail "does not print the line to add: $said"
echo "$sum  $archive" >"$tmp/sums"
said=$(pins "${trial[@]}") || fail "the right sum: $said"
grep -q ' https://github.com/' "$tmp/asked" || fail "does not fetch from GitHub: $(cat "$tmp/asked")"
said=$(pins "${trial[@]}" "file://$tmp/served") || fail "the right sum of an archive that is elsewhere: $said"
grep -q " file://$tmp/served/getzola/zola/releases/download/v0.5.0/$archive\$" "$tmp/asked" ||
  fail "does not fetch from where it is told: $(cat "$tmp/asked")"
echo "${sum//[0-9]/a}  $archive" >"$tmp/sums"
if said=$(pins "${trial[@]}"); then fail "took a wrong sum: $said"; fi
grep -q 'differs from what GitHub serves' <<<"$said" || fail "does not say that the sum differs: $said"
echo "$sum  another-$archive" >"$tmp/sums"
if said=$(pins "${trial[@]}"); then fail "took a file that lacks the archive's sum: $said"; fi
grep -qx "+$sum  $archive" <<<"$said" || fail "does not name the sum that is missing: $said"
! grep -q '^gh' "$tmp/asked" || fail "asked GitHub for releases it was given: $(cat "$tmp/asked")"
echo "program-pins_test: ok"
