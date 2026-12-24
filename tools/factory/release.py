#!/usr/bin/env python3
"""What a release needs, step by step. Each command is one step.

  release.py REPO due    whether a release is due, from which commit, and what speaks against it. It changes nothing

`due` looks for the newest commit on main that is newer than the last release, passed CI and is live, and for the notes
that came with it (tools/lib/changelog.sh). It prints a line for each thing it found, what it is first:
  last     the last release that is out, and how long ago that was
  commit   the commit a release would be made from
  notes    how many pull requests have a note and how many have none, and the command that prints them
  against  what speaks against a release now
  unknown  what it could not find out, and why
  judge    what whoever releases has to weigh. It does not change the answer

The last line of every command says what it found and what to do next, and the exit code is its answer:
  0  done. `due`: a release is due
  1  failed or refused. `due`: something speaks against it, or it cannot say
  2  not finished, or nothing to do yet: look again later

Run it inside a checkout of REPO, from a copy of main's tools/ (docs/working/factory.md). It leaves the checkout's
branch, index and files as they are, and fetches origin's main and the last release's tag. It needs `gh`, `git` and `jq`.
"""

# A command that changes something does so only with --apply, and says what it would do without it. What GitHub or git does
# not answer is never taken for a yes, a no or "nothing to do yet": it is `Failed`, which is 1.

import argparse
import json
import os
import re
import shlex
import signal
import subprocess
import sys
import tempfile
from collections import defaultdict
from datetime import datetime, timedelta, timezone
from pathlib import Path

# No compiled copy of claim.py beside it: the checkout stays as it was.
sys.dont_write_bytecode = True
from claim import Failed, every, read

LIB = Path(__file__).resolve().parent.parent / "lib"
CHANGELOG = LIB / "changelog.sh"
DEPLOY = re.compile(r"Deploy ([0-9a-f]{40})")
MINUTE = 60


# What every command needs.


class Parser(argparse.ArgumentParser):
    """A command that is written wrong is refused with 1: argparse's own 2 would say "look again later"."""

    def error(self, message):
        self.print_usage(sys.stderr)
        self.exit(1, f"{self.prog}: {message}\n")


def ask(*asked, cwd=None, name=None, **env):
    """What a program prints. After a minute it is ended with all it started: a `gh` left behind would hold its output."""
    asked = [str(part) for part in asked]
    name = name or " ".join(Path(part).name for part in asked[:2])
    env = {**os.environ, "GIT_TERMINAL_PROMPT": "0", **env}
    pipes = {"stdin": subprocess.DEVNULL, "stdout": subprocess.PIPE, "stderr": subprocess.PIPE}
    try:
        ran = subprocess.Popen(asked, cwd=cwd, env=env, text=True, errors="replace", start_new_session=True, **pipes)
    except OSError as error:
        raise Failed(f"{name} did not start: {error}") from error
    try:
        out, why = ran.communicate(timeout=MINUTE)
    except subprocess.TimeoutExpired as error:
        os.killpg(ran.pid, signal.SIGKILL)
        ran.communicate()
        raise Failed(f"{name} did not answer within a minute") from error
    if ran.returncode:
        raise Failed(f"{name} ended with {ran.returncode}: {' '.join((why.strip() or out).split())}")
    return out


def git(*asked):
    # No hook runs: it would be the one of whatever branch is checked out.
    return ask("git", "-c", "core.hooksPath=/dev/null", *asked, name=f"git {asked[0]}")


def inside(path, key):
    """The rows of a list GitHub answers inside an object, page by page, and no page more than is asked for."""
    page = 1
    while True:
        got = read(f"{path}{'&' if '?' in path else '?'}per_page=100&page={page}", dict).get(key)
        if not isinstance(got, list):
            raise Failed(f"GitHub did not answer GET {path} with {key}")
        yield from got
        if len(got) < 100:
            return
        page += 1


def runs(repo, workflow, query=""):
    """A workflow's runs, the newest first."""
    return inside(f"repos/{repo}/actions/workflows/{workflow}/runs{query}", "workflow_runs")


