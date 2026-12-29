"""What claim.py answers, over a made-up GitHub in place of the `gh` program. No network.

Two that ask at the same moment are run as every order of their calls that matters (specs/tla/FactoryClaims.tla): the
second runs whole between two calls of the first, once for each place between them."""

import contextlib
import io
import json
import re
import subprocess
import sys
import unittest
from datetime import datetime, timedelta, timezone
from unittest import mock

sys.dont_write_bytecode = True
import claim

REPO = "x/y"


def ago(minutes):
    return (datetime.now(timezone.utc) - timedelta(minutes=minutes)).strftime("%Y-%m-%dT%H:%M:%SZ")


class GitHub:
    """Items with their labels, events and reactions, asked as `gh api -i -X <method> <path>` asks."""

    def __init__(self):
        self.items, self.events, self.eyes = {}, {}, {}
        self.asked, self.before, self.fails, self.made, self.just_off = [], {}, None, 100, set()
        # The account that asks, and how many minutes ago what it reacts with was made.
        self.me, self.since = "duet", 0

    def item(self, number, *labels, minutes=120, **more):
        names = [{"name": name} for name in labels]
        self.items[number] = {"number": number, "state": "open", "created_at": ago(minutes), "labels": names, **more}
        self.events[number] = [labeled(name, 60 * 5) for name in labels]
        self.eyes[number] = []
        self.just_off.clear()

    def labels(self, number):
        return [label["name"] for label in self.items[number]["labels"]]

    def run(self, argv, **_):
        assert argv[:4] == ["gh", "api", "-i", "-X"], argv
        method, path, fields = argv[4], argv[5], argv[7::2]
        self.asked.append(f"{method} {path}")
        # What somebody else does just before this call, once.
        self.before.pop(len(self.asked), lambda: None)()
        if self.fails and re.search(self.fails, self.asked[-1]):
            return subprocess.CompletedProcess(argv, 1, "", "error connecting to api.github.com")
        code, body = self.answer(method, path, fields)
        printed = f"HTTP/2.0 {code} Said\r\nContent-Type: application/json\r\n\r\n"
        printed += "" if body is None else json.dumps(body)
        return subprocess.CompletedProcess(argv, 0 if code < 300 else 1, printed, "")

    def answer(self, method, path, fields):
        path, _, query = path.partition("?")
        page = int((re.search(r"\bpage=(\d+)", query) or [0, 1])[1]) - 1
        paged = lambda rows: (200, rows[page * 100 : page * 100 + 100])
        if path == f"repos/{REPO}/issues":
            label = re.search(r"labels=([^&]+)", query)[1]
            return paged([i for n, i in self.items.items() if i["state"] == "open" and label in self.labels(n)])
        if method == "GET" and re.fullmatch(rf"repos/{REPO}/commits/pull/\d+/head/check-runs", path):
            return 200, {"total_count": 0, "check_runs": []}
        number, _, rest = path.removeprefix(f"repos/{REPO}/issues/").partition("/")
        number = int(number)
        eyes = self.eyes[number]
        if (method, rest) == ("GET", ""):
            return 200, self.items[number]
        if (method, rest) == ("GET", "events"):
            return paged(self.events[number])
        if (method, rest) == ("GET", "reactions"):
            return paged(list(eyes))
        if (method, rest) == ("POST", "reactions"):
            content = fields[0].removeprefix("content=")
            there = [r for r in eyes if r["content"] == content and r["user"]["login"] == self.me]
            if there:
                return 200, there[0]
            eyes.append(self.reaction(self.since, login=self.me, content=content))
            return 201, eyes[-1]
        if method == "DELETE" and rest.startswith("reactions/"):
            left = [r for r in eyes if r["id"] != int(rest.removeprefix("reactions/"))]
            gone, self.eyes[number] = len(left) < len(eyes), left
            return (204, None) if gone else (404, {"message": "Not Found"})
        if method == "DELETE" and rest.startswith("labels/"):
            name = rest.removeprefix("labels/")
            if name not in self.labels(number) and name not in self.just_off:
                return 404, {"message": "Label does not exist"}
            # GitHub says yes to several that take one label off at once (tried on 23 December 2026: up to six of six).
            self.just_off.add(name)
            self.items[number]["labels"] = [x for x in self.items[number]["labels"] if x["name"] != name]
            self.events[number].append(labeled(name, 0, by=self.me, event="unlabeled"))
            return 200, self.items[number]["labels"]
        if (method, rest) == ("POST", "labels"):
            for name in (field.removeprefix("labels[]=") for field in fields):
                self.items[number]["labels"].append({"name": name})
                self.events[number].append(labeled(name, 0, by=self.me))
            return 200, self.items[number]["labels"]
        raise AssertionError(f"nobody expected {method} {path}")

    def reaction(self, minutes, login="duet", content="eyes"):
        self.made += 1
        return {"id": self.made, "content": content, "user": {"login": login}, "created_at": ago(minutes)}

    def changed(self):
        return [asked for asked in self.asked if not asked.startswith("GET ")]


