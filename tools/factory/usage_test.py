"""What usage.py records of made-up transcripts, over a made-up GitHub in place of the `gh` program. No network."""

import base64
import contextlib
import io
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

sys.dont_write_bytecode = True
import usage

ROOT = pathlib.Path(__file__).parents[2]
HOOKS = json.loads((ROOT / ".claude/settings.json").read_text())["hooks"]
SECRET = "made-up-secret-7f3a"
FIRST = (
    f"You are the builder for Weft. {SECRET}\n<github-trigger-context>\n  Repository: x/y\n"
    "  Issue: #7 — https://github.com/x/y/issues/7\n</github-trigger-context>"
)


def user(content, at="2026-12-23T10:00:00.000Z"):
    return {"type": "user", "timestamp": at, "message": {"role": "user", "content": content}}


def answer(id, output=5, model="claude-a", at="2026-12-23T10:05:00.000Z", content=(), **more):
    counts = {"input_tokens": 1, "output_tokens": output, "cache_creation_input_tokens": 10}
    counts |= {"cache_read_input_tokens": 100, **more}
    message = {"id": id, "role": "assistant", "model": model, "usage": counts, "content": list(content)}
    return {"type": "assistant", "timestamp": at, "message": message}


def ran(command, printed, id="t1"):
    """A command and what it printed, as two lines of a transcript."""
    use = {"type": "tool_use", "id": id, "name": "Bash", "input": {"command": command}}
    return [answer(f"m-{id}", content=[use]), user([{"type": "tool_result", "tool_use_id": id, "content": printed}])]


class GitHub:
    """One repository with its files, asked as `gh api -i -X <method> <path>` asks."""

    def __init__(self, visibility="private"):
        self.visibility, self.files, self.asked, self.fails = visibility, {}, [], []

    def run(self, argv, input=None, timeout=None, **_):
        assert argv[:4] == ["gh", "api", "-i", "-X"], argv
        assert 0 < timeout <= 30, timeout
        method, path = argv[4], argv[5]
        self.asked.append(f"{method} {path}")
        code, body = self.fails.pop(0) if self.fails else self.answer(method, path, input)
        if code == "hangs":
            raise subprocess.TimeoutExpired("gh", timeout)
        printed = f"HTTP/2.0 {code} Said\r\nA: b\r\n\r\n{json.dumps(body)}" if code else ""
        return subprocess.CompletedProcess(argv, 0 if code and code < 300 else 1, printed, "")

    def answer(self, method, path, input):
        if path == "repos/o/kept":
            return 200, {"visibility": self.visibility, "private": self.visibility != "public"}
        name = path.removeprefix("repos/o/kept/contents/")
        old = self.files.get(name)
        if method == "GET":
            there = {"sha": str(len(old or "")), "content": base64.encodebytes((old or "").encode()).decode()}
            return (200, there) if old else (404, {})
        sent = json.loads(input)
        if sent.get("sha") != (str(len(old)) if old else None):
            return 409, {}
        self.files[name] = base64.b64decode(sent["content"]).decode()
        return 200 if old else 201, {}


class Case(unittest.TestCase):
    def setUp(self):
        there = tempfile.TemporaryDirectory()
        self.addCleanup(there.cleanup)
        self.home = pathlib.Path(there.name)
        self.hub, self.clock = GitHub(), 0.0
        self.env = {"CLAUDE_CONFIG_DIR": there.name, "CLAUDE_CODE_SESSION_ID": "abc-1", "CLAUDE_CODE_REMOTE": "true"}
        self.env |= {"CLAUDE_CODE_REMOTE_SESSION_ID": "cse_1", "FACTORY_ACCOUNT": "duet"}

    def write(self, lines, name="abc-1.jsonl"):
        file = self.home / "projects/-home-user" / name
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text("".join((line if isinstance(line, str) else json.dumps(line)) + "\n" for line in lines))

    def sleep(self, seconds):
        self.clock += seconds

    def run_it(self):
        """What it printed: the line, and what it said beside it. It always ends well."""
        out, said = io.StringIO(), io.StringIO()
        with (
            mock.patch.dict(os.environ, self.env, clear=True),
            mock.patch.object(usage.subprocess, "run", side_effect=self.hub.run),
            mock.patch.object(usage.time, "sleep", side_effect=self.sleep),
            mock.patch.object(usage.time, "monotonic", side_effect=lambda: self.clock),
            contextlib.redirect_stdout(out),
            contextlib.redirect_stderr(said),
        ):
            self.assertEqual(usage.main([]), 0)
        return out.getvalue(), said.getvalue()

    def record(self, lines):
        self.write(lines)
        return json.loads(self.run_it()[0])