def issues(repo, labels):
    found = every(f"repos/{repo}/issues?state=open&labels={labels}")
    return [issue for issue in found if "pull_request" not in issue]


def newest(*tags):
    """The newest version among the tags, or "" if none is a version."""
    return ask("sh", LIB / "release-before.sh", "newest", *tags).strip()


def last_release(repo):
    """The newest version that is out, as GitHub has it, and the tags of all that is out."""
    out = {release["tag_name"]: release for release in every(f"repos/{repo}/releases") if not release["draft"]}
    tag = newest(*out)
    if not tag:
        raise Failed("no version is published yet, so there is no release to count from")
    return out[tag], list(out)


# due


def stopped(repo):
    return [f"{repo}#{issue['number']} is open and has the label stop-all" for issue in issues(repo, "stop-all")]


def releasing(repo):
    going = [run for run in runs(repo, "release.yml") if run["status"] != "completed"]
    real = [run for run in going if not run["display_title"].startswith("Rehearse ")]
    return [f"the Release run {run['id']} is not over ({run['status']}): {run['html_url']}" for run in real]


def begun(repo, last):
    names = [branch["name"] for branch in every(f"repos/{repo}/branches")]
    tags = [name[len("release/") :] for name in names if name.startswith("release/v")]
    above = [tag for tag in tags if tag != last and newest(last, tag) == tag]
    return [f"the branch release/{tag} is there: somebody has begun that release" for tag in above]


def section_missing(commit, tags):
    """Whether the changelog at the commit lacks the last release's section, in the words of the check a release makes."""
    text = git("show", f"{commit}:CHANGELOG.md")
    with tempfile.TemporaryDirectory() as folder:
        Path(folder, "CHANGELOG.md").write_text(text, encoding="utf-8")
        try:
            ask("sh", LIB / "release-before.sh", "CHANGELOG.md", *tags, cwd=folder)
        except Failed as why:
            if "::error::" not in str(why):
                raise
            return [f"at {commit[:10]}, " + str(why).partition("::error::")[2]]
    return []


def passed(repo, since):
    """The commits of main whose CI passed."""
    commits, page = set(), 1
    while True:
        query = f"&status=success&created={since}&page={page}"
        try:
            got = json.loads(ask("bash", LIB / "main-runs.sh", "list", query, WEFT_CI_REPO=repo))
        except ValueError as error:
            raise Failed(f"main-runs.sh did not print the runs of CI: {error}") from error
        commits |= {run["head_sha"] for run in got}
        if len(got) < 100:
            return commits
        page += 1


def put_live(repo, run):
    """Whether its job `deploy` succeeded, in any attempt. A run can end well without it, and then deployed nothing."""
    jobs = inside(f"repos/{repo}/actions/runs/{run['id']}/jobs?filter=all", "jobs")
    return any(job["name"] == "deploy" and job["conclusion"] == "success" for job in jobs)


def newest_live(repo, tag):
    """The newest commit on main's own line that the release does not contain, passed CI and is live. None: there is none."""
    main, release = "+refs/heads/main:refs/remotes/origin/main", f"refs/tags/{tag}:refs/tags/{tag}"
    # Not with -q: it leaves out why git refuses a tag that is another commit here.
    git("fetch", "--no-tags", "origin", main, release)
    # It refuses a clone too shallow, in which the line below ends too early.
    ask("sh", CHANGELOG, "own", tag, "origin/main")
    line = [row.split() for row in git("log", "--first-parent", "--format=%H %ct", f"{tag}..origin/main").splitlines()]
    if not line:
        return None
    # No run for a commit is older than the commit.
    oldest = datetime.fromtimestamp(min(int(at) for _, at in line), timezone.utc)
    since = f"%3E%3D{oldest:%Y-%m-%dT%H:%M:%SZ}"
    green, deploys = passed(repo, since), defaultdict(list)
    for run in runs(repo, "deploy.yml", f"?created={since}"):
        named = DEPLOY.fullmatch(run["display_title"])
        if named and run["conclusion"] != "skipped":
            deploys[named[1]].append(run)
    live = (sha for sha, _ in line if sha in green and any(put_live(repo, run) for run in deploys[sha]))
    return next(live, None)


