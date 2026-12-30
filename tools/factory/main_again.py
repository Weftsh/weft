#!/usr/bin/env python3
"""Asks for what the newest commit on main lost: its CI run, and its deploy.

  main_again.py REPO

GitHub starts the runs of two pushes in any order, and keeps the one that came last waiting. So an older push's CI run may
take the place of the newest one's, and an older commit's deploy that of a newer one's (decision 2195). And a test that
fails now and then holds back the deploy of everything merged (decision 0267). This looks at main as it is, whatever
started it. The newest commit is the newest one of main's history that has a CI run, never the one of the newest run.

  - Its CI run was cancelled before a job of it began: it runs again.
  - Its CI run failed at the first attempt: the failed jobs run again, once. It says which job and which test or step failed.
  - The deploy of the newest commit CI passed on was cancelled before it began, or none came after a run asked for here: it
    starts one.

It asks for nothing else, never for a pull request, and not while an open issue has stop-all. A request may itself take the
place of a run that came since the look. So it looks again until what it asked for has ended, and the deploy after it began.

It hides no failure: the deploy watcher opens its issue for the first attempt, whatever the second one says (decision 0267).

It prints what it did, and writes it into the summary of its own run on GitHub (.github/workflows/main-again.yml). The exit
code is 1 when GitHub refused, did not answer, or let what was asked for go on for an hour. It needs `gh` and `jq`,
claim.py beside it and tools/lib/main-runs.sh.
"""

# The order of the calls is specs/tla/MainDeploys.tla (variant "job"): change that first. One job at a time.

import argparse
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

# No compiled copy of claim.py beside it: the checkout stays as it was.
sys.dont_write_bytecode = True
from claim import Failed, every, read

CI, DEPLOY = "ci.yml", "deploy.yml"
MAIN_RUNS = Path(__file__).resolve().parent.parent / "lib" / "main-runs.sh"
PAUSE = 30
LOOKS = 120
# Looks in a row that may fail, and looks without a deploy before it starts one: GitHub's own comes within seconds.
MISSES, GRACE = 5, 2
# Commits looked at for the newest with a run: pushes of nothing but documents start none.
BACK = 50
# A deploy in one of these has not begun: another may still take its place.
WAITS = ("pending", "queued", "requested")
RED = ("failure", "timed_out")
# As cargo-nextest, and as Playwright and the scenarios' own runner, name what failed. nextest's words are in nextest_lines_test.txt.
TESTS = re.compile(
    r"^\S+ +(?:(?:FAIL(?: \+ LEAK)?|LEAK-FAIL|TIMEOUT|ABORT(?: SIG \d+)?|SIG[A-Z]+) \[[^]]*\] +(?:\([^)]*\) +)?"
    r"|(?:\[\d+/\d+\] +)?✘ +)(\S.*)$",
    re.M,
)


def ran(*argv):
    """What a program printed. Not claim.github, which wants JSON back: a log is none, and a request may answer nothing."""
    try:
        done = subprocess.run([str(arg) for arg in argv], capture_output=True, text=True, timeout=120, check=False)
    except (OSError, subprocess.TimeoutExpired) as error:
        raise Failed(str(error)) from error
    if done.returncode:
        raise Failed(f"{' '.join(str(arg) for arg in argv)}: {' '.join((done.stderr or done.stdout).split())[:500]}")
    return done.stdout


def say(line):
    print(line, flush=True)
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as summary:
            summary.write(f"{line}\n\n")


def code(text):
    """Words of a log as words: no mark in them means anything."""
    words = " ".join(re.sub(r"[`\x00-\x1f\x7f]", " ", text).split())
    return f"`{words[:200]}`"