class Counts(Case):
    def test_one_line_says_the_session_what_it_did_and_the_tokens_of_each_model(self):
        last = answer("m3", model="claude-b", at="2026-12-23T11:00:00.000Z")
        self.write([user(FIRST), answer("m1"), answer("m2", 7), last])
        printed, _ = self.run_it()
        self.assertEqual(printed.count("\n"), 1)
        a = {"input": 2, "output": 12, "cache_write": 20, "cache_read": 200}
        b = {"input": 1, "output": 5, "cache_write": 10, "cache_read": 100}
        expected = {"session": "cse_1", "role": "builder", "worked_on": ["x/y#7"], "start": "2026-12-23T10:00:00Z"}
        expected |= {"end": "2026-12-23T11:00:00Z", "turns": 3, "models": {"claude-a": a, "claude-b": b}}
        self.assertEqual(json.loads(printed), {**expected, "damaged_lines": 0})

    def test_a_message_that_stands_there_more_than_once_counts_once_as_its_last_line_says(self):
        got = self.record([user(FIRST), answer("m1", 1), answer("m1", 1), answer("m2", 4), answer("m1", 9)])
        self.assertEqual((got["turns"], got["models"]["claude-a"]["output"]), (2, 13))
        self.assertEqual(got["models"]["claude-a"]["cache_read"], 200)

    def test_agents_the_session_started_count_too_and_what_they_share_with_it_once(self):
        self.write([user("You are the reviewer"), answer("m2", 3, "claude-b")], "abc-1/subagents/agent-1.jsonl")
        self.write([answer("m1"), answer("m3")], "abc-1/subagents/more/agent-2.jsonl")
        self.write([answer("other")], "another.jsonl")
        got = self.record([user(FIRST), answer("m1")])
        self.assertEqual((got["turns"], got["role"]), (3, "builder"))
        self.assertEqual(got["models"]["claude-b"]["output"], 3)

    def test_what_claude_code_wrote_itself_in_a_models_place_is_no_turn(self):
        self.assertEqual(self.record([user(FIRST), answer("m1"), answer("m2", model="<synthetic>")])["turns"], 1)

    def test_a_count_that_is_missing_is_not_known_and_never_0(self):
        for wrong in (None, "12", -1, True):
            with self.subTest(wrong=wrong):
                got = self.record([user(FIRST), answer("m1"), answer("m2", cache_read_input_tokens=wrong)])
                self.assertEqual(got["models"]["claude-a"]["cache_read"], "not known")
                self.assertEqual(got["models"]["claude-a"]["output"], 10)

    def test_nothing_but_numbers_ids_and_names_of_models_comes_out(self):
        self.env["FACTORY_USAGE_REPO"] = "o/kept"
        use = {"type": "text", "text": SECRET}
        lines = [user(FIRST), answer("m1", content=[use]), answer("m2", model=f"{SECRET} x"), '{"' + SECRET]
        lines += ran(f"cat {SECRET}", SECRET) + ran(f"claim.py x/y building 8 # {SECRET}", f"mine 8\n{SECRET}", "t2")
        lines += [{"type": SECRET, "timestamp": SECRET, "message": SECRET}, {**answer("m3"), "timestamp": SECRET}]
        self.write(lines)
        printed, said = self.run_it()
        self.assertIn('"not known": {', printed)
        self.assertNotIn(SECRET, printed + said + str(self.hub.files) + str(self.hub.asked))


