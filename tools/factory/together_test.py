"""The tests of this folder pass in one process too, as `python3 -m unittest a_test b_test` starts them. `cargo xtask check`
starts each file by itself, which never meets what one of them leaves behind for the next (#954)."""

import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

HERE = pathlib.Path(__file__).resolve().parent
# stack_test starts the real programs, and this one would start itself.
APART = {"stack_test", "together_test"}
# Loads every file named, then runs the first test of each: all of them a second time would take half a minute, and one is
# enough to meet what the files before it changed for the whole process, or cleaned up.
FIRST_OF_EACH = """
import sys, unittest

def tests(suite):
    for one in suite:
        yield from tests(one) if isinstance(one, unittest.TestSuite) else [one]

loaded = [unittest.defaultTestLoader.loadTestsFromName(name) for name in sys.argv[1:]]
first = unittest.TestSuite(next(tests(suite)) for suite in loaded)
sys.exit(not unittest.TextTestRunner().run(first).wasSuccessful())
"""


def together(folder):
    """How the test files of `folder` went in one process, and what they left in the temporary directory."""
    names = sorted({path.stem for path in folder.glob("*_test.py")} - APART)
    with tempfile.TemporaryDirectory() as empty:
        ran = subprocess.run(
            [sys.executable, "-B", "-c", FIRST_OF_EACH, *names],
            cwd=folder,
            env={**os.environ, "TMPDIR": empty},
            capture_output=True,
            text=True,
            check=False,
        )
        return ran, os.listdir(empty)


class Together(unittest.TestCase):
    def test_the_files_of_this_folder_pass_in_one_process_and_leave_nothing(self):
        ran, left = together(HERE)
        self.assertEqual(ran.returncode, 0, ran.stderr)
        self.assertEqual(left, [])

    def made_up(self, **files):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        for name, text in files.items():
            pathlib.Path(folder.name, f"{name}.py").write_text(text)
        return together(pathlib.Path(folder.name))[0]

    # What release_test.py did, each with a file after it that passes by itself.
    COPY = 'import pathlib, sys, tempfile, unittest\nCOPY = tempfile.TemporaryDirectory(prefix="a copy of tools ")\n'
    TEST = "class T(unittest.TestCase):\n    def test(self):\n        "

    def test_a_shared_folder_removed_after_the_first_file_is_seen(self):
        ran = self.made_up(
            # Python 3.9, a Mac's, runs a module's cleanups only where there is a tearDownModule.
            a_test=f"{self.COPY}unittest.addModuleCleanup(COPY.cleanup)\ntearDownModule = lambda: None\n{self.TEST}pass\n",
            b_test=f"import pathlib, unittest\nfrom a_test import COPY\n{self.TEST}pathlib.Path(COPY.name, 'github').mkdir()\n",
        )
        self.assertEqual(ran.returncode, 1, ran.stderr)
        self.assertRegex(ran.stderr, r"FileNotFoundError: .*/a copy of tools .*/github")

    def test_a_copy_left_first_in_the_import_path_is_seen(self):
        ran = self.made_up(
            a_test=f"""{self.COPY}pathlib.Path(COPY.name, "factory").mkdir()
pathlib.Path(COPY.name, "factory/b_test.py").write_text(pathlib.Path("b_test.py").read_text())
sys.path.insert(0, f"{{COPY.name}}/factory")
{self.TEST}pass
""",
            b_test=f"import pathlib, unittest\npathlib.Path(__file__).with_name('a_test.py').read_text()\n{self.TEST}pass\n",
        )
        self.assertEqual(ran.returncode, 1, ran.stderr)
        self.assertRegex(ran.stderr, r"FileNotFoundError: .*/a copy of tools .*/factory/a_test\.py")


if __name__ == "__main__":
    unittest.main()
