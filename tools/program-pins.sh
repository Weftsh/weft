#!/usr/bin/env bash
# The sums Weft pins of Zola's release archives (decision 0157): Zola publishes no sums, and GitHub keeps a digest only
# of assets uploaded since June 2025, so an agent checks an older release's archive against a sum in
# crates/adapters/toolchains/src/zola.sums. This reads every release of getzola/zola from GitHub's API, takes each
# Linux archive an agent would fetch (x86_64 and aarch64) whose asset GitHub keeps no digest of, and sums the asset
# GitHub serves, at the address the agent fetches it from.
#
#   tools/program-pins.sh
#
# Fails on any sum that differs from zola.sums, on an archive zola.sums pins that GitHub no longer serves, and on one
# it lacks. While zola.sums pins nothing, it prints the lines to put there and passes: they come only from this, run
# on a GitHub runner by the heavy suite `pins`, never written by hand.
#
# Needs gh (with GH_TOKEN), jq, curl and sha256sum. To try it away from GitHub:
#
#   tools/program-pins.sh --try <folder of releases-N.json> <file of sums> [<where the archives are>]
#
# reads the API's pages (releases-1.json, releases-2.json, ...) from the folder, holds them to that file in place of
# zola.sums, and takes the archives from there in place of https://github.com. No variable does any of it: one left set in
# a shell would make this pass on something else than what GitHub serves.
set -euo pipefail

here=$(cd "$(dirname "$0")/.." && pwd)
sums_file=$here/crates/adapters/toolchains/src/zola.sums
downloads=https://github.com
pages=
if [ $# -gt 0 ]; then
    if [ "$1" != --try ] || [ $# -lt 3 ] || [ $# -gt 4 ] || [ ! -d "$2" ] || [ ! -f "$3" ]; then
        echo "usage: tools/program-pins.sh [--try <folder of releases-N.json> <file of sums> [<where the archives are>]]" >&2
        exit 2
    fi
    pages=$2 sums_file=$3 downloads=${4:-$downloads}
fi
repository=getzola/zola
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

page() {
    if [ -n "$pages" ]; then
        cat "$pages/releases-$1.json" 2>/dev/null || echo '[]'
    else
        gh api "repos/$repository/releases?per_page=100&page=$1"
    fi
}

# Every Linux archive an agent takes, as `<tag> <archive> <digest>`, the digest empty where GitHub keeps none.
: > "$work/assets.tsv"
for n in $(seq 1 30); do
    page "$n" > "$work/page.json"
    [ "$(jq 'length' "$work/page.json")" -gt 0 ] || break
    jq -r '.[] | select(.draft | not) | .tag_name as $tag
        | select($tag | test("^v[0-9]+\\.[0-9]+\\.[0-9]+$"))
        | .assets[]
        | select(.name == "zola-\($tag)-x86_64-unknown-linux-gnu.tar.gz"
            or .name == "zola-\($tag)-aarch64-unknown-linux-gnu.tar.gz")
        | [$tag, .name, (.digest // "")] | @tsv' "$work/page.json" >> "$work/assets.tsv"
done
[ -s "$work/assets.tsv" ] || { echo "GitHub listed no release of $repository with a Linux archive" >&2; exit 1; }

: > "$work/computed"
digested=0
while IFS=$'\t' read -r tag archive digest; do
    if [ -n "$digest" ]; then
        digested=$((digested + 1))
        continue
    fi
    if ! curl -fsSL --retry 3 -o "$work/archive" "$downloads/$repository/releases/download/$tag/$archive"; then
        echo "GitHub lists $archive in $tag but would not serve it" >&2
        exit 1
    fi
    printf '%s  %s\n' "$(sha256sum "$work/archive" | cut -d' ' -f1)" "$archive" >> "$work/computed"
done < "$work/assets.tsv"
sort -k2,2V -o "$work/computed" "$work/computed"

grep -Ev '^[[:space:]]*(#|$)' "$sums_file" | sort -k2,2V > "$work/pinned" || true
echo "$(wc -l < "$work/computed") archives GitHub keeps no digest of; $digested it does"
if [ ! -s "$work/pinned" ]; then
    echo "zola.sums pins nothing yet. The lines to add to it:"
    cat "$work/computed"
    exit 0
fi
if ! diff -u --label zola.sums --label 'as GitHub serves them' "$work/pinned" "$work/computed"; then
    echo "zola.sums differs from what GitHub serves: a pinned archive changed, went, or is missing (lines above)" >&2
    exit 1
fi
echo "Every archive zola.sums pins is as GitHub serves it"
