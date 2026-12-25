"""When merge.py also compiles a pull request joined with main, and what it makes of the answer: over the real git
histories and the stand-in for `cargo` of merge_joined_test.py."""

import contextlib
import signal
import subprocess
import sys
import unittest
from unittest import mock

sys.dont_write_bytecode = True
import merge
from merge_history_test import ENV, LINES
from merge_joined_test import SLEEP, Joined
from merge_test import passed

POPEN = subprocess.Popen
CHECK, COMPILE = "xtask check", "check --locked --workspace --tests"


class Compiled(Joined):
    """Both sides changed Rust since the pull request's CI."""

    def setUp(self):
        super().setUp()
        self.another("b.rs")

    def commands(self):
        return [" ".join(ran["argv"]) for ran in self.ran()]

    def takes(self, seconds):
        """What a command takes on the script's clock."""
        return lambda: self.slept.append(seconds)

    @contextlib.contextmanager
    def hanging(self):
        """The compile leaves a file in its target and never ends. Its time is over once it did that."""
        hangs = self.bin / "hangs"
        self.cargo(
            "if sys.argv[1] == 'check':\n"
            "    (target / 'half').touch()\n    (here / 'hangs').touch()\n    time.sleep(300)"
        )
        self.given, real = [], POPEN.wait

        def wait(run, timeout=None):
            if timeout is None or run.args != merge.COMPILE:
                return real(run, timeout)
            self.hung = run
            self.given.append(timeout)
            while run.poll() is None and not hangs.exists():
                SLEEP(0.01)
            hangs.unlink(missing_ok=True)
            raise subprocess.TimeoutExpired(run.args, timeout)

        with mock.patch.object(POPEN, "wait", wait):
            yield


class WhenItCompiles(Compiled):
    def ran_on(self, day, ours, mains, merged=False):
        """What runs for a pull request that changes `ours`, when `main` gets `mains` after its CI on that day."""
        self.git("checkout", "-q", "-B", "change", "main")
        self.commit(ours)
        if merged:
            self.on_main({"b.rs": f"{day}, merged in\n"})
            self.merge()
        self.hub.push(sha := self.git("rev-parse", "HEAD"))
        self.hub.comments = passed(sha)
        self.hub.ci = [{"id": 1, "created_at": f"2026-12-{day}T09:00:00Z", "conclusion": "success"}]
        after = ENV["GIT_COMMITTER_DATE"] = f"2026-12-{day}T10:00:00Z"
        self.on_main({"b.md": f"{day}\n"} | mains)
        self.moved(after)
        self.hub.pull |= {"state": "open", "merged": False, "labels": [{"name": "review-pass"}]}
        for ran in self.bin.glob("ran-*"):
            ran.unlink()
        self.assertRegex(self.ask("--act"), "^merged 7: ", self.reasons)
        return self.commands()

    def test_when_both_sides_changed_what_is_compiled(self):
        # Each begins at the main that the one before left, and its CI saw that one.
        alone, both = [CHECK], [CHECK, COMPILE]
        rust, other = {"a.rs": "ours\n"}, {"a.md": "ours\n"}
        for day, (what, ours, mains, runs) in enumerate(
            (
                ("neither side", other, {}, alone),
                ("main alone", other, {"b.rs": "1\n"}, alone),
                ("the pull request alone", rust, {}, alone),
                ("both", rust, {"b.rs": "2\n"}, both),
                ("the lockfile, and Rust on main", {"Cargo.lock": "ours\n"}, {"b.rs": "3\n"}, both),
                ("Rust, and the lockfile on main", rust, {"Cargo.lock": "main\n"}, both),
                ("a manifest", rust, {"x/Cargo.toml": "main\n"}, both),
                ("the toolchain", rust, {"rust-toolchain.toml": "main\n"}, both),
                ("cargo's settings", rust, {".cargo/config.toml": "main\n"}, both),
                ("names that are only like these", rust, {"Cargo.toml.md": "1\n", "rs": "1\n", "x.cargo": "1\n"}, alone),
                ("a file that is gone", rust, {"b.rs": None}, both),
                ("the old name of one", rust, {"x/Cargo.toml": None, "x/was": "main\n"}, both),
                ("the new name of one", rust, {"x/was": None, "x/new.rs": "main\n"}, both),
            ),
            10,
        ):
            with self.subTest(what=what):
                self.assertEqual(self.ran_on(day, ours, mains), runs)

    def test_what_a_pull_request_merged_in_from_main_is_not_its_own(self):
        self.assertEqual(self.ran_on(10, {"a.md": "ours\n"}, {"b.rs": "newer\n"}, merged=True), [CHECK])
        self.assertEqual(self.ran_on(11, {"a.rs": "ours\n"}, {"b.rs": "newest\n"}, merged=True), [CHECK, COMPILE])

    def test_a_main_that_ci_saw_and_nobody_can_name_counts_as_changed(self):
        self.on_main({"b.rs": LINES + "before CI\n"})
        self.another("c.md")
        self.hub.ci = []
        self.act("merged", 2)

    def test_one_whose_static_checks_fail_is_not_compiled(self):
        self.cargo("sys.exit(1)")
        self.act("repair", 1)


