"""What main_again.py does with the CI runs of a made-up GitHub, in place of the `gh` program. No network, no waiting: each
pause of the script lets one run of CI and one deploy end.

GitHub's queues are here as specs/tla/MainDeploys.tla has them, and pushes come before every call the script makes."""

import contextlib
import io
import json
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.dont_write_bytecode = True
import main_again

REPO = "x/y"
LOG = (
    "2026-12-24T10:02:42.5Z \x1b[31m        FAIL\x1b[0m [ 131.252s] (3370/3370) weft-features run::every_promise_holds\n"
    "2026-12-24T10:02:42.7Z        ✘  When the `preview` is removed\n"
    "2026-12-24T10:02:42.8Z     1 step(s) failed: see the steps marked ✘ above\n"
    "2026-12-24T10:02:42.9Z         FAIL [ 131.252s] (3370/3370) weft-features run::every_promise_holds\n"
    "2026-12-24T07:59:17.7Z [2/3]   ✘  29 .features-gen/servers.feature.spec.js:316:3 › The edge address (3.5s)\n"
)


class Queue:
    """A concurrency group: one goes, one waits, and a newer one takes the place of the one that waits."""

    def __init__(self):
        self.going = self.waits = None

    def come(self, run):
        run.update(status="queued", conclusion=None, jobs=0)
        if self.waits:
            self.waits.update(status="completed", conclusion="cancelled")
        self.waits = run
        self.start()

    def start(self):
        if self.waits and not self.going:
            self.going, self.waits = self.waits, None
            self.going.update(status="in_progress", jobs=10)

    def end(self, conclusion):
        run, self.going = self.going, None
        run.update(status="completed", conclusion=conclusion)
        self.start()
        return run


class Hub:
    def __init__(self):
        self.ci, self.deploy, self.runs, self.deploys = Queue(), Queue(), [], []
        self.verdicts, self.live, self.stop = {}, None, []
        # Whether GitHub starts a deploy for a run that a workflow asked for.
        self.starts = False
        self.asked, self.before, self.fails, self.log = [], {}, None, LOG

    def push(self, sha=None, *verdicts, **more):
        """A CI run of a push, and how its attempts end: they pass where nothing is said."""
        number = 100 + len(self.runs)
        whose = {"event": "push", "head_branch": "main", "head_repository": {"full_name": REPO}, "path": ".github/workflows/ci.yml"}
        run = {"id": number, "run_attempt": 1, "head_sha": sha or f"{number:040}", "by": "a person", **whose, **more}
        self.verdicts[number] = list(verdicts)
        self.runs.append(run)
        self.ci.come(run)
        return run

    def red(self):
        """A push whose first attempt just failed."""
        run = self.push(None, "failure")
        self.tick()
        assert (run["conclusion"], self.ci.going) == ("failure", None)
        return run

    def tick(self):
        if self.deploy.going:
            self.live = self.deploy.end("success")["sha"]
        if self.ci.going:
            verdicts = self.verdicts[self.ci.going["id"]]
            run = self.ci.end(verdicts.pop(0) if verdicts else "success")
            if run["by"] == "a person" or self.starts:
                self.deploys_it(run["head_sha"], run["conclusion"] == "success")

    def deploys_it(self, sha, good=True):
        run = {"id": 900 + len(self.deploys), "sha": sha, "display_title": f"Deploy {sha}"}
        self.deploys.insert(0, run)
        if good:
            self.deploy.come(run)
        else:
            run.update(status="completed", conclusion="skipped", jobs=2)

    def run(self, argv, **_):
        listed = argv[-1] == "list"
        path = "main's runs" if listed else next(arg for arg in argv if arg.startswith("repos/"))
        self.asked.append(f"{'POST' if 'POST' in argv else 'GET'} {path}")
        self.before.pop(len(self.asked), lambda: None)()
        if self.fails and re.search(self.fails, self.asked[-1]):
            return subprocess.CompletedProcess(argv, 1, "", "gh: Resource not accessible (HTTP 403)")
        body = [r for r in reversed(self.runs) if r["event"] != "pull_request"] if listed else self.answer(path, argv)
        text = body if isinstance(body, str) else json.dumps(body)
        return subprocess.CompletedProcess(argv, 0, f"HTTP/2.0 200 OK\r\n\r\n{text}" if "-i" in argv else text, "")

    def answer(self, path, argv):
        rest = path.partition("?")[0].removeprefix(f"repos/{REPO}/")
        if rest == "issues":
            return self.stop
        if rest == "actions/workflows/deploy.yml/runs":
            return {"total_count": len(self.deploys), "workflow_runs": self.deploys}
        if rest == "actions/workflows/deploy.yml/dispatches":
            assert "ref=main" in argv, argv
            self.deploys_it(argv[-1].removeprefix("inputs[sha]="))
            return ""
        if re.fullmatch(r"actions/jobs/\d+/logs", rest):
            return self.log
        number, _, what = rest.removeprefix("actions/runs/").partition("/")
        run = next(r for r in [*self.runs, *self.deploys] if r["id"] == int(number))
        if what == "":
            return run
        if what == "jobs":
            return {"total_count": run["jobs"], "jobs": []}
        if what == "attempts/1/jobs":
            job = lambda name, how: {"id": 5, "name": name, "conclusion": how, "steps": [{"name": f"The {name}", "conclusion": how}]}
            jobs = [job("lint", "success"), job("rust (2/2)", "failure"), job("gates", "failure")]
            return {"total_count": 3, "jobs": jobs}
        assert what in ("rerun", "rerun-failed-jobs") and "POST" in argv, path
        assert run["status"] == "completed", f"GitHub refuses: {run} is under way"
        run.update(run_attempt=run["run_attempt"] + 1, by="a workflow")
        self.ci.come(run)
        return ""


