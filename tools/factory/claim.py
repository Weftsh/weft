#!/usr/bin/env python3
"""Claims an issue or a pull request for one agent, or moves it from one state label to the next.

  claim.py REPO LABEL NUMBER            claim that one
  claim.py REPO LABEL next              claim the next free one: urgent ones first, then the oldest
  claim.py REPO LABEL NUMBER --to NEW   move it from LABEL to NEW

Claim before you begin on an item, and move it as the last thing you do. Several agents may start on one item, and
only one of them is told "mine". An item has one claim: where a label starts two kinds of agent side by side, only the
kind that moves the item claims it.

It prints one line, the answer and then the item:
  mine   it is yours, for an hour or until its label is put on again
  taken  somebody else has it, or is moving it right now: stop
  gone   it is closed, a draft, an epic, or no longer has LABEL: stop. Nothing was changed
  none   "next" found nothing that is free
  moved  LABEL is off and NEW is on
  error  GitHub did not answer, or FACTORY_ACCOUNT is not set or not the account `gh` acts as. The reason follows, and
         the exit code is 1

FACTORY_ACCOUNT is the GitHub account the factory acts as. A claim needs it, a move does not.
Run it from main (docs/working/factory.md). It needs `gh`, and no other file of the repository.
"""

# A claim is the account's "eyes" reaction: GitHub answers 201 to exactly one of several who ask at once, and 200 to the
# others. It is not so with labels: several who take one off at once are told 200. So a move holds a lock of the same
# kind, the "rocket" reaction, for the few calls it makes. It takes the old label off first: GitHub starts an agent for
# all the labels an item has, so the new one goes on last and alone. The order of the calls is
# specs/tla/FactoryClaims.tla: change that first.

import argparse
import contextlib
import json
import os
import re
import subprocess
import sys
from datetime import datetime, timedelta, timezone
from urllib.parse import quote


class Failed(Exception):
    """Why there is no answer but `error`."""


def github(method, path, field=None, missing_is_fine=False):
    """The status and the body GitHub answers with. Anything but a whole answer that says yes is a failure."""
    asked = ["gh", "api", "-i", "-X", method, path, *(["-f", field] if field else [])]
    try:
        ran = subprocess.run(asked, capture_output=True, text=True, timeout=60, check=False)
        head, _, body = ran.stdout.replace("\r\n", "\n").partition("\n\n")
        status = re.match(r"HTTP/\S+ (\d{3})\b", head)
        code = int(status[1]) if status else 0
        if code == 404 and missing_is_fine:
            return code, None
        if ran.returncode == 0 and 200 <= code < 300:
            return code, None if code == 204 else json.loads(body)
        why = ran.stderr.strip() or f"status {code or 'unknown'}"
    except (OSError, subprocess.TimeoutExpired, ValueError) as error:
        why = str(error)
    raise Failed(f"GitHub did not answer {method} {path}: {' '.join(why.split())}")


def read(path, kind):
    """What is at `path`, which is a `kind`: a `dict` or a `list`."""
    _, body = github("GET", path)
    if not isinstance(body, kind):
        raise Failed(f"GitHub did not answer GET {path} with a {kind.__name__}")
    return body


def every(path):
    """All rows of a list, page by page: `gh api --paginate` can stop after the first without a word."""
    rows, page = [], 1
    while True:
        got = read(f"{path}{'&' if '?' in path else '?'}per_page=100&page={page}", list)
        rows += got
        if len(got) < 100:
            return rows
        page += 1


def names(item):
    return {label["name"] for label in item["labels"]}


def in_state(item, label):
    return item["state"] == "open" and label in names(item)


def claimable(item, label):
    return in_state(item, label) and "epic" not in names(item) and not item.get("draft")


def older(reaction, than):
    made = datetime.fromisoformat(reaction["created_at"].replace("Z", "+00:00"))
    return datetime.now(timezone.utc) - made >= than


def ran_out(reaction, since):
    """Whether a claim is over: an hour old, or older than the last time the label was put on."""
    return reaction["created_at"] < since or older(reaction, timedelta(hours=1))


def take_back(item, reaction):
    """By its id, so that a new one somebody made meanwhile stays. Not there: another removed it first."""
    github("DELETE", f"{item}/reactions/{reaction['id']}", missing_is_fine=True)


