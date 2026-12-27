#!/usr/bin/env bash
# What `tools/conformance-test.sh --judge` holds results to: tools/conformance/deployed.txt and no other file, so that a
# variable left set never lets a drop in the pass rate through to a release (issue 1473). Run by `cargo xtask check` and
# by hand.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "conformance-judge_test: $*" >&2; exit 1; }
: >"$tmp/empty"
judge() { # <results>: with a list of what deployed that names nothing
  env WEFT_CONFORMANCE_DIR="$tmp/out" CONFORMANCE_DEPLOYED="$tmp/empty" \
    bash "$root/tools/conformance-test.sh" --judge "$1" 2>&1
}

# Every listed entry deployed: content.
grep -Ev '^(#|$)' "$root/tools/conformance/deployed.txt" | awk '{ print $0 "\tdeployed\t200" }' >"$tmp/all.tsv"
[ "$(wc -l <"$tmp/all.tsv")" -gt 1 ] || fail "deployed.txt lists nothing to try this with"
said=$(judge "$tmp/all.tsv") || fail "not content with every listed entry deployed: $said"

# The first of them gone from the results, then there and not deployed.
first=$(head -1 "$tmp/all.tsv" | cut -f1)
sed 1d "$tmp/all.tsv" >"$tmp/gone.tsv"
{ printf '%s\tfailed\t-\tits build failed\n' "$first"; cat "$tmp/gone.tsv"; } >"$tmp/dropped.tsv"
for what in GONE:gone DROPPED:dropped; do
  status=0
  said=$(judge "$tmp/${what#*:}.tsv") || status=$?
  [ "$status" = 1 ] || fail "ended $status, not 1, with $first ${what#*:}: $said"
  grep -qF "${what%:*}: $first " <<<"$said" || fail "does not name $first as ${what#*:}: $said"
done
echo "conformance-judge_test: ok"
