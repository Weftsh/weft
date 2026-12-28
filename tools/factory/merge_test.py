"""What merge.py answers, over a made-up GitHub in place of the `gh` program. No network.

A verdict that a merge of main came after needs real git histories: those tests are in merge_history_test.py. So does
the check on the pull request joined with main as it is now: merge_joined_test.py."""

import contextlib
import io
import json
import re
import subprocess
import sys
import unittest
from pathlib import Path
from unittest import mock
from urllib.parse import unquote

sys.dont_write_bytecode = True
import merge

A, B, C, MAIN, BEFORE = "a" * 40, "b" * 40, "c" * 40, "e" * 40, "f" * 40
# What GitHub answered for #1580.
STACKED = "Merging stacked PRs via this endpoint is not supported. Use the asynchronous merge endpoint instead."
FACTORY = Path(merge.__file__).resolve().parent
ITEM, PULL = f"{merge.REPO}/issues/7", f"{merge.REPO}/pulls/7"


def said(word, sha, *lines, login="duet", app="claude"):
    body = "\n".join([word, f"Commit `{sha}`", *lines])
    return {"user": {"login": login}, "performed_via_github_app": app and {"slug": app}, "body": body}


def passed(sha, *review):
    return [said("TEST VERDICT: PASS", sha), said("VERDICT: PASS", sha, *review)]


MERGED = "2026-12-24T10:00:00Z"


