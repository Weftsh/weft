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
# `gh api <path> --jq .workflow_runs`, answering what the path asks for, as GitHub filters it.
cat >"$tmp/gh" <<'GH'
#!/usr/bin/env bash
set -euo pipefail
[ -z "${GH_DOWN:-}" ] || { echo "gh: no answer" >&2; exit 1; }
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
if GH_DOWN=1 "$here/main-runs.sh" passed 2>/dev/null; then fail "GitHub did not answer, and it said main had no run"; fi
echo '[]' >"$tmp/runs.json"
[ -z "$("$here/main-runs.sh" passed)" ] || fail "no run is no commit"
