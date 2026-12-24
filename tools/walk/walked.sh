#!/bin/sh
# Which commit was walked last, and whether what a commit ships is what was walked.
#
#   tools/walk/walked.sh build <tree>        what a whole `tools/walk.sh` does first: builds all it walks from <tree>
#   tools/walk/walked.sh write <tree>        and what it does once that walk passed
#   tools/walk/walked.sh at                  the commit whose walk was of all HEAD ships; nothing where there was none
#   tools/walk/walked.sh check [<reason>]    whether HEAD ships what was walked; with a reason it goes on, saying so
#   tools/walk/walked.sh note [<reason>]     what a release's notes say of it: nothing where HEAD's was walked
#
# A commit is held by git's ids of all that is at its root but what is named here as never reaching a program or a
# screen, so a path nobody thought of asks for a walk and is not released unwalked. The commit's own id would not do: a
# squash, a merge of a guide or a new recording changes it and nothing a person runs. It reads no history and no file's
# contents, so the Release workflow's first job does it on a checkout of this folder alone.
#
# What was walked is one line, the commit and every id of it, and a commit ships what was walked when all its ids are
# those of one line. With a line for each id, git merged two walks into one of a tree nobody had run: it takes a line
# whole, so whatever a merge keeps here is a walk there was.
#
# A whole walk builds what it walks because only the builders know what is current: cargo leaves a program's time as it
# was when a change does not reach it, and nothing says which code a folder of screens was made from.
set -euf
here=$(cd "$(dirname "$0")" && pwd)
last=$here/recorded/walked
# `cargo xtask check` holds this to the code: nothing under one of these is compiled into a program.
never="docs specs tools xtask fuzz .claude .githooks .github .semgrep .semgrepignore .unslop .gitignore *.md architecture.json rustfmt.toml"

tab=$(printf '\t')
# The command as somebody types it: sudo's own path has no `~/.cargo/bin`.
# shellcheck disable=SC2016
how='sudo env "PATH=$PATH" tools/walk.sh'

# One line whatever it holds: dash's own `echo` makes a line of the `\n` in a reason, or in a path as git writes it, and a
# line of a log may be a command to the runner.
say() { printf '%s\n' "$*"; }

# What is at the root of $1's HEAD and may ship, on one line: git's id and the name of each, a tab between them.
ids() {
  tree=$(git -C "$1" ls-tree --full-tree HEAD) || return 1
  printf '%s\n' "$tree" | while read -r _ _ id path; do
    # shellcheck disable=SC2254
    for left in $never; do case $path in $left) continue 2 ;; esac; done
    printf '%s\n' "$id $path"
  done | paste -s -
}

# The walks written down, the last one last: one, or both sides of a merge that kept both.
walks() { grep -E "^[0-9a-f]{40,}$tab" "$last" 2>/dev/null || true; }
newest() { walks | tail -n 1; }
# The commit whose walk was of all that this script's HEAD ships; nothing where there was none.
walked() {
  now=$(ids "$here") || return 1
  walks | while IFS= read -r walk; do [ "${walk#*"$tab"}" != "$now" ] || say "${walk%%"$tab"*}"; done | tail -n 1
}
# What differs between HEAD and the newest walk, by name: all of it where nobody has walked.
differing() {
  now=$(ids "$here") || return 1
  walk=$(newest)
  printf '%s\n' "$now" "${walk#*"$tab"}" | tr '\t' '\n' | sed '/^$/d' | sort | uniq -u | cut -d ' ' -f 2- | sort -u | sed 's/^/ /' | tr -d '\n'
}
# A reason is one line, whatever it was given as. Spaces alone are none.
reason=$(printf '%s' "${2:-}" | tr '[:space:]' ' ' | sed 's/^ *//; s/ *$//')
# What of $1 that may ship no commit has.
uncommitted() (
  cd "$1"; for left in $never; do set -- "$@" ":(exclude,glob)$left"; done
  shift; git status --porcelain -- . "$@"
)

