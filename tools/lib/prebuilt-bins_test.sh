#!/usr/bin/env bash
# Smoke check for tools/lib/prebuilt-bins.sh (decision 0214): --also names are required on the
# WEFT_BIN_DIR path, not only when building locally.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=tools/lib/prebuilt-bins.sh
. "$ROOT/tools/lib/prebuilt-bins.sh"

fail() { echo "prebuilt-bins_test: $*" >&2; exit 1; }

dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
touch "$dir/weft-control-plane" "$dir/weft-agent" "$dir/weft"
chmod 0755 "$dir/weft-control-plane" "$dir/weft-agent" "$dir/weft"

# Missing --also binary on the prebuilt path must fail (the bug this holds).
WEFT_BIN_DIR=$dir
if out=$(weft_release_bins --also weft-load -- weft-control-plane weft-agent weft 2>&1); then
  fail "expected missing weft-load to fail, got: $out"
fi
printf '%s\n' "$out" | grep -q 'missing executable weft-load' || fail "stderr did not name weft-load: $out"

# Present --also binary passes and prints the directory.
touch "$dir/weft-load" && chmod 0755 "$dir/weft-load"
got=$(weft_release_bins --also weft-load -- weft-control-plane weft-agent weft 2>/dev/null) || fail "expected success with weft-load present"
[ "$got" = "$dir" ] || fail "expected bin dir $dir, got $got"

# Primary bins alone still work with no --also.
got=$(weft_release_bins weft-control-plane weft-agent weft 2>/dev/null) || fail "expected success without --also"
[ "$got" = "$dir" ] || fail "expected bin dir $dir, got $got"

echo "prebuilt-bins_test: ok"
