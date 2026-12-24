#!/usr/bin/env bash
# Finds what deploy.yml puts on weft-sh: the run of deploy-build.yml that built $DEPLOY_SHA, waited for while it is
# still building. Prints `run=<its id>`, or nothing when that build was cancelled and main has a newer commit, whose own
# deploy follows. No push cancels a build (decision 0264), so only a person can have.
# Only runs of this repository's main count, started by a push or by hand: a fork can call its branch main too, and a
# pull request from it leaves runs beside ours (decision 0215).
#
# It reads GITHUB_REPOSITORY, DEPLOY_SHA and GH_TOKEN, and BY_HAND=true when a person started the deploy, which then
# also needs a run of CI that passed on the commit (one CI started was started by exactly that).
set -euo pipefail

every=${FIND_BUILD_EVERY:-5}
# Twenty-five minutes: the build's own limit.
tries=${FIND_BUILD_TRIES:-300}

# Our runs of a workflow on the commit, the newest first: "<id> <status> <conclusion>" a line.
runs() {
  gh api "repos/$GITHUB_REPOSITORY/actions/workflows/$1/runs?head_sha=$DEPLOY_SHA&per_page=100" |
    jq -r '.workflow_runs[]
      | select(.head_sha == env.DEPLOY_SHA and .head_branch == "main" and (.event == "push" or .event == "workflow_dispatch")
               and .head_repository.full_name == env.GITHUB_REPOSITORY)
      | "\(.id) \(.status) \(.conclusion // "-")"'
}
again="gh api -X POST repos/$GITHUB_REPOSITORY/actions/workflows/deploy-build.yml/dispatches -f ref=main"

if [ "${BY_HAND:-}" = true ]; then
  ci=$(runs ci.yml)
  grep -q ' completed success$' <<< "$ci" || {
    echo "::error::$DEPLOY_SHA has no run of CI on main that passed; not deploying (its runs: ${ci:-none})" >&2
    exit 1
  }
fi

for ((try = 1; try <= tries; try++)); do
  built=$(runs deploy-build.yml)
  passed=$(awk '$2 == "completed" && $3 == "success" { print $1; exit }' <<< "$built")
  if [ -n "$passed" ]; then
    kept=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$passed/artifacts" |
      jq -r '[.artifacts[] | select(.expired | not) | .name] | unique | join(" ")')
    [ "$kept" = "control-plane web" ] || {
      echo "::error::run $passed no longer keeps what it built (it has: ${kept:-nothing}). Build it again: $again" >&2
      exit 1
    }
    echo "run=$passed"
    exit 0
  fi
  read -r id status conclusion <<< "$(head -n 1 <<< "$built")" || true
  if [ "${status:-}" = completed ]; then
    head=$(gh api "repos/$GITHUB_REPOSITORY/commits/main" | jq -r .sha)
    if [ "$conclusion" = cancelled ] && [ "$head" != "$DEPLOY_SHA" ]; then
      echo "::notice::a newer push, $head, took over the build of $DEPLOY_SHA: its own deploy follows" >&2
      exit 0
    fi
    echo "::error::the build of $DEPLOY_SHA ended in $conclusion (run $id). Build it again: $again" >&2
    exit 1
  fi
  sleep "$every"
done
echo "::error::no build of $DEPLOY_SHA ended in time (${built:-no run started}). Start one: $again" >&2
exit 1
