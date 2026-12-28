#!/usr/bin/env python3
"""Merges a pull request of Weftsh/weft, or says why not. A merge to main deploys, so in doubt it refuses.

  merge.py PR                    looks, and changes nothing
  merge.py PR --act              merges the commit it looked at, or hands it to the agent whose turn it is
  merge.py PR --to-fixer "WHY"   takes review-pass off and gives it to the fixer

For the merger, once a pull request has review-pass and claim.py said "mine". It looks at everything again: labels,
conflicts, CI, both verdicts and what came after them, migrations, and changes that need `Architecture: sound`. With
--act it waits up to about ten minutes for what is not finished. While that is CI alone it asks for nothing else, once
a minute, and looks at everything again when CI has ended.

When main has moved since that CI, --act runs `cargo xtask check` on the pull request joined with main as it is now,
once nothing else stands in the way. When both sides changed Rust or what cargo builds it by, main since that CI and the
pull request since it left main, it runs `cargo check --locked --workspace --tests` there too, in what is left of the ten
minutes: some 3 minutes the first time, and the next run goes on from what is built. Then it looks at everything again.
Both need Rust. When both sides added a migration, it runs neither: main has to be merged in, so that CI tries the two on
one database.

One that GitHub holds in a stack cannot be merged by its commit, so --act takes the stack apart first, before it runs
anything. One whose base is the branch of a pull request that is on main gets main as its base. After a merge, the merger
of each pull request that stands on that one is started again. When a run is ended before it did that, run it again.

It prints a line for each thing that stands in the way. The last line is the answer, the number and what to do next:
  yes      it may merge. Nothing was changed
  no       it may not. Nothing was changed
  merged   it is on main: stop
  repair   its CI or a check failed, it conflicts, or main has a migration that it was not tested with. It is still
           yours: repair it, then run this again
  handed   the next agent has it, and a comment there says why: stop
  wait     something is not finished yet. It is still yours: run this again
  stopped  an open issue has the label stop-all: stop
  gone     it is closed, a draft, or another agent has it: stop
  error    GitHub or git did not answer, GitHub refused for good, a check could not run or did not end, or
           FACTORY_ACCOUNT is not set. The exit code is 1, and nothing was merged unless the line says so

FACTORY_ACCOUNT is the GitHub account the factory acts as: only its verdicts count. Run it from main
(docs/working/factory.md), inside a checkout of Weftsh/weft. It needs `gh` and git 2.41 or newer.
"""

# It merges by the commit's name, and GitHub refuses when that is no longer the newest one. The order of the calls is
# specs/tla/FactoryMerge.tla: change that first.
#
# The checks are the pull request's own code (its xtask, every build script and macro), run where somebody may merge. It is
# only ever code of our own branches that both verdicts passed, or a clean revert, and it gets no token in its environment.
# That is no wall: what else the machine lets a program do, it can do.

from __future__ import annotations  # `str | None` in a class, on a Mac's own Python 3.9

import argparse
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from contextlib import suppress
from dataclasses import dataclass, field
from datetime import datetime, timedelta
from pathlib import Path
from urllib.parse import quote

