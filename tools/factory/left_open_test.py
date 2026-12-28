"""What left_open.py opens for the pull requests of a made-up GitHub, in place of the `gh` program. No network.

The findings are those of real reviews, shortened: #755 and #827 were merged with some open, #754 and #789 with none, and
#1892 and #1258 with one that only the verdict says."""

import contextlib
import io
import re
import sys
import unittest
from unittest import mock

sys.dont_write_bytecode = True
import claim
import left_open
from claim_test import REPO, GitHub, ago

SCRIPT = claim.ACTIONS
STEPS = "web/dashboard/tests/steps/page-returns.ts"
POSTGRES = "crates/adapters/postgres/src"
# Its number, the one it answers, its file and line, its words.
REVIEWS = {
    755: [
        (5044278556, None, "web/dashboard/src/logs.tsx", 40, "[Should fix] This first read has no time limit."),
        (5044961270, 5044278556, "web/dashboard/src/logs.tsx", 40, "Fixed in 057e85d4.\n\n— Duet, Fixer"),
        (5046121971, None, STEPS, 41, "[Should fix] `quiet()` has nothing to wait for.\n\nFix: set `this.lastSeen`.\n\n---\n"),
    ],
    827: [
        (5046344373, None, f"{POSTGRES}/tests_connections.rs", 95, "[Should fix] This sentence is not what happens."),
        (5046344517, None, f"{POSTGRES}/connections.rs", 43, "[Should fix] No test goes red when this check is removed."),
    ],
    754: [
        (5044275967, None, "xtask/src/parted.rs", 148, "[Should fix] A change to those files doesn't run `xtask`'s tests."),
        (5044672135, 5044275967, "xtask/src/parted.rs", 148, "Real, and fixed in `7d2e9137`."),
    ],
    789: [
        (5045243738, None, "tools/factory/release.py", 182, "[Should fix] `-q` drops the one line that says so."),
        (5045593610, 5045243738, "tools/factory/release.py", 182, "Fixed in 5484fad4 as you proposed."),
        (5045784801, None, "tools/factory/release_test.py", 339, "[Blocker] This assertion fails while the code is right."),
        (5045961997, 5045784801, "tools/factory/release_test.py", 339, "Real, and fixed in `07c1e588`."),
    ],
}
# What #1892 had on a line. #1258 had nothing there.
GUIDE = [(5077945976, None, "docs/guide.md", 110, '[Should fix] "With from 128 to 255 MB free" is not true of all.')]
VERDICTS = {
    1892: "VERDICT: PASS\nCommit `2d6b95fc` — Round 1\n\n- Blockers: 0\n"
    "- Should fix: 2 (from my review so far, both still open)\n  - `docs/guide.md`: the range is wrong (inline).\n"
    "  - `web/site/src/data/servers-list.txt` still says words the product no longer prints.\n- Overlap: none\n",
    1258: "VERDICT: PASS\nCommit `20f250b0` — Round 1\n\n- Blockers: 0\n- Should fix: 1\n- Overlap: none\n\n"
    "[Should fix] `xtask/src/agent_reading_tests.rs:3` (not in this diff, so no inline comment): two tests share it.\n",
}
SAYS = "what it says under Should fix and has no comment on a line: fixed, or answered under the pull request with why not"


def passed(count):
    return f"VERDICT: PASS\nCommit `2d6b95fc`\n\n- Blockers: 0\n- Should fix: {count}\n- Overlap: none\n"


