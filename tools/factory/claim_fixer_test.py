"""When claim.py lets a pull request go to the fixer, and what it tells the fixer that claims one: over the made-up GitHub
of claim_test.py, with comments, check runs and conflicts. And that claim.py, merge.py and brief.py, one file each, agree on which check failed. No network."""

import contextlib
import io
import itertools
import re
import sys
import unittest
from unittest import mock

sys.dont_write_bytecode = True
import brief
import claim
import merge
from claim_test import REPO, Asked, GitHub

SHA = "a" * 40
ITEM = f"repos/{REPO}/issues/7"


def said(body, who="MEMBER"):
    return {"body": f"{body}\nCommit `{SHA}`\n", "author_association": who, "user": {"login": "duet"}}


def ran(names, conclusion="success", status="completed"):
    return [{"name": name, "status": status, "conclusion": conclusion} for name in names.split(", ")]


def in_order(*runs):
    """As GitHub numbers them: a newer run has a higher id."""
    return [run | {"id": id} for id, run in enumerate(itertools.chain(*runs), 1)]


BLOCK, PASS, FIXED = said("VERDICT: BLOCK"), said("VERDICT: PASS"), said("Fixed: Commit")
QA_BLOCK, QA_PASS = said("TEST VERDICT: BLOCK"), said("TEST VERDICT: PASS")
NOT_THERE = ran("factory (not there yet)")
CI = "plan, site, rust (1/2), rust (2/2), lint, coverage, dashboard (2/2), dashboard (1/2), containers, gates"
NIGHTLY = (
    "zap, release-bins, chaos, advisories, vms-arm64-release, mutants, pins, fuzz, timed, upgrade, vms, conformance, load, "
    "vms-arm64, cost, mutation-score, conformance-judge"
)
# A label starts build-time.yml twice, and the second run cancels the first.
REPLACED = [*NOT_THERE, *ran("clean-build", "cancelled"), *NOT_THERE, *ran("clean-build")]
OF_684 = [*ran("signed"), *NOT_THERE, *ran("clean-build"), *ran(CI), *REPLACED]
OF_701 = [
    *ran("walk"), *ran(NIGHTLY, "skipped"), *NOT_THERE, *ran("mac", "cancelled"), *ran("signed"),
    *ran(CI.replace(", containers", "")), *ran("containers, report", "skipped"), *NOT_THERE,
]  # fmt: skip
# The moves to the fixer of December 24, 2026 that had nothing behind them (#790), as GitHub was at that minute.
UNFOUNDED = {
    "#684 at 07:02": ([BLOCK, FIXED, PASS], OF_684),
    "#701 at 07:41": ([PASS], OF_701),
    "#701 at 08:34": ([PASS, FIXED, PASS], [*OF_701, *NOT_THERE * 4]),
    "#684 at 09:52": (
        [BLOCK, FIXED, PASS, FIXED, QA_PASS, BLOCK, said("Not merged."), FIXED, PASS],
        [run | {"conclusion": "skipped"} if run["name"] == "site" else run for run in OF_684],
    ),
}

# What each pull request said when `needs-fix` was put on, December 23 and 24, 2026 (#856), and what it waits for.
WAITING = {
    "#567": ("Waits for #563", 563),
    "#647": ("Waits for #650. The gate `dashboard (1/2)` stopped on \"A build whose server is building\"", 650),
    "#654": ("Waits for #649, which #653 fixes.", 649),
    "#731": ("This pull request waits for #735.", 735),
    "#776": ("Waits for #775", 775),
    "#793": ("Waits for #775.", 775),
    "#837": ("This waits for #836. CI is red for that fault alone", 836),
    "#847": ("**This waits for #834**, whose fix is #844. Nothing here needs changing for it.", 834),
    "#847, in its text": ("**Waits for #834.** Two of the six scenarios found a bug in the programs", 834),
    "#854": ("**This waits for #840.** CI is red on `e786cda0` for a cause that is not in this pull request", 840),
    "#1126": ("Blocked by #1137", 1137),
}