REPO = "repos/Weftsh/weft"
BUSY = {"needs-qa", "needs-review", "needs-fix", "needs-lundin", "hold"}
STATES = {*BUSY, "review-pass"}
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
MIGRATIONS = "crates/adapters/postgres/migrations"
# The check `walk` and the jobs before it in walk.yml, which QA reads. The same line is in claim.py and brief.py.
WALK = re.compile(r"walk(-build|-runner( \(\d+\))?)?")
CI_RUNS = "CI is not finished"
# Seconds. The pauses alone: with the calls it is about ten minutes, and a command may not run longer.
PATIENCE, PAUSE, CI_PAUSE = 480, 20, 60
# What runs on the pull request joined with main, its seconds, and those of the whole script with what comes after it.
JOINED, JOINED_TIME, WHOLE, AFTER = ["cargo", "xtask", "check"], 180, 600, 45
CHECK = " ".join(JOINED)
# What runs there next when both sides changed what is COMPILED. It gets the seconds that are left: with fewer than the
# LEAST it does not start, and one that had ENOUGH and did not end hangs.
COMPILE, LEAST, ENOUGH = ["cargo", "check", "--locked", "--workspace", "--tests"], 60, 420
COMPILED = re.compile(r"\.rs$|(^|/)(Cargo\.(toml|lock)|rust-toolchain\.toml)$|(^|/)\.cargo/")
# All it gets of the environment, in capitals or not, and `LC_*`: never a token.
GIVEN = {
    "PATH", "HOME", "LANG", "LANGUAGE", "TMPDIR", "TMP", "TEMP", "CARGO_HOME", "RUSTUP_HOME",
    "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY",
    "SSL_CERT_FILE", "SSL_CERT_DIR", "CARGO_HTTP_CAINFO", "CURL_CA_BUNDLE", "GIT_SSL_CAINFO", "NODE_EXTRA_CA_CERTS",
}  # fmt: skip


# How often one run takes a stack apart or changes a base, and the seconds until GitHub shows it.
MOVES, SHOWN = 3, 4


class Failed(Exception):
    """Why there is no answer but `error`."""


class Refused(Failed):
    """GitHub said no, with this status. `for_good`: asking again changes nothing."""

    def __init__(self, why, code, for_good):
        super().__init__(why)
        self.code, self.for_good = code, for_good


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
            return json.loads(body) if code != 204 else {}
        why = ran.stderr.strip() or f"status {code or 'unknown'}"
    except (OSError, subprocess.TimeoutExpired, ValueError) as error:
        why = str(error)
        code = 0
    why = f"GitHub did not say yes to {method} {path}: {' '.join(why.split())[:300]}"
    if code < 400:
        raise Failed(why)
    # A 403 is also how GitHub says that it was asked too often, and that passes.
    often = re.search(r"rate limit|^retry-after:|^x-ratelimit-remaining: 0\s*$", f"{why}\n{head}", re.I | re.M)
    raise Refused(why, code, code == 422 or code == 403 and not often)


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
    """Without hooks: those of a tree are the pull request's own, and a newer git runs one for a fetch too."""
    try:
        return subprocess.run(
            ["git", "-c", "core.hooksPath=/dev/null", *args],
            capture_output=True, text=True, errors="surrogateescape", timeout=300, check=False,
        )  # fmt: skip
    except (OSError, subprocess.TimeoutExpired) as error:
        raise Failed(f"git {args[0]} did not finish: {error}") from error


def must(*args):
    ran = git(*args)
    if ran.returncode:
        why = " ".join(ran.stderr.split())[:300]
        what = next(arg for arg in args if arg != "-c" and "=" not in arg)
        raise Failed(f"git {what} failed, and this has to run inside a checkout of Weftsh/weft: {why}")
    return ran.stdout


def fetch(*commits):
    if must("rev-parse", "--is-shallow-repository").strip() == "true":
        must("fetch", "-q", "--unshallow", "origin")
    must("fetch", "-q", "--no-tags", "origin", *commits)


def join(ours, theirs):
    """What git makes of the two by itself: exit code 0, or 1 for a conflict, and first of all the tree."""
    # Without any attributes: a branch could bring some that settle its conflicts without a word.
    return git(f"--attr-source={EMPTY_TREE}", "merge-tree", "--write-tree", "-z", "--name-only", ours, theirs)


def made_by_git(commit, ours, theirs):
    """Whether the merge `commit` is what git makes of its two parents by itself, but for the files CI checks."""
    made = join(ours, theirs)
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


def covering(sha, named, main):
    """The commits whose verdict counts for `sha`: itself, and those that only merges of main came after."""
    if named <= {sha}:
        return {sha}
    return only_main_after(sha, main)


def only_main_after(sha, main):
    """`sha`, and each commit that nothing but merges of `main` came after. tools/factory-check.sh asks this too."""
    counts = {sha}
    fetch(main, sha)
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
    runs = [r for r in runs if r["name"] != "factory" and not WALK.fullmatch(r["name"]) and not no_mac(r)]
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


