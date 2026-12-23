#!/bin/sh
# Which commit was walked last, and whether what a commit ships is what was walked.
#
#   tools/walk/walked.sh build <tree>        what a whole `tools/walk.sh` does first: builds all it walks from <tree>
#   tools/walk/walked.sh write <tree>        and what it does once that walk passed
#   tools/walk/walked.sh check [<reason>]    whether HEAD ships what was walked; with a reason it goes on, saying so
#   tools/walk/walked.sh note [<reason>]     what a release's notes say of it: nothing where HEAD's was walked
#
# What ships is known by git's own names for it (the ids of its folders), not by the commit's: a squash, a merge of a
# guide or a new recording changes the commit and nothing a person runs. It reads no history and no file's contents,
# so the Release workflow's first job does it on a checkout of this folder alone.
#
# A whole walk builds what it walks because only the builders know what is current: cargo leaves a program's time as it
# was when a change does not reach it, and nothing says which code a folder of screens was made from.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
last=$here/recorded/walked
ships="bins crates install web Cargo.lock"

# Each shipped path of $1's HEAD and git's id for it.
ids() { for path in $ships; do printf '%s %s\n' "$path" "$(git -C "$1" rev-parse "HEAD:$path")"; done; }

# The shipped paths of this script's HEAD that differ from the last walked, or that nobody has walked.
differing() { ids "$here" | while read -r path id; do grep -qxF "$path $id" "$last" 2>/dev/null || printf ' %s' "$path"; done; }
walked() { sed -n 's/^commit //p' "$last" 2>/dev/null || true; }
# A reason is one line, whatever it was given as: a new line of a log may be a command to the runner. Spaces alone are
# none.
reason=$(printf '%s' "${2:-}" | tr '[:space:]' ' ' | sed 's/^ *//; s/ *$//')
# What of $1 that ships no commit has.
# shellcheck disable=SC2086
uncommitted() { git -C "$1" status --porcelain -- $ships; }

case ${1:-} in
  build)
    tree=$(cd "${2:?usage: walked.sh build <tree>}" && pwd); cd "$tree"
    mkdir -p target; rm -f target/walk-built
    commit=$(git rev-parse HEAD); changed=$(uncommitted "$tree")
    [ -z "$changed" ] || echo "this walk will not be written down for a release: $tree holds changes no commit has: $changed"
    made() { # <what> <command>...
      echo "building $1"; what=$1; shift
      "$@" > target/walk-build.log 2>&1 || { tail -n 40 target/walk-build.log; echo "nothing walked: $what did not build"; exit 2; }
    }
    # Where run.sh starts them from, whatever folder this shell has cargo build in.
    made "the four programs" "${WALK_CARGO:-cargo}" build --locked --target-dir "$tree/target" -p weft-control-plane -p weft-agent -p weft-router -p weft-cli
    export CI=true # pnpm asks nothing
    made "what the screens are built with" pnpm --dir web install --frozen-lockfile
    made "the dashboard" pnpm --dir web/dashboard build
    made "weft.sh" pnpm --dir web/site build
    [ -n "$changed" ] || echo "$commit" > target/walk-built ;;
  write)
    tree=$(cd "${2:?usage: walked.sh write <tree>}" && pwd)
    changed=$(uncommitted "$tree")
    [ -z "$changed" ] && [ -s "$tree/target/walk-built" ] || { echo "not written down as walked: $tree holds, or held when it was built, changes no commit has: $changed"; exit 0; }
    built=$(cat "$tree/target/walk-built"); now=$(git -C "$tree" rev-parse HEAD)
    [ "$built" = "$now" ] || { echo "not written down as walked: $built was, and $tree moved on to $now meanwhile"; exit 0; }
    { echo "# The last commit walked whole with no step failing, and git's ids of what it ships (tools/walk/walked.sh)."
      echo "commit $now"; ids "$tree"; } > "$last"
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
