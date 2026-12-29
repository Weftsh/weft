#!/usr/bin/env bash
# Waits for CI on a commit pushed to main and says how it went, so a red run is seen at once and fixed before
# anything else lands (docs/working/rules.md, "Standing instructions").
#
#   tools/ci-wait.sh            the run for HEAD
#   tools/ci-wait.sh <commit>   the run for that commit
#
# A run checks everything since the last commit whose run passed (docs/working/gates.md, "CI budget"), so a commit with no run
# of its own (its push cancelled, or pushed with a later one) is answered by the run of a commit that has it in its
# history, and never by an older commit's. On a failure it prints the failed steps and the lines of the job's log that say
# what failed. Exits 0 when CI passed on the commit's changes, or the push changed only files that start no run; 1 when it
# failed; 2 when the commit was not checked: no run came (GitHub has been 25 minutes late: docs/working/known-fixes.md), it
# did not finish in time, or it was cancelled and no other run on main is of a commit that holds this one;
# 3 when GitHub could not be asked, five times over two minutes: that says nothing of the run, so ask again.
#
# Needs `gh`, signed in, and `jq`. WEFT_CI_REPO names another repository; WEFT_CI_APPEAR the minutes to wait for a run to
# appear (30); WEFT_CI_FINISH the minutes to wait for it to finish (60).
set -euo pipefail
repo="${WEFT_CI_REPO:-Weftsh/weft}"
main_runs="$(dirname "${BASH_SOURCE[0]}")/lib/main-runs.sh"
sha=$(git rev-parse --verify "${1:-HEAD}^{commit}")
short=${sha:0:7}
now() { date +%s; }

# A command that asks GitHub, asked again when GitHub's answer does not come whole (once, "unexpected end of JSON input" ended a wait
# on a run that passed, with the 1 of a failed one): five tries over two minutes, then 3, which no run's answer is.
ask() {
  local out wait err
  err=$(mktemp)
  for wait in 5 10 30 60 0; do
    if out=$("$@" 2>"$err"); then
      rm -f "$err"
      printf '%s\n' "$out"
      return 0
    fi
    sleep "$wait"
  done
  echo "Could not ask GitHub about CI ($(head -c 300 "$err")); this says nothing of the run: ask again." >&2
  rm -f "$err"
  exit 3
}

api() { ask gh api "$@"; }

# A run as "id status conclusion head_sha url". The runs on main are this repository's own alone (`main-runs.sh` says
# why), newest first.
fields='"\(.id) \(.status) \(.conclusion) \(.head_sha) \(.html_url)"'
run_of() { local listed; listed=$(ask env WEFT_CI_REPO="$repo" "$main_runs" list "$1") || return; jq -r "$2 | select(.) | $fields" <<<"$listed"; }
run_for() { run_of "&head_sha=$1" first; }
run_by_id() { api "repos/$repo/actions/runs/$1" --jq "$fields"; }

# Sets `run` to one of the runs on main that query $1 lists, not cancelled, whose commit is $sha or has it in its history;
# to nothing when there is none. GitHub does not promise runs in the order of their pushes (issue 2179), so every run is
# looked at: those created after run $2 first, the next one first, then those before it, the last one first. Which commit
# holds which is asked of GitHub, as a newer one is seldom in the clone. Call it as a command of its own: in `if`, `&&` or
# `$(...)` the 3 of `ask` would read as "none".
apart=" " # The commits GitHub said do not hold $sha, which stays so: each is asked about once.
follow() {
  local listed candidate commit holds
  run=
  listed=$(run_of "$1" "(map(select(.id > $2)) | reverse) + map(select(.id < $2)) | .[] | select(.conclusion != \"cancelled\")")
  while IFS= read -r candidate; do
    [ -n "$candidate" ] || continue
    commit=$(cut -d' ' -f4 <<<"$candidate")
    if [ "$commit" != "$sha" ]; then
      case "$apart" in *" $commit "*) continue ;; esac
      # An older commit that the clone knows needs no question.
      if git merge-base --is-ancestor "$commit" "$sha" 2>/dev/null; then continue; fi
      holds=$(api "repos/$repo/compare/$sha...$commit" --jq .status)
      if [ "$holds" != ahead ]; then
        apart+="$commit "
        continue
      fi
    fi
    run=$candidate
    return 0
  done <<<"$listed"
}

