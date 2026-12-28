"""What merge.py does with a pull request that stands on another one, or that GitHub holds in a stack: over the made-up
GitHub of merge_test.py, held to specs/tla/FactoryMergeStackMC. What runs on it joined with main, over real git histories."""

import subprocess
import sys
import unittest
from unittest import mock

sys.dont_write_bytecode = True
import merge
from merge_joined_test import BEFORE_CI, Joined
from merge_test import MAIN, MERGED, PULL, STACKED, A, Asked, B, C, GitHub

UNSTACK, REBASE, MERGE = f"POST {merge.REPO}/stacks/3/unstack", f"PATCH {PULL}", f"PUT {PULL}/merge"
LOWER = "feat/lower"


def other(number, head, base="main", state="open", merged=None, labels=("review-pass",), draft=False):
    return {
        "number": number, "state": state, "merged_at": merged, "draft": draft, "head": {"ref": head}, "base": {"ref": base},
        "labels": [{"name": name} for name in labels],
    }  # fmt: skip


def stacked(hub, position=1):
    hub.pull["stack"] = {"id": 9, "number": 3, "size": 2, "position": position, "base": {"ref": "main", "sha": MAIN}}


def stands_on(hub, state="closed", merged="2026-12-24T09:40:00Z"):
    """#7 stands on #6, which is merged unless this says otherwise."""
    hub.pull["base"] = {"ref": LOWER}
    hub.others = [other(6, LOWER, state=state, merged=merged)]


class Answered(Asked):
    def answers(self, call, code, message, times=99):
        """GitHub answers this to the call, so many times."""
        whole, left = GitHub.answer.__get__(self.hub), [times]

        def answer(method, path, fields):
            if path.endswith(call) and method != "GET" and left[0]:
                left[0] -= 1
                return code, {"message": message}
            return whole(method, path, fields)

        self.hub.answer = answer


class InAStack(Answered):
    def setUp(self):
        super().setUp()
        stacked(self.hub)

    def test_the_stack_is_taken_apart_and_then_the_commit_is_merged_by_its_name(self):
        self.assertRegex(self.ask("--act"), f"^merged 7: commit {A}")
        self.assertEqual(self.hub.changed(), [UNSTACK, MERGE])

    def test_a_look_says_so_and_changes_nothing(self):
        self.assertRegex(self.ask(), "^yes 7: .*in a stack, which --act takes apart first")
        self.assertEqual(self.hub.changed(), [])
        self.hub.pull["stack"] = None
        self.assertNotIn("stack", self.ask())

    def test_it_stays_while_anything_else_stands_in_the_way(self):
        for what, change, answer in (
            ("a stop-all", lambda: self.hub.stops.append({"number": 1}), "stopped"),
            ("red CI", lambda: self.hub.runs.append(self.hub.check("e2e", "failure")), "repair"),
            ("no verdict", lambda: self.hub.comments.clear(), "handed"),
            ("another agent", lambda: self.hub.pull["labels"].append({"name": "hold"}), "gone"),
        ):
            with self.subTest(what=what):
                self.hub = GitHub()
                stacked(self.hub)
                change()
                self.assertRegex(self.ask("--act"), f"^{answer} 7: ")
                self.assertNotIn(UNSTACK, self.hub.asked)
                self.assertFalse(self.hub.pull["merged"])

    def test_what_came_while_it_was_taken_apart_counts(self):
        for what, (comes, answer) in {
            "a push": (lambda: self.hub.push(B), "handed"),
            "a stop-all": (lambda: self.hub.stops.append({"number": 1}), "stopped"),
        }.items():
            with self.subTest(what=what):
                self.hub = GitHub()
                stacked(self.hub)
                self.hub.git = lambda argv, **_: subprocess.CompletedProcess(argv, 0, f"{B} {MAIN}\n", "")
                self.hub.before = {"unstack": comes}
                self.assertRegex(self.ask("--act"), f"^{answer} 7: ")
                self.assertFalse(self.hub.pull["merged"])

    def test_one_that_is_gone_or_being_changed_is_looked_at_again(self):
        self.hub.before = {"unstack": lambda: self.hub.pull.update(stack=None)}
        self.assertRegex(self.ask("--act"), "^merged 7: ")
        self.hub = GitHub()
        stacked(self.hub)
        self.answers("unstack", 409, "the stack is being modified", times=1)
        self.assertRegex(self.ask("--act"), "^merged 7: ")
        self.assertEqual(self.hub.changed(), [UNSTACK, UNSTACK, MERGE])

    def test_one_that_stays_or_cannot_be_taken_apart_is_an_error(self):
        self.answers("unstack", 200, "one is left in it")
        self.assertRegex(self.ask("--act"), "^error 7: GitHub still has it in a stack.* after 3 tries")
        self.assertEqual(self.hub.changed(), [UNSTACK] * 3)
        self.hub.asked = []
        self.answers("unstack", 422, "every pull request in it is locked")
        self.assertRegex(self.ask("--act"), "^error 7: .*every pull request in it is locked")
        self.assertEqual(self.hub.changed(), [UNSTACK])