def ci_saw(number, sha):
    """Up to when the CI of `sha` saw main, or None when that cannot be told, or when it saw another branch.

    What it joined the commit with is the newest commit of main, along --first-parent, from a minute before CI's newest run
    was made, however often its jobs were run again."""
    runs = every(f"{REPO}/actions/workflows/ci.yml/runs?event=pull_request&head_sha={sha}", "workflow_runs")
    newest = max(runs, key=lambda run: when(run["created_at"]), default=None)
    # One that has not passed yet is not the one whose green checks were read.
    if not newest or newest["conclusion"] != "success":
        return None
    until = when(newest["created_at"]) - timedelta(seconds=60)
    # GitHub says of a run what the base is now, and not what it was then.
    based = ("base_ref_changed", "automatic_base_change_succeeded")
    events = every(f"{REPO}/issues/{number}/events")
    return None if any(e["event"] in based and when(e["created_at"]) >= until for e in events) else until


def when(said):
    return datetime.fromisoformat(said.replace("Z", "+00:00"))  # A Mac's own Python 3.9 knows no Z.


def changed(since, to, how=(), of=()):
    # Without renames: a file that got another name is one that went and one that came.
    return set(must("diff-tree", "-r", "-z", "--no-renames", "--name-only", *how, since, to, "--", *of).split("\0")) - {""}


def left_main(seen):
    return must("merge-base", seen.main, seen.sha).strip()


def main_at_ci(seen):
    """The commit of main that the CI of the commit saw, or None when that cannot be told."""
    if not seen.until:
        return None
    until = f"--min-age={int(seen.until.timestamp())}"
    return must("rev-list", "--first-parent", "-n", "1", until, seen.main).strip() or None


def both_compiled(seen):
    """Whether main since the CI of the commit, and the commit since it left main, both changed what is compiled."""
    if not any(map(COMPILED.search, changed(left_main(seen), seen.sha))):
        return False
    saw = main_at_ci(seen)
    return not saw or any(map(COMPILED.search, changed(saw, seen.main)))


def migrations_apart(seen):
    """Why the migrations that both sides added have to run together in CI first, or None. A start with an empty database
    is the only test of the two, and `cargo xtask check` makes none (decision 0112)."""
    added = lambda since, to: changed(since, to, ["--diff-filter=A"], [MIGRATIONS])
    left = left_main(seen)
    if not (ours := added(left, seen.sha)):
        return None
    # What the branch merged in is no news, though its CI may have begun within the minute that `ci_saw` takes off.
    mains = added(left, seen.main)
    if mains and (saw := main_at_ci(seen)):
        mains &= added(saw, seen.main)
    if not mains:
        return None
    return (
        f"main has a migration that the CI of this one did not see ({', '.join(sorted(mains))}), and this one adds"
        f" {', '.join(sorted(ours))}: merge main in and push, so that CI runs on the two together. Where both replace the"
        " same constraint, the new one keeps what main's allows"
    )


def clean_revert(head, main):
    """The newest merge on main, undone and nothing else: the branch holds exactly what main held before it."""
    if not head["ref"].startswith("claude/revert-"):
        return False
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
    main: str | None = None
    moved: bool = False
    until: datetime | None = None
    merged: bool = False
    lost: bool = False
    stopped: bool = False
    next: str | None = None
    branch: str | None = None
    stack: int | None = None
    based: str | None = None  # The reason, when all it lacks to be looked at is `main` as its base.
    reasons: list = field(default_factory=list)

    def no(self, reason, turn=None):
        self.reasons.append(reason)
        if turn and (self.next is None or TURNS.index(turn) > TURNS.index(self.next)):
            self.next = turn

    def not_ours(self, reason):
        self.lost = True
        self.no(reason)


def whose(p, seen):
    labels = names(p)
    if "review-pass" not in labels:
        seen.not_ours("no review-pass label")
    if labels & BUSY:
        seen.not_ours("another agent has it: " + ", ".join(sorted(labels & BUSY)))