class Hub(GitHub):
    def __init__(self):
        super().__init__()
        self.comments, self.runs, self.mergeable, self.short = [], in_order(ran("gates")), [True], 0
        # The checks `walk` of the newest commit, what each said, and the files the pull request changes.
        self.walks, self.notes, self.files = [], {}, []

    def pull(self, label="needs-qa", comments=(), runs=(), mergeable=(True,), body=None):
        """`mergeable`: what GitHub says of a conflict each time it is asked. The last answer stays."""
        self.item(7, label, pull_request={}, draft=False, body=body)
        self.comments = [comment | {"id": id} for id, comment in enumerate(comments, 1)]
        self.runs, self.mergeable, self.asked = in_order(runs or ran("gates")), list(mergeable), []

    def answer(self, method, path, fields):
        bare, _, query = path.partition("?")
        page = int((re.search(r"\bpage=(\d+)", query) or [0, 1])[1]) - 1
        cut = lambda rows: rows[page * 100 : page * 100 + 100]
        if (method, bare) == ("GET", f"repos/{REPO}/pulls/7"):
            now = self.mergeable.pop(0) if len(self.mergeable) > 1 else self.mergeable[0]
            return 200, {"mergeable": now, "head": {"sha": SHA}, "body": self.items[7]["body"]}
        if (method, bare) == ("GET", f"repos/{REPO}/commits/{SHA}/check-runs"):
            return 200, {"total_count": len(self.runs) + self.short, "check_runs": cut(self.runs)}
        if (method, bare) == ("GET", f"repos/{REPO}/commits/pull/7/head/check-runs"):
            # Without `filter=all` GitHub leaves out a run that was started again.
            assert "check_name=walk" in query and "filter=all" in query, query
            return 200, {"total_count": len(self.walks), "check_runs": cut(self.walks)}
        if (method, bare) == ("GET", f"repos/{REPO}/pulls/7/files"):
            return 200, cut([{"filename": name} for name in self.files])
        if method == "GET" and (run := re.fullmatch(rf"repos/{REPO}/check-runs/(\d+)/annotations", bare)):
            return 200, cut(self.notes[int(run[1])])
        if (method, bare) == ("GET", f"{ITEM}/comments"):
            return 200, cut(self.comments)
        if (method, bare) == ("GET", f"repos/{REPO}/issues/8/comments"):
            return 200, [BLOCK]
        if (method, bare) == ("POST", f"{ITEM}/comments"):
            self.comments.append(said("") | {"id": 900 + len(self.comments), "body": fields[0].removeprefix("body=")})
            return 201, self.comments[-1]
        if method == "DELETE" and "/issues/comments/" in bare:
            self.comments = [c for c in self.comments if c["id"] != int(bare.rpartition("/")[2])]
            return 204, None
        return super().answer(method, path, fields)

    def words(self):
        return [comment["body"] for comment in self.comments]


class ToTheFixer(Asked):
    HUB = Hub

    def setUp(self):
        super().setUp()
        self.slept = mock.patch("time.sleep").start()
        self.addCleanup(mock.patch.stopall)

    def move(self, *more, label="needs-qa"):
        return self.ask(label, 7, "--to", "needs-fix", *more)

    def refused(self):
        self.assertRegex(self.move(), r"\Ano-reason 7 .*VERDICT.*check.*conflict.*--why.*\Z")
        self.assertEqual((self.hub.labels(7), self.hub.changed()), (["needs-qa"], []))


