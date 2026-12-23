"""What edge_requests.py says of made-up runs of tools/e2e/edge.sh. The walk once ended in "everything held", exit 0, with
every app unanswered for three minutes, as its table was only printed. Run by `cargo xtask check` and by hand."""

import pathlib
import subprocess
import sys
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).with_name("edge_requests.py")
APPS = ("site", "shop", "front")
PAGES = {"site": "200 <h1>site v1</h1>", "shop": "200 shop v1 greeting=hi path=/", "front": "200 front v1"}
REFUSED = "no answer: [Errno 111] Connection refused"
CUT = ["1. all calling", "2. two cut off", "3. the third too", "4. all back"]
STOP = ["1. all calling", "5. two servers stop"]


def run(titles, change=lambda app, second, row: row, leave_out=()):
    """A run with 60 s for each step and a request a second; `change` gives a request's (took, said), or None for none."""
    with tempfile.TemporaryDirectory() as folder:
        at = pathlib.Path(folder)
        (at / "steps").write_text("".join(f"{i * 60000} {title}\n" for i, title in enumerate(titles)))
        for app in APPS:
            rows = ((s, change(app, s, (12, PAGES[app]))) for s in range(60 * len(titles)))
            text = "".join(f"{s * 1000 + 500} {row[0]} {row[1]}\n" for s, row in rows if row)
            if app not in leave_out:
                (at / f"asked-{app}").write_text(text)
        done = subprocess.run([sys.executable, "-I", SCRIPT, folder, *APPS], capture_output=True, text=True, check=False)
        return done.returncode, done.stdout + done.stderr


class EdgeRequests(unittest.TestCase):
    def test_holds_when_every_request_was_answered(self):
        code, said = run(CUT)
        self.assertEqual(code, 0, said)
        self.assertIn("site: 60 of 60 answered 200", said)
        self.assertNotIn("WRONG", said)

    def test_fails_when_every_app_stops_answering_and_comes_back(self):
        code, said = run(CUT, lambda app, s, row: (3, REFUSED) if 70 <= s < 110 else row)
        self.assertEqual(code, 1, said)
        for app in APPS:
            self.assertIn(f"WRONG: {app} missed 40 of 60 requests in step 2. two cut off", said)
        self.assertIn("not from 10 s to 50 s: " + REFUSED, said)

    def test_fails_for_one_missed_request(self):
        code, said = run(CUT, lambda app, s, row: (3, REFUSED) if (app, s) == ("shop", 200) else row)
        self.assertEqual(code, 1, said)
        self.assertEqual(said.count("WRONG"), 1, said)
        self.assertIn("WRONG: shop missed 1 of 60 requests in step 4. all back", said)

    def test_fails_when_another_apps_page_answers(self):
        code, said = run(CUT, lambda app, s, row: (12, PAGES["site"]) if (app, s) == ("front", 5) else row)
        self.assertEqual(code, 1, said)
        self.assertIn("WRONG: front missed 1 of 60 requests in step 1. all calling", said)

    def test_fails_for_a_step_nobody_asked_in(self):
        for titles, silent in ((CUT, 3), (STOP, 1)):
            code, said = run(titles, lambda app, s, row, gone=silent * 60: row if s < gone else None)
            self.assertEqual(code, 1, said)
            self.assertIn(f"WRONG: site was not asked once in step {titles[silent]}", said)

    def test_fails_when_a_visitor_left_no_file(self):
        code, said = run(CUT, leave_out=("shop",))
        self.assertEqual(code, 1, said)
        self.assertIn("WRONG: shop was not asked once in step 1. all calling", said)
        self.assertNotIn("Traceback", said)

    def test_step_5_may_miss_requests_and_step_1_before_it_may_not(self):
        self.assertEqual(run(STOP, lambda app, s, row: (3, REFUSED) if 60 <= s < 100 else row)[0], 0)
        code, said = run(STOP, lambda app, s, row: (3, REFUSED) if s == 30 else row)
        self.assertEqual(code, 1, said)
        self.assertIn("WRONG: site missed 1 of 60 requests in step 1. all calling", said)

    def test_a_request_on_its_way_as_step_5_began_belongs_to_it(self):
        code, said = run(STOP, lambda app, s, row: (30000, "no answer: timed out") if s == 59 else row)
        self.assertEqual(code, 0, said)
        self.assertIn("site: 59 of 59 answered 200", said)
        self.assertIn("site: 60 of 61 answered 200", said)


if __name__ == "__main__":
    unittest.main()