def labeled(name, minutes, by="duet", event="labeled"):
    return {"event": event, "label": {"name": name}, "created_at": ago(minutes), "actor": {"login": by}}


class Asked(unittest.TestCase):
    HUB = GitHub

    def setUp(self):
        self.hub = self.HUB()
        self.hub.item(7, "building")
        for patch in (
            mock.patch.object(claim.subprocess, "run", self.hub.run),
            mock.patch.dict(claim.os.environ, {"FACTORY_ACCOUNT": "duet"}),
        ):
            patch.start()
            self.addCleanup(patch.stop)

    def ask(self, *args):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = claim.main([REPO, *(str(arg) for arg in args)])
        no = ("error", "no-reason", "unfinished", "unplaced") if "--to" in args else ("error", "no-reason")
        self.assertEqual(code, 1 if out.getvalue().startswith(no) else 0)
        return out.getvalue().strip()


class Claiming(Asked):
    def test_the_first_gets_an_item_and_the_next_does_not(self):
        self.assertEqual(self.ask("building", 7), "mine 7")
        self.assertEqual(self.ask("building", 7), "taken 7")

    def test_of_two_that_ask_at_once_one_gets_it_whatever_the_order_of_their_calls(self):
        for claimed, calls in (("never", 6), ("two hours ago", 8)):
            for place in range(1, calls + 1):
                with self.subTest(claimed=claimed, place=place):
                    self.hub.item(7, "building")
                    self.hub.eyes[7] = [] if claimed == "never" else [self.hub.reaction(120)]
                    self.hub.asked, other = [], []
                    self.hub.before = {place: lambda other=other: other.append(self.ask("building", 7))}
                    answers = [self.ask("building", 7), *other]
                    self.assertEqual(sorted(answers), ["mine 7", "taken 7"])

    def test_a_claim_lasts_an_hour(self):
        self.hub.eyes[7] = [self.hub.reaction(55)]
        self.assertEqual(self.ask("building", 7), "taken 7")
        self.hub.eyes[7] = [self.hub.reaction(65)]
        self.assertEqual(self.ask("building", 7), "mine 7")

    def test_a_claim_ends_when_the_label_is_put_on_again_also_after_a_hundred_events(self):
        self.hub.eyes[7] = [self.hub.reaction(20)]
        self.hub.events[7] += [labeled("needs-plan", 10)] * 120
        self.assertEqual(self.ask("building", 7), "taken 7")
        self.hub.events[7].append(labeled("building", 5))
        self.assertEqual(self.ask("building", 7), "mine 7")

    def test_what_others_reacted_with_is_no_claim_and_stays(self):
        others = [self.hub.reaction(1, login="someone"), self.hub.reaction(1, login="someone", content="rocket")]
        self.hub.eyes[7] = list(others)
        self.assertEqual(self.ask("building", 7), "mine 7")
        self.assertEqual(self.hub.eyes[7][:2], others)

    def test_an_item_that_is_not_there_to_be_claimed_is_gone_and_is_left_as_it_is(self):
        pull = {"pull_request": {"merged_at": None}}
        self.hub.item(1, "building", state="closed")
        self.hub.item(2, "needs-qa", state="closed", pull_request={"merged_at": ago(1)})
        self.hub.item(3, "agent-ready")
        self.hub.item(4, "building", "epic")
        self.hub.item(5, "needs-qa", draft=True, **pull)
        for label, number in [("building", 1), ("needs-qa", 2), ("building", 3), ("building", 4), ("needs-qa", 5)]:
            self.assertEqual(self.ask(label, number), f"gone {number}")
        self.assertEqual(self.hub.changed(), [])

    def test_a_pull_request_is_claimed_like_an_issue(self):
        self.hub.item(8, "needs-qa", draft=False, pull_request={"merged_at": None})
        self.assertEqual(self.ask("needs-qa", "next"), "mine 8")
        self.assertEqual(self.ask("needs-qa", 8), "taken 8")

    def test_an_item_that_was_moved_on_while_it_was_claimed_is_gone_and_not_held(self):
        # The third call is the one that puts the reaction on.
        self.hub.before = {3: lambda: self.ask("building", 7, "--to", "needs-plan")}
        self.assertEqual(self.ask("building", 7), "gone 7")
        self.assertEqual(self.hub.eyes[7], [])


