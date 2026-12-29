#!/usr/bin/env bash
# The last job of a run of mac.yml on main (`mac-again`, decision 1011). GitHub often has no Mac: then this starts a new
# run of main as it is now, with a count one higher. The sixth says in an issue that main was not checked, and the next run
# that a Mac took closes that issue. What it did, or why nothing, is in the run's summary.
#
#   COUNT=<which run in a row this is, 1 to 6> COMMIT=<what the Mac had, or nothing> tools/lib/mac-again.sh
#
# The order of its questions is specs/tla/MacRuns.tla (variant "safe"): change that first. Needs `gh` and `jq`, and what
# GitHub sets in every job. Exits 1 when GitHub refused or did not answer.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tries=6
title="No Mac came for main"
# GitHub's words for a job that no runner took. One that somebody stopped before that is `cancelled` with no steps too.
none="The job was not acquired by Runner of type hosted even after multiple attempts"
repo=$GITHUB_REPOSITORY
runs="$GITHUB_SERVER_URL/$repo/actions/runs"
errors=$(mktemp)
trap 'rm -f "$errors"' EXIT

say() {
  echo "$1"
  if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then echo "$1" >>"$GITHUB_STEP_SUMMARY"; fi
}
# Not on stdout, which is an answer where this is called in `$(...)`.
refuse() { say "::error::$1" >&2; exit 1; }
# ask <path> [<more for gh api>...]. Each answer is taken by an assignment of its own: only there does `set -e` see a refusal.
ask() {
  gh api "$@" 2>"$errors" || refuse "GitHub refused $1, or did not answer: $(tr '\n' ' ' <"$errors")"
}
the_issue() {
  ask "repos/$repo/issues?state=open&creator=github-actions%5Bbot%5D&per_page=100" --paginate \
    --jq ".[] | select(.pull_request == null and .title == \"$title\") | .number"
}

if [ "$GITHUB_REF" != refs/heads/main ]; then
  say "Nothing to do: this is no run of main."
  exit 0
fi
count=${COUNT:-1}
case "$count" in
  [1-9]) [ "$count" -le "$tries" ] || refuse "The count is $count, and $tries is the last." ;;
  *) refuse "The count is no number from 1 to $tries." ;;
esac

job=$(ask "repos/$repo/actions/runs/$GITHUB_RUN_ID/attempts/$GITHUB_RUN_ATTEMPT/jobs?per_page=100" \
  --jq '.jobs[] | select(.name == "mac") | "\(.conclusion) \(.steps | length) \(.id)"')
read -r ended steps id <<<"$job" || true
[ -n "${id:-}" ] || refuse "GitHub names no job \`mac\` in this run."

if [ "$steps" -gt 0 ] && { [ "$ended" = success ] || [ "$ended" = failure ]; }; then
  open=$(the_issue)
  # The one, and the first if a person made it two.
  open=${open%%$'\n'*}
  if [ -z "$open" ]; then
    say "A Mac took this run: nothing to ask for."
    exit 0
  fi
  # A run checks main as it was when a Mac took it, which need not be the commit it was made of (decision 2199).
  on="on \`${COMMIT:-}\`"
  [ -n "${COMMIT:-}" ] || on="which is of \`$GITHUB_SHA\` and did not say which commit it had"
  ask "repos/$repo/issues/$open/comments" -X POST --jq .html_url \
    -f body="A Mac took [this run]($runs/$GITHUB_RUN_ID) of \`main\`, $on. It ended with: $ended."
  ask "repos/$repo/issues/$open" -X PATCH -f state=closed --jq .html_url
  say "A Mac took this run: closed #$open."
  exit 0
fi

said=""
if [ "$ended" = cancelled ] && [ "$steps" -eq 0 ]; then
  said=$(ask "repos/$repo/check-runs/$id/annotations?per_page=100" --jq '.[].message')
fi
if ! grep -qF "$none" <<<"$said"; then
  say "Nothing asked for: this run did not end for want of a Mac. Its job \`mac\` is \`$ended\`, with $steps steps."
  exit 0
fi

if [ "$count" -lt "$tries" ]; then
  stops=$(ask "repos/$repo/issues?state=open&labels=stop-all&per_page=100" --jq '.[] | select(.pull_request == null) | .number')
  if [ -n "$stops" ]; then
    say "No Mac took run $count of $tries. Nothing asked for: an open issue has the label \`stop-all\` (#${stops%%$'\n'*})."
    exit 0
  fi
fi

# The last look before the request. This run has the one place there is, so another that is not over waits, and checks main
# as it is later, whichever push it is of. Its id says nothing: GitHub starts the runs of two pushes in any order.
unfinished=$("$here/main-runs.sh" unfinished mac.yml 2>"$errors") ||
  refuse "GitHub did not say which runs of main are not over: $(tr '\n' ' ' <"$errors")"
grep -qx "$GITHUB_RUN_ID" <<<"$unfinished" || refuse "GitHub's list of main's runs that are not over lacks this one."
other=$(grep -vx "$GITHUB_RUN_ID" <<<"$unfinished" || true)
if [ -n "$other" ]; then
  say "No Mac took run $count of $tries. Nothing asked for: [another run]($runs/${other%%$'\n'*}) waits, and checks \`main\` as it is then."
  exit 0
fi

if [ "$count" -lt "$tries" ]; then
  ask "repos/$repo/actions/workflows/mac.yml/dispatches" -X POST -f ref=main -f "inputs[count]=$((count + 1))"
  say "No Mac took run $count of $tries. Asked for run $((count + 1)) of $tries, on \`main\` as it is now."
  exit 0
fi

body="GitHub had no Mac for \`main\`, $tries runs in a row. [The last one]($runs/$GITHUB_RUN_ID) was of \`$GITHUB_SHA\`. No Mac checked that commit, or what came after it.

Nothing is known to be wrong. This starts a run by hand, and up to five more if no Mac comes:

\`gh api -X POST repos/$repo/actions/workflows/mac.yml/dispatches -f ref=main\`

The next run of \`main\` that a Mac takes closes this issue."
open=$(the_issue)
open=${open%%$'\n'*}
if [ -n "$open" ]; then
  ask "repos/$repo/issues/$open/comments" -X POST -f body="$body" --jq .html_url
else
  ask "repos/$repo/issues" -X POST -f title="$title" -f body="$body" -f 'labels[]=needs-lundin' --jq .html_url
fi
say "No Mac took run $count of $tries, the last. The issue \"$title\" says so."
