#!/usr/bin/env python3
"""No script under tools/ listens on, or connects to, a port that the kernel gives to outgoing connections: the stack's
Postgres did, on 55432, and could now and then not start for a minute or longer. Run by `cargo xtask check` and by hand."""

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
# Linux's own `net.ipv4.ip_local_port_range`.
OUTGOING = range(32768, 61000)
# A bare number of five digits. One with a `_` in it (60_000) is no port, nor is a part of a longer word or a fraction.
# The one letter it may follow is the flag `-p`.
NUMBER = re.compile(r"(?:(?<![\w.])|(?<=-p))\d{5}(?!\w|\.\d)")
COMMENT = {"#": re.compile(r"(?:^|\s)#.*"), "//": re.compile(r"(?:^|\s)//.*|^\s*/?\*.*")}
TEST = re.compile(r"_test\.(?:sh|py)$|\.test\.[cm]?js$")
# Numbers of that range that are no port, by the script that has them: lines that an app or a build prints.
NO_PORT = {"tools/walk/areas/held.mjs": {"40000", "39999"}, "tools/walk/areas/laptop.mjs": {"40000"}}


def refused(name, text):
    """What is wrong with the script `name`: every number of OUTGOING outside its comments is taken for a port, however it is
    written there (`PGPORT=`, `-p`, `listen(`, `127.0.0.1:`, a stand-in's argument, a list)."""
    comment = COMMENT["//" if name.endswith("js") else "#"]
    return [
        f"{name}:{at}: {number} is a port that the kernel may give to any outgoing connection (32768 to 60999), and nothing "
        "can listen on it while one has it, nor for 60 s after. Take one below 15000 that no other script has. If it is no "
        "port, write it as 40_000, or name it in NO_PORT of tools/lib/ports_test.py"
        for at, line in enumerate(text.splitlines(), 1)
        for number in NUMBER.findall(comment.sub("", line))
        if int(number) in OUTGOING and number not in NO_PORT.get(name, ())
    ]


def scripts():
    """Every script under tools/ but the tests: what ends in .sh, .py or .mjs, or has no ending and says what runs it."""
    for path in sorted((ROOT / "tools").rglob("*")):
        name = path.relative_to(ROOT).as_posix()
        if not path.is_file() or "node_modules" in path.parts or TEST.search(name):
            continue
        if path.suffix in (".sh", ".py", ".js", ".mjs", ".cjs") or not path.suffix and path.read_bytes()[:2] == b"#!":
            yield name, path.read_text()


class Ports(unittest.TestCase):
    def test_no_script_has_a_port_the_kernel_gives_away(self):
        read = dict(scripts())
        self.assertLessEqual({"tools/e2e/up.sh", "tools/e2e/systemctl", "tools/walk/machine.mjs", *NO_PORT}, set(read))
        found = [problem for name, text in read.items() for problem in refused(name, text)]
        self.assertEqual(found, [], "\n" + "\n".join(found))

    def test_each_way_a_script_named_such_a_port_is_refused(self):
        """The lines as they stood before issue 1381, and one that could have."""
        for name, line in (
            ("a.sh", "CP=4785 ROUTERS=8400 PGPORT=55485"),
            ("a.sh", "DB_PORT=55432 TRIES=50"),
            ("a.sh", "psql -p55432"),
            ("a.sh", '[ "$DELAY" -gt 0 ] && PORTS+=" 55433/tcp"'),
            ("a.sh", '  pg_ctl -D $PG/data -o "-p 55432 -k $PG -c listen_addresses=127.0.0.1" -l $PG/log -w -s start'),
            ("a.sh", '  nohup node $ROOT/tools/e2e/far-database.mjs 55433 5432 "$DELAY" > far-database.log 2>&1 &'),
            ("a.sh", 'FAR=", $DELAY ms a trip away through :55433"'),
            ("a.mjs", '  await new Promise((yes) => listener.listen(50123, "127.0.0.1", yes));'),
            ("a.mjs", r"    await page.waitForURL(/^http:\/\/127\.0\.0\.1:50123\/callback/);"),
            ("a.mjs", "    this.relays = await Promise.all([4701, 55432, ...(proxy ? [Number(proxy)] : [])].map((port) =>"),
            ("a.mjs", "  const at = (which) => `postgres://weft@127.0.0.1:55432/${which}`;"),
            ("a.py", "server.bind(('127.0.0.1', 32768))"),
            ("a.py", "server.bind(('127.0.0.1', 60999))"),
        ):
            with self.subTest(line):
                [problem] = refused(name, f"\n{line}\n")
                self.assertRegex(problem, rf"^{re.escape(name)}:2: .*any outgoing connection.*below 15000")

    def test_what_is_no_such_port_is_let_be(self):
        for name, line in (
            ("a.sh", "PGPORT=13432 AT=32767 END=61000 # was 55432"),
            ("a.sh", "# Postgres listened on :55432"),
            ("a.mjs", "  }, { timeout: 60_000 }); // not :55432"),
            ("a.mjs", " * It listened on :55432"),
            ("a.py", "part, mark = 0.45000, 'a45000'"),
            ("tools/walk/areas/held.mjs", 'for (let i = 0; i < 40000; i++) ran.out.includes("chatter 39999 ");'),
        ):
            with self.subTest(line):
                self.assertEqual(refused(name, line), [])


if __name__ == "__main__":
    unittest.main()
