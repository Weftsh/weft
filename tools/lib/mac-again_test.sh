#!/usr/bin/env bash
# mac-again.sh on what GitHub answered about four real runs (mac-again-answers/), each taken for a push's run on main.
# Run by `cargo xtask check` and by hand.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# All that was asked is in `asked`, a line each; what an issue or a comment says is in `body`.
cat >"$tmp/gh" <<'GH'
#!/usr/bin/env bash
set -euo pipefail
dir=$(dirname "$0")
path=$2 method=GET filter=. fields=
shift 2
while [ $# -gt 0 ]; do
  case "$1" in
    -X) method=$2; shift ;;
    --jq) filter=$2; shift ;;
    -f) case "$2" in body=*) echo "${2#body=}" >"$dir/body" ;; *) fields="$fields $2" ;; esac; shift ;;
  esac
  shift
done
echo "$method $path$fields" >>"$dir/asked"
case "$method $path" in *"${GH_DOWN:-nothing is down}"*) echo "gh: Bad gateway (HTTP 502)" >&2; exit 1 ;; esac
case "$method $path" in
  "GET repos/Weftsh/weft/actions/runs/77/attempts/2/jobs"*) answer=$(cat "$ANSWERS.jobs.json") ;;
  "GET repos/Weftsh/weft/check-runs/$(jq '.jobs[] | select(.name == "mac") | .id' "$ANSWERS.jobs.json")/annotations"*)
    answer=$(cat "$ANSWERS.annotations.json") ;;
  "GET repos/Weftsh/weft/actions/workflows/mac.yml/runs?"*"&event=push&"*) answer="{\"workflow_runs\": $PUSHED}" ;;
  "GET repos/Weftsh/weft/actions/workflows/mac.yml/runs?"*"&event=workflow_dispatch&"*) answer="{\"workflow_runs\": $ASKED}" ;;
  "GET repos/Weftsh/weft/issues?"*labels=stop-all*) answer=$STOPS ;;
  "GET repos/Weftsh/weft/issues?"*) answer=$ISSUES ;;
  GET*) echo "gh: Not Found (HTTP 404): $path" >&2; exit 1 ;;
  *) answer='{"html_url": "https://github.com/Weftsh/weft/issues/9"}' ;;
esac
jq -r "$filter" <<<"$answer"
GH
chmod +x "$tmp/gh"
export PATH="$tmp:$PATH" GITHUB_REPOSITORY=Weftsh/weft GITHUB_SERVER_URL=https://github.com GITHUB_RUN_ID=77 \
  GITHUB_RUN_ATTEMPT=2 GITHUB_SHA=1111111111111111111111111111111111111111 GITHUB_STEP_SUMMARY="$tmp/summary"

fail() { echo "mac-again_test: $1" >&2; cat "$tmp/asked" "$tmp/summary" "$tmp/out" >&2; exit 1; }
no_mac=51609305970 red=51621058935 stopped=51697369677 green=52046176408
own='{"id": 77, "status": "in_progress"}'
alone="[$own, {\"id\": 70, \"status\": \"completed\"}]"
had=2222222222222222222222222222222222222222
told='[{"number": 4, "title": "Another"}, {"number": 5, "title": "No Mac came for main", "pull_request": {}},
  {"number": 6, "title": "No Mac came for main"}]'

# after <run> [<variable>=<value>...]: the script after that run, and whether it went well.
after() {
  rm -f "$tmp/body"
  : >"$tmp/asked"
  : >"$tmp/summary"
  local run=$1
  shift
  env ANSWERS="$here/mac-again-answers/$run" GITHUB_REF=refs/heads/main COUNT=1 PUSHED="$alone" ASKED='[]' COMMIT= STOPS='[]' ISSUES='[]' "$@" \
    "$here/mac-again.sh" >"$tmp/out" 2>&1
}
wrote() { grep -v '^GET ' "$tmp/asked" || true; }
says() { grep -qF -- "$1" "$tmp/$2" || fail "$2 does not say: $1"; }
start='POST repos/Weftsh/weft/actions/workflows/mac.yml/dispatches ref=main inputs[count]='

