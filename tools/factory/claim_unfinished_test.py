"""What claim.py answers for a pull request whose own text says that it is not finished, or whose own step of the walk
failed: over the made-up GitHub of claim_test.py. And that brief.py, one file too, finds the same. No network."""

import json
import sys
import time
import unittest
from pathlib import Path

sys.dont_write_bytecode = True
import brief
import claim
from claim_fixer_test import BLOCK, ITEM, ToTheFixer

# How the text of #1042 began when it was given to QA on December 25, 2026, and what it said once it was measured.
OF_1042 = """Closes #526

The walk of a pull request is spread over up to four runners that share one build. Decision 0273 says what they hand each other.

## Measured

{}

**Skill `frontend-design:frontend-design`:** no screen changed

— Duet, Builder
"""
SENTENCE = "This is a draft while it is measured; the numbers follow."
AS_IT_WAS = OF_1042.format(SENTENCE)
MEASURED = OF_1042.format("""| Change | Runners | Minutes |
| --- | --- | --- |
| agent, #998 | 2 | 9.4 (others: 10.4, 12.1) |

**Two of five are within ten minutes, not four.** This one: 236 (as a draft, no walk of its own), 508, 1,100.""")

NOT_YET = {
    AS_IT_WAS: SENTENCE,
    AS_IT_WAS.replace("\n", "\r\n"): SENTENCE,
    # Of #981, put together from what QA quoted.
    "Closes #1\n\nIt is faster. The runs follow.": "The runs follow.",
    "**Draft while CI runs.** Closes #1": "Draft while CI runs.",
    "> [!NOTE]\n> This pull request is a draft": "This pull request is a draft",
    "- [x] It works\n- [ ] It is fast: _the medians of\n  ten runs follow_\n- more": "[ ] It is fast: _the medians of ten runs follow_",
    "| Before | 9 s |\n| After | numbers follow |": "After | numbers follow |",
    "Pictures of `/new` follow": "Pictures of … follow",
    "The links <!-- two --> follow!": "The links follow!",
    "```\na\n```\nMeasurements\x1b[2J will\u202e follow.": "Measurements [2J will follow.",
    # A quotation mark that nothing closes ends with its paragraph.
    'A 5" screen.\n\nThe results follow.\n\nAnother 5" one.': "The results follow.",
    # Nor does one after a number begin what is said of others.
    'A 5" screen. The results follow. And a 6" one.': "The results follow.",
    # The line above it, with no empty line between, is not a part of it. Of #1172, where QA and the reviewer found it.
    "Closes #1076\n\n## Status\nThis is a draft.": "This is a draft.",
    "Closes #1076\r\n\r\n## Status\r\nThis is a draft.\r\n": "This is a draft.",
    "## Status\nThis is a draft while CI runs.": "This is a draft while CI runs.",
    "Closes #1\nThis is a draft.": "This is a draft.",
    "Closes #1076\nDraft while CI runs.": "Draft while CI runs.",
    "**Fixes #1, fixes #2**\nThe numbers follow.": "The numbers follow.",
    "## Measured\nThe numbers follow.": "The numbers follow.",
    "> ## Status\n> This is a draft.": "This is a draft.",
    "Part of #3\n_This is still a draft_": "_This is still a draft_",
    "Status:\n**Draft while CI runs.**": "Draft while CI runs.",
    "| Status | This is a draft |": "Status | This is a draft |",
    "This PR is a draft while I measure.": "This PR is a draft while I measure.",
    "The results follow…": "The results follow…",
}
FINISHED = [
    None,
    "",
    MEASURED,
    # Of merged pull requests: #832, #743 and #199.
    "No model: runs follow one another, and nothing else acts on what they start.",
    "- No model: a Mac reads one archive that is uploaded after its sums, as before, and a run's attempts follow each other.",
    "preview made: its scenario follows once both are in.",
    "The numbers follow:\n\n| Before | After |",
    "The numbers are below. More pull requests follow.",
    # A word for proof in the line above is not in the sentence.
    "## Results\nTwo more changes follow.",
    "Closes #1, which had no numbers\nTwo more changes follow.",
    "The numbers follow `docs/a.md`.",
    "The reviewer read it while\nthis is a draft of nothing.",
    # A semicolon begins no sentence, as a cell of a table does. Of #1172, where the reviewer found it.
    "The record is kept; this is a draft of it.",
    "It said that this is a draft, and the reviewer read it while this was a draft.",
    # What it says of others, as the text of the pull request that built this does.
    "It finds `This is a draft`, ``Draft while `x` ``, \"the numbers follow.\" and “The runs\nfollow.”",
    "<!-- This is a draft.\n\nThe numbers follow. -->\nDone.",
    "Before:\n\n```text\nThis is a draft.\n\nThe numbers follow.\n```\nDone.",
]

