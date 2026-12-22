#!/bin/sh
# Which commit was walked last, and whether what a commit ships is what was walked.
#
#   tools/walk/walked.sh write <tree>        what `tools/walk.sh` does once a whole walk of <tree> passed
#   tools/walk/walked.sh check [<reason>]    whether HEAD ships what was walked; with a reason it goes on, saying so
#   tools/walk/walked.sh note [<reason>]     what a release's notes say of it: nothing where HEAD's was walked
#
# What ships is known by git's own names for it (the ids of its folders), not by the commit's: a squash, a merge of a
# guide or a new recording changes the commit and nothing a person runs. It reads no history and no file's contents,
# so the Release workflow's first job does it on a checkout of this folder alone.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
last=$here/recorded/walked
ships="bins crates install web Cargo.lock"

# Each shipped path of $1's HEAD and git's id for it.
ids() { for path in $ships; do printf '%s %s\n' "$path" "$(git -C "$1" rev-parse "HEAD:$path")"; done; }

# The shipped paths of this script's HEAD that differ from the last walked, or that nobody has walked.
differing() { ids "$here" | while read -r path id; do grep -qxF "$path $id" "$last" 2>/dev/null || printf ' %s' "$path"; done; }
walked() { sed -n 's/^commit //p' "$last" 2>/dev/null || true; }
# A reason is one line, whatever it was given as: a new line of a log may be a command to the runner.
reason=$(printf '%s' "${2:-}" | tr '\r\n' '  ')

case ${1:-} in
  write)
    tree=$(cd "${2:?usage: walked.sh write <tree>}" && pwd)
    # shellcheck disable=SC2086
    changed=$(git -C "$tree" status --porcelain -- $ships)
    [ -z "$changed" ] || { echo "not written down as walked: $tree holds changes no commit has: $changed"; exit 0; }
    for program in weft weft-agent weft-router weft-control-plane; do
      newer=$(cd "$tree" && find bins crates Cargo.lock -type f -newer "target/debug/$program" 2>/dev/null | head -n 1)
      [ -z "$newer" ] || { echo "not written down as walked: $newer is newer than the $program that was walked"; exit 0; }
    done
    { echo "# The last commit walked whole with no step failing, and git's ids of what it ships (tools/walk/walked.sh)."
      echo "commit $(git -C "$tree" rev-parse HEAD)"; ids "$tree"; } > "$last"
    echo "wrote down $(git -C "$tree" rev-parse --short HEAD) as walked in tools/walk/recorded/walked" ;;
  check)
    differs=$(differing)
    [ -n "$differs" ] || { echo "what this commit ships was walked at $(walked)"; exit 0; }
    since=$(walked)
    [ -z "$reason" ] || { echo "released without a walk (changed since ${since:-ever}:$differs): $reason"; exit 0; }
    echo "::error::nobody has walked what this commit ships: changed since the last walk (${since:-none}):$differs"
    echo "Walk it: build it (docs/e2e.md, \"The walk\"), run \`sudo tools/walk.sh record\` on it, read the difference, and"
    echo "merge tools/walk/recorded. Or start the release again with a reason in \`unwalked\`, which goes in its notes."
    exit 1 ;;
  note)
    [ -n "$reason" ] && [ -n "$(differing)" ] || exit 0
    printf '\n**Released before it was walked by hand:** %s\n' "$reason" ;;
  *) sed -n '2,/^set/{/^set/d;s/^# \{0,1\}//;p}' "$0"; exit 2 ;;
esac
