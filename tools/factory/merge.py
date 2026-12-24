#!/usr/bin/env python3
"""Merges a pull request of Weftsh/weft, or says why not. A merge to main deploys, so in doubt it refuses.

  merge.py PR                    looks, and changes nothing
  merge.py PR --act              merges the commit it looked at, or hands it to the agent whose turn it is
  merge.py PR --to-fixer "WHY"   takes review-pass off and gives it to the fixer

For the merger, once a pull request has review-pass and claim.py said "mine". It looks at everything again: labels,
conflicts, CI, both verdicts and what came after them, migrations, and changes that need `Architecture: sound`. With
--act it waits up to about ten minutes for what is not finished. While that is CI alone it asks for nothing else, once
a minute, and looks at everything again when CI has ended.

It prints a line for each thing that stands in the way. The last line is the answer, the number and what to do next:
  yes      it may merge. Nothing was changed
  no       it may not. Nothing was changed
  merged   it is on main: stop
  repair   its CI failed or it conflicts. It is still yours: repair it, then run this again
  handed   the next agent has it, and a comment there says why: stop
  wait     something is not finished yet. It is still yours: run this again
  stopped  an open issue has the label stop-all: stop
  gone     it is closed, a draft, or another agent has it: stop
  error    GitHub or git did not answer, or FACTORY_ACCOUNT is not set. The exit code is 1, and nothing was merged
           unless the line says so

FACTORY_ACCOUNT is the GitHub account the factory acts as: only its verdicts count. Run it from main
(docs/working/factory.md), inside a checkout of Weftsh/weft. It needs `gh` and git 2.41 or newer.
"""

# It merges by the commit's name, and GitHub refuses when that is no longer the newest one. The order of the calls is
# specs/tla/FactoryMerge.tla: change that first.

from __future__ import annotations  # `str | None` in a class, on a Mac's own Python 3.9

import argparse
import json
import os
import re
import subprocess
import sys
import time
from dataclasses import dataclass, field

REPO = "repos/Weftsh/weft"
BUSY = {"needs-qa", "needs-review", "needs-fix", "needs-lundin", "hold"}
# Whose turn it is when several things stand in the way: the last of them.
TURNS = ["needs-review", "needs-qa", "repair", "needs-fix", "needs-lundin"]
VERDICTS = {"TEST VERDICT": "needs-qa", "VERDICT": "needs-review"}
# CI makes these again and compares them, or they hold no code, so a merge of main may have settled them by hand.
CHECKED_BY_CI = {"CHANGELOG.md", "skills/weft/reference.md", "docs/openapi.json"}
EMPTY_TREE = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"
SENSITIVE = re.compile(
    r"(^|[/_.-])(auth|oauth|sign_in|session|sessions|access|authority|authorized_keys|permission|permissions|token"
    r"|tokens|billing|stripe|payment|crypto|secret|secrets)([/_.-]|$)",
    re.I,
)
NOT_CODE = re.compile(
    r"^(docs|specs|skills|web/site)/|_tests?\.rs$|\.test\.|/tests?/|/tests\.rs$|\.snap$|^crates/(features|testkit)/"
    r"|^crates/adapters/fakes/|\.md$"
)
# What agents work by, what holds a change to it, and what CI and a deploy run. The two left out first are lists that a
# change adds its own line to.
RULES = re.compile(
    r"^(?!docs/working/known-fixes\.md$|\.github/cla-signatures\.txt$)("
    r"(CLAUDE|AGENTS|REVIEW)\.md$|architecture\.json$|(rustfmt|rust-toolchain)\.toml$|\.semgrepignore$"
    r"|web/(eslint\.config\.mjs|[^/]+/playwright\.config\.ts)$"
    r"|(docs/working|\.claude|\.cargo|\.config|\.githooks|\.github|\.semgrep|\.unslop|xtask|tools/(lib|factory))/"
    r"|tools/[^/]+\.sh$|tools/factory-check|tools/walk/[^/]+$)"
)
MIGRATION = re.compile(r"(^|/)migrations/")
CI_RUNS = "CI is not finished"
# Seconds. The pauses alone: with the calls it is about ten minutes, and a command may not run longer.
PATIENCE, PAUSE, CI_PAUSE = 480, 20, 60


class Failed(Exception):
    """Why there is no answer but `error`."""


