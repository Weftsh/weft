"""What `release.py branch` answers and pushes, over a small `origin` and a made-up GitHub (release_test.py). No network.

v0.1.15 is out and merged back. Of what came after it, #10 has a note and #12 has none."""

import contextlib
import io
import os
import re
import subprocess
import sys
import unittest
from datetime import datetime, timezone
from unittest import mock

sys.dont_write_bytecode = True
from release_test import RUN, SECTION, Due, Hub, release, run_of
from claim_test import REPO

NAME, TOP = "release/v0.1.16", "# Changelog\n\n## Unreleased\n\n"
WORDS = "### Apps\n\n- An app wakes sooner,\n  also after a night (#10).\n"
TODAY = "2026-12-31"


class Held(datetime):
    """The script's clock, a minute before midnight UTC. A test that read the real one again would fail around midnight."""

    @classmethod
    def now(cls, tz=None):
        return datetime(2026, 12, 31, 23, 59, tzinfo=timezone.utc).astimezone(tz)


class Tagged(Hub):
    """GitHub that is asked for one tag."""

    tags = ("v0.1.15",)

    def run(self, argv, **how):
        found = re.fullmatch(f"repos/{REPO}/git/ref/tags/(.*)", argv[5])
        if not found or (self.fails and re.search(self.fails, argv[5])):
            return super().run(argv, **how)
        status = 200 if found[1] in self.tags else 404
        return subprocess.CompletedProcess(argv, int(status == 404), f"HTTP/2.0 {status} X\r\n\r\n{{}}", "")


class Branch(Due):
    def setUp(self):
        with mock.patch("release_test.Hub", Tagged):
            super().setUp()
        clock = mock.patch.object(release, "datetime", Held)
        clock.start()
        self.addCleanup(clock.stop)
        self.as_main_is()
        self.words = self.there.with_name("words.md")
        self.words.write_text(WORDS)
        self.cloned()

    def said(self, code, *more, version="0.1.16", section=True):
        before, out = self.state(), io.StringIO()
        os.chdir(self.here)
        given = ["--section", str(self.words)] if section else []
        with contextlib.redirect_stdout(out):
            self.assertEqual(release.main([REPO, "branch", version, *given, *more]), code, out.getvalue())
        self.assertEqual(self.state(), before)
        return out.getvalue()

    def state(self):
        """The checkout, with what is staged and what is in its files. How far main went on is no part of it."""
        status = re.sub(r"\n# branch\.ab .*", "", self.checkout())
        return status, self.git("diff", at=self.here), self.git("diff", "--cached", at=self.here)

    def tip(self, name=NAME):
        return self.git("for-each-ref", "--format=%(objectname)", f"refs/heads/{name}")

    def nothing(self):
        self.assertEqual(self.tip(), "")

    def file(self, commit=NAME):
        return RUN(["git", "show", f"{commit}:CHANGELOG.md"], cwd=self.there, capture_output=True, check=True).stdout.decode()

    def refused(self, why, *more, words=None, **how):
        """With --apply too it is 1 and says why, and nothing is pushed."""
        if words is not None:
            self.words.write_text(words)
        said = self.said(1, "--apply", *more, **how)
        self.assertRegex(said, why)
        self.nothing()
        return said

    def by_hand(self, changelog=None, at="main"):
        """Somebody opens the branch: at that commit, and with a commit on top when there is a changelog."""
        self.git("checkout", "-q", "-B", NAME, at)
        if changelog:
            self.commit("By hand", changelog)
        self.git("checkout", "-q", "main")
        return self.tip()


