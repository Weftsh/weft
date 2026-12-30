"""What stack.sh installs, starts, keeps, stops and answers. The tools it calls are stand-ins, and so are up.sh and
repos.sh; down.sh, the processes and the signals are real, in a checkout of their own. No network, no Postgres."""

import os
import re
import shutil
import signal
import subprocess
import tempfile
import time
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
APT = ["buildah", "passt", "iproute2", "nftables", "uidmap", "runc"]

# Each reads what it answers from the folder $FAKE: a file that is not there is nothing special.
BIN = {
    # Root, except to down.sh, which looks for the apps of whoever runs it.
    "id": """grep -qz 'down\\.sh' "/proc/$PPID/cmdline" && exec "$REAL_ID" "$@"; cat "$FAKE/uid" 2>/dev/null || echo 0""",
    "uname": """cat "$FAKE/system" 2>/dev/null || echo Linux""",
    "dpkg-query": """grep -qx "${@: -1}" "$FAKE/missing" 2>/dev/null || printf installed""",
    "apt-get": """echo "apt-get $*" >>"$FAKE/asked"; [ "$1" = update ] || rm -f "$FAKE/missing" """,
    # A program is a shell that waits until it is stopped, under the program's name.
    "cargo": """echo "cargo $*" >>"$FAKE/asked"; meet cargo pnpm
[ ! -e "$FAKE/cargo-fails" ] || { seq 100; echo 'error: could not compile `weft-domain`'; exit 101; }
bin=target/${WEFT_E2E_PROFILE:-debug}; mkdir -p "$bin"
for n in control-plane agent router; do cp --remove-destination "$REAL_BASH" "$bin/weft-$n"; done""",
    "pnpm": """echo "pnpm $*" >>"$FAKE/asked"; runs pnpm "$$"; meet pnpm cargo
[ ! -e "$FAKE/pnpm-hangs" ] || { echo 'the dashboard builds'; read -r _ <>"$FAKE/never"; }""",
    # Moto is found by its port alone: one that a real stack beside this test has is not this test's to stop.
    "pkill": """echo "pkill $*" >>"$FAKE/looked"; case "$*" in *moto_server*) exit 1 ;; esac; exec "$REAL_PKILL" "$@" """,
    "runuser": """echo "pg_ctl $*" >>"$FAKE/asked"
case "${@: -1}" in
  status) [ -e "$FAKE/pg-runs" ] ;;
  start) [ ! -e "$FAKE/pg-broken" ] || { echo 'could not start server'; exit 1; }; touch "$FAKE/pg-runs" ;;
  stop) rm -f "$FAKE/pg-runs" ;;
esac""",
    # `hangs`: something listens and never answers, so a call ends only by a limit of its own.
    "curl": """[ ! -e "$FAKE/silent" ] || exit 7
[ ! -e "$FAKE/hangs" ] || case "$*" in *--max-time*) exit 28 ;; *) runs curl "$$"; read -r _ <>"$FAKE/never" ;; esac
[ -e "$FAKE/stranger" ] || grep -qa . "/proc/$(cat "$FAKE/control-plane-pid" 2>/dev/null || echo none)/cmdline" 2>/dev/null || exit 7
case "$*" in *v1/servers*) echo "[{\\"id\\":\\"srv_a\\",\\"status\\":\\"online\\",\\"last_seen\\":$(cat "$FAKE/last-call" 2>/dev/null || { now=$(date +%s%N); echo "${now%??????}"; })}]" ;; esac""",
}
# Whole or not at all: a test goes on once the file is there, and a writer may be stopped halfway (issue 1506).
RUNS = """runs() { echo "$2" >"$FAKE/$1-pid.half"; mv "$FAKE/$1-pid.half" "$FAKE/$1-pid"; }
"""
MEET = f"""#!/usr/bin/env bash
{RUNS}""" + """meet() { # Fails unless the other one begins while this one runs, and gives it a minute (issue 2353).
  [ -e "$FAKE/meet" ] || return 0; touch "$FAKE/$1-began"
  for _ in $(seq 1200); do [ ! -e "$FAKE/$2-began" ] || return 0; sleep 0.05; done; echo "$2 never began"; exit 1; }
"""
# Longer than the minute of `meet`, so that a run in which the two never met ends by itself and says so.
MEETS_WITHIN = 180
# As the real one does it: a Postgres that does not run loses its data, and (with `hangs`) no agent is started before the
# control plane was waited for, on the real one's own line. The agent's memory is what the real one's own words make it.
UP = f"""#!/bin/bash
{RUNS}""" + """E=$WEFT_E2E; ROOT=$(cd "$(dirname "$0")/../.." && pwd); mkdir -p "$E"; cd "$E"
PG=@PG@
echo "up.sh of $ROOT" >>"$FAKE/asked"
[ ! -e "$FAKE/up-refuses" ] || { cat "$FAKE/up-refuses"; exit 1; }
[ ! -e "$FAKE/up-says" ] || cat "$FAKE/up-says"
[ -e "$FAKE/pg-runs" ] || { rm -rf "$PG"; mkdir -p "$PG/data"; echo 16 >"$PG/data/PG_VERSION"; touch "$FAKE/pg-runs"; }
for secret in token secret-key; do [ -f $secret ] || echo "$RANDOM$RANDOM" >$secret; done
(exec -a node "$REAL_BASH" "$ROOT/tools/e2e/github.mjs" "$FAKE/never") >github.log 2>&1 &
runs github "$!"
for n in control-plane agent router; do
  [ "${WEFT_E2E_SRV_A:-1}" != 0 ] || [ $n = control-plane ] || continue
  log=$n-a.log; [ $n != control-plane ] || log=cp.log
  { echo "$n began"; cat "$FAKE/$n-says" 2>/dev/null; } >$log
  [ ! -e "$FAKE/$n-ends" ] || continue
  WEFT_MEMORY_MB=@MEMORY@ nohup "$ROOT/target/${WEFT_E2E_PROFILE:-debug}/weft-$n" -c 'read -r _ <>"$0"' "$FAKE/never" >>$log 2>&1 &
  runs $n "$!"
  # Until then it is a copy of this shell, about to become the program.
  until grep -qa "^$ROOT/target" "/proc/$!/cmdline"; do sleep 0.02; done
  [ $n != control-plane ] || [ ! -e "$FAKE/hangs" ] || {
@WAIT@
  }
done
"""

