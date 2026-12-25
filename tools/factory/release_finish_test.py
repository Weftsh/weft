"""What `release.py finish` answers and writes, over small git repositories and a made-up GitHub (release_test.py). No network.

An issue, a comment, a deleted issue and what GitHub says to whoever writes too much at once are as its documentation has
them. The link of a pull request asked for as an issue ends in /pull/<number>, as it answered on 25 December 2026."""

import contextlib
import io
import itertools
import json
import os
import re
import subprocess
import sys
import unittest
from unittest import mock

sys.dont_write_bytecode = True
import release_contents_test
from release_contents_test import Contents, WithPulls
from release_test import SECTION, release
from claim_test import REPO

LINK = f"https://github.com/{REPO}"
OUT = f"{LINK}/releases/tag/v0.1.16"
TOLD = f"Released in v0.1.16: {OUT}\n\n— Duet"
AT = f"repos/{REPO}/issues"


class Comments(WithPulls):
    """GitHub that takes comments from `me`, and stops after `takes` of them."""

    def __init__(self):
        super().__init__()
        self.issues, self.me, self.takes, self.written = {}, "Factory", 1000, []
        # What another call does right before a comment of this one is there, and right after: by the issue's number.
        self.before, self.after, self.ids = {}, {}, itertools.count(1)

    def pull(self, number, head, merged=None, body=None, **more):
        super().pull(number, head, merged, body=body, **more)

    def says(self, number, *words, **more):
        super().says(number, *words, **more)
        for comment in self.lists[f"{AT}/{number}/comments"]:
            comment.setdefault("id", next(self.ids))

    def closed(self, *numbers, state="closed", link=LINK, kind="issues"):
        for number in numbers:
            about = {"number": number, "title": f"Fault {number}", "html_url": f"{link}/{kind}/{number}"}
            self.issues[number] = {**about, "state": state}
            self.lists.setdefault(f"{AT}/{number}/comments", [])

    def answer(self, argv, status, body, why=""):
        return subprocess.CompletedProcess(argv, int(status >= 400), f"HTTP/2.0 {status} X\r\n\r\n{json.dumps(body)}", why)

    def run(self, argv, **how):
        if argv[0] == "git":
            return super().run(argv, **how)
        path = argv[5].partition("?")[0]
        if argv[4] == "DELETE":
            if self.fails and re.search(self.fails, path):
                return self.answer(argv, 502, {}, "gh: Bad Gateway (HTTP 502)")
            for number in self.issues:
                there = self.lists[f"{AT}/{number}/comments"]
                there[:] = [comment for comment in there if path != f"{AT}/comments/{comment['id']}"]
            return subprocess.CompletedProcess(argv, 0, "HTTP/2.0 204 No Content\r\n\r\n", "")
        if argv[4] == "POST":
            number = int(re.fullmatch(rf"{AT}/(\d+)/comments", path)[1])
            if len(self.written) >= self.takes:
                return self.answer(argv, 403, {}, "gh: You have exceeded a secondary rate limit (HTTP 403)")
            self.before.pop(number, lambda: None)()
            self.written.append(number)
            body = {"id": next(self.ids), "user": {"login": self.me}, "body": argv[7].removeprefix("body="), "html_url": f"{LINK}/issues/{number}#1"}
            self.lists[path].append(body)
            self.after.pop(number, lambda: None)()
            return self.answer(argv, 201, body)
        asked = re.fullmatch(rf"{AT}/(\d+)", path)
        if asked and not (self.fails and re.search(self.fails, path)):
            issue = self.issues.get(int(asked[1]))
            if issue == "deleted":
                return self.answer(argv, 410, {}, "gh: This issue was deleted (HTTP 410)")
            return self.answer(argv, 200, issue) if issue else self.answer(argv, 404, {}, "gh: Not Found (HTTP 404)")
        return super().run(argv, **how)


