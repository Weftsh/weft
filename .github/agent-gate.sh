#!/usr/bin/env bash
# Says, as the `agent-gate` status on a pull request's newest commit, whether agents that did not write the change have
# reviewed it and run it by hand, and if not what is missing (decision 0225). It asks GitHub, and agent-gate.jq beside
# it judges the answers. .github/workflows/agent-gate.yml runs it as main has it; it reads words and never runs a pull
# request's code.
#
# Usage: REPO=<owner/name> PR=<number> agent-gate.sh
#   APPROVED=<commit> RUN=<run id>   that run waited for the maintainer, who was asked about this commit
set -euo pipefail
shopt -s inherit_errexit
here=$(cd "$(dirname "$0")" && pwd)
case "${PR:-}" in '' | *[!0-9]*) echo "PR is not a pull request's number" >&2; exit 1 ;; esac

work=$(mktemp -d)
HEAD=""
say() {  # commit, context, state, note
  gh api "repos/$REPO/statuses/$1" -f context="$2" -f state="$3" -f description="${4:0:140}" -f target_url="${RUN_URL:-}" --silent
}
# What could not be read is not what passed: when GitHub gives no answer, an earlier success is taken back.
ended() {
  local code=$?
  rm -rf "$work"
  [ "$code" = 0 ] || [ -z "$HEAD" ] || say "$HEAD" agent-gate error "The gate could not read this pull request: start it again" || true
  exit "$code"
}
trap ended EXIT

