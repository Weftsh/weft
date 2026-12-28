"""What release.py answers, over small git repositories and a made-up GitHub in place of the `gh` program. No network.

It runs from a copy of tools/ in a folder of its own, as an agent runs it. The runs are as GitHub answered on
24 December 2026 (51559082993 and 51559212613), with the commits of the repository made here."""

import atexit
import contextlib
import io
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock

sys.dont_write_bytecode = True
TOOLS = pathlib.Path(__file__).resolve().parent.parent
COPY = tempfile.TemporaryDirectory(prefix="a copy of tools ")
# Not when this file's tests are over: other files' tests use it too, and may come after them in the same process.
atexit.register(COPY.cleanup)
pathlib.Path(COPY.name, "walk").mkdir()
for part in ("factory", "lib", "release-notes.sh", "walk/walked.sh"):
    (shutil.copytree if (TOOLS / part).is_dir() else shutil.copy)(TOOLS / part, pathlib.Path(COPY.name, part))
sys.path.insert(0, f"{COPY.name}/factory")
import claim
import release

# Else a test file loaded after this one would come from the copy.
sys.path.remove(f"{COPY.name}/factory")
from claim_test import REPO, ago

RUN = subprocess.run
ME = {f"GIT_{who}_{what}": "x@example.com" for who in ("AUTHOR", "COMMITTER") for what in ("NAME", "EMAIL")}
# Of the caller's environment only what is named here: a hook that runs this has GIT_DIR set, for another repository, and
# under LANG=sv_SE.UTF-8 git says in Swedish why it refuses a tag.
ENV = {name: os.environ[name] for name in ("PATH", "HOME", "TMPDIR") if name in os.environ}
ENV |= ME | {"LC_ALL": "C", "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_SYSTEM": os.devnull}
SECTION = "# Changelog\n\n## Unreleased\n\n## 0.1.15 (2026-12-23)\n\n- That.\n"
# What main-runs.sh asks: `gh api <path> --jq .workflow_runs`, answered as GitHub filters it.
GH = """#!/bin/sh
[ ! -e "$CI_RUNS.down" ] || { echo "gh: no answer" >&2; exit 1; }
of() { rest=${path#*[?\\&]"$1"=}; rest=${rest%%\\&*}; }
path=$2
of event; event=$rest; of created; since=${rest#%3E%3D}; of page
exec jq -c --arg event "$event" --arg since "$since" --argjson page "$rest" \\
  'map(select(.event == $event and .conclusion == "success" and .created_at >= $since)) | .[($page - 1) * 100:$page * 100]' "$CI_RUNS"
"""


def run_of(name, minutes=5, conclusion="success", **more):
    about = {"display_title": name, "head_branch": "main", "head_sha": "f" * 40, "event": "workflow_dispatch"}
    status = "completed" if conclusion else "in_progress"
    return {**about, "status": status, "conclusion": conclusion, "created_at": ago(minutes), "html_url": "https://x", **more}