class AReason(ToTheFixer):
    def test_the_four_moves_with_nothing_behind_them_are_refused_and_change_nothing(self):
        for what, (comments, runs) in UNFOUNDED.items():
            with self.subTest(what=what):
                self.hub.pull(comments=comments, runs=runs)
                self.refused()

    def test_one_of_each_kind_passes(self):
        for what, there in {
            "a review": {"comments": [PASS, BLOCK]},
            "QA": {"comments": [PASS, QA_BLOCK]},
            "a review, and QA passed it after": {"comments": [BLOCK, QA_PASS]},
            "QA, and a review passed it after": {"comments": [QA_BLOCK, PASS]},
            "a block after what was fixed": {"comments": [BLOCK, FIXED, BLOCK]},
            "a check": {"runs": [*ran("gates"), *ran("rust", "failure")]},
            "a check, past a hundred": {"runs": [*NOT_THERE * 110, *ran("rust", "timed_out")]},
            "a conflict": {"mergeable": [False]},
            "a conflict GitHub had to work out": {"mergeable": [None, None, False]},
        }.items():
            with self.subTest(what=what):
                self.hub.pull(**there)
                self.assertEqual(self.move(), "moved 7")
                self.assertEqual(self.hub.labels(7), ["needs-fix"])

    def test_a_red_walk_alone_is_none_and_one_that_only_resembles_it_is(self):
        for name in ("walk", "walk-build", "walk-runner (2)"):
            with self.subTest(name=name):
                self.hub.pull(runs=[*ran("gates"), *ran(name, "failure")])
                self.refused()
        for name in ("walk-2", "Walk", "walk-runner (2) "):
            with self.subTest(name=name):
                self.hub.pull(runs=[*ran("gates"), *ran(name, "failure")])
                self.assertEqual(self.move(), "moved 7")

    def test_what_is_settled_or_a_strangers_is_none(self):
        for what, comments in {
            "fixed since": [BLOCK, QA_BLOCK, FIXED],
            "passed since": [BLOCK, PASS],
            "a stranger's": [said("VERDICT: BLOCK", "NONE"), said("TEST VERDICT: BLOCK", "CONTRIBUTOR")],
            "words about one": [said("The VERDICT: BLOCK above"), said("VERDICT: BLOCKED")],
            "a reason in words of an earlier move": [said("Needs fix: the button")],
        }.items():
            with self.subTest(what=what):
                self.hub.pull(comments=comments)
                self.refused()
        self.hub.pull(comments=[BLOCK, said("Fixed: nothing", "NONE")])
        self.assertEqual(self.move(), "moved 7")

    def test_no_answer_about_a_conflict_holds_nothing_back(self):
        self.hub.pull(mergeable=[None])
        self.assertEqual(self.move(), "moved 7")
        self.assertIn(self.slept.call_count, range(3, 10))
        self.hub.pull(mergeable=[None, True])
        self.refused()

    def test_a_read_that_fails_is_an_error_and_changes_nothing(self):
        for fails in ("GET .*/comments", "GET .*/check-runs", "GET .*/pulls/7"):
            with self.subTest(fails=fails):
                self.hub.pull()
                self.hub.fails = fails
                self.assertRegex(self.move(), "^error 7 GitHub did not answer GET ")
                self.assertEqual(self.hub.changed(), [])
        self.hub.fails, self.hub.short = None, 1
        self.assertRegex(self.move(), "^error 7 GitHub gave 1 of 2 ")
        self.assertEqual(self.hub.changed(), [])

    def test_only_a_move_to_the_fixer_from_another_label_is_asked_for_one(self):
        self.hub.pull("needs-fix")
        self.assertEqual(self.move(label="needs-fix"), "moved 7")
        self.assertEqual(self.ask("needs-fix", 7, "--to", "needs-qa"), "moved 7")
        self.assertEqual([asked for asked in self.hub.asked if re.search("pulls|comments|check-runs", asked)], [])

    def test_one_that_is_not_there_to_be_moved_is_gone(self):
        self.hub.pull("review-pass")
        for more in ((), ("--why", "the button")):
            self.assertEqual(self.move(*more), "gone 7")
        self.assertEqual(self.hub.changed(), [])