# The pull request and what was said on it, as they are now, into a folder.
hear() {
  mkdir -p "$1"
  gh api "repos/$REPO/pulls/$PR" | jq -c '{state, head: .head.sha, base: .base.ref, main: .base.repo.default_branch,
    author: (.user.login // "ghost"), body: (.body // ""), count: .changed_files}' > "$1/pull"
  { gh api --paginate "repos/$REPO/issues/$PR/comments?per_page=100"
    gh api --paginate "repos/$REPO/pulls/$PR/reviews?per_page=100"
  } | jq -c '.[] | select(.body // "" | contains("VERDICT:"))
        | {who: (.user.login // ""), at: (.updated_at // .submitted_at // ""), text: .body}' > "$1/said"
}
hear "$work/now"
IFS=$'\t' read -r open HEAD main author < <(jq -r '[.state, .head, .main, .author] | @tsv' "$work/now/pull")
if [ "$open" != open ]; then echo "Pull request $PR is $open: nothing to say"; exit 0; fi

finish() {  # state, note, whether the maintainer is asked
  say "$HEAD" agent-gate "$1" "$2"
  echo "$1: $2"
  # Two readings may cross, so the last to speak looks again: anything said since is judged before this one ends.
  hear "$work/after"
  if ! diff -r "$work/now" "$work/after" > /dev/null; then rm -rf "$work"; exec bash "$here/agent-gate.sh"; fi
  if [ -n "${GITHUB_OUTPUT:-}" ]; then printf 'commit=%s\nwaits=%s\n' "$HEAD" "${3:-false}" >> "$GITHUB_OUTPUT"; fi
  if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
    printf '%s. [What #%s changes, at `%s`](https://github.com/%s/compare/%s...%s)\n' \
      "$2" "$PR" "${HEAD:0:7}" "$REPO" "$main" "$HEAD" >> "$GITHUB_STEP_SUMMARY"
  fi
  exit 0
}

# Whether an account may push here, and so whether its word counts: anyone can comment on a public repository. GitHub is
# asked once for each. A bot's name has brackets in it, and may not.
declare -A LEVEL=()
writes() {
  case "$1" in '' | *[!A-Za-z0-9_-]*) return 1 ;; esac
  if [ -z "${LEVEL[$1]:-}" ]; then
    LEVEL[$1]=$(gh api "repos/$REPO/collaborators/$1/permission" --jq .permission) || exit 1
  fi
  [ "${LEVEL[$1]}" = admin ] || [ "${LEVEL[$1]}" = write ]
}
: > "$work/writers"
mapfile -t people < <(jq -r .who "$work/now/said" | sort -u)
for who in "${people[@]}"; do if writes "$who"; then printf '"%s"\n' "$who" >> "$work/writers"; fi; done
author_writes=false
if writes "$author"; then author_writes=true; fi
gh api --paginate "repos/$REPO/pulls/$PR/files?per_page=100" \
  | jq -c '.[] | .filename, (.previous_filename // empty)' > "$work/files"

judge() {  # what to ask agent-gate.jq, then the earlier commits whose change is the same
  local ask=$1
  shift
  jq -L "$here" -r --argjson writes "$author_writes" --slurpfile said "$work/now/said" --slurpfile files "$work/files" \
    --slurpfile writers "$work/writers" "include \"agent-gate\"; . + {author_writes: \$writes, \$files,
      said: [\$said[] | select(.who | IN(\$writers[]))], same: \$ARGS.positional} | $ask" "$work/now/pull" --args "$@"
}

# The change by itself, without what a merge of main moves: line numbers and the names of blobs. Where each part of it
# stands (`@@ ... @@ fn name`) stays, so the same lines somewhere else are another change.
change() {
  gh api "repos/$REPO/compare/$main...$1" -H 'Accept: application/vnd.github.diff' \
    | sed -E '/^index [0-9a-f]+\.\.[0-9a-f]+/d; s/^@@ -[0-9,]+ \+[0-9,]+ @@/@@/'
}
earlier=$(judge 'earlier[]')
same=()
if [ -n "$earlier" ] && now=$(change "$HEAD") && [ -n "$now" ] && ! grep -qE '^(Binary files |GIT binary patch)' <<<"$now"; then
  while read -r commit; do
    # A diff GitHub will not give (the commit is gone, or it is too large) is never the same change.
    if was=$(change "$commit") && [ "$was" = "$now" ]; then same+=("$commit"); fi
  done <<<"$earlier"
fi

if [ -n "${APPROVED:-}" ]; then
  # GitHub makes an environment nobody set up, with nobody to ask, and a job that names it then runs at once. So what
  # counts is that a person approved this very run.
  by=$(gh api "repos/$REPO/actions/runs/$RUN/approvals" | jq -r '
    [.[] | select(.state == "approved" and any(.environments[]; .name == "maintainer")) | .user.login][-1] // ""')
  [ -n "$by" ] || finish pending "The maintainer environment asks nobody: give it a required reviewer"
  say "$APPROVED" agent-gate/maintainer success "Approved by $by"
fi

IFS=$'\t' read -r state waits note < <(judge 'judged | [.state, .waits, .note] | @tsv' "${same[@]}")
if [ "$waits" = true ]; then
  for commit in "$HEAD" "${same[@]}"; do
    given=$(gh api "repos/$REPO/commits/$commit/statuses?per_page=100" | jq -r '
      [.[] | select(.context == "agent-gate/maintainer" and .creator.login == "github-actions[bot]")][0].state // ""')
    if [ "$given" = success ]; then finish success "Reviewed, run by hand, and approved by the maintainer"; fi
  done
elif [ "$state" = pending ] && [ "$author_writes" = true ]; then
  # A red main is reverted before anything else lands: one commit on main's newest that brings back exactly what main
  # was before its last merge has been through this once.
  commit_of() { gh api "repos/$REPO/git/commits/$1" --jq '[.tree.sha, .parents[0].sha] | @tsv'; }
  tip=$(gh api "repos/$REPO/git/ref/heads/$main" --jq .object.sha)
  here_now=$(commit_of "$HEAD")
  if [ "${here_now#*$'\t'}" = "$tip" ]; then
    before=$(commit_of "$tip")
    was=$(commit_of "${before#*$'\t'}")
    if [ "${was%%$'\t'*}" = "${here_now%%$'\t'*}" ]; then finish success "Takes back $main's last merge, whole"; fi
  fi
fi
finish "$state" "$note" "$waits"
