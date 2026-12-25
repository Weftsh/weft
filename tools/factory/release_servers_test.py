"""What `release.py servers` answers and opens, over a small `origin` and a made-up GitHub (release_section_test.py). No
network.

main names 0.1.14 for the hosted servers. v0.1.15 is out from a branch of its own, and main never got its section."""

import contextlib
import io
import sys
import unittest

sys.dont_write_bytecode = True
from release_test import SECTION, release
from claim_test import REPO, ago
from release_section_test import ENTRY, LINK, OLDER, TOP, Section

CONF = ".github/deploy/control-plane.public.env"
FORWARD, BACK, COMES = "claude/hosted-servers-0.1.15", "claude/hosted-servers-back-0.1.14", "claude/changelog-0.1.15"
# As the file is: a comment that shows such a line comes before it, and other settings after it.
ABOVE = "WEFT_MCP_URL=https://mcp.weft.sh\n\n# A line as this one names the release:\n# WEFT_RELEASE_VERSION=0.1.9\n"
LINE, BELOW = "WEFT_RELEASE_VERSION=0.1.14\n", "\n# The log lines.\nWEFT_POSTHOG_LOGS=1\n"


class Servers(Section):
    COMMAND = "servers"

    def setUp(self):
        super().setUp()
        self.names(ABOVE + LINE + BELOW)
        for tag in ("v0.1.14", "v0.1.16"):
            url = f"https://github.com/{REPO}/releases/tag/{tag}"
            out = {"tag_name": tag, "draft": False, "published_at": ago(700), "html_url": url}
            self.hub.lists[f"repos/{REPO}/releases"].append(out)
        for tag in ("v0.1.14", "v0.1.9"):
            self.git("tag", tag, "main")
        self.released(SECTION.replace("0.1.15", "0.1.16"), "0.1.16")
        self.clone()

    def names(self, conf):
        """What main's file says from now on."""
        self.git("checkout", "-q", "main")
        (self.there / CONF).parent.mkdir(parents=True, exist_ok=True)
        (self.there / CONF).write_bytes(conf.encode())
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "Settings")

    def conf(self, commit=FORWARD):
        return self.git("show", f"{commit}:{CONF}") + "\n"

    def changed(self, name=FORWARD):
        return self.git("diff", "--name-only", f"{name}^", name).split()

    def merged(self, name):
        """The newest pull request, which is from this branch, is merged."""
        self.git("checkout", "-q", "main")
        self.git("merge", "-q", "--no-ff", name, "-m", "Merge")
        self.assertEqual(self.hub.pulls[-1]["head"]["ref"], name)
        self.hub.pulls[-1]["state"] = "closed"

    def body(self):
        """The text of the pull request that was opened last."""
        return [call[1]["body"] for call in self.hub.calls if call[0] == "open"][-1]


