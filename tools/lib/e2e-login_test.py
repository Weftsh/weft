#!/usr/bin/env python3
"""tools/e2e/login.mjs, which signs anyone in on the test stack with no browser. Run by `cargo xtask check` and by hand,
against a made-up `weft` and a made-up control plane and GitHub on ports of its own: a stack that is up is not asked."""

import json
import os
import shutil
import socket
import subprocess
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlencode, urlsplit

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "tools/e2e/login.mjs"
TOKEN = "made-up-token"
REFUSED = "error: stranger is not a member of this team: a member can add them with `weft members add stranger`"

# `weft login --no-browser` as far as the script sees it: it says where to sign in, waits for the browser to come back, and
# keeps the token, or says who is no member. What it was started with is written down beside it.
CLI = f"""#!/usr/bin/env python3
import json, os, sys
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

Path(__file__).with_name("asked").write_text(json.dumps([sys.argv[1:], os.environ["WEFT_TOKEN"]]))
came = []

class Back(BaseHTTPRequestHandler):
    def do_GET(self):
        came.append(parse_qs(urlsplit(self.path).query))
        self.send_response(200)
        self.end_headers()

    def log_message(self, *_):
        pass

server = HTTPServer(("127.0.0.1", 0), Back)
print(f"Sign in with GitHub at:\\n  {{os.environ['WEFT_API_URL']}}/v1/auth/cli?port={{server.server_port}}", flush=True)
server.handle_request()
if "code" not in came[0]:
    sys.exit({REFUSED!r})
kept = Path(os.environ["WEFT_CONFIG_DIR"])
kept.mkdir(parents=True)
(kept / "credentials.json").write_text(json.dumps({{"tokens": {{os.environ["WEFT_API_URL"]: {TOKEN!r}}}}}))
print("Signed in as", came[0]["login"][0])
"""


class Stack(BaseHTTPRequestHandler):
    """The control plane and GitHub's stand-in in one: both sign-ins of `weft login` go through GitHub's page."""

    def do_GET(self):
        at = urlsplit(self.path)
        asked = {name: values[0] for name, values in parse_qs(at.query).items()}
        if at.path == "/healthz":
            return self.say(self.server.health, "")
        if at.path == "/v1/auth/cli":
            return self.to_github(f"/signed-in?port={asked['port']}")
        if at.path == "/login/oauth/authorize":
            back = asked["redirect_uri"].replace("&", "&amp;")
            return self.say(200, f'<form action="/login/oauth/approve"><input name="redirect_uri" value="{back}"></form>')
        if at.path == "/login/oauth/approve":
            self.server.logins.append(asked["login"])
            return self.on_to(f"{asked['redirect_uri']}&{urlencode({'login': asked['login']})}")
        if at.path == "/signed-in":
            field = f'<input name="port" value="{asked["port"]}">'
            return self.say(200, f'<form method="post" action="/v1/auth/cli">{field}<button>Sign the CLI in</button></form>')
        if at.path == "/confirmed" and asked["login"] == "lost":
            return self.say(500, "it broke here")
        if at.path == "/confirmed":
            answer = {"login": asked["login"]} | ({"code": "made-up"} if asked["login"] == "mona" else {})
            return self.on_to(f"http://127.0.0.1:{asked['port']}/callback?{urlencode(answer)}")
        return self.say(404, "")

    def do_POST(self):
        # In chunks, as node sends a form whose length it was not told.
        form = b""
        while size := int(self.rfile.readline(), 16):
            form += self.rfile.read(size)
            self.rfile.readline()
        self.rfile.readline()
        sent = parse_qs(form.decode())
        self.to_github(f"/confirmed?port={sent['port'][0]}")

    def to_github(self, back):
        here = f"http://127.0.0.1:{self.server.server_port}"
        self.on_to(f"{here}/login/oauth/authorize?{urlencode({'redirect_uri': here + back})}")

    def on_to(self, where):
        self.send_response(303)
        self.send_header("location", where)
        self.end_headers()

    def say(self, status, text):
        self.send_response(status)
        self.end_headers()
        self.wfile.write(text.encode())

    def log_message(self, *_):
        pass