class GitHub:
    """One pull request, #7, that may merge, asked as `gh api -i -X <method> <path>` asks."""

    def __init__(self):
        self.pull = {
            "state": "open", "draft": False, "merged": False, "mergeable": True, "author_association": "MEMBER",
            "base": {"ref": "main"}, "head": {"sha": A, "ref": "claude/x", "repo": {"full_name": "Weftsh/weft"}},
            "labels": [{"name": "review-pass"}],
        }  # fmt: skip
        self.comments, self.files, self.stops = passed(A), [], []
        self.runs = [self.check("gates"), self.check("signed"), self.check("factory")]
        self.status = {"state": "pending", "total_count": 0}
        # main is where it was when CI started. What moves it since is in merge_joined_test.py.
        dated = {"committer": {"date": "2026-12-24T08:00:00Z"}}
        self.commits = {"main": {"sha": MAIN, "parents": [{"sha": BEFORE}, {"sha": B}], "commit": dated}}
        self.ci = [{"id": 1, "created_at": "2026-12-24T09:00:00Z", "conclusion": "success"}]
        self.asked, self.before, self.fails, self.git = [], {}, None, None
        self.runs_of = {}  # The checks of a commit that has others than `runs`.
        self.others = []  # Other pull requests. #7 stands on the one whose branch is its base.
        self.events = []
        self.others_events = []  # Of their labels, by whom and when, as GitHub lists them.
        self.left = "behind"  # How main stands to the newest commit that #7 has of that branch.
        self.at = {}  # What somebody else does once that many seconds were waited.
        self.changes("README.md")

    def check(self, name, conclusion="success", status="completed", id=1):
        return {"id": id, "name": name, "conclusion": conclusion, "status": status}

    def changes(self, *files, status="modified"):
        self.files = [f if isinstance(f, dict) else {"filename": f, "status": status} for f in files]

    def push(self, sha):
        self.pull["head"]["sha"] = sha

    def labels(self):
        return [label["name"] for label in self.pull["labels"]]

    def run(self, argv, **how):
        if argv[0] == "git":
            assert self.git, argv
            return self.git(argv, **how)
        assert argv[:4] == ["gh", "api", "-i", "-X"], argv
        method, path, fields = argv[4], argv[5], argv[7::2]
        self.asked.append(f"{method} {path}")
        for call in [call for call in self.before if re.search(call, self.asked[-1])]:
            self.before.pop(call)()  # What somebody else does just before this call, once.
        if self.fails and re.search(self.fails, self.asked[-1]):
            return subprocess.CompletedProcess(argv, 1, "", "error connecting to api.github.com")
        code, body = self.answer(method, path, fields)
        said = "" if code == 204 else json.dumps(body)
        printed = f"HTTP/2.0 {code} Said\r\nContent-Type: application/json\r\n\r\n{said}"
        return subprocess.CompletedProcess(argv, 0 if code < 300 else 1, printed, "" if code < 300 else f"gh: {body.get('message')} (HTTP {code})")

    def answer(self, method, path, fields):
        path, _, query = path.partition("?")
        page = int((re.search(r"\bpage=(\d+)", query) or [0, 1])[1]) - 1
        cut = lambda rows: rows[page * 100 : page * 100 + 100]
        if (method, path) == ("GET", PULL):
            return 200, {"changed_files": len(self.files), **self.pull}
        if (method, path) == ("GET", f"{PULL}/files"):
            return 200, cut(self.files)
        if (method, path) == ("GET", f"{ITEM}/comments"):
            return 200, cut(self.comments)
        if (method, path) == ("GET", f"{merge.REPO}/issues"):
            return 200, self.stops
        if method == "GET" and path.endswith("/check-runs"):
            of = self.runs_of.get(path.split("/")[-2], self.runs)
            runs = [r for r in of if "check_name=" not in query or r["name"] == "factory"]
            return 200, {"total_count": len(runs), "check_runs": cut(runs)}
        if (method, path) == ("GET", f"{merge.REPO}/actions/workflows/ci.yml/runs"):
            assert "event=pull_request&" in query and re.search(r"\bhead_sha=[0-9a-f]{40}&", query), query
            return 200, {"total_count": len(self.ci), "workflow_runs": cut(self.ci)}
        if method == "GET" and path.endswith("/status"):
            return 200, self.status
        if method == "GET" and path.startswith(f"{merge.REPO}/commits/"):
            return 200, self.commits[path.rpartition("/")[2]]
        if (method, path) == ("GET", f"{ITEM}/events"):
            return 200, cut(self.events)
        if (method, path) == ("GET", f"{merge.REPO}/pulls"):
            asked = dict(part.split("=") for part in query.split("&"))
            head, base = (unquote(asked.get(end, "")).removeprefix("Weftsh:") for end in ("head", "base"))
            of = [o for o in self.others if o["state"] == asked["state"]]
            return 200, cut([o for o in of if head in ("", o["head"]["ref"]) and base in ("", o["base"]["ref"])])
        if other := re.fullmatch(rf"{merge.REPO}/(?:pulls/(\d+)|issues/(\d+)/events)", path) if method == "GET" else None:
            if other[2]:
                return 200, cut([event for number, event in self.others_events if number == int(other[2])])
            return 200, next(o for o in self.others if o["number"] == int(other[1]))
        if method == "GET" and path.startswith(f"{merge.REPO}/compare/"):
            two = unquote(path.rpartition("/")[2])
            if two == f"{self.pull['base']['ref']}...{self.pull['head']['sha']}":
                return 200, {"status": "ahead", "merge_base_commit": {"sha": C}}
            assert two == f"main...{C}", two
            return 200, {"status": self.left, "merge_base_commit": {"sha": C}}
        if (method, path) == ("POST", f"{merge.REPO}/stacks/3/unstack"):
            if not self.pull.get("stack"):
                return 404, {"message": "Not Found"}
            self.pull["stack"] = None
            return 204, None
        if (method, path) == ("PATCH", PULL):
            self.pull["base"] = {"ref": fields[0].removeprefix("base=")}
            return 200, self.pull
        if other := re.fullmatch(rf"{merge.REPO}/issues/(\d+)/labels(/review-pass)?", path) if "/7/" not in path else None:
            [one] = [o for o in self.others if o["number"] == int(other[1])]
            assert method == ("DELETE" if other[2] else "POST"), method
            one["labels"] = [] if other[2] else [{"name": fields[0].removeprefix("labels[]=")}]
            self.labeled(one["number"], "unlabeled" if other[2] else "labeled", "review-pass")
            return 200, one["labels"]
        if (method, path) == ("PUT", f"{PULL}/merge") and self.pull.get("stack"):
            return 403, {"message": STACKED}
        if (method, path) == ("PUT", f"{PULL}/merge"):
            if f"sha={self.pull['head']['sha']}" not in fields:
                return 409, {"message": "Head branch was modified. Review and try the merge again."}
            assert "merge_method=merge" in fields, fields
            self.pull |= {"state": "closed", "merged": True, "merged_at": MERGED}
            return 200, {"merged": True}
        if (method, path) == ("POST", f"{ITEM}/comments"):
            self.comments.append(said(fields[0].removeprefix("body="), A))
            return 201, {}
        if (method, path) == ("DELETE", f"{ITEM}/labels/review-pass"):
            if "review-pass" not in self.labels():
                return 404, {"message": "Label does not exist"}
            self.pull["labels"] = [x for x in self.pull["labels"] if x["name"] != "review-pass"]
            return 200, self.pull["labels"]
        if (method, path) == ("POST", f"{ITEM}/labels"):
            self.pull["labels"].append({"name": fields[0].removeprefix("labels[]=")})
            return 200, self.pull["labels"]
        raise AssertionError(f"nobody expected {method} {path}")

    def labeled(self, number, event, label, by="Duet", at="2026-12-24T10:00:01Z"):
        self.others_events.append((number, {"event": event, "label": {"name": label}, "actor": by and {"login": by}, "created_at": at}))

    def changed(self):
        return [asked for asked in self.asked if not asked.startswith("GET ")]


