"""What main_again.py does with the CI runs of a made-up GitHub, in place of the `gh` program. No network, no waiting: each
pause of the script lets one run of CI and one deploy end.

GitHub's queues are here as specs/tla/MainDeploys.tla has them: pushes come before every call the script makes, and the runs of
two pushes come in either order."""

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
        # Whether a run was cancelled as it waited, which starts a job, but for one that a workflow asked for.
        self.wakes = False

    def come(self, run):
        run.update(status="pending", conclusion=None, jobs=[])
        if self.waits:
            self.waits.update(status="completed", conclusion="cancelled")
            self.wakes = self.wakes or self.waits["by"] == "a person"
        self.waits = run
        self.start()

    def start(self):
        if self.waits and not self.going:
            self.going, self.waits = self.waits, None
            self.going.update(status="in_progress", jobs=[job(self.going)])

    def end(self, conclusion):
        run, self.going = self.going, None
        run.update(status="completed", conclusion=conclusion)
        self.start()
        return run


def job(run, began="2026-12-24T10:00:05Z", conclusion="success"):
    return {"started_at": began, "conclusion": conclusion}


class Hub:
    def __init__(self):
        # main's commits, the oldest first.
        self.line = []
        self.ci, self.deploy, self.runs, self.deploys = Queue(), Queue(), [], []
        self.verdicts, self.live, self.stop = {}, None, []
        # Pauses for which the deploy that is going goes on.
        self.long = 0
        # Whether GitHub starts a deploy for a run that a workflow asked for.
        self.starts = False
        self.asked, self.before, self.fails, self.log = [], {}, None, LOG

    def commit(self):
        self.line.append(f"{len(self.line) + 1:040}")
        return self.line[-1]

    def push(self, sha=None, *verdicts, **more):
        """The CI run of a push, or of a commit pushed before, and how its attempts end: they pass where nothing is said."""
        number = 100 + len(self.runs)
        whose = {"event": "push", "head_branch": "main", "head_repository": {"full_name": REPO}, "path": ".github/workflows/ci.yml"}
        run = {"id": number, "run_attempt": 1, "head_sha": sha or self.commit(), "by": "a person", **whose, **more}
        run["run_started_at"] = "2026-12-24T10:00:00Z"
        self.verdicts[number] = list(verdicts)
        self.runs.append(run)
        self.ci.come(run)
        return run

    def other_way_round(self):
        """Two pushes while a run goes, whose runs GitHub starts the newer first: the older one's has its place."""
        older, newer = self.commit(), self.commit()
        runs = self.push(newer), self.push(older)
        assert runs[0]["conclusion"] == "cancelled"
        return runs

    def red(self):
        """A push whose first attempt just failed."""
        run = self.push(None, "failure")
        self.tick()
        assert (run["conclusion"], self.ci.going) == ("failure", None)
        return run

    def tick(self):
        self.long -= 1
        if self.deploy.going and self.long < 0:
            # not-older.sh refuses one that is older than what is live.
            self.live = max(self.deploy.end("success")["sha"], self.live or "", key=(["", *self.line]).index)
        if self.ci.going:
            verdicts = self.verdicts[self.ci.going["id"]]
            run = self.ci.end(verdicts.pop(0) if verdicts else "success")
            if run["by"] == "a person" or self.starts:
                self.deploys_it(run["head_sha"], run["conclusion"] == "success", run["by"])

    def deploys_it(self, sha, good=True, by="a person"):
        run = {"id": 900 + len(self.deploys), "sha": sha, "display_title": f"Deploy {sha}", "by": by}
        run["run_started_at"] = "2026-12-24T10:00:00Z"
        self.deploys.insert(0, run)
        if good:
            self.deploy.come(run)
        else:
            run.update(status="completed", conclusion="skipped", jobs=[])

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
        if rest.startswith("commits/"):
            at = len(self.line) - 1 if rest == "commits/main" else self.line.index(rest.removeprefix("commits/"))
            return {"sha": self.line[at], "parents": [{"sha": sha} for sha in (self.line[at - 1], "of-the-branch")] if at else []}
        if rest == "issues":
            return self.stop
        if rest == "actions/workflows/deploy.yml/runs":
            return {"total_count": len(self.deploys), "workflow_runs": self.deploys}
        if rest == "actions/workflows/deploy.yml/dispatches":
            assert "ref=main" in argv, argv
            self.deploys_it(argv[-1].removeprefix("inputs[sha]="), by="a workflow")
            return ""
        if re.fullmatch(r"actions/jobs/\d+/logs", rest):
            return self.log
        number, _, what = rest.removeprefix("actions/runs/").partition("/")
        run = next(r for r in [*self.runs, *self.deploys] if r["id"] == int(number))
        if what == "":
            return run
        if what == "jobs":
            return {"total_count": len(run["jobs"]), "jobs": run["jobs"]}
        if what == "attempts/1/jobs":
            named = lambda name, how: {"id": 5, "name": name, "conclusion": how, "steps": [{"name": f"The {name}", "conclusion": how}]}
            jobs = [named("lint", "success"), named("rust (2/2)", "failure"), named("gates", "failure")]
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

    def ran(self, code=0):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(main_again.main([REPO]), code, out.getvalue())
        return out.getvalue()

    def again(self):
        """What it says of a push whose first attempt just failed."""
        self.hub.red()
        return self.ran()

    def posts(self):
        return [asked.partition(f"{REPO}/actions/")[2] for asked in self.hub.asked if asked.startswith("POST ")]

    def left_alone(self, why):
        self.assertIn(why, self.ran())
        self.assertEqual(self.posts(), [])

    def the_newest_is_live(self):
        # What is still under way when a job is done needs nobody, unless a run is cancelled that starts another job.
        for _ in range(12):
            self.hub.tick()
            if self.hub.ci.wakes or self.hub.deploy.wakes:
                self.hub.ci.wakes = self.hub.deploy.wakes = False
                self.ran()
        newest = self.hub.line[-1]
        its = [run["conclusion"] for run in self.hub.runs if run["head_sha"] == newest]
        self.assertEqual((its, self.hub.live), (["success"], newest))


