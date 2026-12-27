#!/bin/bash
# tools/walk.sh: the whole app, run on this machine and used as people, their agents and their apps' visitors use it.
#
#   tools/walk.sh                  walks this tree; every step says whether the app did what it says (the same as `steps`)
#                                  exit 0: no step failed; 1: one did; 2: the walk could not start
#   tools/walk.sh changed          walks only the areas that what differs from origin/main reaches, committed or not, and says
#                                  first which and for which files; with none, says so and ends in 0
#   tools/walk.sh changed --list   only prints those areas, one a line, and why on stderr; needs no root and builds no app
#   tools/walk.sh check            the same as steps, and then what answers otherwise than recorded: a report to read, not a verdict
#   tools/walk.sh record           walks it and records every answer in tools/walk/recorded/<area>.txt
#   tools/walk.sh calls [area]...  every recorded call as a line of JSON, to send again or to read with a program
#   tools/walk.sh compare <a> <b>  what differs between the walks kept in two folders
#   tools/walk.sh new <from> <to>  what was merged between two commits and gives users something, as the commits say: what is left
#                                  to try by hand, then what a step walks; walks nothing, needs no root; 2: git cannot tell
#   tools/walk.sh --stop           stops the stack a walk with WALK_KEEP=1 left up
#
#   WALK_ONLY="shop env"  only these areas (tools/walk/areas/)    WALK_TREE=<checkout>  another checkout's app
#   WALK_OUT=<folder>     where this walk is kept, target/walk unless said: its transcripts, screens and logs
#   WALK_KEEP=1           leave the stack up afterwards           WALK_PATIENCE=3       longer waits, on a busy machine
#
# A whole walk and `changed` build the programs and screens they walk; WALK_ONLY takes those that are there. It needs root,
# runc, Chromium and what builds them (docs/e2e.md, "The walk"), and about fifteen minutes; one area takes one to four.
# Two walks must not run at once: the stack's ports are fixed.
set -u
# A git hook's variables name the hook's own repository, and the walk and its own tests commit in folders of their own.
# shellcheck disable=SC2046
unset $(git rev-parse --local-env-vars)
ROOT=$(cd "$(dirname "$0")/.." && pwd); WALK=$ROOT/tools/walk; RECORDED=$WALK/recorded
TREE=$(cd "${WALK_TREE:-$ROOT}" && pwd) || exit 2
OUT=${WALK_OUT:-$TREE/target/walk}

# A walk of every area builds what it walks, and with no step failing is written down, for the Release workflow to ask
# after. It is built as who called sudo, so that their checkout stays theirs to build in.
whole() { [ -n "${WALK_ONLY:-}" ] || in_tree "$@"; }
in_tree() { (cd "$TREE" && "$@" "$TREE"); }
builds=whole
# What an older walk left would be read as this one's (verdict.mjs), so it goes before anything can fail. What keeps this
# one from starting is said, and left in why.txt.
fresh() { rm -rf "$OUT"/{said,results,why.txt} || { echo "cannot remove what an older walk left in $OUT"; exit 2; }; }
why() { (cd "$TREE" && "$WALK/as-caller.sh" --over target mkdir -p "$OUT") || mkdir -p "$OUT"; cp "$1" "$OUT/why.txt"; }
starts() {
  local said code; said=$(mktemp)
  "$@" 2>&1 | tee "$said"; code=${PIPESTATUS[0]}
  [ "$code" -eq 0 ] || why "$said"
  rm -f "$said"; return "$code"
}