class RoleAndWork(Case):
    def test_the_role_is_an_agent_of_the_table_the_first_message_starts_with(self):
        for first, role in [
            ("You are the QA tester for Weft.", "QA tester"),
            ("You are the qa tester.", "QA tester"),
            ([{"type": "text", "text": "You are the merger of Weft"}], "merger"),
            ("Hello. You are the builder", "not known"),
            ("You are the builders' friend", "not known"),
            ("You are the king", "not known"),
        ]:
            with self.subTest(first=first):
                self.assertEqual(self.record([user(first), user("You are the fixer"), answer("m1")])["role"], role)

    def test_the_agents_are_those_of_the_table_in_the_guide(self):
        section = (ROOT / "docs/working/factory.md").read_text().split("\n## The agents\n")[1].split("\n## ")[0]
        rows = re.findall(r"^\| ([^|]+?) \|", section, re.M)[1:]
        self.assertEqual([row.lower() for row in rows if row != "---"], [role.lower() for role in usage.ROLES])

    def worked_on(self, *lines, first="You are the builder"):
        return self.record([user(first), answer("m1"), *lines])["worked_on"]

    def test_what_nothing_names_is_not_known(self):
        self.assertEqual(self.worked_on(), "not known")
        self.assertEqual(self.worked_on(*ran("claim.py x/y building 8", "taken 8")), "not known")
        self.assertEqual(self.worked_on(*ran("cat notes", "mine 8\nhttps://github.com/x/y/pull/9")), "not known")

    def test_each_one_it_claimed_counts_once(self):
        claimed = ran('python3 "$d/claim.py" x/y building next', "mine 8")
        again = ran("claim.py X/Y building 7", "mine 7", "t2")
        self.assertEqual(self.worked_on(*claimed, *again, first=FIRST), ["x/y#7", "x/y#8"])
        self.assertEqual(self.worked_on(*ran('claim.py "$R" needs-qa next', "mine 7"), first=FIRST), ["x/y#7"])
        self.assertEqual(self.worked_on(*ran('claim.py "$R" needs-qa next', "mine 9")), ["#9"])

    def test_each_pull_request_it_opened_counts_however_the_answer_was_printed(self):
        whole = '{"html_url": "https://github.com/x/y/pull/9", "body": "See https://github.com/x/y/pull/3"}'
        for command, printed in [
            ("gh api -X POST repos/x/y/pulls -f title=A --jq .number", "9"),
            ('gh api "repos/x/y/pulls" --input new.json --jq .html_url', "https://github.com/x/y/pull/9"),
            ("git push && gh api repos/$R/pulls -f title=A", f"pushed\n{whole}"),
            ("gh api repos/x/y/pulls \\\n --method POST -F draft=true --jq .number", [{"type": "text", "text": "9\n"}]),
        ]:
            with self.subTest(command=command):
                self.assertEqual(self.worked_on(*ran(command, printed)), ["x/y#9"])

    def test_one_it_only_read_or_cannot_tell_from_another_does_not(self):
        for command, printed in [
            ("gh api 'repos/x/y/pulls?state=open' --jq '.[].number'", "9"),
            ("gh api repos/x/y/pulls --jq '.[0].number'", "9"),
            ("gh api -X GET repos/x/y/pulls -f state=open --jq '.[0].number'", "9"),
            ("gh api repos/x/y/pulls; gh api -X POST repos/x/y/issues/7/labels -f 'labels[]=a'", "9"),
            ("gh api -X POST repos/x/y/pulls/9/comments -f body=a", "9"),
            ("gh api -X POST repos/x/y/pulls -f title=A --jq .number", "9\n10"),
        ]:
            with self.subTest(command=command):
                self.assertEqual(self.worked_on(*ran(command, printed)), "not known")