class Forward(Servers):
    def test_one_pull_request_changes_the_line_where_it_is_and_brings_the_section(self):
        said = self.said(2, "--apply")
        self.assertEqual(said.splitlines()[-1], f"{LINK}/70 is open, and not merged yet. Look again later.")
        (_, fields), label = self.hub.calls
        about = (fields["title"], fields["head"], fields["base"])
        self.assertEqual(about, ("Move the hosted servers to 0.1.15", FORWARD, "main"))
        self.assertEqual(label, ("label", 70, {"labels[]": "needs-qa"}))
        self.assertEqual(self.changed(), [CONF, "CHANGELOG.md"])
        self.assertEqual(self.conf(), ABOVE + LINE.replace("14", "15") + BELOW)
        self.assertEqual(self.file(FORWARD), TOP + ENTRY + "\n" + OLDER)

    def test_its_text_says_from_where_to_where_and_the_way_back(self):
        self.said(2, "--apply")
        body = self.body()
        self.assertIn("from **0.1.14** to", body)
        self.assertIn(f"[0.1.15](https://github.com/{REPO}/releases/tag/v0.1.15)", body)
        self.assertIn("0.1.15's section", body)
        self.assertRegex(body, r"\*\*Undo:\*\* .*`weft agents halt` first.*servers --back 0\.1\.14 --apply`")
        self.assertNotIn("To be closed", body)

    def test_main_has_the_section(self):
        self.main_has(SECTION + "\n" + OLDER)
        self.said(2, "--apply")
        self.assertEqual(self.changed(), [CONF])
        self.assertNotIn("section", self.body())

    def test_without_apply_it_shows_the_same_and_changes_nothing(self):
        said = self.said(2)
        self.assertIn(f"branch   {FORWARD}\ntitle    Move the hosted servers to 0.1.15\n", said)
        self.assertIn("\n-WEFT_RELEASE_VERSION=0.1.14\n+WEFT_RELEASE_VERSION=0.1.15\n", said)
        self.assertIn("\n+## 0.1.15 (2026-12-23)\n", said)
        self.assertIn("--apply", said.splitlines()[-1])
        self.nothing()

    def test_main_names_no_release(self):
        for before, between in ((ABOVE + BELOW, ""), (ABOVE + BELOW.rstrip("\n"), "\n")):
            with self.subTest(before):
                self.names(before)
                self.hub.pulls.clear()
                self.git("update-ref", "-d", f"refs/heads/{FORWARD}")
                self.clone()
                self.said(2, "--apply")
                self.assertEqual(self.conf(), before + between + "WEFT_RELEASE_VERSION=0.1.15\n")
                body = self.body()
                self.assertIn("The repository named none before", body)
                self.assertIn("/etc/weft/control-plane.env", body)
                self.assertRegex(body, r"\*\*Undo:\*\* .*`weft agents halt` first.*revert this pull request")
                self.assertNotIn("--back", body)

    def test_of_two_lines_the_last_one_counts_as_the_deploy_reads_it(self):
        self.names("WEFT_RELEASE_VERSION=0.1.16\n" + ABOVE + "  WEFT_RELEASE_VERSION=0.1.14 \n" + BELOW)
        self.said(2, "--apply")
        self.assertEqual(self.conf(), "WEFT_RELEASE_VERSION=0.1.16\n" + ABOVE + "  WEFT_RELEASE_VERSION=0.1.15 \n" + BELOW)


class Backward(Servers):
    def setUp(self):
        super().setUp()
        self.main_has(SECTION + "\n" + OLDER)
        self.names(ABOVE + LINE.replace("14", "15") + BELOW)

    def test_changes_the_one_line_and_the_section_stays(self):
        said = self.said(2, "--back", "--apply", version="0.1.14")
        self.assertIn(f"{LINK}/70 is open", said.splitlines()[-1])
        self.assertEqual(self.changed(BACK), [CONF])
        self.assertEqual(self.conf(BACK), ABOVE + LINE + BELOW)
        self.assertEqual(self.file(BACK), SECTION + "\n" + OLDER)
        body = self.body()
        self.assertIn("back from **0.1.15** to", body)
        self.assertIn(f"[0.1.14](https://github.com/{REPO}/releases/tag/v0.1.14)", body)
        self.assertIn("`weft agents halt` first", body)

    def test_without_apply_it_shows_the_same_and_changes_nothing(self):
        said = self.said(2, "--back", version="0.1.14")
        self.assertIn("\n-WEFT_RELEASE_VERSION=0.1.15\n+WEFT_RELEASE_VERSION=0.1.14\n", said)
        self.nothing()

    def test_what_it_refuses(self):
        self.assertIn("not lower than 0.1.15", self.said(1, "--back", "--apply", version="0.1.16"))
        self.assertIn("v0.1.13 is no release of", self.said(1, "--back", "--apply", version="0.1.13"))
        self.assertIn("no section for 0.1.9", self.said(1, "--back", "--apply", version="0.1.9"))
        self.names(ABOVE + BELOW)
        self.assertIn("main names no release", self.said(1, "--back", "--apply", version="0.1.14"))
        self.nothing()


