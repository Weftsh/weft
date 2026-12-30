#!/usr/bin/env python3
"""tools/e2e/server.sh gives another server of the test stack all it needs, and stops that one alone. Run by `cargo xtask
check` and by hand, in a tree, a folder and on ports of its own, with programs that only write down what they were given."""

import http.server
import json
import os
import random
import re
import shutil
import signal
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
TOOL = "/usr/local/lib/weft/edge-addresses"
USER_DATA = f"""#!/bin/sh
cat > /etc/weft/agent.env <<'WEFT_ENV'
WEFT_SERVER_ID=srv_cloud
WEFT_AGENT_TOKEN=wse1.made-up
WEFT_ENV
cat > {TOOL} <<'WEFT_EDGE'
#!/bin/sh
echo the edge
WEFT_EDGE
"""
# What each of Weft's programs is here: bash by the program's name, which reads this first. The agent runs an app, and calls
# in once that and all else is there.
PROGRAMS = """case $0 in
  */weft-agent)
    [ ! -p "$FAKE/look-1" ] || exec -a '' "$0" <"$FAKE/nameless"
    env -0 >"$WEFT_DATA_DIR/given"
    echo "the agent's last words"; [ ! -e "$FAKE/ends" ] || exit 1; touch "$FAKE/spoke"
    mkdir -p "$WEFT_DATA_DIR/app"; (cd "$WEFT_DATA_DIR/app" && exec -a made-up-app sleep 300) &
    until grep -qa ^made-up-app "/proc/$!/cmdline"; do sleep 0.02; done
    [ -e "$FAKE/cut-off" ] || { now=$(date +%s%N); echo "${now%??????}" >"$FAKE/seen-$WEFT_SERVER_ID"; }
    read -r _ <>"$FAKE/never" ;;
  */weft-router) exec -a "$0" python3 -m http.server --bind "${WEFT_ROUTER_LISTEN%:*}" "${WEFT_ROUTER_LISTEN#*:}" ;;
esac
"""
# What an agent does between two `exec`s, where its command line reads empty: it goes on once it was looked at there.
NAMELESS = """echo >"$FAKE/look-1"; echo >"$FAKE/look-2"; exec "$(readlink "/proc/$$/exe")" </dev/null"""
# The first question is answered once the agent is nameless, and it stays so until the second.
# One cut off is asked for once it has spoken, so that no slow machine has it give up before.
# A list is that of the team the token is for, and names a server from the moment it is made, before its agent has called.
CLI = r"""[ "$1" = servers ] || exec cat "$FAKE/$1"
for look in "$FAKE"/look-*; do [ ! -p "$look" ] || { read -r _ <"$look"; rm "$look"; echo '[]'; exit; }; done
[ ! -e "$FAKE/cut-off" ] || until [ -e "$FAKE/spoke" ]; do sleep 0.02; done
[ -e "$FAKE/team-$WEFT_TOKEN" ] || { echo "error: this token is not known" >&2; exit 3; }
cd "$FAKE" && while read -r id; do
  status=provisioning seen=0; [ ! -e "seen-$id" ] || { status=online; seen=$(cat "seen-$id"); }
  printf '{"id": "%s", "status": "%s", "last_seen": %s}\n' "$id" "$status" "$seen"
done <"team-$WEFT_TOKEN" | paste -sd, | sed 's/.*/[&]/'"""


# Run in a process namespace of its own: this tree's agent, a stand-in and an app of server b, none of which ends by itself.
# It says so once none is a copy of this shell any more.
VIEW = """(exec "$TREE/target/debug/weft-agent" "$FAKE/waits") &
(exec -a node bash "$TREE/tools/e2e/github.mjs") &
(cd "$WEFT_E2E/data-b/app" && exec -a made-up-app sleep 300) &
for one in $(jobs -p); do while grep -qz "echo up" "/proc/$one/cmdline"; do sleep 0.02; done; done
echo up; wait"""


