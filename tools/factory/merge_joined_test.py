"""What merge.py runs before a merge when main has moved since CI: over real git histories, the made-up GitHub of
merge_test.py, and a stand-in for `cargo`, a script that says what it was given and does what the test asks of it.

What runs there next when both sides changed Rust is in merge_compiled_test.py."""

import json
import os
import pathlib
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock

sys.dont_write_bytecode = True
import merge
from merge_history_test import ENV, LINES, History
from merge_test import PULL, passed, said

SLEEP, CLOCK, RUN = time.sleep, time.monotonic, subprocess.run
BEFORE_CI, AFTER_CI = "2026-12-24T08:00:00Z", "2026-12-24T09:30:00Z"
CARGO = """#!{python}
import json, os, pathlib, subprocess, sys, time
git = lambda *args: subprocess.run(["git", *args], capture_output=True, text=True, check=True).stdout.split()
here = pathlib.Path({here!r})
nth = len(list(here.glob("ran-*"))) + 1
ran = dict(argv=sys.argv[1:], cwd=os.getcwd(), env=dict(os.environ), files=sorted(os.listdir()),
    parents=git("rev-list", "--parents", "-n", "1", "HEAD")[1:], changed=git("status", "--porcelain"))
pathlib.Path("made-by-the-command").touch()
target = pathlib.Path(os.environ["CARGO_TARGET_DIR"])
ran["kept"] = target.exists()
target.mkdir(exist_ok=True)
ran["built"] = os.listdir(target)
(here / "writing").write_text(json.dumps(ran))
(here / "writing").rename(here / f"ran-{{nth}}")
{then}
"""


class Joined(History):
    """A pull request that may merge, and a main that moved since its CI, but changed no Rust."""

    def setUp(self):
        dates = mock.patch.dict(ENV, {"GIT_COMMITTER_DATE": BEFORE_CI})
        dates.start()
        self.addCleanup(dates.stop)
        super().setUp()
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.bin = pathlib.Path(folder.name, "bin")
        self.kept = pathlib.Path(folder.name, "cache", "weft", "merge", "7")
        self.bin.mkdir()
        self.on_main({"b.rs": LINES + "before CI\n"})
        ENV["GIT_COMMITTER_DATE"] = AFTER_CI
        self.on_main({"b.md": "main\n"})
        self.holds()
        self.assertEqual(self.reasons, [])
        self.moved()
        self.cargo("")
        real = self.hub.run
        self.hub.run = lambda argv, **how: RUN(argv, **how) if argv[0] == "ps" else real(argv, **how)
        env = {"XDG_CACHE_HOME": str(self.kept.parents[2]), "PATH": f"{self.bin}{os.pathsep}{os.environ['PATH']}"}
        for patch in (
            mock.patch.dict(merge.os.environ, env),
            mock.patch.object(merge.time, "monotonic", lambda: CLOCK() + sum(self.slept)),
        ):
            patch.start()
            self.addCleanup(patch.stop)

    def sleep(self, seconds):
        # `subprocess` waits for a command in short naps of the same `time.sleep`.
        SLEEP(seconds) if seconds < 1 else super().sleep(seconds)

    def cargo(self, then):
        (self.bin / "cargo").write_text(CARGO.format(python=sys.executable, here=str(self.bin), then=then))
        (self.bin / "cargo").chmod(0o755)

    def ran(self):
        return [json.loads(ran.read_text()) for ran in sorted(self.bin.glob("ran-*"))]

    def moved(self, date=AFTER_CI):
        self.hub.commits["main"] |= {"sha": self.git("rev-parse", "main"), "commit": {"committer": {"date": date}}}

    def during(self, *each):
        """Somebody does the nth of these while the command runs for the nth time."""
        real, todo = subprocess.Popen, list(each)

        def start(argv, *args, **how):
            if argv[0] == "cargo" and todo:
                todo.pop(0)()
            return real(argv, *args, **how)

        patch = mock.patch.object(merge.subprocess, "Popen", start)
        patch.start()
        self.addCleanup(patch.stop)

    def another(self, name, text="more\n"):
        """Another pull request is merged."""
        self.on_main({name: text})
        self.moved()

    def act(self, answer, runs):
        last = self.ask("--act")
        self.assertRegex(last, f"^{answer} 7: ", self.reasons)
        self.assertEqual(len(self.ran()), runs)
        self.assertEqual(self.hub.pull["merged"], answer == "merged")
        self.assertFalse((self.kept / "tree").exists())
        return last