class Asked(unittest.TestCase):
    def setUp(self):
        self.hub = GitHub()
        self.slept = []
        for patch in (
            mock.patch.object(merge.subprocess, "run", lambda argv, **how: self.hub.run(argv, **how)),
            mock.patch.object(merge.time, "sleep", self.sleep),
            mock.patch.dict(merge.os.environ, {"FACTORY_ACCOUNT": "duet", "XDG_CACHE_HOME": "/nowhere"}),
        ):
            patch.start()
            self.addCleanup(patch.stop)

    def sleep(self, seconds):
        self.slept.append(seconds)
        for due in sorted(at for at in self.hub.at if at <= sum(self.slept)):
            self.hub.at.pop(due)()

    def ask(self, *how):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = merge.main(["7", *how])
        *self.reasons, last = out.getvalue().strip().split("\n")
        self.assertEqual(code, 1 if last.startswith("error") else 0)
        return last

    def refused(self, reason, turn=None):
        """A look says no for that reason, says whose turn it is, and changes nothing."""
        self.hub.asked = []
        last = self.ask()
        self.assertRegex(last, "^no 7: ")
        self.assertRegex("\n".join(self.reasons), reason)
        self.assertIn(f"hand it on as {turn}" if turn else "would", last)
        self.assertEqual(self.hub.changed(), [])


class Merging(Asked):
    def test_a_look_says_yes_and_changes_nothing(self):
        self.assertRegex(self.ask(), f"^yes 7: commit {A} may merge.*--act")
        self.assertEqual(self.hub.changed(), [])

    def test_with_act_the_commit_it_looked_at_is_merged(self):
        self.assertRegex(self.ask("--act"), f"^merged 7: commit {A} is on main. Stop")
        self.assertEqual(self.hub.changed(), [f"PUT {PULL}/merge"])

    def test_a_push_between_the_look_and_the_merge_is_not_merged(self):
        # specs/tla/FactoryMerge.tla: at every call of the look, and right before the merge.
        for call in ("check-runs", "/comments", "/files", "PUT"):
            for may in (False, True):
                with self.subTest(call=call, may=may):
                    self.hub = GitHub()

                    def push():
                        self.hub.push(B)
                        self.hub.comments = passed(B) if may else [said("TEST VERDICT: BLOCK", B)]

                    self.hub.git = lambda argv, **_: subprocess.CompletedProcess(argv, 0, f"{B} {MAIN}\n", "")
                    self.hub.before = {call: push}
                    last = self.ask("--act")
                    self.assertNotIn(A, last)
                    # The newer one is looked at anew, and goes in only when it may.
                    self.assertEqual(self.hub.pull["merged"], may and last.startswith(f"merged 7: commit {B}"))
                    if call == "PUT":
                        self.assertRegex(last, "^merged" if may else "^handed")

    def test_a_merge_whose_answer_got_lost_is_seen_at_the_next_look(self):
        def merged():
            self.hub.pull |= {"state": "closed", "merged": True}
            self.hub.fails = "PUT"

        self.hub.before = {"PUT": merged}
        self.assertRegex(self.ask("--act"), f"^merged 7: commit {A}")
        self.hub = GitHub()
        self.hub.before = {"PUT": lambda: setattr(self.hub, "fails", ".")}
        self.assertRegex(self.ask("--act"), f"^error 7: GitHub was asked to merge {A} and may have")


