#!/usr/bin/env python3
"""Opens an issue for what a review left open on a pull request that was merged.

  left_open.py REPO          looks at what was merged to main in the last six hours, and prints what it would open
  left_open.py REPO --act    opens it

A review that passes may leave findings behind, and after the merge no agent looks at them again. A comment on a line that
begins with [Should fix] or [Blocker], and that nobody answered in its thread, is such a one. All of one pull request go
into one issue, with needs-check. Its title says that it is there, open or closed.

A finding, an answer and an issue count only from one of us, because anybody can write a comment here: from an account that
may write to the repository, as in restart.py, or from FACTORY_ACCOUNT alone where that is set. The workflow does not set
it. An agent's machine does, and may not ask GitHub who can write.

It prints, the answer first:
  would    without --act: the pull request, the title of its issue, and below them the text
  opened   the pull request and its issue
  stopped  an open issue has the label stop-all. What was merged more than six hours before that is over gets no issue
  error    GitHub did not answer. It goes on with the others where it can, the next run finds the same again, and the exit
           code is 1

It runs on GitHub whenever a CI run ends (.github/workflows/factory-restarts.yml), never two at once, and keeps nothing.
It needs `gh`, and brief.py, claim.py and restart.py beside it.
"""

# A workflow may ask GitHub 1,000 times an hour, for all its scripts together, and this runs some 25 times in one. So it
# reads one list of all comments and not one for each pull request, of which six hours have had 75.

import argparse
import os
import sys
from datetime import datetime, timedelta, timezone

# No compiled copy of those beside it: the checkout stays as it was.
sys.dont_write_bytecode = True
from brief import cut, remarks, unanswered
from claim import ACTIONS, Failed, by, every, github, read
from restart import People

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


def whose(repo):
    """Tells of a login whether it is one of us."""
    account = os.environ.get("FACTORY_ACCOUNT", "").strip().lower()
    return (lambda login: login.lower() == account) if account else People(repo).ours


def merged(repo, ours):
    """The pull requests merged in time that have no issue yet. An issue is opened after the merge, so the same list has
    both. Its title counts only from this script and from us: anybody can open one here."""
    since = ago(MERGED)
    rows = {row["number"]: row for row in every(f"repos/{repo}/issues?state=all&since={since}")}
    pulls = {title(n): row for n, row in rows.items() if ((row.get("pull_request") or {}).get("merged_at") or "") >= since}
    for row in rows.values():
        if "pull_request" not in row and row["title"] in pulls and (by(row) == ACTIONS or ours(by(row))):
            del pulls[row["title"]]
    return list(pulls.values())


def main(args):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("repo", metavar="REPO", help="owner/name")
    parser.add_argument("--act", action="store_true")
    asked = parser.parse_args(args)
    repo, ours, code = asked.repo, whose(asked.repo), 0
    try:
        if any("pull_request" not in issue for issue in every(f"repos/{repo}/issues?state=open&labels=stop-all")):
            print("stopped")
            return 0
        pulls, begun = merged(repo, ours), ago(BEGUN)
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
            left = unanswered([c for c in on_it if ours(by(c))])
            findings = [c for c in left if c["body"].lstrip().startswith(FINDINGS)]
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