class Login(unittest.TestCase):
    def setUp(self):
        self.folder = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.folder, ignore_errors=True)
        self.stack = HTTPServer(("127.0.0.1", 0), Stack)
        self.stack.logins, self.stack.health = [], 200
        threading.Thread(target=self.stack.serve_forever, args=(0.01,), daemon=True).start()
        self.addCleanup(self.stack.server_close)
        self.addCleanup(self.stack.shutdown)
        self.url = f"http://127.0.0.1:{self.stack.server_port}"
        self.cli = self.program("debug")

    def program(self, profile):
        cli = self.folder / "tree/target" / profile / "weft"
        cli.parent.mkdir(parents=True)
        cli.write_text(CLI)
        cli.chmod(0o755)
        return cli

    def login(self, *args, **env):
        env = {
            "PATH": os.environ["PATH"],
            "WALK_TREE": str(self.folder / "tree"),
            "WALK_CP": self.url,
            "WALK_GITHUB": self.url,
            "WEFT_E2E": str(self.folder / "e2e"),
            # As after `source tools/e2e/env.sh`.
            "WEFT_TOKEN": "the-operators",
        } | env
        return subprocess.run(["node", SCRIPT, *args], env=env, capture_output=True, text=True, timeout=60)

    def test_it_signs_them_in_and_prints_the_folder_alone(self):
        said = self.login("mona")
        kept = self.folder / "e2e/walk/config-mona"
        self.assertEqual((said.returncode, said.stdout), (0, f"{kept}\n"), said.stderr)
        self.assertEqual(json.loads((kept / "credentials.json").read_text()), {"tokens": {self.url: TOKEN}})
        self.assertNotIn(TOKEN, said.stdout + said.stderr)
        # Asked who they are twice, as `weft login` does (decision 0013), and never with the operator's token.
        self.assertEqual(self.stack.logins, ["mona", "mona"])
        self.assertEqual(json.loads(self.cli.with_name("asked").read_text()), [["login", "--no-browser"], ""])

    def test_the_program_is_the_profiles(self):
        release = self.program("release")
        self.assertEqual(self.login("mona", WEFT_E2E_PROFILE="release").returncode, 0)
        self.assertTrue(release.with_name("asked").exists())
        self.assertFalse(self.cli.with_name("asked").exists())

    def test_a_login_that_may_not_sign_in_ends_with_what_the_cli_said(self):
        said = self.login("stranger")
        self.assertEqual((said.returncode, said.stdout), (1, ""))
        self.assertIn(REFUSED, said.stderr)

    def test_a_sign_in_that_does_not_come_back_to_the_cli_is_not_waited_for(self):
        """The CLI waits ten minutes for its browser."""
        said = self.login("lost")
        self.assertEqual((said.returncode, said.stdout), (1, ""))
        self.assertIn("it broke here", said.stderr)

    def test_no_login_or_one_that_is_none_is_told_how(self):
        for args in [[], ["--help"], ["../mona"], ["mona", "octocat"]]:
            with self.subTest(args=args):
                said = self.login(*args)
                self.assertEqual((said.returncode, said.stdout, self.stack.logins), (2, "", []))
                self.assertIn("node tools/e2e/login.mjs <login>", said.stderr)

    def test_without_the_program_it_says_how_to_build_it(self):
        said = self.login("mona", WEFT_E2E_PROFILE="nowhere")
        self.assertEqual((said.returncode, said.stdout), (2, ""))
        self.assertIn(f"{self.folder}/tree/target/nowhere/weft", said.stderr)

    def test_no_stack_that_answers_is_waited_for_three_seconds_and_no_longer(self):
        """By what the program says, not by the clock here: that one holds the start of node too, which took a busy Mac
        some three seconds more (issue 1739). A port nobody listens on refuses on a Mac as on Linux; a socket that is
        bound and not listening need not."""
        shut = "http://127.0.0.1:1"
        with socket.create_server(("127.0.0.1", 0)) as mute:
            # It takes a call and never answers it.
            mute_at = f"http://127.0.0.1:{mute.getsockname()[1]}"
            for silent, why, env in [
                (shut, "ECONNREFUSED", {"WALK_CP": shut}),
                (shut, "ECONNREFUSED", {"WALK_GITHUB": shut}),
                (mute_at, "took longer than 3000 ms", {"WALK_CP": mute_at}),
                (mute_at, "took longer than 3000 ms", {"WALK_CP": mute_at, "WALK_PATIENCE": "9"}),
            ]:
                with self.subTest(env=env):
                    said = self.login("mona", **env)
                    self.assertEqual((said.returncode, said.stdout), (2, ""))
                    self.assertIn(silent, said.stderr)
                    self.assertIn(why, said.stderr)
                    self.assertIn("tools/factory/stack.sh up", said.stderr)

    def test_a_control_plane_that_is_not_well_is_no_stack(self):
        self.stack.health = 503
        said = self.login("mona")
        self.assertEqual((said.returncode, self.stack.logins), (2, []))
        self.assertIn("503", said.stderr)


if __name__ == "__main__":
    unittest.main()