class ARefusal(Answered):
    """Of the merge itself: put in a stack, for example, after the last look."""

    def test_the_answer_for_1580_is_an_error_at_once_in_githubs_words(self):
        self.hub.before = {"PUT": lambda: stacked(self.hub)}
        last = self.ask("--act")
        self.assertRegex(last, f"^error 7: commit {A} was not merged, and the same call would be refused again")
        self.assertIn(f"{STACKED} (HTTP 403)", last)
        self.assertEqual((self.hub.changed(), self.slept), ([MERGE], []))
        # The next run reads the stack.
        self.assertRegex(self.ask("--act"), "^merged 7: ")

    def test_what_passes_by_itself_and_what_does_not(self):
        for code, message, answer, asked in (
            (403, "Resource not accessible by integration", "error", 1),
            (422, "Validation Failed", "error", 1),
            (403, "You have exceeded a secondary rate limit", "wait", 24),
            (409, "Head branch was modified. Review and try the merge again.", "wait", 24),
            (502, "Server Error", "wait", 24),
        ):
            with self.subTest(message=message):
                self.hub = GitHub()
                self.answers("merge", code, message)
                self.assertRegex(self.ask("--act"), f"^{answer} 7: ")
                self.assertEqual(self.hub.changed(), [MERGE] * asked)

    def test_a_403_whose_headers_alone_say_too_often_passes_by_itself(self):
        for header, for_good in (("Retry-After: 60", False), ("X-RateLimit-Remaining: 0", False), ("X-RateLimit-Remaining: 9", True)):
            ran = subprocess.CompletedProcess([], 1, f"HTTP/2.0 403 Forbidden\r\n{header}\r\n\r\n{{}}", "gh: Forbidden (HTTP 403)")
            with self.subTest(header=header), mock.patch.object(merge.subprocess, "run", return_value=ran):
                with self.assertRaises(merge.Refused) as said_no:
                    merge.github("PUT", "x")
                self.assertEqual(said_no.exception.for_good, for_good)


class OnAnother(Asked):
    def test_while_the_lower_one_is_not_merged_it_is_let_go_and_nothing_changes(self):
        for state, merged in (("open", None), ("closed", None)):
            for in_a_stack in (True, False):
                with self.subTest(state=state, in_a_stack=in_a_stack):
                    self.hub = GitHub()
                    stands_on(self.hub, state, merged)
                    if in_a_stack:
                        stacked(self.hub, 2)
                    self.refused(f"not an open, ready pull request to main: its base is {LOWER}, which is not merged")
                    self.assertRegex(self.ask("--act"), "^gone 7: ")
                    self.assertEqual(self.hub.changed(), [])
        # The branch of one that is merged, and used again for another.
        stands_on(self.hub)
        self.hub.others.append(other(8, LOWER))
        self.assertRegex(self.ask("--act"), "^gone 7: ")

    def test_a_look_at_one_whose_lower_one_is_merged_changes_nothing(self):
        stands_on(self.hub)
        self.assertRegex(self.ask(), "^no 7: .*With --act this would make main its base and look again")
        self.assertRegex(self.reasons[0], f"its base is {LOWER}, the branch of #6, which is on main")
        self.assertEqual(self.hub.changed(), [])

    def test_nor_does_act_when_it_is_not_its_turn(self):
        for comes, answer in (
            (lambda: self.hub.stops.append({"number": 1}), "stopped"),
            (lambda: self.hub.pull["labels"].append({"name": "needs-qa"}), "gone"),
            (lambda: self.hub.pull["labels"].clear(), "gone"),
        ):
            self.hub = GitHub()
            stands_on(self.hub)
            comes()
            self.assertRegex(self.ask("--act"), f"^{answer} 7: ")
            self.assertEqual(self.hub.changed(), [])

    def test_commits_of_the_lower_branch_that_nobody_passed_do_not_come_in_with_it(self):
        stands_on(self.hub)
        self.hub.left = "ahead"
        self.assertRegex(self.ask("--act"), "^handed 7: the label is needs-fix now")
        said = self.hub.comments[-1]["body"]
        self.assertIn(f"commits of its base {LOWER} that came after #6 was merged", said)
        self.assertIn(f"`git log origin/main..{C}`", said)
        self.assertIn("make main its base, then push, and name these commits in the comment, so that QA and the reviewer read them", said)
        self.assertNotIn(REBASE, self.hub.asked)

    def test_a_change_of_base_that_github_refuses_is_an_error(self):
        stands_on(self.hub)
        self.hub.fails = "PATCH"
        self.assertRegex(self.ask("--act"), "^error 7: GitHub did not say yes to PATCH")
        self.assertFalse(self.hub.pull["merged"])


