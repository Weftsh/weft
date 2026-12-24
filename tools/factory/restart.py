#!/usr/bin/env python3
"""Starts the next agent of a pull request once more, when the start was lost.

  restart.py REPO          looks at every open pull request, and says what it would do
  restart.py REPO --act    does it

Putting a label on a pull request starts its next agent. One that has needs-qa, needs-fix or review-pass for an hour, and
that no agent claimed since, gets that label taken off and put on again, and so every hour until one does. After three
such tries an open issue labeled needs-lundin names it.

It leaves alone: a draft, one from a fork, one labeled hold, one with a line "Waits for #N" (in its text or in a comment
by one of us) while #N is open, a label somebody else took off, and everything while an open issue has stop-all.

It prints a line for each pull request it does something with, the answer first:
  would    without --act: what it would do
  again    the label was put on again
  taken    somebody is moving it, or an agent came just now: it was left alone
  gone     it has moved on meanwhile
  stopped  an open issue has the label stop-all
  error    GitHub did not answer. It goes on with the others, and the exit code is 1

It runs on GitHub whenever a CI run ends (.github/workflows/factory-restarts.yml), never two at once, and keeps nothing:
what it goes by is what GitHub says now. A schedule asks for a run every ten minutes too, but GitHub starts those hours
late or not at all. It needs `gh`, and claim.py beside it.
"""

# The order of the calls is specs/tla/FactoryRestarts.tla: change that first. A run may be stopped after any of them. A
# label that is off, and that this script took off, is what a stopped run leaves, and the next one puts it on.

import argparse
import re
import sys
from datetime import timedelta

# No compiled copy of claim.py beside it: the checkout stays as it was.
sys.dont_write_bytecode = True
import claim
from claim import ACTIONS, Failed, by, every, github, names, older, read

STARTS = {"needs-qa", "needs-fix", "review-pass"}
STATES = {*STARTS, "needs-review", "needs-lundin"}
HOUR = timedelta(hours=1)
TRIES = 3
TITLE = "Pull requests whose next agent does not start"


class People:
    """Who may write to the repository. By that, because author_association calls a member CONTRIBUTOR to a workflow."""

    def __init__(self, repo):
        self.repo, self.known = repo, {}

    def ours(self, login):
        if not login or login.endswith("[bot]"):
            return False
        if login not in self.known:
            _, body = github("GET", f"repos/{self.repo}/collaborators/{login}/permission", missing_is_fine=True)
            self.known[login] = (body or {}).get("permission") in ("admin", "write")
        return self.known[login]


def by_the_script(event):
    return (event["actor"] or {}).get("login") == ACTIONS


def waits(repo, item, pull, people):
    """Whether it says that it waits for an issue or pull request which is open."""
    said = [pull["body"], *(c["body"] for c in every(f"{item}/comments") if people.ours(by(c)))]
    for number in {n for text in said for n in re.findall(r"^Waits for #([0-9]+)", text or "", re.M)}:
        _, other = github("GET", f"repos/{repo}/issues/{number}", missing_is_fine=True)
        if other and other["state"] == "open":
            return True
    return False


def lost(repo, pull, people):
    """The label whose start was lost and how often this script put it on since anybody else did, or None. What it reads
    comes in this order: the label (in `pull`), when that was put on, the claims."""
    from_a_fork = (pull["head"]["repo"] or {}).get("full_name") != pull["base"]["repo"]["full_name"]
    if pull["state"] != "open" or pull["draft"] or from_a_fork or "hold" in names(pull):
        return None
    has = names(pull) & STATES
    if len(has) > 1 or not has <= STARTS:
        return None
    item = f"repos/{repo}/issues/{pull['number']}"
    turns = [e for e in every(f"{item}/events") if e["event"] in ("labeled", "unlabeled") and e["label"]["name"] in STATES]
    if not turns:
        return None
    label, put_on = turns[-1]["label"]["name"], [e for e in turns if e["event"] == "labeled"]
    if has:
        [label] = has
        last = max((e for e in put_on if e["label"]["name"] == label), key=lambda e: e["created_at"], default=None)
        if last is None or not older(last, HOUR):
            return None
        for reaction in every(f"{item}/reactions"):
            if reaction["content"] == "eyes" and reaction["created_at"] >= last["created_at"] and people.ours(by(reaction)):
                return None
    elif turns[-1]["event"] != "unlabeled" or not by_the_script(turns[-1]) or label not in STARTS:
        return None
    if waits(repo, item, pull, people):
        return None
    others = [at for at, event in enumerate(put_on) if not by_the_script(event)]
    return label, len(put_on) - 1 - max(others, default=-1)


