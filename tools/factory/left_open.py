#!/usr/bin/env python3
"""Opens an issue for what a review left open on a pull request that was merged.

  left_open.py REPO          looks at what was merged to main in the last six hours, and prints what it would open
  left_open.py REPO --act    opens it

A review that passes may leave findings behind, and after the merge no agent looks at them again. A comment on a line by
the factory's account that begins with [Should fix] or [Blocker], and that nobody answered in its thread, is such a one.
All of one pull request go into one issue, with needs-check. Its title says that it is there, open or closed.

It prints, the answer first:
  would   without --act: the pull request, the title of its issue, and below them the text
  opened  the pull request and its issue
  error   GitHub did not answer, or FACTORY_ACCOUNT is not set. It goes on with the others where it can, the next run finds
          the same again, and the exit code is 1

It runs on GitHub whenever a CI run ends (.github/workflows/factory-restarts.yml), never two at once, and keeps nothing.
It opens its issues during stop-all too, so that no finding is lost by then: no agent begins on them before that is over.
FACTORY_ACCOUNT is the GitHub account the factory acts as. It needs `gh`, and brief.py and claim.py beside it.
"""

# A workflow may ask GitHub 1,000 times an hour, for all its scripts together, and this runs some 25 times in one. So it
# reads one list of all comments and not one for each pull request, of which six hours have had 75.

import argparse
import os
import sys
from datetime import datetime, timedelta, timezone

# No compiled copy of the two beside it: the checkout stays as it was.
sys.dont_write_bytecode = True
from brief import cut, ours, remarks, unanswered
from claim import ACTIONS, Failed, every, github, read

MERGED = timedelta(hours=6)
# How far back the one list goes. Nearly all are begun and merged within it; an older one is asked for by itself.
BEGUN = timedelta(days=1)
FINDINGS = ("[Should fix]", "[Blocker]")
# GitHub takes 65,536 characters in an issue. This is for the words of the findings.
ROOM = 50_000


def ago(time):
    """As GitHub writes it, so that the two compare as text."""
    return (datetime.now(timezone.utc) - time).strftime("%Y-%m-%dT%H:%M:%SZ")


def title(number):
    return f"Left open by the review of #{number}"


def text(number, findings):
    each = ROOM // len(findings)
    said = "\n\n".join(f"{c['html_url']}\n{cut(remarks([c]), each, c['html_url'])}" for c in findings)
    todo = "\n".join(f"- [ ] {c['html_url']}: fixed, or answered in its thread with why not" for c in findings)
    where = "\n".join(f"- `{path}`" for path in dict.fromkeys(c["path"] for c in findings))
    return (
        f"## Goal\n\nWhat the review of #{number} found is not lost with the merge: it was merged with this open, and "
        f"nobody had answered it.\n\n## Done when\n\n{todo}\n\n## What the review said\n\n{said}\n\n## Where\n\n{where}\n\n"
        "Leave the title as it is: by it `tools/factory/left_open.py` knows that this issue is there.\n"
    )


def merged(repo, account):
    """The pull requests merged in time that have no issue yet. An issue is opened after the merge, so the same list has
    both. Its title counts only from us: anybody can open one here."""
    since = ago(MERGED)
    rows = {row["number"]: row for row in every(f"repos/{repo}/issues?state=all&since={since}")}.values()
    told = {row["title"] for row in rows if "pull_request" not in row and (ours(row, ACTIONS) or ours(row, account))}
    pulls = [row for row in rows if ((row.get("pull_request") or {}).get("merged_at") or "") >= since]
    return [pull for pull in pulls if title(pull["number"]) not in told]


def main(args):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("repo", metavar="REPO", help="owner/name")
    parser.add_argument("--act", action="store_true")
    asked = parser.parse_args(args)
    repo, code = asked.repo, 0
    account = os.environ.get("FACTORY_ACCOUNT", "").strip()
    try:
        if not account:
            raise Failed("FACTORY_ACCOUNT is not set. Set it to the GitHub account the factory acts as")
        pulls, begun = merged(repo, account), ago(BEGUN)
        lately = any(pull["created_at"] >= begun for pull in pulls)
        comments = every(f"repos/{repo}/pulls/comments?since={begun}") if lately else []
    except Failed as why:
        print("error", why)
        return 1
    for pull in pulls:
        number = pull["number"]
        try:
            if pull["created_at"] >= begun:
                on_it = [c for c in comments if c["pull_request_url"].endswith(f"/pulls/{number}")]
            else:
                on_it = every(f"repos/{repo}/pulls/{number}/comments")
            findings = [c for c in unanswered(on_it) if ours(c, account) and c["body"].lstrip().startswith(FINDINGS)]
            if not findings or read(f"repos/{repo}/pulls/{number}", dict)["base"]["ref"] != "main":
                continue
            body = text(number, findings)
            if not asked.act:
                print(f"would {number} {title(number)}\n{body}")
                continue
            fields = (f"title={title(number)}", f"body={body}", "labels[]=needs-check")
            _, issue = github("POST", f"repos/{repo}/issues", *fields)
            print("opened", number, issue["html_url"])
        except Failed as why:
            print("error", number, why)
            code = 1
    return code


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
