#!/usr/bin/env bash
# The runs on main, as this repository made them, for what trusts one: CI's own base commit, tools/ci-wait.sh, the
# pre-push hook, and the walk a pull request's own is held against. GitHub's `?branch=main` also lists a pull request's
# runs from any fork whose branch is called main, and their commit is whatever that fork pushed: taken for main's, CI
# would check a change against it alone, and a red main would read as green. Only a push or a run started by hand can
# have run on this repository's own main, so those two are asked for by name (decision 0215; `cargo xtask check` refuses
# a query of main's runs anywhere else).
#
#   tools/lib/main-runs.sh passed             the commit of the newest run that passed
#   tools/lib/main-runs.sh list [<query>]     the newest runs as a JSON array, newest first ("&status=success")
#   tools/lib/main-runs.sh walked             the artifact, by its id, of the newest walk of the heavy suites: `walk` of
#                                             the newest run that has one, none older than seven days; nothing without one
#
# GITHUB_REPOSITORY or WEFT_CI_REPO names the repository. Needs `gh` and `jq`. Exits as `gh` does when GitHub cannot be asked.
set -euo pipefail
repo="${WEFT_CI_REPO:-${GITHUB_REPOSITORY:-Weftsh/weft}}"

# list <workflow> [<query>] [<how many>]
list() {
  local event found all=""
  for event in push workflow_dispatch; do
    found=$(gh api "repos/$repo/actions/workflows/$1/runs?branch=main&event=$event&per_page=${3:-100}${2:-}" --jq '.workflow_runs')
    all+="$found"$'\n'
  done
  jq -s 'add | sort_by(-.id)' <<<"$all"
}

case "${1:-}" in
  passed)
    runs=$(list ci.yml "&status=success" 1)
    jq -r 'first | .head_sha // empty' <<<"$runs"
    ;;
  list) list ci.yml "${2:-}" ;;
  walked)
    runs=$(list heavy.yml)
    # A run that is going, or that was asked for other suites alone, has none, and the one before it is looked at.
    recent=$(jq -r '(now - 7 * 86400 | todate) as $since | .[] | select(.created_at >= $since) | .id' <<<"$runs")
    for run in $recent; do
      kept=$(gh api "repos/$repo/actions/runs/$run/artifacts?name=walk&per_page=100" --jq '.artifacts')
      newest=$(jq -r 'map(select(.expired | not)) | max_by(.id) | .id // empty' <<<"$kept")
      if [ -n "$newest" ]; then echo "$newest"; break; fi
    done
    ;;
  *)
    sed -n '2,/^set /s/^# \{0,1\}//p' "$0" >&2
    exit 64
    ;;
esac
