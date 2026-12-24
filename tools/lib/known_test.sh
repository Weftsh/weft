#!/usr/bin/env bash
# tools/known.sh prints the known fixes that hold every word given, whole. A Mac's awk refuses a value of `-v` with a line
# break in it, so two words found nothing there (issue 577). Run by `cargo xtask check` and by hand.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "known_test: $1" >&2; exit 1; }

mkdir -p "$tmp/tools" "$tmp/docs/working"
cp "$root/tools/known.sh" "$tmp/tools/"
cat >"$tmp/docs/working/known-fixes.md" <<'FIXES'
# Known fixes

- **Pasta says permission denied**: give it
  a folder of its own.
- **Pasta is not found**: install `passt`.
- **Address already
  in use**: C:\new holds the port.
FIXES
known() { bash "$tmp/tools/known.sh" "$@" 2>&1; }

[ "$(known pasta Permission)" = "- **Pasta says permission denied**: give it
  a folder of its own." ] || fail "two words: $(known pasta Permission)"
[ "$(known pasta | grep -c '^- ')" = 2 ] || fail "one word: $(known pasta)"
known 'address already in use' port | grep -q 'holds the port' || fail "words over two lines: $(known 'address already in use' port)"
known 'c:\new' | grep -q 'holds the port' || fail "a backslash is one: $(known 'c:\new')"
if said=$(known pasta port); then fail "no fix holds both, and it says: $said"; fi
grep -q 'no known fix holds all of: pasta' <<<"$said" || fail "it does not say that there is none: $said"
echo "known_test: ok"