class Waiting(Asked):
    def running(self):
        """A new pull request that lacks nothing but an end of its CI."""
        self.hub, self.slept = GitHub(), []
        self.hub.runs[0] = self.hub.check("gates", None, "in_progress")

    def ends(self, how="success"):
        self.hub.runs = [self.hub.check("gates", how), *self.hub.runs[1:]]

    def looks(self):
        return len([call for call in self.hub.asked if "stop-all" in call])

    def test_ten_minutes_for_ci_take_at_most_thirty_calls(self):
        for end, answer, looks in ((None, "wait", 1), (479, "merged", 2)):
            with self.subTest(end=end):
                self.running()
                self.hub.at = {end: self.ends} if end else {}
                self.assertRegex(self.ask("--act"), f"^{answer} 7: ")
                self.assertLessEqual(len(self.hub.asked), 30)
                self.assertEqual(self.looks(), looks)
                self.assertTrue(all(45 <= pause <= 60 for pause in self.slept), self.slept)
                # With the calls it stays under the ten minutes a command may run.
                self.assertEqual(sum(self.slept), 480)
                self.assertEqual(self.hub.changed(), [f"PUT {PULL}/merge"] if end else [])

    def test_the_wait_asks_for_the_check_runs_and_for_the_status_once_they_are_done(self):
        self.running()
        self.hub.status = {"state": "pending", "total_count": 1}
        asked = []
        self.hub.at = {
            1: self.hub.asked.clear,
            121: lambda: (asked.append([*self.hub.asked]), self.ends(), self.hub.asked.clear()),
            181: lambda: (asked.append([*self.hub.asked]), self.hub.status.update(state="success")),
        }
        self.assertRegex(self.ask("--act"), "^merged 7: ")
        runs, status = f"GET {merge.REPO}/commits/{A}/check-runs", f"GET {merge.REPO}/commits/{A}/status"
        asked = [{call.partition("?")[0] for call in calls} for calls in asked]
        self.assertEqual(asked, [{runs}, {runs, status}])

    def test_a_job_that_no_mac_took_holds_up_no_merge_and_one_that_ran_counts(self):
        for conclusion, status, answer in (
            (None, "queued", "yes"), ("cancelled", "completed", "yes"), ("success", "completed", "yes"),
            (None, "in_progress", "no"), ("failure", "completed", "no"),
        ):  # fmt: skip
            with self.subTest(conclusion=conclusion, status=status):
                self.hub.runs[3:] = [self.hub.check("mac", conclusion, status)]
                self.assertRegex(self.ask(), f"^{answer} 7: ")
        # Of every other job both say no.
        for conclusion, status in ((None, "queued"), ("cancelled", "completed")):
            self.hub.runs[3:] = [self.hub.check("rust", conclusion, status)]
            self.assertRegex(self.ask(), "^no 7: ")

    def test_the_walk_holds_up_no_merge_however_it_stands_and_only_by_its_whole_name(self):
        # `walk` tells QA what a machine saw, and is not CI (docs/working/factory.md).
        gates, signed = self.hub.runs[:2]
        for conclusion, status in (
            ("success", "completed"), ("failure", "completed"), ("cancelled", "completed"), ("timed_out", "completed"),
            (None, "queued"), (None, "in_progress"),
        ):  # fmt: skip
            with self.subTest(conclusion=conclusion, status=status):
                walk = self.hub.check("walk", conclusion, status)
                self.hub.runs = [gates, signed, walk]
                self.assertRegex(self.ask(), "^yes 7: ")
                for there, missing in ((gates, "signed"), (signed, "gates")):
                    self.hub.runs = [there, walk]
                    self.assertRegex(self.ask(), "^no 7: ", f"without {missing}")
                    self.assertEqual(self.reasons, [f"- {merge.CI_RUNS}"])
                if conclusion != "success":
                    for name in ("walk-build", "walk-runner", "walk-runner (4)"):
                        self.hub.runs = [gates, signed, self.hub.check(name, conclusion, status)]
                        self.assertRegex(self.ask(), "^yes 7: ", name)
                    for name in ("walk-2", "Walk", "walk ", "walk (1/2)", "a walk", "walk-runners", "walk-build (1)"):
                        self.hub.runs = [gates, signed, self.hub.check(name, conclusion, status)]
                        self.assertRegex(self.ask(), "^no 7: ", name)
        self.hub.runs = [gates, signed, self.hub.check("walk", "failure")]
        self.assertRegex(self.ask("--act"), f"^merged 7: commit {A} is on main")

    def test_a_cancelled_run_counts_until_a_newer_one_of_its_name_is_there(self):
        # A label started build-time.yml again and so cancelled its run: #684's commit 8a2e2773 was green, and "failed".
        # specs/tla/BuildTimeMC.must-fail-counts.cfg.
        def build(id, conclusion, status="completed"):
            return self.hub.check("clean-build", conclusion, status, id)

        cancelled = build(2, "cancelled")
        for what, runs, reason in (
            ("a newer one passed", [cancelled, build(3, "success")], None),
            ("GitHub lists the newest first", [build(3, "success"), cancelled], None),
            ("the newer one still runs", [cancelled, build(3, None, "in_progress")], "CI is not finished"),
            ("the newer one failed", [cancelled, build(3, "failure")], "CI failed"),
            ("the newer one was cancelled too", [cancelled, build(3, "cancelled")], "CI failed"),
            ("nothing newer", [build(1, "success"), cancelled], "CI failed"),
            ("a newer one of another name", [cancelled, self.hub.check("rust", id=3)], "CI failed"),
            ("one that failed, and a newer one passed", [build(2, "failure"), build(3, "success")], "CI failed"),
        ):
            with self.subTest(what=what):
                self.hub.runs[3:] = runs
                self.assertRegex(self.ask(), "^no 7: " if reason else "^yes 7: ")
                if reason:
                    self.assertIn(reason, "\n".join(self.reasons))

    def test_what_came_during_the_wait_stops_the_merge(self):
        # specs/tla/FactoryMergeMC.must-fail-stale.cfg: a merge on what the look before the wait said.
        came = {
            "a stop-all": (lambda: self.hub.stops.append({"number": 1}), "stopped"),
            "another label": (lambda: self.hub.pull["labels"].append({"name": "hold"}), "gone"),
            "review-pass off": (lambda: self.hub.pull["labels"].clear(), "gone"),
            "a block": (lambda: self.hub.comments.append(said("VERDICT: BLOCK", A)), "handed"),
            "a file": (lambda: self.hub.changes("deploy/terraform/main.tf"), "handed"),
            "a conflict": (lambda: self.hub.pull.update(mergeable=False), "repair"),
        }
        for what, (comes, answer) in came.items():
            for ends in (True, False):
                with self.subTest(what=what, ends=ends):
                    self.running()
                    self.hub.at = {90: comes, **({200: self.ends} if ends else {})}
                    self.assertRegex(self.ask("--act"), f"^{answer if ends else 'wait'} 7: ")
                    self.assertFalse(self.hub.pull["merged"])
                    self.assertNotIn(f"PUT {PULL}/merge", self.hub.asked)

    def test_a_push_during_the_wait_is_looked_at_and_the_ci_it_cancelled_is_not_repaired(self):
        for may in (True, False):
            with self.subTest(may=may):
                self.running()
                self.hub.git = lambda argv, **_: subprocess.CompletedProcess(argv, 0, f"{B} {MAIN}\n", "")

                def push():
                    self.hub.push(B)
                    self.hub.runs_of[A] = [self.hub.check("gates", "cancelled"), self.hub.check("signed")]
                    self.hub.comments = passed(B if may else A)

                self.hub.at = {90: push, 300: self.ends}
                self.assertRegex(self.ask("--act"), f"^merged 7: commit {B}" if may else "^handed 7: the label is needs-")
                self.assertEqual(self.hub.pull["merged"], may)

    def test_ci_that_fails_during_the_wait_is_repaired(self):
        self.running()
        self.hub.at = {90: lambda: self.ends("failure")}
        self.assertRegex(self.ask("--act"), "^repair 7: ")
        self.assertEqual((self.reasons, self.looks(), sum(self.slept) < 180), (["- CI failed"], 2, True))

    def test_a_wait_without_an_answer_is_an_error(self):
        self.running()
        self.hub.at = {90: lambda: setattr(self.hub, "fails", "check-runs")}
        self.assertRegex(self.ask("--act"), "^error 7: GitHub did not say yes to GET .*check-runs")
        self.assertEqual(self.hub.changed(), [])

    def test_anything_else_unfinished_is_looked_at_every_twenty_seconds(self):
        for beside_ci in (False, True):
            for what in ("mergeable", "factory"):
                with self.subTest(what=what, beside_ci=beside_ci):
                    self.running()
                    if not beside_ci:
                        self.ends()
                    if what == "mergeable":
                        self.hub.pull["mergeable"] = None
                    else:
                        self.hub.runs[2] = self.hub.check("factory", "failure")
                    self.assertRegex(self.ask("--act"), "^wait 7: .*Run this again")
                    rounds = [pause for pause in self.slept if pause != 4]  # 4: `pull` asks for `mergeable` again.
                    self.assertEqual((rounds, self.looks(), self.hub.changed()), ([20] * 24, 24, []))