class Damaged(Case):
    def test_a_damaged_line_is_said_and_the_rest_counts(self):
        got = self.record([user(FIRST), answer("m1"), '{"type": "assist', "[]", "\0", answer("m2")])
        self.assertEqual((got["turns"], got["damaged_lines"]), (2, 3))
        self.assertIn("3 lines", self.run_it()[1])

    def test_values_of_another_kind_than_expected_stop_nothing(self):
        odd = [{"type": "user", "message": {"content": 3}}, {"type": "assistant", "message": {"id": [], "usage": 3}}]
        odd += [{"type": "assistant", "message": {"content": [3, {"type": "tool_use", "id": {}, "input": 3}]}}]
        odd += [{"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": [], "content": 3}]}}]
        odd += [{"type": "user", "timestamp": 3, "message": None}, {"message": {"model": {}, "usage": {}}}]
        self.assertEqual(self.record([*odd, user(FIRST), answer("m1")])["models"]["claude-a"]["output"], 5)

    def test_no_transcript_or_an_empty_one_is_not_known_and_never_replaces_a_record(self):
        self.env["FACTORY_USAGE_REPO"] = "o/kept"
        for lines in (None, [], ["damaged"]):
            with self.subTest(lines=lines):
                if lines is not None:
                    self.write(lines)
                printed, said = self.run_it()
                got = json.loads(printed)
                unknown = [got[name] for name in ("role", "worked_on", "start", "end", "turns", "models")]
                self.assertEqual(unknown, ["not known"] * 6)
                self.assertIn("not kept", said)
        self.assertEqual(self.hub.asked, [])

    def test_a_fault_of_its_own_ends_well_and_says_only_its_kind(self):
        self.write([user(FIRST), answer("m1")])
        with mock.patch.object(usage, "measure", side_effect=RuntimeError(SECRET)):
            printed, said = self.run_it()
        self.assertEqual(printed, "")
        self.assertIn("RuntimeError", said)
        self.assertNotIn(SECRET, said)