class InWords(ToTheFixer):
    WHY = ("--why", " The button does nothing at 375 pixels ")

    def test_the_comment_is_there_before_the_label_moves(self):
        self.hub.pull()
        self.assertEqual(self.move(*self.WHY), "moved 7")
        self.assertRegex(self.hub.words()[0], r"\ANeeds fix: The button does nothing at 375 pixels\n")
        changed = [asked.replace(ITEM, "") for asked in self.hub.changed()]
        order = ["POST /reactions", "POST /comments", "DELETE /labels/needs-qa", "DELETE /reactions/101", "POST /labels"]
        self.assertEqual(changed, order)

    def test_a_comment_that_could_not_be_written_moves_nothing(self):
        self.hub.pull()
        self.hub.fails = "POST .*/comments"
        self.assertRegex(self.move(*self.WHY), "^error 7 GitHub did not answer POST .*/comments")
        self.assertEqual((self.hub.labels(7), self.hub.eyes[7]), (["needs-qa"], []))

    def test_one_that_does_not_move_it_leaves_no_comment(self):
        self.hub.pull()
        self.hub.eyes[7] = [self.hub.reaction(1, content="rocket")]
        self.assertEqual(self.move(*self.WHY), "taken 7")
        self.assertEqual(self.hub.words(), [])
        # Somebody takes the label off by hand before each call in turn.
        for place in range(1, 7):
            with self.subTest(place=place):
                self.hub.pull()
                self.hub.before = {place: lambda: self.hub.items[7].update(labels=[])}
                self.assertEqual(self.move(*self.WHY), "gone 7")
                self.assertEqual((self.hub.words(), self.hub.eyes[7]), ([], []))

    def test_of_two_that_move_it_at_once_only_the_one_that_does_says_why(self):
        # ReasonIsActedOn in specs/tla/FactoryClaims.tla.
        for place in range(1, 9):
            with self.subTest(place=place):
                self.hub.pull()
                other = []
                self.hub.before = {place: lambda other=other: other.append(self.move("--why", "second"))}
                answers = [self.move("--why", "first"), *other]
                self.assertEqual(answers.count("moved 7"), 1, answers)
                self.assertEqual(len(self.hub.words()), 1)
                self.assertIn(["first", "second"][answers.index("moved 7")], self.hub.words()[0])

    def test_no_words_or_words_for_another_move_are_a_mistake_in_the_asking(self):
        self.hub.pull()
        fixer, qa = ("needs-qa", 7, "--to", "needs-fix"), ("needs-fix", 7, "--to", "needs-qa")
        for asked in ((*fixer, "--why", " "), (*fixer, "--why", ""), (*qa, *self.WHY), ("needs-fix", 7, *self.WHY)):
            with self.subTest(asked=asked), contextlib.redirect_stderr(io.StringIO()):
                with self.assertRaises(SystemExit) as stopped:
                    self.ask(*asked)
                self.assertEqual(stopped.exception.code, 2)
        self.assertEqual(self.hub.asked, [])


class TheFixerClaims(ToTheFixer):
    def test_with_nothing_there_it_is_told_so_on_a_second_line(self):
        for which in (7, "next"):
            for what, (comments, runs) in UNFOUNDED.items():
                with self.subTest(which=which, what=what):
                    self.hub.pull("needs-fix", comments, runs)
                    self.assertRegex(self.ask("needs-fix", which), r"\Amine 7\nno-reason 7 .*needs-qa.*\Z")
                    self.assertEqual(len(self.hub.eyes[7]), 1)

    def test_with_a_reason_or_without_an_answer_it_is_told_nothing_more(self):
        by_the_merger = said(self.what_the_merger_writes())
        for there in (
            {"comments": [BLOCK]},
            {"runs": ran("rust", "failure")},
            {"mergeable": [False]},
            {"mergeable": [None]},
            {"comments": [FIXED, said("Needs fix: the button")]},
            {"comments": [FIXED, by_the_merger]},
        ):
            with self.subTest(there=there):
                self.hub.pull("needs-fix", **there)
                self.assertEqual(self.ask("needs-fix", 7), "mine 7")
        for old in ([said("Needs fix: the button"), FIXED], [by_the_merger, FIXED], [said("Needs fix: it", "NONE")]):
            with self.subTest(old=old):
                self.hub.pull("needs-fix", old)
                self.assertRegex(self.ask("needs-fix", 7), r"\Amine 7\nno-reason 7 ")

    def what_the_merger_writes(self):
        with mock.patch.object(merge, "github") as github:
            merge.hand_on(7, SHA, "needs-fix", ["touches deploy/terraform"])
        return github.call_args_list[0].args[2].removeprefix("body=")

    def test_what_the_merger_hands_to_another_is_no_reason(self):
        self.hub.pull("needs-fix", [said(self.what_the_merger_writes().replace("needs-fix", "needs-review"))])
        self.assertRegex(self.ask("needs-fix", 7), r"\Amine 7\nno-reason 7 ")

    def test_a_look_that_fails_leaves_no_claim(self):
        for fails in ("GET .*/comments", "GET .*/check-runs", "GET .*/pulls/7"):
            with self.subTest(fails=fails):
                self.hub.pull("needs-fix")
                self.hub.fails = fails
                self.assertRegex(self.ask("needs-fix", 7), "^error 7 GitHub did not answer GET ")
                self.assertEqual(self.hub.eyes[7], [])

    def test_other_claims_look_for_none(self):
        self.hub.pull("needs-qa")
        self.assertEqual(self.ask("needs-qa", 7), "mine 7")


