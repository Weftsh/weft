#!/usr/bin/env bash
# The line a workflow names an action by: its commit, with the release beside it (decision 0215). A tag is whatever
# its owner says it is today; a commit is what was read. Usage:
#   tools/pin-actions.sh actions/checkout@v5     # prints: actions/checkout@<commit> # v5.1.0
#   tools/pin-actions.sh                         # every action the workflows and our own use, at its newest release of the same
#                                                # major version, `=` where that is what they name already
# Read what changed between the two commits before taking a newer one. It reads GitHub over git and changes nothing.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

# The newest release of `$1` (owner/repo) in major version `$2` (v5), as "<commit> <version>". A tag that is an object
# of its own is followed to the commit it names (`^{}`).
newest() {
  git ls-remote --tags "https://github.com/$1" "refs/tags/$2.*" |
    awk '{ tag = $2; sub("refs/tags/", "", tag); peeled = sub(/\^\{\}$/, "", tag)
           if (tag !~ /^v[0-9]+\.[0-9]+\.[0-9]+$/) next
           if (peeled || !(tag in commit)) commit[tag] = $1 }
         END { for (tag in commit) print tag, commit[tag] }' |
    sort -V | tail -n 1 | awk '{ print $2, $1 }'
}

# `owner/repo[/path]@<anything>`, with the major version to look in.
line() {
  local action=${1%%@*} major=$2 repo found
  repo=$(cut -d/ -f1,2 <<< "$action")
  found=$(newest "$repo" "$major")
  [ -n "$found" ] || { echo "$repo has no release tagged $major.x.y" >&2; return 1; }
  echo "$action@${found% *} # ${found#* }"
}

if [ $# -gt 0 ]; then
  for asked in "$@"; do
    major=${asked#*@}
    line "$asked" "${major%%.*}"
  done
  exit
fi

grep -rhoE 'uses: [^ ./][^ ]*@[0-9a-f]{40} # v[0-9.]+' .github/workflows .github/actions | sed 's/^uses: //' | sort -u |
  while read -r named; do
    version=${named##* # }
    now=$(line "$named" "${version%%.*}")
    if [ "$now" = "$named" ]; then echo "= $named"; else printf -- '- %s\n+ %s\n' "$named" "$now"; fi
  done