class Refused(Servers):
    def test_what_is_no_version_or_not_out(self):
        for wrong in ("v0.1.15", "0.1", "0.1.15\n"):
            with self.assertRaises(SystemExit) as end, contextlib.redirect_stderr(io.StringIO()):
                release.main([REPO, "servers", wrong, "--apply"])
            self.assertEqual(end.exception.code, 1)
        self.assertIn("v0.1.17 is no release of", self.said(1, "--apply", version="0.1.17"))
        self.assertIn("v0.2.0 is a draft", self.said(1, "--apply", version="0.2.0"))
        self.nothing()

    def test_a_version_lower_than_the_one_main_names(self):
        self.assertIn("lower than 0.1.14", self.said(1, "--apply", version="0.1.9"))
        # By version and not by letter: 0.1.9 is older than 0.1.14, and a candidate older than its release.
        self.names(LINE.replace("0.1.14", "0.1.15-rc.1"))
        self.said(2, "--apply")
        self.assertEqual(self.opened(), [("open", FORWARD), ("label", 70)])

    def test_neither_main_nor_the_release_has_the_section(self):
        self.released(TOP + OLDER)
        self.assertIn("nor that of v0.1.15 has a section for 0.1.15", self.said(1, "--apply"))
        self.nothing()

    def test_main_names_what_is_no_version(self):
        for wrong in ("", "latest", '"0.1.14"'):
            self.names(f"WEFT_RELEASE_VERSION={wrong}\n")
            for more in ((), ("--back",)):
                self.assertIn("no version", self.said(1, "--apply", *more))
        self.nothing()


class Already(Servers):
    def test_main_names_it(self):
        for more in ((), ("--back",)):
            self.assertIn("main names 0.1.14 already", self.said(0, "--apply", *more, version="0.1.14"))
        self.nothing()

    def test_the_way_back_names_what_would_still_move_the_servers(self):
        self.hub.pull(FORWARD)
        self.hub.pull("claude/hosted-servers-back-0.1.9")
        for more in ((), ("--apply",)):
            last = self.said(0, "--back", *more, version="0.1.14").splitlines()[-1]
            self.assertRegex(last, f"main names 0.1.14 already.*To be closed.*{LINK}/70.*{LINK}/71")
        self.assertNotIn(LINK, self.said(0, "--apply", version="0.1.14"))
        self.nothing()


class Again(Servers):
    def test_forward_back_and_forward_again(self):
        self.said(2, "--apply")
        self.merged(FORWARD)
        self.said(0, "--apply")
        self.said(2, "--back", "--apply", version="0.1.14")
        self.merged(BACK)
        self.assertEqual(self.file("main"), TOP + ENTRY + "\n" + OLDER)
        self.said(2, "--apply")
        self.assertEqual(self.changed(f"{FORWARD}-2"), [CONF])
        self.merged(f"{FORWARD}-2")
        self.said(2, "--back", "--apply", version="0.1.14")
        opened = [name for what, name in self.opened() if what == "open"]
        self.assertEqual(opened, [FORWARD, BACK, f"{FORWARD}-2", f"{BACK}-2"])

    def test_its_pull_request_is_open(self):
        self.said(2, "--apply")
        self.opened()
        for more in ((), ("--apply",)):
            self.assertIn(f"{LINK}/70 is open", self.said(2, *more).splitlines()[-1])
        self.nothing(FORWARD)

    def test_it_broke_off_after_the_branch_or_after_the_pull_request(self):
        self.breaks_off("before", "/pulls")
        self.nothing(FORWARD)
        # Its branch is held to the same change there, though main has the section by now.
        self.main_has(SECTION + "\n" + OLDER)
        self.breaks_off("after", "/pulls")
        self.assertEqual(self.opened(), [("open", FORWARD)])
        self.said(2, "--apply")
        self.assertEqual(self.opened(), [("label", 70)])

    def test_a_branch_that_changes_something_else_is_left_alone(self):
        self.git("checkout", "-q", "-B", FORWARD, "main")
        (self.there / CONF).write_text(ABOVE + LINE.replace("14", "16") + BELOW)
        self.git("commit", "-q", "-a", "-m", "By hand")
        self.git("checkout", "-q", "main")
        self.assertIn(f"the branch {FORWARD} is there", self.said(1, "--apply"))
        self.nothing(FORWARD)


