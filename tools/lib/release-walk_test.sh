#!/usr/bin/env bash
# release-walk.sh against a GitHub that has the runs of heavy.yml each case makes up, in a repository of its own whose
# commit somebody walked, or nobody did. Needs no network. Run by `cargo xtask check` and by hand.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export GITHUB_REPOSITORY=Weftsh/weft GITHUB_SERVER_URL=https://github.com RELEASE_BRANCH=release/v1.2.3
export GITHUB_OUTPUT="$tmp/output" GITHUB_STEP_SUMMARY="$tmp/summary" ANSWERS="$tmp/answers"
unset GH_DOWN

mkdir -p "$tmp/bin" "$tmp/tree/tools/lib" "$tmp/tree/tools/walk/recorded" "$tmp/tree/bins"
cp "$here/release-walk.sh" "$tmp/tree/tools/lib/"
cp "$here/../walk/walked.sh" "$tmp/tree/tools/walk/"
cd "$tmp/tree"
echo one >bins/a.rs
commit() { git add -A && git -c user.name=t -c user.email=t@example.com -c commit.gpgsign=false commit -qm "$1"; }
git init -q && commit "nobody has walked this"
head=$(git rev-parse HEAD)
# A Release run is of main, whichever commit it releases: what GitHub calls the run's own is never asked for.
export GITHUB_SHA=3333333333333333333333333333333333333333 GITHUB_REF_NAME=main
# The line a whole walk writes down.
ids=$(git ls-tree HEAD bins | awk '{print $3 " " $4}')

# `gh api [--paginate] <path> [--jq <filter>]`: a run is there for its own commit alone, as GitHub filters them.
cat >"$tmp/bin/gh" <<'GH'
#!/usr/bin/env bash
set -euo pipefail
shift
[ "$1" != --paginate ] || shift
case "$1" in *"${GH_DOWN:-nothing is down}"*) echo "gh: HTTP 502" >&2; exit 1 ;; esac
case "$1" in */artifacts/*/zip) exec cat "$ANSWERS/$(basename "$(dirname "$1")").zip" ;; esac
case "$1" in
  */heavy.yml/runs\?*) sha=$(grep -o 'head_sha=[0-9a-f]*' <<<"$1" | cut -d= -f2)
    jq --arg sha "$sha" '{workflow_runs: map(select(.head_sha == $sha))}' "$ANSWERS/runs.json" ;;
  */jobs\?*) cat "$ANSWERS/jobs-$(cut -d/ -f6 <<<"$1").json" ;;
  */artifacts\?name=walk-steps*) cat "$ANSWERS/artifacts-$(cut -d/ -f6 <<<"$1").json" ;;
  *) echo "gh: nobody told this stand-in of $1" >&2; exit 1 ;;
esac | jq -r "$3"
GH
chmod +x "$tmp/bin/gh"
export PATH="$tmp/bin:$PATH"

