"""What claim.py answers for a pull request whose own text says that it is not finished: over the made-up GitHub of
claim_test.py. And that brief.py, one file too, finds the same sentences. No network."""

import sys
import time
import unittest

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


if __name__ == "__main__":
    unittest.main()
