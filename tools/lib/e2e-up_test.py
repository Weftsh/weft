#!/usr/bin/env python3
"""tools/e2e/up.sh brings the stack up whole, or starts nothing and says what is in its way. Run by `cargo xtask check` and
by hand, in a tree, a folder and on ports of its own, where every program up.sh would start only writes down that it was
asked to: a stack that is up beside it is neither seen nor touched."""

import itertools
import os
import random
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
UP = (ROOT / "tools/e2e/up.sh").read_text()
PORT = r"\b(\d{4,5})/(?:tcp|udp)\b"
# Everything up.sh can be asked to start beside what it always does.
ALL = {"WEFT_E2E_STRIPE": "1", "WEFT_E2E_WEB_RISK": "1", "WEFT_E2E_ACME": "1", "WEFT_E2E_DATABASE_DELAY_MS": "1"}


# None that an app of a stack or a test's own listener is given, or a machine gives to what connects outwards: one that is
# free when it is picked is then still free when up.sh looks. Each block of a hundred begins with its mark, and the others
# are ports.
BLOCKS = range(15000, 20000, 100)
MARKS = []


def numbers(first):
    """Every port of BLOCKS once, from the block `first` on. A block's mark is bound before its ports are given, and stays so
    until this copy of the test ends, however it ends; a block whose mark another copy has is passed over."""
    at = BLOCKS.index(first)
    for block in itertools.chain(BLOCKS[at:], BLOCKS[:at]):
        mark = socket.socket()
        try:
            mark.bind(("127.0.0.1", block))
        except OSError:
            mark.close()
            continue
        MARKS.append(mark)
        yield from range(block + 1, block + BLOCKS.step)


NUMBERS = numbers(random.choice(BLOCKS))


def free():
    """A port for up.sh to look at and take, given once, and to no other copy of this test while this one runs
    (specs/tla/TestPorts.tla). A program that another thread starts would keep the port bound for a moment more."""
    if threading.active_count() > 1:
        raise AssertionError("a port is picked before the tests run side by side, as they start programs")
    for port in NUMBERS:
        try:
            for kind in (socket.SOCK_STREAM, socket.SOCK_DGRAM):
                with socket.socket(type=kind) as one:
                    one.bind(("127.0.0.1", port))
        except OSError:
            continue
        return port
    raise AssertionError(f"no port of {BLOCKS} is left")


# A copy of this test as far as its ports go: it picks some, says which, and runs until it is told to end. It may have fewer
# files open than it picks ports: a Mac allows 256, and one socket kept for each port came near that.
COPY = """
import importlib.util, resource, sys
spec = importlib.util.spec_from_file_location("copy", sys.argv[1])
copy = importlib.util.module_from_spec(spec)
spec.loader.exec_module(copy)
copy.NUMBERS = copy.numbers(int(sys.argv[2]))
resource.setrlimit(resource.RLIMIT_NOFILE, (24, resource.getrlimit(resource.RLIMIT_NOFILE)[1]))
print(*(copy.free() for _ in range(30)), flush=True)
sys.stdin.read()
"""


