#!/usr/bin/env python3
"""tools/e2e/far-database.mjs, which puts the test stack's database a trip away, and tools/e2e/up.sh, which starts it
when WEFT_E2E_DATABASE_DELAY_MS asks for one. Run by `cargo xtask check` and by hand; it touches no stack that is up."""

import hashlib
import os
import queue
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
# The trip where a test asks for less than two of them: the second is how late the machine may be, both ways together. A
# busy Mac was later than 150 ms (issue 1766).
FAR = 500
ROWS = 10
BAD = ["abc", "-1", "1.5", "70ms", "10000", " 70"]


def database(server, pause):
    """Answers each line with ten rows, each a packet of its own that says when the question reached it and when the row was
    sent, by the clock the test reads too, and `big` with more than one read holds. It reads apart from answering, so a
    question it is not ready for has still arrived. As slow as on a busy machine, so that every run shows that its own time
    is not taken for distance (issue 736)."""

    def read(sock, asked):
        with sock.makefile("rb") as lines:
            for line in lines:
                asked.put((line, time.monotonic()))
        asked.put(None)

    def serve(sock):
        asked = queue.SimpleQueue()
        with sock:
            sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            threading.Thread(target=read, args=(sock, asked), daemon=True).start()
            for line, came in iter(asked.get, None):
                if line == b"big\n":
                    sock.sendall(BIG)
                    continue
                for _ in range(ROWS):
                    time.sleep(pause)
                    sock.sendall(f"row {came!r} {time.monotonic()!r}\n".encode())

    while True:
        try:
            sock, _ = server.accept()
        except OSError:
            return
        threading.Thread(target=serve, args=(sock,), daemon=True).start()


BIG = b"".join(hashlib.sha256(str(n).encode()).digest() for n in range(60_000))


# What makes the relay let each question wait for a trip of its own, however soon after the last one it was asked.
SHARES = 'near.on("data", (said) => send(() => far.write(said)));'
SHARES_NOT = """let free = 0;
  near.on("data", (said) => {
    if (!String(said).startsWith("ask")) return send(() => far.write(said));
    for (const question of String(said).match(/ask\\n/g)) {
      const at = Math.max(performance.now(), free);
      free = at + 2 * ms;
      setTimeout(() => send(() => far.write(question)), at - performance.now());
    }
  });"""

# What makes the relay's timers as late as those of a busy machine, on every run and every machine.
TIMER = "setTimeout(arrive, ms)"
TIMER_LATE = "setTimeout(arrive, ms + 200)"