class ARedRun(MainAgain):
    def test_its_failed_jobs_run_again_and_the_commit_goes_live(self):
        for starts in (False, True):
            for event in ("push", "workflow_dispatch"):
                with self.subTest(starts=starts, event=event):
                    self.hub.__init__()
                    self.hub.starts = starts
                    red = self.hub.red()
                    red["event"] = event
                    self.ran()
                    self.hub.tick()
                    self.assertEqual(self.hub.live, red["head_sha"])
                    asked = [f"runs/{red['id']}/rerun-failed-jobs", "workflows/deploy.yml/dispatches"]
                    self.assertEqual(self.posts(), asked[:1] if starts else asked)

    def test_a_second_failure_is_left_alone_and_nothing_is_deployed(self):
        red = self.hub.red()
        self.hub.verdicts[red["id"]] = ["failure"]
        self.assertIn("ended at attempt 2: failure", self.ran())
        self.assertEqual((self.hub.live, len(self.posts())), (None, 1))
        self.hub.asked = []
        self.left_alone("`00000000`: failure at attempt 2")

    def test_it_says_what_failed_and_where_the_first_log_is_and_touches_no_issue(self):
        red = self.hub.red()
        said = self.ran()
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
        self.assertIn(f"- `rust (2/2)`: step `The rust (2/2)`, {named}\n", self.again())

    def test_a_log_that_names_no_test_or_does_not_come_leaves_the_step(self):
        self.hub.log = "2026-12-24T10:00:00Z ##[error]GitHub answered 403\n"
        self.assertIn("- `rust (2/2)`: step `The rust (2/2)`\n", self.again())
        self.hub.fails = "/logs"
        self.assertIn("step `The rust (2/2)`, its log did not come: `gh api", self.again())


