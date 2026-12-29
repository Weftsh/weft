#!/usr/bin/env python3
"""Ends the runs that an older push of a pull request left, since the newest commit has its own.

  older_runs.py REPO RUN

RUN is a run of a pull request that GitHub was asked for. Of its branch, every run of WORKFLOWS that is not over and is of
another commit than the pull request's newest one is cancelled, whichever of them RUN is: GitHub starts the runs of two
pushes in any order, so the one that comes last may be the older one's. A branch with no open pull request keeps its runs.

It prints what it did, and writes it into the summary of its own run on GitHub (.github/workflows/older-runs.yml). The exit
code is 1 when GitHub refused or did not answer: then an older run goes on for nothing, and no newer one is hurt. It needs
`gh`, and claim.py and main_again.py beside it.
"""

# The order of the calls is specs/tla/BuildTime.tla: change that first.

import sys
from urllib.parse import quote

# No compiled copy of claim.py beside it: the checkout stays as it was.
sys.dont_write_bytecode = True
from claim import Failed, every, read
from main_again import code, ran, say

# Those that may end a run of the same commit (xtask/src/workflows_order_tests.rs holds the two to each other).
WORKFLOWS = ("build-time.yml", "ci.yml", "mac.yml", "walk.yml")


def older(repo, number):
    """The runs to end, and the newest commit."""
    asked = read(f"repos/{repo}/actions/runs/{number}", dict)
    branch, home = asked["head_branch"], asked["head_repository"]
    # Whatever their status: asked for one, GitHub counts other runs than it lists while they go on, which `every` refuses.
    found, which = {}, f"event=pull_request&branch={quote(branch, safe='')}"
    for workflow in WORKFLOWS:
        listed = every(f"repos/{repo}/actions/workflows/{workflow}/runs?{which}", "workflow_runs")
        found |= {run["id"]: run for run in listed if run["status"] != "completed"}
    # Asked only now. The other way round, a push between the two would have its own runs ended as older ones.
    whose = quote(f"{home['owner']['login']}:{branch}", safe="")
    pulls = every(f"repos/{repo}/pulls?state=open&head={whose}")
    newest = {pull["head"]["sha"] for pull in pulls if (pull["head"]["repo"] or {}).get("id") == home["id"]}
    if len(newest) != 1:
        return [], None
    # Another repository may have a branch of the same name.
    ours = [run for run in found.values() if (run["head_repository"] or {}).get("id") == home["id"]]
    return [run for run in ours if run["head_sha"] not in newest], newest.pop()


def end(repo, run):
    """Whether it was there to be ended: one may be over by the time it is asked."""
    path = f"repos/{repo}/actions/runs/{run['id']}"
    try:
        ran("gh", "api", "-X", "POST", f"{path}/cancel")
    except Failed:
        if read(path, dict)["status"] != "completed":
            raise
        return False
    return True


def main(repo, number):
    runs, newest = older(repo, number)
    refused = []
    for run in runs:
        try:
            how = "Ended" if end(repo, run) else "Already over:"
        except Failed as error:
            how = "Could not end"
            refused.append(error)
        say(f"{how} {code(run['name'])}, run {run['id']} of {run['head_sha'][:8]}.")
    if not runs:
        say("No run of an older push is going." if newest else "The branch has no open pull request: nothing to end.")
    for error in refused:
        say(code(str(error)))
    return 1 if refused else 0


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    try:
        sys.exit(main(sys.argv[1], int(sys.argv[2])))
    except Failed as failed:
        say(f"Nothing was ended: {code(str(failed))}")
        sys.exit(1)
