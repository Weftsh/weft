"""What `release.py contents` answers, over small git repositories and the made-up GitHub of release_test.py. No network."""

import contextlib
import io
import os
import re
import shutil
import sys
import unittest
from unittest import mock

sys.dont_write_bytecode = True
from release_test import RUN, SECTION, Due, Hub, release
from claim_test import REPO

BOTH = ("TEST VERDICT", "VERDICT")
NOBODY = "no verdict of QA; no verdict of the reviewer"


class WithPulls(Hub):
    """GitHub with pull requests, their comments and their files. What is asked of `git` goes to git."""

    def __init__(self):
        super().__init__()
        self.pulls = self.lists[f"repos/{REPO}/pulls"] = []

    def pull(self, number, head, merged=None, files=("a.rs",), **more):
        about = {"number": number, "title": f"Title of {number}", "head": {"sha": head}, "merged_at": merged and "2026-12-24"}
        # Of one that is not merged GitHub names a commit it only tried.
        self.pulls.insert(0, {**about, "merge_commit_sha": merged or "e" * 40, **more})
        self.lists[f"repos/{REPO}/issues/{number}/comments"] = []
        self.lists[f"repos/{REPO}/pulls/{number}/files"] = [{"filename": name} for name in files]

    def says(self, number, *words, by="Factory", app="claude"):
        at = self.lists[f"repos/{REPO}/issues/{number}/comments"]
        at += [{"user": {"login": by}, "performed_via_github_app": {"slug": app}, "body": body} for body in words]

    def passed(self, number, commit, words=BOTH):
        self.says(number, *(f"{word}: PASS\n\nCommit `{commit}`" for word in words))

    def run(self, argv, **how):
        return RUN(argv, **how) if argv[0] == "git" else super().run(argv, **how)


class Contents(Due):
    """v0.1.15 is out, and release/v0.1.16 is made from main, where #10 came after it."""

    def setUp(self):
        with mock.patch("release_test.Hub", WithPulls):
            super().setUp()
        os.environ["FACTORY_ACCOUNT"] = "factory"
        self.git("checkout", "-q", "main")
        self.known(10)
        self.hub.passed(10, self.head)

    def known(self, number, **more):
        """GitHub has the pull request whose merge is main's newest commit."""
        self.head = self.git("rev-parse", "main^2")
        self.hub.pull(number, self.head, self.git("rev-parse", "main"), **more)

    def merged(self, number, **more):
        merge = self.merge(number, f"Work of {number}")
        self.known(number, **more)
        return merge

    def write(self, message, **files):
        for name, text in files.items():
            (self.there / f"{name}.rs").write_text(text)
        self.git("add", "-A")
        return self.commit(message)

    def section(self):
        """The release's branch, and its one commit: the section names the one note there is, and the release before has its."""
        self.git("checkout", "-q", "-B", "release/v0.1.16", "main")
        ours = "## 0.1.16 (2026-12-24)\n\n- An app wakes sooner (#10).\n\n## 0.1.15 ("
        return self.commit("Give 0.1.16 its section", SECTION.replace("## 0.1.15 (", ours))

    def clone(self, *how):
        shutil.rmtree(self.here, ignore_errors=True)
        self.git("clone", "-q", "--no-tags", *how, f"file://{self.there}", str(self.here))

    def says(self, code, *more, version="0.1.16", clone=()):
        """What it says of the release, made from main as it is now unless its branch is there."""
        if not self.git("branch", "--list", "release/v0.1.16"):
            self.section()
        self.clone(*clone)
        before, out = self.checkout(), io.StringIO()
        os.chdir(self.here)
        with contextlib.redirect_stdout(out):
            self.assertEqual(release.main([REPO, "contents", version, *more]), code, out.getvalue())
        self.assertEqual(self.checkout(), before)
        return out.getvalue()

    def reads(self, *lines):
        """These are to be read and nothing else, and their names are at the end of the last line."""
        said = self.says(1)
        self.assertEqual(re.findall(r"(?m)^read     (.*)$", said), list(lines))
        names = " ".join(line.split()[0].lstrip("#") for line in lines)
        self.assertEqual(said.splitlines()[-1], f"To be read before 0.1.16 goes out, {len(lines)}: {names}")
        return said

    def holds(self, said):
        return re.findall(r"(?m)^holds    ( *#?\w+)", said)