def names(p):
    return {label["name"] for label in p["labels"]}


def stop_all(seen):
    if every(f"{REPO}/issues?state=open&labels=stop-all"):
        seen.stopped = True
        seen.no("an open issue has the stop-all label")


def on_a_branch(p, seen):
    """One whose base is another branch than main: whether it is the branch of a pull request that is on main."""
    ref = p["base"]["ref"]
    whose(p, seen)
    of = f"{REPO}/pulls?head=Weftsh:{quote(ref, safe='')}&state="
    lower = [one["number"] for one in every(f"{of}closed&base=main") if one["merged_at"]]
    if not lower or every(f"{of}open"):
        seen.not_ours(f"not an open, ready pull request to main: its base is {ref}, which is not merged")
    if seen.lost:
        return
    stop_all(seen)
    # What it has of that branch must be on main. The rest was in no diff that QA and the reviewer read.
    left = read(f"{REPO}/compare/{quote(ref, safe='')}...{seen.sha}?per_page=1")["merge_base_commit"]["sha"]
    if read(f"{REPO}/compare/main...{left}?per_page=1")["status"] not in ("identical", "behind"):
        seen.no(
            f"holds commits of its base {ref} that came after #{lower[0]} was merged, and nobody passed them (`git log"
            f" origin/main..{left}`): make main its base, then push, and name these commits in the comment, so that QA and the"
            " reviewer read them. A push alone changes nothing here",
            "needs-fix",
        )
    else:
        seen.based = f"its base is {ref}, the branch of #{lower[0]}, which is on main: main has to be its base"
        seen.no(seen.based)


def look(number, account, based=False):
    """`based`: this run made main its base, which GitHub may not list yet."""
    p = pull(number)
    sha = p["head"]["sha"]
    ours = (p["head"]["repo"] or {}).get("full_name") == "Weftsh/weft"
    seen = Look(sha, merged=bool(p.get("merged")), branch=p["head"]["ref"] if ours else None)
    if p["state"] != "open" or p["draft"]:
        seen.not_ours("not an open, ready pull request to main")
        return seen
    seen.stack = p["stack"]["number"] if p.get("stack") else None
    if p["base"]["ref"] != "main":
        on_a_branch(p, seen)
        return seen
    main = read(f"{REPO}/commits/main")
    seen.main = main["sha"]
    if not ours and p["author_association"] not in ("OWNER", "MEMBER", "COLLABORATOR"):
        seen.no("is a stranger's code from a fork, which no agent runs or merges", "needs-lundin")
    whose(p, seen)
    if p["mergeable"] is None:
        seen.no("GitHub has not worked out whether it merges yet")
    elif not p["mergeable"]:
        seen.no("conflicts with main", "repair")
    state = ci(sha)
    if state == "failed":
        seen.no("CI failed", "repair")
    elif state != "passed":
        seen.no(CI_RUNS)
    stop_all(seen)

    comments = every(f"{REPO}/issues/{number}/comments")
    said = {word: verdict(comments, word, account) for word in VERDICTS}
    revert = clean_revert(p["head"], main)
    named = {v["sha"] if v else None for v in said.values()}
    exact = named == {sha}
    counts = {sha} if revert else covering(sha, named - {None}, seen.main)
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
    if not seen.reasons:
        seen.until = None if based else ci_saw(number, sha)
        # No other commit of main is newer than its newest one, so that one's own date is all there is to ask.
        seen.moved = not seen.until or when(main["commit"]["committer"]["date"]) > seen.until
    return seen


def kept(number):
    """The folder of a pull request, outside the checkout: `tree/` for the time of a check, and `target/` for the next one.

    Always the same one: cargo tells builds apart by their path (xtask/src/other_tree.rs)."""
    cache = os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache"
    return Path(cache, "weft", "merge", str(number))


def clear(tree):
    """Takes the tree away, also what a script that was killed left of one."""
    git("worktree", "remove", "-f", "-f", str(tree))
    shutil.rmtree(tree, ignore_errors=True)


