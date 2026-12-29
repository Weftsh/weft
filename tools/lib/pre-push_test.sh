#!/usr/bin/env bash
# What .githooks/pre-push says of main before a push to it, with a stand-in for GitHub and commits that are not in the clone.
# Run by `cargo xtask check` and by hand, also with a Mac's bash 3.2.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
fail() { echo "pre-push_test: $1" >&2; exit 1; }

mkdir -p "$tmp/bin" "$tmp/repo/tools/lib"
cp "$root/tools/lib/main-runs.sh" "$tmp/repo/tools/lib/"
# `gh api <path> --jq <filter>`. `main` has main's commits, the oldest first: without it GitHub does not say which is newer.
cat >"$tmp/bin/gh" <<'GH'
#!/usr/bin/env bash
set -euo pipefail
case "$2" in
  */runs\?*event=push*) cat "$FAKE/runs.json" ;;
  */runs\?*) echo '{"workflow_runs":[]}' ;;
  */compare/*...main)
    after=${2##*/compare/}
    jq -R . "$FAKE/main" | jq -s --arg after "${after%...main}" '{commits: (.[index($after) + 1:] | map({sha: .}))}'
    ;;
  *) echo "gh: asked for $2" >&2; exit 1 ;;
esac | jq -r "$4"
GH
chmod +x "$tmp/bin/gh"
export FAKE=$tmp PATH="$tmp/bin:$PATH"
unset WEFT_FIXES_MAIN
cd "$tmp/repo"
git init -q

older=0123456789012345678901234567890123456789
newer=${older//0/a}
newest=${older//0/b}
run() { printf '{"id":%s,"status":"completed","conclusion":"%s","head_sha":"%s","html_url":"https://x/%s"}' "$1" "$2" "$3" "$1"; }
runs() { local IFS=,; echo "{\"workflow_runs\":[$*]}" >"$tmp/runs.json"; }
knows() { printf '%s\n' "$older" "$newer" "$newest" >"$tmp/main"; }

# `pushes <exit code> <words of its answer, or nothing for none> [<branch>]`
pushes() {
  local code=0 said
  said=$(echo "refs/heads/x $newest refs/heads/${3:-main} $newer" | bash "$root/.githooks/pre-push" 2>&1) || code=$?
  [ "$code" = "$1" ] || fail "exit code $code, not $1: $said"
  if [ -z "$2" ]; then
    [ -z "$said" ] || fail "it says: $said"
  else
    grep -qF -e "$2" <<<"$said" || fail "it does not say '$2': $said"
  fi
}

# An older commit's run that was created later neither hides the newer one's failure nor makes its pass read as red, and a
# cancelled one says nothing.
knows
runs "$(run 4 cancelled "$newest")" "$(run 3 success "$older")" "$(run 2 failure "$newer")"
pushes 1 "main is red: CI's last finished run, on ${newer:0:7}, ended in failure: https://x/2"
pushes 0 "" a-branch
WEFT_FIXES_MAIN=1 pushes 0 ""
runs "$(run 4 cancelled "$newest")" "$(run 3 failure "$older")" "$(run 2 success "$newer")"
pushes 0 ""

# The other order, and two runs of one commit: the later one counts.
runs "$(run 3 failure "$newer")" "$(run 2 success "$older")"
pushes 1 "on ${newer:0:7}, ended in failure"
runs "$(run 3 success "$newer")" "$(run 2 failure "$newer")" "$(run 1 failure "$older")"
pushes 0 ""
runs
pushes 0 ""

# GitHub does not say which commit is newer, or which runs there are.
runs "$(run 3 failure "$older")" "$(run 2 success "$newer")"
rm "$tmp/main"
pushes 0 "main's CI was not checked"
knows
rm "$tmp/runs.json"
pushes 0 "main's CI was not checked"
echo "pre-push_test: ok"
