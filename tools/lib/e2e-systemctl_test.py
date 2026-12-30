#!/usr/bin/env python3
"""tools/e2e/systemctl gives a unit's program the settings systemd gives it, or says which it cannot. Run by `cargo xtask
check` and by hand, without root, in a folder of its own, with a program that only writes down what it was given."""

import getpass
import os
import re
import shutil
import subprocess
import tempfile
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RUNTIME = ROOT / "crates/application/src/install_runtime.rs"
# Whole or not there at all, as the test reads it while the unit runs.
PROGRAM = '#!/bin/sh\nenv -0 >"$0.part" && mv "$0.part" "$0.given"\n'


class Systemctl(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(os.path.realpath(tempfile.mkdtemp(prefix="systemctl-test-")))
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        self.units, self.program, self.file = self.tmp / "etc/systemd/system", self.tmp / "program", self.tmp / "file.env"
        for folder in (self.units, self.tmp / "var/log", self.tmp / "run", self.tmp / "bin"):
            folder.mkdir(parents=True)
        self.executable(self.program, PROGRAM)
        # Only root may become another user, and here the unit's user is who runs this.
        self.executable(self.tmp / "bin/setpriv", '#!/bin/sh\nwhile [ "$1" != env ]; do shift; done\nexec "$@"\n')

    def executable(self, path, text):
        path.write_text(text)
        path.chmod(0o755)

    def systemctl(self, *words):
        here = {**os.environ, "WEFT_SYSTEMCTL_ROOT": str(self.tmp), "PATH": f"{self.tmp}/bin:{os.environ['PATH']}"}
        return subprocess.run([ROOT / "tools/e2e/systemctl", *words], env=here, capture_output=True, text=True, timeout=60)

    def unit(self, text):
        (self.units / "made-up.service").write_text(text)
        self.addCleanup(self.systemctl, "stop", "made-up")

    def started(self, text):
        """What the program of a unit with `text` was given, by name."""
        self.unit(text)
        given = self.tmp / "program.given"
        given.unlink(missing_ok=True)
        ran = self.systemctl("start", "made-up")
        until = time.monotonic() + 60
        while ran.returncode == 0 and not given.exists() and time.monotonic() < until:
            time.sleep(0.02)
        log = self.tmp / "var/log/made-up.log"
        said = f"{ran.stderr}{log.read_text() if log.exists() else ''}"
        self.assertTrue(given.exists(), f"the unit's program did not write down what it was given: {said}")
        self.systemctl("stop", "made-up")
        return dict(one.split("=", 1) for one in given.read_text().split("\0") if one)

    def given(self, *lines, file=None):
        """The same of a unit with these lines, both as a service that stays and as one that runs to its end."""
        if file is not None:
            self.file.write_text(file)
            lines = (f"EnvironmentFile={self.file}", *lines)
        text = "\n".join(["[Service]", f"ExecStart={self.program}", *lines, ""])
        stays, ends = self.started(text), self.started(f"{text}Type=oneshot\n")
        self.assertEqual(stays, ends)
        return stays

    def refused(self, *lines, says, never=()):
        self.unit("\n".join(["[Service]", *lines, ""]))
        ran = self.systemctl("start", "made-up")
        self.assertNotEqual(ran.returncode, 0, lines)
        for words in ("made-up", *says):
            self.assertIn(words, ran.stderr)
        for words in never:
            self.assertNotIn(words, ran.stderr)
        self.assertFalse((self.tmp / "program.given").exists())

    def test_the_runtime_services_own_unit_gets_each_of_its_settings(self):
        unit = re.search(r"weft-runtime\.service <<'WEFT_UNIT'\n(.*?\n)WEFT_UNIT\n", RUNTIME.read_text(), re.S)[1]
        unit = unit.replace("{releases}", "https://example.org/releases")
        named = re.findall(r"^Environment=(\w+)=(\S+)$", unit, re.M)
        self.assertEqual(len(named), len(re.findall("^Environment", unit, re.M)), "a line this test cannot read")
        self.assertIn(("WEFT_RELEASES", "https://example.org/releases"), named)
        unit, programs = re.subn("^ExecStart=.*$", f"ExecStart={self.program}", unit, flags=re.M)
        self.assertEqual(programs, 1)
        given = self.started(unit)
        self.assertEqual({name: given.get(name) for name, _ in named}, dict(named))

    def test_every_line_arrives_in_order_and_a_later_one_wins(self):
        given = self.given("Environment=ONE=1", "Environment=TWO=2", "Environment=ONE=3", " Environment = FOUR=4")
        self.assertEqual([given.get(name) for name in ("ONE", "TWO", "FOUR")], ["3", "2", "4"])

    def test_an_empty_line_clears_those_before_it(self):
        given = self.given("Environment=ONE=1", "Environment=TWO=2", "Environment=", "Environment=THREE=3")
        self.assertEqual([given.get(name) for name in ("ONE", "TWO", "THREE")], [None, None, "3"])

    def test_several_on_a_line_and_quoted_ones_arrive_whole(self):
        given = self.given("""Environment=ONE=1 "TWO=a  b" 'THREE=c "d"' FOUR="e f" FIVE=* SIX=""")
        want = {"ONE": "1", "TWO": "a  b", "THREE": 'c "d"', "FOUR": "e f", "FIVE": "*", "SIX": ""}
        self.assertEqual({name: given.get(name) for name in want}, want)

    def test_the_file_wins_and_its_quotes_go(self):
        file = "# ONE=no\n; ONE=no\n\nONE=file\nTWO=\"a  b\"\nTHREE='c \"d\"'\n FOUR = e f \nFIVE=g\"h\"\nSIX=\nno name\nLAST=l"
        given = self.given("Environment=ONE=unit SEVEN=unit", file=file)
        want = {"ONE": "file", "TWO": "a  b", "THREE": 'c "d"', "FOUR": "e f", "FIVE": 'g"h"', "SIX": "", "SEVEN": "unit", "LAST": "l"}
        self.assertEqual({name: given.get(name) for name in want}, want)

    def test_a_unit_names_another_home_than_its_users(self):
        lines = ["[Service]", f"ExecStart={self.program}", f"User={getpass.getuser()}", ""]
        self.assertEqual(self.started("\n".join(lines))["USER"], getpass.getuser())
        self.assertEqual(self.started("\n".join([*lines, "Environment=HOME=/elsewhere", ""]))["HOME"], "/elsewhere")

    def test_what_systemd_adds_up_and_this_does_not_stops_the_start(self):
        program = f"ExecStart={self.program}"
        self.file.write_text("ONE=1\n")
        one_line, teach = "one line", "teach tools/e2e/systemctl to add them up"
        # Only what this takes apart at its spaces may be told to go on one line: the others would start wrong there.
        for key, value, remedy, wrong in (
            ("ExecStart", self.program, teach, one_line),
            ("ExecStartPre", "/bin/true", teach, one_line),
            ("EnvironmentFile", self.file, teach, one_line),
            ("RuntimeDirectory", "made-up", teach, one_line),
            ("Requires", "other.service", one_line, teach),
            ("AmbientCapabilities", "CAP_KILL", one_line, teach),
        ):
            with self.subTest(key):
                twice = [f"{key}={value}"] * 2
                self.refused(*([] if key == "ExecStart" else [program]), *twice, says=[f"{key}=", remedy], never=[wrong])

    def test_what_it_cannot_read_stops_the_start(self):
        program = f"ExecStart={self.program}"
        for line in (r"Environment=ONE=a\tb", "Environment=ONE=%i", 'Environment="ONE=a'):
            with self.subTest(line):
                self.refused(program, line, says=["Environment="])
        self.refused(program, "# not this \\", "ExecStartPre=/bin/echo \\", "  more", says=["on one line"])
        for line in ('ONE="a', "ONE='a'b", r"ONE=a\b"):
            with self.subTest(line):
                self.file.write_text(f"{line}\n")
                self.refused(program, f"EnvironmentFile={self.file}", says=["EnvironmentFile=", "ONE"])
        self.file.unlink()
        self.refused(program, f"EnvironmentFile={self.file}", says=["EnvironmentFile=", str(self.file)])


if __name__ == "__main__":
    unittest.main()
