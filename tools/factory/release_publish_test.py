"""What `release.py suites` and `publish` answer and start, over the made-up GitHub of release_test.py. No network.

The jobs are those of the runs 51585450333, 51585454373 and 51589548685, of 24 December 2026."""

import contextlib
import io
import json
import os
import re
import subprocess
import sys
import unittest
from unittest import mock

sys.dont_write_bytecode = True
from release_contents_test import Contents, WithPulls
from release_test import SECTION, TOOLS, release, run_of
from claim_test import REPO

WORKFLOW = "jobs:\n  check:\n    steps:\n      - env:\n          WAITS_ON: conformance-judge upgrade load\n"
SUITES = {"conformance (1)": "success", "conformance-judge": "success", "upgrade": "success", "load": "success"}
REHEARSAL = {"sign": "success", "rehearsal": "success", "publish": "skipped"}
RELEASED = {"publish": "success", "publish-macos": "success", "npm": "success"}
MAINS = "3" * 40
# What the first job of the Release workflow names under tools/ and `publish` does not ask, and why not.
NOT_ASKED = {
    "tools/release-notes.sh": "`changelog.sh check` runs it for the version's section, and refuses when there is none",
    "tools/walk/walked.sh": "`release-walk.sh` asks it whether somebody walked the commit; the note it writes refuses nothing",
    "tools/walk/recorded/walked": "no script: the walk somebody committed, which walked.sh reads",
}
MAC = "weft-cli-0.1.16-aarch64-apple-darwin.tar.gz"


class Starts(WithPulls):
    """GitHub that starts workflows too, and keeps what it was asked to start."""

    def __init__(self):
        super().__init__()
        self.started, self.refuses, self.lists_new = [], None, True

    def ran(self, name, run, jobs):
        super().ran(name, run)
        run["html_url"] = f"https://runs/{run['id']}"
        rows = [{"name": job, "conclusion": how, "status": "completed" if how else "queued"} for job, how in jobs.items()]
        self.lists[f"repos/{REPO}/actions/runs/{run['id']}/jobs"] = rows
        return run

    def answer(self, argv, status, body=None, why=""):
        out = f"HTTP/2.0 {status} X\r\n\r\n{'' if body is None else json.dumps(body)}"
        return subprocess.CompletedProcess(argv, int(status >= 400), out, why)

    def run(self, argv, **how):
        if argv[0] == "gh" and "/git/ref/tags/" in argv[5] and not (self.fails and re.search(self.fails, argv[5])):
            tagged = argv[5].rpartition("/")[2] in self.tags
            return self.answer(argv, 200, {}) if tagged else self.answer(argv, 404, {}, "gh: Not Found (HTTP 404)")
        if argv[0] != "gh" or argv[4] != "POST":
            return super().run(argv, **how)
        if self.refuses:
            return self.answer(argv, 422, {}, f"gh: {self.refuses} (HTTP 422)")
        workflow = argv[5].removeprefix(f"repos/{REPO}/actions/workflows/").removesuffix("/dispatches")
        fields = dict(field.split("=", 1) for field in argv[7::2])
        self.started.append((workflow, fields))
        if self.lists_new:
            given = lambda name: fields.get(f"inputs[{name}]")
            what = f"{'Rehearse' if given('rehearse') else 'Release'} {given('version')} at {given('commit')}"
            name = what if workflow == "release.yml" else f"Heavy suites: {given('suites')}"
            head = MAINS if fields["ref"] == "main" else self.tip
            self.ran(workflow[:-4], run_of(name, conclusion=None, status="queued", head_sha=head), {})
        return self.answer(argv, 204)