# What bash 5.2 does now and then: every listed job has ended, and `wait -n` names none of them.
NAMES_NONE = """wait() {
  [ "$1" = -n ] || { builtin wait "$@"; return; }
  local one
  for one; do
    case $one in *[!0-9]*) continue ;; esac
    while kill -0 "$one" 2>/dev/null; do sleep 0.02; done
  done
  return 127
}
"""


def looked_at(line):
    """The processes whose folders a logged command names. Its other numbers, such as a port, may be some process's id too."""
    return set(re.findall(r"(?:/proc/| (?=\d+/))(\d+)\b", line))


class Stack(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(os.path.realpath(tempfile.mkdtemp(prefix="stack-test-")))
        self.addCleanup(self.clean)
        self.fake, self.e2e, self.pg = self.tmp / "fake", self.tmp / "e2e", self.tmp / "pg"
        self.fake.mkdir()
        os.mkfifo(self.fake / "never")
        (self.tmp / "bin").mkdir()
        for name, body in BIN.items():
            self.program(self.tmp / "bin" / name, MEET + body + "\n")
        for name in ("node", "openssl"):
            self.program(self.tmp / "bin" / name, "#!/bin/sh\n")
        self.pgbin = self.tmp / "postgres/bin"
        self.pgbin.mkdir(parents=True)
        for name in ("initdb", "pg_ctl"):
            self.program(self.pgbin / name, "#!/bin/sh\n")
        # Run from a copy outside the checkout, as agents run main's.
        self.script = self.tmp / "stack.sh"
        shutil.copyfile(HERE / "stack.sh", self.script)
        self.tree = self.checkout("weft")
        real = {f"REAL_{name.upper()}": shutil.which(name) for name in ("id", "bash", "pkill")}
        clean = {key: value for key, value in os.environ.items() if not key.startswith(("WEFT_", "GIT_"))}
        self.env = {**clean, **real, "PATH": f"{self.tmp}/bin:{os.environ['PATH']}", "FAKE": str(self.fake),
                    "WEFT_E2E": str(self.e2e), "WEFT_STACK_WAIT": "20", "TMPDIR": str(self.tmp),
                    "WEFT_POSTGRES_BIN": str(self.pgbin)}

    def clean(self):
        self.clean_processes()
        shutil.rmtree(self.tmp, ignore_errors=True)

    def processes(self):
        """What runs in this test's folder, or names it: each its folder in /proc and its command line."""
        for proc in sorted(Path("/proc").glob("[0-9]*"), key=lambda proc: int(proc.name)):
            try:
                line = (proc / "cmdline").read_bytes().replace(b"\0", b" ").decode(errors="replace").strip()
                if str(self.tmp) in f"{line} {os.readlink(proc / 'cwd')}":
                    yield proc, line
            except OSError:
                pass

    def clean_processes(self):
        for proc, _ in self.processes():
            try:
                os.kill(int(proc.name), signal.SIGKILL)
            except OSError:
                pass

    def program(self, path, text):
        path.write_text(text)
        path.chmod(0o755)

    def checkout(self, name):
        tree = self.tmp / name
        (tree / "tools/e2e").mkdir(parents=True)
        (tree / "tools/lib").mkdir()
        shutil.copy(ROOT / "tools/lib/e2e-stop.sh", tree / "tools/lib")
        down, places = re.subn(r"(?m)^PG=.*$", f"PG={self.pg}", (ROOT / "tools/e2e/down.sh").read_text())
        self.assertEqual(places, 1)
        self.program(tree / "tools/e2e/down.sh", down)
        waits = re.findall(r"(?m)^for i in .*:4700/healthz .*$", (ROOT / "tools/e2e/up.sh").read_text())
        self.assertEqual(len(waits), 1)
        memory = re.findall(r"\bWEFT_MEMORY_MB=(\S+)", (ROOT / "tools/e2e/up.sh").read_text())
        self.assertEqual(len(memory), 1)
        up = UP.replace("@PG@", str(self.pg)).replace("@WAIT@", waits[0]).replace("@MEMORY@", memory[0])
        self.program(tree / "tools/e2e/up.sh", up)
        self.program(tree / "tools/e2e/repos.sh", '#!/bin/bash\necho repos.sh >>"$FAKE/asked"; mkdir -p "$WEFT_E2E/git"\n')
        (tree / "Cargo.toml").write_text("[profile.release]\nstrip = true\n\n[profile.small]\ninherits = \"release\"\n")
        (tree / "tools/e2e/github.mjs").write_text('read -r _ <>"$1"\n')
        subprocess.run(["git", "init", "-q", str(tree)], check=True)
        return tree

    def run_it(self, *args, code=0, tree=None, within=60):
        ran = subprocess.Popen(["bash", self.script, *args], cwd=tree or self.tree, env=self.env, text=True,
                               stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        try:
            said, _ = ran.communicate(timeout=within)  # short: only where its caller says so
        except subprocess.TimeoutExpired:
            # Before it is killed: afterwards what it waited for may be gone.
            left = self.left()
            self.clean_processes()
            said, _ = ran.communicate()
            self.fail(f"stack.sh {' '.join(args)} did not end within {within} seconds. It had printed:\n{said}\n{left}")
        self.assertEqual(ran.returncode, code, said)
        return said, said.splitlines()[-1]

    def left(self):
        """What runs in this test's folder, and the ends of the logs there: where stack.sh stands."""
        told = ["Its processes: <pid> <parent> <state> <waits in> <command line>"]
        for proc, line in self.processes():
            try:
                state, parent = (proc / "stat").read_text().rsplit(")", 1)[1].split()[:2]
                told.append(f"{proc.name} {parent} {state} {(proc / 'wchan').read_text()} {line[:300]}")
            except OSError:
                pass
        for log in sorted([*self.tmp.glob("weft-stack-*/*"), *self.e2e.glob("*.log")]):
            told += [f"The end of {log}:", *log.read_text(errors="replace").splitlines()[-15:]]
        return "\n".join(told)

    def given(self, name, text=""):
        (self.fake / name).write_text(text)

    def asked(self):
        """What it asked of the stand-ins since the last look."""
        path = self.fake / "asked"
        said = path.read_text() if path.exists() else ""
        path.unlink(missing_ok=True)
        return said

    def pid(self, name):
        return int((self.fake / f"{name}-pid").read_text())

    def memory(self):
        """What the agent that runs was told its server has."""
        told = Path(f"/proc/{self.pid('agent')}/environ").read_text().split("\0")
        return next(one for one in told if one.startswith("WEFT_MEMORY_MB="))

    def alive(self, pid):
        try:
            return Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[0] != "Z"
        except OSError:
            return False

    def ends(self, name, pid=None):
        """Waits until that program is gone, and fails with its name when it stays."""
        pid = pid or self.pid(name)
        for _ in range(3000):
            if not self.alive(pid):
                return
            time.sleep(0.02)
        self.fail(f"{name}, process {pid}, was to end and still runs")

    def test_a_program_that_takes_seconds_to_be_gone_is_waited_for_and_one_that_stays_is_named(self):
        """As on a crowded machine (issue 2380). No clock runs for it: what `ends` sleeps only adds up."""
        slept = []

        def sleep(seconds, gone_after):
            slept.append(seconds)
            if sum(slept) > gone_after:
                app.kill()
                app.wait()

        for gone_after in (5, 600):
            app = subprocess.Popen(["bash", "-c", 'read -r _ <>"$0"', str(self.fake / "never")])
            self.addCleanup(lambda app=app: (app.kill(), app.wait()))
            slept.clear()
            with mock.patch.object(time, "sleep", lambda seconds, after=gone_after: sleep(seconds, after)):
                if gone_after == 5:
                    self.ends("made-up", app.pid)
                    continue
                with self.assertRaisesRegex(self.failureException, f"made-up, process {app.pid}, was to end and still runs"):
                    self.ends("made-up", app.pid)
            self.assertGreater(sum(slept), 59.9)

    def test_up_installs_what_is_missing_and_starts_on_nothing(self):
        self.given("missing", "passt\nrunc\n")
        self.given("pg-runs")
        (self.pg / "data").mkdir(parents=True)
        (self.pg / "data/of-the-last-stack").touch()
        said, last = self.run_it("up")
        asked = self.asked()
        self.assertRegex(asked, r"apt-get .*install -y -qq passt runc\n")
        self.assertIn("-p weft-control-plane -p weft-agent -p weft-router -p weft-cli", asked)
        self.assertIn("pnpm --dir web/dashboard build", asked)
        self.assertLess(asked.index("cargo"), asked.index("repos.sh"))
        self.assertLess(asked.index("repos.sh"), asked.index("up.sh"))
        self.assertFalse((self.pg / "data/of-the-last-stack").exists())
        self.assertIn("http://127.0.0.1:4700", last)
        self.assertTrue(last.endswith(f"export WEFT_E2E={self.e2e}; source {self.tree}/tools/e2e/env.sh"), last)
        self.assertNotIn("No containers", said)

    def test_nothing_is_installed_that_is_there_and_the_builds_run_at_the_same_time(self):
        self.given("meet")
        self.run_it("up", within=MEETS_WITHIN)
        self.assertNotIn("apt-get", self.asked())

    def test_a_build_that_fails_ends_it_with_its_own_output(self):
        (self.pg / "data").mkdir(parents=True)
        self.given("meet")
        self.given("cargo-fails")
        self.given("pnpm-hangs")
        said, last = self.run_it("up", code=1, within=MEETS_WITHIN)
        self.assertIn("could not compile `weft-domain`", said)
        self.assertNotIn("\n10\n", said)
        self.assertNotIn("the dashboard builds", said)
        self.assertIn("cargo build", last)
        self.ends("pnpm")
        self.assertNotIn("up.sh", self.asked())
        self.assertTrue((self.pg / "data").exists())

    def wait_names_none(self):
        (self.tmp / "names-none").write_text(NAMES_NONE)
        self.env["BASH_ENV"] = str(self.tmp / "names-none")

    def test_each_job_is_reported_once_though_bash_names_none_that_ended(self):
        self.wait_names_none()
        self.given("missing", "runc\n")
        said, _ = self.run_it("up")
        self.assertEqual(sorted(re.findall(r"(?m)^  (\w+): ready after \d+s$", said)), ["dashboard", "packages", "programs"])

    def test_a_build_that_failed_is_told_with_its_own_exit_code_though_bash_names_none_that_ended(self):
        self.wait_names_none()
        (self.pg / "data").mkdir(parents=True)
        self.given("cargo-fails")
        said, last = self.run_it("up", code=1)
        self.assertRegex(last, r"\bprograms, with exit code 101, .*\(it ran `.*cargo build ")
        self.assertIn("\n100\nerror: could not compile `weft-domain`\n", said)
        self.assertNotRegex(self.asked(), r"up\.sh|repos\.sh|pg_ctl")
        self.assertTrue((self.pg / "data").exists())

    def test_a_second_up_changes_nothing(self):
        self.run_it("up")
        self.asked()
        before = self.pid("control-plane")
        _, last = self.run_it("up")
        self.assertTrue(last.startswith("Already up, and nothing changed"), last)
        self.assertTrue(last.endswith(f"source {self.tree}/tools/e2e/env.sh"), last)
        self.assertEqual(self.asked(), "")
        self.assertTrue(self.alive(before))

    def test_a_stack_that_is_partly_up_is_not_wiped(self):
        self.run_it("up")
        os.kill(self.pid("agent"), signal.SIGKILL)
        self.ends("agent")
        _, last = self.run_it("up", code=2)
        self.assertIn("only partly up", last)
        self.assertTrue(self.alive(self.pid("control-plane")))

    def made_before(self, folder):
        """Programs nobody builds here: of a release, or of another commit."""
        (self.tree / "target" / folder).mkdir(parents=True)
        for name in ("weft", "weft-control-plane", "weft-agent", "weft-router"):
            shutil.copy(shutil.which("bash"), self.tree / "target" / folder / name)

    def started_from(self):
        """The folder in target/ of the control plane that runs."""
        return Path(f"/proc/{self.pid('control-plane')}/cmdline").read_text().split("\0")[0].split("/")[-2]

    def test_programs_made_before_are_started_as_they_are(self):
        self.made_before("main-copy")
        self.env["WEFT_E2E_PROFILE"] = "main-copy"
        said, last = self.run_it("up")
        asked = self.asked()
        self.assertNotIn("cargo", asked)
        self.assertIn("pnpm --dir web/dashboard build", asked)
        self.assertIn("the programs in target/main-copy as they are", said)
        self.assertEqual(self.started_from(), "main-copy")
        self.assertTrue(last.endswith(f"export WEFT_E2E_PROFILE=main-copy; source {self.tree}/tools/e2e/env.sh"), last)
        # Asked for others while these run: it says which run, and how to get the others.
        self.made_before("v0.1.11")
        self.env["WEFT_E2E_PROFILE"] = "v0.1.11"
        _, last = self.run_it("up")
        self.assertIn(f"Already up, and nothing changed: the programs in {self.tree}/target/main-copy,", last)
        self.assertRegex(last, r"`WEFT_E2E_PROFILE=v0\.1\.11 bash \S+/stack\.sh up --keep-data`")
        self.assertTrue(last.endswith(f"export WEFT_E2E_PROFILE=main-copy; source {self.tree}/tools/e2e/env.sh"), last)
        self.run_it("up", "--keep-data")
        self.assertEqual(self.started_from(), "v0.1.11")
        # Stopped by their name too, though the folder they came from is gone.
        shutil.rmtree(self.tree / "target/v0.1.11")
        self.run_it("down")
        self.ends("control-plane")

    def test_a_folder_that_lacks_a_program_is_refused_and_changes_nothing(self):
        self.run_it("up")
        self.asked()
        self.made_before("main-copy")
        self.env["WEFT_E2E_PROFILE"] = "main-copy"
        for name in ("weft", "weft-control-plane", "weft-agent", "weft-router"):
            program = self.tree / "target/main-copy" / name
            program.rename(self.tmp / "away")
            for args in (["up"], ["up", "--keep-data"]):
                _, last = self.run_it(*args, code=2)
                self.assertIn(f"no program {name} in {self.tree}/target/main-copy,", last)
                self.assertRegex(last, r"Next: put .* there, or .* `git worktree` .* `bash \S+/stack\.sh up --keep-data`")
            (self.tmp / "away").rename(program)
        # down.sh and stack.sh find what runs in `target/<one folder>/` alone, so neither could stop these.
        for name in ("deeper/main-copy", "main copy", "main\tcopy"):
            self.made_before(name)
            self.env["WEFT_E2E_PROFILE"] = name
            for args in (["up"], ["up", "--keep-data"]):
                self.assertIn("WEFT_E2E_PROFILE is the name of one folder in target/", self.run_it(*args, code=2)[1])
        self.assertEqual(self.asked(), "")
        self.assertTrue(self.alive(self.pid("control-plane")))
        self.assertEqual(self.started_from(), "debug")

    def test_a_profile_of_cargos_is_built(self):
        for name, profile in ((None, "dev"), ("debug", "dev"), ("release", "release"), ("small", "small")):
            if name:
                self.env["WEFT_E2E_PROFILE"] = name
            self.run_it("up", *(["--keep-data"] if name else []))
            self.assertIn(f"cargo build --profile {profile} -p weft-control-plane ", self.asked())
            self.assertEqual(self.started_from(), name or "debug")

    def test_down_stops_the_stack_and_nothing_else(self):
        self.run_it("up")
        (self.e2e / "data-a/app").mkdir(parents=True)
        wait = ["bash", "-c", 'read -r _ <>"$0"', str(self.fake / "never")]
        app = subprocess.Popen(wait, cwd=self.e2e / "data-a/app")
        # A shell in the stack's folder, and the agent of another checkout's stack in a folder of its own.
        shell = subprocess.Popen(wait, cwd=self.e2e)
        beside = self.beside()
        _, last = self.run_it("down")
        for name in ("control-plane", "agent", "router", "github"):
            self.ends(name)
        self.assertEqual(app.wait(60), -signal.SIGTERM)
        self.assertIsNone(shell.poll())
        self.assertTrue(self.alive(beside))
        shell.kill()
        shell.wait()
        self.assertTrue((self.fake / "pg-runs").exists())
        self.assertIn("Postgres goes on, with its data", last)

    def test_down_from_another_checkout_stops_the_stack(self):
        self.run_it("up")
        self.run_it("down", tree=self.checkout("change"))
        for name in ("control-plane", "agent", "router", "github"):
            self.ends(name)

    def beside(self):
        """The agent of a second stack, started beside this one."""
        fake, tree = self.tmp / "fake-2", self.checkout("other")
        fake.mkdir()
        os.mkfifo(fake / "never")
        shutil.copytree(self.tree / "target/debug", tree / "target/debug")
        env = {**self.env, "WEFT_E2E": str(self.tmp / "e2e-2"), "FAKE": str(fake)}
        subprocess.run([tree / "tools/e2e/up.sh"], env=env, check=True, stdout=subprocess.DEVNULL)
        return int((fake / "agent-pid").read_text())

    def test_keep_data_puts_another_checkouts_programs_on_the_same_data(self):
        self.run_it("up")
        kept = [self.pg / "data/kept", self.e2e / "git/kept"]
        for file in kept:
            file.touch()
        names = ("control-plane", "agent", "github")
        key, before = (self.e2e / "secret-key").read_text(), [self.pid(name) for name in names]
        change = self.checkout("change")
        self.asked()
        _, last = self.run_it("up", "--keep-data", tree=change)
        self.assertIn(f"up.sh of {change}", self.asked())
        for name, pid in zip(names, before):
            self.ends(name, pid)
        self.assertTrue(all(file.exists() for file in kept))
        self.assertEqual((self.e2e / "secret-key").read_text(), key)
        self.assertIn(f"source {change}/tools/e2e/env.sh", last)

    def test_keep_data_starts_a_postgres_that_is_stopped_before_up_sh_can_remove_it(self):
        self.run_it("up")
        self.run_it("down")
        (self.fake / "pg-runs").unlink()
        (self.pg / "data/kept").touch()
        self.given("pg-broken")
        self.asked()
        said, _ = self.run_it("up", "--keep-data", code=1)
        self.assertIn("could not start server", said)
        asked = self.asked()
        self.assertIn(f"{self.pgbin}/pg_ctl -D {self.pg}/data -o ", asked)
        self.assertNotIn("up.sh", asked)
        (self.fake / "pg-broken").unlink()
        self.run_it("up", "--keep-data")
        self.assertTrue((self.pg / "data/kept").exists())

    def test_keep_data_without_data_is_refused(self):
        _, last = self.run_it("up", "--keep-data", code=2)
        self.assertRegex(last, r"no database to keep .* Next: bash \S+/stack\.sh up$")
        self.assertNotIn("cargo", self.asked())

    def test_a_machine_without_containers_is_named_in_one_line(self):
        self.given("agent-says", " WARN apps run as plain processes of the agent's user, isolated from nothing error=runc cannot\n")
        said, _ = self.run_it("up")
        self.assertIn("No containers on this machine: apps run as plain processes (runc cannot)\n", said)

    def test_what_up_sh_did_to_the_machines_device_is_passed_on(self):
        line = "/dev/net/tun is now open to every user\n"
        self.given("up-says", line)
        self.assertEqual(self.run_it("up")[0].count(line), 1)

    def test_programs_that_do_not_come_up_end_it_with_their_log(self):
        self.given("control-plane-says", "migration 0099 failed\n")
        self.given("control-plane-ends")
        said, last = self.run_it("up", code=1)
        self.assertIn("migration 0099 failed", said)
        self.assertIn("the control plane ended", last)
        self.ends("agent")

    def test_what_up_sh_refuses_is_the_reason_that_is_given(self):
        self.given("up-refuses", "Not started: 4702/tcp is held\n")
        said, last = self.run_it("up", code=1)
        self.assertIn("Not started: 4702/tcp is held\n", said)
        self.assertIn("up.sh did not start the stack", last)

    def test_without_srv_a_no_agent_starts_and_the_control_plane_is_enough(self):
        self.env["WEFT_E2E_SRV_A"] = "0"
        self.run_it("up")
        self.assertTrue(self.alive(self.pid("control-plane")))
        for name in ("agent", "router"):
            self.assertFalse((self.fake / f"{name}-pid").exists(), name)
        del self.env["WEFT_E2E_SRV_A"]
        self.run_it("up", "--keep-data")
        self.env["WEFT_E2E_SRV_A"] = "0"
        _, last = self.run_it("up", code=2)
        self.assertRegex(last, r"up with an agent, .* Next: `WEFT_E2E_SRV_A=0 bash \S+/stack\.sh up --keep-data`")
        self.assertTrue(self.alive(self.pid("agent")))

    def test_the_agent_has_room_for_a_long_walk_unless_the_caller_says_how_much(self):
        self.run_it("up")
        self.assertEqual(self.memory(), "WEFT_MEMORY_MB=65536")
        self.env["WEFT_E2E_MEMORY_MB"] = "2048"
        self.run_it("up", "--keep-data")
        self.assertEqual(self.memory(), "WEFT_MEMORY_MB=2048")
        self.run_it("down")
        self.run_it("up")
        self.assertEqual(self.memory(), "WEFT_MEMORY_MB=2048")
        del self.env["WEFT_E2E_MEMORY_MB"]
        self.run_it("up", "--keep-data")
        self.assertEqual(self.memory(), "WEFT_MEMORY_MB=65536")

    def test_up_sh_by_itself_keeps_a_server_that_four_productions_fill(self):
        self.run_it("up")
        self.run_it("down")
        subprocess.run([self.tree / "tools/e2e/up.sh"], env=self.env, check=True, timeout=60,
                       stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.assertEqual(self.memory(), "WEFT_MEMORY_MB=2048")

    def test_a_control_plane_nothing_reaches_ends_it_within_the_limit(self):
        self.env["WEFT_STACK_WAIT"] = "3"
        self.given("silent")
        said, last = self.run_it("up", code=1)
        self.assertIn("the control plane did not answer within 3 seconds", last)

    def test_an_agent_online_by_the_call_of_the_one_before_it_is_not_up(self):
        self.env["WEFT_STACK_WAIT"] = "4"
        self.given("last-call", str(int(time.time() * 1000) - 5000))
        said, last = self.run_it("up", code=1)
        self.assertIn("agent began", said)
        self.assertIn("the agent did not come online within 4 seconds", last)
        self.ends("control-plane")

    def test_an_agent_is_online_though_date_prints_7_milliseconds_as_700(self):
        # Ubuntu 26.04's does: a time that is still to come, now and then. Here it always is.
        self.program(self.tmp / "bin/date",
                     f'#!/bin/sh\ncase "$*" in *%3N*) echo 9999999999999 ;; *) exec {shutil.which("date")} "$@" ;; esac\n')
        self.assertIn("http://127.0.0.1:4700", self.run_it("up")[1])

    def test_a_control_plane_that_listens_and_never_answers_ends_it_within_the_limit(self):
        self.env["WEFT_STACK_WAIT"] = "3"
        self.given("hangs")
        said, last = self.run_it("up", code=1)
        self.assertIn("control-plane began", said)
        self.assertIn("the control plane did not answer within 3 seconds", last)
        for name in ("control-plane", "github", "curl"):
            self.ends(name)
        # up.sh was stopped too: left alone, it goes on to start the agent once the control plane is gone.
        self.assertFalse((self.fake / "agent-pid").exists())
        self.run_it("down")

    def test_stopped_from_outside_while_the_programs_start_it_leaves_none_of_them(self):
        # Its own limit, which stops them too, is far off: within the minute below only being stopped can end it.
        self.env["WEFT_STACK_WAIT"] = "600"
        self.given("hangs")
        ran = subprocess.Popen(["bash", self.script, "up"], cwd=self.tree, env=self.env, start_new_session=True,
                               stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.addCleanup(lambda: (ran.kill(), ran.wait()))
        for _ in range(3000):
            if (self.fake / "curl-pid").exists():
                break
            time.sleep(0.02)
        else:
            self.fail("the control plane was not asked whether it answers: no curl began")
        ran.terminate()
        self.assertEqual(ran.wait(60), 1)
        for name in ("control-plane", "github", "curl"):
            self.ends(name)

    def test_a_stand_in_stopped_as_it_writes_its_process_id_leaves_none_rather_than_an_empty_one(self):
        """The scenario above goes on once `curl-pid` is there, and read it empty (issue 1506). With `ulimit -f 0` a file
        can be made and nothing written to it, so the stand-in is stopped right between the two."""
        self.given("hangs")
        ran = subprocess.run(["bash", "-c", 'ulimit -f 0; exec "$0"', self.tmp / "bin/curl"], env=self.env, timeout=60,
                             check=False)
        self.assertEqual(ran.returncode, -signal.SIGXFSZ)
        self.assertFalse((self.fake / "curl-pid").exists())

    def test_a_run_that_stands_still_says_where(self):
        self.script.write_text('echo "it began"; read -r _ <>"$FAKE/never"\n')
        for folder, log in ((self.e2e, "cp.log"), (self.tmp / "weft-stack-abc", "programs")):
            folder.mkdir()
            (folder / log).write_text("".join(f"line {n} of {log}\n" for n in range(100)))
        with self.assertRaises(self.failureException) as stood:
            self.run_it("up", within=5)
        said = str(stood.exception)
        self.assertIn("stack.sh up did not end within 5 seconds. It had printed:\nit began\n", said)
        self.assertRegex(said, rf"(?m)^\d+ {os.getpid()} S \S+ bash {re.escape(str(self.script))} up$")
        for log in ("cp.log", "programs"):
            self.assertIn(f"/{log}:\nline 85 of {log}\n", said)
            self.assertIn(f"line 99 of {log}", said)

    def test_a_port_in_a_logged_command_is_no_process(self):
        for line, processes in (
                ("pkill --ns=4782 --nslist=pid -f ^[^ ]*python[^ ]* [^ ]*moto_server -H 127.0.0.1 -p 4705", set()),
                ("find /tmp/stack-4705/data-a -maxdepth 0", set()),
                ("readlink /proc/6198/cwd", {"6198"}),
                ("stat /proc/6198", {"6198"}),
                ("find 6198/cwd 6199/cwd -maxdepth 0 -printf %h %l\\n", {"6198", "6199"})):
            self.assertEqual(looked_at(line), processes, line)

    def test_no_program_is_started_for_each_process_of_a_busy_machine(self):
        """One for each took most of a minute on a CI runner where other stacks and tests ran (issue 1406): each of them has
        to wait for its turn, and a `pkill` goes through every process there is."""
        for name in ("readlink", "find", "stat", "ls", "cat", "grep"):
            self.program(self.tmp / "bin" / name,
                         f'#!/bin/sh\necho "{name} $*" >>"$FAKE/looked"\nexec {shutil.which(name)} "$@"\n')
        # Of a stack in another folder, by their command lines.
        others = [subprocess.Popen(["/another/target/debug/weft-agent", "-c", 'read -r _ <>"$0"', self.fake / "never"],
                                   executable=shutil.which("bash"), cwd=self.tmp) for _ in range(20)]
        self.addCleanup(lambda: [(other.kill(), other.wait()) for other in others])
        self.run_it("up")
        before = (self.fake / "looked").read_text().count("pkill ")
        self.run_it("down")
        # Those of stack.sh and of down.sh, each one for the programs, one for the stand-ins and one for Moto.
        self.assertLessEqual((self.fake / "looked").read_text().count("pkill ") - before, 6)
        pids = {str(other.pid) for other in others}
        named = [(line, pids & looked_at(line)) for line in (self.fake / "looked").read_text().splitlines()]
        looks = [(line, of) for line, of in named if of]
        self.assertTrue(looks)
        for line, of in looks:
            self.assertEqual(of, pids, f"started for {len(of)} of them: {line[:200]}")
        self.assertTrue(all(other.poll() is None for other in others))

    def test_what_it_cannot_begin_with_is_refused_and_changes_nothing(self):
        self.given("system", "Darwin")
        self.assertIn("on Linux alone, and this is Darwin", self.run_it("up", code=2)[1])
        (self.fake / "system").unlink()
        self.given("uid", "1000")
        self.assertIn("take root", self.run_it("up", code=2)[1])
        (self.fake / "uid").unlink()
        self.given("stranger")
        self.assertIn("another program answers", self.run_it("up", code=2)[1])
        (self.fake / "stranger").unlink()
        (self.pgbin / "initdb").rename(self.pgbin / "away")
        last = self.run_it("up", code=2)[1]
        self.assertIn(f"no initdb and pg_ctl in `{self.pgbin}`. Next: apt-get install -y postgresql, or set WEFT_POSTGRES_BIN", last)
        (self.pgbin / "away").rename(self.pgbin / "initdb")
        self.assertIn("no checkout", self.run_it("up", code=2, tree=self.tmp)[1])
        self.assertIn("it does not know `start`", self.run_it("start", code=2)[1])
        with subprocess.Popen(["flock", f"{self.pg}.lock", "sleep", "30"], start_new_session=True) as holder:
            while subprocess.run(["flock", "-n", f"{self.pg}.lock", "true"]).returncode == 0:
                time.sleep(0.02)
            self.assertIn("another stack.sh is at work", self.run_it("down", code=2)[1])
            os.killpg(holder.pid, signal.SIGKILL)
        self.assertNotRegex(self.asked(), "cargo|up.sh")

    def test_help_says_what_it_does(self):
        said, _ = self.run_it("--help")
        for word in ("stack.sh up ", "--keep-data", "stack.sh down", "180 seconds", "WEFT_E2E_SRV_A=0",
                     "WEFT_E2E_MEMORY_MB=2048", "WEFT_E2E_PROFILE=<folder>", "Exit code 0"):
            self.assertIn(word, said)
        # A new project goes to the server with the most free memory: beside 65536 MB that is not the second one.
        self.assertIn("To try a full server, or a second one that new projects should land on and that says more "
                      "(8192, for example), WEFT_E2E_MEMORY_MB=2048.", " ".join(said.split()))

    def test_it_starts_postgres_as_up_sh_does(self):
        up, script = (ROOT / "tools/e2e/up.sh").read_text(), (HERE / "stack.sh").read_text()
        self.assertEqual(len(re.findall(r"(?m)^PG=/[^ ]*$", up)), 1)
        # Quotes round one path may differ. Those round what -o takes may not: pg_ctl refuses the command without them.
        for text in (up, script):
            bare = re.sub(r'"(\$PG[^" ]*)"', r"\1", text)
            self.assertIn('-o "-p 13432 -k $PG -c listen_addresses=127.0.0.1" -l $PG/log -w -s start', bare)
            self.assertIn("$PGBIN/pg_ctl -D $PG/data", bare)
        self.assertIn(f"APT=({' '.join(APT)})", script)

    def test_every_script_finds_the_programs_of_the_stacks_postgres_as_up_sh_does(self):
        """Another version than the one that started it would be asked about its data, or told to stop it."""
        scripts = {path.relative_to(ROOT).as_posix(): path.read_text() for path in (ROOT / "tools").rglob("*.sh")}
        of_the_stack = {name: text for name, text in scripts.items()
                        if name == "tools/factory/stack.sh" or "/tmp/weft-e2e-pg" in text and "pg_ctl" in text}
        self.assertLessEqual({"tools/e2e/up.sh", "tools/e2e/down.sh", "tools/walk/run.sh"}, set(of_the_stack))
        finds = re.findall(r"(?m)^PGBIN=.*$", of_the_stack["tools/e2e/up.sh"])
        self.assertEqual(len(finds), 1)
        for name, text in of_the_stack.items():
            with self.subTest(name):
                self.assertEqual(re.findall(r"(?m)^.*/usr/lib/postgresql/.*$", text), finds)
                self.assertEqual(re.findall(r"(?m)^PGBIN=.*$", text), finds)
                self.assertNotRegex(text.replace('"', ""), r"(?m)^[^#\n]*(?<!\$PGBIN)/pg_ctl")


class SideBySide(unittest.TestSuite):
    """Every test at the same time: each has a checkout and processes of its own, and mostly waits for them."""

    def run(self, result, debug=False):
        with ThreadPoolExecutor(8) as pool:
            list(pool.map(lambda test: test.run(result), self))
        return result


def load_tests(loader, _tests, _pattern):
    return SideBySide(loader.loadTestsFromTestCase(Stack))


if __name__ == "__main__":
    unittest.main()