class JoinedAfterItsBase(Joined):
    """Its CI joined it with the lower branch, and main's newest commit is older than that CI."""

    def setUp(self):
        super().setUp()
        self.moved(BEFORE_CI)

    def test_main_becomes_its_base_and_the_checks_run_before_it_is_merged(self):
        for in_a_stack in (False, True):
            with self.subTest(in_a_stack=in_a_stack):
                self.hub.asked = []
                self.hub.pull |= {"state": "open", "merged": False}
                stands_on(self.hub)
                if in_a_stack:
                    stacked(self.hub, 2)
                self.act("merged", 2 * (1 + in_a_stack))
                self.assertEqual(self.hub.changed(), [UNSTACK, REBASE, MERGE] if in_a_stack else [REBASE, MERGE])

    def test_a_base_that_github_or_a_person_changed_after_that_ci_counts_too(self):
        for event, at, runs in (
            ("base_ref_changed", "2026-12-24T08:30:00Z", 0),
            ("labeled", "2026-12-24T09:30:00Z", 0),
            ("base_ref_changed", "2026-12-24T09:30:00Z", 2),
            ("automatic_base_change_succeeded", "2026-12-24T08:59:30Z", 4),
        ):
            with self.subTest(event=event, at=at):
                self.hub.pull |= {"state": "open", "merged": False}
                self.hub.events = [{"event": event, "created_at": at}]
                self.act("merged", runs)

    def test_a_stack_is_taken_apart_before_the_checks_and_not_after_them(self):
        stacked(self.hub)
        self.hub.events = [{"event": "base_ref_changed", "created_at": "2026-12-24T09:30:00Z"}]
        self.during(lambda: self.assertIn(UNSTACK, self.hub.asked))
        self.act("merged", 2)