class Refusing(Asked):
    def test_labels(self):
        for other in ("needs-qa", "needs-review", "needs-fix", "needs-lundin", "hold"):
            self.hub.pull["labels"] = [{"name": "review-pass"}, {"name": other}]
            self.refused(f"another agent has it: {other}")
            self.assertRegex(self.ask("--act"), "^gone 7: ")
        self.hub.pull["labels"] = []
        self.refused("no review-pass label")
        for how in (["--act"], ["--to-fixer", "it broke"]):
            self.assertRegex(self.ask(*how), "^gone 7: ")
        self.assertEqual(self.hub.changed(), [])

    def test_one_that_is_closed_a_draft_or_not_to_main(self):
        for other in ({"state": "closed"}, {"draft": True}, {"base": {"ref": "release"}}):
            self.hub = GitHub()
            self.hub.pull |= other
            self.refused("not an open, ready pull request to main")
            self.assertRegex(self.ask("--act"), "^gone 7: ")
            self.assertEqual(self.hub.changed(), [])

    def test_a_strangers_fork(self):
        for repo in ({"full_name": "someone/weft"}, None):
            self.hub.pull["head"]["repo"] = repo
            for who in ("NONE", "CONTRIBUTOR", "FIRST_TIME_CONTRIBUTOR"):
                self.hub.pull["author_association"] = who
                self.refused("a stranger's code from a fork", "needs-lundin")
        self.hub.pull["author_association"] = "MEMBER"
        self.assertRegex(self.ask(), "^yes")

    def test_stop_all(self):
        self.hub.stops = [{"number": 1}]
        self.hub.comments = []
        self.assertRegex(self.ask("--act"), "^stopped 7: ")
        self.assertEqual(self.hub.changed(), [])

    def test_conflicts_and_red_ci_are_its_own_to_repair(self):
        red = [{"runs": [self.hub.check(name, how)]} for name in ("gates", "e2e") for how in ("failure", "cancelled")]
        red += [{"status": {"state": state, "total_count": 1}} for state in ("failure", "error")]
        for change in red:
            self.hub = GitHub()
            self.hub.runs += change.get("runs", [])
            self.hub.status = change.get("status", self.hub.status)
            self.assertRegex(self.ask("--act"), "^repair 7: ")
            self.assertEqual((self.reasons, self.hub.changed()), (["- CI failed"], []))
        self.hub = GitHub()
        self.hub.pull["mergeable"] = False
        self.assertRegex(self.ask("--act"), "^repair 7: ")
        self.assertEqual((self.reasons, self.hub.changed()), (["- conflicts with main"], []))

    def test_unfinished_ci_and_what_github_has_not_worked_out(self):
        self.hub.runs.append(self.hub.check("e2e", None, "queued"))
        self.refused("CI is not finished")
        for missing in (0, 1):
            self.hub = GitHub()
            self.hub.runs.pop(missing)
            self.refused("CI is not finished")
        self.hub = GitHub()
        self.hub.status = {"state": "pending", "total_count": 1}
        self.refused("CI is not finished")
        self.hub = GitHub()
        self.hub.pull["mergeable"] = None
        self.refused("not worked out whether it merges")
        self.hub = GitHub()
        self.hub.runs[2] = self.hub.check("factory", "failure")
        self.refused("factory check is not green")

    def test_a_red_check_past_the_first_hundred(self):
        self.hub.runs += [self.hub.check(f"e2e {n}") for n in range(120)] + [self.hub.check("last", "failure")]
        self.refused("CI failed")