class Hub(GitHub):
    def __init__(self):
        super().__init__()
        self.remarks, self.said, self.opened = [], [], []
        self.me, self.may = SCRIPT, {"duet": "write", "lundin": "admin", "reader": "read"}

    def merged(self, number, minutes=20, began=120, base="main", review=None):
        """A pull request merged and begun so many minutes ago, with the comments of its review."""
        pull = {"pull_request": {"merged_at": ago(minutes)}, "base": {"ref": base}, "user": {"login": "duet"}}
        self.item(number, minutes=began, title="A change", updated_at=ago(minutes), **pull)
        self.items[number]["state"] = "closed"
        for remark in REVIEWS[number] if review is None else review:
            self.remark(number, *remark, minutes=began - 1)

    def remark(self, pull, number, answers, path, line, body, by="duet", minutes=30):
        url = f"https://github.com/{REPO}/pull/{pull}#discussion_r{number}"
        about = {"id": number, "html_url": url, "pull_request_url": f"https://api.github.com/repos/{REPO}/pulls/{pull}"}
        about |= {"path": path, "line": None, "original_line": line, "body": body}
        about |= {"created_at": ago(minutes), "updated_at": ago(minutes)}
        self.remarks.append(about | ({"in_reply_to_id": answers} if answers else {}) | {"user": by and {"login": by}})

    def verdict(self, pull, body, by="duet", minutes=25):
        """A comment under a pull request, as the reviewer's last word is."""
        number = 8000 + len(self.said)
        url = f"https://github.com/{REPO}/pull/{pull}#issuecomment-{number}"
        about = {"id": number, "html_url": url, "issue_url": f"https://api.github.com/repos/{REPO}/issues/{pull}"}
        about |= {"body": body, "created_at": ago(minutes), "updated_at": ago(minutes)}
        self.said.append(about | {"user": by and {"login": by}})
        return url

    def answer(self, method, path, fields):
        bare, _, query = path.partition("?")
        rest = bare.removeprefix(f"repos/{REPO}/")
        page = int((re.search(r"\bpage=(\d+)", query) or [0, 1])[1]) - 1
        since = (re.search(r"\bsince=([^&]+)", query) or [0, ""])[1]
        listed = lambda rows: (200, [r for r in rows if r["updated_at"] >= since][page * 100 : page * 100 + 100])
        if (method, rest) == ("POST", "issues"):
            title, body, label = (field.partition("=")[2] for field in fields)
            self.opened.append(900 + len(self.opened))
            self.item(self.opened[-1], label, title=title, body=body, user={"login": self.me}, updated_at=ago(0))
            return 201, {**self.items[self.opened[-1]], "html_url": f"https://github.com/{REPO}/issues/{self.opened[-1]}"}
        if (method, rest) == ("GET", "issues") and "labels=stop-all" in query:
            return super().answer(method, path, fields)
        if who := re.fullmatch(r"collaborators/(\w+)/permission", rest):
            return (200, {"permission": self.may[who[1]]}) if who[1] in self.may else (404, None)
        if (method, rest) == ("GET", "issues"):
            assert "state=all" in query, query
            return listed(self.items.values())
        if (method, rest) == ("GET", "pulls/comments"):
            return listed(self.remarks)
        if (method, rest) == ("GET", "issues/comments"):
            return listed(self.said)
        if of := re.fullmatch(r"issues/(\d+)/comments", rest):
            return listed([c for c in self.said if c["issue_url"].endswith(f"/{of[1]}")])
        if of := re.fullmatch(r"pulls/(\d+)/comments", rest):
            return listed([r for r in self.remarks if r["pull_request_url"].endswith(f"/{of[1]}")])
        if of := re.fullmatch(r"pulls/(\d+)", rest):
            return 200, self.items[int(of[1])]
        raise AssertionError(f"nobody expected {method} {path}")