def stop(run):
    """Ends it and all it started: what descends from it, and what is left in its session once a parent has ended."""
    for _ in range(5):  # One may start another between the list and its end.
        ours, before = {run.pid}, 0
        with suppress(OSError), subprocess.Popen(["ps", "-A", "-o", "pid=,ppid="], stdout=subprocess.PIPE, text=True) as ps:
            rows = [[int(n) for n in line.split()] for line in ps.stdout]
            for pid, _ in rows:
                with suppress(OSError):
                    ours |= {pid} if os.getsid(pid) == run.pid else set()
            while len(ours) > before:
                before = len(ours)
                ours |= {pid for pid, parent in rows if parent in ours}
        if run.returncode is not None:
            ours.discard(run.pid)
        for pid in ours:
            with suppress(OSError):
                os.kill(pid, signal.SIGKILL)
        with suppress(OSError):  # Where there is no `ps`.
            os.killpg(run.pid, signal.SIGKILL)
        run.wait()
        if not ours:
            return


def check(command, seconds, tree, env):
    """Why the tree does not pass the command, or None. It is a failure when that does not end in these seconds."""
    with tempfile.TemporaryFile() as said:
        run = subprocess.Popen(
            command, cwd=tree, env=env, stdin=subprocess.DEVNULL, stdout=said, stderr=said, start_new_session=True
        )
        try:
            code = run.wait(seconds)
        except subprocess.TimeoutExpired as late:
            raise Failed(f"`{' '.join(command)}` did not end in {seconds} seconds on this joined with main") from late
        finally:
            stop(run)
        if not code:
            return None
        said.seek(max(0, said.seek(0, os.SEEK_END) - 8000))
        last = said.read().decode(errors="replace").splitlines()[-30:]
    return "\n".join(
        [
            f"`{' '.join(command)}` failed on this joined with main as it is now. Its last lines:",
            *(f"  | {line}" for line in last),
            "  merge main in, mend this, push, and run this again. If main alone fails the same way, it is not this pull"
            " request's: leave it, and run this again once main is mended",
        ]
    )


def on_main_now(number, seen, started):
    """What stands in the way of the commit joined with main as the look saw both, and whose turn it is. (None, None) once
    the checks passed on the two."""
    env = {name: value for name, value in os.environ.items() if name.upper() in GIVEN or name.startswith("LC_")}
    if not shutil.which(JOINED[0], path=env.get("PATH", "")):
        raise Failed(
            f"main has moved since CI, and {JOINED[0]} is not there to check the two together. Install Rust with rustup:"
            " rust-toolchain.toml names the version"
        )
    fetch(seen.main, seen.sha)
    made = join(seen.main, seen.sha)
    if made.returncode == 1:
        return "conflicts with main", "repair"
    if made.returncode:
        raise Failed(f"git merge-tree failed: {' '.join(made.stderr.split())[:300]}")
    if why := migrations_apart(seen):
        return why, "repair"
    who = ("-c", "user.name=merge.py", "-c", "user.email=merge.py@localhost")
    parents = ("-p", seen.main, "-p", seen.sha)
    both = must(*who, "commit-tree", *parents, "-m", "Joined for a check", made.stdout.split("\0")[0]).strip()
    tree, target = kept(number) / "tree", kept(number) / "target"
    env["CARGO_TARGET_DIR"] = str(target)
    left = lambda: int(WHOLE - AFTER - (time.monotonic() - started))
    late = "main has moved since CI, and `{}` no longer fits in the ten minutes of this run"
    command = CHECK
    try:
        compiles = both_compiled(seen)
        clear(tree)
        tree.parent.mkdir(parents=True, exist_ok=True)
        # Forced: git may still know a tree that is gone.
        must("worktree", "add", "-q", "-f", "-f", "--detach", str(tree), both)
        if left() < JOINED_TIME:
            return late.format(CHECK), None
        if why := check(JOINED, JOINED_TIME, tree, env):
            return why, "repair"
        if not compiles:
            return None, None
        command = " ".join(COMPILE)
        if (seconds := left()) < LEAST:
            return late.format(command), None
        try:
            return (why := check(COMPILE, seconds, tree, env)), "repair" if why else None
        except Failed:
            if seconds >= ENOUGH:
                raise
            return (
                f"`{command}` did not end in the {seconds} seconds that were left of this run: the next run goes on from"
                " what is built"
            ), None
    except OSError as error:
        raise Failed(f"`{command}` could not run: {error}") from error
    finally:
        clear(tree)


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


