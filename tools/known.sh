#!/usr/bin/env bash
# The known fixes that hold every word given, whole, so that nobody reads all sixty kilobytes of them:
#   tools/known.sh pasta permission        tools/known.sh "address already in use"
set -euo pipefail
cd "$(dirname "$0")/.."
[ $# -gt 0 ] || { echo "usage: tools/known.sh <word>..." >&2; exit 2; }
# Not with `-v`: a Mac's awk refuses a line break in it, and every awk reads a backslash there as the start of an escape.
WORDS=$(printf '%s\n' "$@") awk '
  function say(  i, low) {
    low = tolower(entry); gsub(/[ \n]+/, " ", low)
    for (i = 1; i <= n; i++) if (want[i] != "" && index(low, tolower(want[i])) == 0) return
    if (entry != "") { printf "%s", entry; found++ }
  }
  BEGIN { n = split(ENVIRON["WORDS"], want, "\n") }
  /^- / { say(); entry = $0 "\n"; next }
  entry != "" { entry = entry $0 "\n" }
  END { say(); if (!found) { print "no known fix holds all of: " ENVIRON["WORDS"] > "/dev/stderr"; exit 1 } }
' docs/working/known-fixes.md