class NothingToRead(Contents):
    def test_when_both_passed_the_merged_commit(self):
        tip = self.section()
        self.assertEqual(
            self.says(0),
            f"last     v0.1.15\ncommit   {tip}\n"
            "holds    #10 ‹Title of 10›: QA PASS on the merged commit; the reviewer PASS on the merged commit\n"
            "Nothing is left to read: QA and the reviewer passed all 1 pull requests 0.1.16 adds to v0.1.15.\n",
        )

    def test_when_only_main_was_merged_in_after_the_verdict_but_not_with_a_data_migration(self):
        self.git("checkout", "-q", "-b", "side")
        tested = self.write("Work", side="x")
        self.git("checkout", "-q", "main")
        self.merged(11)
        self.hub.passed(11, self.head)
        self.git("checkout", "-q", "side")
        self.git("merge", "-q", "--no-ff", "main", "-m", "Merge main")
        self.git("checkout", "-q", "main")
        self.merge(12, branch="side")
        self.known(12)
        self.hub.passed(12, tested)
        self.assertIn(f"QA PASS on an older commit, {tested[:10]}, with only main merged in since; ", self.says(0))
        older = f"PASS on an older commit, {tested[:10]}"
        # The merger's own rule says what a data migration is: one at the top was none here (#636).
        for file in ({"filename": "x.sql", "previous_filename": "a/migrations/1.sql"}, {"filename": "migrations/1.sql"}):
            with self.subTest(file=file):
                self.hub.lists[f"repos/{REPO}/pulls/12/files"] = [file]
                self.reads(f"#12 ‹Title of 12›: QA {older}; the reviewer {older}")

    def test_the_newest_release_below_is_the_last_one_and_what_it_had_or_is_not_merged_is_left_out(self):
        self.hub.lists[f"repos/{REPO}/releases"].insert(0, {"tag_name": "v0.1.17", "draft": False, "published_at": "x"})
        self.hub.pull(9, self.old, self.old)
        self.section()
        self.git("checkout", "-q", "main")
        self.merged(11)
        self.git("checkout", "-q", "-b", "open")
        self.hub.pull(12, self.commit("Not done"))
        said = self.says(0)
        self.assertIn("last     v0.1.15\n", said)
        self.assertEqual(self.holds(said), ["#10"])


class AVerdict(Contents):
    def setUp(self):
        super().setUp()
        self.merged(11)

    def test_on_an_older_commit_is_missing(self):
        older = self.git("rev-parse", "main^2^")
        self.hub.passed(11, older, BOTH[:1])
        self.hub.passed(11, self.head, BOTH[1:])
        said = self.reads(f"#11 ‹Title of 11›: QA PASS on an older commit, {older[:10]}")
        self.assertIn(f"older commit, {older[:10]}; the reviewer PASS on the merged commit\n", said)

    def test_that_is_newer_counts(self):
        self.hub.passed(11, self.head)
        self.hub.says(11, f"VERDICT: BLOCK\n\nCommit `{self.head}`")
        self.reads("#11 ‹Title of 11›: the reviewer BLOCK on the merged commit")
        self.hub.passed(11, self.head, BOTH[1:])
        self.says(0)

    def test_by_somebody_else_or_inside_other_words_is_none(self):
        verdict = f"VERDICT: PASS\n\nCommit `{self.head}`"
        self.hub.says(11, verdict, "TEST " + verdict, by="somebody")
        self.hub.says(11, verdict, "TEST " + verdict, app="another")
        self.hub.says(11, "As I said:\n" + verdict, f"> TEST {verdict}")
        self.assertIn("#11 ‹Title of 11›: QA none; the reviewer none\n", self.reads(f"#11 ‹Title of 11›: {NOBODY}"))

    def test_that_names_no_commit_is_missing(self):
        self.hub.passed(11, self.head)
        self.hub.says(11, "TEST VERDICT: PASS\n\nCommit `abc`")
        self.reads("#11 ‹Title of 11›: QA PASS on no commit it names")

    def test_that_github_does_not_give_is_to_be_read_and_the_others_are_still_told(self):
        self.hub.passed(11, self.git("rev-parse", "main^2^"))
        for path in ("issues/11/comments", "pulls/11/files"):
            with self.subTest(path=path):
                self.hub.fails = path
                said = self.says(1)
                self.assertRegex(said, r"(?m)^read     #11 .*: its verdicts could not be read \(GitHub did not answer")
                self.assertRegex(said, r"(?m)^holds    #10 .*: QA PASS on the merged commit")
                self.assertTrue(said.endswith("goes out, 1: 11\n"), said)