class OnlyInTheFactory(Case):
    def test_outside_the_factorys_cloud_runs_it_does_nothing(self):
        self.env["FACTORY_USAGE_REPO"] = "o/kept"
        self.write([user(FIRST), answer("m1")])
        for name, value in [("CLAUDE_CODE_REMOTE", ""), ("CLAUDE_CODE_REMOTE", "false"), ("FACTORY_ACCOUNT", " ")]:
            with self.subTest(name=name), mock.patch.dict(self.env, {name: value}):
                self.assertEqual(self.run_it(), ("", ""))
        self.assertEqual(self.hub.asked, [])

    def test_the_hooks_run_mains_script_there_and_start_nothing_elsewhere(self):
        for event in ("Stop", "StopFailure"):
            [[hook]] = [group["hooks"] for group in HOOKS[event]]
            self.assertGreater(hook["timeout"], 1 + 10 + usage.LIMIT + 3)  # The sleep, the fetch, GitHub.
            for name, prints in [("git", "[ \"$1\" != show ] || echo \"print('asked')\""), ("sleep", "")]:
                fake = self.home / name
                fake.write_text(f"#!/bin/sh\necho {name} \"$@\" >> '{self.home}/asked'\n{prints}\n")
                fake.chmod(0o755)
            env = {"PATH": f"{self.home}:{self.path()}", "CLAUDE_PROJECT_DIR": str(self.home)}
            cloud, factory = {"CLAUDE_CODE_REMOTE": "true"}, {"FACTORY_ACCOUNT": "a"}
            for more, starts in [({}, False), (cloud, False), (factory, False), (cloud | factory, True)]:
                with self.subTest(event=event, more=more):
                    (self.home / "asked").write_text("")
                    done = subprocess.run(["sh", "-c", hook["command"]], env=env | more, capture_output=True, text=True)
                    # What a hook prints would be read as its answer.
                    self.assertEqual((done.returncode, done.stdout), (0, ""))
                    self.assertEqual(done.stderr, "asked\n" if starts else "")
                    asked = (self.home / "asked").read_text()
                    self.assertEqual("git show origin/main:tools/factory/usage.py" in asked, starts)

    def test_the_hooks_and_the_guides_command_run_mains_script_and_no_file_of_the_checkout(self):
        guide = (ROOT / "docs/working/factory.md").read_text()
        [last] = [block for block in re.findall(r"```sh\n(.*?)```", guide, re.S) if "usage.py" in block]
        commands = {"the guide": last.replace("<the checkout of weft>", '"$CLAUDE_PROJECT_DIR"')}
        for event in ("Stop", "StopFailure"):
            [[hook]] = [group["hooks"] for group in HOOKS[event]]
            commands[event] = hook["command"]
        env = {"PATH": self.path(), "HOME": str(self.home), "GIT_CONFIG_NOSYSTEM": "1"}
        env |= {"CLAUDE_CODE_REMOTE": "true", "FACTORY_ACCOUNT": "a"}
        for name, command in commands.items():
            # A run may start in a checkout that has only its branch, or an old main, and may be unable to fetch.
            for start in ("only its branch", "an old main", "no way to fetch"):
                with self.subTest(command=name, start=start):
                    checkout = self.checkout(start)
                    done = self.end_a_turn(command, checkout, env)
                    self.assertEqual(done.returncode, 0)
                    expected = "old main ran" if start == "no way to fetch" else "new main ran"
                    self.assertIn(expected, done.stderr + done.stdout)
                    self.assertFalse((checkout / "ran").exists(), "a file of the branch ran")
                    if name != "the guide":  # What a hook prints would be read as its answer.
                        self.assertEqual(done.stdout, "")

    def path(self):
        """The PATH, with a stand-in for `timeout` where there is none: the hooks go on only in the cloud, a Mac runs their test."""
        if shutil.which("timeout"):
            return os.environ["PATH"]
        stand_in = self.home / "for-a-mac/timeout"
        stand_in.parent.mkdir(exist_ok=True)
        stand_in.write_text('#!/bin/sh\nshift\nexec "$@"\n')
        stand_in.chmod(0o755)
        return f"{stand_in.parent}:{os.environ['PATH']}"

    def end_a_turn(self, command, checkout, env):
        command = command.replace("sleep 1;", "")
        env = env | {"CLAUDE_PROJECT_DIR": str(checkout)}
        return subprocess.run(["sh", "-c", command], env=env, cwd=self.home, capture_output=True, text=True)

    def checkout(self, start):
        """A checkout of a branch that has its own `json.py` and git hook, beside an origin whose main has the script."""
        there = pathlib.Path(tempfile.mkdtemp(dir=self.home))
        origin, checkout = there / "origin", there / "checkout"

        def git(*args, at=origin):
            who = ["-c", "user.name=a", "-c", "user.email=a@example.com", "-c", "commit.gpgsign=false"]
            subprocess.run(["git", *who, *args], cwd=at, check=True, capture_output=True)

        def main_says(words):
            (origin / "tools/factory").mkdir(parents=True, exist_ok=True)
            (origin / "tools/factory/usage.py").write_text(f"import json\nprint(json.dumps('{words}'))\n")
            git("add", ".")
            git("commit", "-qm", words)

        origin.mkdir()
        git("init", "-qb", "main")
        main_says("old main ran")
        git("branch", "topic")
        git("clone", "-q", "--branch", "topic", str(origin), str(checkout), at=there)
        main_says("new main ran")
        if start == "only its branch":
            git("config", "remote.origin.fetch", "+refs/heads/topic:refs/remotes/origin/topic", at=checkout)
            git("update-ref", "-d", "refs/remotes/origin/main", at=checkout)
        if start == "no way to fetch":
            git("remote", "set-url", "origin", str(there / "gone"), at=checkout)
        ran = f"open({str(checkout / 'ran')!r}, 'w')"
        (checkout / "json.py").write_text(f"{ran}\ndumps = str\n")
        hook = checkout / ".hooks/reference-transaction"
        hook.parent.mkdir()
        hook.write_text(f"#!/bin/sh\ntouch '{checkout}/ran'\n")
        hook.chmod(0o755)
        git("config", "core.hooksPath", ".hooks", at=checkout)
        return checkout