class Commands(Contents):
    """release/v0.1.16 is there, and nothing in it is left to read."""

    def setUp(self):
        with mock.patch("release_contents_test.WithPulls", Starts):
            super().setUp()
        self.hub.tags = {"v0.1.15"}
        sleep = mock.patch.object(release.time, "sleep")
        sleep.start()
        self.addCleanup(sleep.stop)
        self.branch(WORKFLOW)

    def branch(self, workflow):
        """The release's branch moves on: its newest commit is another."""
        self.git("checkout", "-q", "main")
        at = self.there / ".github/workflows/release.yml"
        at.parent.mkdir(parents=True, exist_ok=True)
        at.write_text(workflow)
        self.git("add", "-A")
        head = self.commit("Work")
        self.hub.pull(20 + len(self.hub.pulls), head, head)
        self.hub.passed(self.hub.pulls[0]["number"], head)
        self.tip = self.hub.tip = self.section()

    def command(self, code, command, *more):
        self.clone()
        os.chdir(self.here)
        config = self.here / ".git/config"
        before, out = (self.checkout(), config.read_bytes()), io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(release.main([REPO, command, "0.1.16", *more]), code, out.getvalue())
        self.assertEqual((self.checkout(), config.read_bytes()), before)
        return out.getvalue()

    def on_the_branch(self, path, text):
        """Somebody commits this file on the release's branch, and all it waits on passed on that commit."""
        self.git("checkout", "-q", "release/v0.1.16")
        at = self.there / path
        at.parent.mkdir(parents=True, exist_ok=True)
        at.write_text(text)
        self.git("add", "-A")
        self.tip = self.hub.tip = self.commit(f"Change {path}")
        self.all_passed()

    @contextlib.contextmanager
    def cannot_tell(self, shell, name):
        """This script of the copy of tools/ ends in 2, whatever it is asked."""
        at = release.LIB / name
        real = at.read_bytes()
        at.write_text("echo '::error::cannot tell'; exit 2")
        try:
            yield f"It could not go on: {shell} {name} ended with 2: ::error::cannot tell"
        finally:
            at.write_bytes(real)

    def heavy(self, suites="conformance upgrade load", jobs=SUITES, conclusion="success", **more):
        about = {"head_sha": self.tip, "conclusion": conclusion, **more}
        return self.hub.ran("heavy", run_of(f"Heavy suites: {suites}", **about), jobs)

    def release(self, name="Rehearse 0.1.16", jobs=REHEARSAL, conclusion="success", **more):
        """A run of the Release workflow for the release's commit: to GitHub it is one of main's newest."""
        about = {"head_sha": MAINS, "conclusion": conclusion, **more}
        return self.hub.ran("release", run_of(f"{name} at {self.tip}", **about), jobs)

    def all_passed(self):
        self.heavy()
        self.release()

    def out(self, *assets):
        about = {"tag_name": "v0.1.16", "draft": False, "published_at": "2026-12-24", "assets": [{"name": a} for a in assets]}
        self.hub.lists[f"repos/{REPO}/releases"].insert(0, about)
        self.hub.tags.add("v0.1.16")

    def starts(self, *wanted):
        """This was started since the last time it was asked, and nothing else."""
        ours = lambda file: {"commit": self.tip} if file == "release.yml" else {}
        ref = lambda file: {"ref": "main" if file == "release.yml" else "release/v0.1.16"}
        inputs = lambda given: {f"inputs[{key}]": value for key, value in given.items()}
        named = [(file, {**ref(file), **inputs({**ours(file), **given})}) for file, given in wanted]
        self.assertEqual(self.hub.started, named)
        self.hub.started = []


HEAVY = lambda suites: ("heavy.yml", {"suites": suites})
REHEARSE = ("release.yml", {"version": "0.1.16", "rehearse": "true"})
PUBLISH = ("release.yml", {"version": "0.1.16"})