class Finish(Contents):
    """v0.1.16 is out from its branch. #10 is in it, and #11 where a test merges it."""

    def setUp(self):
        with mock.patch.object(release_contents_test, "WithPulls", Comments):
            super().setUp()
        # Of release.py alone: subprocess waits by the same function.
        clock = mock.patch.object(release, "time")
        self.slept = clock.start().sleep
        self.addCleanup(clock.stop)
        self.hub.closed(1, 2, 3)

    def out(self, section=True, **more):
        """The release is made from main as it is now, and main has its section or not."""
        self.section()
        self.git("tag", "v0.1.16")
        about = {"tag_name": "v0.1.16", "draft": False, "published_at": "x", "html_url": OUT, **more}
        self.hub.lists[f"repos/{REPO}/releases"].insert(0, about)
        self.git("checkout", "-q", "main")
        if section:
            self.commit("Bring the section back", SECTION.replace("0.1.15", "0.1.16"))
        self.clone()

    def checkout(self):
        # How far main went on since is no part of the checkout.
        return re.sub(r"\n# branch\.ab .*", "", super().checkout())

    def finish(self, code, *more, version="0.1.16"):
        before, out = self.checkout(), io.StringIO()
        os.chdir(self.here)
        with contextlib.redirect_stdout(out):
            self.assertEqual(release.main([REPO, "finish", version, *more]), code, out.getvalue())
        self.assertEqual(self.checkout(), before)
        return out.getvalue()

    def wrote(self, *numbers):
        self.assertEqual(self.hub.written, list(numbers))
        self.hub.written = []

    def closes(self, body):
        self.hub.pulls[0]["body"] = body


class AnIssue(Finish):
    def test_gets_one_comment_and_a_second_call_adds_none(self):
        self.closes("Closes #1\r\n\r\nFixes #2")
        self.merged(11, body="This one resolves #2 too")
        self.out()
        said = self.finish(2)
        self.assertEqual(re.findall("(?m)^would .*", said), [f"would    comment on #{n} ‹Fault {n}›" for n in (1, 2)])
        self.assertRegex(said.splitlines()[-1], "^Nothing was written: 0 of 2 comments are there, and 2 are missing.* --apply")
        self.wrote()
        said = self.finish(0, "--apply")
        self.assertEqual([c["body"] for c in self.hub.lists[f"{AT}/1/comments"]], [TOLD])
        self.assertIn(f"told     #1: {LINK}/issues/1#1\n", said)
        self.assertRegex(said.splitlines()[-1], "^All 2 issues ")
        self.wrote(1, 2)
        self.slept.assert_called_once_with(1)
        self.finish(0, "--apply")
        self.finish(0)
        self.wrote()

    def test_is_named_in_any_of_githubs_forms(self):
        words = "close closes closed fix fixes fixed resolve resolves resolved".split()
        forms = [form for word in words for form in (f"{word} #", f"{word.upper()}: #")]
        forms += [f"Closes {REPO}#", f"closes: {REPO.upper()}#", f"Fixes {LINK}/issues/"]
        numbers = range(100, 100 + len(forms))
        self.hub.closed(*numbers)
        self.closes("\n".join(f"- It {form}{number}." for form, number in zip(forms, numbers)))
        self.out()
        self.finish(0, "--apply")
        self.wrote(*numbers)

    def test_of_another_repository_or_that_is_open_or_a_pull_request_or_gone_gets_none(self):
        self.hub.closed(4, state="open")
        self.hub.closed(5, kind="pull")
        self.hub.closed(6, link="https://github.com/x/moved")
        self.hub.issues[7] = "deleted"
        named = "x/other#1, closes https://github.com/x/other/issues/2, closes #4, closes #5, closes #6, closes #7, closes #8"
        self.closes(f"Closes {named}")
        self.out()
        self.assertIn("closed no issue", self.finish(0, "--apply"))
        self.wrote()

    def test_that_the_text_does_not_say_it_closes_gets_none(self):
        self.closes(
            "Part of #1, encloses #1, closes 1, fixing #1. It closes\n\n#1 <!-- Closes #1\n--> `Closes #1` closes `x` #1\n\n"
            "```md\nCloses #1\n```\n\nCloses #2\n\n~~~\nCloses #3"
        )
        self.hub.pulls[0]["title"] = "Closes #3"
        self.hub.says(10, "Closes #3")
        self.out()
        self.finish(0, "--apply")
        self.wrote(2)

    def test_has_the_comment_only_when_the_factory_wrote_it_for_this_version(self):
        self.closes("Closes #1, closes #2, closes #3")
        self.hub.says(1, TOLD, by="factory")
        self.hub.says(2, TOLD, by="somebody")
        for other in ("0.1.1", "0.1.160", "0.1.16-rc.1", "0.1.15"):
            self.hub.says(3, TOLD.replace("0.1.16", other))
        self.hub.says(3, f"> {TOLD}")
        self.hub.lists[f"{AT}/3/comments"].append({"user": None, "body": TOLD})
        self.out()
        self.finish(0, "--apply")
        self.wrote(2, 3)


    def test_has_the_comment_too_when_the_releaser_wrote_it_by_hand(self):
        # As it stands on what 0.1.14 to 0.1.18 closed.
        self.closes("Closes #1, closes #2")
        self.hub.says(1, f"Released in [0.1.16]({OUT}).\n\n— Duet, Releaser")
        self.hub.says(2, f"Released in [0.1.15]({OUT}).\n\n— Duet, Releaser", "Released in [0.1.16-rc.1](x)")
        self.out()
        self.finish(0, "--apply")
        self.wrote(2)

    def test_is_named_after_code_in_a_line_that_is_no_block(self):
        self.closes("```release.py``` does it\n\nCloses #1\n\n``x `Closes #2` y``\n\n```md\nCloses #3\n```")
        self.out()
        self.finish(0, "--apply")
        self.wrote(1)