class Hub:
    """What GitHub has: lists by path. `fails` is what it does not answer."""

    def __init__(self):
        out = lambda tag, minutes, **more: {"tag_name": tag, "draft": False, "published_at": ago(minutes), **more}
        self.lists = {
            f"repos/{REPO}/releases": [
                out("warm-dependencies", 5),
                out("v0.2.0", 6, draft=True),
                out("v0.1.15", 600),
                out("v0.1.9", 9000),
            ],
            f"repos/{REPO}/branches": [{"name": name} for name in ("main", "release/v0.1.9", "release/v0.1.15", "release/vx")],
            f"repos/{REPO}/issues": [],
            "repos/x/board/issues": [],
            **{f"repos/{REPO}/actions/workflows/{name}.yml/runs": [] for name in ("release", "deploy", "heavy")},
        }
        self.fails = None

    def runs(self, name):
        return self.lists[f"repos/{REPO}/actions/workflows/{name}.yml/runs"]

    def issue(self, number, *labels, repo=REPO, minutes=60, **more):
        names = [{"name": name} for name in labels]
        self.lists[f"repos/{repo}/issues"].append({"number": number, "labels": names, "created_at": ago(minutes), **more})

    def ran(self, name, run, **jobs):
        run["id"] = 1000 + len(self.lists)
        self.runs(name).insert(0, run)
        self.lists[f"repos/{REPO}/actions/runs/{run['id']}/jobs"] = [{"name": n, "conclusion": c} for n, c in jobs.items()]

    def deployed(self, commit, deploy="success", **more):
        self.ran("deploy", run_of(f"Deploy {commit}", event="workflow_run", **more), find="success", deploy=deploy)

    def run(self, argv, **_):
        assert argv[:5] == ["gh", "api", "-i", "-X", "GET"], argv
        path, _, query = argv[5].partition("?")
        if self.fails and re.search(self.fails, path):
            return subprocess.CompletedProcess(argv, 1, "", "error connecting to api.github.com")
        asked = dict(part.split("=") for part in query.split("&"))
        rows = self.lists[path]
        if "labels" in asked:
            rows = [i for i in rows if set(asked["labels"].split(",")) <= claim.names(i)]
        rows = [r for r in rows if r.get("created_at", "~") >= asked.get("created", "").replace("%3E%3D", "")]
        rows = [r for r in rows if all(r[key] == asked[key] for key in ("status", "event") if key in asked)]
        page = int(asked["page"]) - 1
        rows = rows[page * 100 : page * 100 + 100]
        key = "jobs" if path.endswith("/jobs") else "workflow_runs" if path.endswith("/runs") else None
        body = json.dumps({"total_count": 0, key: rows} if key else rows)
        return subprocess.CompletedProcess(argv, 0, f"HTTP/2.0 200 OK\r\n\r\n{body}", "")


class Due(unittest.TestCase):
    """v0.1.15 was released from a branch of its own, and #10 to #12 came after what it holds."""

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.addCleanup(os.chdir, os.getcwd())
        top = pathlib.Path(folder.name)
        self.there, self.here, self.ci, self.hub = top / "github", top / "here", top / "ci.json", Hub()
        self.minutes = 100
        (top / "bin").mkdir()
        (top / "bin/gh").write_text(GH)
        (top / "bin/gh").chmod(0o755)
        # Made once: each test gets a copy.
        kept = pathlib.Path(COPY.name, "github")
        if not kept.exists():
            self.there.mkdir()
            self.git("init", "-q", "-b", "main", "--template=")
            old = self.commit("Begin", SECTION.replace("0.1.15", "0.1.14"))
            self.git("checkout", "-q", "-b", "release/v0.1.15")
            self.commit("Release", SECTION)
            self.git("tag", "v0.1.15")
            self.git("checkout", "-q", "main")
            Due.old, Due.first = old, self.merge(10, "Work\n\nChangelog: An app wakes sooner.")
            self.there.rename(kept)
        shutil.copytree(kept, self.there)
        self.minutes = 80
        env = {**ENV, "PATH": f"{top}/bin:{ENV['PATH']}", "CI_RUNS": str(self.ci)}
        for patch in (mock.patch.object(claim.subprocess, "run", self.hub.run), mock.patch.dict(os.environ, env, clear=True)):
            patch.start()
            self.addCleanup(patch.stop)

    def git(self, *args, at=None):
        self.minutes -= 1
        when = {"GIT_COMMITTER_DATE": ago(self.minutes), "GIT_AUTHOR_DATE": ago(self.minutes)}
        ran = RUN(["git", *args], cwd=at or self.there, env={**ENV, **when}, capture_output=True, text=True, check=False)
        self.assertEqual(ran.returncode, 0, ran.stderr)
        return ran.stdout.strip()

    def commit(self, message, changelog=None):
        if changelog:
            (self.there / "CHANGELOG.md").write_text(changelog)
            self.git("add", "-A")
        self.git("commit", "-q", "--allow-empty", "-m", message)
        return self.git("rev-parse", "HEAD")

    def merge(self, number, message=None, branch="change"):
        if message:
            self.git("checkout", "-q", "-B", branch)
            self.commit(message)
            self.git("checkout", "-q", "main")
        self.git("merge", "-q", "--no-ff", branch, "-m", f"Merge pull request #{number} from x/{branch}\n\nTitle of {number}")
        return self.git("rev-parse", "HEAD")

    def as_main_is(self):
        """The release is merged back, more came after it, and all of it passed CI and is live."""
        self.merge(11, branch="release/v0.1.15")
        self.last = self.merge(12, "Work nobody notices")
        for commit in (self.old, self.first, self.last):
            self.hub.deployed(commit)

    def ran(self, code, *more, clone=(), red=()):
        """What `due` says, in a clone, when CI passed on all of main but `red`."""
        self.cloned(clone, red)
        return self.again(code, *more)

    def cloned(self, clone=(), red=()):
        shutil.rmtree(self.here, ignore_errors=True)
        self.git("clone", "-q", "--no-tags", *clone, f"file://{self.there}", str(self.here))
        commits = [c for c in self.git("rev-list", "main").split() if c not in red]
        self.ci.write_text(json.dumps([{**run_of("CI", event="push", head_sha=c), "id": n} for n, c in enumerate(commits)]))

    def again(self, code, *more):
        before, out = self.checkout(), io.StringIO()
        os.chdir(self.here)
        with contextlib.redirect_stdout(out):
            self.assertEqual(release.main([REPO, "due", *more]), code, out.getvalue())
        self.assertEqual(self.checkout(), before)
        return out.getvalue()

    def checkout(self):
        """Its commit, its branch, and every file that is new or differs in the index or beside it."""
        return self.git("status", "--porcelain=v2", "--branch", at=self.here)


