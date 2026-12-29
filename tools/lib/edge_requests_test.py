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
RESET = "no answer: [Errno 104] Connection reset by peer"
CUT = ["1. all calling", "2. two cut off", "3. the third too", "4. all back"]
STOP = ["1. all calling", "5. two servers stop"]


def run(titles, change=lambda app, second, row: row, leave_out=(), names=APPS, routes=None):
    """A run with 60 s for each step and a request a second; `change` gives a request's (took, said), or None for none.
    `routes` is the file of that name: when the edge address was led to which server."""
    with tempfile.TemporaryDirectory() as folder:
        at = pathlib.Path(folder)
        (at / "steps").write_text("".join(f"{i * 60000} {title}\n" for i, title in enumerate(titles)))
        if routes is not None:
            (at / "routes").write_text("".join(f"{when} {server}\n" for when, server in routes))
        for app in APPS:
            rows = ((s, change(app, s, (12, PAGES[app]))) for s in range(60 * len(titles)))
            text = "".join(f"{s * 1000 + 500} {row[0]} {row[1]}\n" for s, row in rows if row)
            if app not in leave_out:
                (at / f"asked-{app}").write_text(text)
        done = subprocess.run([sys.executable, "-I", SCRIPT, folder, *names], capture_output=True, text=True, check=False)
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

    def test_counts_the_connections_and_those_refused_apart_from_errors(self):
        said_502 = lambda app, s, row: (900, REFUSED) if (app, s) == ("shop", 70) else (3, "502 bad gateway") if s == 80 else row
        code, said = run(CUT, said_502)
        self.assertEqual(code, 1, said)
        self.assertIn("shop: 58 of 60 answered 200 with its own page, 1 refused, the slowest in 900 ms", said)
        self.assertIn("site: 59 of 60 answered 200 with its own page, 0 refused", said)
        self.assertIn("in all: 180 connections, 1 refused, the slowest request in 900 ms", said)

    def test_a_name_may_show_another_apps_page(self):
        code, said = run(CUT, names=("site=shop", "shop=shop"))
        self.assertEqual(code, 1, said)
        self.assertIn("site: 0 of 60 answered 200", said)
        self.assertIn("shop: 60 of 60 answered 200", said)

    # The third server takes the address 20 s into step 3, half a second after front's request of second 139 was asked.
    MOVE = ((10, 2), (140000, 3))

    def one_missed(self, second, took, said, routes=MOVE, titles=CUT):
        """The run in which front's request of that second took so long and was told that, and every other was answered."""
        return run(titles, lambda app, s, row: (took, said) if (app, s) == ("front", second) else row, routes=routes)

    def test_a_connection_that_the_move_of_the_address_cut_is_no_miss_and_is_counted(self):
        for titles in (CUT, ["0. edge mode on", "1. onto the holder", "2. a person drains the holder"]):
            code, said = self.one_missed(139, 1000, RESET, titles=titles)
            self.assertEqual(code, 0, said)
            self.assertNotIn("WRONG", said)
            line = "front: 59 of 60 answered 200 with its own page, 1 refused (1 cut as the address moved), the slowest"
            self.assertIn(line, said.split(titles[2])[1])
            self.assertIn("in all: 180 connections, 1 refused (1 cut as the address moved), the slowest", said)
            self.assertEqual(said.count("cut as the address moved"), 2, said)

    def test_a_reset_that_the_move_did_not_make_is_a_miss(self):
        for why, second, took in (("asked after it", 140, 1000), ("over before it", 139, 400), ("long before", 125, 1000)):
            with self.subTest(why):
                code, said = self.one_missed(second, took, RESET)
                self.assertEqual(code, 1, said)
                self.assertIn("WRONG: front missed 1 of 60 requests in step 3. the third too", said)
                self.assertIn("s: " + RESET, said)
                self.assertNotIn("cut as the address moved", said)

    def test_only_a_reset_is_what_the_move_does(self):
        """Whatever else it was told came from a server that had the connection, or from none in time: that is Weft's."""
        for told in (
            "502 bad gateway",
            f"502 {RESET}",
            PAGES["site"],
            REFUSED,
            "no answer: timed out",
            "no answer: Remote end closed connection without response",
            "no answer: [SSL: TLSV1_ALERT_ACCESS_DENIED] tlsv1 alert access denied (_ssl.c:1000)",
        ):
            with self.subTest(told):
                code, said = self.one_missed(139, 1000, told)
                self.assertEqual(code, 1, said)
                self.assertIn("WRONG: front missed 1 of 60 requests in step 3. the third too", said)

    def test_leaves_nothing_out_when_no_move_was_written(self):
        """None at all, the address led to its first server, and led again to the one that has it."""
        for routes in (None, (), ((140000, 3),), ((10, 3), (140000, 3))):
            with self.subTest(routes):
                code, said = self.one_missed(139, 1000, RESET, routes)
                self.assertEqual(code, 1, said)
                self.assertIn("WRONG: front missed 1 of 60 requests in step 3. the third too", said)


if __name__ == "__main__":
    unittest.main()