class MainAgain(unittest.TestCase):
    def setUp(self):
        self.hub = Hub()
        self.summary = Path(tempfile.mkstemp()[1])
        self.addCleanup(self.summary.unlink)
        for patch in (
            mock.patch.object(main_again.subprocess, "run", lambda *a, **k: self.hub.run(*a, **k)),
            mock.patch.object(main_again.time, "sleep", lambda _: self.hub.tick()),
            mock.patch.dict(os.environ, {"GITHUB_STEP_SUMMARY": str(self.summary)}),
        ):
            patch.start()
            self.addCleanup(patch.stop)

    def ran(self, run, code=0):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(main_again.main([REPO, str(run["id"])]), code, out.getvalue())
        return out.getvalue()

    def posts(self):
        return [asked.partition(f"{REPO}/actions/")[2] for asked in self.hub.asked if asked.startswith("POST ")]

    def refused(self, run, why):
        self.assertIn(why, self.ran(run))
        self.assertEqual(self.posts(), [])


class ARedRun(MainAgain):
    def test_its_failed_jobs_run_again_and_the_commit_goes_live(self):
        for starts in (False, True):
            for event in ("push", "workflow_dispatch"):
                with self.subTest(starts=starts, event=event):
                    self.hub.__init__()
                    self.hub.starts = starts
                    red = self.hub.red()
                    red["event"] = event
                    self.ran(red)
                    self.hub.tick()
                    self.assertEqual(self.hub.live, red["head_sha"])
                    asked = [f"runs/{red['id']}/rerun-failed-jobs", "workflows/deploy.yml/dispatches"]
                    self.assertEqual(self.posts(), asked[:1] if starts else asked)

    def test_a_second_failure_is_left_alone_and_nothing_is_deployed(self):
        red = self.hub.red()
        self.hub.verdicts[red["id"]] = ["failure"]
        self.assertIn("ended at attempt 2: failure", self.ran(red))
        self.assertEqual((self.hub.live, len(self.posts())), (None, 1))
        self.hub.asked = []
        self.refused(red, "it was run again already: this is attempt 2")

    def test_it_says_what_failed_and_where_the_first_log_is_and_touches_no_issue(self):
        red = self.hub.red()
        said = self.ran(red)
        self.assertIn(f"https://github.com/{REPO}/actions/runs/{red['id']}/attempts/1", said)
        self.assertIn(
            "- `rust (2/2)`: step `The rust (2/2)`, test `weft-features run::every_promise_holds`, "
            "test `When the preview is removed`, "
            "test `29 .features-gen/servers.feature.spec.js:316:3 › The edge address (3.5s)`\n",
            said,
        )
        self.assertNotIn("gates", said)
        self.assertEqual(self.summary.read_text(encoding="utf-8").split(), said.split())
        self.assertFalse([post for post in self.hub.asked if post.startswith("POST") and "/issues" in post])

    def test_each_way_nextest_says_that_a_test_failed_is_read(self):
        lines = (Path(__file__).parent / "nextest_lines_test.txt").read_text(encoding="utf-8").splitlines()
        listed = lines[next(at for at, line in enumerate(lines) if line.startswith("     Summary [")) + 1 : -1]
        self.hub.log = "".join(f"2026-12-24T10:02:42.5Z {line}\n" for line in lines)
        named = ", ".join(f"test `{line.split(') ')[1]}`" for line in listed)
        self.assertIn(f"- `rust (2/2)`: step `The rust (2/2)`, {named}\n", self.ran(self.hub.red()))

    def test_a_log_that_names_no_test_or_does_not_come_leaves_the_step(self):
        self.hub.log = "2026-12-24T10:00:00Z ##[error]GitHub answered 403\n"
        self.assertIn("- `rust (2/2)`: step `The rust (2/2)`\n", self.ran(self.hub.red()))
        self.hub.fails = "/logs"
        self.assertIn("step `The rust (2/2)`, its log did not come: `gh api", self.ran(self.hub.red()))