class ARelease(Due):
    def test_is_due_from_the_newest_commit_that_is_live_with_nothing_under_unreleased(self):
        self.as_main_is()
        said = self.ran(0)
        self.assertIn("last     v0.1.15, published 10 hours ago\n", said)
        self.assertIn(f"commit   {self.last}\n", said)
        self.assertIn("1 pull requests have a note, 2 have none, 0 notes in no pull request", said)
        self.assertRegex(said.splitlines()[-1], f"^A release is due, from {self.last}: ")
        printed = re.search(r"sh .* list .*", said)[0]
        self.assertIn("An app wakes sooner.", RUN(printed, shell=True, capture_output=True, text=True, check=True).stdout)

    def test_the_commit_is_the_one_a_deploy_names_and_not_its_head(self):
        self.as_main_is()
        self.hub.runs("deploy").clear()
        self.hub.deployed(self.first, head_sha=self.last)
        # This one's name holds no commit, so nobody can say what it put there.
        self.hub.ran("deploy", run_of("Deploy", head_sha=self.last), deploy="success")
        self.assertIn(f"commit   {self.first}\n", self.ran(1), "its changelog has no section of the release")

    def test_a_commit_that_ci_did_not_pass_or_that_no_deploy_put_live_is_passed_over(self):
        self.as_main_is()
        newer = self.merge(13, "Work\n\nChangelog: More.")
        self.hub.deployed(self.git("rev-parse", "main^2"))
        self.assertIn(f"commit   {self.last}\n", self.ran(0), "no deploy but of a commit that is not on main's own line")
        self.hub.deployed(newer, deploy="skipped")
        self.hub.deployed(newer, deploy="skipped", conclusion="skipped")
        self.hub.deployed(newer, deploy="failure", conclusion="failure")
        self.assertIn(f"commit   {self.last}\n", self.again(0), "no deploy that did anything")
        self.hub.deployed(newer)
        self.assertIn(f"commit   {newer}\n", self.again(0))
        self.assertIn(f"commit   {self.last}\n", self.ran(0, red=[newer]), "CI did not pass")

    def test_what_is_on_a_later_page_counts(self):
        self.as_main_is()
        for _ in range(120):
            self.hub.runs("deploy").insert(0, {**run_of("Deploy " + "0" * 40, conclusion="skipped"), "id": 1})
        self.assertIn(f"commit   {self.last}\n", self.ran(0))
        self.ci.write_text(json.dumps([{**run_of("CI", event="push"), "id": 1}] * 120 + json.loads(self.ci.read_text())))
        self.assertIn(f"commit   {self.last}\n", self.again(0))

    def test_a_note_in_no_pull_request_is_enough(self):
        self.as_main_is()
        self.git("checkout", "-q", "-B", "main", self.old)
        self.merge(11, branch="release/v0.1.15")
        self.hub.deployed(self.commit("By hand\n\nChangelog: A page loads sooner."))
        self.assertIn("0 pull requests have a note, 1 have none, 1 notes in no pull request", self.ran(0))

    def test_what_is_to_be_judged_is_listed_and_changes_nothing(self):
        self.as_main_is()
        self.hub.issue(5, "bug", "urgent")
        self.hub.issue(4, "bug", "urgent", minutes=700)
        self.hub.issue(3, "bug")
        self.hub.ran("heavy", run_of("Heavy suites: walk", conclusion="failure"), walk="failure", load="success")
        self.hub.ran("heavy", run_of("Heavy suites", conclusion="failure", head_branch="change"), zap="failure")
        self.hub.ran("heavy", run_of("Heavy suites", conclusion=None), fuzz="failure")
        said = self.ran(0)
        self.assertIn("urgent since then: #5\n", said)
        self.assertIn("Heavy suites on main: walk (Heavy suites: walk, failure, ", said)

    def test_the_mutants_run_of_their_own_hides_no_suite_of_the_night(self):
        """On Sunday nightly.yml starts them second, and they end hours after the rest (decision 1481)."""
        self.as_main_is()
        night = "jobs that failed in the newest Heavy suites on main"
        mutants = "jobs that failed in the newest Heavy suites on main that tried the mutants"
        self.hub.ran("heavy", run_of("Heavy suites: all", conclusion="failure"), **{"mutants (7)": "failure", "vms": "failure"})
        said = self.ran(0)
        self.assertIn(f"{night}: mutants (7), vms (Heavy suites: all, failure, ", said)
        self.assertNotIn(mutants, said)
        self.hub.ran("heavy", run_of("Heavy suites: fuzz chaos zap", conclusion="failure"), chaos="failure", zap="failure")
        said = self.ran(0)
        self.assertIn(f"{night}: chaos, zap (Heavy suites: fuzz chaos zap, failure, ", said)
        self.assertIn(f"{mutants}: mutants (7) (Heavy suites: all, failure, ", said)
        self.hub.ran("heavy", run_of("Heavy suites: mutants"), **{"mutation-score": "success"})
        said = self.ran(0)
        self.assertIn(f"{night}: chaos, zap (Heavy suites: fuzz chaos zap, failure, ", said)
        self.assertIn(f"{mutants}: none (Heavy suites: mutants, success, ", said)


