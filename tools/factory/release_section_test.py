"""What `release.py section` answers and opens, over a small `origin` and a made-up GitHub (release_test.py). No network.

v0.1.15 is out from a branch of its own, and main never got its section. The pull request, its label's event and what GitHub
says to a second one from the same branch are as it answered on 24 December 2026."""

import contextlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import unittest
from unittest import mock

sys.dont_write_bytecode = True
from release_test import RUN, SECTION, Due, Hub, release
from claim_test import REPO

NAME, OWNER = "claude/changelog-0.1.15", REPO.partition("/")[0]
LINK = f"https://github.com/{REPO}/pull"
TITLE = "Bring 0.1.15's section back to the changelog"
OLDER, ENTRY = "## 0.1.14 (2026-12-23)\n\n- That.\n", "## 0.1.15 (2026-12-23)\n\n- That.\n"
TOP = "# Changelog\n\n## Unreleased\n\n"


class Opens(Hub):
    """GitHub that opens pull requests and puts labels on. `calls` are those that change something. `before` and `after`
    are what happens right before or after GitHub does what such a call asks, and may break it off."""

    def __init__(self):
        super().__init__()
        self.pulls, self.calls = [], []
        self.before = self.after = lambda path: None
        for one in self.lists[f"repos/{REPO}/releases"]:
            one["html_url"] = f"https://github.com/{REPO}/releases/tag/{one['tag_name']}"

    def pull(self, name=NAME, state="open", owner=OWNER, **more):
        number = 70 + len(self.pulls)
        about = {"number": number, "state": state, "html_url": f"{LINK}/{number}", **more}
        self.pulls.append({**about, "head": {"ref": name, "label": f"{owner}:{name}"}})
        self.lists[f"repos/{REPO}/issues/{number}/events"] = [{"event": "referenced"}]
        return number

    def labeled(self, number, label):
        self.lists[f"repos/{REPO}/issues/{number}/events"].append({"event": "labeled", "label": {"name": label}})

    def says(self, argv, status, body, why=""):
        return subprocess.CompletedProcess(argv, int(status >= 400), f"HTTP/2.0 {status} X\r\n\r\n{json.dumps(body)}", why)

    def run(self, argv, **how):
        method, (path, _, query) = argv[4], argv[5].partition("?")
        if self.fails and re.search(self.fails, f"{method} {path}"):
            return subprocess.CompletedProcess(argv, 1, "", "error connecting to api.github.com")
        if method == "GET" and path == f"repos/{REPO}/pulls":
            asked = dict(part.split("=") for part in query.split("&"))
            if "head" in asked:
                assert asked["state"] == "all", query
                return self.says(argv, 200, [one for one in self.pulls if one["head"]["label"] == asked["head"]])
            return self.says(argv, 200, [one for one in self.pulls if one["state"] == asked["state"]])
        if method == "GET":
            return super().run(argv, **how)
        fields = dict(field.split("=", 1) for field in argv[7::2])
        self.before(path)
        if path == f"repos/{REPO}/pulls":
            if any(one["state"] == "open" and one["head"]["ref"] == fields["head"] for one in self.pulls):
                why = f"gh: Validation Failed (HTTP 422)\nA pull request already exists for {OWNER}:{fields['head']}."
                return self.says(argv, 422, {}, why)
            self.calls.append(("open", fields))
            body = self.pulls[self.pull(fields["head"]) - 70]
        else:
            number = int(path.split("/")[4])
            assert path == f"repos/{REPO}/issues/{number}/labels", path
            self.calls.append(("label", number, fields))
            self.labeled(number, fields["labels[]"])
            body = []
        self.after(path)
        return self.says(argv, 201, body)


