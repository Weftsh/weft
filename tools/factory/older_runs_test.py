"""What older_runs.py ends of the runs of a made-up GitHub, in place of the `gh` program. No network.

A push can come before any call the script makes, as in specs/tla/BuildTime.tla."""

import contextlib
import io
import json
import re
import subprocess
import sys
import unittest
from unittest import mock
from urllib.parse import parse_qs, urlparse

sys.dont_write_bytecode = True
import older_runs

REPO, OURS, FORK = "x/y", {"id": 1, "owner": {"login": "x"}}, {"id": 2, "owner": {"login": "z"}}
OLD, NEW = "a" * 40, "b" * 40


class Hub:
    def __init__(self):
        self.runs, self.pulls, self.before, self.asked, self.fails = [], [], {}, [], None

    def run_of(self, sha, workflow="ci.yml", status="in_progress", home=OURS, branch="b/1", event="pull_request"):
        run = {"id": 100 + len(self.runs), "head_sha": sha, "path": f".github/workflows/{workflow}", "name": workflow}
        run |= {"status": status, "head_repository": home, "head_branch": branch, "event": event, "conclusion": None}
        self.runs.append(run)
        return run

    def pull(self, sha, home=OURS, branch="b/1"):
        self.pulls.append({"head": {"sha": sha, "ref": branch, "repo": home}})

    def push(self, sha):
        self.pulls[0]["head"]["sha"] = sha
        self.run_of(sha)

    def gh(self, argv, **_):
        path = next(arg for arg in argv if arg.startswith("repos/"))
        self.asked.append(path)
        self.before.pop(len(self.asked), lambda: None)()
        if self.fails and re.search(self.fails, path):
            return subprocess.CompletedProcess(argv, 1, "", "gh: Cannot cancel a workflow run (HTTP 409)")
        return subprocess.CompletedProcess(argv, 0, f"HTTP/2.0 200 OK\r\n\r\n{json.dumps(self.answer(path))}", "")

    def answer(self, path):
        url = urlparse(path)
        rest, query = url.path.removeprefix(f"repos/{REPO}/"), {key: value[0] for key, value in parse_qs(url.query).items()}
        if rest == "pulls":
            owner, _, branch = query["head"].partition(":")
            of = lambda head: head["ref"] == branch and (head["repo"] or OURS)["owner"]["login"] == owner
            return [pull for pull in self.pulls if of(pull["head"])]
        listed = re.fullmatch(r"actions/(?:workflows/(.+)/)?runs", rest)
        if listed:
            wants = {"event": query["event"], "head_branch": query["branch"]}
            wants |= {"status": query["status"]} if "status" in query else {}
            runs = [run for run in self.runs if all(run[key] == want for key, want in wants.items())]
            runs = [run for run in runs if not listed[1] or run["name"] == listed[1]]
            # Runs go on while GitHub counts: of one status it said 6 and gave 4 as this was tried on #2196.
            return {"total_count": len(runs) + ("status" in query), "workflow_runs": runs}
        number, _, what = rest.removeprefix("actions/runs/").partition("/")
        run = next(run for run in self.runs if run["id"] == int(number))
        if what == "cancel":
            run.update(status="completed", conclusion="cancelled")
        return run


class OlderRuns(unittest.TestCase):
    def setUp(self):
        self.hub = Hub()

    def sweep(self, run):
        said = io.StringIO()
        with mock.patch.object(subprocess, "run", self.hub.gh), contextlib.redirect_stdout(said):
            with mock.patch.dict("os.environ", {"GITHUB_STEP_SUMMARY": ""}):
                ended = older_runs.main(REPO, run["id"])
        return ended, said.getvalue()

    def cancelled(self):
        return [run["id"] for run in self.hub.runs if run["conclusion"] == "cancelled"]

    def test_a_push_ends_the_older_ones_runs_whichever_comes_last(self):
        for last in (OLD, NEW):
            self.hub = Hub()
            self.hub.pull(NEW)
            states = ("requested", "waiting", "pending", "queued", "in_progress")
            old = [self.hub.run_of(OLD, name, state) for state in states for name in older_runs.WORKFLOWS]
            new = [self.hub.run_of(NEW, name) for name in older_runs.WORKFLOWS]
            ended, said = self.sweep(old[0] if last == OLD else new[0])
            self.assertEqual((ended, sorted(self.cancelled())), (0, [run["id"] for run in old]), said)
            self.assertIn(f"Ended `build-time.yml`, run {old[0]['id']} of aaaaaaaa.", said)

    def test_a_push_at_any_moment_keeps_its_runs(self):
        for moment in range(1, 8):
            self.hub = Hub()
            self.hub.pull(OLD)
            first = self.hub.run_of(OLD)
            self.hub.before[moment] = lambda: self.hub.push(NEW)
            self.assertEqual(self.sweep(first)[0], 0)
            self.assertNotIn(self.hub.runs[-1]["id"], self.cancelled(), moment)

    def test_it_leaves_alone_what_is_not_an_older_push_of_this_pull_request(self):
        self.hub.pull(NEW)
        self.hub.pull("c" * 40, FORK)
        for more in (
            {"home": FORK},
            {"home": None},
            {"branch": "b/12"},
            {"event": "workflow_dispatch"},
            {"event": "push"},
            {"workflow": "factory.yml"},
            {"workflow": "cla.yml"},
            {"status": "completed"},
        ):
            self.hub.run_of(OLD, **more)
        ended, said = self.sweep(self.hub.run_of(NEW))
        self.assertEqual((ended, self.cancelled()), (0, []))
        self.assertIn("No run of an older push is going.", said)

    def test_a_forks_branch_called_main_is_one_like_any_other(self):
        self.hub.pull(NEW, FORK, "main")
        old, ours = self.hub.run_of(OLD, home=FORK, branch="main"), self.hub.run_of(OLD, branch="main")
        self.sweep(self.hub.run_of(NEW, home=FORK, branch="main"))
        self.assertEqual(self.cancelled(), [old["id"]])
        self.assertIsNone(ours["conclusion"])

    def test_without_an_open_pull_request_nothing_is_ended(self):
        ended, said = self.sweep(self.hub.run_of(OLD))
        self.assertEqual((ended, self.cancelled()), (0, []))
        self.assertIn("no open pull request", said)

    def test_one_that_is_over_is_no_failure_and_one_that_cannot_be_ended_keeps_none_of_the_others(self):
        self.hub.pull(NEW)
        over, stays, goes = self.hub.run_of(OLD), self.hub.run_of(OLD, "mac.yml"), self.hub.run_of(OLD, "walk.yml")
        self.hub.fails = f"/({over['id']}|{stays['id']})/cancel"
        self.hub.before[7] = lambda: over.update(status="completed", conclusion="success")
        ended, said = self.sweep(self.hub.run_of(NEW))
        self.assertEqual((ended, self.cancelled()), (1, [goes["id"]]), said)
        self.assertIn(f"Already over: `ci.yml`, run {over['id']}", said)
        self.assertIn(f"Could not end `mac.yml`, run {stays['id']}", said)


if __name__ == "__main__":
    unittest.main()