# As specs/tla/MacRuns.tla has it: the look for another run is the last thing before the request, which is the last of all.
for count in 1 2 3 4 5; do
  after $no_mac COUNT=$count || fail "run $count failed"
  [ "$(wrote)" = "$start$((count + 1))" ] || fail "run $count did not start run $((count + 1)), or did more"
  [ "$(tail -n 3 "$tmp/asked" | sed 's/^GET .*mac.yml.*&\(event=[a-z_]*\)&.*/\1/')" = "event=push
event=workflow_dispatch
$start$((count + 1))" ] || fail "something came between the look for another run and the request"
done
says "run 6 of 6" summary

after $no_mac COUNT=6 || fail "the sixth failed"
[ "$(wrote)" = "POST repos/Weftsh/weft/issues title=No Mac came for main labels[]=needs-lundin" ] || fail "the sixth opens one issue, and no more"
for text in "Nothing is known to be wrong" "$GITHUB_SHA" "https://github.com/Weftsh/weft/actions/runs/77" \
  "gh api -X POST repos/Weftsh/weft/actions/workflows/mac.yml/dispatches -f ref=main"; do
  says "$text" body
done
after $no_mac COUNT=6 ISSUES="$told" || fail "the sixth failed with an issue open"
[ "$(wrote)" = "POST repos/Weftsh/weft/issues/6/comments" ] || fail "the open issue gets a comment, and no second one is opened"
says "$GITHUB_SHA" body

# A run that is not over checks main as it is when it starts, whichever push it is of: also with a lower id.
for count in 1 6; do
  for other in 78 76; do
    waits="{\"id\": $other, \"status\": \"pending\"}"
    # This one was asked for, as the later ones of a row are.
    after $no_mac COUNT=$count PUSHED="[$waits]" ASKED="[$own]" || fail "another run is no failure"
    [ -z "$(wrote)" ] || fail "run $other waits, and will check main"
    says "actions/runs/$other" summary
  done
done
# One that is over will check nothing more, however it ended: also with a higher id.
for ended in success failure cancelled; do
  after $no_mac PUSHED="[{\"id\": 78, \"status\": \"completed\", \"conclusion\": \"$ended\"}, $own]" || fail "a run that is over"
  [ "$(wrote)" = "${start}2" ] || fail "a run with a higher id that is over ($ended) was taken for one that checks these changes"
done
after $no_mac STOPS='[{"number": 3}]' || fail "stop-all is no failure"
[ -z "$(wrote)" ] || fail "it started a run while an open issue has stop-all"
says "stop-all" summary
after $no_mac STOPS='[{"number": 3, "pull_request": {}}]' || fail "a pull request with stop-all"
[ -n "$(wrote)" ] || fail "a pull request's label is no issue's"

# One that a Mac took, or that was stopped before one came.
for run in $red $green $stopped; do
  after $run || fail "$run failed"
  [ -z "$(wrote)" ] || fail "$run asked for something"
done
for run in $red $green; do
  after $run ISSUES="$told" || fail "$run failed with an issue open"
  [ "$(wrote)" = "POST repos/Weftsh/weft/issues/6/comments
PATCH repos/Weftsh/weft/issues/6 state=closed" ] || fail "$run, which a Mac took, did not close the issue"
  says "https://github.com/Weftsh/weft/actions/runs/77" body
  # The commit that the Mac had. Where it did not say, the run's own, and not as one that a Mac had.
  says "of \`$GITHUB_SHA\` and did not say which commit it had" body
  after $run ISSUES="$told" COMMIT=$had || fail "$run failed with the commit it had"
  says "on \`$had\`" body
  if grep -qF "$GITHUB_SHA" "$tmp/body"; then fail "$run named another commit than the Mac had"; fi
done
after $stopped ISSUES="$told" || fail "a stopped run failed with an issue open"
[ -z "$(wrote)" ] || fail "a run that was stopped closed the issue"

for ref in refs/pull/997/merge refs/heads/claude/mine; do
  after $no_mac GITHUB_REF=$ref || fail "$ref is no failure"
  [ ! -s "$tmp/asked" ] || fail "it did something for $ref"
done

# Not answered, or refused: red, with the reason, and nothing was started.
for down in /jobs /annotations labels=stop-all event=push event=workflow_dispatch /dispatches; do
  if after $no_mac GH_DOWN=$down; then fail "GitHub did not answer $down, and it was green"; fi
  says "::error::" out
  says "Bad gateway" out
  says "GitHub" summary
  [ $down = /dispatches ] || [ -z "$(wrote)" ] || fail "it went on without an answer to $down"
done
for down in creator= "POST repos/Weftsh/weft/issues"; do
  if after $no_mac COUNT=6 GH_DOWN="$down"; then fail "GitHub did not answer $down, and it was green"; fi
  says "::error::" out
done
if after $green ISSUES="$told" GH_DOWN=PATCH; then fail "the issue stayed open, and it was green"; fi
# A list without this run is not GitHub's newest.
if after $no_mac PUSHED='[{"id": 76, "status": "queued"}, {"id": 70, "status": "completed"}]'; then fail "it trusted a list of runs that lacks its own"; fi
[ -z "$(wrote)" ] || fail "it started a run after a list that lacks its own"
# A count that is none could start runs without end.
for count in 0 7 -1 06 1x; do
  if after $no_mac COUNT=$count; then fail "it took $count for a count"; fi
  [ -z "$(wrote)" ] || fail "it did something with the count $count"
done
