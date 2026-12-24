#!/bin/sh
# Whether a pull request may merge (decisions 0242, 0256): its newest commit was used by QA and read by the reviewer, and
# both passed it, or passed one that only merges of `main` came after, each as git makes it by itself. What the merger
# wants the reviewer to call sound was called so (tools/factory/merge.py). No person is waited for. A label alone is not
# enough, because it stays on when somebody pushes again. A refusal here is not a fault in the code.
# It asks GitHub itself, so that a test sees what it does when GitHub does not answer. Each answer goes to a file by a
# command of its own: `set -e` stops at one that fails, and does not see a `$(gh ...)` that fails inside another command.
# Usage: tools/factory-check.sh <number of the pull request> <folder for the answers>
# Needs `gh`, `jq`, python3, GITHUB_REPOSITORY and tools/factory/merge.py below the folder it runs in, and for a verdict on
# an earlier commit git 2.41 and a checkout there.
set -eu
number=${1:?usage: tools/factory-check.sh <number> <folder>}
dir=${2:?usage: tools/factory-check.sh <number> <folder>}
repo="repos/${GITHUB_REPOSITORY:?}"
mkdir -p "$dir"
# Asked now and not read from the event, which holds the labels as they were when it was sent: of two runs that start
# one after the other, both give the answer for what is there now.
gh api "$repo/pulls/$number" > "$dir/pull.json"
gh api --paginate --slurp "$repo/issues/$number/comments?per_page=100" > "$dir/comments.json"
gh api --paginate --slurp "$repo/pulls/$number/files?per_page=100" > "$dir/files.json"
# What each author of a verdict may do in this repository.
jq -r '[.[][] | select(.performed_via_github_app.slug? == "claude" and .user.type == "User") | .user.login] | unique[]' \
  "$dir/comments.json" > "$dir/logins"
: > "$dir/people.json"
while read -r login; do
  gh api "$repo/collaborators/$login/permission" >> "$dir/people.json"
done < "$dir/logins"
# For a revert: its newest commit, and what `main` held before its newest merge.
echo null > "$dir/head.json"
echo null > "$dir/before.json"
if [ "$(jq -r '.head.ref | startswith("claude/revert-")' "$dir/pull.json")" = true ]; then
  gh api "$repo/commits/main" > "$dir/main.json"
  before=$(jq -r 'select(.parents | length == 2) | .parents[0].sha' "$dir/main.json")
  if [ -n "$before" ]; then
    commit=$(jq -r .head.sha "$dir/pull.json")
    gh api "$repo/commits/$commit" > "$dir/head.json"
    gh api "$repo/commits/$before" > "$dir/before.json"
  fi
fi
# What the changed files ask for, by the function the merger asks: two lists did differ. Without an answer nothing merges.
if ! python3 -I -B -c 'import json, sys
sys.path.insert(0, "tools/factory")
import merge
pull, pages = (json.load(open(path, encoding="utf-8")) for path in sys.argv[1:])
asked = merge.asked_of([file for page in pages for file in page], pull["changed_files"])
print(json.dumps({"sound": dict(asked["sound"]), "migration": bool(asked["migration"])}))' \
  "$dir/pull.json" "$dir/files.json" > "$dir/asked.json" 2> "$dir/why" || [ ! -s "$dir/asked.json" ]; then
  echo "::error::What the changed files ask for could not be found out: $(tail -n 1 "$dir/why")"
  exit 1
fi
: > "$dir/counts"
answer() {
  jq -rn --rawfile counts "$dir/counts" --slurpfile pull "$dir/pull.json" --slurpfile comments "$dir/comments.json" \
    --slurpfile asked "$dir/asked.json" --slurpfile people "$dir/people.json" \
    --slurpfile head "$dir/head.json" --slurpfile before "$dir/before.json" '
  def by_an_agent: (.performed_via_github_app.slug? // "") == "claude";
  # By what they may do here: author_association depends on who asks, and calls a member CONTRIBUTOR to a workflow.
  def one_of_us: .user.login as $login
    | any($people[]; .user.login == $login and (.permission == "admin" or .permission == "write"));
  def lines: split("\n") | map(sub("\\s+$"; ""));
  def first_line: lines[0];
  # The newest verdict that starts with these words, and the commit it names.
  def verdict($words): [$comments[0][][] | select(by_an_agent and one_of_us) | (.body // "" | sub("^\\s+"; ""))
      | select(first_line == $words + ": PASS" or first_line == $words + ": BLOCK")
      | {pass: (first_line | endswith("PASS")), commit: ([scan("Commit `([0-9a-f]{40})`")[0]][0]),
          sound: ([lines[] | select(startswith("Architecture:"))] | unique == ["Architecture: sound"])}] | last;
  $pull[0] as $pr | $pr.head.sha as $commit | [$pr.labels[].name] as $labels
  # The commits a verdict may name: the newest, and what `still_counts` found. A data migration was tested on the `main` of
  # that day, so there only the newest counts, as for the merger.
  | [$commit, (if $asked[0].migration then empty else $counts | split("\n")[] end)] as $current
  # Whether it is a revert whose tree is what `main` held before its newest merge. What is not known for sure is not one,
  # and goes the way of any other change: this only ever adds a way in, and never takes the one by the verdicts away.
  | [$head[0], $before[0] | .commit.tree.sha? // "" | select(test("^[0-9a-f]{40}$"))] as $trees
  | (($trees | length) == 2 and $trees[0] == $trees[1]) as $exact
  | def wants($words; $who): verdict($words) as $v
      | if $v == null then "\($who) has not looked at it yet"
        elif any($current[]; . == $v.commit) | not then "\($who) looked at an older commit"
        elif $v.pass | not then "\($who) found something to fix" else empty end;
  if $labels | index("review-pass") | not then "no: it has no review-pass label yet"
  elif $exact and ($asked[0].migration | not) then "yes: it undoes the newest merge and nothing else"
  else [wants("TEST VERDICT"; "QA"), wants("VERDICT"; "the reviewer")] as $missing
    | if $missing != [] then "no: " + ($missing | join(", and "))
      elif $asked[0].sound != {} and (verdict("VERDICT").sound | not) then
        "no: it changes \($asked[0].sound | keys | join(", and ")), and the reviewer did not write `Architecture: sound`"
      else "yes: QA and the reviewer passed this commit, or one that only `main` was merged into since" end
  end'
}
# The commits that nothing but merges of `main` came after, by the function the merger asks (tools/factory/merge.py): two
# rules would differ one day. It stops by itself before the job's time is over.
still_counts() {
  gh api "$repo/commits/main" > "$dir/main.json" &&
    python3 -I -B -c 'import signal, sys
signal.alarm(45)
sys.path.insert(0, "tools/factory")
import merge
print(*merge.only_main_after(*sys.argv[1:]), sep="\n")' \
      "$(jq -r .head.sha "$dir/pull.json")" "$(jq -r .sha "$dir/main.json")" > "$dir/counts"
}
said=$(answer)
case $said in
  *"looked at an older commit"*)
    # What cannot be found out covers nothing: the first answer stands, and names the verdict.
    if still_counts 2> "$dir/why"; then
      said=$(answer)
    else
      echo "What came after the verdict could not be found out: $(tail -n 1 "$dir/why")"
    fi
    ;;
esac
case $said in
  yes:*) echo "May merge:${said#yes:}" ;;
  no:*)
    echo "::error::Not to be merged yet:${said#no:}. This is the factory's own gate and not a fault in the code (decision 0242)."
    exit 1
    ;;
  *)
    echo "::error::tools/factory-check.sh could not tell whether this may merge: $said"
    exit 1
    ;;
esac