class OnlyWaits(ToTheFixer):
    """The fixer claims one that a check failed on, for a fault that is somebody else's to repair."""

    RED = {"runs": ran("rust", "failure")}

    def pull(self, *comments, other=5, state="open", **more):
        self.hub.pull("needs-fix", comments, **{**self.RED, **more})
        self.hub.item(other, "bug", state=state)

    def told_to_wait(self, other=5):
        self.assertRegex(self.ask("needs-fix", 7), rf"\Awaits 7 .*#{other}\b.*open.*[Ss]top.*change nothing.*needs-fix.*\Z")
        self.assertEqual((self.hub.labels(7), self.hub.eyes[7], self.hub.changed()), (["needs-fix"], [], []))

    def test_each_line_a_builder_wrote_is_answered_waits_and_leaves_no_claim(self):
        for where, (line, other) in WAITING.items():
            with self.subTest(where=where):
                self.pull(PASS, said(f"CI is red.\n\n{line}\n\n— Duet, Builder"), other=other)
                self.told_to_wait(other)
                self.pull(body=f"Closes #1\r\n\r\n{line}\r\n", other=other)
                self.told_to_wait(other)

    def test_with_something_to_do_or_nothing_left_to_wait_for_it_is_mine(self):
        line = said("Waits for #5")
        for what, (comments, more) in {
            "closed": ([line], {"state": "closed"}),
            "a review's block": ([BLOCK, line], {}),
            "QA's block": ([line, QA_BLOCK, PASS], {}),
            "a reason in words": ([line, said("Needs fix: the button")], {}),
            "the merger's reason": ([line, said("Not merged. It conflicts\n\nNext: `needs-fix`")], {}),
            "a conflict": ([line], {"mergeable": [False]}),
            "no answer about one": ([line], {"mergeable": [None]}),
            "a stranger's line": ([said("Waits for #5", "NONE")], {}),
            "a line that says the opposite": ([said("This no longer waits for #5.")], {}),
        }.items():
            with self.subTest(what=what):
                self.pull(*comments, **more)
                self.assertEqual(self.ask("needs-fix", 7), "mine 7")

    def test_what_was_fixed_since_or_passed_since_is_no_work(self):
        for comments in ([BLOCK, said("Needs fix: it"), FIXED], [QA_BLOCK, QA_PASS]):
            with self.subTest(comments=comments):
                self.pull(*comments, said("Waits for #5"))
                self.told_to_wait()

    def test_it_waits_without_a_failed_check_too_and_until_the_last_number_is_closed(self):
        self.pull(said("Waits for #5 and #6"), runs=ran("gates"), state="closed")
        self.hub.item(6, "bug")
        self.told_to_wait(6)
        self.hub.items[6]["state"] = "closed"
        self.assertRegex(self.ask("needs-fix", 7), r"\Amine 7\nno-reason 7 ")

    def test_next_goes_on_to_one_that_can_be_worked_on(self):
        self.pull(said("Waits for #5"))
        self.assertEqual(self.ask("needs-fix", "next"), "none")
        self.assertEqual(self.hub.changed(), [])
        self.hub.item(8, "needs-fix", minutes=60, pull_request={}, draft=False)
        self.assertEqual(self.ask("needs-fix", "next"), "mine 8")
        self.assertEqual(self.hub.eyes[7], [])

    def test_a_claim_that_ran_out_goes_too(self):
        self.pull(said("Waits for #5"))
        self.hub.eyes[7] = [self.hub.reaction(65)]
        self.assertRegex(self.ask("needs-fix", 7), "^waits 7 ")
        self.assertEqual(self.hub.eyes[7], [])

    def test_one_that_somebody_has_is_taken_and_only_the_fixer_is_told_to_wait(self):
        self.pull(said("Waits for #5"))
        self.hub.eyes[7] = [self.hub.reaction(5)]
        self.assertEqual(self.ask("needs-fix", 7), "taken 7")
        self.hub.pull("needs-qa", [said("Waits for #5")])
        self.assertEqual(self.ask("needs-qa", 7), "mine 7")

    def test_a_move_to_the_fixer_is_allowed_as_before(self):
        self.pull(said("Waits for #5"))
        self.hub.items[7]["labels"] = [{"name": "needs-qa"}]
        self.assertEqual(self.move(), "moved 7")


