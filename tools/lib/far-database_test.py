#!/usr/bin/env python3
"""tools/e2e/far-database.mjs, which puts the test stack's database a trip away, and tools/e2e/up.sh, which starts it
when WEFT_E2E_DATABASE_DELAY_MS asks for one. Run by `cargo xtask check` and by hand; it touches no stack that is up."""

import hashlib
import os
import shutil
import socket
import subprocess
import tempfile
import threading
import time
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RELAY = ROOT / "tools/e2e/far-database.mjs"
DELAY = 150
ROWS = 10
BAD = ["abc", "-1", "1.5", "70ms", "10000", " 70"]


def database(server):
    """Answers each line with ten rows, each a packet of its own that says how many milliseconds after the question it was
    sent, and `big` with more than one read holds. As slow as on a busy machine, so that every run shows that its own time
    is not taken for distance (issue 736)."""

    def serve(sock):
        with sock, sock.makefile("rb") as asked:
            sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            for line in asked:
                if line == b"big\n":
                    sock.sendall(BIG)
                    continue
                began = time.monotonic()
                for _ in range(ROWS):
                    time.sleep(0.005)
                    sock.sendall(b"row %.3f\n" % ((time.monotonic() - began) * 1000))

    while True:
        try:
            sock, _ = server.accept()
        except OSError:
            return
        threading.Thread(target=serve, args=(sock,), daemon=True).start()


BIG = b"".join(hashlib.sha256(str(n).encode()).digest() for n in range(60_000))


class FarDatabase(unittest.TestCase):
    def setUp(self):
        server = socket.create_server(("127.0.0.1", 0))
        self.addCleanup(server.close)
        threading.Thread(target=database, args=(server,), daemon=True).start()
        with socket.create_server(("127.0.0.1", 0)) as free:
            port = free.getsockname()[1]
        relay = subprocess.Popen(
            ["node", RELAY, str(port), str(server.getsockname()[1]), str(DELAY)], stdout=subprocess.PIPE, text=True
        )
        self.addCleanup(lambda: (relay.kill(), relay.wait(), relay.stdout.close()))
        self.assertIn("listening", relay.stdout.readline())
        self.sock = socket.create_connection(("127.0.0.1", port), timeout=30)
        self.addCleanup(self.sock.close)
        self.answer = self.sock.makefile("rb")
        self.addCleanup(self.answer.close)
        self.ask()  # The connection's own trip is over once this is answered.

    def ask(self, times=1):
        """The milliseconds the questions were on the way: until the last row was here, less the database's own time."""
        started = time.monotonic()
        self.sock.sendall(b"ask\n" * times)
        rows = [self.answer.readline() for _ in range(ROWS * times)]
        took = (time.monotonic() - started) * 1000
        for row in rows:
            self.assertRegex(row, rb"^row [0-9.]+\n$")
        return took - sum(float(row.split()[1]) for row in rows[ROWS - 1 :: ROWS])

    def least(self, times=1):
        """The least of three, or the first under two trips."""
        took = self.ask(times)
        for _ in range(2):
            if took >= 2 * DELAY:
                took = min(took, self.ask(times))
        return took

    def test_an_answer_of_ten_packets_waits_for_one_trip(self):
        took = self.least()
        self.assertGreaterEqual(took, DELAY)
        self.assertLess(took, 2 * DELAY)

    def test_what_is_sent_without_waiting_shares_a_trip_and_what_waits_does_not(self):
        self.assertLess(self.least(times=3), 2 * DELAY)
        self.assertGreaterEqual(self.ask() + self.ask() + self.ask(), 3 * DELAY)

    def test_every_byte_comes_through_in_order_and_so_does_the_end(self):
        self.sock.sendall(b"big\n")
        self.sock.shutdown(socket.SHUT_WR)
        self.assertEqual(hashlib.sha256(self.answer.read()).digest(), hashlib.sha256(BIG).digest())


class Up(unittest.TestCase):
    """up.sh in a tree of its own, where every program it would run only writes down that it was asked to."""

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        shutil.copytree(ROOT / "tools/lib", self.tmp / "weft/tools/lib")
        shutil.copytree(ROOT / "tools/e2e", self.tmp / "weft/tools/e2e")
        self.ran = self.tmp / "ran"
        (self.tmp / "bin").mkdir()
        for name in ["pkill", "runuser", "openssl", "nohup", "curl"]:
            stub = self.tmp / "bin" / name
            stub.write_text(f'#!/bin/sh\necho "{name} $* url=$WEFT_DATABASE_URL" >>"{self.ran}"\necho listening\n')
            stub.chmod(0o755)

    def up(self, delay):
        env = {name: value for name, value in os.environ.items() if not name.startswith("WEFT_")}
        env |= {"PATH": f"{self.tmp}/bin:{env['PATH']}", "WEFT_E2E": str(self.tmp / "e2e"), "WEFT_E2E_SRV_A": "0"}
        env |= {} if delay is None else {"WEFT_E2E_DATABASE_DELAY_MS": delay}
        script = self.tmp / "weft/tools/e2e/up.sh"
        up = subprocess.run(["bash", script], env=env, capture_output=True, text=True, timeout=60)
        # What it starts last is in the background, and may write itself down only after up.sh has ended.
        end = time.monotonic() + (30 if up.returncode == 0 else 0)
        while time.monotonic() < end and "target/debug/weft-control-plane" not in self.ran.read_text():
            time.sleep(0.02)
        return up, self.ran.read_text() if self.ran.exists() else ""

    def test_a_delay_that_is_none_is_refused_before_anything_starts(self):
        for delay in BAD:
            with self.subTest(delay=delay):
                up, ran = self.up(delay)
                self.assertEqual((up.returncode, ran, (self.tmp / "e2e").exists()), (2, "", False))
                self.assertIn(f"a whole number of milliseconds from 0 to 9999, not `{delay}`", up.stderr)

    def test_only_a_delay_puts_the_relay_before_the_database(self):
        for delay in [None, "", "0", "070"]:
            with self.subTest(delay=delay):
                self.ran.unlink(missing_ok=True)
                up, ran = self.up(delay)
                self.assertEqual(up.returncode, 0, up.stderr)
                [program] = [line for line in ran.splitlines() if "weft-control-plane" in line]
                if delay == "070":
                    self.assertIn("tools/e2e/far-database.mjs 55433 55432 070 ", ran)
                    self.assertIn("url=postgres://weft@127.0.0.1:55433/postgres", program)
                else:
                    self.assertNotIn("far-database.mjs 55433", ran)
                    self.assertIn("url=postgres://weft@127.0.0.1:55432/postgres", program)


if __name__ == "__main__":
    unittest.main()