def left_off(number, above, account):
    """Whether #`above` has no label because a run of this script took review-pass off it, once #`number` was merged, and
    ended before it put that on again. Its own merger takes it off too, and puts another on right after (`hand_on`): so what
    looks like the first is looked at once more."""
    for pause in (0, PAUSE):
        if pause:
            time.sleep(pause)
        now = read(f"{REPO}/pulls/{above}")
        if now["state"] != "open" or now["draft"] or names(now) & STATES:
            return False
        turns = [e for e in every(f"{REPO}/issues/{above}/events") if (e.get("label") or {}).get("name") in STATES]
        if not turns or (turns[-1]["event"], turns[-1]["label"]["name"]) != ("unlabeled", "review-pass"):
            return False
        merged, by = read(f"{REPO}/pulls/{number}").get("merged_at"), (turns[-1]["actor"] or {}).get("login") or ""
        if not merged or when(turns[-1]["created_at"]) < when(merged) or by.lower() != account.lower():
            return False
    return True


def start_above(number, branch, account):
    """Starts the merger of each pull request that stands on this branch, the one of #`number`: the merger before let go of
    it as long as this was not merged. What came of each, in words."""
    said = []
    try:
        above = every(f"{REPO}/pulls?state=open&base={quote(branch, safe='')}")
        for one in above:
            if one["draft"] or names(one) & BUSY:
                continue
            item = f"{REPO}/issues/{one['number']}"
            try:
                if "review-pass" in names(one):
                    off = github("DELETE", f"{item}/labels/review-pass", missing_is_fine=True) is not None
                else:
                    off = left_off(number, one["number"], account)
                if off:
                    github("POST", f"{item}/labels", "labels[]=review-pass")
                    said.append(f"#{one['number']} stands on this one: its merger was started again")
            except Failed as why:
                said.append(f"#{one['number']} stands on this one, and its merger may not start: run this again with --act."
                            f" {why}")  # fmt: skip
    except (Failed, LookupError, TypeError) as why:
        said.append(f"what stands on this one could not be read, so no merger was started for it. {why}")
    return said


def to_main(number, seen):
    """One step to where it can be merged by its commit: out of its stack, which moves no base, or main as its base."""
    try:
        if seen.stack:
            github("POST", f"{REPO}/stacks/{seen.stack}/unstack", missing_is_fine=True)
        else:
            github("PATCH", f"{REPO}/pulls/{number}", "base=main")
    except Refused as why:
        if why.code != 409:  # Somebody else is changing the stack.
            raise
    time.sleep(SHOWN)


def after_ci(sha, left):
    """The seconds left once the CI of `sha` has ended, or None when they ran out first.

    How it ended is no answer: a push cancels it, and a label or stop-all may have come. Only a new look can tell."""
    while left >= CI_PAUSE:
        time.sleep(CI_PAUSE)
        left -= CI_PAUSE
        if ci(sha) != "waiting":
            return left
    return None