class PutOnAgain(Asked):
    """Its start was lost or is late, and the label is put on again (specs/tla/FactoryRestarts.tla)."""

    ACTIONS = "github-actions[bot]"

    def again(self):
        self.assertEqual(self.ask("building", 7, "--to", "building"), "moved 7")

    def test_the_agent_that_waited_for_its_machine_gets_it_and_the_second_is_told_taken(self):
        self.again()
        # Both starts arrive now: the one of the first label, which is late, and the one of the second.
        self.assertEqual([self.ask("building", 7) for _ in range(2)], ["mine 7", "taken 7"])

    def test_wherever_a_late_agent_claims_meanwhile_the_next_one_and_it_are_never_both_told_mine(self):
        for place in range(1, 11):
            with self.subTest(place=place):
                self.hub.item(7, "building")
                self.hub.asked, late = [], []
                self.hub.before = {place: lambda late=late: late.append(self.ask("building", 7))}
                moved = self.ask("building", 7, "--to", "building")
                self.hub.before = {}
                answers = [*late, self.ask("building", 7)]
                self.assertEqual(len(answers), 2)
                self.assertLessEqual(answers.count("mine 7"), 1, (moved, answers))
                self.assertEqual(self.hub.labels(7), ["building"])

    def test_wherever_it_is_put_on_meanwhile_the_late_agent_and_the_next_are_never_both_told_mine(self):
        for place in range(1, 7):
            with self.subTest(place=place):
                self.hub.item(7, "building")
                # The late agent's claim is two seconds old by the time the label is on again.
                self.hub.asked, self.hub.since = [], 1 / 30
                self.hub.before = {place: self.put_on_again}
                answers = [self.ask("building", 7), self.ask("building", 7)]
                self.assertEqual(sorted(answers), ["mine 7", "taken 7"])

    def put_on_again(self):
        self.hub.since = 0
        self.hub.events[7].append(labeled("building", 0))

    def test_a_claim_gives_way_to_a_lock_of_either_account_and_not_to_a_strangers_or_an_old_one(self):
        for login, minutes, answer in (
            ("duet", 3, "taken 7"),
            (self.ACTIONS, 3, "taken 7"),
            ("someone", 3, "mine 7"),
            (self.ACTIONS, 12, "mine 7"),
        ):
            with self.subTest(login=login, minutes=minutes):
                there = self.hub.reaction(minutes, login=login, content="rocket")
                self.hub.eyes[7] = [there]
                self.assertEqual(self.ask("building", 7), answer)
                self.assertEqual(len(self.hub.eyes[7]), 1 if answer == "taken 7" else 2)

    def test_a_lock_from_before_the_label_was_put_on_holds_nobody_up(self):
        self.hub.events[7].append(labeled("building", 2))
        self.hub.eyes[7] = [self.hub.reaction(5, login=self.ACTIONS, content="rocket")]
        self.assertEqual(self.ask("building", 7), "mine 7")

    def test_a_move_gives_way_to_the_lock_of_the_script_on_github_and_leaves_none(self):
        there = self.hub.reaction(3, login=self.ACTIONS, content="rocket")
        self.hub.eyes[7] = [there]
        for new in ("building", "needs-plan"):
            self.assertEqual(self.ask("building", 7, "--to", new), "taken 7")
        self.assertEqual((self.hub.labels(7), self.hub.eyes[7]), (["building"], [there]))
        self.hub.eyes[7] = [self.hub.reaction(12, login=self.ACTIONS, content="rocket")]
        self.assertEqual(self.ask("building", 7, "--to", "needs-plan"), "moved 7")

    def test_it_is_not_put_on_again_within_ten_minutes_of_the_last_time_or_of_a_claim(self):
        self.hub.events[7].append(labeled("building", 8))
        self.assertEqual(self.ask("building", 7, "--to", "building"), "taken 7")
        self.hub.item(7, "building")
        self.hub.eyes[7] = [self.hub.reaction(8)]
        self.assertEqual(self.ask("building", 7, "--to", "building"), "taken 7")
        self.assertEqual([r["content"] for r in self.hub.eyes[7]], ["eyes"])
        # An agent that ended without moving it, and one that has it and moves it on.
        self.hub.eyes[7] = [self.hub.reaction(12)]
        self.again()
        self.hub.eyes[7] = [self.hub.reaction(1)]
        self.assertEqual(self.ask("building", 7, "--to", "needs-plan"), "moved 7")


