#!/bin/sh
# The notes of one release, from the changelog (decision 0110): the lines under its `## <version> (<date>)` heading,
# up to the next heading of that level. Fails, saying so, for a version the changelog has no section for, so no
# release goes out without one. `Unreleased` reads what has not been released yet, as a rehearsal of the Release
# workflow does.
# Usage: tools/release-notes.sh <version> [changelog]
set -eu
version=${1:?usage: tools/release-notes.sh <version> [changelog]}
file=${2:-CHANGELOG.md}
heading="## $version ("
if [ "$version" = Unreleased ]; then heading="## Unreleased"; fi
if ! awk -v heading="$heading" '
  /^## / { if (found) exit; if (index($0, heading) == 1) { found = 1; next } }
  found { print }
  END { if (!found) exit 3 }
' "$file"; then
  echo "$file has no section for $version: rename its \"## Unreleased\" to \"## $version (<date>)\" in a commit first" >&2
  exit 1
fi
