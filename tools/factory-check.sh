#!/bin/sh
# Whether a pull request may merge (decision 0242): its newest commit was used by QA and read by the reviewer, and
# both passed it. A change to the rules, the checks or the pipeline was also called sound by the reviewer. No person is
# waited for. A label alone is not enough, because it stays on when somebody pushes again. A refusal here is not a fault
# in the code.
# Usage: tools/factory-check.sh <folder>, which holds what GitHub says (.github/workflows/factory.yml writes it):
#   pull.json      the pull request
#   comments.json  its comments, as a list of pages
#   files.json     the files it changes, as a list of pages
#   people.json    [{"login", "permission"}] of whoever wrote its comments: what each may do in this repository
#   revert.json    {"head": <tree of its newest commit>, "before": <tree of main before its newest merge>}, or null
set -eu
dir=${1:?usage: tools/factory-check.sh <folder>}
said=$(jq -rn --slurpfile pull "$dir/pull.json" --slurpfile comments "$dir/comments.json" \
  --slurpfile files "$dir/files.json" --slurpfile people "$dir/people.json" --slurpfile revert "$dir/revert.json" '
  def by_an_agent: (.performed_via_github_app.slug? // "") == "claude";
  # By what they may do here: author_association depends on who asks, and calls a member CONTRIBUTOR to a workflow.
  def one_of_us: .user.login as $login
    | any($people[0][]; .login == $login and (.permission == "admin" or .permission == "write"));
  def lines: split("\n") | map(sub("\\s+$"; ""));
  def first_line: lines[0];
  # The newest verdict that starts with these words, and the commit it names.
  def verdict($words): [$comments[0][][] | select(by_an_agent and one_of_us) | (.body // "" | sub("^\\s+"; ""))
      | select(first_line == $words + ": PASS" or first_line == $words + ": BLOCK")
      | {pass: (first_line | endswith("PASS")), commit: ([scan("Commit `([0-9a-f]{40})`")[0]][0]),
          sound: ([lines[] | select(startswith("Architecture:"))] | unique == ["Architecture: sound"])}] | last;
  $pull[0] as $pr | $pr.head.sha as $commit | [$pr.labels[].name] as $labels
  # Every path it touches, the old one of a file that moved too. GitHub lists 3000 files and no more: a list that is
  # short of what the pull request counts may leave anything out.
  | [$files[0][][] | .filename, (.previous_filename // empty)] as $paths
  | (([$files[0][][]] | length) != $pr.changed_files) as $cut
  | def touches($pattern): $cut or any($paths[]; test($pattern));
  # What agents work by, what holds a change to it, and what CI and a deploy run. The two left out first are lists that
  # a change adds its own line to.
  touches("^(?!docs/working/known-fixes\\.md$|\\.github/cla-signatures\\.txt$)("
    + "(CLAUDE|AGENTS|REVIEW)\\.md$|architecture\\.json$|rustfmt\\.toml$|\\.semgrepignore$|web/eslint\\.config\\.mjs$"
    + "|(docs/working|\\.claude|\\.cargo|\\.githooks|\\.github|\\.semgrep|\\.unslop|xtask|tools/lib)/|tools/[^/]+\\.sh$)") as $rules
  | def wants($words; $who): verdict($words) as $v
      | if $v == null then "\($who) has not looked at it yet"
        elif $v.commit != $commit then "\($who) looked at an older commit"
        elif $v.pass | not then "\($who) found something to fix" else empty end;
  if $labels | index("review-pass") | not then "no: it has no review-pass label yet"
  elif ($pr.head.ref | startswith("claude/revert-")) and (touches("(^|/)migrations/") | not) then
    if $revert[0] != null and $revert[0].head != null and $revert[0].head == $revert[0].before
    then "yes: it undoes the newest merge and nothing else"
    else "no: a revert has to undo the newest merge and nothing else" end
  else [wants("TEST VERDICT"; "QA"), wants("VERDICT"; "the reviewer")] as $missing
    | if $missing != [] then "no: " + ($missing | join(", and "))
      elif $rules and (verdict("VERDICT").sound | not) then
        "no: it changes the rules, the checks or the pipeline, and the reviewer did not write `Architecture: sound`"
      else "yes: QA and the reviewer passed this commit" end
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