class AnotherIsOpen(Servers):
    def test_forward_refuses_and_names_it(self):
        for name in ("claude/hosted-servers-0.1.16", BACK, "claude/hosted-servers-back-0.1.9-2"):
            with self.subTest(name):
                self.hub.pulls.clear()
                self.hub.pull(name)
                for more in ((), ("--apply",)):
                    self.assertIn(f"{LINK}/70", self.said(1, *more).splitlines()[-1])
                self.nothing()

    def test_one_that_is_closed_or_from_a_fork_or_of_something_else_is_none(self):
        self.hub.pull("claude/hosted-servers-0.1.16", state="closed")
        self.hub.pull("claude/hosted-servers-0.1.16", owner="stranger")
        self.hub.pull("claude/issue-787-hosted-servers-0.1.16")
        self.said(2, "--apply")
        self.assertEqual(self.opened(), [("open", FORWARD), ("label", 73)])

    def test_the_way_back_does_not_wait_and_names_it(self):
        self.main_has(SECTION + "\n" + OLDER)
        self.names(LINE.replace("14", "15"))
        self.hub.pull("claude/hosted-servers-0.1.16")
        self.hub.pull("claude/hosted-servers-back-0.1.9")
        for more in ((), ("--apply",), ("--apply",)):
            last = self.said(2, "--back", *more, version="0.1.14").splitlines()[-1]
            self.assertRegex(last, f"To be closed.*{LINK}/70.*{LINK}/71")
        self.assertRegex(self.body(), rf"\*\*To be closed\b.*{LINK}/70.*{LINK}/71")
        self.assertEqual(self.opened(), [("open", BACK), ("label", 72)])

    def test_one_of_section_is_named_to_be_closed(self):
        self.hub.pull(COMES)
        last = self.said(2, "--apply").splitlines()[-1]
        self.assertRegex(last, f"To be closed.*{LINK}/70")
        self.assertRegex(self.body(), rf"\*\*To be closed\b.*{LINK}/70")
        self.assertEqual(self.changed(), [CONF, "CHANGELOG.md"])

    def test_one_of_section_is_not_named_once_main_has_it(self):
        self.main_has(SECTION + "\n" + OLDER)
        self.hub.pull(COMES)
        self.assertNotIn("To be closed", self.said(2, "--apply"))


