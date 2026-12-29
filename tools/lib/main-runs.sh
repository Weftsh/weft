#!/usr/bin/env bash
# The runs on main, as this repository made them, for what trusts one: CI's own base commit, tools/ci-wait.sh, the
# pre-push hook, and the walk of main another walk is held against. GitHub's `?branch=main` also lists a pull request's
# runs from any fork whose branch is called main, and their commit is whatever that fork pushed: taken for main's, CI
# would check a change against it alone, and a red main would read as green. Only a push or a run started by hand can
# have run on this repository's own main, so those two are asked for by name (decision 0215; `cargo xtask check` refuses
# a query of main's runs anywhere else).
#
#   tools/lib/main-runs.sh passed             the commit of the newest run that passed
#   tools/lib/main-runs.sh list [<query>]     the newest runs as a JSON array, newest first ("&status=success")
#   tools/lib/main-runs.sh walked             the artifact, by its id, of the newest walk of the heavy suites: `walk` of
#                                             the newest run that has one, none older than seven days; nothing without one
#   tools/lib/main-runs.sh kept <workflow> <artifact> [<run>]
#                                             "<run> <commit> <artifact's id>" of the workflow's newest run, before <run>,
#                                             that still has it, none older than fourteen days; nothing without one
#   tools/lib/main-runs.sh unfinished <workflow>
#                                             the ids of the workflow's runs that are not over, going or waiting, a line each
#
# GITHUB_REPOSITORY or WEFT_CI_REPO names the repository. Needs `gh` and `jq`. Exits as `gh` does when GitHub cannot be asked.
set -euo pipefail
repo="${WEFT_CI_REPO:-${GITHUB_REPOSITORY:-Weftsh/weft}}"

# Each `|| return` is there because bash drops `set -e` inside `$(...)`: half an answer passed for all the runs.

# list <workflow> [<query>] [<how many>]
list() {
  local event found all=""
  for event in push workflow_dispatch; do
    found=$(gh api "repos/$repo/actions/workflows/$1/runs?branch=main&event=$event&per_page=${3:-100}${2:-}" --jq '.workflow_runs') || return
    all+="$found"$'\n'
  done
  jq -s 'add | sort_by(-.id)' <<<"$all"
}

# kept <workflow> <artifact> <days> [<run>]
kept() {
  local runs recent run commit found newest
  runs=$(list "$1") || return
  # A run that is going, or that was asked for other suites alone, has none, and the one before it is looked at.
  recent=$(jq -r --argjson days "$3" --argjson before "${4:-null}" '(now - $days * 86400 | todate) as $since |
    .[] | select(.created_at >= $since and ($before == null or .id < $before)) | "\(.id) \(.head_sha)"' <<<"$runs") || return
  while read -r run commit; do
    [ -n "$run" ] || continue
    found=$(gh api "repos/$repo/actions/runs/$run/artifacts?name=$2&per_page=100" --jq '.artifacts') || return
    newest=$(jq -r 'map(select(.expired | not)) | max_by(.id) | .id // empty' <<<"$found") || return
    if [ -n "$newest" ]; then echo "$run $commit $newest"; return; fi
  done <<<"$recent"
}

case "${1:-}" in
  passed)
    runs=$(list ci.yml "&status=success" 1)
    jq -r 'first | .head_sha // empty' <<<"$runs"
    ;;
  list) list ci.yml "${2:-}" ;;
  walked)
    walk=$(kept heavy.yml walk 7)
    if [ -n "$walk" ]; then echo "${walk##* }"; fi
    ;;
  kept) kept "${2:?a workflow}" "${3:?an artifact}" 14 "${4:-}" ;;
  unfinished)
    runs=$(list "${2:?a workflow}")
    jq -r '.[] | select(.status != "completed") | .id' <<<"$runs"
    ;;
  *)
    sed -n '2,/^set /s/^# \{0,1\}//p' "$0" >&2
    exit 64
    ;;
esac