class Against(Due):
    def test_each_thing_is_named(self):
        self.as_main_is()
        self.ran(0)
        going = lambda status: lambda: self.hub.ran("release", run_of("Release 0.1.16", conclusion=None, status=status))
        for named, there in {
            f"{REPO}#8 is open and has the label stop-all": lambda: self.hub.issue(8, "stop-all"),
            "x/board#9 is open and has the label stop-all": lambda: self.hub.issue(9, "stop-all", repo="x/board"),
            r"the Release run \d+ is not over \(in_progress\)": going("in_progress"),
            r"the Release run \d+ is not over \(waiting\)": going("waiting"),
            "the branch release/v0.1.16 is there": lambda: self.hub.lists[f"repos/{REPO}/branches"].append({"name": "release/v0.1.16"}),
        }.items():
            with self.subTest(named=named):
                kept = {path: list(rows) for path, rows in self.hub.lists.items()}
                there()
                said = self.again(1, "--also-stopped-by", "x/board")
                self.assertRegex(said, f"(?m)^against  {named}")
                self.assertRegex(said.splitlines()[-1], "^No release now: ")
                self.hub.lists = kept

    def test_the_last_releases_section_is_missing(self):
        self.hub.deployed(self.first)
        self.assertIn(f"against  at {self.first[:10]}, v0.1.15 is released and CHANGELOG.md has no section for it", self.ran(1))

    def test_two_at_once_are_both_named_and_so_is_what_it_cannot_say(self):
        self.as_main_is()
        self.hub.issue(8, "stop-all")
        self.hub.ran("release", run_of("Release 0.1.16", conclusion=None))
        self.hub.fails = "branches"
        said = self.ran(1)
        self.assertEqual((said.count("\nagainst "), said.count("\nunknown ")), (2, 1), said)

    def test_stop_all_is_said_with_no_commit_to_judge(self):
        self.hub.issue(8, "stop-all")
        said = self.ran(1)
        self.assertIn(f"against  {REPO}#8", said)
        self.assertNotIn("commit ", said)

    def test_a_rehearsal_and_a_release_that_is_over_are_nothing_against_it(self):
        self.as_main_is()
        self.hub.ran("release", run_of("Rehearse 0.1.16", conclusion=None))
        self.hub.ran("release", run_of("Release 0.1.15", conclusion="failure"))
        self.ran(0)


