#!/usr/bin/env bash
# main-runs.sh against a GitHub that lists, as the real one does, a fork's pull request among the runs on main: the
# newest and the only one that passed on its commit. Run by `cargo xtask check` and by hand.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

cat >"$tmp/runs.json" <<'RUNS'
[{"id":9,"event":"pull_request","conclusion":"success","head_sha":"fork"},
 {"id":8,"event":"push","conclusion":"failure","head_sha":"red"},
 {"id":7,"event":"workflow_dispatch","conclusion":"success","head_sha":"byhand"},
 {"id":5,"event":"push","conclusion":"success","head_sha":"green"}]
RUNS
# `gh api <path> --jq .workflow_runs`, answering what the path asks for, as GitHub filters it. `kept.json` has what each run
# of the heavy suites kept, by the run's id.
cat >"$tmp/gh" <<'GH'
#!/usr/bin/env bash
set -euo pipefail
case "$2" in *"${GH_DOWN:-nothing is down}"*) echo "gh: no answer" >&2; exit 1 ;; esac
echo "$2" >>"$(dirname "$0")/asked"
case "$2" in
  */artifacts\?name=walk*)
    run=${2#*/runs/}
    jq -c --arg run "${run%%/*}" '.[$run] // []' "$(dirname "$0")/kept.json"
    exit ;;
esac
event=$(grep -o 'event=[a-z_]*' <<<"$2" | cut -d= -f2 || true)
status=$(grep -o 'status=success' <<<"$2" || true)
jq -c --arg event "$event" --arg status "$status" \
  'map(select(($event == "" or .event == $event) and ($status == "" or .conclusion == "success")))' "$(dirname "$0")/runs.json"
GH
chmod +x "$tmp/gh"
export PATH="$tmp:$PATH"

fail() { echo "main-runs_test: $1" >&2; exit 1; }
[ "$("$here/main-runs.sh" passed)" = byhand ] || fail "a fork's run, or an older one, was taken for the newest that passed"
[ "$("$here/main-runs.sh" list | jq -c 'map(.id)')" = "[8,7,5]" ] || fail "a run that is not this repository's own is listed"
if GH_DOWN=/ "$here/main-runs.sh" passed 2>/dev/null; then fail "GitHub did not answer, and it said main had no run"; fi
if GH_DOWN=event=workflow_dispatch "$here/main-runs.sh" passed >/dev/null 2>&1; then fail "half an answer passed for all the runs"; fi
: >"$tmp/asked"
[ "$("$here/main-runs.sh" newest mac.yml)" = 8 ] || fail "not the newest run of main, or a fork's"
if grep -v 'mac.yml/runs?' "$tmp/asked"; then fail "another workflow was asked for its newest run"; fi
if GH_DOWN=event=workflow_dispatch "$here/main-runs.sh" newest mac.yml >/dev/null 2>&1; then fail "half an answer has a newest run"; fi
echo '[]' >"$tmp/runs.json"
[ -z "$("$here/main-runs.sh" passed)" ] || fail "no run is no commit"
[ -z "$("$here/main-runs.sh" newest mac.yml)" ] || fail "no run is no id"

# The heavy suites: a fork's run, one that is going, one for other suites alone, one whose walk ran twice, and older ones.
jq -n '(now - 3 * 86400 | todate) as $new | (now - 8 * 86400 | todate) as $old |
  [{id: 29, event: "pull_request", created_at: $new}, {id: 28, event: "workflow_dispatch", created_at: $new},
   {id: 27, event: "workflow_dispatch", created_at: $new}, {id: 26, event: "workflow_dispatch", created_at: $new},
   {id: 25, event: "workflow_dispatch", created_at: $new}, {id: 24, event: "workflow_dispatch", created_at: $old}]' >"$tmp/runs.json"
walked() { : >"$tmp/asked"; echo "$1" >"$tmp/kept.json"; "$here/main-runs.sh" walked; }
all='"29":[{"id":290}],"25":[{"id":250}],"24":[{"id":240}]'
# In a variable first: bash 3.2, a Mac's, takes `"$(walked "{a,b}")"` apart at each comma.
twice="{$all,\"26\":[{\"id\":260,\"expired\":false},{\"id\":261,\"expired\":false}]}"
[ "$(walked "$twice")" = 261 ] || fail "not the newest walk of main"
if grep -v 'heavy.yml/runs?\|/artifacts?' "$tmp/asked"; then fail "another workflow was asked for its walk"; fi
gone="{$all,\"26\":[{\"id\":260,\"expired\":true}]}"
[ "$(walked "$gone")" = 250 ] || fail "a walk GitHub no longer keeps was taken"
[ -z "$(walked '{"29":[{"id":290}],"24":[{"id":240}]}')" ] || fail "a fork's walk, or one of eight days ago, was taken"
if GH_DOWN=/ walked '{}' 2>/dev/null; then fail "GitHub did not answer, and it said main was not walked"; fi

# Any workflow and artifact, for a run that must not find itself: what it is, of which commit, and what it kept.
jq 'map(.head_sha = "c\(.id)")' "$tmp/runs.json" >"$tmp/new" && mv "$tmp/new" "$tmp/runs.json"
kept() { : >"$tmp/asked"; echo "$1" >"$tmp/kept.json"; shift; "$here/main-runs.sh" kept heavy.yml walk-answers "$@"; }
own="{$all,\"27\":[{\"id\":270}],\"26\":[{\"id\":260}]}"
[ "$(kept "$own")" = "27 c27 270" ] || fail "not the newest run that kept it, or a fork's"
[ "$(kept "$own" 27)" = "26 c26 260" ] || fail "a run was compared with itself"
[ "$(kept "{$all}" 27)" = "25 c25 250" ] || fail "a run that kept none was not passed over"
if grep -v 'heavy.yml/runs?\|/artifacts?name=walk-answers&' "$tmp/asked"; then fail "another workflow or artifact was asked for"; fi
[ -z "$(kept '{"29":[{"id":290}]}')" ] || fail "a fork's run was taken for one of main"
for down in event=workflow_dispatch /artifacts; do
  if GH_DOWN=$down kept "$own" 2>/dev/null; then fail "GitHub did not answer for $down, and it said nothing was kept"; fi
done
