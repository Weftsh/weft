"""What pictures.py makes of a folder of pictures, and what it refuses. No network, and no real pictures: it only
compares their bytes."""

import contextlib
import html
import io
import json
import pathlib
import re
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True
import pictures

COMMIT = "0123456789abcdef0123456789abcdef01234567"


class Asked(unittest.TestCase):
    def setUp(self):
        made = tempfile.TemporaryDirectory()
        self.addCleanup(made.cleanup)
        self.dir = pathlib.Path(made.name).resolve()

    def put(self, **named):
        """One picture for each name, with what is in it."""
        for name, inside in named.items():
            (self.dir / f"{name}.png").write_text(inside)

    def ask(self, title="Say it plainly", number="7", commit=COMMIT, folder=None):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = pictures.main([str(folder or self.dir), number, commit, title])
        lines = out.getvalue().splitlines()
        self.assertEqual(code, 1 if lines[-1].startswith("error ") else 0, lines)
        return lines

    def refused(self, says, **asked):
        """The one line it answers, and that it wrote nothing."""
        before = sorted(self.dir.rglob("*"))
        lines = self.ask(**asked)
        self.assertEqual(len(lines), 1, lines)
        self.assertRegex(lines[0], f"^error .*{says}")
        self.assertEqual(sorted(self.dir.rglob("*")), before)
        return lines[0]

    def page(self):
        return (self.dir / "index.html").read_text(encoding="utf-8")


class Made(Asked):
    def test_every_picture_is_on_the_page_under_its_screen_state_width_and_side(self):
        self.put(
            home__empty__1280__before="a", home__empty__1280__after="b", home__empty__375__after="c",
            home__empty__1280__compare="d",
        )  # fmt: skip
        self.ask()
        page = self.page()
        self.assertIn('<section id="home"><h2>Home</h2><h3>Empty</h3><div class="row w1280">', page)
        shown = re.findall(r'<figcaption>([^<]+)</figcaption><button aria-label="([^"]+)"><img src="([^"]+)"', page)
        self.assertEqual(
            shown,
            [
                ("Before", "Enlarge: Home, Empty, 1280, Before", "home__empty__1280__before.png"),
                ("After", "Enlarge: Home, Empty, 1280, After", "home__empty__1280__after.png"),
                ("To compare with", "Enlarge: Home, Empty, 1280, To compare with", "home__empty__1280__compare.png"),
                ("After", "Enlarge: Home, Empty, 375, After", "home__empty__375__after.png"),
            ],
        )
        self.assertIn('pull/7">Pull request #7</a>, commit 0123456. 4 pictures.', page)

    def test_it_prints_the_files_to_publish_and_then_what_to_do(self):
        self.put(home__empty__375__before="a", home__empty__375__after="b")
        *_, files, last = self.ask()
        names = ["index.html", "pictures.json", "home__empty__375__before.png", "home__empty__375__after.png"]
        self.assertEqual(json.loads(files), [{"as": name, "path": str(self.dir / name)} for name in names])
        self.assertRegex(last, r"^made .*index\.html with 2 pictures; 0 pairs left out.*publish the 4 files")

    def test_pairs_that_are_the_same_are_left_out_and_counted(self):
        self.put(home__empty__1280__before="a", home__empty__1280__after="a")
        self.put(home__empty__375__before="a", home__empty__375__after="b")
        *_, files, last = self.ask()
        self.assertNotIn("home__empty__1280", files)
        self.assertNotIn("home__empty__1280", self.page())
        self.assertIn("<li>home, empty, 1280</li>", self.page())
        self.assertIn("with 2 pictures; 1 pair left out", last)
        kept = json.loads((self.dir / "pictures.json").read_text())
        self.assertEqual((kept["pr"], kept["commit"], kept["same"]), (7, COMMIT, ["home, empty, 1280"]))
        self.assertEqual([one["side"] for one in kept["pictures"]], ["before", "after"])

    def test_a_second_run_does_not_take_its_own_page_for_a_picture(self):
        self.put(home__empty__375__after="a")
        self.assertEqual(self.ask(), self.ask())


class Title(Asked):
    def shown(self, title):
        self.put(home__empty__375__after="a")
        self.ask(title=title)
        heading = re.search(r"<h1>(.*?)</h1>", self.page(), re.DOTALL)[1]
        self.assertNotRegex(heading, "[<>\"']")
        self.assertEqual(self.page().count("<section "), 1)
        return html.unescape(heading)

    def test_markup_and_quotes_show_as_text(self):
        for title in (
            "<script>alert(1)</script>",
            "Q&A &amp; more",
            "say \"no\" and 'yes'",
            r"a \1 back\slash",
            "å → 你",
        ):
            with self.subTest(title=title):
                self.assertEqual(self.shown(title), title)

    def test_the_words_the_page_is_filled_in_by_show_as_text(self):
        for title in ("The BODY of a PR", "TITLE NAV COUNT SHA"):
            with self.subTest(title=title):
                self.assertEqual(self.shown(title), title)


class Refused(Asked):
    def test_a_name_of_another_form_is_named_with_the_right_form(self):
        self.put(home__empty__375__after="a", home="b", home__empty__800__after="c", Shop__empty__375__after="d")
        (self.dir / "index.html.png").write_text("e")
        said = self.refused("screen__state__width__side.png")
        for name in ("home.png", "home__empty__800__after.png", "Shop__empty__375__after.png", "index.html.png"):
            self.assertIn(name, said)
        self.assertNotIn(" home__empty__375__after.png", said)

    def test_a_folder_in_a_git_checkout_is_refused_however_it_is_reached(self):
        inside = self.dir / "checkout" / "docs" / "shots"
        inside.mkdir(parents=True)
        (inside / "home__empty__375__after.png").write_text("a")
        (self.dir / "link").symlink_to(inside)
        # A worktree has a file where a clone has a folder.
        for git in ("clone", "worktree"):
            at = self.dir / "checkout" / ".git"
            at.mkdir() if git == "clone" else at.write_text("gitdir: elsewhere\n")
            for folder in (inside, self.dir / "link"):
                with self.subTest(git=git, folder=folder.name):
                    self.refused("git checkout.*outside", folder=folder)
            at.rmdir() if git == "clone" else at.unlink()

    def test_a_folder_that_is_not_there_or_holds_no_picture(self):
        self.refused("is not a folder", folder=self.dir / "nowhere")
        self.refused("no pictures in")

    def test_a_number_or_a_commit_that_is_none(self):
        self.put(home__empty__375__after="a")
        self.refused("not the number of a pull request", number="#7")
        self.refused("not a commit", commit="main")

    def test_a_file_that_cannot_be_read_or_written(self):
        self.put(home__empty__375__after="a")
        (self.dir / "index.html").mkdir()
        self.refused("index.html")


class Help(unittest.TestCase):
    def test_it_says_what_it_is_for_and_names_every_answer(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out), self.assertRaises(SystemExit):
            pictures.main(["--help"])
        for word in ("made", "error", "screen__state__width__side.png", "1280", "compare", "outside"):
            self.assertIn(word, out.getvalue())


if __name__ == "__main__":
    unittest.main()
