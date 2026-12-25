#!/usr/bin/env python3
"""tools/e2e/github.mjs gives no installation of the App a number twice, also after it was started again: the control
plane's database outlives it, and holds which team each number is linked to. Run by `cargo xtask check` and by hand. On a
port of its own."""

import http.client
import subprocess
import unittest
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

GITHUB = Path(__file__).resolve().parents[1] / "e2e/github.mjs"


class GitHub(unittest.TestCase):
    def installed(self, *accounts):
        """Starts the stand-in, installs the App on each account and stops it: the installations' ids."""
        with subprocess.Popen(["node", GITHUB, "0"], stdout=subprocess.PIPE, text=True) as running:
            try:
                port = int(running.stdout.readline().rsplit(":", 1)[1])
                return [self.install(port, account) for account in accounts]
            finally:
                running.kill()

    def install(self, port, account):
        connection = http.client.HTTPConnection("127.0.0.1", port, timeout=20)
        self.addCleanup(connection.close)
        connection.request("GET", f"/apps/weft-e2e/installations/create?account={account}&repositories=shop")
        answer = connection.getresponse()
        self.assertEqual(answer.status, 302, answer.read())
        return parse_qs(urlsplit(answer.headers["location"]).query)["installation_id"][0]

    def test_no_installation_id_comes_back_after_a_restart(self):
        acme, globex, again = self.installed("acme", "globex", "acme")
        self.assertEqual(acme, again, "an account keeps its installation while the stand-in runs")
        [initech] = self.installed("initech")
        self.assertEqual(len({acme, globex, initech}), 3, [acme, globex, initech])
        for one in (acme, globex, initech):
            self.assertRegex(one, r"^[1-9]\d*$")
            self.assertLess(int(one), 2**53, "a whole number that JavaScript and Postgres's bigint both hold")


if __name__ == "__main__":
    unittest.main()