class WhenItRuns(Joined):
    def test_not_while_main_is_where_ci_saw_it(self):
        self.moved(BEFORE_CI)
        self.assertNotIn("main has moved", self.ask())
        self.act("merged", 0)

    def test_what_ci_saw_is_main_a_minute_before_its_newest_run_began(self):
        # A run that is run again keeps its `created_at` and the main it had: specs/tla/FactoryMerge.tla.
        again = {"run_started_at": "2026-12-24T10:00:00Z", "run_attempt": 2}
        run = lambda at, **more: {"id": 1, "created_at": f"2026-12-24T{at}Z", "conclusion": "success", **more}
        for what, runs, moved in (
            ("a minute before", [run("09:31:00")], False),
            ("less than that", [run("09:30:59")], True),
            ("after it", [run("09:00:00")], True),
            ("after it, and CI was run again", [run("09:00:00", **again)], True),
            ("the newest of two", [run("09:00:00"), run("09:40:00")], False),
            ("the newest has not ended", [run("09:00:00"), run("09:40:00", conclusion=None)], True),
            ("no run", [], True),
        ):
            with self.subTest(what=what):
                self.hub.ci = runs
                self.assertEqual("main has moved" in self.ask(), moved)
        self.assertEqual(self.ran(), [])

    def test_a_look_only_says_that_act_runs_it(self):
        self.assertRegex(self.ask(), "^yes 7: .*main has moved since its CI, so --act first runs `cargo xtask check`")
        self.assertEqual((self.ran(), self.kept.exists(), self.hub.changed()), ([], False, []))

    def test_not_while_anything_else_stands_in_the_way(self):
        qa, review = passed(self.tested)
        stranger = {"author_association": "NONE", "head": self.hub.pull["head"] | {"repo": {"full_name": "someone/weft"}}}
        for what, change, answer in (
            ("a stranger's fork", lambda: self.hub.pull.update(stranger), "handed"),
            ("no test verdict", lambda: setattr(self.hub, "comments", [review]), "handed"),
            ("no review", lambda: setattr(self.hub, "comments", [qa]), "handed"),
            ("a block", lambda: self.hub.comments.append(said("VERDICT: BLOCK", self.tested)), "handed"),
            ("red CI", lambda: self.hub.runs.append(self.hub.check("e2e", "failure")), "repair"),
            ("CI that runs", lambda: self.hub.runs.append(self.hub.check("e2e", None, "queued")), "wait"),
            ("a stop-all", lambda: self.hub.stops.append({"number": 1}), "stopped"),
            ("a label", lambda: self.hub.pull["labels"].append({"name": "hold"}), "gone"),
        ):
            with self.subTest(what=what):
                self.hub.pull |= {"labels": [{"name": "review-pass"}]}
                kept = {name: list(getattr(self.hub, name)) for name in ("comments", "runs", "stops")}
                pull = dict(self.hub.pull)
                change()
                self.act(answer, 0)
                self.hub.pull = pull
                for name, was in kept.items():
                    setattr(self.hub, name, was)

    def test_a_clean_revert_gets_it_too(self):
        # It needs no verdicts, and its tree is one that main held before.
        self.hub.pull["head"]["ref"] = "claude/revert-6"
        self.hub.comments = [said("Hello", self.tested)]
        tree = {"tree": {"sha": "1" * 40}}
        self.hub.commits |= {sha: {"commit": tree} for sha in (self.tested, merge_parent(self.hub))}
        self.act("merged", 1)

    def test_only_while_its_time_still_fits(self):
        self.hub.runs[0] = self.hub.check("gates", None, "in_progress")
        ended = [self.hub.check("gates"), *self.hub.runs[1:]]
        self.hub.at = {470: lambda: setattr(self.hub, "runs", ended)}
        self.act("wait", 0)
        self.assertRegex(self.reasons[0], "no longer fits in the ten minutes")
        self.slept.clear()
        self.act("merged", 1)


def merge_parent(hub):
    return hub.commits["main"]["parents"][0]["sha"]