def act(number, account, started):
    """The last look, and the answer."""
    asked, seen, left = None, None, PATIENCE
    held, checks = None, 0  # The commit and the main whose join passed the checks, and how often they ran.
    moves, based = 0, False
    while True:
        try:
            if seen:  # What a check and GitHub took is not waited for once more.
                left = min(left, WHOLE - AFTER - (time.monotonic() - started))
            if seen and seen.reasons == [CI_RUNS]:
                left = after_ci(seen.sha, left)
            elif seen:
                time.sleep(PAUSE)
                left = left - PAUSE if left > PAUSE else None
            if left is None:
                return seen, "wait"
            seen = look(number, account, based)
        except Failed as why:
            if asked:
                raise Failed(f"GitHub was asked to merge {asked} and may have: look at the pull request. {why}") from why
            raise
        if seen.merged and seen.sha == asked:
            return seen, "merged"
        if seen.lost:
            return seen, "gone"
        if seen.reasons == [seen.based] or seen.stack and not seen.reasons:
            if moves == MOVES:
                raise Failed(f"GitHub still has it in a stack, or on another base than main, after {MOVES} tries")
            moves += 1
            based = based or not seen.stack
            to_main(number, seen)
            seen = None
            continue
        if seen.moved and held != (seen.sha, seen.main):
            if checks == 2:
                seen.no("main moved again while the checks ran on the two joined")
                return seen, "wait"
            checks += 1
            why, turn = on_main_now(number, seen, started)
            if not why:
                # A push, a label, a stop-all or another merge may have come: only a new look can tell.
                held, seen = (seen.sha, seen.main), None
                continue
            seen.no(why, turn)
            if not turn:
                return seen, "wait"
        if not seen.reasons:
            asked = seen.sha
            try:
                github("PUT", f"{REPO}/pulls/{number}/merge", f"sha={seen.sha}", "merge_method=merge")
                return seen, "merged"
            except Failed as why:
                if isinstance(why, Refused) and why.for_good:
                    raise Failed(f"commit {asked} was not merged, and the same call would be refused again. {why}") from why
                # It moved since the look, or the answer got lost: only another look can tell.
                seen.no(f"the merge was not confirmed. {why}")
        if seen.stopped:
            return seen, "stopped"
        if seen.next == "repair":
            return seen, "repair"
        if seen.next:
            return seen, "handed" if hand_on(number, seen.sha, seen.next, seen.reasons) else "gone"


NEXT = {
    "yes": "commit {sha} may merge. Nothing was changed. Run this with --act to merge it{first}",
    "no": "commit {sha} may not merge. Nothing was changed. With --act this would {would}",
    "merged": "commit {sha} is on main. Stop: the deploy watcher has it from here",
    "repair": "it is still yours. Merge main in or mend what was found, push, and run this again. If you cannot, run it"
    ' with --to-fixer "why"',
    "handed": "the label is {label} now, and a comment there says why. Stop",
    "wait": "it is still yours, and nothing was merged. Run this again",
    "stopped": "nothing was merged. Stop: it goes on once no open issue has the label stop-all",
    "gone": "it is not yours any more, and this did not merge it. Stop",
}


def answer(asked, account, started):
    if asked.act:
        seen, word = act(asked.number, account, started)
        # Also when an earlier run merged it and was ended before this, or in the middle of it.
        if seen.branch and (word == "merged" or seen.merged):
            seen.reasons += start_above(asked.number, seen.branch, account)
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
    if seen.reasons == [seen.based]:
        return "make main its base and look again"
    return {None: "wait", "repair": "ask you to repair it"}.get(seen.next, f"hand it on as {seen.next}")


def main(args):
    started = time.monotonic()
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
            seen, word, label = answer(asked, account, started)
        except (LookupError, TypeError, ValueError) as odd:
            raise Failed(f"an answer had another form than expected: {odd!r}") from odd
    except Failed as why:
        print(f"error {asked.number}: {why}. Put that right and run this again. If it stays, stop and leave the labels")
        return 1
    if word in ("merged", "handed", "gone"):
        shutil.rmtree(kept(asked.number), ignore_errors=True)
    for reason in seen.reasons:
        print(f"- {reason}")
    first = f". main has moved since its CI, so --act first runs `{CHECK}` on the two joined" if seen.moved else ""
    first += f", and `{' '.join(COMPILE)}` when both changed Rust" if seen.moved else ""
    first = f". GitHub has it in a stack, which --act takes apart first{first}" if seen.stack else first
    print(f"{word} {asked.number}: {NEXT[word].format(sha=seen.sha, label=label, would=would(seen), first=first)}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
