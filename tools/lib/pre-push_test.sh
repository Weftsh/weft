#!/usr/bin/env bash
# What .githooks/pre-push says of main before a push to it, with a stand-in for GitHub and commits that are not in the clone,
# and what it asks the changelog's gate of every other branch, with a stand-in for cargo.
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
# `cargo xtask pushed <commit>`: writes down what it is asked, and answers as the file named for the commit does.
cat >"$tmp/bin/cargo" <<'CARGO'
#!/usr/bin/env bash
cat >/dev/null
echo "$*" >>"$FAKE/asked"
if [ -f "$FAKE/answer-$3" ]; then . "$FAKE/answer-$3"; fi
CARGO
chmod +x "$tmp/bin/gh" "$tmp/bin/cargo"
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

# The note of what is pushed. `push <exit code> <what it asks the gate about> <line git gives the hook>...`, its answer in $said.
none=${older//[0-9]/0}
push() {
  local code=0 want=$1 about=$2
  shift 2
  : >"$tmp/asked"
  said=$(printf '%s\n' "$@" | "$BASH" "$root/.githooks/pre-push" 2>&1) || code=$?
  [ "$code" = "$want" ] || fail "exit code $code, not $want: $said"
  [ "$(sed 's/^xtask pushed //' "$tmp/asked" | tr '\n' ' ')" = "$about" ] || fail "it asks: $(cat "$tmp/asked")"
}
says() { grep -qF -e "$1" <<<"$said" || fail "it does not say '$1': $said"; }
one_line() { [ "$(wc -l <<<"$said")" -eq 1 ] || fail "more than a line: $said"; }
runs "$(run 1 success "$newest")"
a="refs/heads/a $older refs/heads/a $none"
b="refs/heads/b $newer refs/heads/b $none"
main="refs/heads/a $newest refs/heads/main $older"

# The gate's own message, and what is pushed is what is asked about.
echo 'echo "xtask: no note" >&2; exit 3' >"$tmp/answer-$older"
push 1 "$older " "$a"
says "xtask: no note"
says "refs/heads/a"
push 0 "$newer " "$b"
[ -z "$said" ] || fail "it says: $said"
# Each branch of a push, and one refusal is enough, in either order.
push 1 "$older $newer " "$a" "$b"
push 1 "$newer $older " "$b" "$a"
# Neither a branch that goes, nor a tag, nor main.
push 0 "" "(delete) $none refs/heads/a $older" "refs/tags/v1 $older refs/tags/v1 $none" "$main"
[ -z "$said" ] || fail "it says: $said"
# A push with main in it is held by a red main as before, and by a branch beside it.
push 1 "$older " "$main" "$a"
runs "$(run 1 failure "$newest")"
push 1 "$newer " "$b" "$main"
says "main is red"

# What git could not say, as the gate says it, and a gate that gives no answer: one line, and the push goes ahead.
echo 'echo "the note was not checked here" >&2' >"$tmp/answer-$older"
push 0 "$older " "$a"
says "the note was not checked here"
one_line
for code in 1 101; do
  printf 'echo "error: it does not build" >&2\necho more >&2\nexit %s\n' "$code" >"$tmp/answer-$older"
  push 0 "$older " "$a"
  says "was not checked"
  one_line
done
mkdir "$tmp/without"
said=$(PATH=$tmp/without "$BASH" "$root/.githooks/pre-push" 2>&1 <<<"$a") || fail "without cargo it refuses: $said"
says "was not checked"
one_line
echo "pre-push_test: ok"