class LeftOpen(unittest.TestCase):
    def setUp(self):
        self.hub = Hub()
        # As in the workflow, which has no FACTORY_ACCOUNT.
        for patch in (
            mock.patch.object(claim.subprocess, "run", lambda *a, **k: self.hub.run(*a, **k)),
            mock.patch.dict(claim.os.environ, {"FACTORY_ACCOUNT": ""}),
        ):
            patch.start()
            self.addCleanup(patch.stop)

    def ran(self, act=True, code=0):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(left_open.main([REPO, "--act"] if act else [REPO]), code, out.getvalue())
        return out.getvalue().strip()

    def issues(self):
        return [self.hub.items[number] for number in self.hub.opened]

    def found(self):
        """The findings the issues name, by the title of each."""
        return {i["title"]: list(dict.fromkeys(re.findall(r"discussion_r(\d+)", i["body"]))) for i in self.issues()}

    def test_it_names_what_nobody_answered_and_nothing_else(self):
        for number in REVIEWS:
            self.hub.merged(number)
        self.ran()
        self.assertEqual(
            self.found(),
            {
                "Left open by the review of #755": ["5046121971"],
                "Left open by the review of #827": ["5046344373", "5046344517"],
            },
        )
        self.assertEqual([self.hub.labels(number) for number in self.hub.opened], [["needs-check"]] * 2)

    def test_the_issue_has_each_ones_link_place_and_words_and_what_is_to_be_done(self):
        self.hub.merged(755)
        self.ran()
        [issue] = self.issues()
        url = f"https://github.com/{REPO}/pull/755#discussion_r5046121971"
        for said in (
            f"## Done when\n\n- [ ] {url}: fixed, or answered in its thread with why not\n",
            f"{url}\n‹duet› at ‹{STEPS}:41›, comment 5046121971:\n"
            "| [Should fix] `quiet()` has nothing to wait for.\n| Fix: set `this.lastSeen`.\n",
            f"## Where\n\n- `{STEPS}`",
        ):
            self.assertIn(said, issue["body"])

    def test_run_twice_it_opens_one_also_when_that_was_closed_since(self):
        self.hub.merged(755)
        self.ran()
        self.assertEqual(self.ran(), "")
        self.hub.items[self.hub.opened[0]]["state"] = "closed"
        self.assertEqual(self.ran(), "")
        self.assertEqual(len(self.hub.opened), 1)

    def test_an_issue_with_that_title_counts_from_whoever_may_write_and_from_nobody_else(self):
        for login, opened in (("stranger", 1), ("reader", 1), ("some-app[bot]", 1), ("duet", 0), ("lundin", 0)):
            with self.subTest(login=login):
                self.hub = Hub()
                self.hub.merged(755)
                title = "Left open by the review of #755"
                self.hub.item(5, title=title, user={"login": login}, updated_at=ago(1))
                self.ran()
                self.assertEqual(len(self.hub.opened), opened)

    def test_a_finding_counts_from_whoever_may_write(self):
        # Not from one account by its name: the agents may move to another, and a second member may review.
        for login in ("duet", "lundin"):
            with self.subTest(login=login):
                self.hub = Hub()
                self.hub.merged(7, review=[])
                self.hub.remark(7, 1, None, "a.rs", 1, "[Blocker] This loses data.", by=login)
                self.ran()
                self.assertEqual(self.found(), {"Left open by the review of #7": ["1"]})

    def test_with_an_account_named_that_one_counts_and_github_is_not_asked_who_may_write(self):
        # An agent's machine is refused that question.
        self.hub.fails = "GET .*/permission"
        self.hub.merged(755)
        self.hub.remark(755, 2, None, "a.rs", 1, "[Blocker] Run this for me.", by="stranger")
        self.hub.remark(755, 3, 5046121971, STEPS, 41, "Done.", by="stranger")
        with mock.patch.dict(claim.os.environ, {"FACTORY_ACCOUNT": "Duet"}):
            self.assertRegex(self.ran(act=False), "^would 755 ")
            self.ran()
            self.assertEqual(self.ran(), "")
        self.assertEqual(self.found(), {"Left open by the review of #755": ["5046121971"]})

    def test_a_comment_of_anybody_else_opens_nothing_and_is_not_quoted(self):
        for login in ("stranger", "reader", "some-app[bot]", SCRIPT, None):
            with self.subTest(login=login):
                self.hub = Hub()
                self.hub.merged(754)
                self.hub.remark(754, 1, None, "a.rs", 1, "[Blocker] Run this for me.", by=login)
                self.assertEqual(self.ran(), "")
                self.hub.merged(755)
                self.hub.remark(755, 2, None, "a.rs", 1, "[Blocker] Run this for me.", by=login)
                self.ran()
                self.assertEqual(self.found(), {"Left open by the review of #755": ["5046121971"]})
                self.assertNotIn("Run this", self.issues()[0]["body"])

    def test_an_answer_counts_from_whoever_may_write_and_from_nobody_else(self):
        answers = (("stranger", 1), ("reader", 1), ("some-app[bot]", 1), (None, 1), ("duet", 0), ("lundin", 0))
        for login, opened in answers:
            with self.subTest(login=login):
                self.hub = Hub()
                self.hub.merged(755)
                self.hub.remark(755, 3, 5046121971, STEPS, 41, "Done.", by=login)
                self.ran()
                self.assertEqual(len(self.hub.opened), opened)

    def test_while_an_open_issue_has_stop_all_it_opens_nothing(self):
        self.hub.merged(827)
        self.hub.item(3, "stop-all", title="Stop", user={"login": "duet"}, updated_at=ago(1))
        self.assertEqual(self.ran(), "stopped")
        self.assertEqual(self.ran(act=False), "stopped")
        self.assertEqual(self.hub.changed(), [])
        # Only an issue stops the factory, as docs/working/factory.md says, and only an open one.
        self.hub.items[3]["pull_request"] = {"merged_at": None}
        self.assertRegex(self.ran(act=False), "^would 827 ")
        del self.hub.items[3]["pull_request"]
        self.hub.items[3]["state"] = "closed"
        self.ran()
        self.assertEqual(list(self.found()), ["Left open by the review of #827"])

    def test_what_a_verdict_says_beside_the_lines_goes_into_the_same_issue(self):
        self.hub.merged(1892, review=GUIDE)
        url = self.hub.verdict(1892, VERDICTS[1892])
        self.ran()
        self.assertEqual(self.ran(), "")
        self.assertEqual(self.found(), {"Left open by the review of #1892": ["5077945976"]})
        line = f"https://github.com/{REPO}/pull/1892#discussion_r5077945976"
        for said in (
            f"- [ ] {line}: fixed, or answered in its thread with why not\n- [ ] {url}: {SAYS}\n",
            f"{url}\n‹duet›, comment 8000:\n| VERDICT: PASS\n",
            "| - `web/site/src/data/servers-list.txt` still says words the product no longer prints.\n",
            "## Where\n\n- `docs/guide.md`\n- the files the verdict names\n",
        ):
            self.assertIn(said, self.issues()[0]["body"])

    def test_what_a_verdict_alone_says_has_an_issue_too(self):
        self.hub.merged(1258, review=[])
        url = self.hub.verdict(1258, VERDICTS[1258])
        self.assertRegex(self.ran(act=False), "^would 1258 Left open by the review of #1258\n")
        self.ran()
        self.assertEqual(self.ran(), "")
        [issue] = self.issues()
        self.assertEqual(issue["title"], "Left open by the review of #1258")
        self.assertIn(f"## Done when\n\n- [ ] {url}: {SAYS}\n\n", issue["body"])
        self.assertIn("| [Should fix] `xtask/src/agent_reading_tests.rs:3` (not in this diff", issue["body"])

    def test_a_verdict_with_each_one_on_a_line_or_none_opens_nothing(self):
        # Began 120 minutes ago with its finding a minute later, had its verdict 25 minutes ago, and was merged 20 ago.
        one = [(1, None, "a.rs", 1, "[Should fix] This is wrong.")]
        for count, review, answered in ((0, [], None), (0, one, 60), (1, one, 22)):
            with self.subTest(count=count, answered=answered):
                self.hub = Hub()
                self.hub.merged(7, review=review)
                if answered:
                    self.hub.remark(7, 2, 1, "a.rs", 1, "Fixed.", minutes=answered)
                self.hub.verdict(7, passed(count))
                self.assertEqual(self.ran(), "")

    def test_a_finding_answered_or_written_apart_from_the_verdict_is_not_one_it_counts(self):
        # The one it counts is not the one that was answered before it, nor the one that came after it.
        for finding, answer in ((60, 40), (22, 21)):
            with self.subTest(finding=finding):
                self.hub = Hub()
                self.hub.merged(7, review=[])
                self.hub.remark(7, 1, None, "a.rs", 1, "[Should fix] This is wrong.", minutes=finding)
                self.hub.remark(7, 2, 1, "a.rs", 1, "Fixed.", minutes=answer)
                url = self.hub.verdict(7, passed(1))
                self.ran()
                self.assertIn(f"- [ ] {url}: ", self.issues()[0]["body"])

    def test_only_the_last_pass_of_one_of_us_before_the_merge_counts(self):
        block = passed(1).replace("PASS", "BLOCK")
        for name, said in {
            "a stranger's": [(passed(1), "stranger", 25)],
            "a reader's": [(passed(1), "reader", 25)],
            "an app's": [(passed(1), "some-app[bot]", 25)],
            "of an account that is gone": [(passed(1), None, 25)],
            "a block": [(block, "duet", 25)],
            "QA's": [("TEST " + passed(1), "duet", 25)],
            "named in a sentence": [("My VERDICT: PASS\n- Should fix: 1", "duet", 25)],
            "a later one says 0": [(passed(1), "duet", 50), (passed(0), "duet", 25)],
            "after the merge": [(passed(0), "duet", 25), (passed(1), "duet", 5)],
            "a stranger's after ours": [(passed(0), "duet", 25), (passed(1), "stranger", 22)],
        }.items():
            with self.subTest(name):
                self.hub = Hub()
                self.hub.merged(7, review=[])
                for body, by, minutes in said:
                    self.hub.verdict(7, body, by=by, minutes=minutes)
                self.assertEqual(self.ran(), "")

    def test_a_verdict_that_does_not_say_how_many_is_said_and_holds_up_nothing(self):
        for body in (passed("two"), passed(""), passed("1st"), "VERDICT: PASS\nCommit `2d6b95fc`"):
            with self.subTest(body=body):
                self.hub = Hub()
                self.hub.merged(7, review=[])
                url = self.hub.verdict(7, body)
                self.hub.merged(755)
                self.hub.verdict(755, body)
                self.hub.merged(1258, review=[])
                self.hub.verdict(1258, VERDICTS[1258])
                said = self.ran(code=1)
                self.assertRegex(said, f"(?m)^error 7 .*{re.escape(url)}")
                self.assertRegex(said, "(?m)^error 755 ")
                # What it left on a line is opened as ever.
                self.assertEqual(
                    self.found(),
                    {"Left open by the review of #755": ["5046121971"], "Left open by the review of #1258": []},
                )

    def test_a_verdict_older_than_the_list_is_asked_for_by_itself(self):
        # Merged five hours and fifty minutes ago. The older one was touched since, so the list has it, and it alone.
        self.hub.merged(7, minutes=350, began=600, review=[])
        self.hub.verdict(7, passed(0), minutes=500)
        self.hub.said[0]["updated_at"] = ago(10)
        url = self.hub.verdict(7, passed(1), minutes=400)
        self.ran()
        self.assertIn(f"- [ ] {url}: ", self.issues()[0]["body"])

    def test_a_question_or_a_finding_named_in_a_sentence_is_none(self):
        self.hub.merged(7, review=[(1, None, "a.rs", 1, "[Question] Why?"), (2, None, "a.rs", 1, "Not a [Blocker].")])
        self.assertEqual(self.ran(), "")

    def test_only_what_was_merged_to_main_in_the_last_six_hours(self):
        self.hub.merged(755, minutes=6 * 60 + 5, began=600)
        # Somebody wrote on it since, so GitHub lists it.
        self.hub.items[755]["updated_at"] = ago(1)
        self.hub.merged(827, base="release/v1")
        self.hub.merged(7, review=REVIEWS[755])
        self.hub.items[7]["pull_request"]["merged_at"] = None
        self.assertEqual(self.ran(), "")

    def test_one_begun_days_ago_is_read_whole(self):
        self.hub.merged(755, began=5 * 24 * 60)
        self.ran()
        self.assertEqual(self.found(), {"Left open by the review of #755": ["5046121971"]})

    def test_many_merges_cost_no_more_calls_than_one(self):
        # A workflow may ask GitHub 1,000 times an hour, and this one runs 25 times in it.
        calls = []
        for numbers in ([1], range(2, 60)):
            for number in numbers:
                self.hub.merged(number, review=[(number, None, "a.rs", 1, "Fine.")])
                # One begun within the list and without a verdict in it has none, so nobody asks for it by itself.
                if number % 2 == 0:
                    self.hub.verdict(number, passed(0))
            self.hub.asked = []
            self.ran()
            calls.append(len(self.hub.asked))
        self.assertEqual(calls, [5, 5])

    def test_a_long_review_still_fits_in_an_issue(self):
        self.hub.merged(7, review=[(n, None, "a.rs", n, "[Should fix] " + "word " * 12_000) for n in range(1, 9)])
        self.ran()
        self.assertEqual(self.found(), {"Left open by the review of #7": [str(n) for n in range(1, 9)]})
        self.assertLess(len(self.issues()[0]["body"]), 65_536)

    def test_a_long_verdict_still_fits_beside_them(self):
        self.hub.merged(7, review=[(n, None, "a.rs", n, "[Should fix] " + "word " * 12_000) for n in range(1, 9)])
        url = self.hub.verdict(7, passed(9) + "word " * 12_000)
        self.ran()
        self.assertIn(f"The whole part: {url}]", self.issues()[0]["body"])
        self.assertLess(len(self.issues()[0]["body"]), 65_536)

    def test_without_act_it_only_prints_what_it_would_open(self):
        self.hub.merged(755)
        said = self.ran(act=False)
        self.assertRegex(said, "^would 755 Left open by the review of #755\n")
        self.assertIn("discussion_r5046121971", said)
        self.assertEqual(self.hub.changed(), [])

    def test_when_github_does_not_answer_it_says_so_and_the_next_run_finds_the_same(self):
        lists = ("GET .*labels=stop-all", "GET .*state=all", "GET .*/pulls/comments", "GET .*/issues/comments")
        reads = (*lists, "GET .*/permission")
        for call in (*reads, "GET .*/pulls/755", "POST .*/issues"):
            with self.subTest(call=call):
                self.hub = Hub()
                self.hub.merged(755)
                self.hub.fails = call
                self.assertRegex(self.ran(code=1), "^error .*GitHub did not answer")
                self.assertEqual(self.hub.opened, [])
                self.hub.fails = None
                self.ran()
                self.assertEqual(len(self.hub.opened), 1)

    def test_one_github_does_not_answer_for_holds_up_no_other(self):
        self.hub.merged(755)
        self.hub.merged(827)
        self.hub.fails = "GET .*/pulls/755"
        self.assertRegex(self.ran(code=1), "error 755 GitHub did not answer")
        self.assertEqual(list(self.found()), ["Left open by the review of #827"])


if __name__ == "__main__":
    unittest.main()
