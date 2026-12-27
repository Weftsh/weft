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
# Needs gh (with GH_TOKEN), jq, curl and sha256sum. To try it away from GitHub: WEFT_PINS_RELEASES names a folder of
# the API's pages (releases-1.json, releases-2.json, ...), WEFT_PINS_SUMS the file to hold them to, and
# WEFT_PINS_DOWNLOADS, where it is wanted, where the archives are in place of https://github.com. A trial has the first
# two; any of the three without them is refused, as what GitHub serves is held to zola.sums and to nothing else.
set -euo pipefail

if [ -n "${WEFT_PINS_SUMS:-}${WEFT_PINS_RELEASES:-}${WEFT_PINS_DOWNLOADS:-}" ] &&
    { [ -z "${WEFT_PINS_SUMS:-}" ] || [ -z "${WEFT_PINS_RELEASES:-}" ]; }; then
    echo "WEFT_PINS_* is for a trial, which sets both WEFT_PINS_SUMS and WEFT_PINS_RELEASES: unset what is left of it" >&2
    exit 2
fi

here=$(cd "$(dirname "$0")/.." && pwd)
sums_file=${WEFT_PINS_SUMS:-$here/crates/adapters/toolchains/src/zola.sums}
downloads=${WEFT_PINS_DOWNLOADS:-https://github.com}
repository=getzola/zola
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

page() {
    if [ -n "${WEFT_PINS_RELEASES:-}" ]; then
        cat "$WEFT_PINS_RELEASES/releases-$1.json" 2>/dev/null || echo '[]'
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