class Section(Due):
    COMMAND = "section"

    def setUp(self):
        with mock.patch("release_test.Hub", Opens):
            super().setUp()
        self.clone()

    def clone(self):
        shutil.rmtree(self.here, ignore_errors=True)
        self.git("clone", "-q", "--no-tags", f"file://{self.there}", str(self.here))
        os.chdir(self.here)

    def checkout(self):
        # How far main went on since is no part of the checkout.
        return re.sub(r"\n# branch\.ab .*", "", super().checkout())

    def said(self, code, *more, version="0.1.15"):
        before, out = self.checkout(), io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(release.main([REPO, self.COMMAND, version, *more]), code, out.getvalue())
        self.assertEqual(self.checkout(), before)
        return out.getvalue()

    def branches(self):
        return self.git("for-each-ref", "--format=%(refname:short)", "refs/heads/claude").split()

    def opened(self, name=NAME):
        """Which pull requests were opened and labeled, in the order it was done, since the last time it was asked."""
        done = [(call[0], call[1]["head"] if call[0] == "open" else call[1]) for call in self.hub.calls]
        self.hub.calls = []
        return done

    def nothing(self, *branches):
        self.assertEqual((self.hub.calls, self.branches()), ([], list(branches)))

    def file(self, commit=NAME):
        return RUN(["git", "show", f"{commit}:CHANGELOG.md"], cwd=self.there, capture_output=True, check=True).stdout.decode()

    def main_has(self, text):
        self.git("checkout", "-q", "main")
        # As bytes: Python would write another end of line on another system.
        (self.there / "CHANGELOG.md").write_bytes(text.encode())
        self.git("commit", "-q", "-a", "-m", "Change")

    def released(self, text, version="0.1.15"):
        self.git("checkout", "-q", "-B", "out", "main")
        (self.there / "CHANGELOG.md").write_bytes(text.encode())
        self.git("commit", "-q", "-a", "--allow-empty", "-m", "Release")
        self.git("tag", "-f", f"v{version}")
        self.git("checkout", "-q", "main")

    def breaks_off(self, when, at):
        """The call is stopped there, as a run is that was ended. Whoever comes next finds what it left."""

        def stop(path):
            if path.endswith(at):
                raise KeyboardInterrupt

        setattr(self.hub, when, stop)
        with self.assertRaises(KeyboardInterrupt), contextlib.redirect_stdout(io.StringIO()):
            release.main([REPO, self.COMMAND, "0.1.15", "--apply"])
        setattr(self.hub, when, lambda path: None)


class ComesBack(Section):
    def test_by_one_pull_request_that_changes_only_the_changelog(self):
        said = self.said(2, "--apply")
        self.assertEqual(said.splitlines()[-1], f"{LINK}/70 is open, and not merged yet. Look again later.")
        (_, fields), label = self.hub.calls
        self.assertEqual((fields["title"], fields["head"], fields["base"]), (TITLE, NAME, "main"))
        self.assertIn(f"[0.1.15](https://github.com/{REPO}/releases/tag/v0.1.15)", fields["body"])
        self.assertIn("Nothing else changes", fields["body"])
        # The label comes last, alone.
        self.assertEqual(label, ("label", 70, {"labels[]": "needs-qa"}))
        self.assertEqual(self.file(), TOP + ENTRY + "\n" + OLDER)
        self.assertEqual(self.git("diff", "--name-only", "main", NAME), "CHANGELOG.md")
        self.assertEqual(self.git("rev-parse", f"{NAME}^"), self.git("rev-parse", "main"))

    def test_without_apply_it_shows_the_same_and_changes_nothing(self):
        said = self.said(2)
        self.assertIn(f"branch   {NAME}\ntitle    {TITLE}\n", said)
        self.assertIn("\n+## 0.1.15 (2026-12-23)\n+\n+- That.\n+\n ## 0.1.14 (2026-12-23)\n", said)
        self.assertIn("--apply", said.splitlines()[-1])
        self.nothing()

    def test_word_for_word_in_the_order_of_releases_and_the_rest_stays_byte_for_byte(self):
        ours = "## 0.1.15 (2026-12-23)\n\n### Apps\n\n- Å\t“x”  \r\n  ## 0.1.1 (no heading)\n\n\n- Last."
        waits = "- Waits.\n\n\n"
        newer = "## 0.1.16-rc.1 (2026-12-24)\n\n- New.\n\n"
        for before, after in (
            (TOP + waits, OLDER),
            (TOP + newer, OLDER + "\r\n \n"),
            (TOP, "## 0.1.15-rc.1 (2026-12-22)\n\n- Tried.\n\n" + OLDER),
            (TOP + newer.rstrip("\n") + "\n", ""),
        ):
            with self.subTest(before):
                self.released(TOP + ours + "\n\n\n" + OLDER)
                self.main_has(before + after)
                self.git("update-ref", "-d", f"refs/heads/{NAME}")
                self.hub.pulls.clear()
                self.clone()
                self.said(2, "--apply")
                self.assertEqual(self.file(), before + (ours + "\n\n" if after else "\n" + ours + "\n") + after)

    def test_what_nobody_committed_stays_and_no_branch_moves(self):
        self.git("checkout", "-q", "-b", "mine", at=self.here)
        changelog = self.here / "CHANGELOG.md"
        changelog.write_text("staged")
        self.git("add", "-A", at=self.here)
        changelog.write_text("and changed again")
        (self.here / "new.txt").write_text("new")
        (self.here / "sub").mkdir()
        os.chdir(self.here / "sub")
        self.said(2, "--apply")
        self.assertEqual((changelog.read_text(), self.git("show", ":CHANGELOG.md", at=self.here)), ("and changed again", "staged"))
        self.assertEqual(self.file(), TOP + ENTRY + "\n" + OLDER)