class TheOneAbove(Asked):
    def setUp(self):
        super().setUp()
        self.hub.others = [other(8, "claude/y", "claude/x"), other(9, "claude/z")]

    def moves(self, number):
        return [f"{how} {merge.REPO}/issues/{number}/labels{what}" for how, what in (("DELETE", "/review-pass"), ("POST", ""))]

    def test_its_merger_is_started_again_once_this_one_is_merged(self):
        self.assertRegex(self.ask("--act"), "^merged 7: ")
        self.assertEqual(self.reasons, ["- #8 stands on this one: its merger was started again"])
        self.assertEqual(self.hub.changed(), [MERGE, *self.moves(8)])
        self.assertEqual(self.hub.others[0]["labels"], [{"name": "review-pass"}])

    def test_not_one_that_is_a_draft_or_that_another_agent_has(self):
        for how in ({"draft": True}, {"labels": ()}, {"labels": ("needs-qa",)}, {"labels": ("review-pass", "hold")}):
            self.hub = GitHub()
            self.hub.others = [other(8, "claude/y", "claude/x", **how)]
            self.assertRegex(self.ask("--act"), "^merged 7: ")
            self.assertEqual((self.reasons, self.hub.changed()), ([], [MERGE]))

    def test_nor_for_a_branch_of_a_fork_which_may_have_the_name_of_one_of_ours(self):
        self.hub.pull["head"]["repo"] = {"full_name": "someone/weft"}
        self.assertRegex(self.ask("--act"), "^merged 7: ")
        self.assertEqual(self.hub.changed(), [MERGE])

    def test_a_run_that_was_ended_right_after_the_merge_is_made_up_for(self):
        self.hub.pull |= {"state": "closed", "merged": True, "merged_at": MERGED}
        self.assertRegex(self.ask(), "^no 7: ")
        self.assertEqual(self.hub.changed(), [])
        self.assertRegex(self.ask("--act"), "^gone 7: ")
        self.assertEqual(self.hub.changed(), self.moves(8))

    def test_a_run_that_was_ended_with_the_label_off_is_made_up_for(self):
        """Between the two calls, or the second one failed: #8 has no label then, and nothing else puts one on."""

        def ended():
            raise KeyboardInterrupt

        for how in ("ended", "failed"):
            with self.subTest(how=how):
                self.hub = GitHub()
                self.hub.others = [other(8, "claude/y", "claude/x")]
                if how == "ended":
                    self.hub.before = {"POST .*/8/labels": ended}
                    self.assertRaises(KeyboardInterrupt, self.ask, "--act")
                else:
                    self.hub.fails = "POST"
                    self.assertRegex(self.ask("--act"), "^merged 7: ")
                    self.assertRegex(self.reasons[0], "#8 stands on this one, and its merger may not start: run this again")
                    self.hub.fails = None
                self.assertEqual(self.hub.others[0]["labels"], [])
                self.hub.asked = []
                self.assertRegex(self.ask("--act"), "^gone 7: ")
                self.assertEqual(self.reasons[-1], "- #8 stands on this one: its merger was started again")
                self.assertEqual(self.hub.changed(), self.moves(8)[1:])
                self.assertEqual(self.hub.others[0]["labels"], [{"name": "review-pass"}])

    def test_a_label_that_is_off_for_another_reason_stays_off(self):
        off, on, before = "unlabeled", "labeled", "2026-12-24T09:59:59Z"
        for what, events in {
            "nobody passed it yet": [],
            "off since before the merge": [(off, "review-pass", "Duet", before)],
            "somebody else took it off": [(off, "review-pass", "someone")],
            "an account that is gone did": [(off, "review-pass", None)],
            "it moved on, and is between two labels": [(off, "review-pass"), (on, "needs-fix"), (off, "needs-fix")],
        }.items():
            with self.subTest(what=what):
                self.hub = GitHub()
                self.hub.pull |= {"state": "closed", "merged": True, "merged_at": MERGED}
                self.hub.others = [other(8, "claude/y", "claude/x", labels=())]
                for event in events:
                    self.hub.labeled(8, *event)
                self.assertRegex(self.ask("--act"), "^gone 7: ")
                self.assertEqual(self.hub.changed(), [])

    def test_one_that_its_own_merger_is_handing_on_is_left_to_it(self):
        """That takes review-pass off as well, and puts the next label on right after."""
        for comes in (
            lambda: (self.hub.others[0].update(labels=[{"name": "needs-qa"}]), self.hub.labeled(8, "labeled", "needs-qa")),
            lambda: self.hub.others[0].update(state="closed"),
            lambda: self.hub.others[0].update(draft=True),
            lambda: self.hub.others[0].update(labels=[{"name": "hold"}]),
        ):
            self.hub, self.slept = GitHub(), []
            self.hub.pull |= {"state": "closed", "merged": True, "merged_at": MERGED}
            self.hub.others = [other(8, "claude/y", "claude/x", labels=())]
            self.hub.labeled(8, "unlabeled", "review-pass")
            self.hub.at = {merge.PAUSE: comes}
            self.assertRegex(self.ask("--act"), "^gone 7: ")
            self.assertEqual((self.hub.changed(), self.slept), ([], [merge.PAUSE]))

    def test_one_that_could_not_be_started_is_named_and_the_merge_stays_merged(self):
        for fails, told in (
            ("DELETE", "#8 stands on this one, and its merger may not start"),
            ("POST", "#8 stands on this one, and its merger may not start"),
            (r"GET .*/pulls\?", "no merger was started for it"),
        ):
            with self.subTest(fails=fails):
                self.hub.pull |= {"state": "open", "merged": False}
                self.hub.others[0]["labels"] = [{"name": "review-pass"}]
                self.hub.fails = fails
                self.assertRegex(self.ask("--act"), "^merged 7: ")
                self.assertRegex(self.reasons[0], told)


if __name__ == "__main__":
    unittest.main()