class AtTheSameMoment(Finish):
    """Another call writes the comments too (specs/tla/ReleaseFinish.tla)."""

    def setUp(self):
        super().setUp()
        self.closes("Closes #1, closes #2, closes #3")
        self.out()

    def another(self, *numbers):
        return lambda: [self.hub.says(number, TOLD) for number in numbers]

    def counts(self):
        return [len(self.hub.lists[f"{AT}/{number}/comments"]) for number in (1, 2, 3)]

    def test_what_it_wrote_meanwhile_is_not_written_again(self):
        self.hub.before[1] = self.another(2, 3)
        self.assertRegex(self.finish(0, "--apply").splitlines()[-1], "^All 3 issues ")
        self.wrote(1)
        self.assertEqual(self.counts(), [1, 1, 1])

    def test_the_one_that_was_second_on_an_issue_deletes_its_own_and_stops(self):
        self.hub.before[2] = self.another(2)
        said = self.finish(1, "--apply")
        self.assertNotIn("told     #2", said)
        self.assertRegex(said.splitlines()[-1], "^Another call .*: 2 of 3 comments are there, and 1 are missing")
        self.wrote(1, 2)
        self.assertEqual(self.counts(), [1, 1, 0])
        self.finish(0, "--apply")
        self.wrote(3)

    def test_the_one_that_was_first_goes_on(self):
        self.hub.after[1] = self.another(1)
        self.finish(0, "--apply")
        self.wrote(1, 2, 3)
        self.assertEqual(self.hub.lists[f"{AT}/1/comments"][0]["html_url"], f"{LINK}/issues/1#1")

    def test_second_on_the_last_one_leaves_nothing_to_do(self):
        self.hub.before[3] = self.another(3)
        self.assertRegex(self.finish(0, "--apply").splitlines()[-1], "^All 3 issues ")
        self.assertEqual(self.counts(), [1, 1, 1])

    def test_it_names_its_own_when_github_does_not_delete_it(self):
        self.hub.before[1] = self.another(1)
        self.hub.fails = "/issues/comments/"
        self.assertRegex(self.finish(1, "--apply").splitlines()[-1], f"Delete {LINK}/issues/1#1 by hand")

    def test_what_it_wrote_is_counted_when_it_breaks_off_right_after(self):
        def fails():
            self.hub.fails = "/issues/1/comments$"

        self.hub.after[1] = fails
        self.assertRegex(self.finish(1, "--apply").splitlines()[-1], "^It broke off: 1 of 3 comments .* 2 are missing")
        self.wrote(1)


