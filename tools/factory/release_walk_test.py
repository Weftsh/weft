"""What `release.py suites` and `publish` make of the walk of a release, over the made-up GitHub of release_test.py. No network.

The scripts it asks, tools/lib/release-walk.sh and tools/walk/walked.sh, are the real ones, with a `gh` that has the same runs."""

import json
import os
import re
import sys
import unittest
from unittest import mock

sys.dont_write_bytecode = True
import release
from release_publish_test import HEAVY, PUBLISH, REHEARSE, REPO, SUITES, WORKFLOW, Commands

# As the first job of release.yml asks it since #365.
TAKES = WORKFLOW + '      - run: bash tools/lib/release-walk.sh "$UNWALKED"\n'
ALL = "conformance upgrade load walk"
WALKED = "c87369cb30b9b633ad99c08ed2416fafc7148e0a"
GH = """#!/bin/sh
[ ! -e "$HUB.down" ] || { echo "gh: HTTP 502" >&2; exit 1; }
shift; [ "$1" != --paginate ] || shift
jq --arg path "${1%%\\?*}" '.[$path] // empty' "$HUB" | jq -r "$3"
"""


class Walks(Commands):
    """The release's workflow takes the walk of the suite, and nobody has walked what it ships."""

    def setUp(self):
        super().setUp()
        top = self.here.parent
        (top / "bin/gh").write_text(GH)
        self.answers = top / "hub.json"
        os.environ["HUB"] = str(self.answers)
        self.branch(TAKES)

    def branch(self, workflow):
        (self.there / "app.rs").write_text("one")
        super().branch(workflow)

    def recorded(self, app="one"):
        """Somebody walked an app of this text by hand, and the record is on the release's branch."""
        text = self.here.parent / "walked.rs"
        text.write_text(app)
        blob = self.git("hash-object", str(text))
        at = self.there / "tools/walk/recorded/walked"
        self.git("checkout", "-q", "main")
        at.parent.mkdir(parents=True, exist_ok=True)
        at.write_text(f"# The last commit walked\n{WALKED}\t{blob} app.rs\n")
        self.branch(TAKES + "# recorded\n")

    def command(self, code, command, *more):
        kinds = {"/runs": "workflow_runs", "/jobs": "jobs"}
        lists = {path: {kinds[path[-5:]]: rows} for path, rows in self.hub.lists.items() if path[-5:] in kinds}
        self.answers.write_text(json.dumps(lists))
        return super().command(code, command, *more)

    def suite(self, how, status="completed", **more):
        """The suite `walk` ended so on the release's commit, in a run of its own."""
        return self.heavy("walk", {"walk": how}, how, status=status, **more)


class Suites(Walks):
    def test_it_is_started_in_the_run_of_the_others_and_once(self):
        self.assertIn(f"would    start Heavy suites: {ALL} on release/v0.1.16\n", self.command(2, "suites"))
        self.starts()
        self.command(2, "suites", "--apply")
        self.starts(HEAVY(ALL), REHEARSE)
        self.assertRegex(self.command(2, "suites", "--apply"), r"(?m)^waiting  walk: https://runs/\d+$")
        self.starts()

    def test_it_stands_with_its_run_and_alone_is_started_alone(self):
        self.all_passed()
        self.assertRegex(self.command(2, "suites", "--apply"), r"(?m)^missing  walk$")
        self.starts(HEAVY("walk"))
        self.hub.runs("heavy").pop(0)
        self.suite(None, status="in_progress")
        self.assertRegex(self.command(2, "suites", "--apply"), r"(?m)^running  walk: https://runs/\d+$")
        self.suite("success")
        self.assertRegex(self.command(0, "suites", "--apply"), r"(?m)^passed   walk: https://runs/\d+$")
        self.starts()

    def test_one_that_failed_is_named_and_started_only_with_again(self):
        self.all_passed()
        self.suite("failure")
        self.assertRegex(self.command(1, "suites", "--apply"), r"(?m)^failed   walk: https://runs/\d+ \(walk\)$")
        self.starts()
        self.command(2, "suites", "--apply", "--again")
        self.starts(HEAVY("walk"))

    def test_the_walk_of_another_commit_is_none_of_this_one(self):
        self.suite("success")
        self.branch(TAKES + "# more\n")
        self.all_passed()
        self.command(2, "suites", "--apply")
        self.starts(HEAVY("walk"))

    def test_a_committed_walk_that_fits_is_enough_whatever_the_suite_said(self):
        self.recorded()
        self.assertIn(f"\npassed   walk: walked by hand at {WALKED}\n", self.command(2, "suites", "--apply"))
        self.starts(HEAVY("conformance upgrade load"), REHEARSE)
        self.hub.runs("heavy").clear()
        self.hub.runs("release").clear()
        self.all_passed()
        self.suite("failure")
        self.assertIn(f"walked by hand at {WALKED}\n", self.command(0, "suites", "--apply", "--again"))
        self.starts()

    def test_a_committed_walk_of_something_else_is_none(self):
        self.recorded("another")
        self.assertRegex(self.command(2, "suites", "--apply"), r"(?m)^missing  walk$")
        self.starts(HEAVY(ALL), REHEARSE)

    def test_a_workflow_that_does_not_take_the_suites_walk_is_not_given_one(self):
        self.branch(WORKFLOW + "# tools/lib/release-walk.sh comes later\n")
        self.assertNotIn("walk", self.command(2, "suites", "--apply"))
        self.starts(HEAVY("conformance upgrade load"), REHEARSE)