# Pull requests as GitHub had them (#2120): their files, the checks `walk` on that commit, and the annotations of the one
# that ended. The first four went to QA with a step of their own that was red, and the next four are how each was mended.
# #1817 changed `unread` while `dashboard` failed for a fault of main (#1841).
WALKS = {walk["commit"]: walk for walk in json.loads(Path(__file__).with_name("walk_answers_test.json").read_text("utf-8"))}
RED = {
    "15119eb8": "drains: a day after a move began, its visitors go to a server without a certificate only once the activity log can say so",
    "d2f76db1": "machines: a server the autoscaler added is Weft's only once the activity log can say so, and no second one is made meanwhile",
    "6786b88c": "dashboard: an app that went over its memory says so above its project's deployments, which leads to the setting that gives it more",
    "efd1ee00": "hygiene: someone who asked to be told by webhook when a server needs attention is told",
}
OF_OTHERS = ("c7fd2ed1", "9ce3a987", "6f44d587", "241e4b6c", "b10db16d")


def note(title, message="it did not", level="failure"):
    return {"annotation_level": level, "title": title, "message": message}


def walk(conclusion, number, status="completed"):
    return {"id": number, "name": "walk", "status": status, "conclusion": conclusion}


class TheStep(unittest.TestCase):
    def found(self, files, notes):
        both = [script.own_step([{"filename": name} for name in files], notes) for script in (claim, brief)]
        self.assertEqual(both[0], both[1])
        return both[0]

    def test_both_scripts_find_it_in_what_github_answered(self):
        for commit, answer in WALKS.items():
            with self.subTest(commit=commit):
                self.assertEqual(self.found(answer["files"], answer["annotations"]), RED.get(commit))

    def test_the_first_that_failed_is_named_also_among_those_that_have_no_annotation_of_their_own(self):
        # GitHub gives the last one first, and that is `3 more` here.
        notes, own = WALKS["b10db16d"]["annotations"], "tools/walk/areas/dashboard.mjs"
        self.assertRegex(self.found([own], notes), r"\Adashboard: a team with a project in production, a preview, ")
        self.assertEqual(
            self.found([own], [note for note in notes if note["title"] in ("", "3 more")]),
            "dashboard: a project is made from the form, deployed at once, and deleted once its name is typed",
        )
        more = note("2 more", "2 more: shop: it sells; twice; env: it is set: at once")
        for area, step in {"shop": "shop: it sells; twice", "env": "env: it is set: at once", "sho": None}.items():
            self.assertEqual(self.found([f"tools/walk/areas/{area}.mjs"], [more]), step)

    def test_what_names_no_step_of_an_area_it_changes_is_none(self):
        shop = "tools/walk/areas/shop.mjs"
        for title in ("The walk could not start", "the walk of 1.json was stopped before it ended", "", None, "shopping: a", "env: shop: a"):
            self.assertIsNone(self.found([shop], [note(title, "shop: it sells")]), title)
        self.assertIsNone(self.found([shop], [note("shop: it sells", level="notice")]))
        for file in ("tools/walk/recorded/shop.txt", "tools/walk/shop.mjs", "tools/walk/areas/shop.mjs.md", "tools/walk/areas/x/shop.mjs"):
            self.assertIsNone(self.found([file], [note("shop: it sells")]), file)
        self.assertEqual(self.found([shop], [note("shop: the area ended early")]), "shop: the area ended early")


class TheSentence(unittest.TestCase):
    def test_both_scripts_find_the_same_one(self):
        for script in (claim, brief):
            for text, sentence in NOT_YET.items():
                with self.subTest(script=script.__name__, text=text):
                    self.assertEqual(script.unfinished(text), sentence)

    def test_neither_finds_one_in_a_text_that_is_finished_or_speaks_of_others(self):
        for script in (claim, brief):
            for text in FINISHED:
                with self.subTest(script=script.__name__, text=text):
                    self.assertIsNone(script.unfinished(text))

    def test_the_longest_text_github_takes_is_read_at_once(self):
        for part in ("runs follow x ", "runs ", "`", "` ", "`a``", '"', "<!--", "```\n", "\n ", "_", "> ", "\n_", "# x\n", "Closes #1\n"):
            with self.subTest(part=part):
                began = time.monotonic()
                claim.unfinished((part * 65536)[:65536])
                self.assertLess(time.monotonic() - began, 5)


