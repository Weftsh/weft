"""What restart.py does with the pull requests of a made-up GitHub, in place of the `gh` program. No network.

It is the GitHub of claim_test.py, with what only this script asks for. A run that is stopped, and one that meets somebody
else, are tried at every call it makes (specs/tla/FactoryRestarts.tla)."""

import contextlib
import io
import re
import sys
import unittest
from unittest import mock

sys.dont_write_bytecode = True
import claim
import restart
from claim_test import REPO, GitHub, ago, labeled

SCRIPT = claim.ACTIONS
HEAD = {"repo": {"full_name": REPO}, "sha": "a" * 40}


class Stopped(BaseException):
    """The runner is taken away: nothing the script would do about a failure happens either."""


class Hub(GitHub):
    def __init__(self):
        super().__init__()
        self.comments, self.may = {}, {"duet": "admin", "helper": "write", "reader": "read"}
        self.me = SCRIPT

    def pull(self, number, label, minutes=65, by="duet", repo=REPO, **more):
        """A pull request that got `label` so many minutes ago."""
        whose = {"head": {"repo": {"full_name": repo}}, "base": {"repo": {"full_name": REPO}}, "mergeable": False}
        self.item(number, *([label] if label else []), **{"draft": False, "body": "", "pull_request": {}, **whose, **more})
        self.events[number] = [labeled(label, minutes, by=by)] if label else []

    def item(self, number, *labels, **more):
        super().item(number, *labels, **{"title": "", "body": "", "user": {"login": "duet"}, **more})
        self.comments[number] = []

    def says(self, number, body, by="duet"):
        self.comments[number].append({"body": body, "user": {"login": by}, "author_association": "MEMBER"})

    def answer(self, method, path, fields):
        bare, _, query = path.partition("?")
        rest = bare.removeprefix(f"repos/{REPO}/")
        if rest == "pulls":
            return 200, [i for i in self.items.values() if "pull_request" in i and i["state"] == "open"]
        if re.fullmatch(r"pulls/\d+", rest):
            return 200, self.items[int(rest.removeprefix("pulls/"))]
        if who := re.fullmatch(r"collaborators/(\w+)/permission", rest):
            return (200, {"permission": self.may[who[1]]}) if who[1] in self.may else (404, None)
        if (method, rest) == ("POST", "issues"):
            title, body, label = (field.partition("=")[2] for field in fields)
            self.item(900, label, title=title, body=body, user={"login": self.me})
            return 201, self.items[900]
        if "creator=" in query:
            assert "creator=github-actions%5Bbot%5D" in query, query
            return 200, [i for i in self.items.values() if i["state"] == "open" and i["user"]["login"] == SCRIPT]
        if of := re.fullmatch(r"issues/(\d+)/comments", rest):
            if method == "POST":
                self.says(int(of[1]), fields[0].removeprefix("body="), by=self.me)
                return 201, self.comments[int(of[1])][-1]
            return 200, self.comments[int(of[1])]
        if rest.endswith("/check-runs"):
            return 200, {"total_count": 0, "check_runs": []}
        if (of := re.fullmatch(r"issues/(\d+)", rest)) and int(of[1]) not in self.items:
            return 404, None
        return super().answer(method, path, fields)


class Restarting(unittest.TestCase):
    def setUp(self):
        self.hub = Hub()
        for patch in (
            mock.patch.object(claim.subprocess, "run", lambda *a, **k: self.hub.run(*a, **k)),
            mock.patch.dict(claim.os.environ, {"FACTORY_ACCOUNT": "duet"}),
        ):
            patch.start()
            self.addCleanup(patch.stop)

    def ran(self, act=True, code=0):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(restart.main([REPO, "--act"] if act else [REPO]), code, out.getvalue())
        return out.getvalue().strip()

    def an_agent(self, *asked):
        """What claim.py tells an agent, which asks as the factory's account."""
        out, self.hub.me = io.StringIO(), "duet"
        with contextlib.redirect_stdout(out):
            claim.main([REPO, *asked])
        self.hub.me = SCRIPT
        return out.getvalue().split()[0]

    def left_alone(self):
        self.hub.asked = []
        self.assertEqual(self.ran(), "")
        self.assertEqual(self.hub.changed(), [])

    def puts(self, number=7):
        return [e["label"]["name"] for e in self.hub.events[number] if e["event"] == "labeled"]