class FarDatabase(unittest.TestCase):
    def connect(self, script=RELAY, pause=0.005, delay=DELAY):
        self.delay = delay
        server = socket.create_server(("127.0.0.1", 0))
        self.addCleanup(server.close)
        threading.Thread(target=database, args=(server, pause), daemon=True).start()
        relay = subprocess.Popen(
            ["node", script, "0", str(server.getsockname()[1]), str(delay)], stdout=subprocess.PIPE, text=True
        )
        self.addCleanup(lambda: (relay.kill(), relay.wait(), relay.stdout.close()))
        said = relay.stdout.readline()
        self.assertRegex(said, "^listening on :[1-9][0-9]*, ")
        port = int(said.split(":")[1].split(",")[0])
        self.sock = socket.create_connection(("127.0.0.1", port), timeout=60)
        self.addCleanup(self.sock.close)
        self.answer = self.sock.makefile("rb")
        self.addCleanup(self.answer.close)
        self.ask()  # The connection's own trip is over once this is answered.

    def changed(self, old, new):
        """A copy of the relay that says `new` where it says `old`."""
        tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, tmp, ignore_errors=True)
        self.assertEqual(RELAY.read_text().count(old), 1)
        (tmp / RELAY.name).write_text(RELAY.read_text().replace(old, new))
        return tmp / RELAY.name

    def ask(self, times=1):
        """The milliseconds of a trip: the longest a question was on its way there, and the longest a row was on its way
        back. What the database does in between is in neither."""
        there, back = [], []
        asked = time.monotonic()
        self.sock.sendall(b"ask\n" * times)
        for _ in range(ROWS * times):
            row = self.answer.readline()
            here = time.monotonic()
            self.assertRegex(row, rb"^row [0-9.]+ [0-9.]+\n$")
            came, sent = map(float, row.split()[1:])
            there.append(came - asked)
            back.append(here - sent)
        return (max(there) + max(back)) * 1000

    def least(self, times=1):
        """The least of three, or the first under two trips."""
        took = self.ask(times)
        for _ in range(2):
            if took >= 2 * self.delay:
                took = min(took, self.ask(times))
        return took

    def takes_one_trip(self, times=1):
        took = self.least(times)
        self.assertGreaterEqual(took, self.delay)
        self.assertLess(took, 2 * self.delay)

    def test_an_answer_of_ten_packets_waits_for_one_trip(self):
        self.connect(delay=FAR)
        self.takes_one_trip()

    def test_what_is_sent_without_waiting_shares_a_trip_and_what_waits_does_not(self):
        self.connect(delay=FAR)
        self.takes_one_trip(times=3)
        self.assertGreaterEqual(self.ask() + self.ask() + self.ask(), 3 * FAR)

    def test_both_take_one_trip_on_a_machine_whose_timers_are_late(self):
        # Twice as far: 400 ms of the room is taken on purpose, and the machine may still be as late as elsewhere.
        self.connect(self.changed(TIMER, TIMER_LATE), delay=2 * FAR)
        for times in [1, 3]:
            with self.subTest(times=times):
                self.takes_one_trip(times)

    def test_a_relay_that_makes_each_question_wait_is_seen_however_slow_the_database_is(self):
        self.connect(self.changed(SHARES, SHARES_NOT), pause=0.01)
        self.assertGreaterEqual(self.ask(times=3), 2 * DELAY)

    def test_every_byte_comes_through_in_order_and_so_does_the_end(self):
        self.connect()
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
        # Which ports are free is e2e-up_test.py's: a stack that is up beside this holds them all.
        (self.tmp / "bin/node").write_text("#!/bin/sh\n")
        (self.tmp / "bin/node").chmod(0o755)

    def up(self, delay):
        env = {name: value for name, value in os.environ.items() if not name.startswith("WEFT_")}
        env |= {"PATH": f"{self.tmp}/bin:{env['PATH']}", "WEFT_E2E": str(self.tmp / "e2e"), "WEFT_E2E_SRV_A": "0"}
        env |= {} if delay is None else {"WEFT_E2E_DATABASE_DELAY_MS": delay}
        script = self.tmp / "weft/tools/e2e/up.sh"
        up = subprocess.run(["bash", script], env=env, capture_output=True, text=True, timeout=60)
        # What it starts last is in the background, and may write itself down only after up.sh has ended.
        end = time.monotonic() + (60 if up.returncode == 0 else 0)
        while time.monotonic() < end and "target/debug/weft-control-plane" not in self.ran.read_text():
            time.sleep(0.02)
        if up.returncode == 0:
            began = "up.sh ended well, and its control plane never began"
            self.assertIn("target/debug/weft-control-plane", self.ran.read_text(), began)
        return up, self.ran.read_text() if self.ran.exists() else ""

    def test_a_delay_that_is_none_is_refused_before_anything_starts(self):
        for delay in BAD:
            with self.subTest(delay=delay):
                up, ran = self.up(delay)
                self.assertEqual((up.returncode, ran, (self.tmp / "e2e").exists()), (2, "", False))
                self.assertIn(f"a whole number of milliseconds from 0 to 9999, not `{delay}`", up.stderr)

    def test_only_a_delay_puts_the_relay_before_the_database(self):
        # The stub says that Postgres runs: a stack that was up before has its key and its repositories.
        (self.tmp / "e2e/git").mkdir(parents=True)
        (self.tmp / "e2e/secret-key").write_text("made before")
        for delay in [None, "", "0", "070"]:
            with self.subTest(delay=delay):
                self.ran.unlink(missing_ok=True)
                up, ran = self.up(delay)
                self.assertEqual(up.returncode, 0, up.stderr)
                [program] = [line for line in ran.splitlines() if "weft-control-plane" in line]
                if delay == "070":
                    self.assertIn("tools/e2e/far-database.mjs 13433 13432 070 ", ran)
                    self.assertIn("url=postgres://weft@127.0.0.1:13433/postgres", program)
                else:
                    self.assertNotIn("far-database.mjs 13433", ran)
                    self.assertIn("url=postgres://weft@127.0.0.1:13432/postgres", program)


if __name__ == "__main__":
    unittest.main()