class NotForQa(ToTheFixer):
    def pull(self, label="needs-qa", body=AS_IT_WAS, **more):
        self.hub.pull(label, body=body, **more)

    def test_a_claim_is_told_the_sentence_and_what_to_do_and_leaves_none(self):
        self.pull()
        said = self.ask("needs-qa", 7)
        self.assertRegex(said, r"\Aunfinished 7 .*‹This is a draft while .*; the numbers follow\.›.*, and stop\Z")
        self.assertRegex(said, r'--to needs-fix --why "[^"]*the numbers follow[^"]*"')
        self.assertEqual((self.hub.labels(7), self.hub.eyes[7], self.hub.changed()), (["needs-qa"], [], []))
        self.assertEqual([asked for asked in self.hub.asked if asked == f"GET {ITEM}"], [f"GET {ITEM}"])

    def test_the_fixer_gets_it_as_the_line_says(self):
        self.pull()
        why = self.ask("needs-qa", 7).partition('--why "')[2].partition('"')[0]
        self.assertEqual(self.move("--why", why), "moved 7")
        self.assertIn(SENTENCE, self.hub.words()[0])
        self.assertEqual(self.ask("needs-fix", 7), "mine 7")

    def test_nothing_in_the_sentence_means_something_to_a_shell(self):
        self.pull(body='This is a draft › $(id) \\ ` and "')
        self.assertIn("‹This is a draft ' '(id) ' ' and '›", self.ask("needs-qa", 7))

    def test_next_goes_on_to_one_that_is_finished(self):
        self.pull()
        self.assertEqual(self.ask("needs-qa", "next"), "none")
        self.assertEqual(self.hub.changed(), [])
        self.hub.item(8, "needs-qa", minutes=60, pull_request={}, draft=False, body=MEASURED)
        self.assertEqual(self.ask("needs-qa", "next"), "mine 8")
        self.assertEqual(self.hub.eyes[7], [])

    def test_a_move_from_another_label_is_refused_and_changes_nothing(self):
        for label in ("needs-fix", "building"):
            with self.subTest(label=label):
                self.pull(label)
                said = self.ask(label, 7, "--to", "needs-qa")
                self.assertRegex(said, r"\Aunfinished 7 nothing was changed: .*‹This is a draft .*›.*Finish it first")
                self.assertEqual((self.hub.labels(7), self.hub.changed()), ([label], []))
                self.assertEqual(self.hub.asked, [f"GET {ITEM}"])

    def test_the_same_label_is_put_on_again(self):
        self.pull()
        self.assertEqual(self.ask("needs-qa", 7, "--to", "needs-qa"), "moved 7")
        self.assertEqual(self.hub.labels(7), ["needs-qa"])

    def test_a_finished_one_is_claimed_and_moved(self):
        self.pull(body=MEASURED)
        self.assertEqual(self.ask("needs-qa", 7), "mine 7")
        self.pull("needs-fix", body=MEASURED)
        self.assertEqual(self.ask("needs-fix", 7, "--to", "needs-qa"), "moved 7")

    def test_what_is_gone_or_taken_is_said_first_and_no_other_label_asks(self):
        self.pull("review-pass")
        self.assertEqual(self.ask("needs-qa", 7), "gone 7")
        self.assertEqual(self.ask("needs-fix", 7, "--to", "needs-qa"), "gone 7")
        self.assertEqual(self.ask("review-pass", 7), "mine 7")
        self.pull()
        self.hub.eyes[7] = [self.hub.reaction(5)]
        self.assertEqual(self.ask("needs-qa", 7), "taken 7")
        self.pull("needs-fix", comments=[BLOCK])
        self.assertEqual(self.ask("needs-fix", 7), "mine 7")


