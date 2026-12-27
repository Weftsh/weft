#!/usr/bin/env python3
"""Holds `tools/check-specs.sh --drop` to small models, with the real TLC. It needs Java, so it is no part of `cargo xtask
check`: CI runs it in the lint leg, after "TLA+ specs", when this folder or `tools/check-specs.sh` changed."""

import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

sys.dont_write_bytecode = True
import drop_rules  # noqa: E402

HERE = pathlib.Path(__file__).resolve().parent
CHECK_SPECS = HERE.parent / "check-specs.sh"
EXTENDS_DOOR = "---- MODULE DoorMC ----\nEXTENDS Door\n====\n"
# The same model by INSTANCE, which a model on top of another uses.
INSTANCE_DOOR = """---- MODULE DoorAgainMC ----
VARIABLES pushed, size, going, live, cut
INSTANCE Door
====
"""
CUT = "INVARIANT NeverCut\n"
BACK = "PROPERTY NeverBack\n"
LIVE = "PROPERTY NewestIsLive\n"
BARE = "SPECIFICATION Spec\nINVARIANT TypeOK\n"


class DropRules(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.work = pathlib.Path(work.name)
        self.specs = self.work / "specs"
        self.specs.mkdir()

    def drop(self, model, files, code=0, **env):
        """What `--drop <model>` prints on the models of this folder and `files`: its lines, without the folder's name."""
        for module in HERE.glob("*.tla"):
            shutil.copy(module, self.specs)
        for name, text in files.items():
            (self.specs / name).write_text(text)
        ran = subprocess.run(
            ["bash", CHECK_SPECS, "--drop", model], capture_output=True, text=True,
            env={**os.environ, "WEFT_SPECS": str(self.specs), **env},
        )
        self.assertEqual(ran.returncode, code, ran.stdout + ran.stderr)
        return (ran.stdout if code == 0 else ran.stderr).replace(f"{self.specs}/", "").splitlines()

    def java(self, name, script):
        """A `java`, by `name`, that runs `script` first, in the folder of the copy when it is TLC that is started."""
        java = self.work / name
        java.write_text(f'#!/usr/bin/env bash\ncase "$*" in *tlc2.TLC*)\n{script}\n;; esac\nexec java "$@"\n')
        java.chmod(0o755)
        return str(java)

    def test_prints_a_guard_and_an_if_that_no_claim_holds(self):
        said = self.drop("DoorMC", {"DoorMC.tla": EXTENDS_DOOR, "DoorMC.cfg": BARE})
        self.assertEqual(said, [
            "Door.tla: 4 rules, asked of DoorMC",
            "",
            "No claim notices:",
            "Door.tla:25: Start: guard made TRUE: going = 0",
            "Door.tla:31: End: IF made FALSE: keeps",
            "Door.tla:31: End: IF made TRUE: keeps",
            "",
            "4 tried: 1 noticed, 3 unnoticed, 0 not known",
        ])

    def test_prints_neither_with_the_claims_that_hold_them(self):
        said = self.drop("DoorMC", {"DoorMC.tla": EXTENDS_DOOR, "DoorMC.cfg": BARE + CUT + BACK + LIVE})
        self.assertEqual(said[1:], ["", "4 tried: 4 noticed, 0 unnoticed, 0 not known"])

    def test_asks_every_config_that_reaches_the_module_and_prints_what_none_noticed(self):
        files = {
            "DoorMC.tla": EXTENDS_DOOR, "DoorMC.cfg": BARE + CUT,
            "DoorAgainMC.tla": INSTANCE_DOOR, "DoorAgainMC.cfg": "INIT Init\nNEXT Next\n" + BACK,
            # One that must break is not asked, nor is one of another model.
            "DoorMC.must-fail.cfg": "SPECIFICATION Gone\n",
            "OtherMC.tla": "---- MODULE OtherMC ----\n====\n", "OtherMC.cfg": "SPECIFICATION Gone\n",
        }
        said = self.drop("DoorMC", files)
        self.assertEqual(sorted(said[0].split("asked of ")[1].split(", ")), ["DoorAgainMC", "DoorMC"])
        self.assertEqual(said[2:], [
            "No claim notices:", "Door.tla:31: End: IF made TRUE: keeps", "",
            "4 tried: 3 noticed, 1 unnoticed, 0 not known",
        ])

    def test_finds_every_rule_however_it_is_written_and_nothing_else(self):
        files = {
            "ShapesMC.tla": "---- MODULE ShapesMC ----\nEXTENDS Shapes\n====\n",
            "ShapesMC.cfg": "SPECIFICATION Spec\nPROPERTY Claim\nCHECK_DEADLOCK FALSE\n",
        }
        self.assertEqual(self.drop("ShapesMC", files)[3:-2], [
            "Shapes.tla:12: Set: IF made FALSE: n > 1",
            "Shapes.tla:12: Set: IF made TRUE: n > 1",
            "Shapes.tla:14: TwoOnALine: guard made TRUE: a = 0",
            "Shapes.tla:14: TwoOnALine: guard made TRUE: b # 1",
            "Shapes.tla:18: ShortBeforeAList: IF made FALSE: p",
            "Shapes.tla:18: ShortBeforeAList: IF made TRUE: p",
            "Shapes.tla:20: ShortBeforeAList: guard made TRUE: b = 0",
            "Shapes.tla:20: ShortBeforeAList: guard made TRUE: Low(a)",
            "Shapes.tla:24: OverLines: guard made TRUE: \\/ a = 1 \\/ b = 1",
            "Shapes.tla:26: OverLines: guard made TRUE: a < 2",
            "Shapes.tla:26: OverLines: guard made TRUE: b < 2",
            "Shapes.tla:31: Within: guard made TRUE: \\A m \\in {0, 1} : m = n => a # m",
            "Shapes.tla:32: Within: guard made TRUE: b = n",
            "Shapes.tla:33: Within: guard made TRUE: b = 1",
            "Shapes.tla:38: Next: guard made TRUE: a = b",
        ])

    def test_finds_the_same_rules_in_a_model_indented_with_tabs(self):
        # TLC's parser counts a tab up to the next multiple of 8, and a rule is cut out by the columns it gives.
        spaces = """---- MODULE Tabs ----
EXTENDS Naturals
VARIABLE a
Init == a = 0
Up ==
        /\\ a < 3
        /\\ IF a = 1  THEN a' = 3
                    ELSE a' = (a + 1) % 4
Next == Up \\/ (a = 3 /\\ UNCHANGED a)
====
"""
        # One begins a line, one stands within it after two spaces, and one before a rule.
        tabs = spaces.replace("        /\\ a", "\t/\\ a").replace("        /\\ IF", "  \t/\\\tIF").replace(
            "                    ELSE", "\t\t    ELSE")
        self.assertEqual(tabs.count("\t"), 5)
        files = {"TabsMC.tla": "---- MODULE TabsMC ----\nEXTENDS Tabs\n====\n", "TabsMC.cfg": "INIT Init\nNEXT Next\n"}
        said = self.drop("TabsMC", {**files, "Tabs.tla": tabs})
        self.assertEqual(said, self.drop("TabsMC", {**files, "Tabs.tla": spaces}))
        self.assertEqual(said[3:], [
            "Tabs.tla:6: Up: guard made TRUE: a < 3",
            "Tabs.tla:7: Up: IF made FALSE: a = 1",
            "Tabs.tla:7: Up: IF made TRUE: a = 1",
            "Tabs.tla:9: Next: guard made TRUE: a = 3",
            "",
            "4 tried: 0 noticed, 4 unnoticed, 0 not known",
        ])

    def test_keeps_what_follows_a_rule_in_its_column(self):
        def without(source, begin, end):
            return drop_rules.without(source, drop_rules.Rule(begin, end, "A", "IF", "TRUE", ""))

        self.assertEqual(without("IF p THEN /\\ a\n          /\\ b", (0, 3), (0, 4)),
                         "IF TRUE\n     THEN /\\ a\n          /\\ b")
        self.assertEqual(without("IF n > 1 THEN /\\ a", (0, 3), (0, 8)), "IF TRUE  THEN /\\ a")
        self.assertEqual(without("/\\ (\\/ a\n    \\/ b) /\\ c\n/\\ d", (0, 4), (1, 8)),
                         "/\\ (TRUE\n        ) /\\ c\n/\\ d")

    def test_prints_a_run_that_reached_the_limit_apart_and_never_as_noticed(self):
        endless = """---- MODULE Endless ----
EXTENDS Naturals
VARIABLE n
Init == n = 0
Next == n < 3 /\\ n' = n + 1
====
"""
        said = self.drop("EndlessMC", {
            "Endless.tla": endless, "EndlessMC.tla": "---- MODULE EndlessMC ----\nEXTENDS Endless\n====\n",
            "EndlessMC.cfg": "INIT Init\nNEXT Next\nCHECK_DEADLOCK FALSE\n",
        }, TLC_LIMIT="10")
        self.assertEqual(said[1:], [
            "", "Not known:",
            "Endless.tla:5: Next: guard made TRUE: n < 3 (EndlessMC took longer than 10 s)",
            "", "1 tried: 0 noticed, 0 unnoticed, 1 not known",
        ])

    def test_prints_a_run_that_stood_still_apart_and_never_as_noticed(self):
        # What `--one` leaves of a run its watcher ended, both times (`xtask/src/check_specs_tests.rs` tries the watcher).
        java = self.java("still", """if grep -q 'IF TRUE' Door.tla; then touch DoorMC.still; exit 137; fi""")
        said = self.drop("DoorMC", {"DoorMC.tla": EXTENDS_DOOR, "DoorMC.cfg": BARE}, JAVA=java)
        self.assertEqual(said[-4:], [
            "Not known:", "Door.tla:31: End: IF made TRUE: keeps (TLC stood still 2 times on DoorMC)", "",
            "4 tried: 1 noticed, 2 unnoticed, 1 not known",
        ])

    def test_refuses_what_it_cannot_answer(self):
        door = {"DoorMC.tla": EXTENDS_DOOR, "DoorMC.cfg": BARE}
        still = "---- MODULE StillMC ----\nVARIABLE n\nInit == n = 0\nNext == UNCHANGED n\n====\n"
        broken = self.java("broken", """if grep -q 'IF TRUE' Door.tla; then sed -i.was 's/IF TRUE/IF IF/' Door.tla; fi""")
        still_java = self.java("still", "touch DoorMC.still; exit 137")
        for model, files, code, env, why in [
            ("GoneMC", door, 1, {}, "no model Gone.tla"),
            ("Shapes", door, 1, {}, "no config"),
            ("StillMC", {"Still.tla": still.replace("StillMC", "Still"), "StillMC.cfg": "INIT Init\nNEXT Next\n",
                         "StillMC.tla": "---- MODULE StillMC ----\nEXTENDS Still\n====\n"}, 1, {}, "no rule to take away"),
            ("DoorMC", {**door, "DoorMC.cfg": BARE + "INVARIANT NeverLive\n",
                        "DoorMC.tla": EXTENDS_DOOR.replace("====", "NeverLive == live = 0\n====")}, 1, {}, "does not hold as it is"),
            ("DoorMC", door, 1, {"TLC_LIMIT": "0.01"}, "longer than 0.01 s as it is"),
            ("DoorMC", door, 1, {"JAVA": still_java}, "TLC stood still 2 times on DoorMC as it is"),
            ("DoorMC", door, 1, {"JAVA": broken}, "a mistake of this tool"),
            ("", door, 1, {}, "no model .tla"),
        ]:
            with self.subTest(why):
                self.assertIn(why, "\n".join(self.drop(model, files, code, **env)))

    def test_counts_an_error_of_tlc_as_noticed_but_not_a_machine_out_of_memory(self):
        java = self.java("java", """if grep -q 'IF FALSE' Door.tla; then echo 'Error: Overflow when computing 2147483647+1'; exit 255; fi
if grep -q 'IF TRUE' Door.tla; then echo 'java.lang.OutOfMemoryError: Java heap space'; exit 255; fi""")
        said = self.drop("DoorMC", {"DoorMC.tla": EXTENDS_DOOR, "DoorMC.cfg": BARE}, JAVA=java)
        self.assertEqual(said[2:], [
            "No claim notices:", "Door.tla:25: Start: guard made TRUE: going = 0", "", "Not known:",
            "Door.tla:31: End: IF made TRUE: keeps (TLC stopped with 255 on DoorMC)", "",
            "4 tried: 2 noticed, 1 unnoticed, 1 not known",
        ])


if __name__ == "__main__":
    unittest.main()