class Suites(Commands):
    def test_nothing_ran_yet_both_are_started_once_and_only_with_apply(self):
        said = self.command(2, "suites")
        self.assertIn("would    start Heavy suites: conformance upgrade load on release/v0.1.16\n", said)
        self.assertIn(f"would    start Rehearse 0.1.16 at {self.tip} on main\n", said)
        self.starts()
        self.assertRegex(self.command(2, "suites", "--apply"), r"(?m)^started  Rehearse 0\.1\.16 at \w{40}: https://runs/\d+$")
        self.starts(HEAVY("conformance upgrade load"), REHEARSE)
        self.assertRegex(self.command(2, "suites", "--apply"), r"(?m)^waiting  load: https://runs/\d+$")
        self.starts()

    def test_all_passed_also_in_two_runs_and_in_one_whose_other_job_failed(self):
        self.heavy("conformance", {"conformance-judge": "success", "load": "skipped"})
        self.heavy("all", {"upgrade": "success", "load": "success", "zap": "failure"}, "failure")
        self.release()
        said = self.command(0, "suites", "--apply")
        self.assertEqual(said.count("\npassed   "), 4, said)
        self.starts()

    def test_only_what_is_missing_on_this_commit_and_for_this_version_is_started(self):
        self.all_passed()
        self.branch(WORKFLOW + "# more\n")
        self.heavy("load", {"load": "success", "upgrade": "skipped"})
        self.release("Rehearse 0.0.0-rehearsal")
        self.release("Rehearse 0.1.17")
        self.command(2, "suites", "--apply")
        self.starts(HEAVY("conformance upgrade"), REHEARSE)

    def test_what_runs_or_waits_is_not_started_again_even_after_one_that_failed(self):
        self.heavy(jobs={"load": "failure"}, conclusion="failure")
        self.heavy("conformance load", {"conformance (1)": None}, None)
        self.heavy("upgrade", {}, None, status="queued")
        self.release(jobs={}, conclusion=None, status="pending")
        said = self.command(2, "suites", "--apply", "--again")
        for line in ("running  conformance: ", "waiting  upgrade: ", "running  load: ", "waiting  rehearsal: "):
            self.assertIn(f"\n{line}https://runs/", said)
        self.starts()

    def test_what_failed_was_skipped_or_was_cancelled_is_named_and_started_only_with_again(self):
        jobs = {"conformance (1)": "failure", "conformance-judge": "failure", "upgrade": "skipped", "load": "cancelled"}
        self.heavy(jobs=jobs, conclusion="failure")
        self.release(jobs={"build-macos": "cancelled", "rehearsal": "success"}, conclusion="cancelled")
        said = self.command(1, "suites", "--apply")
        self.assertRegex(said, r"(?m)^failed   conformance: https://runs/\d+ \(conformance \(1\), conformance-judge\)$")
        self.assertRegex(said, r"(?m)^failed   load: https://runs/\d+ \(load\)$")
        self.assertRegex(said, r"(?m)^failed   rehearsal: https://runs/\d+ \(build-macos\)$")
        self.starts()
        self.command(1, "suites", "--again")
        self.starts()
        self.command(2, "suites", "--again", "--apply")
        self.starts(HEAVY("conformance upgrade load"), REHEARSE)

    def test_the_list_is_the_one_on_main_where_the_workflow_runs_and_without_it_nothing_is_started(self):
        at, text = self.there / ".github/workflows/release.yml", WORKFLOW.replace("upgrade load", "chaos")
        self.git("checkout", "-q", "main")
        at.write_text(text)
        self.git("commit", "-qam", "Main moves on")
        self.command(2, "suites", "--apply")
        self.starts(HEAVY("conformance chaos"), REHEARSE)
        for lacks in ("jobs:\n", WORKFLOW + WORKFLOW, WORKFLOW.replace("conformance-judge upgrade load", "${{ x }}")):
            self.branch(lacks)
            self.assertIn("WAITS_ON", self.command(1, "suites", "--apply"))
        self.starts()

    def test_no_answer_is_no_pass_and_one_that_is_not_listed_yet_was_still_started(self):
        self.all_passed()
        for path in ("heavy.yml", "release.yml", "/jobs"):
            self.hub.fails = path
            self.assertIn("It could not go on: GitHub did not answer", self.command(1, "suites", "--apply"))
        self.starts()
        self.hub.fails, self.hub.lists_new = None, False
        self.hub.runs("heavy").clear()
        said = self.command(2, "suites", "--apply")
        self.assertIn(f"https://github.com/{REPO}/actions/workflows/heavy.yml", said)


    def test_a_commit_the_release_workflow_refuses_is_given_nothing_to_run(self):
        for path in ("fix.rs", "tools/walk/recorded/walked"):
            self.on_the_branch(path, "x")
            self.hub.runs("heavy").clear()
            self.hub.runs("release").clear()
            for more in ([], ["--again"]):
                said = self.command(1, "suites", "--apply", *more)
                self.assertRegex(said, f"(?m)^against  {self.tip} is not on main, and differs from .* by more than CHANGELOG.md: .*{path}$")
            self.starts()

    def test_when_nobody_can_tell_whether_the_commit_is_refused_nothing_is_started(self):
        with self.cannot_tell("bash", "release-commit.sh") as why:
            self.assertIn(why, self.command(1, "suites", "--apply"))
        self.starts()