class LeftBehind(Section):
    """0.1.16's branch held the recordings of its walk (7d562b7e0), which came to main only as the branch was merged back."""

    FIX, WALK = "bins/fix.rs", ["tools/walk/recorded/walked", "tools/walk/recorded/webhooks.txt"]

    def setUp(self):
        super().setUp()
        self.write({self.FIX: "old", "gone.txt": "x", "same.txt": "x", "mains.txt": "x"})
        self.git("checkout", "-q", "-B", "release/v0.1.15")
        self.git("rm", "-q", "gone.txt")
        (self.there / "CHANGELOG.md").write_text(SECTION)
        self.write({self.FIX: "new", "same.txt": "y", **dict.fromkeys(self.WALK, "0.1.15")})
        self.git("tag", "-f", "v0.1.15")
        self.git("checkout", "-q", "main")
        # What main did by itself since, and what it did as the release did, is not left behind.
        self.write({"mains.txt": "z", "same.txt": "y"})
        self.clone()

    def write(self, files):
        for name, text in files.items():
            (self.there / name).parent.mkdir(parents=True, exist_ok=True)
            (self.there / name).write_text(text)
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "Files")

    def left(self, said):
        return re.findall("^left     ‹(.*)›$", said, re.M)

    def test_the_other_files_of_the_release_are_named_until_main_has_them(self):
        files = [self.FIX, "gone.txt", *self.WALK]
        for more in ((), ("--apply",), ("--apply",)):
            said = self.said(2, *more)
            self.assertEqual(self.left(said), files)
            self.assertIn("Not on main as v0.1.15 has them, more files: 4.", said.splitlines()[-1])
        body = self.hub.calls[0][1]["body"]
        self.assertEqual(re.findall("^- `(.*)`$", body, re.M), files)
        self.assertIn("more files: 4.", body)
        self.assertEqual(self.git("diff", "--name-only", f"{NAME}^", NAME), "CHANGELOG.md")
        # The section alone is not all of it.
        self.git("merge", "-q", NAME)
        said = self.said(0)
        self.assertEqual(self.left(said), files)
        self.assertIn("Not on main as v0.1.15 has them, more files: 4.", said.splitlines()[-1])
        # Merged back, and main goes on from there.
        self.git("merge", "-q", "-X", "ours", "v0.1.15", "-m", "Merge v0.1.15")
        self.write({self.WALK[0]: "0.1.16"})
        said = self.said(0)
        self.assertEqual(self.left(said), [])
        self.assertNotIn("more files", said)

    def test_a_long_list_is_cut_in_the_pull_request_alone(self):
        self.git("checkout", "-q", "release/v0.1.15")
        self.write({f"many/{number:03}": "x" for number in range(100)})
        self.git("tag", "-f", "v0.1.15")
        self.git("checkout", "-q", "main")
        self.assertEqual(len(self.left(self.said(2, "--apply"))), 104)
        body = self.hub.calls[0][1]["body"]
        self.assertEqual(len(re.findall("^- `", body, re.M)), 50)
        self.assertIn("- and 54 more", body)

    def test_a_clone_too_shallow_to_tell_opens_nothing(self):
        shutil.rmtree(self.here)
        self.git("clone", "-q", "--no-tags", "--depth=1", f"file://{self.there}", str(self.here))
        os.chdir(self.here)
        self.assertIn("git fetch --unshallow origin", self.said(1, "--apply"))
        self.nothing()


