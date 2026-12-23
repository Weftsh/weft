"""When a verdict still holds after main was merged in: merge.py over real git histories, and the made-up GitHub of
merge_test.py. The rule is the one of issue #304, for tools/factory-check.sh."""

import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True
import merge
from merge_test import Asked, passed, said

RUN = subprocess.run
LINES = "".join(f"line {n}\n" for n in range(20))
ME = {f"GIT_{who}_{what}": "x@example.com" for who in ("AUTHOR", "COMMITTER") for what in ("NAME", "EMAIL")}
# Without GIT_DIR and the like: a hook that runs this sets them, for another repository.
ENV = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
ENV |= ME | {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_SYSTEM": os.devnull}


class History(Asked):
    """A repository on GitHub with `main` and the pull request's branch, and the merger's checkout of it."""

    def setUp(self):
        super().setUp()
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.there, self.here = pathlib.Path(folder.name, "github"), pathlib.Path(folder.name, "here")
        self.there.mkdir()
        self.git("init", "-q", "-b", "main")
        self.commit({"a.rs": LINES, "b.rs": LINES, "logo.png": "\0one", "CHANGELOG.md": LINES})
        self.git("checkout", "-q", "-b", "change")
        self.tested = self.commit({"a.rs": LINES.replace("line 2\n", "ours\n")})
        self.hub.git = lambda argv, **how: RUN(argv, cwd=self.here, env=ENV, **how)
        self.hub.comments = None

    def git(self, *args, fine=(0,)):
        ran = RUN(["git", *args], cwd=self.there, env=ENV, capture_output=True, text=True, check=False)
        self.assertIn(ran.returncode, fine, ran.stderr)
        return ran.stdout.strip()

    def write(self, files):
        for name, text in files.items():
            if text is None:
                (self.there / name).unlink(missing_ok=True)
            else:
                (self.there / name).parent.mkdir(exist_ok=True)
                (self.there / name).write_text(text)

    def commit(self, files):
        self.write(files)
        self.git("add", "-A")
        self.git("commit", "-q", "--allow-empty", "-m", "x")
        return self.git("rev-parse", "HEAD")

    def on_main(self, files):
        """`main` gets this, and the branch is checked out again."""
        self.git("checkout", "-q", "main")
        self.commit(files)
        self.git("checkout", "-q", "change")

    def merge(self, other="main", by_hand=None, *how):
        """Merges it into the branch, with these files as a hand left them."""
        self.git("merge", "-q", "--no-ff", "--no-commit", *how, other, fine=(0, 1))
        return self.commit(by_hand or {})

    def look(self, *clone):
        self.hub.push(self.git("rev-parse", "change"))
        self.hub.commits["main"]["sha"] = self.git("rev-parse", "main")
        self.hub.comments = self.hub.comments or passed(self.tested)
        RUN(["rm", "-rf", self.here], check=True)
        RUN(["git", "clone", "-q", *clone, self.there.as_uri(), self.here], env=ENV, check=True, capture_output=True)
        return self.ask()

    def holds(self, *clone):
        self.assertRegex(self.look(*clone), "^yes", self.reasons)

    def is_older(self):
        self.assertRegex(self.look(), "^no .*hand it on as needs-qa")
        without = [f"- no {word} that covers this commit" for word in ("TEST VERDICT", "VERDICT")]
        self.assertEqual(self.reasons, without)


class StillHolds(History):
    def test_after_merges_of_main_that_git_makes_by_itself(self):
        for n in range(3):
            self.on_main({"b.rs": f"{n}\n{LINES}"})
            self.merge()
        self.holds()
        self.assertEqual(self.hub.changed(), [])

    def test_in_a_checkout_that_is_cut_short(self):
        self.on_main({"b.rs": LINES + "main\n"})
        self.merge()
        self.holds("--depth", "1")

    def test_with_a_hand_in_the_files_that_ci_checks(self):
        self.commit({"CHANGELOG.md": LINES + "ours\n"})
        self.tested = self.git("rev-parse", "HEAD")
        # git puts a.rs together by itself, and says so beside the conflict.
        self.on_main({"CHANGELOG.md": LINES + "main\n", "a.rs": LINES + "main\n"})
        self.merge(by_hand={"CHANGELOG.md": LINES + "main\nours\n"})
        self.holds()

    def test_for_the_reviewers_sound_too_but_not_for_a_tested_migration(self):
        self.on_main({"b.rs": LINES + "main\n"})
        self.merge()
        self.hub.changes("tools/factory/new.py", status="added")
        self.assertRegex(self.look(), "^no .*hand it on as needs-review")
        self.hub.comments = passed(self.tested, "Architecture: sound")
        self.holds()
        self.hub.changes("crates/adapters/postgres/migrations/0200_x.sql", status="added")
        self.hub.comments[0] = said("TEST VERDICT: PASS", self.tested, "Migration tested: yes")
        self.assertRegex(self.look(), "^no .*hand it on as needs-qa")
        self.assertEqual(self.reasons, ["- has a data migration, and main moved since it was tested"])


class IsOlder(History):
    def test_after_a_commit_of_its_own(self):
        self.commit({"b.rs": "more\n"})
        self.is_older()

    def test_after_a_commit_and_then_a_merge(self):
        self.commit({"b.rs": LINES + "more\n"})
        self.on_main({"c.rs": "main\n"})
        self.merge()
        self.is_older()

    def test_after_a_text_conflict(self):
        self.on_main({"a.rs": LINES.replace("line 2\n", "main\n")})
        self.merge(by_hand={"a.rs": LINES.replace("line 2\n", "both\n")})
        self.is_older()

    def test_after_a_text_conflict_that_was_committed_as_git_left_it(self):
        self.on_main({"a.rs": LINES.replace("line 2\n", "main\n")})
        self.merge()
        self.is_older()

    def test_after_a_conflict_beside_one_in_the_changelog(self):
        self.tested = self.commit({"CHANGELOG.md": LINES + "ours\n"})
        self.on_main({"CHANGELOG.md": LINES + "main\n", "a.rs": LINES.replace("line 2\n", "main\n")})
        self.merge(by_hand={"CHANGELOG.md": LINES, "a.rs": LINES})
        self.is_older()

    def test_after_a_file_was_deleted_on_one_side_and_changed_on_the_other(self):
        for kept in (None, LINES.replace("line 2\n", "ours\n")):
            with self.subTest(kept=kept is not None):
                self.git("reset", "-q", "--hard", self.tested)
                self.on_main({"a.rs": LINES})
                self.on_main({"a.rs": None})
                self.merge(by_hand={"a.rs": kept})
                self.is_older()

    def test_after_a_binary_file_was_changed_on_both_sides(self):
        self.tested = self.commit({"logo.png": "\0ours"})
        self.on_main({"logo.png": "\0main"})
        for kept in ("\0ours", "\0main"):
            with self.subTest(kept=kept):
                self.git("reset", "-q", "--hard", self.tested)
                self.merge(by_hand={"logo.png": kept})
                self.is_older()

    def test_after_a_conflict_that_git_names_no_file_for(self):
        # main split a folder in two, and the branch put a file in it: git cannot tell where that belongs. It names
        # only the changelog, which may have a conflict.
        old = {f"old/{n}.rs": f"{n}\n{LINES}" for n in range(4)}
        self.on_main(old)
        self.merge()
        self.tested = self.commit({"old/new.rs": "ours\n", "CHANGELOG.md": LINES + "ours\n"})
        halves = {f"half{n % 2}/{n}.rs": f"{n}\n{LINES}" for n in range(4)}
        self.on_main(dict.fromkeys(old) | halves | {"CHANGELOG.md": LINES + "main\n"})
        self.merge()
        self.is_older()

    def test_after_a_hand_changed_what_git_had_made(self):
        for by_hand in ({"b.rs": LINES + "main\nmore\n"}, {"new.rs": "more\n"}, {"b.rs": None}):
            with self.subTest(by_hand=by_hand):
                self.git("reset", "-q", "--hard", self.tested)
                self.on_main({"b.rs": LINES + "main\n"})
                self.merge("main", by_hand)
                self.is_older()

    def test_after_a_merge_that_left_out_what_main_had(self):
        self.on_main({"b.rs": LINES + "main\n"})
        self.merge("main", None, "-s", "ours")
        self.is_older()

    def test_after_a_merge_of_another_branch(self):
        self.git("checkout", "-q", "-b", "other", "main")
        self.commit({"c.rs": "other\n"})
        self.git("checkout", "-q", "change")
        self.merge("other")
        self.is_older()

    def test_after_a_merge_of_a_commit_that_reached_main_only_inside_another_branch(self):
        self.git("checkout", "-q", "-b", "other", "main")
        inside = self.commit({"c.rs": "half\n"})
        self.commit({"c.rs": "whole\n"})
        self.git("checkout", "-q", "main")
        self.git("merge", "-q", "--no-ff", "-m", "x", "other")
        self.git("checkout", "-q", "change")
        self.merge(inside)
        self.is_older()

    def test_after_main_was_merged_the_other_way_round(self):
        self.on_main({"b.rs": LINES + "main\n"})
        self.git("checkout", "-q", "-B", "change", "main")
        self.merge(self.tested)
        self.is_older()

    def test_after_a_merge_of_three(self):
        self.git("checkout", "-q", "-b", "other", "main")
        self.commit({"c.rs": "other\n"})
        self.on_main({"b.rs": LINES + "main\n"})
        self.git("merge", "-q", "-m", "x", "main", "other")
        self.is_older()

    def test_after_the_history_was_written_again(self):
        self.git("commit", "-q", "--amend", "-m", "y")
        self.is_older()

    def test_also_where_the_branch_brought_a_way_to_settle_conflicts_without_a_word(self):
        self.tested = self.commit({".gitattributes": "*.rs merge=union\n"})
        self.on_main({"a.rs": LINES.replace("line 2\n", "main\n")})
        self.merge()
        self.assertRegex(self.look("--branch", "change"), "^no .*hand it on as needs-qa")


class CannotTell(History):
    def test_git_that_fails_is_an_error_and_merges_nothing(self):
        self.on_main({"b.rs": LINES + "main\n"})
        self.merge()
        self.holds()
        real = self.hub.git
        for step in ("rev-parse", "fetch", "rev-list"):

            def broken(argv, step=step, **how):
                return subprocess.CompletedProcess(argv, 128, "", "fatal: no") if argv[1] == step else real(argv, **how)

            with self.subTest(step=step):
                self.hub.git = broken
                self.assertRegex(self.ask("--act"), f"^error 7: git {step} failed.*inside a checkout")
                self.assertEqual(self.hub.changed(), [])

    def test_a_merge_that_git_cannot_make_again_does_not_count(self):
        self.on_main({"b.rs": LINES + "main\n"})
        self.merge()
        real = self.hub.git
        for step in ("merge-tree", "diff-tree"):
            self.hub.git = lambda argv, step=step, **how: (
                subprocess.CompletedProcess(argv, 128, "", "fatal: no") if step in argv else real(argv, **how)
            )
            self.is_older()

    def test_no_git_at_all_is_an_error(self):
        self.commit({"b.rs": "more\n"})
        self.is_older()

        def missing(*_, **__):
            raise FileNotFoundError("git")

        self.hub.git = missing
        self.assertRegex(self.ask("--act"), "^error 7: git rev-parse did not finish")


if __name__ == "__main__":
    unittest.main()