class WhatItGets(Joined):
    def test_both_joined_in_a_tree_of_its_own_and_no_token(self):
        for hook in ("post-checkout", "post-commit", "reference-transaction"):
            (self.here / ".git/hooks" / hook).write_text(f"#!/bin/sh\ntouch '{self.bin}/hooked'\n")
            (self.here / ".git/hooks" / hook).chmod(0o755)
        (self.here / "a.rs").write_text("not committed\n")
        state = lambda: [
            RUN(["git", *args.split()], cwd=self.here, capture_output=True, text=True, check=True).stdout
            for args in ("status --porcelain", "branch -a -v", "worktree list")
        ]
        before = state()
        main, secret = self.git("rev-parse", "main"), "made-up-token"
        given = {"GH_TOKEN": secret, "GITHUB_TOKEN": secret, "CARGO_REGISTRY_TOKEN": secret, "GIT_DIR": "/x"}
        given |= {"HTTPS_PROXY": "http://proxy:1", "CARGO_HOME": "/cargo", "LC_ALL": "C.UTF-8", "RUSTUP_TOOLCHAIN": "x"}
        with mock.patch.dict(merge.os.environ, given):
            self.act("merged", 1)
        (ran,) = self.ran()
        self.assertEqual((ran["argv"], ran["cwd"]), (["xtask", "check"], os.path.realpath(self.kept / "tree")))
        self.assertEqual((ran["parents"], ran["changed"]), ([main, self.tested], []))
        self.assertNotIn(secret, json.dumps(ran))
        self.assertEqual(ran["env"]["CARGO_TARGET_DIR"], str(self.kept / "target"))
        self.assertLessEqual({"PATH", "HTTPS_PROXY", "CARGO_HOME", "LC_ALL"}, set(ran["env"]))
        self.assertFalse({"FACTORY_ACCOUNT", "GIT_DIR", "RUSTUP_TOOLCHAIN"} & set(ran["env"]))
        self.assertEqual(state(), before)
        self.assertFalse((self.bin / "hooked").exists())

    def test_new_sources_beside_the_target_of_the_run_before(self):
        self.cargo("sys.exit(1)")
        self.act("repair", 1)
        # As a run leaves it that was killed: git knows nothing of the tree, or knows it, or knows it and it
        # is gone, or half gone.
        tree = self.kept / "tree"
        known = lambda: RUN(
            ["git", "worktree", "add", "--detach", "--lock", tree, "HEAD"], cwd=self.here, check=True, capture_output=True
        )
        gone, half = lambda: merge.shutil.rmtree(tree), lambda: (tree / ".git").unlink()
        for runs, left in enumerate(((tree.mkdir,), (known,), (known, gone), (known, half)), 2):
            for step in left:
                step()
            if tree.exists():
                (tree / "left.rs").touch()
            self.act("repair", runs)
        self.assertEqual([ran["kept"] for ran in self.ran()], [False, True, True, True, True])
        self.assertEqual({(ran["cwd"], *ran["files"]) for ran in self.ran()}, {(self.ran()[0]["cwd"], *self.files())})

    def files(self):
        return sorted({".git", *self.git("ls-files").split(), *self.git("ls-tree", "--name-only", "main").split()})

    def test_the_target_stays_while_it_is_the_mergers(self):
        def label(name):
            return lambda: self.hub.pull.update(labels=[{"name": name}])

        blocked = lambda: self.hub.comments.append(said("VERDICT: BLOCK", self.tested))
        stop = lambda: self.hub.stops.append({"number": 1})
        for runs, (comes, answer, stays) in enumerate(
            ((stop, "stopped", True), (blocked, "handed", False), (label("hold"), "gone", False)), 1
        ):
            with self.subTest(answer=answer):
                self.hub.stops, self.hub.comments = [], passed(self.tested)
                label("review-pass")()
                self.during(comes)
                self.act(answer, runs)
                self.assertEqual(self.kept.exists(), stays)


