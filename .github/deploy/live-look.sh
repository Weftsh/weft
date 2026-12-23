#!/usr/bin/env bash
# What live.yml asks of Deploy's runs, before and after it looks at the site (specs/tla/LiveLook.tla).
#
#   live-look.sh put-live <run id>    prints live=true when that run put its commit live, live=false when it let its build
#                                     go to a newer push: such a run is green too
#   live-look.sh judge <run number>   for a look that failed: ends well when a newer Deploy run is under way or had its
#                                     hands on the site, since its pages may be the ones that were seen, and fails else
#
# With no run (a look started by hand) there is always something live to look at, and what fails counts.
# It reads GITHUB_REPOSITORY and GH_TOKEN.
set -euo pipefail

# How the job that switches the site ended in a run that is over: "success", "failure", "skipped", ...
deployed() {
  gh api "repos/$GITHUB_REPOSITORY/actions/runs/$1/jobs" |
    jq -r '[.jobs[] | select(.name == "deploy") | .conclusion][0] // "skipped"'
}

case "$1" in
  put-live)
    ended=success
    [ -z "$2" ] || ended=$(deployed "$2")
    if [ "$ended" = success ]; then
      echo "live=true"
    else
      echo "live=false"
      echo "::notice::Deploy run $2 put nothing live ($ended): there is nothing new to look at" >&2
    fi
    ;;
  judge)
    newer=""
    # Only runs of this repository's main: a fork can call its branch main too (decision 0215).
    [ -z "$2" ] || newer=$(gh api "repos/$GITHUB_REPOSITORY/actions/workflows/deploy.yml/runs?per_page=100" |
      jq -r --argjson ours "$2" '.workflow_runs[]
        | select(.run_number > $ours and .head_branch == "main" and .head_repository.full_name == env.GITHUB_REPOSITORY)
        | "\(.id) \(.status)"')
    while read -r id status; do
      [ -n "$id" ] || continue
      [ "$status" != completed ] || status=$(deployed "$id")
      [ "$status" != skipped ] || continue
      echo "::notice::the look failed while a newer deploy may have switched the site (run $id, $status): its own look decides"
      exit 0
    done <<< "$newer"
    echo "::error::what is live is not as its commit says: the step before names each page"
    exit 1
    ;;
  *)
    echo "usage: live-look.sh put-live <run id> | judge <run number>" >&2
    exit 2
    ;;
esac