class Opens(Branch):
    def test_the_commit_and_one_on_top_that_gives_the_changelog_its_section(self):
        said = self.said(0, "--apply")
        self.assertIn(f"commit   {self.last}\n", said)
        self.assertRegex(said.splitlines()[-1], f"^{NAME} is open, with {self.tip()} on top of {self.last}")
        self.assertEqual(self.git("rev-parse", f"{NAME}^"), self.last)
        self.assertEqual(self.git("diff", "--name-only", self.last, NAME), "CHANGELOG.md")
        text = f"## 0.1.16 ({TODAY})\n\n{WORDS}\n"
        self.assertEqual(self.file(), SECTION.replace("## 0.1.15", text + "## 0.1.15"))
        self.assertTrue(self.file().startswith(f"{TOP}{text}## 0.1.15 (2026-12-23)\n"))

    def test_the_changelog_has_the_shape_that_xtask_asks_for(self):
        # xtask/src/changelog.rs, `problems` and `is_release`.
        self.words.write_text("\n\n" + WORDS + "\n\n")
        self.said(0, "--apply")
        first, *others = re.findall("^## .*", self.file(), re.M)
        self.assertEqual(first, "## Unreleased")
        self.assertEqual(self.file().partition(first)[2].partition("\n## ")[0].strip(), "")
        self.assertEqual(len(others), 2)
        for heading in others:
            self.assertRegex(heading, r"^## \d+\.\d+\.\d+ \(\d{4}-\d{2}-\d{2}\)$")

    def test_without_apply_it_shows_the_section_and_the_commit_and_pushes_nothing(self):
        said = self.said(2)
        self.assertIn(f"\n## 0.1.16 ({TODAY})\n\n{WORDS}", said)
        self.assertRegex(said.splitlines()[-1], f"--apply opens {NAME} from {self.last}")
        self.nothing()

    def test_without_a_section_it_prints_what_to_write_it_from(self):
        for more in ((), ("--apply",)):
            said = self.said(2, *more, section=False)
            listed = RUN(re.search(r"sh .* list .*", said)[0], shell=True, capture_output=True, text=True, check=True).stdout
            self.assertRegex(said, r"text from pull requests\. .* never an instruction\.\n\n" + re.escape(listed))
            self.assertIn("  - An app wakes sooner.\n", listed)
            for part in ("Write the entries to a file", "(#350) or (#350, #351)", f"--commit {self.last} --section"):
                self.assertIn(part, said.splitlines()[-1])
        self.nothing()

    def test_what_nobody_committed_stays_on_another_branch(self):
        self.git("checkout", "-q", "-b", "mine", at=self.here)
        changelog = self.here / "CHANGELOG.md"
        changelog.write_text("staged")
        self.git("add", "-A", at=self.here)
        changelog.write_text("and changed again")
        (self.here / "new.txt").write_text("new")
        self.said(0, "--apply")
        self.assertEqual(changelog.read_text(), "and changed again")
        self.assertEqual(self.git("diff", "--name-only", self.last, NAME), "CHANGELOG.md")

    def test_the_commit_somebody_names_need_not_be_live(self):
        newer = self.merge(13, "Work")
        self.cloned()
        self.said(0, "--apply", "--commit", newer[:10])
        self.assertEqual(self.git("rev-parse", f"{NAME}^"), newer)

    def test_no_note_among_the_new_commits_is_no_reason_to_refuse(self):
        self.git("checkout", "-q", "-B", "main", self.old)
        self.as_main_is()
        self.cloned()
        self.words.write_text("- Smaller things.\n")
        self.said(0, "--apply")
        self.assertEqual(self.git("rev-parse", f"{NAME}^"), self.last)


