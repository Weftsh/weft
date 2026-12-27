#!/usr/bin/env bash
# Whether GitHub still asks of a merge to `main` what this repository counts on (issue #635). That is a setting made by
# hand: `factory` was once believed required and was not, and #570 was merged without a verdict (#573).
#
#   tools/branch-rules.sh
#
# Fails when a check of the list below is not required, when `main` may be deleted, force-pushed or pushed to without a
# pull request, and when GitHub does not say. It names what is missing and what to do, and changes no setting itself. A
# check that is required and not in the list is no fault. The heavy suite `branch-rules` runs it every night.
#
# Needs gh (with GH_TOKEN) and jq. Reading is enough: anybody may see the rules of a public repository.
set -euo pipefail

checks="gates signed factory"

ruleset="in ruleset 'main: PR required, gates + signed + factory green'"
otherwise="take it out of tools/branch-rules.sh and write the decision."
unknown="so what main requires is not known. Run tools/branch-rules.sh again; if it says the same, ask by hand:
  gh api repos/Weftsh/weft/rules/branches/main"

if ! answer=$(gh api 'repos/Weftsh/weft/rules/branches/main?per_page=100'); then
    echo "GitHub did not answer, $unknown" >&2
    exit 1
fi
# One line for each rule, `rule <type>`, and for each required check, `check <name>`. Anything of another shape is an
# error here: a check that cannot be read is not one that is missing.
if ! rules=$(jq -er 'def text: if type == "string" then . else error("no text") end;
    if type == "array" then "a list" else error("no list") end,
    (.[] | "rule " + (.type | text)),
    (.[] | select(.type == "required_status_checks") | .parameters.required_status_checks[]
        | "check " + (.context | text))' <<< "$answer" 2> /dev/null); then
    echo "GitHub's answer is no list of rules, $unknown" >&2
    exit 1
fi

failed=0
has() { grep -Fxq -- "$1" <<< "$rules"; }
lacks() {
    echo "$1" >&2
    failed=1
}

for check in $checks; do
    has "check $check" || lacks "main no longer requires \`$check\`: $ruleset, under 'Require status checks to pass', add \`$check\` from GitHub Actions. If it is no longer to be required, $otherwise"
done
while IFS='|' read -r rule now setting; do
    has "rule $rule" || lacks "main $now: $ruleset, turn on '$setting'. If it is no longer to be on, $otherwise"
done << 'RULES'
deletion|can be deleted|Restrict deletions
non_fast_forward|no longer refuses a force-push|Block force pushes
pull_request|no longer asks for a pull request|Require a pull request before merging
RULES

[ "$failed" = 0 ] || exit 1
echo "main requires $checks and a pull request, and refuses a force-push and its deletion"
