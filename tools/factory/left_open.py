#!/usr/bin/env python3
"""Opens an issue for what a review left open on a pull request that was merged.

  left_open.py REPO          looks at what was merged to main in the last six hours, and prints what it would open
  left_open.py REPO --act    opens it

A review that passes may leave findings behind, and after the merge no agent looks at them again. A comment on a line that
begins with [Should fix] or [Blocker], and that nobody answered in its thread, is such a one. GitHub takes none on a file
that is not in the diff, so the reviewer writes that one into the verdict alone. The last VERDICT: PASS before the merge
says how many it left, "- Should fix: 2": when that is more than had no answer on a line when it was written, the verdict is
such a one too. All of one pull request go into one issue, with needs-check. Its title says that it is there, open or
closed.

A finding, an answer, a verdict and an issue count only from one of us, because anybody can write a comment here: from an
account that may write to the repository, as in restart.py, or from FACTORY_ACCOUNT alone where that is set. The workflow
does not set it. An agent's machine does, and may not ask GitHub who can write.

It prints, the answer first:
  would    without --act: the pull request, the title of its issue, and below them the text
  opened   the pull request and its issue
  stopped  an open issue has the label stop-all. What was merged more than six hours before that is over gets no issue
  error    GitHub did not answer, or a verdict does not say how many it left. It goes on with the others where it can, the
           next run finds the same again, and the exit code is 1

It runs on GitHub whenever a CI run ends (.github/workflows/factory-restarts.yml), never two at once, and keeps nothing.
It needs `gh`, and brief.py, claim.py and restart.py beside it.
"""

# A workflow may ask GitHub 1,000 times an hour, for all its scripts together, and this runs some 25 times in one. So it
# reads one list of all comments on a line, and one of those under a pull request, and not two for each pull request, of
# which six hours have had 75. The second has had 389 comments in six hours, which is 4 calls.

import argparse
import os
import re
import sys
from datetime import datetime, timedelta, timezone

# No compiled copy of those beside it: the checkout stays as it was.
sys.dont_write_bytecode = True
from brief import block, cut, quoted, remarks, unanswered
from claim import ACTIONS, Failed, by, every, github, read
from restart import People

MERGED = timedelta(hours=6)
# How far back the one list goes. Nearly all are begun and merged within it; an older one is asked for by itself.
BEGUN = timedelta(days=1)
FINDINGS = ("[Should fix]", "[Blocker]")
PASS = re.compile(r"VERDICT: PASS[ \r]*(\n|\Z)")
COUNT = re.compile(r"^- Should fix: (\d+)\b", re.M)
# GitHub takes 65,536 characters in an issue. This is for the words of the findings.
ROOM = 50_000


def ago(time):
    """As GitHub writes it, so that the two compare as text."""
    return (datetime.now(timezone.utc) - time).strftime("%Y-%m-%dT%H:%M:%SZ")


def title(number):
    return f"Left open by the review of #{number}"


def text(number, findings, verdict):
    """The issue for the findings on a line and the verdict that says more, or None in its place."""
    left = [(c["html_url"], remarks([c]), "fixed, or answered in its thread with why not") for c in findings]
    places = [f"- `{path}`" for path in dict.fromkeys(c["path"] for c in findings)]
    if verdict:
        words = f"{quoted(by(verdict))}, comment {verdict['id']}:\n{block(verdict['body'])}"
        rest = "what it says under Should fix and has no comment on a line"
        left.append((verdict["html_url"], words, f"{rest}: fixed, or answered under the pull request with why not"))
        places.append("- the files the verdict names")
    each = ROOM // len(left)
    said = "\n\n".join(f"{url}\n{cut(words, each, url)}" for url, words, _ in left)
    todo = "\n".join(f"- [ ] {url}: {how}" for url, _, how in left)
    where = "\n".join(places)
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


def last_pass(pull, repo, ours, under, since):
    """The last VERDICT: PASS of one of us before the merge, or None. `under` has every comment made after `since`."""

    def newest(comments):
        before = [c for c in comments if c["created_at"] <= pull["pull_request"]["merged_at"]]
        passes = [c for c in before if PASS.match((c["body"] or "").lstrip()) and ours(by(c))]
        return max(passes, key=lambda c: (c["created_at"], c["id"]), default=None)

    # An older one is in the list too when somebody edited it since, but what came after it may not be.
    listed = [c for c in under if c["issue_url"].endswith(f"/issues/{pull['number']}") and c["created_at"] >= since]
    found = newest(listed)
    if found or pull["created_at"] >= since:
        return found
    return newest(every(f"repos/{repo}/issues/{pull['number']}/comments"))


def says_more(verdict, on_it):
    """Whether it left more than what had no answer on a line when it was written. None when it does not say how many."""
    count = COUNT.search(verdict["body"])
    then = unanswered([c for c in on_it if c["created_at"] <= verdict["created_at"]])
    return int(count[1]) > sum(c["body"].lstrip().startswith(FINDINGS) for c in then) if count else None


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
        since = ago(MERGED)
        under = every(f"repos/{repo}/issues/comments?since={since}") if pulls else []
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
            on_it = [c for c in on_it if ours(by(c))]
            findings = [c for c in unanswered(on_it) if c["body"].lstrip().startswith(FINDINGS)]
            verdict = last_pass(pull, repo, ours, under, since)
            more = says_more(verdict, on_it) if verdict else False
            if not findings and more is False:
                continue
            if read(f"repos/{repo}/pulls/{number}", dict)["base"]["ref"] != "main":
                continue
            if more is None:
                print("error", number, f"no number after \"- Should fix:\" in {verdict['html_url']}")
                code = 1
            if not findings and not more:
                continue
            body = text(number, findings, verdict if more else None)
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