class NothingYet(Due):
    def test_no_commit_is_newer_and_live(self):
        self.hub.deployed(self.old)
        self.assertRegex(self.ran(2).splitlines()[-1], "^Nothing to release yet: no commit on main since v0.1.15 ")
        self.git("checkout", "-q", "-B", "main", self.old)
        self.assertRegex(self.ran(2).splitlines()[-1], "^Nothing to release yet: no commit ")

    def test_no_pull_request_since_has_a_note(self):
        self.git("checkout", "-q", "-B", "main", self.old)
        self.as_main_is()
        said = self.ran(2)
        self.assertIn("0 pull requests have a note, 2 have none", said)
        self.assertRegex(said.splitlines()[-1], "^Nothing to release yet: nothing merged since v0.1.15 has a note")


class ItCannotSay(Due):
    def cannot(self, said):
        self.assertIn("\nunknown ", "\n" + said)
        self.assertRegex(said.splitlines()[-1], "^Whether a release is due cannot be said: ")
        self.assertNotRegex(said, r"(?m)^unknown .*:\s*$", "it says why")

    def test_the_clone_is_too_shallow(self):
        self.as_main_is()
        # The one commit such a clone has is live, or is not, and then the one before it, which is, cannot be seen.
        for _ in range(2):
            said = self.ran(1, clone=["--depth", "1"])
            self.cannot(said)
            self.assertIn("git fetch --unshallow origin", said)
            self.merge(13, "Work")

    def test_github_or_git_does_not_answer(self):
        self.as_main_is()
        self.ran(0)
        for path in ("releases", "branches", "issues", "release.yml", "deploy.yml", "heavy.yml", "jobs", "."):
            with self.subTest(path=path):
                self.hub.fails = path
                self.cannot(self.again(1))
        self.hub.fails = None
        down = pathlib.Path(f"{self.ci}.down")
        down.touch()
        self.cannot(self.again(1))
        down.unlink()
        self.git("tag", "-f", "v0.1.15", "HEAD", at=self.here)
        said = self.again(1)
        self.cannot(said)
        self.assertRegex(said, r"(?m)^unknown  git fetch ended with 1: .* v0\.1\.15 .*would clobber existing tag")
        self.git("remote", "set-url", "origin", "/nowhere", at=self.here)
        self.cannot(self.again(1))

    def test_no_version_is_out_yet(self):
        self.as_main_is()
        del self.hub.lists[f"repos/{REPO}/releases"][1:]
        self.cannot(self.ran(1))


class EveryCommand(unittest.TestCase):
    def test_a_program_that_hangs_is_ended_with_what_it_started(self):
        began = time.monotonic()
        with mock.patch.object(release, "MINUTE", 0.2), self.assertRaisesRegex(claim.Failed, "within a minute"):
            release.ask("sh", "-c", "sleep 30 & wait")
        self.assertLess(time.monotonic() - began, 20)

    def test_one_that_is_written_wrong_is_1_and_help_says_what_the_answers_mean(self):
        for args, code in (([], 1), ([REPO], 1), ([REPO, "do"], 1), ([REPO, "due", "--apply"], 1), (["--help"], 0)):
            out = io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(out), self.assertRaises(SystemExit) as ended:
                release.main(args)
            self.assertEqual(ended.exception.code, code, args)
        self.assertRegex(out.getvalue(), r"(?s)0  done\..*1  failed or refused\..*2  not finished")


if __name__ == "__main__":
    unittest.main()