class Publish(Commands):
    def refused(self, *reasons, more=()):
        said = self.command(1, "publish", "--apply", *more)
        for reason in reasons:
            self.assertRegex(said, f"(?m)^against  {reason}")
        self.assertEqual(said.count("\nagainst  "), len(reasons), said)
        self.starts()
        return said

    def test_it_starts_one_run_and_only_with_apply(self):
        self.all_passed()
        self.assertIn(f"would    start Release 0.1.16 at {self.tip} on main\n", self.command(2, "publish"))
        self.starts()
        self.assertRegex(self.command(2, "publish", "--apply"), r"started  Release 0\.1\.16 at \w{40}: https://runs/\d+\n")
        self.starts(PUBLISH)
        self.assertRegex(self.command(2, "publish", "--apply", "--again"), r"(?m)^run      https://runs/\d+ is not over \(queued\)")
        self.starts()

    def test_every_reason_is_named_at_once(self):
        self.heavy("load upgrade", {"load": "success", "upgrade": "failure"}, "failure")
        self.hub.issue(8, "stop-all")
        self.hub.issue(9, "stop-all", repo="x/board")
        self.hub.tags.add("v0.1.16")
        self.hub.lists[f"repos/{REPO}/issues/10/comments"].clear()
        self.refused(
            "conformance has not passed on .*: missing",
            "upgrade has not passed on .*: failed",
            "rehearsal has not passed on .*: missing",
            "#10 .*: no verdict of QA",
            f"{REPO}#8 is open",
            "x/board#9 is open",
            "the tag v0.1.16 is there",
            more=("--also-stopped-by", "x/board"),
        )

    def test_what_passed_on_a_commit_before_the_branch_moved_on_does_not_count(self):
        self.all_passed()
        self.branch(WORKFLOW + "# more\n")
        self.refused(*(f"{what} has not passed on {self.tip[:10]}" for what in ("conformance", "upgrade", "load", "rehearsal")))

    def test_what_is_to_be_read_has_to_be_named_and_the_answer_repeats_it(self):
        self.git("checkout", "-q", "main")
        alone = self.commit("By hand")
        self.hub.lists[f"repos/{REPO}/issues/10/comments"].clear()
        self.git("branch", "-D", "release/v0.1.16")
        self.tip = self.hub.tip = self.section()
        self.all_passed()
        self.refused("#10 ", f"{alone[:10]} ")
        self.refused(f"{alone[:10]} ", more=("--read", "#10", "11"))
        said = self.command(2, "publish", "--apply", "--read", "10", alone)
        self.assertIn(f"\nread     10 {alone}\n", said)
        self.starts(PUBLISH)

    def test_a_commit_that_differs_by_more_than_the_changelog_is_refused_also_when_it_was_read(self):
        section = self.tip
        for path in ("fix.rs", "tools/walk/recorded/walked"):
            self.git("checkout", "-q", "-B", "release/v0.1.16", section)
            self.on_the_branch(path, "x")
            why = f"{self.tip} is not on main, and differs from .*, the newest commit of main it holds, by more than CHANGELOG.md: {path}\\. "
            self.refused(why, f"{self.tip[:10]} .*changes more than CHANGELOG.md")
            self.refused(why, more=("--read", self.tip))
        self.release("Release 0.1.16", {"check": "failure"}, "failure")
        self.refused(why, more=("--again", "--read", self.tip))

    def test_when_a_script_cannot_tell_nothing_is_started_and_the_answer_says_so(self):
        self.all_passed()
        for script in (("bash", "release-commit.sh"), ("sh", "changelog.sh")):
            with self.subTest(script=script), self.cannot_tell(*script) as why:
                self.assertIn(why, self.command(1, "publish", "--apply"))
        self.starts()

    def test_a_changelog_the_workflow_refuses_is_refused_here(self):
        before = "v0.1.15 is released and CHANGELOG.md has no section for it"
        ours = "## 0.1.16 (2026-12-24)\n\n- An app wakes sooner (#10).\n"
        both = lambda section: SECTION.replace("## 0.1.15 (", f"{section}\n## 0.1.15 (")
        for text, why in (
            (f"# Changelog\n\n## Unreleased\n\n{ours}", f"at \\w{{10}}, {before}"),
            (both(ours.replace(" (#10)", "")), r"the section of 0\.1\.16 in CHANGELOG\.md leaves out #10 "),
            (both(ours.replace("#10", "#10, #99")), r"the section of 0\.1\.16 in CHANGELOG\.md names #99, "),
            (SECTION, r"CHANGELOG\.md has no section for 0\.1\.16"),
        ):
            with self.subTest(why=why):
                self.on_the_branch("CHANGELOG.md", text)
                self.refused(why)

    def test_it_asks_every_script_that_the_workflows_first_job_runs(self):
        workflow = (TOOLS.parent / ".github/workflows/release.yml").read_text()
        job = re.search(r"(?ms)^  check:\n(.*?)^  [\w-]+:$", workflow)[1]
        lines = [line for line in job.splitlines() if not line.lstrip().startswith("#")]
        named = set(re.findall(r"\btools/[\w./-]+", "\n".join(lines)))
        self.assertIn("tools/lib/release-commit.sh", named)
        self.branch(workflow)
        self.all_passed()
        asked, ask = [], release.ask

        def noted(*args, **how):
            # What git is asked names files too.
            asked.extend(str(arg) for arg in args if args[0] != "git")
            return ask(*args, **how)

        with mock.patch.object(release, "ask", noted):
            self.command(2, "publish", "--unwalked", "Nobody could")
        missed = {path for path in named if not any(one.endswith(path.removeprefix("tools")) for one in asked)}
        self.assertEqual(missed, set(NOT_ASKED), "ask it in `against_it`, or say in NOT_ASKED why not")

    def test_why_nobody_walked_it_is_handed_on_and_a_workflow_that_does_not_take_it_is_said(self):
        self.all_passed()
        self.hub.refuses = 'Unexpected inputs provided: ["unwalked"]'
        said = self.command(1, "publish", "--apply", "--unwalked", "@why = urgent")
        self.assertIn("release.yml on main does not take what it was given", said)
        self.hub.refuses = None
        self.command(2, "publish", "--apply", "--unwalked", "@why = urgent")
        self.starts((PUBLISH[0], {**PUBLISH[1], "unwalked": "@why = urgent"}))

    def test_out_for_linux_and_not_yet_for_the_mac(self):
        self.out("weft-0.1.16.tar.gz")
        self.release("Release 0.1.16", {"publish": "success", "build-macos": None}, None)
        said = self.command(2, "publish", "--apply", "--again")
        self.assertIn("is not over (in_progress): build-macos\n", said)
        self.assertIn("v0.1.16 is out for Linux and not for the Mac", said)
        self.starts()

    def test_out_and_green_is_done_also_when_the_branch_is_gone_and_a_second_run_was_refused(self):
        self.out(MAC)
        self.release("Release 0.1.16", RELEASED)
        self.git("checkout", "-q", "main")
        self.git("branch", "-D", "release/v0.1.16")
        self.command(0, "publish", "--apply")
        self.release("Release 0.1.16", {"check": "failure"}, "failure")
        self.command(0, "publish", "--apply", "--again")
        self.starts()

    def test_one_that_failed_says_whether_it_is_out_and_only_one_that_is_not_starts_again(self):
        self.all_passed()
        self.release("Release 0.1.16", {"sign": "failure", "publish": "skipped"}, "failure")
        said = self.command(1, "publish", "--apply")
        self.assertRegex(said, r"(?m)^run      https://runs/\d+ failed: sign$")
        self.assertIn("v0.1.16 is not out", said)
        self.starts()
        self.hub.issue(8, "stop-all")
        self.refused(f"{REPO}#8 is open", more=["--again"])
        self.hub.lists[f"repos/{REPO}/issues"].clear()
        self.command(2, "publish", "--apply", "--again")
        self.starts(PUBLISH)
        self.hub.runs("release").pop(0)
        self.release("Release 0.1.16", {**RELEASED, "npm": "failure"}, "failure")
        self.out(MAC)
        self.assertIn("v0.1.16 is out, ", self.command(1, "publish", "--apply", "--again"))
        self.starts()

    def test_a_run_from_before_its_name_said_the_commit_and_one_of_a_longer_version(self):
        self.out(MAC)
        self.hub.ran("release", run_of("Release 0.1.16-rc.1", conclusion=None, status="queued"), {})
        self.hub.ran("release", run_of("Release 0.1.16", conclusion="success"), RELEASED)
        self.command(0, "publish")

    def test_out_with_no_run_of_its_name_is_not_called_done(self):
        self.out(MAC)
        self.assertIn("no run", self.command(1, "publish", "--apply", "--again"))
        self.starts()

    def test_no_answer_starts_nothing(self):
        self.all_passed()
        for path in ("release.yml", "/releases", "heavy.yml", "/jobs", "/issues$", "/git/ref/", "/pulls$"):
            with self.subTest(path=path):
                self.hub.fails = path
                self.assertIn("It could not go on: GitHub did not answer", self.command(1, "publish", "--apply"))
        self.starts()


if __name__ == "__main__":
    unittest.main()