class TheLine(unittest.TestCase):
    def test_every_form_says_what_it_waits_for(self):
        for line, other in WAITING.values():
            self.assertEqual(claim.waits_for(f"Red.\n{line}"), [str(other)], line)
        for line, others in {
            "Waits for #649 and #650": ["649", "650"],
            "**This waits for #1, #2 and #3**, whose fix is #4": ["1", "2", "3"],
            "This pull request waits for #1, and #2.\nWaits for #3": ["1", "2", "3"],
            "**Blocked by #1 and #2.**": ["1", "2"],
        }.items():
            self.assertEqual(claim.waits_for(line), others, line)

    def test_other_words_do_not(self):
        for text in (
            None,
            "",
            "This no longer waits for #545",
            "No longer waits for #545",
            "This pull request no longer waits for #545.",
            "This fixer's round is over. It waits for #834, whose fix is #844",
            "This waits for nothing. Waits for #5 is what the other said.",
            "Waits for CI on #5",
            "This was blocked by #5",
            "Blocked by nothing. #5 is done",
        ):
            self.assertEqual(claim.waits_for(text), [], text)


class WhichCheckFailed(unittest.TestCase):
    """The rule is written three times, because each script is one file."""

    HOWS = [
        *((how, "completed") for how in ("success", "neutral", "skipped", "failure", "timed_out", "cancelled")),
        *((None, status) for status in ("queued", "in_progress")),
    ]

    def three(self, runs):
        with (
            mock.patch.object(merge, "every", return_value=runs),
            mock.patch.object(merge, "read", return_value={"total_count": 0}),
        ):
            merges = merge.ci(SHA) == "failed"
        return claim.failed(runs), brief.checked(lambda *_: None, runs)[0], merges

    def test_the_three_agree_but_for_one_that_failed_and_ran_again(self):
        for name in ("rust", "mac", "factory", "walk", "walk-build", "walk-runner (1)"):
            for hows in (*itertools.product(self.HOWS, repeat=1), *itertools.product(self.HOWS, repeat=2)):
                runs = in_order(ran("gates, signed"), *(ran(name, *how) for how in hows))
                claims, briefs, merges = self.three(runs)
                with self.subTest(name=name, hows=hows):
                    self.assertEqual(claims, briefs)
                    # To merge.py a failure stands, whatever ran after it (#758, specs/tla/BuildTime.tla).
                    stood = name in ("rust", "mac") and hows[0][0] in ("failure", "timed_out")
                    self.assertEqual(merges, claims or stood)
                    self.assertEqual(self.three(runs[::-1]), (claims, briefs, merges))

    def test_they_agree_on_the_four_that_had_nothing_to_fix(self):
        for what, (_, runs) in UNFOUNDED.items():
            with self.subTest(what=what):
                self.assertEqual(self.three(in_order(runs)), (False, False, False))


if __name__ == "__main__":
    unittest.main()