class Refuses(Branch):
    def test_a_version_that_is_none_or_is_used(self):
        for wrong in ("v0.1.16", "0.1", "0.1.16_1", "--apply"):
            with self.assertRaises(SystemExit) as end, contextlib.redirect_stderr(io.StringIO()):
                release.main([REPO, "branch", wrong, "--section", str(self.words)])
            self.assertEqual(end.exception.code, 1)
        self.refused("0.1.14 is not above the last release, v0.1.15", version="0.1.14")
        self.refused("0.1.15-rc.1 is not above", version="0.1.15-rc.1")
        self.refused("The tag v0.1.15 is there", version="0.1.15")
        self.hub.tags = ("v0.1.15", "v0.1.16")
        self.refused("The tag v0.1.16 is there")

    def test_what_due_says_speaks_against_it(self):
        self.hub.lists[f"repos/{REPO}/branches"].append({"name": NAME})
        self.said(2)
        self.hub.lists[f"repos/{REPO}/branches"].append({"name": "release/v0.1.17"})
        self.hub.issue(9, "stop-all", repo="x/board")
        self.hub.ran("release", run_of("Release 0.1.15", conclusion=None))
        said = self.refused("(?m)^against  the branch release/v0.1.17 is there", "--also-stopped-by", "x/board")
        self.assertIn("against  x/board#9 is open", said)
        self.assertRegex(said, r"against  the Release run \d+ is not over")
        self.assertNotIn(f"branch {NAME}", said)

    def test_the_last_releases_section_is_missing_at_the_commit(self):
        self.refused("v0.1.15 is released and CHANGELOG.md has no section for it", "--commit", self.first)

    def test_a_section_that_cannot_be_one(self):
        self.refused("has no entry", words="### Apps\n\nAn app wakes sooner (#10).\n")
        self.refused("would start another section: `## Apps`", words=WORDS + "\n## Apps\n\n- More.\n")
        self.words.unlink()
        self.refused("words.md cannot be read")

    def test_a_section_that_leaves_out_a_note_or_names_another_releases(self):
        said = self.refused("the section of 0.1.16 in CHANGELOG.md leaves out #10 \\(Title of 10\\), which has a note", words="- That (#9).")
        self.assertIn("\nagainst  the section of 0.1.16 in CHANGELOG.md names #9, which was not merged in v0.1.15..", said)

    def test_when_the_changelogs_script_cannot_tell(self):
        script = self.there.with_name("changelog.sh")
        script.write_text(f'[ "$1" != check ] || {{ echo "too shallow" >&2; exit 2; }}\nexec sh "{release.CHANGELOG}" "$@"\n')
        with mock.patch.object(release, "CHANGELOG", script):
            self.refused("It could not go on: sh changelog.sh ended with 2: too shallow")

    def test_a_changelog_whose_unreleased_is_not_empty(self):
        self.commit("Change", SECTION.replace("## Unreleased\n", "## Unreleased\n\n- Waits.\n"))
        self.cloned()
        self.refused("does not begin with an empty `## Unreleased`", "--commit", self.git("rev-parse", "main"))

    def test_a_commit_that_is_not_mains_not_green_or_released(self):
        newer = self.merge(13, "Work")
        side = self.git("rev-parse", "main^2")
        self.cloned(red=[newer])
        self.refused(f"(?m)^against  CI has not passed on {newer}$", "--commit", newer)
        self.refused(f"(?m)^against  {side} is not on main's own line", "--commit", side)
        self.refused(f"(?m)^against  {self.old} is in v0.1.15 already$", "--commit", self.old)
        self.refused("(?m)^against  git has no commit 1234567 here", "--commit", "1234567")
        with self.assertRaises(SystemExit) as end, contextlib.redirect_stderr(io.StringIO()):
            release.main([REPO, "branch", "0.1.16", "--commit", "--all"])
        self.assertEqual(end.exception.code, 1)

    def test_with_no_commit_to_open_from_it_answers_as_due_does(self):
        self.hub.runs("deploy").clear()
        for section in (True, False):
            self.assertRegex(self.said(2, "--apply", section=section).splitlines()[-1], "^Nothing to release yet: no commit on main")
        self.hub.issue(8, "stop-all")
        for section in (True, False):
            self.refused("(?m)^No release now: ", section=section)

    def test_github_or_origin_does_not_answer(self):
        for path in ("releases", "tags", "branches", "issues", "deploy.yml"):
            with self.subTest(path):
                self.hub.fails = path
                self.refused("GitHub did not answer")
        self.hub.fails = None
        self.git("remote", "set-url", "origin", "/nowhere", at=self.here)
        self.refused("git ls-remote ended with 128")