def github(method, path, *fields, missing_is_fine=False):
    """What GitHub answers with. Anything but a whole answer that says yes is a failure."""
    asked = ["gh", "api", "-i", "-X", method, path, *(part for one in fields for part in ("-f", one))]
    try:
        ran = subprocess.run(asked, capture_output=True, text=True, timeout=60, check=False)
        head, _, body = ran.stdout.replace("\r\n", "\n").partition("\n\n")
        status = re.match(r"HTTP/\S+ (\d{3})\b", head)
        code = int(status[1]) if status else 0
        if code == 404 and missing_is_fine:
            return None
        if ran.returncode == 0 and 200 <= code < 300:
            return json.loads(body)
        why = ran.stderr.strip() or f"status {code or 'unknown'}"
    except (OSError, subprocess.TimeoutExpired, ValueError) as error:
        why = str(error)
    raise Failed(f"GitHub did not say yes to {method} {path}: {' '.join(why.split())[:300]}")


def read(path, kind=dict):
    body = github("GET", path)
    if not isinstance(body, kind):
        raise Failed(f"GitHub did not answer GET {path} with a {kind.__name__}")
    return body


def every(path, inside=None):
    """All rows of a list, page by page: `gh api --paginate` can stop after the first without a word."""
    rows, page = [], 1
    while True:
        got = read(f"{path}{'&' if '?' in path else '?'}per_page=100&page={page}", dict if inside else list)
        part = got[inside] if inside else got
        rows += part
        if len(part) < 100:
            if inside and len(rows) < got["total_count"]:
                raise Failed(f"GitHub gave {len(rows)} of {got['total_count']} rows of {path}")
            return rows
        page += 1