def view():
    """What runs a command in a process namespace of its own here, or None where nobody may make one."""
    for whose in ([], ["--user", "--map-root-user"]):
        run = ["unshare", *whose, "--pid", "--fork", "--mount-proc", "--kill-child"]
        if subprocess.run([*run, "true"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0:
            return run
    return None


def claimed(test):
    """A port no copy of this test beside it has, for as long as the test runs: each holds its own at one address."""
    while True:
        port, held = random.randrange(20000, 25000), socket.socket()
        try:
            held.bind(("127.0.0.9", port))
            with socket.socket() as one:
                one.bind(("127.0.0.1", port))
        except OSError:
            held.close()
            continue
        test.addCleanup(held.close)
        return str(port)


class Stack(http.server.BaseHTTPRequestHandler):
    """The control plane and the cloud stand-in, as far as server.sh asks them."""

    def do_GET(self):
        ours = self.headers["Authorization"] == "Bearer e2e-hetzner"
        found = self.path == "/healthz" or (ours and self.path == "/stand-in/servers/1/user-data")
        self.send_response(200 if found else 404)
        self.end_headers()
        self.wfile.write(self.server.user_data if found else b"{}")

    def log_message(self, *_):
        pass


class Server(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(os.path.realpath(tempfile.mkdtemp(prefix="server-test-")))
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        self.tree, self.e2e, self.fake = (self.tmp / name for name in ("weft", "e2e", "fake"))
        self.tool, self.cgroups = self.tmp / "lib/weft/edge-addresses", self.tmp / "cgroup"
        self.stack = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Stack)
        self.stack.user_data = USER_DATA.replace(TOOL, str(self.tool)).encode()
        threading.Thread(target=self.stack.serve_forever, daemon=True).start()
        self.addCleanup(self.stack.server_close)
        self.addCleanup(self.stack.shutdown)
        asked, self.port, self.tls = str(self.stack.server_port), claimed(self), claimed(self)
        here = {"4700": asked, "4702": asked, "8080": self.port, "8443": self.tls, TOOL: self.tool,
                "=/sys/fs/cgroup": f"={self.cgroups}", "/dev/net/tun": self.tmp / "tun", "=/tmp/weft-e2e-pg": f"={self.tmp}/pg"}
        for folder in ("tools/lib", "tools/e2e"):
            shutil.copytree(ROOT / folder, self.tree / folder)
        for script in self.tree.glob("tools/*/*.sh"):
            script.write_text(re.sub("|".join(map(re.escape, here)), lambda was: str(here[was[0]]), script.read_text()))
        for folder in (self.e2e, self.fake, self.tmp / "bin", self.tool.parents[1], self.tree / "target/debug"):
            folder.mkdir(parents=True)
        for name in ("memory", "cpuset", "systemd", "unified"):
            (self.cgroups / name).mkdir(parents=True)
            (self.cgroups / name / "cgroup.procs").touch()
        for name in ("cpus", "mems"):
            (self.cgroups / f"cpuset/cpuset.{name}").write_text("0\n")
        os.mkfifo(self.fake / "never")
        (self.fake / "programs").write_text(PROGRAMS)
        for program in ("weft-agent", "weft-router"):
            shutil.copy(shutil.which("bash"), self.tree / "target/debug" / program)
        self.program(self.tree / "target/debug/weft", CLI)
        self.program(self.tmp / "bin/curl", f'echo "$*" >>"$FAKE/curl"; exec {shutil.which("curl")} "$@"')
        # Only a process of this tree's: a stack that is up beside this has a moto too.
        self.program(self.tmp / "bin/pkill", f'case "$*" in *{self.tree}*) exec {shutil.which("pkill")} "$@" ;; esac; exit 1')
        # As the kernel has it: what it keeps in a cgroup goes with it.
        self.program(self.tmp / "bin/rmdir", f'rm -f "$1"/cpuset.*; exec {shutil.which("rmdir")} "$1"')
        # Ubuntu 26.04's prints 7 milliseconds as 700: a time that is still to come, now and then. Here it always is.
        self.program(self.tmp / "bin/date", f'case "$*" in *%3N*) echo 9999999999999 ;; *) exec {shutil.which("date")} "$@" ;; esac')
        self.program(self.tmp / "bin/mount", 'echo "$*" >>"$FAKE/mounts"')
        self.program(self.tmp / "bin/unshare", 'while [ "$1" != sh ]; do shift; done; IN_VIEW=1 exec "$@"')
        # As the real one: a container made in a server's own view of the cgroups is reached and deleted there, and nowhere else.
        self.program(self.tmp / "bin/runc", """cd "$2" || exit 1
case $3 in delete) id=$5 ;; exec) id=$4 ;; *) exec ls ;; esac
[ ! -e "$id/stuck" ] && [ "${IN_VIEW:-0}" = "$(cat "$id/made-in-view")" ] || { echo "Failed to remove paths" >&2; exit 1; }
[ "$3" = delete ] || { shift 4; exec "$@"; }
exec rm -r "$id" """)
        (self.e2e / "token").write_text("the-operators\n")
        (self.e2e / "agent-token").write_text("the-agents\n")
        (self.fake / "team-the-operators").write_text("srv_b\nsrv_c\nsrv_cloud\n")
        self.scaling("off")
        self.addCleanup(self.run_it, "down.sh")

    def program(self, path, body):
        path.write_text(f"#!/bin/sh\n{body}\n")
        path.chmod(0o755)

    def scaling(self, mode):
        (self.fake / "clouds").write_text(json.dumps([{"provider": "hetzner", "scaling": mode}]))

    def run_it(self, script, *args, code=0, **more):
        env = {name: value for name, value in os.environ.items() if not re.match("WEFT_|HCLOUD_|.*_proxy$", name, re.I)}
        env |= {"PATH": f"{self.tmp}/bin:{env['PATH']}", "WEFT_E2E": str(self.e2e), "FAKE": str(self.fake),
                "BASH_ENV": str(self.fake / "programs"), **more}
        with open(self.tmp / "said", "w+") as said:
            ended = subprocess.run(["bash", self.tree / "tools/e2e" / script, *args], env=env, stdout=said, stderr=said, timeout=120)
            said.seek(0)
            text = said.read()
        self.assertEqual(ended.returncode, code, text)
        return text

    def given(self, name):
        return dict(one.split("=", 1) for one in (self.e2e / f"data-{name}/given").read_text().split("\0") if one)

    def runs(self, name):
        """The process ids of a server's agent, router and app, each by its name, of those that run."""
        found = {}
        for proc in Path("/proc").glob("[0-9]*"):
            try:
                command = (proc / "cmdline").read_bytes().split(b"\0")[0].decode()
                environ = (proc / "environ").read_bytes().split(b"\0")
            except OSError:
                continue
            if f"WEFT_DATA_DIR={self.e2e}/data-{name}".encode() in environ and re.search("weft-|made-up", command):
                found[command.rsplit("/", 1)[-1]] = int(proc.name)
        return found

    def test_a_server_by_letter_has_its_own_address_and_no_proxy(self):
        proxies = {name: "http://127.0.0.1:9" for name in ("HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy")}
        self.run_it("server.sh", "start", "b", WEFT_TOKEN="the-callers", WEFT_E2E_HTTPS="1", **proxies)
        given = self.given("b")
        here = f"127.0.0.2:{self.port}"
        wanted = {"WEFT_RUNTIME": "processes", "WEFT_PUBLIC_ADDRESS": "127.0.0.2", "WEFT_ROUTER_URL": f"http://{here}",
                  "WEFT_SERVER_ID": "srv_b", "WEFT_AGENT_TOKEN": "the-agents", "WEFT_MEMORY_MB": "2048"}
        self.assertEqual({name: given.get(name) for name in wanted}, wanted)
        self.assertEqual([name for name in given if name in proxies or name == "WEFT_TOKEN"], [])
        router = Path(f"/proc/{self.runs('b')['weft-router']}/environ").read_text().split("\0")
        self.assertIn(f"WEFT_ROUTER_LISTEN={here}", router)
        self.assertIn(f"WEFT_ROUTER_TLS_LISTEN=127.0.0.2:{self.tls}", router)
        self.assertEqual([one for one in router if one.split("=")[0] in proxies], [])

        own = {"WEFT_RUNTIME": "containers", "WEFT_MEMORY_MB": "512", "WEFT_CPUS": "1", "WEFT_GIT_BASE": "http://127.0.0.1:9"}
        self.run_it("server.sh", "start", "b", WEFT_E2E_PROXY="1", **own, **proxies)
        given = self.given("b")
        self.assertEqual({name: given.get(name) for name in own | proxies}, own | proxies)
        self.assertIn("127.0.0.2", given["NO_PROXY"].split(","))

    def test_the_device_apps_networks_are_made_with_is_opened_for_a_server_that_runs_containers(self):
        tun = self.tmp / "tun"
        tun.touch(0o600)
        tun.chmod(0o600)
        self.assertNotIn(str(tun), self.run_it("server.sh", "start", "b"))
        self.assertEqual(tun.stat().st_mode & 0o777, 0o600)
        self.assertIn(f"{tun} is now open to every user", self.run_it("server.sh", "start", "b", WEFT_RUNTIME="containers"))
        self.assertEqual(tun.stat().st_mode & 0o777, 0o666)
        self.assertNotIn(str(tun), self.run_it("server.sh", "start", "b", WEFT_RUNTIME="containers"))

    def test_the_device_is_opened_before_the_container_tests_where_no_stack_was_started(self):
        tun = self.tmp / "tun"

        def open_tun():
            ran = subprocess.run(["bash", self.tree / "tools/lib/open-tun.sh"], capture_output=True, text=True, timeout=120,
                                 env={"PATH": f"{self.tmp}/bin:{os.environ['PATH']}"})
            self.assertEqual((ran.returncode, ran.stdout), (0, ""), ran.stderr)
            return ran.stderr

        self.assertEqual(open_tun(), "")
        self.assertFalse(tun.exists())
        tun.touch()
        tun.chmod(0o600)
        self.assertRegex(open_tun(), rf"\A{tun} is now open to every user.*\n\Z")
        self.assertEqual(tun.stat().st_mode & 0o777, 0o666)
        self.assertEqual(open_tun(), "")

        # As for a user who is not root, which the one who runs this may be.
        self.program(self.tmp / "bin/chmod", 'echo "chmod: Operation not permitted" >&2; exit 1')
        tun.chmod(0o600)
        self.assertRegex(open_tun(), rf"\A{tun} is not open .*chmod: Operation not permitted.*sudo chmod 0666 {tun}\n\Z")
        self.assertEqual(tun.stat().st_mode & 0o777, 0o600)

    def test_a_server_from_the_cloud_is_the_one_its_user_data_names(self):
        self.scaling("on")
        self.assertIn("clouds scaling hetzner off", self.run_it("server.sh", "start", "1"))
        given = self.given("1")
        wanted = {"WEFT_RUNTIME": "processes", "WEFT_PUBLIC_ADDRESS": "127.0.1.1", "WEFT_ROUTER_URL": f"http://127.0.1.1:{self.port}",
                  "WEFT_SERVER_ID": "srv_cloud", "WEFT_AGENT_TOKEN": "wse1.made-up"}
        self.assertEqual({name: given.get(name) for name in wanted}, wanted)
        for name in ("user-data-1", "agent-1.log"):
            self.assertEqual((self.e2e / name).stat().st_mode & 0o777, 0o600, name)
        self.assertNotRegex((self.fake / "curl").read_text(), "wse1|e2e-hetzner|the-")
        self.assertEqual(self.tool.read_text(), "#!/bin/sh\necho the edge\n")
        self.scaling("off")
        self.assertNotIn("scaling", self.run_it("server.sh", "start", "1"))
        self.run_it("down.sh")
        self.assertFalse(self.tool.parent.exists(), "down.sh takes away the one server.sh made")

        self.assertIn("no server 2", self.run_it("server.sh", "start", "2", code=1))
        self.assertIn("no server 1", self.run_it("server.sh", "start", "1", code=1, HCLOUD_TOKEN="another"))
        self.assertFalse((self.e2e / "user-data-2").exists())

    def refused_before_anything_started(self, **more):
        said = self.run_it("server.sh", "start", "1", code=1, **more)
        self.assertNotRegex(said, "wse1|the-operators|monas|nobodys")
        self.assertEqual(self.runs("1"), {})
        for left in (self.e2e / "user-data-1", self.e2e / "agent-1.log", self.e2e / "router-1.log", self.tool):
            self.assertFalse(left.exists(), left)
        return said

    def test_a_server_of_another_team_is_refused_at_once_and_started_with_that_teams_token(self):
        (self.fake / "team-the-operators").write_text("srv_a\nsrv_cloud_2\n")
        (self.fake / "team-monas").write_text("srv_cloud\n")
        said = self.refused_before_anything_started()
        self.assertRegex(said, "srv_cloud is another team's server.*WEFT_TOKEN=<.*> .*server.sh start 1\n$")
        self.assertIn("up: srv_cloud", self.run_it("server.sh", "start", "1", WEFT_TOKEN="monas"))

    def test_a_token_the_control_plane_refuses_is_refused_at_once_with_what_weft_said(self):
        said = self.refused_before_anything_started(WEFT_TOKEN="nobodys")
        self.assertRegex(said, "WEFT_TOKEN.*error: this token is not known\n$")

    def test_an_edge_program_that_was_there_stays_and_one_that_cannot_be_put_there_is_said(self):
        self.run_it("server.sh", "start", "1")
        self.tool.write_text("installed")
        for when in ("over the one made here", "before"):
            self.assertNotIn("Edge mode", self.run_it("server.sh", "start", "1"))
            self.run_it("down.sh")
            self.assertEqual(self.tool.read_text(), "installed", when)
        shutil.rmtree(self.tool.parent)
        self.tool.parent.touch()
        self.assertIn("Edge mode will refuse this server", self.run_it("server.sh", "start", "1"))

    def test_one_server_is_stopped_or_has_its_router_again_and_the_others_run_on(self):
        self.run_it("server.sh", "start", "b")
        self.run_it("server.sh", "start", "c")
        self.run_it("router.sh")
        b, c, a = (self.runs(name) for name in "bca")
        self.assertEqual([set(b), set(c), set(a)], [{"weft-agent", "weft-router", "made-up-app"}] * 2 + [{"weft-router"}])
        self.run_it("router.sh")
        self.assertNotEqual(self.runs("a"), a)
        self.assertEqual((self.runs("b"), self.runs("c")), (b, c), "router.sh is about srv_a's alone")
        own = sorted(self.cgroups.glob("*/weft-e2e-*"))
        self.assertEqual([str(one.relative_to(self.cgroups)) for one in own],
                         [f"{at}/weft-e2e-{name}" for at in ("cpuset", "memory", "systemd", "unified") for name in "bc"])
        self.assertEqual((own[0] / "cpuset.cpus").read_text(), "0\n")
        self.assertIn(f"--bind {own[0]} {self.cgroups}/cpuset", (self.fake / "mounts").read_text())
        a = self.runs("a")

        self.run_it("server.sh", "stop", "b")
        self.assertEqual((self.runs("b"), self.runs("c"), self.runs("a")), ({}, c, a))
        self.assertEqual(sorted(self.cgroups.glob("*/weft-e2e-*")), own[1::2])
        self.run_it("down.sh")
        end = time.monotonic() + 60
        while (left := self.runs("c") | self.runs("a")) and time.monotonic() < end:
            time.sleep(0.05)
        self.assertEqual(left, {}, "down.sh left these running")
        self.assertEqual(list(self.cgroups.glob("*/weft-e2e-*")), [])

    def container(self, name, in_view):
        """One that runs on a server: its folder in runc's."""
        at = self.e2e / f"data-{name}/containers/state/made-up"
        at.mkdir(parents=True)
        (at / "made-in-view").write_text(in_view)
        return at

    def test_a_container_is_deleted_where_its_server_made_it_and_one_that_stays_is_said(self):
        self.run_it("server.sh", "start", "b")
        mine, other = self.container("b", "1"), self.container("a", "0")
        self.run_it("server.sh", "stop", "b")
        self.assertEqual((mine.exists(), other.exists()), (False, True))
        self.run_it("server.sh", "start", "b")
        mine = self.container("b", "1")
        self.run_it("down.sh")
        self.assertEqual((mine.exists(), other.exists()), (False, False))
        self.run_it("server.sh", "start", "b")
        (self.container("b", "1") / "stuck").touch()
        self.assertRegex(self.run_it("server.sh", "stop", "b", code=1), "(?s)Failed to remove paths.*made-up")

    def test_a_command_runs_in_a_container_of_any_server_where_that_server_made_it(self):
        inside = ("exec", "made-up", "sh", "-c", 'printf "<%s>" "$@"; exit 7', "sh", "two  words", "", "--root")
        for name in ("b", "1"):
            up = self.run_it("server.sh", "start", name, WEFT_RUNTIME="containers").splitlines()[-1]
            self.assertRegex(up, f"server.sh stop {name}.*server.sh runc {name} exec <container> <command>")
            self.container(name, "1")
            self.assertEqual(self.run_it("server.sh", "runc", name, *inside, code=7), "<two  words><><--root>")
        self.container("a", "0")
        self.assertEqual(self.run_it("server.sh", "runc", "a", *inside, code=7), "<two  words><><--root>")
        self.assertEqual(self.run_it("server.sh", "runc", "b", "list"), "made-up\n")
        os.kill(self.runs("b")["weft-agent"], signal.SIGKILL)
        self.assertEqual(self.run_it("server.sh", "runc", "b", *inside, code=7), "<two  words><><--root>")

    def test_a_server_without_containers_has_none_to_run_a_command_in(self):
        self.assertNotIn("runc", self.run_it("server.sh", "start", "b"))
        for name in ("a", "b", "c", "1"):
            self.assertRegex(self.run_it("server.sh", "runc", name, "list", code=1), rf"\AServer {name} has no containers: .*\n\Z")
        (self.e2e / "data-b/containers/state").mkdir(parents=True)
        self.assertRegex(self.run_it("server.sh", "runc", "b", "list", code=1), r"\AServer b has no containers: .*\n\Z")
        for wrong in (("runc",), ("runc", "b"), ("runc", "B", "list"), ("runc", "../a", "list")):
            self.assertIn("server.sh runc b exec", self.run_it("server.sh", *wrong, code=2))

    def test_what_runs_in_a_process_namespace_of_its_own_is_left_alone(self):
        run = view()
        if run is None:
            print("e2e-server_test: not run: down.sh beside a view, as this machine lets nobody make one", file=sys.stderr)
            self.skipTest("this machine lets nobody make a process namespace")
        self.run_it("server.sh", "start", "b")
        for name in ("waits", "github"):
            at = self.fake / name if name == "waits" else self.tree / "tools/e2e/github.mjs"
            at.write_text(f"read -r _ <>'{self.fake}/never'\n")
        env = {**os.environ, "TREE": str(self.tree), "WEFT_E2E": str(self.e2e), "FAKE": str(self.fake)}
        # The same again in the view and beside it, where they must end: what is left alone would have been found.
        inside, beside = ([*run, "bash", "-c", VIEW], ["bash", "-c", VIEW])
        started = []
        for command in (inside, beside):
            one = subprocess.Popen(command, env=env, stdout=subprocess.PIPE, text=True, start_new_session=True)
            self.addCleanup(one.stdout.close)
            self.addCleanup(one.wait)
            self.addCleanup(one.kill)
            self.assertEqual(one.stdout.readline(), "up\n")
            started.append(one)
        self.run_it("down.sh")
        started[1].wait(timeout=60)
        self.assertEqual(self.runs("b"), {})
        first = subprocess.run(["pgrep", "-P", str(started[0].pid)], capture_output=True, text=True).stdout.strip()
        self.assertTrue(first, "down.sh ended all that ran in the view")
        left = subprocess.run(["pgrep", "-P", first, "-a"], capture_output=True, text=True).stdout
        for what in ("weft-agent", "github.mjs", "made-up-app"):
            self.assertIn(what, left)

    def test_edge_sh_starts_nothing_where_it_can_make_no_view(self):
        self.program(self.tmp / "bin/id", "echo 0")
        self.program(self.tmp / "bin/unshare", "echo 'unshare: unshare failed: Operation not permitted' >&2; exit 1")
        self.assertRegex(self.run_it("edge.sh", "stop", code=2), "cannot here, .*Operation not permitted\n$")
        self.assertEqual(list(self.e2e.glob("pids")), [])

    def test_the_folder_may_be_named_with_a_slash_at_its_end(self):
        for script in (("server.sh", "stop", "b"), ("down.sh",)):
            self.run_it("server.sh", "start", "b")
            app = self.runs("b")["made-up-app"]
            self.run_it(*script, WEFT_E2E=f"{self.e2e}/")
            end = time.monotonic() + 60
            while "made-up-app" in self.runs("b") and time.monotonic() < end:
                time.sleep(0.05)
            self.assertNotIn(app, self.runs("b").values(), f"{script} left the made-up app running")

    def test_an_address_something_else_listens_on_is_refused(self):
        with socket.create_server(("127.0.0.2", int(self.port))):
            said = self.run_it("server.sh", "start", "b", code=1)
        self.assertIn(f"something else listens on 127.0.0.2:{self.port}", said)
        self.assertEqual(self.runs("b"), {})
        with socket.create_server(("127.0.0.2", int(self.tls))):
            self.run_it("server.sh", "start", "b")
            said = self.run_it("server.sh", "start", "b", code=1, WEFT_E2E_HTTPS="1")
        self.assertIn(f"something else listens on 127.0.0.2:{self.tls}", said)

    def test_an_agent_whose_command_line_reads_empty_has_not_ended(self):
        (self.fake / "nameless").write_text(NAMELESS)
        for look in ("look-1", "look-2"):
            os.mkfifo(self.fake / look)
        # Nothing else finds one that was given up while it had no name.
        self.addCleanup(lambda: os.kill(int((self.e2e / "agent-b.pid").read_text()), signal.SIGKILL))
        self.assertIn("up: srv_b", self.run_it("server.sh", "start", "b"))
        self.assertEqual(list(self.fake.glob("look-*")), [], "it was looked at while it had no name")

    def test_a_server_that_does_not_come_is_an_error_that_says_why(self):
        # The agent before it is online still, for a minute.
        (self.fake / "seen-srv_b").write_text("1")
        (self.fake / "cut-off").touch()
        script = self.tree / "tools/e2e/server.sh"
        whole = script.read_text()
        self.assertEqual(whole.count("\nWAIT=30\n"), 1)
        script.write_text(whole.replace("WAIT=30", "WAIT=1"))
        said = self.run_it("server.sh", "start", "b", code=1)
        self.assertRegex(said, "(?s)the agent's last words.*srv_b did not come online within 1 seconds")
        script.write_text(whole)
        (self.fake / "ends").touch()
        said = self.run_it("server.sh", "start", "b", code=1)
        self.assertRegex(said, "(?s)the agent's last words.*the agent of srv_b ended")
        (self.fake / "ends").unlink()
        (self.fake / "cut-off").unlink()
        self.run_it("server.sh", "start", "b")
        os.kill(self.runs("b")["weft-agent"], signal.SIGKILL)
        self.run_it("server.sh", "stop", "b")
        self.stack.shutdown()
        self.stack.server_close()
        self.assertIn("tools/e2e/up.sh", self.run_it("server.sh", "start", "b", code=1))
        self.run_it("server.sh", "start", "a", code=2)


class SideBySide(unittest.TestSuite):
    """Every test at the same time: each has a tree and ports of its own, and mostly waits."""

    def run(self, result, debug=False):
        with ThreadPoolExecutor(8) as pool:
            list(pool.map(lambda test: test.run(result), self))
        return result


def load_tests(loader, _tests, _pattern):
    return SideBySide(loader.loadTestsFromTestCase(Server))


if __name__ == "__main__":
    unittest.main()