class NothingToOpen(Section):
    def test_what_is_no_version_or_not_out(self):
        with self.assertRaises(SystemExit) as end, contextlib.redirect_stderr(io.StringIO()):
            release.main([REPO, "section", "v0.1.15", "--apply"])
        self.assertEqual(end.exception.code, 1)
        self.assertIn("v0.1.16 is no release of", self.said(1, "--apply", version="0.1.16"))
        self.assertIn("v0.2.0 is a draft", self.said(1, "--apply", version="0.2.0"))
        self.nothing()

    def test_the_tags_changelog_has_no_section(self):
        self.released(TOP + OLDER)
        self.assertIn("v0.1.15 has no section for 0.1.15", self.said(1, "--apply"))
        self.nothing()

    def test_main_has_it_already_or_in_other_words(self):
        self.main_has(SECTION + "\n" + OLDER)
        self.assertIn("main has it already", self.said(0, "--apply"))
        for other in (SECTION.replace("That", "Else"), SECTION.replace("12-23", "12-24")):
            self.main_has(other)
            self.assertIn("other words", self.said(1, "--apply"))
        self.nothing()


class Again(Section):
    def test_its_pull_request_is_open(self):
        self.said(2, "--apply")
        self.assertEqual(self.opened(), [("open", NAME), ("label", 70)])
        for more in ((), ("--apply",)):
            self.assertIn(f"{LINK}/70 is open", self.said(2, *more).splitlines()[-1])
        self.nothing(NAME)

    def test_a_name_that_was_used_gets_a_number(self):
        # One from a fork is another branch.
        self.hub.pull(owner="stranger")
        self.hub.pull(state="closed")
        self.said(2, "--apply")
        self.hub.pulls[-1]["state"] = "closed"
        self.said(2, "--apply")
        self.assertEqual(self.opened(), [("open", f"{NAME}-2"), ("label", 72), ("open", f"{NAME}-3"), ("label", 73)])
        self.assertIn(f"{LINK}/73 is open", self.said(2, "--apply"))
        self.nothing(f"{NAME}-2", f"{NAME}-3")

    def test_it_broke_off_after_the_branch_and_main_went_on(self):
        self.breaks_off("before", "/pulls")
        self.nothing(NAME)
        tip = self.git("rev-parse", NAME)
        self.merge(12, "Work")
        self.assertIn(f"branch   {NAME}, which is there and changes just this\n", self.said(2))
        self.said(2, "--apply")
        self.assertEqual(self.opened(), [("open", NAME), ("label", 70)])
        self.assertEqual(self.git("rev-parse", NAME), tip)

    def test_it_broke_off_after_the_pull_request(self):
        self.breaks_off("after", "/pulls")
        self.assertEqual(self.opened(), [("open", NAME)])
        self.assertIn("--apply puts needs-qa on it", self.said(2))
        self.nothing(NAME)
        self.said(2, "--apply")
        self.assertEqual(self.opened(), [("label", 70)])

    def test_one_that_has_or_had_a_label_of_the_factory_is_left_alone(self):
        for label, code in (("needs-fix", []), ("review-pass", []), ("hold", []), ("documentation", [("label", 70)])):
            with self.subTest(label):
                self.hub.pulls.clear()
                self.hub.labeled(self.hub.pull(), label)
                self.said(2, "--apply")
                self.assertEqual(self.opened(), code)

    def test_a_branch_that_changes_something_else_is_left_alone(self):
        for changelog, more in ((SECTION, {}), (TOP + ENTRY + "\n" + OLDER, {"more.txt": "x"}), (TOP + OLDER, {})):
            with self.subTest(changelog=changelog, more=more):
                self.git("checkout", "-q", "-B", NAME, "main")
                for name, text in {"CHANGELOG.md": changelog, **more}.items():
                    (self.there / name).write_text(text)
                self.git("add", "-A")
                self.git("commit", "-q", "--allow-empty", "-m", "By hand")
                self.git("checkout", "-q", "main")
                tip = self.git("rev-parse", NAME)
                for apply in ((), ("--apply",)):
                    self.assertIn(f"the branch {NAME} is there", self.said(1, *apply))
                self.nothing(NAME)
                self.assertEqual(self.git("rev-parse", NAME), tip)