case ${1:-} in
  build)
    tree=$(cd "${2:?usage: walked.sh build <tree>}" && pwd); cd "$tree"
    mkdir -p target; rm -f target/walk-built target/walk-build.log
    commit=$(git rev-parse HEAD); changed=$(uncommitted "$tree")
    [ -z "$changed" ] || say "this walk will not be written down for a release: $tree holds changes no commit has: $changed"
    for needs in "${WALK_CARGO:-cargo}" pnpm; do
      command -v "$needs" > /dev/null || { say "nothing walked: no $needs on this path, which a whole walk builds with: $how"; exit 2; }
    done
    made() { # <what> <command>...
      say "building $1"; what=$1; shift
      "$@" > target/walk-build.log 2>&1 || { tail -n 40 target/walk-build.log; say "nothing walked: $what did not build"; exit 2; }
    }
    # Where run.sh starts them from, whatever folder this shell has cargo build in.
    made "the four programs" "${WALK_CARGO:-cargo}" build --locked --target-dir "$tree/target" -p weft-control-plane -p weft-agent -p weft-router -p weft-cli
    export CI=true # pnpm asks nothing
    # From web/, whose package.json names pnpm's version: corepack takes another one anywhere above it.
    in_web() { (cd "$tree/web" && "$@"); }
    made "what the screens are built with" in_web pnpm install --frozen-lockfile
    made "the dashboard" in_web pnpm --dir dashboard build
    made "weft.sh" in_web pnpm --dir site build
    [ -n "$changed" ] || say "$commit" > target/walk-built ;;
  write)
    tree=$(cd "${2:?usage: walked.sh write <tree>}" && pwd)
    # The recordings here are this checkout's: another's commit beside them would have its release refused.
    [ "$(git -C "$tree" rev-parse --show-toplevel)" = "$(git -C "$here" rev-parse --show-toplevel)" ] || { say "not written down as walked: $tree is not the checkout these recordings are in"; exit 0; }
    changed=$(uncommitted "$tree")
    [ -z "$changed" ] && [ -s "$tree/target/walk-built" ] || { say "not written down as walked: $tree holds, or held when it was built, changes no commit has: $changed"; exit 0; }
    built=$(cat "$tree/target/walk-built"); now=$(git -C "$tree" rev-parse HEAD)
    [ "$built" = "$now" ] || { say "not written down as walked: $built was, and $tree moved on to $now meanwhile"; exit 0; }
    what=$(ids "$tree")
    (cd "$tree" && "$here/as-caller.sh" --over tools/walk/recorded mkdir -p "$here/recorded") # a fresh clone has none while nothing is recorded
    { say "# The last commit walked whole with no step failing, and git's ids of what may ship of it (tools/walk/walked.sh)."
      printf '%s\t%s\n' "$now" "$what"; } > "$last"
    say "wrote down $(git -C "$tree" rev-parse --short HEAD) as walked in tools/walk/recorded/walked" ;;
  at) walked ;;
  check)
    at=$(walked) || exit 1
    [ -z "$at" ] || { say "what this commit ships was walked at $at"; exit 0; }
    differs=$(differing) || exit 1
    since=$(newest | cut -f 1)
    [ -z "$reason" ] || { say "released without a walk (changed since ${since:-ever}:$differs): $reason"; exit 0; }
    say "::error::nobody has walked what this commit ships: changed since the last walk (${since:-none}):$differs"
    say "Walk it (docs/e2e.md, \"The walk\"): run \`$how record\` on it, read the difference, and merge"
    say "tools/walk/recorded. Or start the release again with a reason in \`unwalked\`, which goes in its notes."
    exit 1 ;;
  note)
    at=$(walked) || exit 1
    [ -n "$reason" ] && [ -z "$at" ] || exit 0
    printf '\n**Released before it was walked by hand:** %s\n' "$reason" ;;
  *) sed -n '2,/^set/{/^set/d;s/^# \{0,1\}//;p}' "$0"; exit 2 ;;
esac