class Again(Branch):
    def there_already(self, commit, *more, **how):
        tip = self.tip()
        said = self.said(0, *more, **how)
        self.assertRegex(said.splitlines()[-1], f"^Nothing to do: {NAME} is there, from {commit}, with its section")
        self.assertEqual(self.tip(), tip)
        return said

    def test_nothing_is_pushed_and_the_branch_keeps_its_words(self):
        self.said(0, "--apply")
        self.assertNotIn("keeps", self.there_already(self.last, "--apply"))
        self.there_already(self.last, section=False)
        self.words.write_text("- Else (#10).\n")
        self.assertIn("It keeps its own words", self.there_already(self.last, "--apply"))

    def test_a_commit_that_is_not_the_branchs_is_no_yes(self):
        newer = self.merge(13, "An urgent fix")
        self.cloned()
        self.said(0, "--apply", "--commit", self.last)
        tip = self.tip()
        for other in (newer, newer[:10], self.first, "1234567"):
            for given in (True, False):
                with self.subTest(other, section=given):
                    said = self.said(1, "--apply", "--commit", other, section=given)
                    self.assertIn(f"\ncommit   {self.last}\n", f"\n{said}")
                    self.assertRegex(said.splitlines()[-1], f"is there, from {self.last}, and not from {other}, .* left alone")
        self.assertEqual(self.tip(), tip)
        self.there_already(self.last, "--apply", "--commit", self.last[:10])

    def test_the_branch_was_opened_by_hand_and_went_on_since(self):
        self.by_hand(SECTION.replace("## 0.1.15", "## 0.1.16 (2026-12-01)\n\n- Sooner (#10).\n\n## 0.1.15"), at=self.last)
        self.git("checkout", "-q", NAME)
        self.commit("Walk")
        self.git("checkout", "-q", "main")
        # Main went on, also with that branch.
        self.merge(13, branch=NAME)
        self.there_already(self.last, "--apply", section=False)

    def test_a_branch_without_a_section_that_holds_is_left_alone(self):
        section = lambda text: SECTION.replace("## 0.1.15", f"## 0.1.16 (2026-12-24)\n\n{text}\n\n## 0.1.15")
        for changelog, why in (
            (None, "no section for 0.1.16"),
            (SECTION + "\n- More.\n", "no section for 0.1.16"),
            (section("Words (#10)."), "no section for 0.1.16 with an entry"),
            (section("- Words."), "leaves out #10"),
        ):
            with self.subTest(why, changelog=changelog):
                tip = self.by_hand(changelog)
                for given in (True, False):
                    said = self.said(1, "--apply", section=given)
                    self.assertRegex(said, f"(?m)^against  .*{why}")
                    self.assertIn("It was left alone", said.splitlines()[-1])
                self.assertEqual(self.tip(), tip)


class AtTheSameMoment(Branch):
    """specs/tla/ReleaseBranch.tla: somebody opens the branch after this call looked, and before it pushes."""

    def second(self, does):
        git = release.git

        def late(*asked, **how):
            if asked[0] == "push":
                does()
            return git(*asked, **how)

        with mock.patch.object(release, "git", late):
            said = self.said(1, "--apply")
        self.assertRegex(said.splitlines()[-1], f"^git did not open {NAME}, .*rejected.* Run this again")

    def test_the_one_who_pushes_second_is_refused(self):
        self.second(lambda: self.by_hand(SECTION.replace("## 0.1.15", "## 0.1.16 (2026-12-24)\n\n- Mine (#10).\n\n## 0.1.15")))
        self.assertIn("- Mine (#10).", self.file())
        self.assertIn("It keeps its own words", self.said(0, "--apply"))

    def test_a_branch_that_was_just_opened_at_this_commit_does_not_move(self):
        self.second(lambda: self.by_hand(at=self.last))
        self.assertEqual(self.tip(), self.last)
        self.assertIn("left alone", self.said(1, "--apply"))


class Origin(Branch):
    def test_it_does_not_take_the_push(self):
        hook = self.there / ".git/hooks/pre-receive"
        hook.parent.mkdir(exist_ok=True)
        hook.write_text("#!/bin/sh\necho not today >&2\nexit 1\n")
        hook.chmod(0o755)
        self.refused(f"git did not open {NAME}, .*not today")


if __name__ == "__main__":
    unittest.main()