class ToldTheWrongAccount(Asked):
    """`gh` acts as "duet". What it was told is a typo, or its token is another account's."""

    def setUp(self):
        super().setUp()
        claim.os.environ["FACTORY_ACCOUNT"] = "deut"

    def test_it_is_an_error_that_names_both_and_holds_nothing(self):
        for which in (7, "next"):
            self.assertRegex(self.ask("building", which), "^error 7 .*FACTORY_ACCOUNT is deut.* gh acts as duet")
            self.assertEqual(self.hub.eyes[7], [])
        claim.os.environ["FACTORY_ACCOUNT"] = "Duet"
        self.assertEqual(self.ask("building", 7), "mine 7")

    def test_a_claim_that_is_there_stays_and_it_is_an_error_too(self):
        there = [self.hub.reaction(600)]
        self.hub.eyes[7] = list(there)
        self.assertRegex(self.ask("building", 7), "^error 7 .*FACTORY_ACCOUNT is deut.* gh acts as duet")
        self.assertEqual(self.hub.eyes[7], there)


class ClaimingTheNext(Asked):
    def test_urgent_ones_come_first_and_then_the_oldest(self):
        self.hub.item(8, "building", minutes=300)
        self.hub.item(9, "building", "urgent", minutes=10)
        self.hub.item(10, "building", "urgent", minutes=20)
        self.hub.item(11, "building", "epic", "urgent", minutes=900)
        answers = [self.ask("building", "next") for _ in range(5)]
        self.assertEqual(answers, ["mine 10", "mine 9", "mine 8", "mine 7", "none"])

    def test_the_oldest_is_found_past_a_hundred(self):
        for number in range(200, 320):
            self.hub.item(number, "building", minutes=number)
        self.assertEqual(self.ask("building", "next"), "mine 319")


