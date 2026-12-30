"""What gates.sh installs, runs and answers, with stand-ins for cargo, the gates and the downloads. No network.

The logs are what the real programs printed when something was broken on purpose, shortened."""

import hashlib
import os
import re
import shutil
import signal
import subprocess
import tarfile
import tempfile
import time
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "gates.sh"
# What xtask gives nextest besides the crates and the filter, from its source: a fixture with fewer once hid a command
# that nextest refuses.
RUN_ARGS = " ".join(re.findall(r'"([^"]+)"', re.search(r"let run = \[(.*?)\];", (HERE / "../../xtask/src/rust_test_run.rs").read_text(), re.S)[1]))
PINNED = re.findall(r"^(cargo-\S+) +(\S+) +(\S+) +([0-9a-f]{64}) (\S+)$", SCRIPT.read_text(), re.M)

# Each stand-in reads what it answers from the folder $FAKE: a file that is not there is nothing special.
CARGO = """#!/usr/bin/env bash
echo "cargo $*" >>"$FAKE/asked"
case "$*" in
  'nextest --version' | 'machete --version') [ -e "$FAKE/home/.cargo/bin/cargo-$1" ] ;;
  *--no-run*--no-fail-fast* | *--no-fail-fast*--no-run*)
    echo "error: the argument '--no-run' cannot be used with '--no-fail-fast'" >&2; exit 2 ;;
  'xtask affected') cat "$FAKE/log"; exit "$(cat "$FAKE/status")" ;;
  *) echo "in $PWD for $CARGO_TARGET_DIR" >>"$FAKE/asked"; echo "database: ${WEFT_TEST_DATABASE_URL:-none}" >>"$FAKE/asked"
    # With a program of its own that goes on, as a build has: ten times as long as a test waits for its end.
    [ ! -e "$FAKE/hangs" ] || { sleep 600 & echo "$!" >"$FAKE/half"; mv "$FAKE/half" "$FAKE/hung"; wait; }
    cat "$FAKE/on-main" 2>/dev/null; [ ! -e "$FAKE/fails-on-main" ] ;;
esac
"""
CURL = """#!/usr/bin/env bash
echo "curl $*" >>"$FAKE/asked"
[ -e "$FAKE/archive" ] || { echo "curl: (6) Could not resolve host" >&2; exit 6; }
while [ "$1" != -o ]; do shift; done; cp "$FAKE/archive" "$2"
"""
# `python3 -m venv --clear <folder>`, with a pip that installs what the folder is named after.
PYTHON = """#!/usr/bin/env bash
[ "$1 $2" = '-m venv' ] || exec "$REAL_PYTHON" "$@"
[ ! -e "$FAKE/no-pip" ] || { echo "ERROR: No matching distribution found" >&2; exit 1; }
mkdir -p "$4/bin"; printf '#!/bin/sh\\necho "pip $*" >>"$FAKE/asked"; cp "$FAKE/nothing" "%s"' "$4/bin/${4##*/weft-}" >"$4/bin/pip"
chmod +x "$4/bin/pip"
"""

# initdb, pg_ctl and `id -u`: a Postgres that starts at once, for somebody who is not root.
NOTHING = "#!/bin/sh\nexit 0\n"
SOMEBODY = "#!/bin/sh\necho 1000\n"
# What is ready-made is for Linux: a system of its own, so that a Mac runs the same test.
UNAME = """#!/bin/sh
[ "$1" = -m ] && echo x86_64 || cat "$FAKE/system" 2>/dev/null || echo Linux
"""

