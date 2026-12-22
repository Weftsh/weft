#!/bin/sh
# Whether a pull request may merge (decision 0242): its newest commit was used by QA and read by the reviewer, and
# both passed it; or the maintainer approved it after that commit was pushed. A label alone is not enough, because it
# stays on when somebody pushes again. A refusal here is not a fault in the code.
# Usage: tools/factory-check.sh <folder>, which holds what GitHub says (.github/workflows/factory.yml writes it):
#   pull.json      the pull request
#   comments.json  its comments, as a list of pages
#   events.json    its events, as a list of pages
#   pushes.json    the pushes to its branch, the newest first
#   people.json    [{"login", "permission"}] of whoever wrote its comments: what each may do in this repository
#   revert.json    {"head": <tree of its newest commit>, "before": <tree of main before its newest merge>}, or null
set -eu
dir=${1:?usage: tools/factory-check.sh <folder>}
said=$(jq -rn --slurpfile pull "$dir/pull.json" --slurpfile comments "$dir/comments.json" \
  --slurpfile events "$dir/events.json" --slurpfile pushes "$dir/pushes.json" \
  --slurpfile people "$dir/people.json" --slurpfile revert "$dir/revert.json" '
  def by_an_agent: (.performed_via_github_app.slug? // "") == "claude";
  # An app or a bot of any kind, which no approval may come from.
  def no_person: .performed_via_github_app != null or .actor.type != "User";
  # By what they may do here: author_association depends on who asks, and calls a member CONTRIBUTOR to a workflow.
  def one_of_us: .user.login as $login
    | any($people[0][]; .login == $login and (.permission == "admin" or .permission == "write"));
  def first_line: split("\n")[0] | sub("\\s+$"; "");
  # The newest verdict that starts with these words, and the commit it names.
  def verdict($words): [$comments[0][][] | select(by_an_agent and one_of_us) | (.body // "" | sub("^\\s+"; ""))
      | select(first_line == $words + ": PASS" or first_line == $words + ": BLOCK")
      | {pass: (first_line | endswith("PASS")), commit: ([scan("Commit `([0-9a-f]{40})`")[0]][0])}] | last;
  $pull[0] as $pr | $pr.head.sha as $commit | [$pr.labels[].name] as $labels
  # When the branch moved to this commit, which may have been on another branch long before.
  | (($pushes[0][0] | select(.after == $commit) | .timestamp) // null) as $pushed
  | ([$events[0][][] | select(.event == "labeled" and .label.name == "lundin-ok")] | last) as $approval
  | def wants($words; $who): verdict($words) as $v
      | if $v == null then "\($who) has not looked at it yet"
        elif $v.commit != $commit then "\($who) looked at an older commit"
        elif $v.pass | not then "\($who) found something to fix" else empty end;
  if $labels | index("lundin-ok") then
    if $approval == null or ($approval | no_person) then "no: an agent added lundin-ok, and only the maintainer may"
    elif $pushed == null or $approval.created_at <= $pushed then
      "no: lundin-ok is older than the newest commit: take it off and add it again to approve what is there now"
    else "yes: the maintainer approved this commit" end
  elif $labels | index("needs-lundin") then "no: it waits for the maintainer, who approves it with the label lundin-ok"
  elif $labels | index("review-pass") | not then "no: it has no review-pass label yet"
  elif $pr.head.ref | startswith("claude/revert-") then
    if $revert[0] != null and $revert[0].head != null and $revert[0].head == $revert[0].before
    then "yes: it undoes the newest merge and nothing else"
    else "no: a revert has to undo the newest merge and nothing else" end
  else [wants("TEST VERDICT"; "QA"), wants("VERDICT"; "the reviewer")] as $missing
    | if $missing == [] then "yes: QA and the reviewer passed this commit" else "no: " + ($missing | join(", and ")) end
  end')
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