class ALostStart(Restarting):
    def test_the_label_goes_off_and_on_again_after_an_hour_and_the_agent_it_starts_can_claim(self):
        for label in ("needs-fix", "needs-qa", "review-pass"):
            with self.subTest(label=label):
                self.hub.pull(7, label)
                self.assertEqual(self.ran(), f"again 7 {label}")
                self.assertEqual((self.hub.labels(7), self.puts()), ([label], [label, label]))
                self.assertEqual(self.an_agent(label, "7"), "mine")
                self.left_alone()

    def test_not_before_the_hour_is_over_whoever_put_it_on(self):
        for by in ("duet", SCRIPT):
            self.hub.pull(7, "needs-qa", minutes=300)
            self.hub.events[7].append(labeled("needs-qa", 55, by=by))
            self.left_alone()
            self.hub.events[7][-1] = labeled("needs-qa", 61, by=by)
            self.assertEqual(self.ran(), "again 7 needs-qa")

    def test_a_claim_from_before_the_label_or_by_a_stranger_is_no_start(self):
        self.hub.pull(7, "needs-qa")
        self.hub.eyes[7] = [self.hub.reaction(70), *(self.hub.reaction(5, login=who) for who in ("reader", "nobody"))]
        self.assertEqual(self.ran(), "again 7 needs-qa")

    def test_a_claim_github_did_not_let_finish_is_no_start(self):
        # An agent told `error` stops. The third call of its claim puts the reaction on.
        for place in (4, 5, 6):
            with self.subTest(place=place):
                self.hub.pull(7, "needs-qa")
                self.hub.asked = []
                self.hub.before = {
                    place: lambda: setattr(self.hub, "fails", "."),
                    place + 1: lambda: setattr(self.hub, "fails", None),
                }
                self.assertEqual(self.an_agent("needs-qa", "7"), "error")
                self.assertEqual(self.ran(), "again 7 needs-qa")

    def test_without_act_it_only_says_so(self):
        self.hub.pull(7, "needs-qa")
        self.assertRegex(self.ran(act=False), "^would 7 put needs-qa on again")
        self.assertEqual(self.hub.changed(), [])

    def test_one_that_github_does_not_answer_for_holds_up_no_other(self):
        self.hub.pull(7, "needs-qa")
        self.hub.pull(8, "needs-fix")
        self.hub.fails = "GET .*/issues/7/events"
        self.assertRegex(self.ran(code=1), "^error 7 GitHub did not answer .*\nagain 8 needs-fix$")
        self.hub.fails = "GET .*/pulls"
        self.assertRegex(self.ran(code=1), "^error GitHub did not answer")