class ItsOwnStep(ToTheFixer):
    ASKED = f"GET {ITEM.replace('issues/7', 'commits/pull/7/head/check-runs')}?check_name=walk&filter=all&per_page=100&page=1"

    def pull(self, *walks, files=("tools/walk/areas/shop.mjs",), notes=(note("shop: it sells"),), label="needs-qa"):
        self.hub.pull(label, body=MEASURED)
        self.hub.walks, self.hub.files = list(walks), list(files)
        self.hub.notes = {run["id"]: list(notes) for run in walks}

    def as_it_was(self, commit):
        answer = WALKS[commit]
        self.pull(*answer["check_runs"], files=answer["files"], notes=answer["annotations"])

    def test_a_claim_is_told_the_step_and_what_to_do_and_leaves_none(self):
        for commit, step in RED.items():
            with self.subTest(commit=commit):
                self.as_it_was(commit)
                said, step = self.ask("needs-qa", 7), step.replace('"', "'")
                self.assertTrue(said.startswith(f"unfinished 7 its own step of the walk fails: ‹{step}›. "), said)
                self.assertRegex(said, r'--to needs-fix --why "[^"]*‹[^"]*›[^"]*", and stop\Z')
                self.assertEqual((self.hub.labels(7), self.hub.eyes[7], self.hub.changed()), (["needs-qa"], [], []))
                self.assertEqual(self.ask("needs-qa", "next"), "none")

    def test_the_commit_that_mended_it_and_a_fault_of_main_in_another_area_are_let_through(self):
        for commit in OF_OTHERS:
            with self.subTest(commit=commit):
                self.as_it_was(commit)
                self.assertEqual(self.ask("needs-qa", 7), "mine 7")

    def test_the_newest_walk_that_ended_with_an_answer_is_judged(self):
        red, green = walk("failure", 2), walk("success", 3)
        says = "unfinished 7 its own step"
        for walks, begins in (
            # The walk of the draft was red, and the one that leaving draft started still runs.
            ([walk("skipped", 1), red, walk(None, 3, "in_progress")], says),
            ([red, walk(None, 3, "queued")], says),
            ([walk("cancelled", 3), red], says),
            ([red, walk("skipped", 3)], says),
            ([walk("success", 1), red], says),
            ([green, red], "mine 7"),
            ([walk(None, 1, "in_progress")], "mine 7"),
            ([walk("cancelled", 1)], "mine 7"),
            ([walk("skipped", 1)], "mine 7"),
            ([], "mine 7"),
        ):
            with self.subTest(walks=walks):
                self.pull(*walks)
                self.assertTrue(self.ask("needs-qa", 7).startswith(begins))

    def test_only_a_red_one_makes_more_than_one_call(self):
        ordinary = []
        for walks in ([], [walk("success", 1)], [walk("cancelled", 1)], [walk(None, 1, "queued")]):
            self.pull(*walks)
            self.ask("needs-qa", 7)
            ordinary.append(self.hub.asked)
            self.assertEqual([asked for asked in self.hub.asked if "check-runs" in asked or "/pulls/" in asked], [self.ASKED])
        self.assertTrue(all(asked == ordinary[0] for asked in ordinary))
        self.pull(walk("failure", 1))
        self.ask("needs-qa", 7)
        self.assertEqual(sum("/annotations?" in asked or "/pulls/7/files?" in asked for asked in self.hub.asked), 2)

    def test_the_fixer_gets_it_as_the_line_says_and_nothing_in_it_means_something_to_a_shell(self):
        self.pull(walk("failure", 1), notes=[note('shop: it › $(id) \\ ` "sells"\n\u202enow')])
        said = self.ask("needs-qa", 7)
        self.assertIn("‹shop: it ' '(id) ' ' 'sells' now›", said)
        why = said.partition('--why "')[2].partition('"')[0]
        self.assertEqual(self.move("--why", why), "moved 7")
        self.assertIn("‹shop: it ", self.hub.words()[0])
        self.assertEqual(self.ask("needs-fix", 7), "mine 7")

    def test_next_goes_on_to_another(self):
        self.pull(walk("failure", 1))
        self.hub.item(8, "needs-qa", minutes=60, pull_request={}, draft=False, body=MEASURED)
        self.assertEqual(self.ask("needs-qa", "next"), "mine 8")
        self.assertEqual(self.hub.eyes[7], [])

    def test_a_move_and_another_label_do_not_look_at_the_walk(self):
        self.pull(walk("failure", 1), label="needs-fix")
        self.assertEqual(self.ask("needs-fix", 7, "--to", "needs-qa"), "moved 7")
        self.pull(walk("failure", 1), label="review-pass")
        self.assertEqual(self.ask("review-pass", 7), "mine 7")
        self.assertNotIn(self.ASKED, self.hub.asked)

    def test_a_walk_github_does_not_tell_of_is_an_error_and_leaves_no_claim(self):
        for path in ("/check-runs", "/annotations", "/pulls/7/files"):
            with self.subTest(path=path):
                self.pull(walk("failure", 1))
                self.hub.fails = path
                self.assertTrue(self.ask("needs-qa", 7).startswith("error 7 "))
                self.assertEqual(self.hub.changed(), [])


if __name__ == "__main__":
    unittest.main()