class Verdicts(Asked):
    def test_a_missing_one_and_a_block(self):
        qa, review = passed(A)
        self.hub.comments = [review]
        self.refused("^- no TEST VERDICT that covers", "needs-qa")
        self.hub.comments = [qa]
        self.refused("^- no VERDICT that covers", "needs-review")
        self.hub.comments = [qa, review, said("VERDICT: BLOCK", A)]
        self.refused("^- VERDICT is BLOCK", "needs-fix")
        self.hub.comments = [qa, review, said("TEST VERDICT: BLOCK", A)]
        self.refused("^- TEST VERDICT is BLOCK", "needs-fix")

    def test_the_newest_counts_also_past_a_hundred_comments(self):
        self.hub.comments += [said("Hello", A)] * 120 + [said("VERDICT: BLOCK", A)]
        self.refused("^- VERDICT is BLOCK", "needs-fix")

    def test_only_the_factorys_own_agents_write_one(self):
        for other in ({"login": "someone"}, {"app": None}, {"app": "other"}):
            self.hub.comments = [said("TEST VERDICT: PASS", A), said("VERDICT: PASS", A, **other)]
            self.refused("^- no VERDICT that covers", "needs-review")
        self.hub.comments[1] = {"user": None, "body": None}
        self.refused("^- no VERDICT that covers", "needs-review")

    def test_something_left_open(self):
        for left, reason in (("- None.", None), ("- Is this the right price?", "left something open")):
            self.hub.comments = passed(A, "### Needs human check", left, "", "— Duet, Reviewer")
            if reason:
                self.refused(reason, "needs-fix")
            else:
                self.assertRegex(self.ask(), "^yes")

    def test_what_needs_the_reviewers_architecture_sound(self):
        changed = ["CLAUDE.md", "REVIEW.md", ".github/workflows/ci.yml", "xtask/src/scan.rs", "architecture.json",
                   "tools/ci-wait.sh", "tools/factory-check.sh", "tools/factory/claim.py", "bins/cli/src/auth.rs",
                   "crates/adapters/stripe/src/lib.rs"]  # fmt: skip
        added = ["tools/factory/new.py", ".github/workflows/new.yml", "xtask/src/factory_check_more.rs", "xtask/src/new.rs",
                 ".unslop/new.toml"]  # fmt: skip
        moved = {"filename": "old/claim.py", "previous_filename": "tools/factory/claim.py", "status": "renamed"}
        every = [(f, "modified") for f in changed] + [(f, "added") for f in added] + [(moved, "")]
        for file, status in every:
            with self.subTest(file=file):
                self.hub.changes("README.md", file, status=status)
                self.hub.comments = passed(A)
                self.refused("no line `Architecture: sound`", "needs-review")
                self.hub.comments = passed(A, "Architecture: sound")
                self.assertRegex(self.ask(), "^yes")
        self.hub.comments = passed(A)
        self.hub.changes("docs/auth.md", "crates/domain/src/session_tests.rs", status="added")
        self.assertRegex(self.ask(), "^yes")

    def test_a_missing_line_hands_it_on_also_while_the_factory_check_is_red_for_it(self):
        # It said "the factory check is not green yet" and waited, again and again (#636).
        for red in (True, False):
            with self.subTest(red=red):
                self.hub = GitHub()
                self.hub.changes("tools/lib/x.sh", "README.md")
                self.hub.runs[2] = self.hub.check("factory", "failure" if red else "success")
                self.assertRegex(self.ask("--act"), "^handed 7: the label is needs-review now")
                self.assertEqual((self.hub.labels(), self.slept), (["needs-review"], []))
                self.assertRegex(self.hub.comments[-1]["body"], r"no line `Architecture: sound`: tools/lib/x\.sh\n")

    def test_a_second_architecture_line_that_says_something_else_hands_it_on_too(self):
        # The check was red for it, and the merger, which found the one line it looked for, waited for the check (#636).
        self.hub.changes("tools/lib/x.sh")
        self.hub.runs[2] = self.hub.check("factory", "failure")
        self.hub.comments = passed(A, "Architecture: sound", "Architecture: unsound")
        self.assertRegex(self.ask("--act"), "^handed 7: the label is needs-review now")
        self.assertRegex(self.hub.comments[-1]["body"], "another `Architecture:` line")

    def test_a_migration_needs_qas_word_and_is_never_edited(self):
        for file in ("crates/adapters/postgres/migrations/0200_x.sql", "migrations/0200_x.sql"):
            with self.subTest(file=file):
                self.migration(file)
        self.hub.comments = passed(A)
        self.hub.changes("docs/old_migrations/x.sql")
        self.assertRegex(self.ask(), "^yes")

    def test_what_a_data_migration_is_is_said_in_one_place(self):
        # release.py had a narrower rule of its own (#636): `any("/migrations/" in path for file in files ...)`.
        scripts = [*FACTORY.glob("*.py"), *FACTORY.parent.glob("*.sh")]
        ours = [s.name for s in scripts if not s.name.endswith("_test.py") and "migrations/" in s.read_text("utf-8")]
        self.assertEqual(ours, ["merge.py"])

    def migration(self, file):
        self.hub.comments = passed(A)
        self.hub.changes(file, status="added")
        self.refused("a data migration that QA has not tested", "needs-qa")
        self.hub.comments[0] = said("TEST VERDICT: PASS", A, "Migration tested: yes, on a stack with data")
        self.assertRegex(self.ask(), "^yes")
        self.hub.changes({"filename": "x.sql", "previous_filename": file, "status": "renamed"})
        self.refused("edits or takes away a migration", "needs-fix")
        for status in ("modified", "removed"):
            self.hub.changes(file, status=status)
            self.refused("edits or takes away a migration", "needs-fix")

    def test_terraform_and_a_list_of_files_that_is_cut_short(self):
        self.hub.changes("deploy/terraform/main.tf")
        self.refused("touches deploy/terraform", "needs-fix")
        self.hub.changes("README.md")
        self.hub.pull["changed_files"] = 3001
        self.refused("3001 changed files and only 1 could be read", "needs-fix")
        self.assertRegex("\n".join(self.reasons), "could not all be read, .* no line `Architecture: sound`: 1 of 3001 were")