class LeftAlone(Restarting):
    def test_one_an_agent_started_on(self):
        self.hub.pull(7, "needs-qa", minutes=300)
        for who, minutes in (("duet", 200), ("helper", 2)):
            self.hub.eyes[7] = [self.hub.reaction(minutes, login=who)]
            self.left_alone()

    def test_a_draft_a_fork_one_on_hold_and_one_at_another_label(self):
        self.hub.pull(1, "needs-qa", draft=True)
        self.hub.pull(2, "needs-qa", repo="stranger/weft")
        self.hub.pull(3, "needs-qa", head={"repo": None})
        self.hub.pull(4, "needs-qa")
        self.hub.items[4]["labels"].append({"name": "hold"})
        self.hub.pull(5, "needs-review")
        self.hub.pull(6, "needs-lundin")
        self.hub.pull(7, None)
        self.hub.item(8, "building")
        self.left_alone()

    def test_one_that_waits_for_an_open_issue_until_that_is_closed(self):
        self.hub.item(5, "bug")
        for body, comment in (("Fixes it.\r\nWaits for #5\r\n", ""), ("", "Waits for #5\n\nCI is red there too.")):
            self.hub.items.pop(7, None)
            self.hub.items[5]["state"] = "open"
            self.hub.pull(7, "needs-fix", body=body)
            self.hub.says(7, comment, by="helper")
            self.left_alone()
            self.hub.items[5]["state"] = "closed"
            self.assertEqual(self.ran(), "again 7 needs-fix")

    def test_the_line_may_begin_with_this_or_be_bold_or_name_more_than_one(self):
        this = ("**This waits for #5**, whose fix is #6.", "This pull request waits for #5.")
        for line in (*this, "Waits for #404 and #5", "Blocked by #5"):
            with self.subTest(line=line):
                self.hub.item(5, "bug")
                self.hub.pull(7, "needs-fix")
                self.hub.says(7, line)
                self.left_alone()
                self.hub.items[5]["state"] = "closed"
                self.assertEqual(self.ran(), "again 7 needs-fix")

    def test_a_fixer_told_to_wait_is_started_again_once_the_number_is_closed(self):
        self.hub.item(5, "bug")
        self.hub.pull(7, "needs-fix", body="**This waits for #5.** CI is red.", mergeable=True, head=HEAD)
        self.assertEqual(self.an_agent("needs-fix", "7"), "waits")
        self.left_alone()
        self.hub.items[5]["state"] = "closed"
        self.assertEqual(self.ran(), "again 7 needs-fix")
        self.assertEqual(self.an_agent("needs-fix", "7"), "mine")

    def test_a_stranger_or_a_word_in_a_sentence_makes_none_wait(self):
        self.hub.item(5, "bug")
        self.hub.pull(7, "needs-fix", body="This waits for nothing. Waits for #5 is what the other said.\nWaits for #404")
        self.hub.says(7, "Waits for #5", by="reader")
        self.assertEqual(self.ran(), "again 7 needs-fix")

    def test_everything_while_an_open_issue_says_stop_all(self):
        self.hub.pull(7, "needs-qa")
        self.hub.item(5, "stop-all")
        self.assertEqual((self.ran(), self.hub.changed()), ("stopped", []))
        self.hub.items[5]["state"] = "closed"
        self.assertEqual(self.ran(), "again 7 needs-qa")


class StoppedHalfway(Restarting):
    def test_the_next_run_goes_on_wherever_the_last_one_stopped(self):
        self.hub.pull(7, "needs-qa")
        self.ran()
        calls = len(self.hub.asked)
        self.assertGreater(calls, 10)
        for place in range(1, calls + 1):
            with self.subTest(place=place, call=self.hub.asked[place - 1]):
                asked = self.stopped_before(place)
                # Ten minutes on, a lock it left has run out.
                for reaction in self.hub.eyes[7]:
                    reaction["created_at"] = ago(11)
                self.assertEqual(self.ran(), "again 7 needs-qa")
                self.assertEqual((self.hub.labels(7), self.hub.eyes[7]), (["needs-qa"], []))
                self.assertEqual(self.an_agent("needs-qa", "7"), "mine")
                self.hub.asked = asked

    def stopped_before(self, place):
        self.hub.pull(7, "needs-qa")
        whole, self.hub.asked = self.hub.asked, []

        def stop():
            raise Stopped

        self.hub.before = {place: stop}
        with self.assertRaises(Stopped):
            self.ran()
        return whole

    def test_a_label_somebody_else_took_off_stays_off(self):
        self.hub.pull(7, "needs-qa")
        self.assertEqual(self.an_agent("needs-qa", "7"), "mine")
        self.hub.items[7]["labels"] = []
        self.hub.events[7].append(labeled("needs-qa", 90, event="unlabeled"))
        self.left_alone()
        # It put this one on again itself, before a person took it off.
        self.hub.events[7][:0] = [labeled("needs-qa", 200, by=SCRIPT, event="unlabeled"), labeled("needs-qa", 200, by=SCRIPT)]
        self.left_alone()