def git(*args):
    try:
        return subprocess.run(
            ["git", *args], capture_output=True, text=True, errors="surrogateescape", timeout=300, check=False
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise Failed(f"git {args[0]} did not finish: {error}") from error


def must(*args):
    ran = git(*args)
    if ran.returncode:
        why = " ".join(ran.stderr.split())[:300]
        raise Failed(f"git {args[0]} failed, and this has to run inside a checkout of Weftsh/weft: {why}")
    return ran.stdout


def made_by_git(commit, ours, theirs):
    """Whether the merge `commit` is what git makes of its two parents by itself, but for the files CI checks."""
    # Without any attributes: a branch could bring some that settle its conflicts without a word.
    made = git(f"--attr-source={EMPTY_TREE}", "merge-tree", "--write-tree", "-z", "--name-only", ours, theirs)
    if made.returncode not in (0, 1):
        return False
    tree, *said = made.stdout.split("\0")
    if made.returncode == 1:
        # The files with a conflict, an empty one, and then each message: how many paths, those, its kind, its words.
        # Some conflicts are in the messages alone.
        end = said.index("")
        conflicts, at = set(said[:end]), end + 1
        while at < len(said) and said[at]:
            paths = said[at + 1 : at + 1 + int(said[at])]
            at += 1 + len(paths)
            if said[at] != "Auto-merging":
                conflicts |= set(paths) or {said[at]}
            at += 2
        if not conflicts or not conflicts <= CHECKED_BY_CI:
            return False
    differs = git("diff-tree", "-r", "-z", "--no-renames", "--name-only", tree, commit)
    return differs.returncode == 0 and set(differs.stdout.split("\0")) - {""} <= CHECKED_BY_CI


def covering(sha, named):
    """The commits whose verdict counts for `sha`: itself, and those that only merges of main came after."""
    if named <= {sha}:
        return {sha}
    return only_main_after(sha, read(f"{REPO}/commits/main")["sha"])


def only_main_after(sha, main):
    """`sha`, and each commit that nothing but merges of `main` came after. tools/factory-check.sh asks this too."""
    counts = {sha}
    if must("rev-parse", "--is-shallow-repository").strip() == "true":
        must("fetch", "-q", "--unshallow", "origin")
    must("fetch", "-q", "--no-tags", "origin", main, sha)
    # Where main itself has been. What reached it inside another branch is that branch's commit.
    been = set(must("rev-list", "--first-parent", main).split())
    at = sha
    for _ in range(11):
        _, *parents = must("rev-list", "--parents", "-n", "1", at).split()
        if len(parents) != 2 or parents[1] not in been or not made_by_git(at, *parents):
            break
        at = parents[0]
        counts.add(at)
    return counts


def verdict(comments, word, account):
    """The newest one that the factory's own account wrote through its agents, or None."""
    head = re.compile(rf"^{word}: (PASS|BLOCK)\s*$", re.M)
    said = [
        body
        for c in comments
        if ((c["user"] or {}).get("login") or "").lower() == account.lower()
        and (c.get("performed_via_github_app") or {}).get("slug") == "claude"
        and head.match(body := (c["body"] or "").lstrip())
    ]
    if not said:
        return None
    body = said[-1]
    human = re.search(r"^### Needs human check\s*\n(.*?)(?=^#|^— |^---|\Z)", body, re.M | re.S)
    commit = re.search(r"Commit `([0-9a-f]{40})`", body)
    # Every such line, as tools/factory-check.sh reads it: one that says something else beside it is no yes.
    architecture = {line.rstrip() for line in body.split("\n") if line.startswith("Architecture:")}
    return {
        "pass": head.match(body)[1] == "PASS",
        "sha": commit[1] if commit else None,
        "sound": architecture == {"Architecture: sound"},
        "migration": bool(re.search(r"^Migration tested: yes\b", body, re.M)),
        "open": bool(human and not re.fullmatch(r"-?\s*None\.?", human[1].strip())),
    }


def ci(sha):
    # `factory` waits for the labels and the verdicts, which are looked at here. `walk` is for QA to read, and is not CI
    # (docs/working/rules.md). A job of CI's own by that name hides nothing: `gates` judges each, and is asked for below.
    # `mac` (mac.yml) counts once a Mac runs it: GitHub can be out of them, and ends a job no Mac took as cancelled.
    no_mac = lambda r: r["name"] == "mac" and (r["status"] == "queued" or r["conclusion"] == "cancelled")
    runs = every(f"{REPO}/commits/{sha}/check-runs", "check_runs")
    runs = [r for r in runs if r["name"] not in ("factory", "walk") and not no_mac(r)]
    # A cancelled run that a newer one of its name replaced says nothing (specs/tla/BuildTime.tla). One that failed does.
    newest = {r["name"]: r["id"] for r in sorted(runs, key=lambda r: r["id"])}
    runs = [r for r in runs if r["conclusion"] != "cancelled" or r["id"] == newest[r["name"]]]
    if any(r["status"] == "completed" and r["conclusion"] not in ("success", "neutral", "skipped") for r in runs):
        return "failed"
    green = {r["name"] for r in runs if r["conclusion"] == "success"}
    if any(r["status"] != "completed" for r in runs) or not {"gates", "signed"} <= green:
        return "waiting"
    status = read(f"{REPO}/commits/{sha}/status")
    if not status["total_count"]:
        return "passed"
    return {"success": "passed", "pending": "waiting"}.get(status["state"], "failed")


def gate_red(sha):
    """GitHub's own gate takes a few seconds after the label. Not there: nothing to wait for."""
    runs = every(f"{REPO}/commits/{sha}/check-runs?check_name=factory", "check_runs")
    return bool(runs) and max(runs, key=lambda r: r["id"])["conclusion"] != "success"


def pull(number):
    for _ in range(6):
        found = read(f"{REPO}/pulls/{number}")
        if found["mergeable"] is not None or found["state"] != "open":
            break
        time.sleep(4)
    return found


def clean_revert(head):
    """The newest merge on main, undone and nothing else: the branch holds exactly what main held before it."""
    if not head["ref"].startswith("claude/revert-"):
        return False
    main = read(f"{REPO}/commits/main")
    if len(main["parents"]) != 2:
        return False
    ours, before = (read(f"{REPO}/commits/{c}")["commit"]["tree"]["sha"] for c in (head["sha"], main["parents"][0]["sha"]))
    return ours == before


def paths(file):
    return [file["filename"], *filter(None, [file.get("previous_filename")])]


def asks_for_sound(file):
    """What it changes that the reviewer has to call sound, or None. A new file asks for it as a changed one does."""
    if any(RULES.search(path) for path in paths(file)):
        return "the rules, the checks or the pipeline"
    if any(SENSITIVE.search(path) and not NOT_CODE.search(path) for path in paths(file)):
        return "sign-in, permissions, secrets or billing"
    return None


def asked_of(files, count):
    """What the changed files of a pull request, `count` by its own word, ask of the verdicts. tools/factory-check.sh asks
    this too.

    `sound`: what the reviewer has to call sound, and its files. `migration`: whether there is a data migration, or none
    can be ruled out, because GitHub lists 3000 files and no more."""
    cut, sound = len(files) != count, {}
    for file in files:
        if kind := asks_for_sound(file):
            sound.setdefault(kind, []).append(file["filename"])
    if cut:
        sound["files that could not all be read"] = [f"{len(files)} of {count} were"]
    return {"sound": sound, "migration": cut or any(map(is_migration, files))}


def is_migration(file):
    return any(MIGRATION.search(path) for path in paths(file))


@dataclass
class Look:
    sha: str
    merged: bool = False
    lost: bool = False
    stopped: bool = False
    next: str | None = None
    reasons: list = field(default_factory=list)

    def no(self, reason, turn=None):
        self.reasons.append(reason)
        if turn and (self.next is None or TURNS.index(turn) > TURNS.index(self.next)):
            self.next = turn

    def not_ours(self, reason):
        self.lost = True
        self.no(reason)


def look(number, account):
    p = pull(number)
    sha = p["head"]["sha"]
    seen = Look(sha, merged=bool(p.get("merged")))
    if p["state"] != "open" or p["draft"] or p["base"]["ref"] != "main":
        seen.not_ours("not an open, ready pull request to main")
        return seen
    ours = (p["head"]["repo"] or {}).get("full_name") == "Weftsh/weft"
    if not ours and p["author_association"] not in ("OWNER", "MEMBER", "COLLABORATOR"):
        seen.no("is a stranger's code from a fork, which no agent runs or merges", "needs-lundin")
    labels = {label["name"] for label in p["labels"]}
    if "review-pass" not in labels:
        seen.not_ours("no review-pass label")
    if labels & BUSY:
        seen.not_ours("another agent has it: " + ", ".join(sorted(labels & BUSY)))
    if p["mergeable"] is None:
        seen.no("GitHub has not worked out whether it merges yet")
    elif not p["mergeable"]:
        seen.no("conflicts with main", "repair")
    state = ci(sha)
    if state == "failed":
        seen.no("CI failed", "repair")
    elif state != "passed":
        seen.no(CI_RUNS)
    if every(f"{REPO}/issues?state=open&labels=stop-all"):
        seen.stopped = True
        seen.no("an open issue has the stop-all label")

    comments = every(f"{REPO}/issues/{number}/comments")
    said = {word: verdict(comments, word, account) for word in VERDICTS}
    revert = clean_revert(p["head"])
    named = {v["sha"] if v else None for v in said.values()}
    exact = named == {sha}
    counts = {sha} if revert else covering(sha, named - {None})
    if (exact or revert) and gate_red(sha):
        seen.no("the factory check is not green yet")
    for word, turn in VERDICTS.items():
        v = said[word]
        if revert:
            continue
        if not v or v["sha"] not in counts:
            seen.no(f"no {word} that covers this commit", turn)
        elif not v["pass"]:
            seen.no(f"{word} is BLOCK", "needs-fix")
        elif v["open"]:
            seen.no(f"{word} left something open under Needs human check: settle it with code or proof", "needs-fix")

    files = every(f"{REPO}/pulls/{number}/files")
    if len(files) != p["changed_files"]:
        seen.no(f"has {p['changed_files']} changed files and only {len(files)} could be read: split it", "needs-fix")
    moves = [f for f in files if is_migration(f)]
    if any(f["status"] != "added" for f in moves):
        seen.no(
            "edits or takes away a migration that already ran: keep the file, and undo what it did with a new one or in"
            " the code",
            "needs-fix",
        )
    if moves and not revert and not exact:
        seen.no("has a data migration, and main moved since it was tested", "needs-qa")
    if moves and not (said["TEST VERDICT"] or {}).get("migration"):
        seen.no("has a data migration that QA has not tested", "needs-qa")
    if any(path.startswith("deploy/terraform/") for f in files for path in paths(f)):
        seen.no("touches deploy/terraform, which is kept out of automation: take that part out", "needs-fix")

    review = said["VERDICT"]
    # A review that does not count, or says BLOCK, stands in the way already.
    if not revert and review and review["sha"] in counts and review["pass"] and not review["open"] and not review["sound"]:
        for kind, which in asked_of(files, p["changed_files"])["sound"].items():
            more = f" and {len(which) - 6} more" if len(which) > 6 else ""
            seen.no(
                f"changes {kind}, and the review of this commit has another `Architecture:` line, or"
                " no line `Architecture: sound`: "
                + ", ".join(which[:6]) + more,
                "needs-review",
            )
    return seen


def hand_on(number, sha, label, reasons):
    """Whether it did: somebody else may have taken it on since the look."""
    item = f"{REPO}/issues/{number}"
    why = "\n".join(f"- {reason}" for reason in reasons)
    github("POST", f"{item}/comments", f"body=Not merged. Commit `{sha}`\n\n{why}\n\nNext: `{label}`\n\n— Duet, Merger")
    try:
        off = github("DELETE", f"{item}/labels/review-pass", missing_is_fine=True)
    except Failed as why:
        raise Failed(f"review-pass may be off: look, and if it is, add {label}. {why}") from why
    if off is None:
        return False
    try:
        github("POST", f"{item}/labels", f"labels[]={label}")
    except Failed as why:
        raise Failed(f"review-pass is off, and {label} is still to be added: add it. {why}") from why
    return True


def after_ci(sha, left):
    """The seconds left once the CI of `sha` has ended, or None when they ran out first.

    How it ended is no answer: a push cancels it, and a label or stop-all may have come. Only a new look can tell."""
    while left >= CI_PAUSE:
        time.sleep(CI_PAUSE)
        left -= CI_PAUSE
        if ci(sha) != "waiting":
            return left
    return None


def act(number, account):
    """The last look, and the answer."""
    asked, seen, left = None, None, PATIENCE
    while True:
        try:
            if seen and seen.reasons == [CI_RUNS]:
                left = after_ci(seen.sha, left)
            elif seen:
                time.sleep(PAUSE)
                left = left - PAUSE if left > PAUSE else None
            if left is None:
                return seen, "wait"
            seen = look(number, account)
        except Failed as why:
            if asked:
                raise Failed(f"GitHub was asked to merge {asked} and may have: look at the pull request. {why}") from why
            raise
        if seen.merged and seen.sha == asked:
            return seen, "merged"
        if seen.lost:
            return seen, "gone"
        if not seen.reasons:
            asked = seen.sha
            try:
                github("PUT", f"{REPO}/pulls/{number}/merge", f"sha={seen.sha}", "merge_method=merge")
                return seen, "merged"
            except Failed as why:
                # It moved since the look, or the answer got lost: only another look can tell.
                seen.no(f"the merge was not confirmed. {why}")
        if seen.stopped:
            return seen, "stopped"
        if seen.next == "repair":
            return seen, "repair"
        if seen.next:
            return seen, "handed" if hand_on(number, seen.sha, seen.next, seen.reasons) else "gone"


NEXT = {
    "yes": "commit {sha} may merge. Nothing was changed. Run this with --act to merge it",
    "no": "commit {sha} may not merge. Nothing was changed. With --act this would {would}",
    "merged": "commit {sha} is on main. Stop: the deploy watcher has it from here",
    "repair": "it is still yours. Merge main in or mend what CI found, push, and run this again. If you cannot, run it"
    ' with --to-fixer "why"',
    "handed": "the label is {label} now, and a comment there says why. Stop",
    "wait": "it is still yours, and nothing was merged. Run this again",
    "stopped": "nothing was merged. Stop: it goes on once no open issue has the label stop-all",
    "gone": "it is not yours any more, and this did not merge it. Stop",
}


def answer(asked, account):
    if asked.act:
        seen, word = act(asked.number, account)
        return seen, word, seen.next
    seen = look(asked.number, account)
    if asked.to_fixer is None:
        return seen, "no" if seen.reasons else "yes", seen.next
    if not seen.lost and hand_on(asked.number, seen.sha, "needs-fix", [asked.to_fixer]):
        return Look(seen.sha, reasons=[asked.to_fixer]), "handed", "needs-fix"
    return seen, "gone", None


def would(seen):
    """What --act does with a pull request that may not merge."""
    if seen.lost or seen.stopped:
        return "stop"
    return {None: "wait", "repair": "ask you to repair it"}.get(seen.next, f"hand it on as {seen.next}")


def main(args):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("number", metavar="PR", help="the pull request's number")
    how = parser.add_mutually_exclusive_group()
    how.add_argument("--act", action="store_true", help="merge it, or hand it on")
    how.add_argument("--to-fixer", metavar="WHY", help="give it to the fixer, for this reason")
    asked = parser.parse_args(args)
    if not re.fullmatch(r"[1-9][0-9]*", asked.number):
        parser.error("which pull request? Its number, for example 340")
    if asked.to_fixer is not None and not asked.to_fixer.strip():
        parser.error("why? The fixer has only that to go by")
    try:
        account = os.environ.get("FACTORY_ACCOUNT", "").strip()
        if not account:
            raise Failed("FACTORY_ACCOUNT is not set: set it to the GitHub account the factory acts as")
        try:
            seen, word, label = answer(asked, account)
        except (LookupError, TypeError, ValueError) as odd:
            raise Failed(f"an answer had another form than expected: {odd!r}") from odd
    except Failed as why:
        print(f"error {asked.number}: {why}. Put that right and run this again. If it stays, stop and leave the labels")
        return 1
    for reason in seen.reasons:
        print(f"- {reason}")
    print(f"{word} {asked.number}: {NEXT[word].format(sha=seen.sha, label=label, would=would(seen))}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