def finish(repo, number, label):
    """The step a stopped run left. Its lock goes first: the agent this starts must not find it."""
    item = f"repos/{repo}/issues/{number}"
    for reaction in every(f"{item}/reactions"):
        if reaction["content"] == "rocket" and by(reaction) == ACTIONS:
            claim.take_back(item, reaction)
    github("POST", f"{item}/labels", f"labels[]={label}")
    return "again"


def tell(repo, number, label, tries, _):
    """The maintainer, in the one open issue there is for all of them, and once for each pull request."""
    about = (
        f"#{number}: `{label}` was put on again {tries} times, an hour apart, and no agent started. It goes on being put "
        "on every hour.\n\n"
    )
    issues = every(f"repos/{repo}/issues?state=open&creator={ACTIONS.replace('[', '%5B').replace(']', '%5D')}")
    there = [issue for issue in issues if issue["title"] == TITLE and "pull_request" not in issue]
    if not there:
        about += "Look whether the agent's routine is on and still starts on that label (`docs/working/factory.md`), then close this."
        github("POST", f"repos/{repo}/issues", f"title={TITLE}", f"body={about}", "labels[]=needs-lundin")
        return
    item = f"repos/{repo}/issues/{there[0]['number']}"
    said = [there[0]["body"], *(c["body"] for c in every(f"{item}/comments") if by(c) == ACTIONS)]
    if not any(re.search(rf"^#{number}:", text or "", re.M) for text in said):
        github("POST", f"{item}/comments", f"body={about.strip()}")


def start_again(repo, number, label, people):
    """Whether the start is lost is read once more: by whoever has the lock, or right before the label goes on."""
    look = lambda: read(f"repos/{repo}/pulls/{number}", dict)
    still = lambda pull: (lost(repo, pull, people) or [None])[0] == label
    pull = look()
    if label not in names(pull):
        return finish(repo, number, label) if still(pull) else "gone"
    said = claim.move(repo, label, number, label, holds=people.ours, still=lambda: still(look()))
    return "again" if said == "moved" else said


def main(args):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("repo", metavar="REPO", help="owner/name")
    parser.add_argument("--act", action="store_true")
    asked = parser.parse_args(args)
    repo, people, failed = asked.repo, People(asked.repo), []

    def answer(number, step, *about):
        try:
            return step(repo, *about, people)
        except Failed as why:
            failed.append(number)
            print("error", number, why)
            return None

    try:
        if any("pull_request" not in issue for issue in every(f"repos/{repo}/issues?state=open&labels=stop-all")):
            print("stopped")
            return 0
        pulls = every(f"repos/{repo}/pulls?state=open")
    except Failed as why:
        print("error", why)
        return 1
    for pull in pulls:
        number = pull["number"]
        label, tries = answer(number, lost, pull) or (None, 0)
        if label and not asked.act:
            print("would", number, f"put {label} on again. Such tries before: {tries}")
        elif label:
            # That the maintainer cannot be told is no reason to leave the pull request as it is.
            if tries >= TRIES:
                answer(number, tell, number, label, tries)
            said = answer(number, start_again, number, label)
            if said:
                print(said, number, label)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
