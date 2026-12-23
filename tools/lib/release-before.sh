#!/bin/sh
# Whether a changelog has the section of the newest release that is out (decision 0110). One released from a branch of
# its own that was never merged back leaves what it shipped under `## Unreleased` on main, and the next release's notes
# would announce it again, as 0.1.10 and 0.1.11 left theirs. Fails, naming the release and how to bring its section
# back. With no release out there is nothing to miss. The Release workflow's first job asks it.
# With `newest` in place of a changelog it prints that release's tag, or nothing when none is out.
# Usage: tools/lib/release-before.sh <changelog>|newest [<tag of a release that is out>]...
set -eu
file=${1:?usage: tools/lib/release-before.sh <changelog>|newest [<tag of a release that is out>]...}
shift
# `~` sorts before the end of a line, so 0.2.0 comes after 0.2.0-rc.1.
newest=$(printf '%s\n' "$@" | sed -nE 's/^v([0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?)$/\1/p' | tr - '~' | sort -V |
  tail -n 1 | tr '~' -)
[ -n "$newest" ] || exit 0
if [ "$file" = newest ]; then
  echo "v$newest"
  exit 0
fi
if ! sh "$(dirname "$0")/../release-notes.sh" "$newest" "$file" > /dev/null 2>&1; then
  echo "::error::v$newest is released and $file has no section for it, so these notes would announce again what it shipped. Bring it back to main first: git merge v$newest, keep its section as git show v$newest:CHANGELOG.md has it, and leave under \"## Unreleased\" only what it did not ship"
  exit 1
fi