class Reverts(Asked):
    def setUp(self):
        super().setUp()
        self.hub.pull["head"]["ref"] = "claude/revert-6"
        self.hub.comments = []
        self.hub.commits |= {sha: {"commit": {"tree": {"sha": "1" * 40}}} for sha in (A, BEFORE)}

    def test_one_of_the_newest_merge_and_nothing_else_needs_no_verdicts(self):
        self.hub.changes(".github/workflows/ci.yml")
        self.assertRegex(self.ask("--act"), "^merged 7: ")

    def test_any_other_needs_them(self):
        self.hub.commits[A] = {"commit": {"tree": {"sha": "2" * 40}}}
        self.refused("no TEST VERDICT", "needs-qa")
        self.hub.commits[A] = self.hub.commits[BEFORE]
        self.hub.commits["main"]["parents"].pop()
        self.refused("no TEST VERDICT", "needs-qa")
        self.hub.commits["main"]["parents"].append({"sha": B})
        self.hub.pull["head"]["ref"] = "claude/undo-6"
        self.refused("no TEST VERDICT", "needs-qa")

    def test_one_that_takes_a_migration_away_is_refused(self):
        self.hub.changes("crates/adapters/postgres/migrations/0200_x.sql", status="removed")
        self.refused("edits or takes away a migration", "needs-fix")