TESTS = """▶ static checks
✓ static checks (1.2s)
  SKIPPED: java (for TLC) is not installed here. CI will run this gate.
▶ tests
    Starting 12 tests across 1 binary (1223 tests skipped)
        FAIL [   0.007s] ( 2/12) weft-domain abuse::tests::errs
  stdout ───

    test abuse::tests::errs ... FAILED

  stderr ───
    Error: "no such thing"

        FAIL [   0.008s] ( 3/12) weft-control-plane::stopping compares
  stderr ───

    thread 'compares' (7263) panicked at bins/control-plane/tests/stopping.rs:163:5:
    assertion `left == right` failed: the two differ
      left: "left thing"
     right: "right thing"
     SIGABRT [   0.008s] ( 4/12) weft-adapter-postgres tests::aborts
  stdout ───

    (test aborted with signal 6: SIGABRT)

────────────
     Summary [   0.025s] 12 tests run: 9 passed, 3 failed, 1223 skipped
        FAIL [   0.007s] ( 2/12) weft-domain abuse::tests::errs
        FAIL [   0.008s] ( 3/12) weft-control-plane::stopping compares
     SIGABRT [   0.008s] ( 4/12) weft-adapter-postgres tests::aborts
error: test run failed

xtask: gate `tests` failed: `/root/bin/cargo nextest run RUN_ARGS -p weft-domain -E not test(/with_runsc::/)` exited with exit status: 100
""".replace("RUN_ARGS", RUN_ARGS)
STATIC = """▶ static checks
  - docs/a.md: 401 lines, over the 400 a file may have
  - tools/factory/x.sh: bash -n failed

xtask: gate `static checks` failed: 2 static check(s) failed
"""
BROWSER = """▶ dashboard
[1/3]   1 passed (8.1s)
[2/3]   ✘  1 .features-gen/bypass.feature.spec.js:21:3 › Bypass › Asks for its id @browser (5.9s)
[2/3]   1) .features-gen/bypass.feature.spec.js:21:3 › Bypass › Asks for its id @browser › Then I see "nowhere" ─────────
[2/3]
[2/3]     Error: expect(locator).toBeVisible() failed
[2/3]     Locator: getByText('nowhere').first()
[2/3]   1 failed
[2/3]     .features-gen/bypass.feature.spec.js:21:3 › Bypass › Asks for its id @browser › Then I see "nowhere" ─────────
shard 2 of 3 failed

xtask: gate `dashboard` failed: `pnpm run test` in /x/web/dashboard exited with exit status: 1
"""


def git(folder, *words):
    who = ["-c", "user.name=x", "-c", "user.email=x@example.com", "-c", "commit.gpgsign=false"]
    subprocess.run(["git", *who, *words], cwd=folder, check=True, capture_output=True)