fail() { printf 'release-walk_test: %s: %s\n%s\n--- summary\n%s\n' "$case" "$1" "$said" "$(cat "$tmp/summary")" >&2; exit 1; }
# What GitHub has from here on: no run, and nobody's walk committed.
begin() { case=$1; rm -rf "$ANSWERS" tools/walk/recorded/walked; mkdir "$ANSWERS"; echo '[]' >"$ANSWERS/runs.json"; }
recorded() { printf '%s\t%s\n' 1111111111111111111111111111111111111111 "$ids" >tools/walk/recorded/walked; }
run() { # <id> <the walk's status> <its conclusion, or null> [<commit>]
  jq --argjson id "$1" --arg sha "${4:-$head}" '. + [{id: $id, head_sha: $sha}]' "$ANSWERS/runs.json" >"$ANSWERS/new"
  mv "$ANSWERS/new" "$ANSWERS/runs.json"
  echo "{\"jobs\": [{\"name\": \"load\", \"status\": \"completed\", \"conclusion\": \"success\"},
    {\"name\": \"walk\", \"status\": \"$2\", \"conclusion\": $3}]}" >"$ANSWERS/jobs-$1.json"
  echo '{"artifacts": []}' >"$ANSWERS/artifacts-$1.json"
}
steps() { # <run>: its walk-steps, the second the walk of this run made
  echo '{"artifacts": [{"id": 70, "expired": false}, {"id": 71, "expired": false}]}' >"$ANSWERS/artifacts-$1.json"
  : >"$ANSWERS/70.zip"
  python3 -c 'import sys, zipfile; zipfile.ZipFile(sys.argv[1], "w").writestr("steps.txt", sys.stdin.read())' "$ANSWERS/71.zip"
}
# <exit status> <by> [<reason>]: what it ends in and hands on; what it said is in $said.
ends() {
  local code=0
  : >"$tmp/output"; : >"$tmp/summary"
  said=$(bash tools/lib/release-walk.sh "${3:-}" 2>&1) || code=$?
  [ "$code" = "$1" ] || fail "it ended in $code, not $1"
  [ "$(cat "$tmp/output")" = "${2:+by=$2}" ] || fail "it handed on $(cat "$tmp/output"), not ${2:-nothing}"
}
says() { grep -qF -- "$1" <<<"$said" || fail "it does not say: $1"; }
shows() { grep -qF -- "$1" "$tmp/summary" || fail "the summary does not say: $1"; }
hides() { ! grep -qF -- "$1" "$tmp/summary" || fail "the summary says: $1"; }
page=https://github.com/Weftsh/weft/actions/runs

begin "walked by the suite"
run 8 completed '"failure"'; run 7 completed '"success"'
steps 7 <<'STEPS'
ok       shop       a visitor buys  1.2 s
known    shop       a *slow* one waits  3 s
not-here certificates Let's Encrypt asks, 2 s later  ? s
known    env        a variable <script>  0.4 s
ok-now   env        works again  1 s
STEPS
ends 0 suite
says "$page/7"
shows "$page/7"
shows "2 steps are known to be broken"
shows "1 could not be done"
shows '- **shop**: a \*slow\* one waits'
shows '- **env**: a variable \<script\>'
shows "- **certificates**: Let's Encrypt asks, 2 s later"
hides "works again"; hides "a visitor buys"
ends 0 suite "nobody had the time"
says "not needed"
hides "nobody had the time"

begin "no walk-steps"
run 7 completed '"success"'
ends 0 suite
shows "$page/7"; shows "could not be read"
case="walk-steps that is no archive"
steps 7 <<<"ok       shop       a visitor buys  1.2 s"
echo "not a zip" >"$ANSWERS/71.zip"
ends 0 suite
shows "$page/7"; shows "could not be read"
case="walk-steps with nothing in it"
steps 7 </dev/null
ends 0 suite
shows "could not be read"
case="walk-steps GitHub does not hand out"
steps 7 <<<"ok       shop       a visitor buys  1.2 s"
GH_DOWN=/zip ends 0 suite
shows "could not be read"
ends 0 suite
shows "0 steps are known to be broken"

begin "walked by hand"
recorded
ends 0 hand
says "was walked at 1111111"
shows "1111111111111111111111111111111111111111"; shows "no run to link and no counts"
begin "walked by both"
recorded; run 7 completed '"success"'
ends 0 suite
shows "$page/7"; hides 1111111

begin "walked by neither"
ends 1 ""
says "::error::nobody has walked what this commit ships: changed since the last walk (none): bins"
says "gh api -X POST repos/Weftsh/weft/actions/workflows/heavy.yml/dispatches -f ref=release/v1.2.3 -f 'inputs[suites]=walk'"
ends 1 "" "   "
ends 0 nobody "a *fix* that
::error::cannot wait"
shows '**Not walked:** a \*fix\* that ::error::cannot wait'
! grep -q '^::error::' <<<"$said" || fail "a line of the reason's own is a command to the runner"

for how in '"failure"' '"cancelled"' '"skipped"' '"timed_out"' null; do
  begin "a suite whose walk is $how"
  if [ "$how" = null ]; then run 7 in_progress null; else run 7 completed "$how"; fi
  ends 1 ""
  [ "$how" = '"skipped"' ] || says "$page/7"
  ends 0 nobody "why"
  recorded
  ends 0 hand
done
begin "a suite on another commit"
run 7 completed '"success"' 2222222222222222222222222222222222222222
run 8 completed '"success"' "$GITHUB_SHA"
ends 1 ""
# A GitHub that no longer knew `head_sha` would list every commit's.
case="a run of another commit, listed all the same"
sed -i.was 's/map(select(.head_sha == $sha))/./' "$tmp/bin/gh"
ends 1 ""
mv "$tmp/bin/gh.was" "$tmp/bin/gh"

for down in heavy.yml jobs; do
  begin "GitHub does not answer for $down"
  run 7 completed '"success"'
  export GH_DOWN=$down
  ends 1 ""
  says "GitHub did not say"
  ends 0 nobody "why"
  says "GitHub did not say"
  recorded
  ends 0 hand
  says "GitHub did not say"
  unset GH_DOWN
done