class BesideOthers(Restarting):
    def each_place(self):
        """A run with nobody else about, and then one for each of its calls."""
        self.hub.pull(7, "needs-qa")
        self.ran()
        for place in range(1, len(self.hub.asked) + 1):
            self.hub.pull(7, "needs-qa")
            self.hub.asked = []
            with self.subTest(place=place):
                yield place
                self.hub.before = {}

    def test_it_and_the_coordinator_put_it_on_once_between_them(self):
        for place in self.each_place():
            said = []
            self.hub.before = {place: lambda said=said: said.append(self.an_agent("needs-qa", "7", "--to", "needs-qa"))}
            self.ran()
            self.assertEqual(self.hub.labels(7), ["needs-qa"])
            self.assertEqual(len(self.puts()), 2, said)
            self.assertEqual([r for r in self.hub.eyes[7] if r["content"] == "rocket"], [])

    def test_it_gives_way_to_the_lock_of_one_of_us_and_not_to_a_strangers(self):
        self.hub.pull(7, "needs-qa")
        self.hub.eyes[7] = [there] = [self.hub.reaction(3, login="duet", content="rocket")]
        self.assertEqual(self.ran(), "taken 7 needs-qa")
        self.assertEqual((self.puts(), self.hub.eyes[7]), (["needs-qa"], [there]))
        self.hub.eyes[7] = [self.hub.reaction(3, login="nobody", content="rocket")]
        self.assertEqual(self.ran(), "again 7 needs-qa")

    def test_the_coordinators_repeat_counts_as_the_label_put_on(self):
        self.hub.pull(7, "needs-qa")
        self.assertEqual(self.an_agent("needs-qa", "7", "--to", "needs-qa"), "moved")
        self.left_alone()

    def test_an_agent_that_claims_meanwhile_and_the_next_are_never_both_told_mine(self):
        for place in self.each_place():
            told = []
            self.hub.before = {place: lambda told=told: told.append(self.an_agent("needs-qa", "7"))}
            self.ran()
            told.append(self.an_agent("needs-qa", "7"))
            self.assertEqual(self.hub.labels(7), ["needs-qa"])
            self.assertLessEqual(told.count("mine"), 1, told)

    def test_one_that_is_moved_on_meanwhile_has_one_label(self):
        for place in self.each_place():
            self.hub.before = {place: lambda: self.an_agent("needs-qa", "7", "--to", "needs-review")}
            self.ran()
            self.assertEqual(len(self.hub.labels(7)), 1)


class TellingTheMaintainer(Restarting):
    def tried(self, number, times, *before):
        self.hub.pull(number, "needs-qa", minutes=900)
        self.hub.events[number] += [*before, *(labeled("needs-qa", 65, by=SCRIPT) for _ in range(times))]

    def test_after_three_tries_in_a_row_and_the_tries_go_on(self):
        self.tried(7, 2)
        self.assertEqual(self.ran(), "again 7 needs-qa")
        self.assertNotIn(900, self.hub.items)
        self.tried(7, 3)
        self.assertEqual(self.ran(), "again 7 needs-qa")
        self.assertEqual(self.hub.labels(900), ["needs-lundin"])
        self.assertRegex(self.hub.items[900]["body"], "^#7: `needs-qa` was put on again 3 times")

    def test_there_is_one_issue_and_each_pull_request_is_in_it_once(self):
        for number in (7, 77, 8, 7, 8):
            self.tried(number, 4)
            self.ran()
            self.hub.items.pop(number)
        said = [self.hub.items[900]["body"], *(c["body"] for c in self.hub.comments[900])]
        self.assertEqual([re.match(r"#(\d+):", text)[1] for text in said], ["7", "77", "8"])
        self.assertEqual(sum("POST repos/x/y/issues" == asked for asked in self.hub.asked), 1)

    def test_what_somebody_else_put_on_begins_the_count_again(self):
        self.tried(7, 1, *(labeled("needs-qa", 300, by=SCRIPT) for _ in range(3)), labeled("needs-qa", 200))
        self.ran()
        self.assertNotIn(900, self.hub.items)

    def test_an_issue_that_cannot_be_opened_does_not_stop_the_tries(self):
        self.tried(7, 3)
        self.hub.fails = "POST repos/x/y/issues$"
        self.assertRegex(self.ran(code=1), "^error 7 GitHub did not answer .*\nagain 7 needs-qa$")


if __name__ == "__main__":
    unittest.main()