class Moving(Asked):
    def test_the_old_label_comes_off_before_the_new_one_goes_on(self):
        self.hub.item(7, "building", "bug")
        self.assertEqual(self.ask("building", 7, "--to", "needs-plan"), "moved 7")
        self.assertEqual(self.hub.labels(7), ["bug", "needs-plan"])
        item = f"repos/{REPO}/issues/7"
        lock, unlock = f"POST {item}/reactions", f"DELETE {item}/reactions/101"
        # The new label starts the next agent, so by then the lock is off too.
        self.assertEqual(self.hub.changed(), [lock, f"DELETE {item}/labels/building", unlock, f"POST {item}/labels"])

    def test_it_needs_no_account(self):
        del claim.os.environ["FACTORY_ACCOUNT"]
        self.assertEqual(self.ask("building", 7, "--to", "needs-plan"), "moved 7")

    def test_an_item_that_left_the_state_is_refused_and_nothing_is_changed(self):
        self.hub.item(8, "building", state="closed")
        self.assertEqual(self.ask("building", 8, "--to", "needs-plan"), "gone 8")
        self.assertEqual(self.ask("needs-check", 7, "--to", "needs-plan"), "gone 7")
        self.assertEqual(self.hub.changed(), [])

    def test_of_two_that_move_it_at_once_one_adds_its_label(self):
        for locked, calls in ((), 7), ((20,), 9):
            for place in range(1, calls + 1):
                with self.subTest(locked=locked, place=place):
                    self.hub.item(7, "building")
                    self.hub.eyes[7] = [self.hub.reaction(minutes, content="rocket") for minutes in locked]
                    self.hub.asked, other = [], []
                    second = lambda other=other: other.append(self.ask("building", 7, "--to", "agent-ready"))
                    self.hub.before = {place: second}
                    answers = [self.ask("building", 7, "--to", "needs-plan"), *other]
                    self.assertIn(sorted(answers), [["gone 7", "moved 7"], ["moved 7", "taken 7"]])
                    self.assertEqual(self.hub.labels(7), ["needs-plan" if answers[0] == "moved 7" else "agent-ready"])
                    self.assertEqual(self.hub.eyes[7], [])

    def test_a_mover_that_is_gone_holds_it_for_ten_minutes_also_when_the_label_is_put_on_again(self):
        self.hub.eyes[7] = [self.hub.reaction(8, content="rocket")]
        self.hub.events[7].append(labeled("building", 1))
        self.assertEqual(self.ask("building", 7, "--to", "needs-plan"), "taken 7")
        self.assertEqual(self.hub.labels(7), ["building"])
        self.hub.eyes[7] = [self.hub.reaction(12, content="rocket")]
        self.assertEqual(self.ask("building", 7, "--to", "needs-plan"), "moved 7")

    def test_a_label_somebody_took_off_by_hand_is_gone(self):
        self.hub.before = {4: lambda: self.hub.items[7].update(labels=[])}
        self.assertEqual(self.ask("building", 7, "--to", "needs-plan"), "gone 7")
        self.assertEqual((self.hub.labels(7), self.hub.eyes[7]), ([], []))

    def test_a_claim_does_not_stand_in_the_way(self):
        self.assertEqual(self.ask("building", 7), "mine 7")
        self.assertEqual(self.ask("building", 7, "--to", "needs-plan"), "moved 7")

    def test_a_move_that_failed_can_be_asked_for_again(self):
        self.hub.fails = "DELETE .*/labels"
        self.assertRegex(self.ask("building", 7, "--to", "needs-plan"), "^error 7 building may be off")
        self.hub.fails = None
        self.assertEqual(self.ask("building", 7, "--to", "needs-plan"), "moved 7")

    def test_a_lock_that_does_not_come_off_names_the_label_too(self):
        self.hub.fails = "DELETE .*/reactions"
        self.assertRegex(self.ask("building", 7, "--to", "needs-plan"), "^error 7 building is off, and needs-plan is still")

    def test_a_label_that_could_not_be_added_is_named(self):
        self.hub.fails = "POST .*/labels"
        self.assertRegex(self.ask("building", 7, "--to", "needs-plan"), "^error 7 .*needs-plan is still to be added")
        self.assertEqual(self.hub.labels(7), [])