class ThePullRequests(Finish):
    def test_are_those_in_the_release_also_inside_another(self):
        self.git("checkout", "-q", "-b", "inner")
        self.hub.pull(12, self.commit("Inner"), body="Closes #1")
        self.git("checkout", "-q", "-b", "outer", "main")
        self.git("merge", "-q", "--no-ff", "inner", "-m", "Land the inner one")
        self.git("checkout", "-q", "main")
        self.merge(13, branch="outer")
        self.known(13)
        self.hub.pull(9, self.old, self.old, body="Closes #2")
        self.out()
        self.merged(14, body="Closes #3")
        self.git("checkout", "-q", "release/v0.1.16")
        # What somebody merged into the branch after it was released is not in what is out.
        self.git("merge", "-q", "-X", "ours", "--no-ff", "main", "-m", "Merge main")
        self.git("checkout", "-q", "main")
        self.finish(0, "--apply")
        self.wrote(1)


class TheSection(Finish):
    def last(self, *more):
        return self.finish(2, *more).splitlines()[-1]

    def test_that_is_not_on_main_keeps_no_comment_back_and_is_said_last(self):
        self.closes("Closes #1")
        self.out(section=False)
        self.assertIn("--apply", self.last())
        needs = r"has to come to main by a pull request \(step 12 of docs/working/flow\.md\)"
        for written in ([1], []):
            self.assertRegex(self.last("--apply"), f"^All 1 issues .*{needs}")
            self.wrote(*written)
        self.assertRegex(self.last(), needs)
        self.closes(None)
        self.assertRegex(self.last("--apply"), f"closed no issue.*{needs}")


class BrokenOff(Finish):
    def test_it_says_how_many_are_missing_and_the_next_call_writes_those(self):
        self.closes("Closes #1, closes #2, closes #3")
        self.out()
        self.hub.takes = 1
        said = self.finish(1, "--apply").splitlines()[-1]
        self.assertRegex(said, "^It broke off: 1 of 3 comments are there, and 2 are missing.*secondary rate limit")
        self.wrote(1)
        self.hub.takes = 1000
        self.finish(0, "--apply")
        self.wrote(2, 3)

    def test_nothing_is_written_when_github_does_not_answer_what_is_read(self):
        self.closes("Closes #1, closes #2")
        self.out()
        for path in ("/releases$", "/pulls$", "/issues/2$", "/issues/2/comments$"):
            with self.subTest(path=path):
                self.hub.fails = path
                self.assertRegex(self.finish(1, "--apply"), "It could not go on: GitHub did not answer GET ")
                self.wrote()

    def test_as_another_account_it_stops_after_the_first(self):
        self.closes("Closes #1, closes #2")
        self.out()
        self.hub.me = "Other"
        said = self.finish(1, "--apply").splitlines()[-1]
        self.assertIn("FACTORY_ACCOUNT is factory, and gh acts as Other", said)
        self.assertIn(f"{LINK}/issues/1#1", said)
        self.wrote(1)


class NotOut(Finish):
    def refused(self, why, **how):
        self.assertRegex(self.finish(1, "--apply", **how), why)
        self.wrote()

    def test_it_is_refused(self):
        self.closes("Closes #1")
        self.out(draft=True)
        self.refused("v0.1.16 is a draft")
        self.refused("v0.1.17 is no release of", version="0.1.17")
        self.refused("no release below 0.1.9 is out", version="0.1.9")
        self.hub.lists[f"repos/{REPO}/releases"][0]["draft"] = False
        os.environ["FACTORY_ACCOUNT"] = " "
        self.refused("FACTORY_ACCOUNT is not set")
        os.environ["FACTORY_ACCOUNT"] = "factory"
        self.git("branch", "-D", "release/v0.1.16")
        self.refused("couldn't find remote ref refs/heads/release/v0.1.16")

    def test_what_is_no_version(self):
        for version in ("v0.1.16", "0.1", "0.1.16\n"):
            with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as ended:
                release.main([REPO, "finish", version, "--apply"])
            self.assertEqual(ended.exception.code, 1)
        self.wrote()


# Those of release_contents_test.py run there.
del Contents

if __name__ == "__main__":
    unittest.main()
