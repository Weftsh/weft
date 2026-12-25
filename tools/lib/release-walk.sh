#!/usr/bin/env bash
# Whether the commit a release is made from was walked, for the Release workflow's first job (decisions 0174 and 0237).
# Either walk is enough: the job `walk` of the heavy suites, succeeded on exactly this commit, or the walk somebody
# committed, which tools/walk/walked.sh knows. What GitHub does not answer is never taken for a walk.
#
#   tools/lib/release-walk.sh [<reason>]   exit 0: walked, or the reason why it goes out without; 1: neither
#
# It hands on `by=suite`, `by=hand` or `by=nobody` in $GITHUB_OUTPUT, and writes what is left to try, the steps the suite
# found broken or could not do, in $GITHUB_STEP_SUMMARY. None of those stops a release.
# What is released is the HEAD this is run on, as walked.sh takes it, and never GITHUB_SHA: a Release run is of main,
# whichever commit it releases. RELEASE_BRANCH names the branch that has it as its newest. Needs `gh` and `unzip`.
set -euo pipefail
here=$(cd "$(dirname "$0")/../.." && pwd)
repo=${GITHUB_REPOSITORY:-Weftsh/weft}
commit=$(git -C "$here" rev-parse HEAD)
runs="${GITHUB_SERVER_URL:-https://github.com}/$repo/actions/runs"
reason=$(printf '%s' "${1:-}" | tr '[:space:]' ' ')

# The job has two minutes for everything, so a question without an answer ends too. A Mac has no `timeout`.
ask() { if command -v timeout >/dev/null; then timeout 20 gh api "$@"; else gh api "$@"; fi; }
by() { printf 'by=%s\n' "$1" >>"${GITHUB_OUTPUT:-/dev/null}"; }
page() { printf '%s\n' "$@" >>"${GITHUB_STEP_SUMMARY:-/dev/stdout}"; }
# The page is Markdown, and a step or a reason may say anything.
plain() { sed 's/[][\\`*_{}<>#|~&]/\\&/g'; }

# The newest run whose walk succeeded, how the others ended, and whether GitHub said so.
suite="" others="" answered=yes
found=$(ask "repos/$repo/actions/workflows/heavy.yml/runs?head_sha=$commit&per_page=100" \
  --jq ".workflow_runs[] | select(.head_sha == \"$commit\") | .id") || answered=no
for run in $found; do
  ended=$(ask --paginate "repos/$repo/actions/runs/$run/jobs?per_page=100" \
    --jq '.jobs[] | select(.name == "walk") | .conclusion // .status') || { answered=no; break; }
  case $ended in
    success) suite=$run; break ;;
    "" | skipped) ;;
    *) others+=" $ended ($runs/$run)" ;;
  esac
done

# The steps.txt (tools/walk/summary.mjs) that the run $1 kept as `walk-steps`, in the file $2. A walk run again has two.
steps_of() {
  local kept
  kept=$(ask "repos/$repo/actions/runs/$1/artifacts?name=walk-steps&per_page=100" \
    --jq '[.artifacts[] | select(.expired | not) | .id] | max // empty') && [ -n "$kept" ] &&
    ask "repos/$repo/actions/artifacts/$kept/zip" >"$2.zip" && unzip -p "$2.zip" steps.txt >"$2" && grep -q '^ok ' "$2"
}
listed() { # <result> <heading> <file>
  page "" "$(grep -c "^$1 " "$3" || true) $2" ""
  page "$(plain <"$3" | sed -n "s/^$1 *\([^ ]*\) *\(.*\)  [^ ]* s\$/- **\1**: \2/p")"
}

if [ -n "$suite" ]; then
  echo "the walk suite passed on this commit: $runs/$suite"
  [ -z "${reason// /}" ] || echo "the reason in \`unwalked\` is not needed, and the release's notes leave it out"
  by suite
  page "**Walked by the suite:** [the run on $commit]($runs/$suite)"
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  if steps_of "$suite" "$tmp/steps"; then
    listed known "steps are known to be broken, and marked so (\`known\`):" "$tmp/steps"
    listed not-here "could not be done on that machine (\`not-here\`):" "$tmp/steps"
  else
    page "" "How many of its steps are \`known\` or \`not-here\` could not be read: see the run."
  fi
  exit 0
fi

[ "$answered" = yes ] || echo "::warning::GitHub did not say whether the walk suite passed on $commit: this goes by the committed walk and the reason alone"
[ -z "$others" ] || echo "the walk suite has not passed on this commit:$others"
at=$(sh "$here/tools/walk/walked.sh" at)
if ! sh "$here/tools/walk/walked.sh" check "$reason"; then
  echo "Or have the suite walk it, and start the release again once that passed:"
  echo "gh api -X POST repos/$repo/actions/workflows/heavy.yml/dispatches -f ref=${RELEASE_BRANCH:-release/v<version>} -f 'inputs[suites]=walk'"
  exit 1
fi
if [ -n "$at" ]; then
  by hand
  page "**Walked by hand:** what this commit ships was walked at $at (\`tools/walk/recorded/walked\`). There is no run to link and no counts."
else
  by nobody
  page "**Not walked:** $(plain <<<"$reason")"
fi