def by(reaction):
    """The account that made it. One that was deleted since has no name."""
    return (reaction["user"] or {}).get("login", "")


def claim(repo, label, number, account):
    item = f"repos/{repo}/issues/{number}"
    if not claimable(read(item, dict), label):
        return "gone"
    ours = [
        reaction
        for reaction in every(f"{item}/reactions")
        if reaction["content"] == "eyes" and by(reaction).lower() == account.lower()
    ]
    if ours:
        put_on = [
            e["created_at"] for e in every(f"{item}/events") if e["event"] == "labeled" and e["label"]["name"] == label
        ]
        since = max(put_on, default="")
        if not all(ran_out(reaction, since) for reaction in ours):
            return "taken"
        for reaction in ours:
            take_back(item, reaction)
    code, mine = github("POST", f"{item}/reactions", "content=eyes")
    if by(mine).lower() != account.lower():
        # No claim made this way would ever be seen to run out, so the item would be held for good.
        if code == 201:
            take_back(item, mine)
        raise Failed(f"FACTORY_ACCOUNT is {account}, and gh acts as {by(mine)}")
    if code != 201:
        return "taken"
    # It may have been moved on since it was read, and its next agent must not find it held.
    if claimable(read(item, dict), label):
        return "mine"
    take_back(item, mine)
    return "gone"


def take_off(item, old, new):
    """Whether this mover, which has the lock, took the old label off."""
    if not in_state(read(item, dict), old):
        return False
    try:
        code, _ = github("DELETE", f"{item}/labels/{quote(old, safe='')}", missing_is_fine=True)
    except Failed as why:
        raise Failed(f"{old} may be off: look, and if it is, {new} is still to be added. {why}") from why
    return code != 404


def move(repo, old, number, new):
    item = f"repos/{repo}/issues/{number}"
    if not in_state(read(item, dict), old):
        return "gone"
    code, lock = github("POST", f"{item}/reactions", "content=rocket")
    # Four calls of a minute at most are made with the lock, so whoever made one this old is gone. That the label was put
    # on again ends no lock: its mover may still be at work.
    if code != 201 and older(lock, timedelta(minutes=10)):
        take_back(item, lock)
        code, lock = github("POST", f"{item}/reactions", "content=rocket")
    if code != 201:
        return "taken"
    try:
        off = take_off(item, old, new)
    except Failed:
        # What failed first is what to tell. A lock that stays because of this one runs out by itself.
        with contextlib.suppress(Failed):
            take_back(item, lock)
        raise
    if not off:
        take_back(item, lock)
        return "gone"
    try:
        take_back(item, lock)
        github("POST", f"{item}/labels", f"labels[]={new}")
    except Failed as why:
        raise Failed(f"{old} is off, and {new} is still to be added. {why}") from why
    return "moved"


def in_turn(repo, label):
    """The numbers to try for `next`: urgent ones first, then the oldest."""
    items = every(f"repos/{repo}/issues?state=open&labels={quote(label, safe='')}")
    free = [item for item in items if claimable(item, label)]
    return [i["number"] for i in sorted(free, key=lambda i: ("urgent" not in names(i), i["created_at"]))]


def main(args):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("repo", metavar="REPO", help="owner/name")
    parser.add_argument("label", metavar="LABEL", help="the state label the item has now")
    parser.add_argument("which", metavar="NUMBER|next")
    parser.add_argument("--to", metavar="NEW", help="the state label it gets instead")
    asked = parser.parse_args(args)
    which = asked.which
    if not re.fullmatch(r"[1-9][0-9]*", which) and (which != "next" or asked.to is not None):
        parser.error("which one? A number, or `next` to claim")
    try:
        if asked.to is not None:
            print(move(asked.repo, asked.label, which, asked.to), which)
            return 0
        account = os.environ.get("FACTORY_ACCOUNT", "").strip()
        if not account:
            raise Failed("FACTORY_ACCOUNT is not set: the GitHub account the factory acts as")
        for number in in_turn(asked.repo, asked.label) if which == "next" else [which]:
            which = number
            answer = claim(asked.repo, asked.label, number, account)
            if answer == "mine" or asked.which != "next":
                print(answer, number)
                return 0
        print("none")
        return 0
    except Failed as why:
        print("error", which, why)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