class AtTheSameMoment(Section):
    def pushes_first(self, does):
        """Right before this call pushes, another did."""
        git = release.git

        def late(*asked, **how):
            if asked[0] == "push":
                self.assertFalse([part for part in asked if part.startswith(("-f", "--force", "+"))])
                does()
            return git(*asked, **how)

        return mock.patch.object(release, "git", late)

    def branch(self, text):
        # On a newer main, so it is another commit than this call makes.
        self.merge(12, "Work")
        self.git("checkout", "-q", "-b", NAME)
        (self.there / "CHANGELOG.md").write_text(text)
        self.git("commit", "-q", "-a", "-m", TITLE)
        self.git("checkout", "-q", "main")

    def test_the_other_made_the_branch_first(self):
        with self.pushes_first(lambda: self.branch(TOP + ENTRY + "\n" + OLDER)):
            self.said(2, "--apply")
        self.assertEqual(self.opened(), [("open", NAME), ("label", 70)])

    def test_the_other_made_a_branch_that_changes_something_else(self):
        with self.pushes_first(lambda: self.branch(SECTION)):
            self.assertIn(f"the branch {NAME} is there", self.said(1, "--apply"))
        self.nothing(NAME)

    def test_the_other_opened_its_pull_request_first(self):
        self.hub.before = lambda path: path.endswith("/pulls") and self.hub.labeled(self.hub.pull(), "needs-qa")
        self.assertIn(f"{LINK}/70 is open", self.said(2, "--apply").splitlines()[-1])
        self.assertEqual((self.opened(), len(self.hub.pulls)), ([], 1))


class NoAnswer(Section):
    def test_github_does_not_answer(self):
        for fails, left in (("GET .*/releases", []), ("GET .*/pulls", []), ("POST .*/pulls", [NAME])):
            with self.subTest(fails):
                self.hub.fails = fails
                self.assertIn("It could not go on: GitHub did not answer", self.said(1, "--apply"))
                self.nothing(*left)

    def test_the_label_is_put_on_by_the_next_call(self):
        for fails in ("GET .*/events", "POST .*/labels"):
            self.hub.fails = fails
            said = self.said(1, "--apply")
            self.assertIn(f"{LINK}/70 is open, and needs-qa may be missing", said)
        self.hub.fails = None
        self.said(2, "--apply")
        self.assertEqual(self.opened(), [("open", NAME), ("label", 70)])

    def test_origin_does_not_answer_or_refuses_the_push(self):
        hook = self.there / ".git/hooks/pre-receive"
        hook.parent.mkdir(exist_ok=True)
        hook.write_text("#!/bin/sh\necho not today >&2\nexit 1\n")
        hook.chmod(0o755)
        self.assertRegex(self.said(1, "--apply"), "git push ended with 1: .*not today")
        self.nothing()
        self.there.rename(self.there.with_name("gone"))
        self.assertIn("It could not go on: git fetch ended with 128", self.said(1, "--apply"))
        self.there.with_name("gone").rename(self.there)


if __name__ == "__main__":
    unittest.main()