class WithoutAnAnswer(Asked):
    def test_no_account_is_an_error_and_asks_nothing(self):
        for account in ({}, {"FACTORY_ACCOUNT": ""}, {"FACTORY_ACCOUNT": " "}):
            with mock.patch.dict(claim.os.environ, account, clear=True):
                self.assertRegex(self.ask("building", 7), "^error 7 FACTORY_ACCOUNT")
                self.assertRegex(self.ask("building", "next"), "^error next FACTORY_ACCOUNT")
        self.assertEqual(self.hub.asked, [])

    def test_any_call_that_is_not_answered_is_an_error(self):
        for fails in ("GET .*/issues/7$", "GET .*/reactions", "GET .*/events", "DELETE", "POST"):
            with self.subTest(fails=fails):
                self.hub.eyes[7] = [self.hub.reaction(120)]
                self.hub.fails = fails
                self.assertRegex(self.ask("building", 7), "^error 7 GitHub did not answer")
                self.assertRegex(self.ask("building", "next"), "^error 7 GitHub did not answer")
        self.hub.fails = r"GET .*/issues\?"
        self.assertRegex(self.ask("building", "next"), "^error next GitHub did not answer")
        self.hub.fails = "DELETE"
        self.assertRegex(self.ask("building", 7, "--to", "needs-plan"), "^error 7 .*needs-plan")

    def test_nor_is_the_last_look_after_the_reaction(self):
        self.hub.before = {4: lambda: setattr(self.hub, "fails", "GET")}
        self.assertRegex(self.ask("building", 7), "^error 7 GitHub did not answer")

    def test_a_claim_that_fails_after_its_reaction_leaves_none_and_can_be_asked_for_again(self):
        # Its calls after the reaction, which is the third: the locks, the item, when the label was put on.
        for place in (4, 5, 6):
            with self.subTest(place=place):
                self.hub.item(7, "building")
                self.hub.asked = []
                self.not_answered(place)
                self.assertRegex(self.ask("building", 7), "^error 7 GitHub did not answer GET ")
                self.assertEqual(self.hub.eyes[7], [])
                self.assertEqual(self.ask("building", 7), "mine 7")

    def test_a_claim_that_gives_way_and_does_not_come_off_at_first_is_none(self):
        self.hub.before = {4: lambda: self.hub.items[7].update(labels=[])}
        self.not_answered(6)
        self.assertRegex(self.ask("building", 7), "^error 7 GitHub did not answer DELETE ")
        self.assertEqual(self.hub.eyes[7], [])

    def test_a_claim_that_cannot_be_taken_back_is_named(self):
        self.hub.before = {4: lambda: setattr(self.hub, "fails", ".")}
        said = self.ask("building", 7)
        self.assertRegex(said, "^error 7 GitHub did not answer GET .*reaction 101 of repos/x/y/issues/7, may still be on it")
        self.assertEqual([r["id"] for r in self.hub.eyes[7]], [101])

    def not_answered(self, place):
        """GitHub does not answer that one call, and answers the next."""
        self.hub.before |= {
            place: lambda: setattr(self.hub, "fails", "."),
            place + 1: lambda: setattr(self.hub, "fails", None),
        }

    def test_an_answer_that_is_cut_off_or_no_answer_of_githubs_is_none(self):
        ok = "HTTP/2.0 200 OK\r\n\r\n"
        for printed, code in [("", 0), ("{}", 0), (ok + '{"state": "op', 0), (ok + "[]", 1), (ok, 0), (ok + "3", 0)]:
            ran = subprocess.CompletedProcess([], code, printed, "")
            with self.subTest(printed=printed), mock.patch.object(claim.subprocess, "run", return_value=ran):
                self.assertRegex(self.ask("building", 7), "^error 7 GitHub did not answer")

    def test_no_gh_and_one_that_hangs_are_no_answer(self):
        for raised in (FileNotFoundError("gh"), subprocess.TimeoutExpired("gh", 60)):
            with mock.patch.object(claim.subprocess, "run", side_effect=raised):
                self.assertRegex(self.ask("building", 7), "^error 7 GitHub did not answer")


class WhatItWaitsFor(unittest.TestCase):
    def test_blocked_by_is_read_as_waits_for(self):
        """The first lines of the builder's comment on #1126. A fixer was started for nothing."""
        line = "Blocked by #1137\n\n`rust (2/2)` is red for a cause that is not in this pull request."
        self.assertEqual(claim.waits_for(line), ["1137"])


class Help(unittest.TestCase):
    def test_it_names_every_answer(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out), self.assertRaises(SystemExit):
            claim.main(["--help"])
        for answer in ("mine", "taken", "gone", "none", "moved", "no-reason", "--why", "error", "FACTORY_ACCOUNT"):
            self.assertIn(answer, out.getvalue())


if __name__ == "__main__":
    unittest.main()