# The `paths` of ci.yml's `push`, in order, read from the workflow as $sha has it, which is the one GitHub ran: a
# copy of them here once missed CHANGELOG.md and the guides, and said a push that started a run had started none.
push_paths() {
  git show "$sha:.github/workflows/ci.yml" | awk '
    /^  push:/ { push = 1; next }
    push && /^  [^ ]/ { exit }
    push && /^    paths:/ { listed = 1; next }
    listed && /^      - / { sub(/^      - /, ""); gsub(/"/, ""); print; next }
    listed { exit }'
}

# Whether any file named on stdin starts a run, as GitHub reads `paths`: the last pattern a file matches decides, and
# one that starts with `!` leaves it out. `**/` stands for any folders or none and `*` for anything, as these patterns
# use them.
starts_run() {
  local patterns=() file pattern glob starts left_out
  # Not `mapfile`: a Mac's bash, 3.2, has none.
  while IFS= read -r pattern; do patterns+=("$pattern"); done < <(push_paths)
  [ "${#patterns[@]}" -gt 0 ] || return 0
  while IFS= read -r file; do
    starts=false
    for pattern in "${patterns[@]}"; do
      left_out=false
      [ "${pattern:0:1}" = '!' ] && left_out=true
      glob=${pattern#!}
      glob=${glob//\*\*\//}
      glob=${glob//\*\*/*}
      # shellcheck disable=SC2053 # the pattern is a glob on purpose
      if [[ $file == $glob ]]; then
        if $left_out; then starts=false; else starts=true; fi
      fi
    done
    $starts && return 0
  done
  return 1
}

# Whether the push that brought $sha should start a run: what changed since the newest commit before it that has
# one. With no such commit in reach, a run is expected.
expects_run() {
  local ran commit
  ran=$(ask env WEFT_CI_REPO="$repo" "$main_runs" list)
  ran=$(jq -r '.[].head_sha' <<<"$ran")
  for commit in $(git rev-list --max-count=300 "$sha^" 2>/dev/null); do
    if grep -qx "$commit" <<<"$ran"; then
      git diff --name-only "$commit" "$sha" | starts_run
      return
    fi
  done
  return 0
}

# The failed jobs and steps of run $1, and the lines of their logs that say what failed.
say_what_failed() {
  local job name steps log esc
  esc=$(printf '\033') # A Mac's sed does not know `\x1b`.
  api "repos/$repo/actions/runs/$1/jobs" \
    --jq '.jobs[] | select(.conclusion == "failure") | "\(.id)\t\(.name)\t\([.steps[] | select(.conclusion == "failure") | .name] | join(", "))"' |
    while IFS=$'\t' read -r job name steps; do
      echo "  job \"$name\" failed at: ${steps:-(no step named)}"
      # The failed step's output alone (from its `##[group]Run` to the error), without timestamps, colours, or the
      # lines that only say a failure is above (the test run's, and the features runner's own panic).
      log=$(api "repos/$repo/actions/jobs/$job/logs" |
        sed -E 's/^[0-9-]+T[0-9:.]+Z //; s/'"$esc"'\[[0-9;]*m//g' |
        awk '/^##\[group\]Run /{n=0} {line[n++]=$0} /^##\[error\]/{for(i=0;i<n;i++) print line[i]; exit}' |
        grep -v -E '^error: test run failed|every_user_promise_in_specs_features_holds.* panicked|step\(s\) failed, ' || true)
      {
        # nextest's words for a test that failed: tools/factory/nextest_lines_test.txt.
        grep -E 'xtask: gate|^ *(FAIL( \+ LEAK)?|LEAK-FAIL|TIMEOUT|ABORT( SIG [0-9]+)?|SIG[A-Z]+) \[|check\(s\) failed' <<<"$log" | awk '!seen[$0]++' || true
        grep -E -A5 '^ *✘|^error(\[|: )|^Diff in|^  - ' <<<"$log" || true
        grep -E -A1 ' panicked at ' <<<"$log" || true
      } | head -100 | sed 's/^/    /'
    done
}

run=$(run_for "$sha")
if [ -z "$run" ]; then
  follow "&status=success" infinite
  if [ -z "$run" ] && ! expects_run; then
    echo "No CI run for $short: the push changed only files that start none (docs and Markdown)."
    exit 0
  fi
fi
deadline=$(($(now) + ${WEFT_CI_APPEAR:-30} * 60))
until [ -n "$run" ]; do
  if [ "$(now)" -ge "$deadline" ]; then
    echo "No CI run came for $short. Start every gate by hand on main:" >&2
    echo "  gh api -X POST repos/$repo/actions/workflows/ci.yml/dispatches -f ref=main" >&2
    exit 2
  fi
  sleep 15
  run=$(run_for "$sha")
  # A later push's run takes this commit's changes too.
  if [ -z "$run" ]; then follow "" infinite; fi
done

deadline=$(($(now) + ${WEFT_CI_FINISH:-60} * 60))
while :; do
  read -r id status conclusion head url <<<"$run"
  if [ "$status" != completed ]; then
    if [ "$(now)" -ge "$deadline" ]; then
      echo "CI on ${head:0:7} has not finished ($status): $url" >&2
      exit 2
    fi
    sleep 15
    run=$(run_by_id "$id")
    continue
  fi
  case "$conclusion" in
    success)
      if [ "$head" = "$sha" ]; then
        echo "CI passed on $short: $url"
      else
        echo "CI passed on ${head:0:7}, which checked $short's changes too: $url"
      fi
      exit 0
      ;;
    cancelled)
      follow "" "$id"
      if [ -z "$run" ]; then
        echo "CI did not check $short: the run on ${head:0:7} was cancelled, and no other on main is of a commit that holds" >&2
        echo "$short: $url. Start every gate by hand on main:" >&2
        echo "  gh api -X POST repos/$repo/actions/workflows/ci.yml/dispatches -f ref=main" >&2
        exit 2
      fi
      echo "CI on ${head:0:7} was cancelled; following the run on $(cut -d' ' -f4 <<<"$run" | cut -c1-7)."
      ;;
    *)
      echo "CI FAILED ($conclusion) on ${head:0:7}: $url"
      say_what_failed "$id"
      echo "Fix it (a test that fails for its reason first) or revert it, before anything else lands. A failure of"
      echo "GitHub's own (a runner lost, a download refused) re-runs its failed jobs:"
      echo "  gh api -X POST repos/$repo/actions/runs/$id/rerun-failed-jobs"
      exit 1
      ;;
  esac
done