class HandingOn(Asked):
    def test_the_next_label_goes_on_last_and_the_comment_says_why(self):
        self.hub.comments = []
        self.assertRegex(self.ask("--act"), "^handed 7: the label is needs-qa now.*Stop")
        self.assertEqual(self.hub.labels(), ["needs-qa"])
        steps = [f"POST {ITEM}/comments", f"DELETE {ITEM}/labels/review-pass", f"POST {ITEM}/labels"]
        self.assertEqual(self.hub.changed(), steps)
        self.assertRegex(self.hub.comments[0]["body"], rf"Not merged. Commit `{A}`\n\n- no TEST VERDICT[^`]*Next: `needs-qa`")

    def test_to_the_fixer(self):
        self.assertRegex(self.ask("--to-fixer", "it cannot be repaired"), "^handed 7: the label is needs-fix now")
        self.assertEqual(self.hub.labels(), ["needs-fix"])
        self.assertIn("- it cannot be repaired", self.hub.comments[-1]["body"])

    def test_one_that_somebody_took_on_meanwhile_gets_no_second_label(self):
        self.hub.comments = []
        self.hub.before = {"DELETE": lambda: self.hub.pull.update(labels=[{"name": "needs-fix"}])}
        self.assertRegex(self.ask("--act"), "^gone 7: ")
        self.assertEqual(self.hub.labels(), ["needs-fix"])

    def test_a_label_that_could_not_be_moved_is_named(self):
        for fails, told in (("DELETE", "review-pass may be off"), ("POST .*/labels", "needs-qa is still to be added")):
            self.hub = GitHub()
            self.hub.comments, self.hub.fails = [], fails
            self.assertRegex(self.ask("--act"), f"^error 7: .*{told}")


class WithoutAnAnswer(Asked):
    def test_any_call_that_is_not_answered_is_an_error_and_merges_nothing(self):
        self.hub.pull["head"]["ref"] = "claude/revert-6"
        self.hub.commits |= {A: {"commit": {"tree": {"sha": "2" * 40}}}, BEFORE: {"commit": {"tree": {"sha": "3" * 40}}}}
        self.assertRegex(self.ask(), "^yes")
        looked = sorted({call.partition("?")[0] for call in self.hub.asked})
        self.assertEqual(len(looked), 11)
        for call in [*looked, "check_name=factory"]:
            with self.subTest(call=call):
                self.hub.asked, self.hub.fails = [], re.escape(call) + r"($|[?&])"
                self.assertRegex(self.ask("--act"), "^error 7: GitHub did not say yes to GET .*run this again")
                self.assertEqual(self.hub.changed(), [])

    def test_an_answer_that_is_cut_off_or_has_another_form(self):
        ok = "HTTP/2.0 200 OK\r\n\r\n"
        for printed, code in [("", 0), ("{}", 0), (ok + '{"state": "op', 0), (ok + "{}", 1), (ok + "[]", 0), (ok + "{}", 0)]:
            ran = subprocess.CompletedProcess([], code, printed, "")
            with self.subTest(printed=printed), mock.patch.object(merge.subprocess, "run", return_value=ran):
                self.assertRegex(self.ask("--act"), "^error 7: ")

    def test_checks_that_are_counted_and_not_shown(self):
        whole = self.hub.answer
        short = lambda *asked: (200, {"total_count": 9, "check_runs": []}) if "check-runs" in asked[1] else whole(*asked)
        with mock.patch.object(self.hub, "answer", short):
            self.assertRegex(self.ask("--act"), "^error 7: GitHub gave 0 of 9 rows")

    def test_no_gh_one_that_hangs_and_no_account(self):
        for raised in (FileNotFoundError("gh"), subprocess.TimeoutExpired("gh", 60)):
            with mock.patch.object(merge.subprocess, "run", side_effect=raised):
                self.assertRegex(self.ask("--act"), "^error 7: GitHub did not say yes")
        merge.os.environ["FACTORY_ACCOUNT"] = " "
        self.assertRegex(self.ask("--act"), "^error 7: FACTORY_ACCOUNT is not set")


class Help(unittest.TestCase):
    def test_it_names_every_answer(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out), self.assertRaises(SystemExit):
            merge.main(["--help"])
        for answer in (*merge.NEXT, "error", "FACTORY_ACCOUNT"):
            self.assertRegex(out.getvalue(), rf"\b{answer}\b")


if __name__ == "__main__":
    unittest.main()