class WhatTheCompileAnswers(Compiled):
    def test_one_that_passes_is_looked_at_again_and_merged(self):
        self.act("merged", 2)
        check, compiled = self.ran()
        self.assertEqual(self.commands(), [CHECK, COMPILE])
        for same in ("cwd", "parents"):
            self.assertEqual(check[same], compiled[same])
        self.assertEqual(check["env"], compiled["env"])

    def test_a_stop_all_that_comes_while_it_compiles(self):
        self.during(lambda: None, lambda: self.hub.stops.append({"number": 1}))
        self.act("stopped", 2)

    def test_one_that_fails_is_repaired(self):
        self.cargo("if sys.argv[1] == 'check': sys.exit('error[E0061]: this function takes 2 arguments')")
        self.act("repair", 2)
        told = "\n".join(self.reasons)
        self.assertRegex(told, "^- `cargo check --locked --workspace --tests` failed on this joined with main")
        self.assertIn("| error[E0061]: this function takes 2 arguments\n", told)
        self.assertIn("merge main in, mend this, push, and run this again", told)
        self.assertEqual(self.hub.changed(), [])

    def test_main_that_moves_during_either_has_both_run_again(self):
        for what, before in (("the static checks", []), ("the compile", [lambda: None])):
            with self.subTest(what=what):
                for ran in self.bin.glob("ran-*"):
                    ran.unlink()
                self.hub.pull |= {"state": "open", "merged": False, "labels": [{"name": "review-pass"}]}
                self.during(*before, lambda: self.another(f"{len(before)}.md"))
                self.act("merged", 4)
                self.assertEqual(self.commands(), [CHECK, COMPILE] * 2)
                self.assertEqual(self.ran()[3]["parents"], [self.git("rev-parse", "main"), self.tested])

    def test_main_that_moves_twice_is_waited_for(self):
        nothing = lambda: None
        self.during(nothing, lambda: self.another("c.md"), nothing, lambda: self.another("d.md"))
        self.act("wait", 4)
        self.assertRegex(self.reasons[0], "main moved again")

    def test_one_that_had_the_whole_time_is_an_error(self):
        with self.hanging():
            last = self.act("error", 2)
        self.assertRegex(last, r"`cargo check --locked --workspace --tests` did not end in \d+ seconds")
        self.assertTrue(420 <= self.given[0] <= merge.WHOLE - merge.AFTER, self.given)
        self.assertEqual((self.hung.returncode, self.hub.changed()), (-signal.SIGKILL, []))

    def test_one_that_had_the_rest_of_it_goes_on_in_the_next_run(self):
        for runs, spent in ((2, 200), (4, 440)):
            self.slept.clear()
            self.during(self.takes(spent))
            with self.hanging():
                self.act("wait", runs)
            self.assertRegex(self.reasons[0], r"did not end in the \d+ seconds .* the next run goes on from what is built")
            self.assertTrue(60 <= self.given[0] <= merge.WHOLE - merge.AFTER - spent, self.given)
            self.assertEqual((self.hung.returncode, self.hub.changed()), (-signal.SIGKILL, []))
        self.slept.clear()
        self.cargo("")
        self.act("merged", 6)
        self.assertEqual([ran["built"] for ran in self.ran()], [[], [], *[["half"]] * 4])
        self.assertEqual(len({ran["cwd"] for ran in self.ran()}), 1)

    def test_it_does_not_start_with_less_than_a_minute_left(self):
        self.during(self.takes(500))
        self.act("wait", 1)
        self.assertRegex(self.reasons[0], "`cargo check --locked --workspace --tests` no longer fits in the ten minutes")
        self.assertEqual(self.hub.changed(), [])


if __name__ == "__main__":
    unittest.main()
