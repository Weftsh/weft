#!/usr/bin/env bash
# CI's runs on main, as this repository made them, for what trusts one: CI's own base commit, tools/ci-wait.sh and the
# pre-push hook. GitHub's `?branch=main` also lists a pull request's runs from any fork whose branch is called main,
# and their commit is whatever that fork pushed: taken for main's, CI would check a change against it alone, and a red
# main would read as green. Only a push or a run started by hand can have run on this repository's own main, so those
# two are asked for by name (decision 0215; `cargo xtask check` refuses a query of main's runs anywhere else).
#
#   tools/lib/main-runs.sh passed             the commit of the newest run that passed
#   tools/lib/main-runs.sh list [<query>]     the newest runs as a JSON array, newest first ("&status=success")
#
# GITHUB_REPOSITORY or WEFT_CI_REPO names the repository. Needs `gh` and `jq`. Exits as `gh` does when GitHub cannot be asked.
set -euo pipefail
repo="${WEFT_CI_REPO:-${GITHUB_REPOSITORY:-Weftsh/weft}}"

list() {
  local event found all=""
  for event in push workflow_dispatch; do
    found=$(gh api "repos/$repo/actions/workflows/ci.yml/runs?branch=main&event=$event&per_page=${2:-100}${1:-}" --jq '.workflow_runs')
    all+="$found"$'\n'
  done
  jq -s 'add | sort_by(-.id)' <<<"$all"
}

case "${1:-}" in
  passed)
    runs=$(list "&status=success" 1)
    jq -r 'first | .head_sha // empty' <<<"$runs"
    ;;
  list) list "${2:-}" ;;
  *)
    sed -n '2,/^set /s/^# \{0,1\}//p' "$0" >&2
    exit 64
    ;;
esac
