#!/usr/bin/env python3
"""Runs the failed jobs of a red CI run on main again, once, and has the deploy follow when they pass.

  main_again.py REPO RUN

RUN is a CI run that ended. Its failed jobs run again when it is of a push to main, or was started there by hand, failed at
its first attempt and is the newest there. Never for a pull request, never a second time, and not while an open issue has
stop-all. It says which run it started again, which job and which test or step failed, and then waits for how that ends.

A push may come between its look and its request, and the run it asks for then takes the place of that push's run, if that
one waits. So it looks again for as long as it waits, and asks for the newest run when that was cancelled before it began.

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
        self.repo, self.asked, self.without = repo, {}, {}

    def runs(self):
        """The newest first. The helper leaves out a fork's, whose branch may be called main too."""
        try:
            return json.loads(ran("env", f"WEFT_CI_REPO={self.repo}", "bash", MAIN_RUNS, "list"))
        except ValueError as error:
            raise Failed(f"{MAIN_RUNS.name} printed no JSON: {error}") from error

    def again(self, run, how):
        self.asked[run["id"]] = run["run_attempt"]
        ran("gh", "api", "-X", "POST", f"repos/{self.repo}/actions/runs/{run['id']}/{how}")

    def replaced(self, run):
        """Whether it was cancelled while it waited: no job of it began. One that a person stopped has some."""
        if run["conclusion"] != "cancelled":
            return False
        return read(f"repos/{self.repo}/actions/runs/{run['id']}/jobs", dict)["total_count"] == 0

    def link(self, run, attempt=None):
        at = f"https://github.com/{self.repo}/actions/runs/{run['id']}" + (f"/attempts/{attempt}" if attempt else "")
        return f"[{run['id']}]({at}) of `{run['head_sha'][:8]}`"

    def undeployed(self, runs):
        """The commit to deploy: the newest that CI passed on, if one run asked for here passed, and no deploy took it."""
        if not any(run["id"] in self.asked and run["conclusion"] == "success" for run in runs):
            return None
        sha = next(run["head_sha"] for run in runs if run["conclusion"] == "success")
        deploys = read(f"repos/{self.repo}/actions/workflows/{DEPLOY}/runs?per_page=100", dict)["workflow_runs"]
        # One made for the attempt that failed was skipped.
        ours = [d for d in deploys if d["display_title"] == f"Deploy {sha}" and d["conclusion"] != "skipped"]
        return None if any(not self.replaced(deploy) for deploy in ours) else sha

    def settled(self):
        """One look, and at most one request. Whether nothing is left to wait for."""
        runs = self.runs()
        if self.replaced(runs[0]):
            say(f"The newest run, {self.link(runs[0])}, was cancelled while it waited. Asking for it again.")
            self.again(runs[0], "rerun")
            return False
        ours = [run for run in runs if run["id"] in self.asked]
        if len(ours) < len(self.asked):
            raise Failed("GitHub's list of main's runs lacks one that was asked for")
        if any(run["status"] != "completed" or run["run_attempt"] <= self.asked[run["id"]] for run in ours):
            return False
        sha = self.undeployed(runs)
        if sha:
            self.without[sha] = self.without.get(sha, 0) + 1
            if self.without[sha] > GRACE:
                say(f"No deploy started for `{sha[:8]}`, the newest commit CI passed on. Starting it.")
                start = f"repos/{self.repo}/actions/workflows/{DEPLOY}/dispatches"
                ran("gh", "api", "-X", "POST", start, "-f", "ref=main", "-f", f"inputs[sha]={sha}")
                # Only now: one that GitHub refused is asked for again at the next look.
                self.without[sha] = 0
            return False
        for run in ours:
            say(f"{self.link(run)} ended at attempt {run['run_attempt']}: {run['conclusion']}.")
        return True

    def follow(self):
        missed = 0
        for _ in range(LOOKS):
            time.sleep(PAUSE)
            try:
                if self.settled():
                    return
                missed = 0
            except Failed:
                missed += 1
                if missed == MISSES:
                    raise
        raise Failed(f"what was asked for did not end in {LOOKS * PAUSE // 60} minutes: {', '.join(map(str, self.asked))}")

    def refusal(self, run):
        """Why this run is not run again, or None. The look for a newer one is the last before the request."""
        whose = (run["head_repository"] or {}).get("full_name")
        if run["path"].partition("@")[0] != f".github/workflows/{CI}" or whose != self.repo or run["head_branch"] != "main":
            return "it is no CI run of this repository's main"
        if run["event"] not in ("push", "workflow_dispatch"):
            return f"it was started by {run['event']}"
        if run["status"] != "completed" or run["conclusion"] != "failure":
            return f"it did not fail: {run['conclusion'] or run['status']}"
        if run["run_attempt"] != 1:
            return f"it was run again already: this is attempt {run['run_attempt']}"
        if any("pull_request" not in issue for issue in every(f"repos/{self.repo}/issues?state=open&labels=stop-all")):
            return "an open issue has the label stop-all"
        newest = self.runs()[0]
        return None if newest["id"] == run["id"] else f"{self.link(newest)} is newer, and answers for both"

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
    parser.add_argument("run", metavar="RUN", type=int, help="the id of a CI run")
    asked = parser.parse_args(args)
    ci = Main(asked.repo)
    try:
        run = read(f"repos/{asked.repo}/actions/runs/{asked.run}", dict)
        why_not = ci.refusal(run)
        if why_not:
            say(f"Not run again: {ci.link(run)}: {why_not}.")
            return 0
        ci.again(run, "rerun-failed-jobs")
        say(f"Started the failed jobs of {ci.link(run)} again. Its first attempt, with the log: {ci.link(run, 1)}")
        try:
            ci.what_failed(run)
        except Failed as why:
            say(f"What failed there GitHub did not say: {code(str(why))}")
        ci.follow()
        return 0
    except Failed as why:
        say(f"error: {code(str(why))}")
        print(f"::error::{' '.join(str(why).split())}")
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