class WhatItAnswers(Joined):
    def test_one_that_fails_is_repaired(self):
        self.cargo("print(*range(100), sep='\\n', flush=True)\nprint('two decisions 0250', file=sys.stderr)\nsys.exit(1)")
        self.act("repair", 1)
        told = "\n".join(self.reasons)
        self.assertRegex(told, "^- `cargo xtask check` failed")
        self.assertRegex(told, r"\| 99\n *\| two decisions 0250\n")
        self.assertNotIn("| 50\n", told)
        self.assertIn(
            "merge main in, mend this, push, and run this again. If main alone fails the same way, it is not this pull"
            " request's: leave it, and run this again once main is mended",
            told,
        )
        self.assertEqual(self.hub.changed(), [])

    def test_one_that_hangs_is_an_error_and_all_it_started_is_stopped(self):
        # One that it waits for, one in a group of its own, one in a session of its own, and one in a group of its own whose
        # parent has ended.
        nap = [sys.executable, "-c", "import time; time.sleep(300)"]
        lost = f"import os, subprocess; print(subprocess.Popen({nap!r}, preexec_fn=os.setpgrp, stdout=2).pid)"
        self.cargo(
            f"nap = {nap!r}\n"
            "kids = [subprocess.Popen(nap), subprocess.Popen(nap, preexec_fn=os.setpgrp),"
            " subprocess.Popen(nap, start_new_session=True)]\n"
            f"lost = subprocess.run([sys.executable, '-c', {lost!r}], stdout=subprocess.PIPE).stdout\n"
            "(here / 'writing').write_text(' '.join(str(kid.pid) for kid in kids) + ' ' + lost.decode())\n"
            "(here / 'writing').rename(here / 'kids')\n"
            "time.sleep(300)"
        )
        real = subprocess.Popen

        def start(argv, *args, **how):
            run = real(argv, *args, **how)
            while argv[0] == "cargo" and run.poll() is None and not (self.bin / "kids").exists():
                SLEEP(0.01)  # Its time begins once all four are there, however busy the machine is.
            return run

        with mock.patch.object(merge, "JOINED_TIME", 1), mock.patch.object(merge.subprocess, "Popen", start):
            last = self.act("error", 1)
        self.assertRegex(last, "`cargo xtask check` did not end in 1 seconds")
        kids = (self.bin / "kids").read_text().split()
        self.assertEqual(len(kids), 4)
        for _ in range(600):
            shown = RUN(["ps", "-o", "stat=", "-p", ",".join(kids)], capture_output=True, text=True, check=False).stdout
            if not (alive := [state for state in shown.split() if not state.startswith("Z")]):
                break
            SLEEP(0.1)
        self.assertEqual(alive, [], f"of what cargo started, {kids}, some still run")
        self.assertEqual(self.hub.changed(), [])

    def test_no_cargo_is_an_error_that_says_what_to_install(self):
        (self.bin / "cargo").unlink()
        git = pathlib.Path(self.bin, "git")
        git.symlink_to(merge.shutil.which("git"))
        with mock.patch.dict(merge.os.environ, {"PATH": str(self.bin)}):
            last = self.act("error", 0)
        self.assertRegex(last, "cargo is not there.*Install Rust with rustup.*rust-toolchain.toml names the version")

    def test_a_join_that_git_cannot_make_is_repaired(self):
        self.on_main({"a.rs": LINES.replace("line 2\n", "main\n")})
        self.moved()
        self.act("repair", 0)
        self.assertEqual(self.reasons, ["- conflicts with main"])


class WhatComesMeanwhile(Joined):
    def test_everything_is_looked_at_again_before_the_merge(self):
        # specs/tla/FactoryMergeMC.must-fail-hasty.cfg: a merge right after the command.
        for runs, (what, comes, answer) in enumerate(
            (
                ("a stop-all", lambda: self.hub.stops.append({"number": 1}), "stopped"),
                ("a label", lambda: self.hub.pull["labels"].append({"name": "needs-fix"}), "gone"),
                ("a push", lambda: self.hub.push(self.commit({"c.rs": "pushed\n"})), "handed"),
            ),
            1,
        ):
            with self.subTest(what=what):
                self.hub.stops, self.hub.pull["labels"] = [], [{"name": "review-pass"}]
                self.during(comes)
                self.act(answer, runs)
                self.assertNotIn(f"PUT {PULL}/merge", self.hub.asked)

    def test_main_that_moves_once_is_joined_and_run_again(self):
        # specs/tla/FactoryMergeMC.must-fail-blind.cfg: a merger that never asks where main is.
        self.during(lambda: self.another("c.md"))
        self.act("merged", 2)
        self.assertEqual(["c.md" in ran["files"] for ran in self.ran()], [False, True])
        self.assertEqual(self.ran()[1]["parents"], [self.git("rev-parse", "main"), self.tested])
        self.assertEqual(self.slept, [])

    def test_main_that_moves_twice_is_waited_for(self):
        self.during(lambda: self.another("c.md"), lambda: self.another("d.md"))
        self.act("wait", 2)
        self.assertRegex(self.reasons[0], "main moved again")
        self.assertEqual(self.hub.changed(), [])
        self.act("merged", 3)

    def test_the_time_the_command_took_is_not_waited_for_once_more(self):
        def pushed():
            self.slept.append(170)  # The clock of the script, and nobody's sleep.
            self.hub.pull["mergeable"] = None

        self.during(pushed)
        self.act("wait", 1)
        self.assertLess(sum(self.slept), 600)


if __name__ == "__main__":
    unittest.main()