def notes(tag, commit):
    """How many pull requests have a note, how many have none, and how many notes came in with no pull request."""
    parts = re.split(r"^## ", ask("sh", CHANGELOG, "list", tag, commit), flags=re.M)[1:]
    count = [len(re.findall(r"^- ", part, re.M)) for part in parts]
    return (*count, 0)[:3]


def to_judge(repo, since):
    new = [f"#{issue['number']}" for issue in issues(repo, "bug,urgent") if issue["created_at"] > since]
    yield f"open issues with bug and urgent since then: {', '.join(new) or 'none'}"
    # Heavy suites are started by hand or by nightly.yml, so none of these is a fork's.
    done = runs(repo, "heavy.yml", "?event=workflow_dispatch&status=completed")
    heavy = next((run for run in done if run["head_branch"] == "main"), None)
    if not heavy:
        yield "Heavy suites never ran on main"
        return
    jobs = inside(f"repos/{repo}/actions/runs/{heavy['id']}/jobs", "jobs")
    failed = [job["name"] for job in jobs if job["conclusion"] in ("failure", "timed_out")]
    about = f"{heavy['display_title']}, {heavy['conclusion']}, on {heavy['head_sha'][:10]}: {heavy['html_url']}"
    yield f"jobs that failed in the newest Heavy suites on main: {', '.join(failed) or 'none'} ({about})"


def ago(then):
    hours = (datetime.now(timezone.utc) - datetime.fromisoformat(then.replace("Z", "+00:00"))) // timedelta(hours=1)
    return f"{hours // 24} days ago" if hours >= 48 else f"{hours} hours ago"


def due(repo, asked):
    against, unknown = [], []

    def look(step, *about):
        """What the step finds. If it cannot say, that is kept, and what the other steps find is still told."""
        try:
            return step(*about)
        except Failed as why:
            unknown.append(str(why))
            return None

    # An empty name is asked for too, and refused: whoever gave it meant one.
    for one in [repo] if asked.also_stopped_by is None else [repo, asked.also_stopped_by]:
        against += look(stopped, one) or []
    against += look(releasing, repo) or []
    commit = count = None
    last, tags = look(last_release, repo) or (None, [])
    if last:
        tag = last["tag_name"]
        print(f"last     {tag}, published {ago(last['published_at'])}")
        against += look(begun, repo, tag) or []
        commit = look(newest_live, repo, tag)
        for line in look(lambda: list(to_judge(repo, last["published_at"]))) or []:
            print("judge   ", line)
    if commit:
        print("commit  ", commit)
        against += look(section_missing, commit, tags) or []
        count = look(notes, tag, commit)
    if count:
        counted = f"{count[0]} pull requests have a note, {count[1]} have none, {count[2]} notes in no pull request"
        print(f"notes    {counted}: sh {shlex.quote(str(CHANGELOG))} list {tag} {commit}")
    for why in against:
        print("against ", why)
    for why in unknown:
        print("unknown ", why)
    if against:
        return 1, f"No release now: see to what stands under \"against\" ({len(against)}), then run this again."
    if unknown:
        return 1, "Whether a release is due cannot be said: put right what stands under \"unknown\", then run this again."
    if not commit:
        return 2, f"Nothing to release yet: no commit on main since {tag} has passed CI and is live. Look again later."
    if not count[0] and not count[2]:
        return 2, f"Nothing to release yet: nothing merged since {tag} has a note for users. Look again later."
    return 0, f"A release is due, from {commit}: go on with step 12 of docs/working/flow.md."


def main(args):
    parser = Parser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("repo", metavar="REPO", help="owner/name")
    commands = parser.add_subparsers(metavar="COMMAND", required=True)
    command = commands.add_parser("due", help="whether a release is due", epilog="release.py --help says what it answers")
    command.add_argument("--also-stopped-by", metavar="OWNER/NAME", help="one more repository whose open stop-all counts")
    command.set_defaults(does=due)
    asked = parser.parse_args(args)
    try:
        code, said = asked.does(asked.repo, asked)
    except Failed as why:
        code, said = 1, f"It could not go on: {why}"
    print(said)
    return code


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