class Kept(Case):
    def setUp(self):
        super().setUp()
        self.env["FACTORY_USAGE_REPO"] = "o/kept"
        self.write([user(FIRST), answer("m1")])

    def test_without_the_setting_it_only_prints(self):
        del self.env["FACTORY_USAGE_REPO"]
        self.assertIn('"turns": 1', self.run_it()[0])
        self.assertEqual(self.hub.asked, [])

    def test_a_session_that_ends_again_replaces_its_record(self):
        first, said = self.run_it()
        self.assertEqual((self.hub.files, said), ({"usage/cse_1.json": first}, ""))
        self.write([user(FIRST), answer("m1"), answer("m2")])
        # Woken on another machine, it may have another transcript.
        (self.home / "projects/-home-user/abc-1.jsonl").rename(self.home / "projects/-home-user/abc-2.jsonl")
        self.env["CLAUDE_CODE_SESSION_ID"] = "abc-2"
        second, _ = self.run_it()
        self.assertEqual(self.hub.files, {"usage/cse_1.json": second})
        self.assertIn('"turns": 2', second)

    def test_a_record_of_more_than_this_transcript_holds_is_left_as_it_is(self):
        """A session woken on another machine may not get its whole transcript back."""
        whole = [user(FIRST), answer("m1"), answer("m2")]
        later = "2026-12-23T12:00:00.000Z"
        self.write(whole)
        first, _ = self.run_it()
        for lines in ([user(FIRST), answer("m1")], [answer(f"m{n}", at=later) for n in range(3, 9)]):
            with self.subTest(lines=len(lines)):
                self.write(lines)
                printed, said = self.run_it()
                self.assertNotEqual(printed, first)
                self.assertIn("holds more", said)
                self.assertEqual(self.hub.files, {"usage/cse_1.json": first})

    def test_what_is_there_and_is_no_record_is_replaced(self):
        for there in ("damaged", "[]", '{"start": 3, "turns": "x"}', '{"start": "not known", "turns": "not known"}'):
            with self.subTest(there=there):
                self.hub.files = {"usage/cse_1.json": there}
                printed, said = self.run_it()
                self.assertEqual((self.hub.files, said), ({"usage/cse_1.json": printed}, ""))

    def test_a_repository_others_can_read_or_that_does_not_say_is_refused(self):
        for visibility in ("public", "internal", None):
            with self.subTest(visibility=visibility):
                self.hub.visibility, self.hub.asked = visibility, []
                printed, said = self.run_it()
                self.assertIn('"turns": 1', printed)
                self.assertIn("not kept", said)
                self.assertEqual((self.hub.files, self.hub.asked), ({}, ["GET repos/o/kept"]))

    def test_nothing_is_written_while_github_does_not_say_whether_it_is_private(self):
        self.hub.fails = [(404, {})] * 50
        printed, said = self.run_it()
        self.assertIn('"turns": 1', printed)
        self.assertIn("not kept", said)
        self.assertEqual(set(self.hub.asked), {"GET repos/o/kept"})
        self.assertGreater(len(self.hub.asked), 2)
        self.assertLessEqual(self.clock, 30)

    def test_a_write_that_fails_is_tried_again(self):
        private = (200, {"visibility": "private"})
        for wrong in [(0, None), (403, {}), (409, {}), (502, {}), ("hangs", None)]:
            with self.subTest(wrong=wrong):
                self.hub.files, self.hub.fails = {}, [private, (404, {}), wrong]
                printed, said = self.run_it()
                self.assertEqual((self.hub.files, said), ({"usage/cse_1.json": printed}, ""))

    def test_one_that_hangs_or_is_slow_ends_in_time(self):
        for seconds in (3600, 12):
            answers, self.clock = self.hub.run, 0.0

            def slow(argv, timeout, seconds=seconds, answers=answers, **more):
                self.clock += min(seconds, timeout)
                if seconds > timeout:
                    raise subprocess.TimeoutExpired("gh", timeout)
                return answers(argv, timeout=timeout, **more)  # short: only where its caller says so

            with self.subTest(seconds=seconds), mock.patch.object(self.hub, "run", side_effect=slow):
                printed, said = self.run_it()
                self.assertIn('"turns": 1', printed)
                self.assertIn("not kept", said)
                self.assertLessEqual(self.clock, 30)

    def test_a_setting_or_a_session_that_is_no_name_is_refused(self):
        for name, value in [("FACTORY_USAGE_REPO", "o/kept/../x"), ("CLAUDE_CODE_REMOTE_SESSION_ID", "../../x")]:
            with self.subTest(name=name), mock.patch.dict(self.env, {name: value}):
                self.assertIn("not kept", self.run_it()[1])
        self.assertEqual(self.hub.asked, [])


if __name__ == "__main__":
    unittest.main()