class Main:
    """CI's runs on main, and the deploys after them."""

    def __init__(self, repo):
        self.repo, self.asked, self.without, self.before = repo, {}, {}, {}

    def runs(self):
        """The newest first. The helper leaves out a fork's, whose branch may be called main too."""
        try:
            return json.loads(ran("env", f"WEFT_CI_REPO={self.repo}", "bash", MAIN_RUNS, "list"))
        except ValueError as error:
            raise Failed(f"{MAIN_RUNS.name} printed no JSON: {error}") from error

    def again(self, run, how):
        self.asked[run["id"]] = run["run_attempt"]
        ran("gh", "api", "-X", "POST", f"repos/{self.repo}/actions/runs/{run['id']}/{how}")

    def newest(self, shas):
        """The newest commit of main that is one of these, or None. Each push's commit is the first parent of the next one's."""
        tip = read(f"repos/{self.repo}/commits/main", dict)
        self.before[tip["sha"]] = tip["parents"]
        sha = tip["sha"]
        for _ in range(BACK):
            if sha in shas:
                return sha
            if sha not in self.before:
                self.before[sha] = read(f"repos/{self.repo}/commits/{sha}", dict)["parents"]
            if not self.before[sha]:
                return None
            sha = self.before[sha][0]["sha"]
        return None

    def replaced(self, run):
        """Whether it was cancelled while it waited: no job of it began. One that a person stopped has some. The jobs that
        passed before are listed with the attempt that runs the failed ones again, as they were."""
        if run["conclusion"] != "cancelled":
            return False
        jobs = read(f"repos/{self.repo}/actions/runs/{run['id']}/jobs?per_page=100", dict)["jobs"]
        return not any(job["conclusion"] != "skipped" and (job["started_at"] or "") >= run["run_started_at"] for job in jobs)

    def stopped(self):
        """Asked before each request."""
        if any("pull_request" not in issue for issue in every(f"repos/{self.repo}/issues?state=open&labels=stop-all")):
            say("An open issue has the label stop-all: nothing is asked for.")
            return True
        return False

    def link(self, run, attempt=None):
        at = f"https://github.com/{self.repo}/actions/runs/{run['id']}" + (f"/attempts/{attempt}" if attempt else "")
        return f"[{run['id']}]({at}) of `{run['head_sha'][:8]}`"

    def deploys(self, runs):
        """The newest commit that CI passed on, and its deploys."""
        sha = self.newest({run["head_sha"] for run in runs if run["conclusion"] == "success"})
        listed = read(f"repos/{self.repo}/actions/workflows/{DEPLOY}/runs?per_page=100", dict)["workflow_runs"]
        # One made for the attempt that failed was skipped.
        return sha, [d for d in listed if d["display_title"] == f"Deploy {sha}" and d["conclusion"] != "skipped"]

    def look(self):
        """One look at main, and at most one request. Whether nothing is left to ask or to wait for."""
        runs = self.runs()
        sha = self.newest({run["head_sha"] for run in runs})
        its = [run for run in runs if run["head_sha"] == sha]
        if not its:
            raise Failed(f"none of main's last {BACK} commits has a CI run")
        run = next((run for run in its if not self.replaced(run)), None)
        if not run:
            if self.stopped():
                return True
            say(f"The newest commit's run, {self.link(its[0])}, was cancelled while it waited. Asking for it again.")
            self.again(its[0], "rerun")
            return False
        if run["conclusion"] == "failure" and run["run_attempt"] == 1:
            if self.stopped():
                return True
            self.again(run, "rerun-failed-jobs")
            say(f"Started the failed jobs of {self.link(run)} again. Its first attempt, with the log: {self.link(run, 1)}")
            try:
                self.what_failed(run)
            except Failed as why:
                say(f"What failed there GitHub did not say: {code(str(why))}")
            return False
        ours = [run for run in runs if run["id"] in self.asked]
        if len(ours) < len(self.asked):
            raise Failed("GitHub's list of main's runs lacks one that was asked for")
        if any(run["status"] != "completed" or run["run_attempt"] <= self.asked[run["id"]] for run in ours):
            return False
        sha, deploys = self.deploys(runs)
        lost = all(self.replaced(deploy) for deploy in deploys)
        # Without a run asked for here GitHub starts the first one itself.
        if sha and lost and (deploys or any(run["conclusion"] == "success" for run in ours)):
            return self.deploy(sha)
        if (self.asked or self.without) and any(deploy["status"] in WAITS for deploy in deploys):
            return False
        for run in ours:
            say(f"{self.link(run)} ended at attempt {run['run_attempt']}: {run['conclusion']}.")
        if not self.asked and not self.without:
            how = f"{run['conclusion'] or run['status']} at attempt {run['run_attempt']}"
            say(f"Nothing to ask for. The newest commit's run, {self.link(run)}: {how}.")
        return True

    def deploy(self, sha):
        self.without[sha] = self.without.get(sha, 0) + 1
        if self.without[sha] > GRACE:
            if self.stopped():
                return True
            say(f"No deploy of `{sha[:8]}`, the newest commit CI passed on, is under way. Starting it.")
            start = f"repos/{self.repo}/actions/workflows/{DEPLOY}/dispatches"
            ran("gh", "api", "-X", "POST", start, "-f", "ref=main", "-f", f"inputs[sha]={sha}")
            # Only now: one that GitHub refused is asked for again at the next look.
            self.without[sha] = 0
        return False

    def follow(self):
        missed = 0
        for looked in range(LOOKS):
            if looked:
                time.sleep(PAUSE)
            try:
                if self.look():
                    return
                missed = 0
            except Failed:
                missed += 1
                if missed == MISSES:
                    raise
        raise Failed(f"what was asked for did not end in {LOOKS * PAUSE // 60} minutes: {', '.join(map(str, self.asked))}")

    def what_failed(self, run):
        """Each job that failed at the first attempt, with its tests, or its steps when the log names no test."""
        jobs = every(f"repos/{self.repo}/actions/runs/{run['id']}/attempts/1/jobs", "jobs")
        red = [job for job in jobs if job["conclusion"] in RED]
        # `gates` fails because another did.
        for job in [job for job in red if job["name"] != "gates"] or red:
            what = [f"step {code(step['name'])}" for step in job["steps"] if step["conclusion"] in RED]
            try:
                log = re.sub(r"\x1b\[[0-9;]*m", "", ran("gh", "api", f"repos/{self.repo}/actions/jobs/{job['id']}/logs"))
                what += [f"test {code(test)}" for test in dict.fromkeys(TESTS.findall(log))][:10]
            except Failed as why:
                what.append(f"its log did not come: {code(str(why))}")
            say(f"- {code(job['name'])}: {', '.join(what) or 'no step says so'}")


def main(args):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("repo", metavar="REPO", help="owner/name")
    try:
        Main(parser.parse_args(args).repo).follow()
        return 0
    except Failed as why:
        say(f"error: {code(str(why))}")
        print(f"::error::{' '.join(str(why).split())}")
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