class Up(unittest.TestCase):
    def __init__(self, *args):
        """Every test is made before the first one runs."""
        super().__init__(*args)
        # Postgres's port is there also for an up.sh that never looks at it: a test then shows what that one does wrong.
        self.ports = {port: str(free()) for port in set(re.findall(PORT, UP)) | {"13432"}}

    def setUp(self):
        self.tmp = Path(os.path.realpath(tempfile.mkdtemp(prefix="up-test-")))
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        self.tree, self.e2e, self.pg, self.ran = (self.tmp / name for name in ("weft", "e2e", "pg", "ran"))
        for folder in ("tools/lib", "tools/e2e"):
            shutil.copytree(ROOT / folder, self.tree / folder)
        # A file of this test's own in the device's place: this machine's stays as it is. Most tests have none.
        self.tun, shared = self.tmp / "tun", self.tree / "tools/lib/e2e-server.sh"
        shared.write_text(shared.read_text().replace("/dev/net/tun", str(self.tun)))
        up, places = re.subn(r"(?m)^PG=.*$", f"PG={self.pg}", UP)
        self.assertEqual(places, 1)
        self.script = self.tree / "tools/e2e/up.sh"
        self.text = re.sub(r"\b\d{4,5}\b", lambda port: self.ports.get(port[0], port[0]), up)
        self.assertEqual(self.text.count("SECONDS + 5"), 2)
        # Making them takes a second, and is what one test is about.
        (self.e2e / "git").mkdir(parents=True)
        (self.tmp / "bin").mkdir()
        for name in ("pkill", "openssl", "nohup", "curl", "chown", "runuser"):
            # Postgres runs when $PG has data: up.sh asks for nothing else of it that would fail.
            asked = f'case "$*" in *" status") exec test -d "{self.pg}/data" ;; esac\n' if name == "runuser" else ""
            self.program(self.tmp / "bin" / name, f'{asked}echo "{name} $*" >>"{self.ran}"\necho listening\n')

    def program(self, path, body):
        path.write_text(f"#!/bin/sh\n{body}")
        path.chmod(0o755)

    def up(self, code=0, **more):
        self.ran.write_text("")
        # A port that stays held is looked at for a second: only one that is let go of is worth the five.
        self.script.write_text(self.text.replace("SECONDS + 5", "SECONDS + 1") if code else self.text)
        env = {name: value for name, value in os.environ.items() if not name.startswith("WEFT_")}
        env |= {"PATH": f"{self.tmp}/bin:{env['PATH']}", "WEFT_E2E": str(self.e2e), "WEFT_E2E_SRV_A": "0", **more}
        up = subprocess.run(["bash", self.script], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=60)
        self.assertEqual(up.returncode, code, up.stdout)
        # What it starts last is in the background, and may write itself down only after up.sh has ended.
        end = time.monotonic() + (60 if code == 0 else 0)
        while time.monotonic() < end and "weft-control-plane" not in self.ran.read_text():
            time.sleep(0.02)
        if code == 0:
            self.assertIn("weft-control-plane", self.ran.read_text(), "up.sh ended well, and its control plane never began")
        return up.stdout

    def nothing_began(self):
        self.assertNotRegex(self.ran.read_text(), "nohup|initdb|start")

    def test_a_port_another_checkouts_stack_holds_is_named_and_nothing_starts(self):
        other = self.tmp / "other/tools/e2e"
        other.mkdir(parents=True)
        shutil.copy(ROOT / "tools/e2e/vercel.mjs", other)
        self.program(other / "down.sh", "")
        port, dns = self.ports["4703"], self.ports["5354"]
        holder = subprocess.Popen(["node", other / "vercel.mjs", port], stdout=subprocess.PIPE)
        self.addCleanup(lambda: (holder.kill(), holder.communicate()))
        holder.stdout.readline()
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as udp:
            udp.bind(("127.0.0.1", int(dns)))
            said = self.up(code=1)
        self.nothing_began()
        self.assertFalse((self.e2e / "token").exists() or self.pg.exists())
        self.assertIsNone(holder.poll())
        self.assertEqual(set(re.findall(PORT, said)), {port, dns}, said)
        if sys.platform == "linux" and shutil.which("fuser"):
            self.assertRegex(said, rf"{port}/tcp: {other}/vercel\.mjs \(pid {holder.pid}\).*{other}/down\.sh")
            self.assertRegex(said, rf"{dns}/udp: \S*python\S* \(pid {os.getpid()}\)")

    def test_a_port_is_refused_where_nothing_can_say_who_holds_it(self):
        self.program(self.tmp / "bin/fuser", "exit 127\n")
        with socket.socket() as holder:
            holder.bind(("127.0.0.1", int(self.ports["4700"])))
            holder.listen()
            self.assertIn(f"{self.ports['4700']}/tcp", self.up(code=1))
        self.nothing_began()

    def test_a_port_let_go_of_within_a_few_seconds_is_waited_for(self):
        code = "import socket, sys, time; s = socket.create_server(('127.0.0.1', int(sys.argv[1]))); print(flush=True); time.sleep(1)"
        with subprocess.Popen([sys.executable, "-c", code, self.ports["4700"]], stdout=subprocess.PIPE) as holder:
            holder.stdout.readline()
            self.up()

    def of_this_tree(self, on_stop):
        """This tree's control plane, which holds its port and does `on_stop` when it is asked to end. The real pkill asks it,
        and is given no other pattern than this tree's programs: one of up.sh's would end a stand-in of a stack beside this."""
        self.program(self.tmp / "bin/pkill", f"""echo "pkill $*" >>"{self.ran}"
case " $*" in *" -f ^{self.tree}/target/"*) exec {shutil.which("pkill")} "$@" ;; esac
""")
        code = f"""process.on("SIGTERM", () => {{ {on_stop} }});
require("net").createServer().listen(Number(process.argv[1]), "127.0.0.1", () => console.log("listening"))"""
        program = [self.tree / "target/debug/weft-control-plane", "-e", code, self.ports["4700"]]
        holder = subprocess.Popen(program, executable=shutil.which("node"), stdout=subprocess.PIPE)
        self.addCleanup(lambda: (holder.kill(), holder.communicate()))
        holder.stdout.readline()
        return holder

    def test_a_program_of_this_tree_that_takes_its_time_to_end_is_waited_for(self):
        """A busy control plane, asked to stop, was gone after nine seconds (issue 1588)."""
        ended = f'require("fs").appendFileSync("{self.ran}", "it ended\\n"); process.exit(0)'
        holder = self.of_this_tree(f"setTimeout(() => {{ {ended} }}, 7000)")
        self.up()
        self.assertEqual(holder.wait(timeout=60), 0)
        # It ends by itself, waited for or not: what tells is that nothing began before.
        self.assertRegex(self.ran.read_text(), r"\A(?:(?!nohup ).*\n)*it ended\n(?:.*\n)*nohup ")

    def late_look(self, number):
        """The look at the ports of that number makes the file `end`, and answers what it saw longer after than the whole
        wait is, which is a second here."""
        self.text = self.text.replace("SECONDS + 5", "SECONDS + 1")
        node = shutil.which("node")
        self.program(self.tmp / "bin/node", f"""cd "{self.tmp}" && echo >>looks
[ $(wc -l <looks) = {number} ] || exec {node} "$@"
{node} "$@" >saw || exit 1
touch end
sleep 2.5
cat saw
""")

    def test_a_program_of_this_tree_that_ends_during_a_late_look_is_not_taken_for_anothers(self):
        """A loaded Mac took seconds for one look (issue 1640, specs/tla/StackPorts.tla)."""
        self.late_look(2)
        ends = f'setInterval(() => require("fs").existsSync("{self.tmp}/end") && process.exit(0), 20)'
        holder = self.of_this_tree(ends)
        self.up()
        self.assertEqual(holder.wait(timeout=60), 0)
        self.assertEqual((self.tmp / "saw").read_text(), f"{self.ports['4700']}/tcp\n")

    def test_a_port_let_go_of_during_a_late_look_is_looked_at_again(self):
        """A stand-in's too, which up.sh does not ask about."""
        self.late_look(1)
        code = """import os, socket, sys, time
s = socket.create_server(("127.0.0.1", int(sys.argv[1])))
print(flush=True)
while not os.path.exists(sys.argv[2]): time.sleep(0.02)"""
        program = [sys.executable, "-c", code, self.ports["4701"], self.tmp / "end"]
        with subprocess.Popen(program, stdout=subprocess.PIPE) as holder:
            self.addCleanup(holder.kill)
            holder.stdout.readline()
            self.up()
        self.assertEqual((self.tmp / "saw").read_text(), f"{self.ports['4701']}/tcp\n")

    def test_a_program_of_this_tree_that_does_not_end_is_named_and_left_running(self):
        self.assertEqual(self.text.count("SECONDS + 30"), 1)
        self.text = self.text.replace("SECONDS + 30", "SECONDS + 2")
        holder = self.of_this_tree('console.log("asked")')
        said = self.up(code=1)
        self.nothing_began()
        self.assertEqual(holder.stdout.readline(), b"asked\n")
        self.assertIsNone(holder.poll())
        self.assertEqual(set(re.findall(PORT, said)), {self.ports["4700"]}, said)
        if sys.platform == "linux" and shutil.which("fuser"):
            self.assertIn(f": {self.tree}/target/debug/weft-control-plane (pid {holder.pid})", said)

    def test_every_port_it_starts_something_on_is_looked_at(self):
        """A stand-in added to up.sh and not to its ports would find its port taken, and go without a word."""
        started = set(re.findall(r"\.mjs (\d{4,5})\b(?: (\d{4,5})\b)?", UP))
        looked = {port for pair in started for port in pair if port}
        looked |= set(re.findall(r"(?:WEFT_LISTEN|WEFT_DNS_LISTEN)=127\.0\.0\.1:(\d+)", UP))
        self.assertGreater(len(looked), 9)
        self.assertLessEqual(looked, set(self.ports))
        asked_for = {self.ports[port] for port in ("4706", "4707", "14000", "13433")}
        # Postgres's own is not asked for: nothing moves to it here.
        holders = [socket.create_server(("127.0.0.1", int(port))) for port in asked_for | {self.ports["13432"]}]
        said = self.up(code=1, **ALL)
        self.up()
        for holder in holders:
            holder.close()
        self.assertEqual(set(re.findall(PORT, said)), asked_for, said)

    def test_its_own_ports_are_none_that_an_app_or_another_test_is_given(self):
        taken = (ROOT / "crates/testkit/src/local_ports.rs").read_text()
        first = re.search(r"const RANGE: \(u16, u16\) = \(([\d_]+),", taken)
        self.assertLessEqual(BLOCKS.stop, int(first[1]))
        self.assertLessEqual({int(port) for port in self.ports.values()}, set(range(BLOCKS.start, BLOCKS.stop)) - set(BLOCKS))

    def test_no_port_is_picked_while_another_test_may_be_starting_a_program(self):
        """That program has the socket the port is looked at with until it runs: up.sh, or a test, then found it taken."""
        with ThreadPoolExecutor(1) as other, self.assertRaisesRegex(AssertionError, "before the tests run side by side"):
            other.submit(free).result()

    def test_copies_that_begin_at_the_same_number_never_have_a_port_in_common(self):
        """`cargo xtask check` and two tests of xtask each run this file, and may at the same time."""
        command, pipe = [sys.executable, "-Bc", COPY, __file__, str(random.choice(BLOCKS))], subprocess.PIPE
        copies = [subprocess.Popen(command, stdin=pipe, stdout=pipe, text=True) for _ in range(3)]
        for copy in copies:
            self.addCleanup(copy.communicate)
        picked = [port for copy in copies for port in copy.stdout.readline().split()]
        self.assertEqual(len(picked), 90)
        self.assertEqual(len(set(picked)), 90, sorted(picked))

    def test_the_repositories_are_made_when_missing_and_left_when_there(self):
        (self.e2e / "git").rmdir()
        self.up()
        shop = self.e2e / "git/acme/shop.git"
        self.assertTrue(shop.is_dir())
        (shop / "pushed").touch()
        self.up()
        self.assertTrue((shop / "pushed").exists())

    def test_the_clouds_file_lasts_as_long_as_the_database(self):
        self.up()
        self.assertIn(f"tools/e2e/cloud.mjs {self.ports['4702']} {self.e2e}/cloud.json\n", self.ran.read_text())
        (self.e2e / "cloud.json").touch()
        (self.pg / "data").mkdir()
        self.up()
        self.assertTrue((self.e2e / "cloud.json").exists())
        shutil.rmtree(self.pg)
        self.up()
        self.assertFalse((self.e2e / "cloud.json").exists())

    def test_a_database_without_its_key_is_refused(self):
        (self.pg / "data").mkdir(parents=True)
        said = self.up(code=1)
        self.nothing_began()
        self.assertNotIn("pkill", self.ran.read_text())
        self.assertFalse((self.e2e / "secret-key").exists())
        self.assertIn(f"{self.tree}/tools/factory/stack.sh up", said)
        self.assertRegex(said, rf"pg_ctl -D {self.pg}/data .*stop")

    def test_a_postgres_that_does_not_start_is_said_and_nothing_else_starts(self):
        said_by_postgres = 'could not bind IPv4 address "127.0.0.1": Address already in use'
        self.program(self.tmp / "bin/runuser", f"""case "$*" in
  *" status") exit 3 ;;
  *" start") echo '{said_by_postgres}' >{self.pg}/log; echo "pg_ctl: could not start server" >&2; exit 1 ;;
esac
""")
        said = self.up(code=1, **ALL)
        self.assertNotIn("nohup", self.ran.read_text())
        self.assertIn(said_by_postgres, said)
        self.assertRegex(said.splitlines()[-1], "^Not started: .*Postgres.* Next: ")

    def postgres_on(self, port, stop="rm", start="true"):
        """A Postgres that runs on `port` with something in it, ends by `stop <its postmaster.pid>` and begins by `start`."""
        (self.e2e / "secret-key").write_text("made before")
        (self.pg / "data").mkdir(parents=True, exist_ok=True)
        (self.pg / "data/kept").touch()
        pid = self.pg / "data/postmaster.pid"
        pid.write_text(f"1\n{self.pg}/data\n1\n{port}\n{self.pg}\n127.0.0.1\n")
        self.program(self.tmp / "bin/runuser", f"""case "$*" in *" status") exec test -e {pid} ;; esac
echo "runuser $*" >>{self.ran}
case "$*" in *" stop") {stop} {pid} ;; *" start") {start} ;; esac
""")

    def asked_of_postgres(self):
        """And what was in it is still there."""
        self.assertTrue((self.pg / "data/kept").exists())
        return re.findall(r"initdb|(?:stop|start)$", self.ran.read_text(), re.M)

    def test_a_postgres_that_an_older_tree_started_moves_to_this_ones_port_with_its_data(self):
        """Else `stack.sh up --keep-data` on what another commit left asks a port where nobody listens."""
        self.postgres_on("55432")
        self.up()
        self.assertEqual(self.asked_of_postgres(), ["stop", "start"])

    def test_a_postgres_on_this_ones_port_is_left_running(self):
        port = self.ports["13432"]
        self.postgres_on(port)
        with socket.create_server(("127.0.0.1", int(port))):
            self.up()
        self.assertEqual(self.asked_of_postgres(), [])

    def test_a_postgres_is_not_stopped_while_the_port_it_moves_to_is_held(self):
        """The next run would find none running, and begin with an empty database."""
        port = self.ports["13432"]
        self.postgres_on("55432")
        with socket.create_server(("127.0.0.1", int(port))):
            said = self.up(code=1)
        self.assertEqual(self.asked_of_postgres(), [])
        self.nothing_began()
        self.assertRegex(said, rf"(?m)^Not started: .*\n  {port}/tcp: .* Next: ")
        self.up()
        self.assertEqual(self.asked_of_postgres(), ["stop", "start"])

    def test_a_postgres_that_does_not_stop_is_said_and_nothing_else_starts(self):
        self.postgres_on("55432", stop="echo 'pg_ctl: server does not shut down' >&2; false")
        said = self.up(code=1)
        self.assertEqual(self.asked_of_postgres(), ["stop"])
        self.nothing_began()
        self.assertIn("pg_ctl: server does not shut down", said)
        self.assertRegex(said.splitlines()[-1], rf"^Not started: .*Postgres.* Next: .*{self.tree}/tools/factory/stack\.sh up --keep-data")

    def test_a_postgres_that_stopped_to_move_and_does_not_start_is_said_with_what_keeps_its_data(self):
        """up.sh run again would find none running, and begin with an empty database."""
        self.postgres_on("55432", start=f"echo 'Address already in use' >{self.pg}/log; false")
        said = self.up(code=1)
        self.assertEqual(self.asked_of_postgres(), ["stop", "start"])
        self.assertNotIn("nohup", self.ran.read_text())
        self.assertIn("Address already in use", said)
        last = said.splitlines()[-1]
        self.assertRegex(last, rf"^Not started: .*Postgres.* Next: .*{self.tree}/tools/factory/stack\.sh up --keep-data")
        self.assertNotIn("run this again", last)

    def test_it_opens_the_device_apps_networks_are_made_with_to_every_user_and_says_so_once(self):
        """pasta gives root up before it opens it: apps ran as plain processes where root alone may (issue 2246)."""
        self.assertNotIn(str(self.tun), self.up(WEFT_E2E_SRV_A="1"), "one that is not there is no fault")
        self.tun.touch(0o600)
        self.tun.chmod(0o600)
        self.assertNotIn(str(self.tun), self.up(), "without an agent nothing needs it")
        self.assertEqual(self.tun.stat().st_mode & 0o777, 0o600)
        self.assertEqual(len(re.findall(f"(?m)^{self.tun} is now open to every user", self.up(WEFT_E2E_SRV_A="1"))), 1)
        self.assertEqual(self.tun.stat().st_mode & 0o777, 0o666)
        self.assertNotIn(str(self.tun), self.up(WEFT_E2E_SRV_A="1"), "it is open already")

    def test_a_device_it_may_not_open_is_said_with_the_reason_and_the_stack_starts(self):
        self.tun.touch(0o600)
        self.tun.chmod(0o600)
        self.program(self.tmp / "bin/chmod", f"""case "$*" in *{self.tun}) echo "chmod: Operation not permitted" >&2; exit 1 ;; esac
exec {shutil.which("chmod")} "$@"
""")
        said = self.up(WEFT_E2E_SRV_A="1")
        self.assertEqual(re.findall(f"(?m)^{self.tun} .*Operation not permitted.*$", said), re.findall(f"(?m)^.*{self.tun}.*$", said))
        self.assertIn("Operation not permitted", said)
        self.assertRegex(said, "(?m)^up: .*agent srv_a")

    def test_it_ends_with_how_to_sign_in_get_a_second_team_and_ask_the_database(self):
        for server in ("0", "1"):
            with self.subTest(server=server):
                said = self.up(WEFT_E2E_SRV_A=server)
                self.assertRegex(said, r"(?m)^up: ")
                self.assertIn("WEFT_OPEN_SIGN_UP=1", said)
                self.assertIn(f"node {self.tree}/tools/e2e/login.mjs <login>", said)
                last = said.splitlines()[-1]
                self.assertIn(f"source {self.tree}/tools/e2e/env.sh", last)
                self.assertIn("$W members add octocat", last)
                self.assertIn(f"psql postgres://weft@127.0.0.1:{self.ports['13432']}/postgres", last)


class SideBySide(unittest.TestSuite):
    """Every test at the same time: each has a tree and ports of its own, and mostly waits."""

    def run(self, result, debug=False):
        with ThreadPoolExecutor(8) as pool:
            list(pool.map(lambda test: test.run(result), self))
        return result


def load_tests(_loader, tests, _pattern):
    return SideBySide(itertools.chain.from_iterable(tests))


if __name__ == "__main__":
    unittest.main()