class LeftAlone(MainAgain):
    def test_a_newest_commit_whose_run_is_under_way_passed_or_was_stopped(self):
        for how in ("success", "cancelled", None):
            with self.subTest(how=how):
                self.hub.__init__()
                self.hub.red()
                self.hub.push()
                if how:
                    self.hub.ci.end(how)
                self.left_alone("Nothing to ask for")

    def test_the_runs_of_a_fork_or_of_another_commit_than_mains(self):
        self.hub.push()
        self.hub.ci.end("success")
        self.hub.push("f" * 40, "failure")
        self.hub.tick()
        self.left_alone("Nothing to ask for")

    def test_a_red_run_of_an_older_commit_that_came_last(self):
        older, newer = self.hub.commit(), self.hub.commit()
        self.hub.push(newer)
        self.hub.push(older, "failure")
        self.hub.tick()
        self.hub.tick()
        self.assertEqual(self.hub.runs[-1]["conclusion"], "failure")
        self.left_alone("Nothing to ask for")

    def test_everything_while_an_open_issue_says_stop_all(self):
        self.hub.stop = [{"number": 1}]
        self.hub.red()
        self.left_alone("stop-all")
        self.hub.push()
        self.hub.other_way_round()
        self.left_alone("stop-all")

    def test_a_push_of_documents_that_starts_no_run(self):
        self.hub.push()
        self.hub.ci.end("success")
        self.hub.commit()
        self.left_alone("`00000000`: success")


class RunsInAnyOrder(MainAgain):
    def test_the_newest_commits_run_whose_place_an_older_ones_took_is_asked_for(self):
        going = self.hub.push()
        newer, older = self.hub.other_way_round()
        self.ran()
        self.assertEqual(self.posts()[0], f"runs/{newer['id']}/rerun")
        # Nothing ended the one that was going. The older one's place is taken in its turn: the newest answers for both.
        self.assertEqual([going["conclusion"], older["conclusion"]], ["success", "cancelled"])
        self.the_newest_is_live()

    def test_and_so_it_is_after_a_push_of_documents(self):
        self.hub.push()
        newer, _ = self.hub.other_way_round()
        self.hub.commit()
        self.ran()
        self.assertEqual(self.posts()[0], f"runs/{newer['id']}/rerun")

    def test_a_second_run_of_the_newest_commit_answers_for_the_one_it_replaced(self):
        self.hub.push()
        replaced = self.hub.push()
        self.hub.push(replaced["head_sha"], event="workflow_dispatch")
        self.assertEqual(replaced["conclusion"], "cancelled")
        self.left_alone("Nothing to ask for")

    def test_an_older_run_that_comes_while_it_waits_takes_nothing_for_good(self):
        """Again and again, also from the run the job asked for, whose end may wake nobody."""
        self.hub.push()
        newer, older = self.hub.other_way_round()
        self.hub.line.insert(1, "e" * 40)
        self.hub.before = {7: lambda: self.hub.push("e" * 40)}
        self.ran()
        self.the_newest_is_live()

    def deploys_the_other_way_round(self):
        """The older commit's CI ended last, and its deploy has the place of the newer one's."""
        self.hub.__init__()
        going, older, newer = self.hub.commit(), self.hub.commit(), self.hub.commit()
        for sha in (going, newer, older):
            self.hub.push(sha)
            self.hub.ci.end("success")
            self.hub.deploys_it(sha)
        self.assertEqual([deploy["conclusion"] for deploy in self.hub.deploys], [None, "cancelled", None])
        return older, newer

    def test_the_newest_commits_deploy_whose_place_an_older_ones_took_is_started(self):
        self.deploys_the_other_way_round()
        self.assertIn("Starting it", self.ran())
        self.assertEqual(self.posts(), ["workflows/deploy.yml/dispatches"])
        self.the_newest_is_live()
        self.deploys_the_other_way_round()
        self.hub.stop = [{"number": 1}]
        self.left_alone("stop-all")

    def test_it_stays_until_the_deploy_it_started_began(self):
        """The end of that one may wake nobody, and until it began an older one's may take its place."""
        older, newer = self.deploys_the_other_way_round()
        self.hub.long = 8
        self.hub.before = {25: lambda: self.hub.deploys_it(older)}
        self.ran()
        self.assertGreater(len(self.hub.asked), 25)
        self.assertEqual(len(self.posts()), 2)
        self.assertEqual((self.hub.deploys[0]["sha"], self.hub.deploy.waits), (newer, None))
        self.the_newest_is_live()

    def test_a_deploy_a_person_stopped_stays_stopped(self):
        run = self.hub.push()
        self.hub.ci.end("success")
        self.hub.deploys_it(run["head_sha"])
        self.hub.deploy.end("cancelled")
        self.left_alone("Nothing to ask for")

    def test_a_second_attempt_that_waited_counts_only_the_jobs_it_began(self):
        """GitHub lists the jobs that passed before with the attempt that runs the failed ones again."""
        self.hub.push()
        newer, _ = self.hub.other_way_round()
        newer.update(run_attempt=2, jobs=[job(newer, "2026-12-24T09:00:00Z"), job(newer, conclusion="skipped")])
        self.ran()
        self.assertEqual(self.posts()[0], f"runs/{newer['id']}/rerun")