mode=${1:-steps}; [ $# -eq 0 ] || shift
case $mode in
  steps | check | record) ;;
  changed)
    [ -z "${WALK_ONLY:-}" ] && [ "$TREE" = "$ROOT" ] || { echo "tools/walk.sh changed chooses the areas, and of this checkout: leave out WALK_ONLY and WALK_TREE"; exit 2; }
    [ $# -eq 0 ] || [ "$*" = --list ] || { echo "tools/walk.sh changed: no \`$*\`: --list, or nothing"; exit 2; }
    said=$(mktemp)
    areas=$( { (cd "$ROOT" && "$WALK/as-caller.sh" --over target "${WALK_CARGO:-cargo}" xtask walk-areas) 2>&1 >&3 | tee "$said" >&2; exit "${PIPESTATUS[0]}"; } 3>&1) || {
      echo "nothing walked: which areas the change reaches is not known" | tee -a "$said"
      [ $# -ne 0 ] || { fresh; why "$said"; }
      rm -f "$said"; exit 2
    }
    rm -f "$said"
    [ $# -eq 0 ] || { [ -z "$areas" ] || printf '%s\n' "$areas"; exit 0; }
    [ -n "$areas" ] || { echo "nothing to walk"; exit 0; }
    # What is built there may be of before the change. Named areas are never written down as a whole walk, were they all.
    WALK_ONLY=$(printf '%s' "$areas" | tr '\n' ' '); export WALK_ONLY; builds=in_tree; mode=steps ;;
  calls) exec node "$WALK/calls.mjs" "$RECORDED" "$@" ;;
  compare) exec node "$WALK/compare.mjs" "$@" ;;
  new) (cd "$ROOT" && "$WALK/as-caller.sh" --over target "${WALK_CARGO:-cargo}" xtask walk-new "$@") || exit 2; exit 0 ;;
  --stop) exec "$WALK/run.sh" --stop "$TREE" ;;
  -h | --help | help) sed -n '2,/^set/{/^set/d;s/^# \{0,1\}//;p}' "$0"; exit 0 ;;
  *) echo "tools/walk.sh: no \`$mode\`: steps, changed, check, record, calls, compare, new or --stop"; exit 2 ;;
esac

fresh
tests() { local said; said=$(node --test "$@" 2>&1) || { echo "$said"; return 1; }; }
# What was recorded before is not held to anything by a walk that records it anew.
for test in "$WALK"/*.test.mjs; do [ "$mode" = record ] && [ "${test##*/}" = recorded.test.mjs ] || set -- "$@" "$test"; done
# What the machine lacks is said before anything is built.
starts bash "$WALK/needs.sh" machine || exit 2
# Built before its own tests run: one of them opens a browser with the Playwright the build installs.
starts "$builds" "$WALK/as-caller.sh" --over web --over target sh "$WALK/walked.sh" build || exit 2
# sudo hands on neither where Node finds a Playwright of the machine's nor where that finds its browsers: where this
# machine has them, unless the caller says. The last is a cloud session's.
export NODE_PATH=${NODE_PATH:-$(npm root -g 2> /dev/null)}
if [ -z "${PLAYWRIGHT_BROWSERS_PATH:-}${CHROME_PATH:-}" ]; then
  for browsers in "$HOME/.cache/ms-playwright" "$(getent passwd "${SUDO_USER:-root}" 2> /dev/null | cut -d: -f6)/.cache/ms-playwright" /opt/pw-browsers; do
    if compgen -G "$browsers/chromium*" > /dev/null; then export PLAYWRIGHT_BROWSERS_PATH=$browsers; break; fi
  done
fi
WALK_TREE=$TREE starts bash "$WALK/needs.sh" browser || exit 2
starts tests "$@" || exit 2
"$WALK/run.sh" "$TREE" "$OUT"; walked=$?
[ "$walked" -le 1 ] || exit "$walked"
# Its verdict is its steps', so what answers otherwise than recorded does not keep it from being written down.
[ "$mode" = record ] || [ "$walked" -ne 0 ] || whole sh "$WALK/walked.sh" write || exit 1
[ "$mode" != steps ] || exit "$walked"
if [ "$mode" = check ]; then
  node "$WALK/compare.mjs" "$RECORDED" "$OUT" || { echo "read what differs: from a recording of another kind of machine some of it can be the machine's; if it is meant, tools/walk.sh record"; exit 1; }
  exit "$walked"
fi
# An area that ended before it wrote anything down is not among what is read here: the walk itself says so.
recorded=0; failed=$walked; (cd "$ROOT" && "$WALK/as-caller.sh" --over tools/walk/recorded mkdir -p "$RECORDED")
for norm in "$OUT"/norm/*.txt; do
  area=$(basename "$norm" .txt)
  if grep -qE '^\[[^]]*\] FAIL' "$OUT/said/$area.txt"; then echo "=== $area: not recorded, since a step of it failed"; failed=1; continue; fi
  cp "$norm" "$RECORDED/$area.txt" || { failed=1; continue; }; recorded=$((recorded + 1))
done
echo "recorded $recorded areas in tools/walk/recorded; read what changed with git diff"
# What was just written is held to hold nothing secret.
tests "$WALK/recorded.test.mjs" || exit 1
[ "$failed" -ne 0 ] || [ "$walked" -ne 0 ] || whole sh "$WALK/walked.sh" write || exit 1
exit "$failed"
