#!/usr/bin/env bash
# What tools/ci-wait.sh answers for a push to main, with a stand-in for GitHub and no waiting: which files start a run is
# read from ci.yml's own `push:` paths. Run by `cargo xtask check` and by hand, also with a Mac's bash 3.2 (issue 577).
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "ci-wait_test: $1" >&2; exit 1; }

mkdir -p "$tmp/bin" "$tmp/repo/.github/workflows"
# `gh api <path> [--jq <filter>]`. The run for the newest commit is there once somebody has waited for it.
cat >"$tmp/bin/gh" <<'GH'
#!/usr/bin/env bash
set -euo pipefail
case "$2" in
  *event=push*head_sha=* | *head_sha=*event=push*) file=$([ -e "$FAKE/waited" ] && echo new.json || echo none.json) ;;
  *event=push*status=success* | *status=success*event=push*) file=old.json ;;
  *event=push*) file=old.json ;;
  */runs\?*) file=none.json ;;
  */jobs/1/logs) cat "$FAKE/log"; exit ;;
  */jobs) file=jobs.json ;;
  *) echo "gh: asked for $2" >&2; exit 1 ;;
esac
jq -r "$4" "$FAKE/$file"
GH
printf '#!/bin/sh\ntouch "$FAKE/waited"\n' >"$tmp/bin/sleep"
chmod +x "$tmp/bin/"*
export FAKE=$tmp PATH="$tmp/bin:$PATH"

cd "$tmp/repo"
git init -q
commit() { git add . && git -c user.name=x -c user.email=x@example.com -c commit.gpgsign=false commit -qm "$1" && git rev-parse HEAD; }
cp "$root/.github/workflows/ci.yml" .github/workflows/
old=$(commit "one that CI passed on")
run() { printf '{"id":%s,"status":"completed","conclusion":"%s","head_sha":"%s","html_url":"https://x/%s"}' "$1" "$2" "$3" "$1"; }
echo '{"workflow_runs":[]}' >"$tmp/none.json"
echo "{\"workflow_runs\":[$(run 1 success "$old")]}" >"$tmp/old.json"

# `waits <exit code> <words of its answer>` for the newest commit.
waits() {
  local code=0 said
  said=$(bash "$root/tools/ci-wait.sh" 2>&1) || code=$?
  [ "$code" = "$1" ] || fail "exit code $code, not $1: $said"
  grep -qF -e "$2" <<<"$said" || fail "it does not say '$2': $said"
}

# Files that start no run: a Markdown file that `!**/*.md` leaves out, at the top and in a folder.
mkdir -p tools/deep
echo a >REVIEW.md && echo a >tools/deep/notes.md
commit "words" >/dev/null
waits 0 "the push changed only files that start none"
[ ! -e "$tmp/waited" ] || fail "it waited for a run that never comes"

# One that a later pattern takes in again, beside one that is left out.
echo a >CHANGELOG.md && echo b >REVIEW.md
new=$(commit "the changelog")
echo "{\"workflow_runs\":[$(run 2 success "$new")]}" >"$tmp/new.json"
waits 0 "CI passed on ${new:0:7}: https://x/2"
[ -e "$tmp/waited" ] || fail "it did not wait for the run"

# A run that failed is said with what failed, without the log's colours.
echo "{\"workflow_runs\":[$(run 3 failure "$new")]}" >"$tmp/new.json"
echo '{"jobs":[{"id":1,"name":"rust","conclusion":"failure","steps":[{"name":"The tests","conclusion":"failure"}]}]}' >"$tmp/jobs.json"
at=2026-12-24T01:02:03.0000000Z esc=$(printf '\033')
printf '%s\n' "$at ##[group]Run cargo" "$at $esc[31;1merror$esc[0m: it broke" "$at ##[error]exit code 1" >"$tmp/log"
waits 1 'job "rust" failed at: The tests'
waits 1 "    error: it broke"

# A scenario that failed in a part of the rust leg, whose scenarios are printed after the part's other tests: the step and
# its file are said, and so is the gate.
{
  echo "$at ##[group]Run cargo xtask ci --leg rust --part 2/2"
  echo "$at      Summary [  50.096s] 900 tests run: 900 passed, 13 skipped"
  echo "$at the scenarios of specs/features, which ran beside the tests above:"
  echo "$at        ✘  And monalisa is on 7 teams"
  echo "$at           Step failed:"
  echo "$at           Defined: specs/features/abuse-controls.feature:25:5"
  echo "$at         FAIL [   0.468s] (1/1) weft-features run::every_user_promise_in_specs_features_holds"
  echo "$at xtask: gate \`tests\` failed: the scenarios of specs/features, part 2/2, exited with exit status: 100"
  echo "$at ##[error]exit code 1"
} >"$tmp/log"
waits 1 "✘  And monalisa is on 7 teams"
waits 1 "Defined: specs/features/abuse-controls.feature:25:5"
waits 1 "the scenarios of specs/features, part 2/2, exited with"

# Each way nextest says that a test failed, which are those it lists after its `Summary`, and no test that passed.
lines=$root/tools/factory/nextest_lines_test.txt
{
  echo "$at ##[group]Run cargo xtask ci --leg rust"
  sed "s/^/$at /" "$lines"
  echo "$at ##[error]exit code 1"
} >"$tmp/log"
listed=$(awk '/^ +Summary \[/ {after = 1; next} after && /\[/' "$lines")
[ -n "$listed" ] || fail "no failed test in $lines"
while IFS= read -r line; do waits 1 "    $line"; done <<<"$listed"
if said=$(bash "$root/tools/ci-wait.sh" 2>&1); then fail "it passed: $said"; fi
if grep -E ' (PASS|LEAK) \[' <<<"$said" | grep -vF 'FAIL + LEAK ['; then fail "it says that a test failed which passed"; fi

# On main a push waits while a run is going, and a newer push takes its place: the wait goes on with that one's run, which
# checked this commit too (decision 0264).
newer=0123456789012345678901234567890123456789
echo "{\"workflow_runs\":[$(run 5 cancelled "$new")]}" >"$tmp/new.json"
echo "{\"workflow_runs\":[$(run 6 success "$newer"),$(run 5 cancelled "$new"),$(run 4 success "$old")]}" >"$tmp/old.json"
waits 0 "CI passed on ${newer:0:7}, which checked ${new:0:7}'s changes too: https://x/6"
echo "ci-wait_test: ok"