class LeftAlone(MainAgain):
    def test_one_that_is_no_red_first_attempt_of_main(self):
        for why, more in {
            "it is no CI run of this repository's main": {"head_repository": {"full_name": "stranger/y"}},
            "it is no CI run of this": {"head_repository": None},
            "it is no CI run": {"head_branch": "a-branch"},
            "it is no": {"path": ".github/workflows/heavy.yml"},
            "it was started by pull_request": {"event": "pull_request"},
            "it did not fail: cancelled": {"conclusion": "cancelled"},
            "it did not fail: success": {"conclusion": "success"},
            "it did not fail: in_progress": {"status": "in_progress", "conclusion": None},
            "this is attempt 2": {"run_attempt": 2},
        }.items():
            with self.subTest(why=why):
                red = self.hub.red()
                red.update(more)
                self.refused(red, why)

    def test_one_that_a_newer_run_answers_for_in_any_state(self):
        for conclusion in ("success", "failure", "cancelled", None):
            with self.subTest(conclusion=conclusion):
                red, newer = self.hub.red(), self.hub.push()
                newer.update(status="completed" if conclusion else "in_progress", conclusion=conclusion)
                self.hub.ci = Queue()
                self.refused(red, "is newer, and answers for both")

    def test_everything_while_an_open_issue_says_stop_all(self):
        self.hub.stop = [{"number": 1}]
        self.refused(self.hub.red(), "stop-all")


class PushesMeanwhile(MainAgain):
    def test_the_newest_push_is_checked_and_goes_live_wherever_two_come(self):
        red = self.hub.red()
        self.ran(red)
        calls = len(self.hub.asked)
        self.assertGreater(calls, 8)
        lost = 0
        for starts in (False, True):
            for place in range(1, calls + 1):
                with self.subTest(place=place, starts=starts):
                    self.hub.__init__()
                    self.hub.starts = starts
                    red = self.hub.red()
                    self.hub.before = {place: lambda: (self.hub.push(), self.hub.push())}
                    self.ran(red)
                    lost += any(post.endswith("/rerun") for post in self.posts())
                    # What is still under way when the job is done needs nobody.
                    for _ in range(6):
                        self.hub.tick()
                    newest = self.hub.runs[-1]
                    self.assertEqual((newest["conclusion"], self.hub.live), ("success", newest["head_sha"]))
        # Between the look and the request: the request takes the place of the second push's run.
        self.assertEqual(lost, 2)

    def test_a_newer_run_that_a_person_stopped_stays_stopped(self):
        red = self.hub.red()

        def stopped():
            self.hub.push()
            self.hub.ci.end("cancelled")

        self.hub.before = {5: stopped}
        self.ran(red)
        self.assertEqual([post for post in self.posts() if post.endswith("/rerun")], [])


class GitHubDoesNotAnswer(MainAgain):
    def test_the_job_is_red_and_says_why(self):
        for fails in ("rerun-failed-jobs", "main's runs", "GET .*/issues", "GET .*/runs/100$", "dispatches"):
            with self.subTest(fails=fails):
                self.hub.__init__()
                red = self.hub.red()
                self.hub.fails = fails
                self.assertRegex(self.ran(red, code=1), "error: `.*\n::error::.*403")

    def test_a_few_answers_that_do_not_come_while_it_waits_change_nothing(self):
        red = self.hub.red()
        self.hub.before = {
            7: lambda: setattr(self.hub, "fails", "."),
            10: lambda: setattr(self.hub, "fails", None),
        }
        self.ran(red)
        self.hub.tick()
        self.assertEqual(self.hub.live, red["head_sha"])

    def test_it_does_not_wait_for_ever(self):
        red = self.hub.red()
        with mock.patch.object(main_again.time, "sleep", lambda _: None):
            self.assertIn("did not end in 60 minutes: 100", self.ran(red, code=1))


if __name__ == "__main__":
    unittest.main()
