#!/usr/bin/env python3
"""tools/bench/turnaround.py asks for a project at the address the control plane says it has, and says what it got when it
gives up. Run by `cargo xtask check` and by hand, with a stand-in for `$W` and a router of its own."""

import os
import subprocess
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[2] / "tools/bench/turnaround.py"
ADDRESS = "site-k3vq9x2m" + ".weft.localhost"
WEFT = f"""#!/usr/bin/env bash
case "$*" in
  "--json projects get site") echo '{{"name": "site", "url": "https://{ADDRESS}"}}' ;;
  "--json projects get "*) echo "no project named $4" >&2; exit 5 ;;
  "deployments list site --json") echo '[{{"status": "ready"}}]' ;;
esac
"""


class Router(BaseHTTPRequestHandler):
    def do_GET(self):
        found = self.headers["Host"] == ADDRESS and self.path == "/"
        self.send_response(200 if found else 404)
        self.end_headers()
        self.wfile.write(b"site v1" if found else b"")

    def do_POST(self):
        """The control plane, in the same place: it says what it was asked, and with what."""
        self.rfile.read(int(self.headers["Content-Length"]))
        self.server.asked.append((self.path, self.headers))
        self.send_response(200 if self.path.startswith("/v1/projects/site/") else 404)
        self.send_header("Server-Timing", 'total;dur=351.2, db;dur=349.0;desc="5 statements"')
        self.end_headers()
        self.wfile.write(b"{}")

    def log_message(self, *_):
        pass


class Turnaround(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.weft = Path(folder.name) / "weft"
        self.weft.write_text(WEFT)
        self.weft.chmod(0o755)
        router = HTTPServer(("127.0.0.1", 0), Router)
        self.asked = router.asked = []
        self.addCleanup(router.server_close)
        threading.Thread(target=router.serve_forever, args=(0.02,), daemon=True).start()
        self.addCleanup(router.shutdown)
        self.router = f"http://127.0.0.1:{router.server_port}"

    def turnaround(self, *args, limit="0.1", **more):
        env = {**os.environ, "W": str(self.weft), "ROUTER": self.router, "LIMIT": limit, **more}
        return subprocess.run(
            ["python3", "-B", SCRIPT, *args], capture_output=True, text=True, env=env, timeout=60
        )

    def test_a_project_is_asked_for_at_its_address(self):
        for args in (["deploy", "site", "site v1"], ["switch", "site", "site v1", "--", "rollback", "site"]):
            ran = self.turnaround(*args, limit="20")
            self.assertEqual((ran.returncode, ran.stderr), (0, ""), args)
            self.assertRegex(ran.stdout, r"served at \d+\.\d+ s")

    def test_a_call_says_what_the_control_plane_took_as_the_cli_and_as_the_dashboard(self):
        said = r"answered in \d+\.\d+ s \(total;dur=351\.2, .*\), served at \d+\.\d+ s"
        for args, path in (
            (["deploy"], "deployments"),
            (["promote", "dpl_1"], "deployments/dpl_1/promote"),
            (["rollback"], "rollback"),
        ):
            for who in ({"WEFT_TOKEN": "made-up", "SESSION": ""}, {"SESSION": "made-up"}):
                ran = self.turnaround(
                    "call", "site", "site v1", "--", *args, limit="20", WEFT_API_URL=self.router, **who
                )
                self.assertEqual((ran.returncode, ran.stderr), (0, ""), args)
                self.assertRegex(ran.stdout, said)
                asked, headers = self.asked.pop()
                self.assertEqual(asked, f"/v1/projects/site/{path}")
                sent = {name for name in ("Authorization", "Cookie", "Origin", "Idempotency-Key") if name in headers}
                by_browser = {"Cookie", "Origin", "Idempotency-Key"}
                self.assertEqual(sent, by_browser if who["SESSION"] else {"Authorization"})

    def test_a_promote_of_no_deployment_is_not_made(self):
        ran = self.turnaround("call", "site", "site v1", "--", "promote")
        self.assertEqual((ran.returncode, self.asked), (2, []))

    def test_giving_up_says_what_the_router_answered(self):
        for args, status in (
            (["deploy", "site", "site v1", "/nowhere"], 404),
            (["switch", "site", "site v2", "--", "rollback", "site"], 200),
            (["logs", "site", "/nowhere"], 404),
        ):
            ran = self.turnaround(*args)
            self.assertEqual((ran.returncode, ran.stderr), (1, ""), args)
            self.assertIn(f"{status} at {ADDRESS}", ran.stdout)

    def test_a_project_there_is_none_of(self):
        ran = self.turnaround("deploy", "nothing", "site v1")
        self.assertEqual((ran.returncode, ran.stdout), (1, ""))
        self.assertIn("no project named nothing", ran.stderr)


if __name__ == "__main__":
    unittest.main()