class AtTheSameMoment(Servers):
    """Another one opens after this call looked and before it opened its own (specs/tla/ReleaseServers.tla)."""

    def setUp(self):
        super().setUp()
        self.main_has(SECTION + "\n" + OLDER)
        self.names(ABOVE + LINE.replace("14", "15") + BELOW)

    def meanwhile(self, *names, when="before"):
        """These are opened right before this call opens its own, or right after."""

        def opens(path):
            if path.endswith("/pulls"):
                setattr(self.hub, when, lambda path: None)
                for name in names:
                    self.hub.pull(name)

        setattr(self.hub, when, opens)

    def last(self, code, *more, version):
        return self.said(code, "--apply", *more, version=version).splitlines()[-1]

    def test_the_way_back_names_the_one_that_goes_forward(self):
        self.meanwhile("claude/hosted-servers-0.1.16")
        last = self.last(2, "--back", version="0.1.14")
        self.assertRegex(last, f"^{LINK}/71 is open.*To be closed, because it changes the same line: {LINK}/70$")

    def test_the_one_that_goes_forward_gives_way_to_the_way_back(self):
        for when, own, back in (("before", 71, 70), ("after", 70, 71)):
            with self.subTest(when):
                self.hub.pulls.clear()
                self.git("update-ref", "-d", "refs/heads/claude/hosted-servers-0.1.16")
                self.clone()
                self.meanwhile(BACK, when=when)
                self.assertRegex(self.last(1, version="0.1.16"), f"changes the same line: {LINK}/{back}. To be closed: {LINK}/{own}$")
                # The same answer when it is asked again.
                self.assertRegex(self.last(1, version="0.1.16"), f"same line: {LINK}/{back}. To be closed: {LINK}/{own}$")

    def test_of_two_that_go_forward_both_say_that_the_first_stays(self):
        self.released(SECTION.replace("0.1.15", "0.1.18"), "0.1.18")
        out = {"tag_name": "v0.1.18", "draft": False, "published_at": ago(60), "html_url": "https://github.com/o/r"}
        self.hub.lists[f"repos/{REPO}/releases"].append(out)
        self.meanwhile("claude/hosted-servers-0.1.18")
        self.assertRegex(self.last(1, version="0.1.16"), f"same line: {LINK}/70. To be closed: {LINK}/71$")
        self.assertRegex(self.last(2, version="0.1.18"), f"^{LINK}/70 is open.*To be closed.*: {LINK}/71$")

    def test_of_two_ways_back_both_say_that_the_newest_stays(self):
        self.git("tag", "-f", "v0.1.9", "main")
        self.main_has(SECTION + "\n" + OLDER + "\n" + OLDER.replace("0.1.14", "0.1.9"))
        self.meanwhile("claude/hosted-servers-back-0.1.9")
        self.assertRegex(self.last(2, "--back", version="0.1.14"), f"^{LINK}/71 is open.*To be closed.*: {LINK}/70$")
        self.hub.lists[f"repos/{REPO}/releases"].append({**self.hub.lists[f"repos/{REPO}/releases"][-1], "tag_name": "v0.1.9"})
        self.assertRegex(self.last(1, "--back", version="0.1.9"), f"same line: {LINK}/71. To be closed: {LINK}/70$")

    def test_one_of_section_is_named(self):
        self.main_has(TOP + OLDER)
        self.names(ABOVE + LINE + BELOW)
        self.meanwhile(COMES)
        self.assertRegex(self.last(2, version="0.1.15"), f"^{LINK}/71 is open.*To be closed.*same section: {LINK}/70$")

    def test_github_does_not_answer_the_second_look(self):
        def stops(path):
            if path.endswith("/labels"):
                self.hub.fails = "GET .*/pulls"

        self.hub.after = stops
        last = self.last(1, "--back", version="0.1.14")
        self.assertRegex(last, f"^It could not go on: {LINK}/70 is open.*run this again.*GitHub did not answer")


class SectionWaits(Servers):
    """`section` opens none while a pull request of `servers` brings the same lines."""

    COMMAND = "section"

    def servers(self, version="0.1.15"):
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(release.main([REPO, "servers", version, "--apply"]), 2)
        self.opened()

    def test_for_the_one_that_brings_it(self):
        self.servers()
        for more in ((), ("--apply",)):
            self.assertRegex(self.said(2, *more).splitlines()[-1], f"^{LINK}/70 is open, and brings the section")
        self.nothing(FORWARD)
        self.merged(FORWARD)
        self.assertIn("main has it already", self.said(0, "--apply"))

    def test_its_own_is_to_be_closed_when_that_one_opened_at_the_same_moment(self):
        def opens(path):
            if path.endswith("/pulls"):
                self.hub.before = lambda path: None
                self.servers()

        self.hub.before = opens
        # And when it is asked again, as after a call that broke off.
        for _ in range(2):
            last = self.said(2, "--apply").splitlines()[-1]
            self.assertRegex(last, f"^{LINK}/70 is open, and brings the section.*To be closed.*: {LINK}/71$")

    def test_not_for_another_versions_or_one_that_does_not_bring_it(self):
        self.servers("0.1.16")
        self.git("branch", FORWARD, "main")
        self.hub.pull(FORWARD)
        self.said(2, "--apply")
        self.assertEqual(self.opened(), [("open", COMES), ("label", 72)])


class NoAnswer(Servers):
    def test_github_does_not_answer(self):
        for fails, left in (("GET .*/releases", []), ("GET .*/pulls", []), ("POST .*/pulls", [FORWARD])):
            with self.subTest(fails):
                self.hub.fails = fails
                self.assertIn("It could not go on: GitHub did not answer", self.said(1, "--apply"))
                self.nothing(*left)

    def test_origin_does_not_answer(self):
        self.there.rename(self.there.with_name("gone"))
        self.assertIn("It could not go on: git fetch ended with 128", self.said(1, "--apply"))
        self.there.with_name("gone").rename(self.there)


if __name__ == "__main__":
    unittest.main()