class Gates(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.fake = Path(folder.name).resolve()
        self.root, self.home, self.bin = self.fake / "checkout", self.fake / "home", self.fake / "bin"
        for made in (self.root / "xtask", self.home / ".cargo/bin", self.bin, self.fake / "tmp"):
            made.mkdir(parents=True)
        for name, text in (("cargo", CARGO), ("curl", CURL), ("python3", PYTHON), ("initdb", NOTHING), ("pg_ctl", NOTHING), ("id", SOMEBODY), ("uname", UNAME)):
            (self.bin / name).write_text(text)
            (self.bin / name).chmod(0o755)
        # Not a copy of `true`, which has another place on a Mac.
        (self.fake / "nothing").write_text(NOTHING)
        (self.fake / "nothing").chmod(0o755)
        self.has("cargo-nextest", "cargo-machete", "ast-grep", "semgrep")
        # As agents have it (docs/working/factory.md): a copy that is not executable.
        self.script = self.fake / "copy of gates.sh"
        self.script.write_text(SCRIPT.read_text())
        (self.root / "xtask/kept").write_text("")
        git(self.root, "init", "-q", "-b", "main")
        git(self.root, "add", ".")
        git(self.root, "commit", "-qm", "one")
        git(self.fake, "clone", "-q", "--bare", "checkout", "origin")
        git(self.root, "remote", "add", "origin", str(self.fake / "origin"))
        git(self.root, "fetch", "-q", "origin")

    def has(self, *programs):
        for name in programs:
            shutil.copy(self.fake / "nothing", (self.home / ".cargo/bin" if name.startswith("cargo-") else self.bin) / name)

    def lacks(self, *programs):
        for name in programs:
            ((self.home / ".cargo/bin" if name.startswith("cargo-") else self.bin) / name).unlink()

    def run_it(self, log, status=0, on_main=None, script=None, args=(), **more):
        (self.fake / "log").write_text(log)
        (self.fake / "status").write_text(str(status))
        if on_main is not None:
            (self.fake / "on-main").write_text(on_main)
            (self.fake / "fails-on-main").touch()
        shutil.rmtree(self.fake / "tmp")
        (self.fake / "tmp").mkdir()
        real = shutil.which("python3")
        self.env = {"PATH": f"{self.bin}:/usr/bin:/bin", "HOME": str(self.home), "FAKE": str(self.fake), "REAL_PYTHON": real, "TMPDIR": str(self.fake / "tmp"), "CARGO_TARGET_DIR": "/mine", "WEFT_POSTGRES_BIN": str(self.bin), **more}
        ran = subprocess.run(["bash", str(script or self.script), *args], cwd=self.root, env=self.env, capture_output=True, text=True)
        self.asked = (self.fake / "asked").read_text() if (self.fake / "asked").exists() else ""
        # Whatever happened: the working tree is as it was, and nothing but the log is left behind.
        state = subprocess.run("git status --short; git worktree list", shell=True, cwd=self.root, capture_output=True, text=True).stdout
        self.assertEqual(len(state.splitlines()), 1, state)
        self.assertLessEqual(len(list((self.fake / "tmp").iterdir())), 1)
        return ran.returncode, ran.stdout + ran.stderr

    def as_printed(self, said):
        """Runs each `again` command as it is printed. Answers how each ended, and what cargo was asked for."""
        (self.fake / "asked").unlink(missing_ok=True)
        (self.fake / "fails-on-main").touch()
        commands = re.findall(r"^  again: (.*)$", said, re.M)
        ended = [subprocess.run(["bash", "-c", command], cwd=self.root, env=self.env, capture_output=True).returncode for command in commands]
        return ended, (self.fake / "asked").read_text()

    def test_all_green_is_one_line_that_names_what_could_not_run(self):
        skipped = "  SKIPPED: java (for TLC) is not installed here. CI will run this gate.\n  LEFT OUT: sudo asks for a password\n  skipped: no crate changed\n"
        code, said = self.run_it(f"▶ format\n✓ format (0.2s)\n{skipped}all gates green\n")
        self.assertEqual((code, said.count("\n")), (0, 1), said)
        self.assertRegex(said, r"^Green: all that ran passed. Not run here: java .* \| sudo asks for a password Next: push. The whole log: \S+$")
        self.assertNotIn("no crate changed", said)
        self.assertNotIn("curl", self.asked)

    def test_every_failed_test_is_said_with_why_and_what_repeats_it(self):
        code, said = self.run_it(TESTS, 1)
        self.assertEqual(code, 1)
        for expected in (
            "FAILED tests: weft-domain abuse::tests::errs\n",
            '  |     Error: "no such thing"\n',
            "  again: cargo nextest run -p weft-domain -E 'binary_id(=weft-domain) and test(=abuse::tests::errs)'\n",
            "FAILED tests: weft-control-plane::stopping compares\n",
            "  |      right: \"right thing\"\n",
            "  again: cargo nextest run -p weft-control-plane -E 'binary_id(=weft-control-plane::stopping) and test(=compares)'\n",
            "  |     (test aborted with signal 6: SIGABRT)\n",
            f"  again: bash '{self.script}' --database cargo nextest run -p weft-adapter-postgres -E ",
            "not run here: java (for TLC) is not installed here. CI will run this gate.\n",
        ):
            self.assertIn(expected, said)
        self.assertRegex(said.splitlines()[-1], r"3 failure\(s\) in the gate `tests`.* gates after it did not run\. Next: .* log: \S+$")
        ended, asked = self.as_printed(said)
        self.assertEqual(ended, [1, 1, 1], asked)
        self.assertRegex(asked, r"(?s)^cargo .*-p weft-domain .*\ndatabase: none\n.*-p weft-adapter-postgres .*\ndatabase: postgres://weft@127\.0\.0\.1:\d+/postgres\n$")

    def test_each_way_nextest_says_that_a_test_failed_is_read(self):
        lines = (HERE / "nextest_lines_test.txt").read_text(encoding="utf-8")
        listed = [line.split(") ")[1] for line in lines[lines.index("     Summary [") :].splitlines()[1:-1]]
        code, said = self.run_it(f"▶ tests\n{lines}\nxtask: gate `tests` failed: `cargo nextest run` exited with exit status: 100\n", 1)
        self.assertEqual(code, 1)
        for test in listed:
            self.assertIn(f"\nFAILED tests: {test}\n  |     said by {test.split('::')[1]}\n  again: ", said)
        self.assertEqual(said.count("\nFAILED "), len(listed), said)

    def test_a_test_that_fails_in_a_gates_second_run_is_said_with_why(self):
        # The coverage gate runs the domain's tests and then the rest, the tests gate the container tests apart.
        first = "▶ coverage\n────────────\n     Summary [   0.025s] 9 tests run: 9 passed, 0 skipped\n    Starting 12 tests across 1 binary\n"
        log = TESTS.replace("▶ tests\n", first).replace("gate `tests`", "gate `coverage`")
        _, said = self.run_it(log, 1)
        self.assertIn("FAILED coverage: weft-domain abuse::tests::errs\n", said)
        self.assertIn('  |     Error: "no such thing"\n', said)
        self.assertIn('  |       left: "left thing"\n', said)
        # Killed in the second run: there is no list at its end, and the first run's is not its list.
        _, said = self.run_it(log[: log.rindex("────────────")] + "Killed\n", 137)
        self.assertIn("FAILED coverage\n", said)
        self.assertIn('  |     thread \'compares\' (7263) panicked', said)

    def test_a_test_that_fails_on_main_too_is_marked_and_still_fails(self):
        there = "     Summary [ 0.1s] 1 test run\n        FAIL [ 0.1s] (1/1) weft-domain abuse::tests::errs\n"
        code, said = self.run_it(TESTS, 1, on_main=there)
        self.assertEqual(code, 1)
        self.assertIn("weft-domain abuse::tests::errs (also on main)\n", said)
        self.assertEqual(said.count("(also on main)"), 1, said)
        # Built apart, so that main's programs never take the place of the branch's.
        self.assertRegex(self.asked, rf"in ({self.fake}/tmp/\S+/main) for \1/target\n")
        (self.fake / "fails-on-main").unlink()
        self.assertNotIn("(also on main)", self.run_it(TESTS, 1)[1])

    def test_what_hangs_on_main_is_stopped_within_the_limit_with_all_it_started(self):
        (self.fake / "hangs").touch()
        for limit in ("1", "5", "20"):
            began = time.monotonic()
            code, said = self.run_it(STATIC.replace("  - tools/factory/x.sh: bash -n failed\n", ""), 1, WEFT_GATES_MAIN_LIMIT=limit)
            # The same room beside its limit for each try, and far less than the stand-in's own ten minutes.
            self.assertLess(time.monotonic() - began, int(limit) + 29)
            self.assertEqual((code, re.findall(r"^FAILED .*", said, re.M)), (1, ["FAILED static checks"]), said)
            # On a busy machine the first limit may end it before it started anything, which tries nothing.
            if (self.fake / "hung").exists():
                break
        started = int((self.fake / "hung").read_text())
        for _ in range(1200):
            if subprocess.run(["kill", "-0", str(started)], capture_output=True).returncode:
                return
            time.sleep(0.05)
        os.kill(started, signal.SIGKILL)
        self.fail("what the command started on main still runs")

    def test_a_command_gets_a_database_and_its_own_exit_code(self):
        command = ["--database", "sh", "-c", 'echo "$WEFT_TEST_DATABASE_URL"; exit 7']
        code, said = self.run_it("", args=command)
        self.assertEqual(code, 7, said)
        self.assertRegex(said, r"^postgres://weft@127\.0\.0\.1:\d+/postgres\n$")
        (self.bin / "initdb").write_text("#!/bin/sh\necho 'initdb: no room'\nexit 1\n")
        code, said = self.run_it("", args=command)
        self.assertEqual(code, 2)
        self.assertRegex(said, "^could not start: Postgres did not start: initdb: no room")

    def test_nothing_made_for_linux_is_installed_on_another_system(self):
        self.lacks("cargo-nextest")
        (self.fake / "system").write_text("Darwin\n")
        code, said = self.run_it("  cargo-nextest not installed: falling back to cargo test\n")
        self.assertEqual(code, 1)
        self.assertIn("no ready-made cargo-nextest for Darwin on x86_64", said)
        self.assertNotIn("curl", self.asked)

    def test_a_gate_is_marked_only_for_what_main_says_too(self):
        code, said = self.run_it(STATIC, 1, on_main=STATIC.replace("401", "409").replace("bash -n failed", "has no row"))
        self.assertEqual(code, 1)
        self.assertEqual(re.findall(r"^FAILED .*", said, re.M), ["FAILED static checks (also on main)", "FAILED static checks"])
        self.assertEqual(said.count("  again: cargo xtask check\n"), 2)

    def test_a_scenario_in_the_browser_is_named_with_what_repeats_it(self):
        _, said = self.run_it(BROWSER, 1)
        self.assertIn("FAILED dashboard: Bypass › Asks for its id\n", said)
        self.assertIn("  |     Error: expect(locator).toBeVisible() failed\n", said)
        self.assertIn("(cd web/dashboard && pnpm exec bddgen && ", said)
        self.assertIn("--grep 'Bypass Asks for its id(?!\\S)')\n", said)

    def test_a_scenario_of_the_features_is_named_by_its_file(self):
        steps = "    ✔> Given a team\n    ✘  Then it holds\n      Step failed:\n      Defined: specs/features/jobs.feature:12:5\n    Scenario: Next\n     ✔  Given more\n"
        log = TESTS.replace("weft-domain abuse::tests::errs", "weft-features run::every").replace('    Error: "no such thing"\n', steps)
        _, said = self.run_it(log, 1)
        self.assertIn("FAILED tests: run::every (jobs.feature:12)\n", said)
        self.assertNotIn("Given more", said)
        self.assertIn("  again: WEFT_FEATURE=jobs.feature cargo nextest run -p weft-features ", said)

    def test_the_line_that_names_the_fault_is_among_those_it_says(self):
        noise = "".join(f"Checking crate {n}\n" for n in range(40))
        lint = f"{noise}/x/web/ui/src/index.ts\n  3:5  error  'unused' is never used\n{noise}✖ 1 problem (1 error, 0 warnings)\n"
        layout = "1 Rust file(s) not laid out as rustfmt does. Repair: `rustfmt a.rs` (`cargo fmt` does not see every file)"
        for gate, log, first, again in (
            ("format", "", f"xtask: gate `format` failed: {layout}", "cargo xtask check"),
            ("web lint", lint, "/x/web/ui/src/index.ts", "pnpm --dir web run lint"),
            ("Semgrep", f"{noise}  hex\n", "Checking crate 23", "cargo xtask semgrep"),
        ):
            with self.subTest(gate):
                ran = layout if gate == "format" else "it exited with 1"
                _, said = self.run_it(f"▶ {gate}\n{log}\nxtask: gate `{gate}` failed: {ran}\n", 1)
                self.assertIn(f"FAILED {gate}\n  | {first}\n", said)
                self.assertIn(f"  again: {again}\n", said)

    def test_what_it_cannot_read_is_still_a_failure_with_its_end(self):
        noise = "".join(f"line {n}\n" for n in range(50))
        for log, status, gate, last in (
            (f"▶ tests\n{noise}Killed\n", 137, "tests", "Killed"),
            ("error: could not compile `xtask`\n", 101, "before the first gate", "error: could not compile `xtask`"),
            ("", 127, "before the first gate", ""),
            (f"▶ a new gate\n{noise}\nxtask: gate `a new gate` failed: odd\n", 1, "a new gate", "xtask: gate `a new gate` failed: odd"),
        ):
            with self.subTest(log[:30]):
                code, said = self.run_it(log, status)
                self.assertEqual(code, 1)
                self.assertIn(f"FAILED {gate}\n", said)
                self.assertIn(last, said)
                self.assertLessEqual(said.count("\n  |"), 20)
                self.assertIn(f"exit code {status}", said)

    def test_a_build_that_failed_is_repeated_without_the_tests(self):
        log = "▶ tests\nerror[E0308]: mismatched types\n --> a.rs:1:1\n\n" + TESTS.splitlines()[-1]
        _, said = self.run_it(log, 1)
        self.assertIn("  | error[E0308]: mismatched types\n", said)
        self.assertIn("  again: cargo nextest run --no-run --locked -p weft-domain\n", said)
        self.assertEqual(self.as_printed(said)[0], [1])
        _, said = self.run_it(log.replace("-p weft-domain", "--workspace --exclude weft-a --exclude weft-b"), 1)
        self.assertIn("  again: cargo nextest run --no-run --locked --workspace --exclude weft-a --exclude weft-b\n", said)

    def test_it_says_that_the_branch_is_behind_before_it_builds(self):
        git(self.fake, "clone", "-q", "origin", "other")
        for name in ("two", "three"):
            git(self.fake / "other", "commit", "-qm", name, "--allow-empty")
        git(self.fake / "other", "push", "-q", "origin", "main")
        code, said = self.run_it("✓ format (0.2s)\n")
        self.assertEqual(code, 0)
        self.assertRegex(said, r"^The branch is behind main by 2 commit\(s\): .*\nGreen: ")
        shutil.rmtree(self.fake / "origin")
        self.assertRegex(self.run_it("")[1], r"^main could not be fetched \(.+\): ")

    def test_it_installs_what_is_missing_and_only_with_the_right_checksum(self):
        self.lacks("cargo-nextest", "ast-grep", "semgrep")
        shutil.copy(self.fake / "nothing", self.fake / "cargo-nextest")
        with tarfile.open(self.fake / "archive", "w:gz") as archive:
            archive.add(self.fake / "cargo-nextest", "cargo-nextest")
        got = hashlib.sha256((self.fake / "archive").read_bytes()).hexdigest()
        fallback = "  cargo-nextest not installed: falling back to cargo test\n✓ tests (1s)\n"
        code, said = self.run_it(fallback)
        self.assertEqual(code, 1, said)
        pinned = next(sum_ for name, _, arch, sum_, _ in PINNED if (name, arch) == ("cargo-nextest", "x86_64"))
        self.assertIn(" https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-", self.asked)
        self.assertIn(f"has another checksum: {got}, and not {pinned}", said)
        self.assertFalse((self.home / ".cargo/bin/cargo-nextest").exists())
        # ast-grep and Semgrep came from the files CI installs them from, and cargo-machete was there.
        for name, requirements in (("ast-grep", ".unslop"), ("semgrep", ".semgrep")):
            self.assertIn(f"-r {requirements}/requirements.txt\n", self.asked)
            self.assertTrue((self.home / f".cache/weft-{name}/bin/{name}").exists())
        self.assertNotIn("cargo-machete", re.sub("cargo machete", "", self.asked))
        other = self.fake / "gates.sh"
        other.write_text(re.sub(r"\b[0-9a-f]{64}\b", got, SCRIPT.read_text()))
        self.assertEqual(self.run_it("✓ tests (1s)\n", script=other)[0], 0)
        self.assertTrue((self.home / ".cargo/bin/cargo-nextest").exists())

    def test_a_tool_that_could_not_be_installed_is_neither_silent_nor_green(self):
        self.lacks("cargo-machete", "ast-grep")
        (self.fake / "no-pip").touch()
        code, said = self.run_it(
            "  SKIPPED: ast-grep (`pip install`) is not installed here. CI will run this gate.\n"
            "  SKIPPED: cargo-machete is not installed here. CI will run this gate.\n"
        )
        self.assertEqual(code, 1)
        self.assertIn("ast-grep could not be installed: ERROR: No matching distribution found", said)
        self.assertRegex(said, r"cargo-machete \S+ could not be downloaded: curl: \(6\)")
        self.assertRegex(said.splitlines()[-1], r"^Not green: .*2 tool\(s\)")
        # The gates that need them were never reached: one before them is red, or none that needs them ran.
        for log, status in (("▶ format\n\nxtask: gate `format` failed: it exited with 1\n", 1), ("✓ format (0.2s)\n", 0)):
            code, said = self.run_it(log, status)
            self.assertEqual(code, 1)
            self.assertIn("not run here: Rust rule pack: ast-grep could not be installed: ERROR: No matching", said)
            self.assertRegex(said, r"not run here: unused dependencies: cargo-machete \S+ could not be downloaded: curl: \(6\)")

    def test_ci_installs_the_same_releases(self):
        workflow = (HERE / "../../.github/workflows/ci.yml").read_text()
        tools = re.findall(r"\b(cargo-(?:nextest|machete))(?:@([\d.]+))?(?=[,\s])", "\n".join(re.findall(r"^ +tool: .*$", workflow, re.M)))
        self.assertEqual(set(tools), {(name, release) for name, release, *_ in PINNED})
        self.assertEqual(len(PINNED), 4)
        for name, release, arch, _, address in PINNED:
            self.assertIn(f"{release}/{name}-", address)
            self.assertIn(arch, address)

    def test_help_and_what_it_does_not_know(self):
        code, said = self.run_it("", args=["--help"])
        self.assertEqual(code, 0)
        self.assertIn("The last line says", said)
        code, said = self.run_it("", args=["--fast"])
        self.assertEqual((code, said.splitlines()[-1]), (2, "could not start: it does not know --fast"))
        self.assertEqual(self.run_it("", args=["--database"]), (2, "could not start: --database needs the command to run\n"))
        self.assertEqual(self.asked, "")


if __name__ == "__main__":
    unittest.main()