class PushesMeanwhile(MainAgain):
    def test_the_newest_push_is_checked_and_goes_live_wherever_two_come_in_either_order(self):
        self.hub.red()
        self.ran()
        calls = len(self.hub.asked)
        self.assertGreater(calls, 8)
        lost = 0
        for starts in (False, True):
            for pushes in ("in order", "the other way round"):
                for place in range(1, calls + 1):
                    with self.subTest(place=place, starts=starts, pushes=pushes):
                        self.hub.__init__()
                        self.hub.starts = starts
                        self.hub.red()
                        two = lambda: (self.hub.push(), self.hub.push())
                        self.hub.before = {place: two if pushes == "in order" else self.others}
                        self.ran()
                        self.the_newest_is_live()
                        lost += any(post.endswith("/rerun") for post in self.posts())
        self.assertGreater(lost, 2)

    def others(self):
        """The newer push's run comes first, and a run goes or waits already."""
        older, newer = self.hub.commit(), self.hub.commit()
        self.hub.push(newer)
        self.hub.push(older)

    def test_a_newer_run_that_a_person_stopped_stays_stopped(self):
        self.hub.red()

        def stopped():
            self.hub.push()
            self.hub.ci.end("cancelled")

        self.hub.before = {5: stopped}
        self.ran()
        self.assertEqual([post for post in self.posts() if post.endswith("/rerun")], [])


class GitHubDoesNotAnswer(MainAgain):
    def test_the_job_is_red_and_says_why(self):
        for fails in ("rerun-failed-jobs", "main's runs", "GET .*/issues", "GET .*/commits/main", "dispatches"):
            with self.subTest(fails=fails):
                self.hub.__init__()
                red = self.hub.red()
                self.hub.fails = fails
                self.assertRegex(self.ran(code=1), "error: `.*\n::error::.*403")

    def test_a_few_answers_that_do_not_come_while_it_waits_change_nothing(self):
        red = self.hub.red()
        self.hub.before = {
            7: lambda: setattr(self.hub, "fails", "."),
            10: lambda: setattr(self.hub, "fails", None),
        }
        self.ran()
        self.hub.tick()
        self.assertEqual(self.hub.live, red["head_sha"])

    def test_it_does_not_wait_for_ever(self):
        red = self.hub.red()
        with mock.patch.object(main_again.time, "sleep", lambda _: None):
            self.assertIn("did not end in 60 minutes: 100", self.ran(code=1))


if __name__ == "__main__":
    unittest.main()