class Publish(Walks):
    def setUp(self):
        super().setUp()
        self.all_passed()

    def refused(self, *more):
        said = self.command(1, "publish", "--apply", *more)
        self.assertEqual(said.count("\nagainst  "), 1, said)
        self.starts()
        return re.search(r"(?m)^against  (.*)$", said)[1]

    def test_walked_by_the_suite(self):
        self.suite("success")
        self.command(2, "publish", "--apply")
        self.starts(PUBLISH)

    def test_walked_by_hand(self):
        self.recorded()
        self.all_passed()
        self.command(2, "publish", "--apply")
        self.starts(PUBLISH)

    def test_walked_by_nobody_names_what_changed_and_both_ways_on(self):
        for more in ([], ["--unwalked", "  "]):
            said = self.refused(*more)
            self.assertIn("nobody has walked what this commit ships: changed since the last walk (none): app.rs", said)
            self.assertIn("the suite: missing", said)
            self.assertIn("`suites 0.1.16 --apply`", said)
            # On the release's branch itself a recording is what the workflow refuses.
            self.assertIn("merge the recordings of a walk by hand into main and then main into the release's branch", said)
            self.assertIn('--unwalked "<reason>"', said)

    def test_walked_by_nobody_goes_out_with_a_reason(self):
        self.command(2, "publish", "--apply", "--unwalked", "It cannot wait")
        self.starts((PUBLISH[0], {**PUBLISH[1], "unwalked": "It cannot wait"}))

    def test_a_walk_that_failed_or_is_not_over_or_of_another_commit_is_none(self):
        self.suite("failure")
        self.assertRegex(self.refused(), r"the suite: failed, https://runs/\d+")
        self.suite(None, status="in_progress")
        self.assertRegex(self.refused(), r"the suite: running, https://runs/\d+")
        self.suite("success")
        self.branch(TAKES + "# more\n")
        self.all_passed()
        self.assertIn("the suite: missing", self.refused())

    def test_no_answer_is_no_walk(self):
        self.suite("success")
        down = self.answers.with_name("hub.json.down")
        down.touch()
        said = self.command(1, "publish", "--apply")
        self.assertIn("It could not go on: GitHub did not say whether the walk suite passed", said)
        down.unlink()
        self.hub.fails = "/jobs"
        self.assertIn("It could not go on: GitHub did not answer", self.command(1, "publish", "--apply"))
        self.starts()

    def test_a_workflow_that_does_not_take_the_suites_walk_decides_itself(self):
        self.branch(WORKFLOW)
        self.heavy(jobs=SUITES)
        self.release()
        self.command(2, "publish", "--apply")
        self.starts(PUBLISH)


class StartedByAHook(Walks):
    """A commit hook names its own repository to all it starts, and git heeds that before the folder it runs in (#1550)."""

    def test_the_callers_repository_is_left_alone_and_never_asked_for_the_commit(self):
        self.recorded()
        self.clone()
        # A walk of another app than the release's: asked of this HEAD the answer would be that nobody walked it.
        (self.here / "app.rs").write_text("two")
        self.git("commit", "-qam", "Ours", at=self.here)
        (self.here / "app.rs").write_text("staged")
        self.git("add", "app.rs", at=self.here)
        os.chdir(self.here)
        at = self.here / ".git"
        kept = lambda: [self.git("for-each-ref", at=self.here), *((at / name).read_bytes() for name in ("HEAD", "index", "config"))]
        before = kept()
        os.environ.update({"GIT_DIR": str(at), "GIT_INDEX_FILE": str(at / "index")})
        names = set(self.git("rev-parse", "--local-env-vars").split())

        with release.of_its_own() as folder:
            self.assertTrue((folder / ".git/HEAD").is_file())
            self.assertEqual({line.split("=")[0] for line in release.ask("env", cwd=folder).splitlines()} & names, set())
        with mock.patch.object(release.subprocess, "Popen", wraps=release.subprocess.Popen) as started:
            self.assertEqual(release.not_mains(self.tip), [])
            self.assertEqual(release.walked_by_hand(self.tip), WALKED)
            self.assertEqual(release.unwalked(REPO, mock.Mock(version="0.1.16", unwalked=""), self.tip), "")
        there = [call for call in started.call_args_list if call.kwargs["cwd"]]
        scripts = {os.path.basename(part) for call in there for part in call.args[0] if part.endswith(".sh")}
        self.assertEqual(scripts, {"release-commit.sh", "walked.sh", "release-walk.sh"})
        for call in there:
            self.assertEqual(set(call.kwargs["env"]) & names, set(), call.args[0])
        self.assertEqual(kept(), before)


if __name__ == "__main__":
    unittest.main()