class WhatCameHow(Contents):
    def test_one_inside_another_stands_under_it_merged_or_not(self):
        self.git("checkout", "-q", "-b", "first")
        first = self.commit("First")
        self.git("checkout", "-q", "-b", "land", "main")
        self.git("merge", "-q", "--no-ff", "first", "-m", "Land the first")
        self.git("checkout", "-q", "-b", "second")
        second = self.commit("Second")
        self.git("checkout", "-q", "land")
        inner = self.merge_here("second")
        landed = self.commit("Settle")
        self.git("checkout", "-q", "main")
        merge = self.merge(14, branch="land")
        # Closed and never merged; merged into the landing branch; and one GitHub gives the landing's own merge.
        self.hub.pull(11, first)
        self.hub.pull(12, second, inner)
        self.hub.pull(13, first, merge)
        self.hub.pull(14, landed, merge)
        self.hub.passed(14, landed)
        said = self.reads(*(f"#{number} ‹Title of {number}›: {NOBODY}" for number in (11, 12, 13)))
        self.assertEqual(self.holds(said), ["#10", "#14", "  #11", "  #12", "  #13"])

    def merge_here(self, branch):
        self.git("merge", "-q", "--no-ff", branch, "-m", f"Merge {branch}")
        return self.git("rev-parse", "HEAD")

    def test_one_that_was_squashed_is_found_by_its_merge_commit(self):
        self.git("checkout", "-q", "-b", "squashed")
        head = self.commit("Work")
        self.git("checkout", "-q", "main")
        self.hub.pull(11, head, self.commit("Title of 11 (#11)"))
        self.hub.passed(11, head)
        self.assertEqual(self.holds(self.says(0)), ["#10", "#11"])

    def test_a_commit_on_main_without_a_pull_request_is_to_be_read(self):
        alone = self.commit("By hand")
        # It was tried as the merge of this one, which is still open.
        self.hub.pull(11, "d" * 40, merge_commit_sha=alone)
        why = "came to main without a pull request"
        said = self.reads(f"{alone[:10]} ‹By hand›: {why}")
        self.assertIn(f"holds    {alone[:10]} ‹By hand›: {why}\n", said)

    def test_a_commit_of_the_releases_branch_is_to_be_read_if_it_changes_more_also_once_it_was_merged_back(self):
        self.section()
        own = self.write("Mend it here", other="x")
        self.git("checkout", "-q", "main")
        self.write("Beside it", beside="x")
        self.hub.pull(11, self.git("rev-parse", "main"), self.git("rev-parse", "main"))
        self.hub.passed(11, self.git("rev-parse", "main"))
        self.git("checkout", "-q", "release/v0.1.16")
        # What came from main in a merge is not the branch's own.
        self.merge_here("main")
        line = f"{own[:10]} ‹Mend it here›: on the release's branch, and changes more than CHANGELOG.md"
        self.assertEqual(self.holds(self.reads(line)), ["#10", "#11"])
        self.git("checkout", "-q", "main")
        self.merge(12, branch="release/v0.1.16")
        self.known(12)
        self.hub.passed(12, self.head)
        # The newest commit of the one that merged it back is in the release, so that one is too.
        self.assertEqual(self.holds(self.reads(line)), ["#10", "#11", "#12"])


class HowLong(Contents):
    def test_what_is_to_be_read_is_never_cut_and_the_rest_is_when_it_has_to_be(self):
        merge = self.git("rev-parse", "main")
        for number in range(100, 200):
            self.hub.pull(number, self.head, merge)
            self.hub.passed(number, self.head)
        for longest in (False, True):
            with self.subTest(longest=longest):
                if longest:
                    self.hub.pulls[0]["title"] = "long " * 2000
                self.hub.lists[f"repos/{REPO}/issues/199/comments"] = []
                said = self.says(1)
                shown = len(self.holds(said))
                self.assertEqual((len(said) <= 8000, shown > 0), (not longest, not longest))
                self.assertIn(f"\ncut      {101 - shown} of the 101 lines of what it holds: --all prints them\n", said)
                self.assertIn(f": {NOBODY}\n", said)
                whole = self.says(1, "--all")
                self.assertEqual((len(self.holds(whole)), "\ncut " in whole), (101, False))


class Refused(Contents):
    def refused(self, why, **how):
        said = self.says(1, **how)
        self.assertRegex(said, f"^It could not go on: .*{why}")
        self.assertEqual(said.count("\n"), 1)

    def test_and_says_why(self):
        self.refused("couldn't find remote ref refs/heads/release/v0.1.18", version="0.1.18")
        self.refused("no release below 0.1.9 is out", version="0.1.9")
        self.refused("git fetch --unshallow origin", clone=["--depth", "1"])
        self.hub.fails = "/pulls$"
        self.refused("GitHub did not answer GET .*/pulls")
        self.hub.fails = None
        os.environ["FACTORY_ACCOUNT"] = " "
        self.refused("FACTORY_ACCOUNT is not set")

    def test_what_is_no_version(self):
        for version in ("v0.1.16", "0.1", "0.1.16\n", "../main"):
            with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as ended:
                release.main([REPO, "contents", version])
            self.assertEqual(ended.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
