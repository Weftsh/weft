#!/usr/bin/env python3
"""tools/e2e/as-server.mjs, which calls the agent API as a server does. Run by `cargo xtask check` and by hand, against a
small server of its own that writes down what came."""

import base64
import hashlib
import os
import re
import shutil
import socket
import subprocess
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "tools/e2e/as-server.mjs"
KEY = "wse1.made-up"

# One call and what signs it: `one_call_has_one_signature` in crates/adapters/crypto/src/call_key.rs holds the control
# plane's side to the same. What is signed changed there: change as-server.mjs with it, then both tests.
AT = 1_700_000_000_000
SECRET = bytes(range(32))
PATH = "/v1/agent/routes?server=srv_a&after=a%20b"
BODY = b'{"server":"srv_a"}'
PUBLIC = "ed25519:a89a69c5951b68fd45644a09312ce4ed3cfbc4832a184e331b4a6656d821c006"
SIGNED = f"{AT}.8RbAH15dlYm-gWPiCROX9oVqNDipqsUbp4QBy_STx3DH1tX0m_9ebtOMyzm0T5dNgiHeMxVuuVIc47qWDYG-DQ"


class AsServer(unittest.TestCase):
    def setUp(self):
        self.folder = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.folder, ignore_errors=True)
        (self.folder / "key").write_text(f"{KEY}\n")
        self.came = came = []
        self.status = 200

        class Answers(BaseHTTPRequestHandler):
            def answer(this):
                body = this.rfile.read(int(this.headers.get("content-length", 0)))
                came.append((this.command, this.path, dict(this.headers), body))
                this.send_response(self.status)
                this.end_headers()
                this.wfile.write(b'{"said":"hello"}')

            do_GET = do_POST = answer

            def log_message(this, *_):
                pass

        server = HTTPServer(("127.0.0.1", 0), Answers)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.url = f"http://127.0.0.1:{server.server_port}"

    def call(self, *args, node=(), **env):
        env = {"PATH": os.environ["PATH"], "WEFT_API_URL": self.url} | env
        return subprocess.run(
            ["node", *node, SCRIPT, self.folder, *args], env=env, capture_output=True, text=True, timeout=60
        )

    def body(self):
        (self.folder / "body.json").write_bytes(BODY)
        return self.folder / "body.json"

    def test_a_call_is_sent_signed_and_the_next_with_the_same_key(self):
        first = self.call("POST", PATH, self.body())
        self.assertEqual((first.returncode, first.stdout), (0, '200\n{"said":"hello"}\n'), first.stderr)
        self.assertEqual(self.call("GET", "/v1/agent/routes").returncode, 0)
        (method, path, headers, body), (second, *_, nothing) = self.came
        self.assertEqual((method, path, body), ("POST", PATH, BODY))
        self.assertEqual((second, nothing), ("GET", b""))
        self.assertEqual(headers["authorization"], f"Bearer {KEY}")
        self.assertRegex(headers["x-weft-call-key"], "^ed25519:[0-9a-f]{64}$")
        self.assertRegex(headers["x-weft-call-signature"], "^[0-9]{13}[.][A-Za-z0-9_-]{86}$")
        self.assertEqual(self.came[1][2]["x-weft-call-key"], headers["x-weft-call-key"])

    def test_the_key_pair_is_its_owners_alone_and_no_key_is_printed(self):
        said = self.call("GET", "/v1/agent/routes")
        pair = self.folder / "call-key.pem"
        self.assertEqual(pair.stat().st_mode & 0o777, 0o600)
        self.assertEqual(sorted(file.name for file in self.folder.iterdir()), ["call-key.pem", "key"])
        for secret in [KEY, pair.read_text().splitlines()[1]]:
            self.assertNotIn(secret, said.stdout + said.stderr)

    def test_one_call_has_one_signature(self):
        # The key pair the agent derives from SECRET, as PKCS #8 writes an Ed25519 seed (RFC 8410).
        seed = hashlib.sha256(b"weft agent call v1" + SECRET).digest()
        der = base64.b64encode(bytes.fromhex("302e020100300506032b657004220420") + seed).decode()
        kind = "PRIVATE KEY"
        (self.folder / "call-key.pem").write_text(f"-----BEGIN {kind}-----\n{der}\n-----END {kind}-----\n")
        said = self.call("post", PATH, self.body(), node=["--import", f"data:text/javascript,Date.now=()=>{AT}"])
        self.assertEqual(said.returncode, 0, said.stderr)
        [(_, _, headers, _)] = self.came
        self.assertEqual((headers["x-weft-call-key"], headers["x-weft-call-signature"]), (PUBLIC, SIGNED))

    def test_a_refusal_is_an_answer_and_silence_is_none(self):
        self.status = 401
        refused = self.call("GET", "/v1/agent/routes")
        self.assertEqual((refused.returncode, refused.stdout), (0, '401\n{"said":"hello"}\n'))
        # Bound and not listening: nobody answers there, and nobody else can take the port meanwhile.
        with socket.socket() as mute:
            mute.bind(("127.0.0.1", 0))
            port = mute.getsockname()[1]
            silent = self.call("GET", "/v1/agent/routes", WEFT_API_URL=f"http://127.0.0.1:{port}")
        self.assertEqual((silent.returncode, silent.stdout), (1, ""))
        self.assertIn(f"no answer from http://127.0.0.1:{port}: ", silent.stderr)

    def test_a_proxy_is_not_asked(self):
        proxy = "http://127.0.0.1:1"
        names = ["HTTP_PROXY", "http_proxy", "ALL_PROXY"]
        said = self.call("GET", "/v1/agent/routes", NODE_USE_ENV_PROXY="1", **dict.fromkeys(names, proxy))
        self.assertEqual((said.returncode, len(self.came)), (0, 1), said.stderr)

    def test_without_the_servers_key_it_says_how_to_get_one(self):
        (self.folder / "key").unlink()
        said = self.call("GET", "/v1/agent/routes")
        self.assertEqual((said.returncode, said.stdout, self.came), (2, "", []))
        self.assertIn("weft servers install-script <server>", said.stderr)
        self.assertIn("/stand-in/servers/<n>/user-data", said.stderr)
        self.assertEqual(list(self.folder.iterdir()), [])

    def test_a_call_without_a_path_is_told_how(self):
        for args in [[], ["GET"], ["GET", "v1/agent/routes"]]:
            with self.subTest(args=args):
                said = self.call(*args)
                self.assertEqual((said.returncode, self.came), (2, []))
                self.assertRegex(said.stderr, re.escape("<folder> <METHOD> </path?query> [<body file>]"))

    def test_a_call_that_cannot_be_built_ends_as_one_not_asked_rightly(self):
        # 1 is "no answer came", and it is also what node ends with after a throw that nobody catches.
        key, pair = self.folder / "key", self.folder / "call-key.pem"
        two_lines, no_pair = f"{KEY}\n{KEY}-again\n", "made-up, and no key pair\n"
        for name, args, files, about in [
            ("a space in the path", ["GET", "/v1/x?a=b c"], {}, "path"),
            ("a space in the method", ["GE T", PATH], {}, "GE T"),
            ("a key of two lines", ["GET", PATH], {key: two_lines}, str(key)),
            ("a key no header can hold", ["GET", PATH], {key: f"{KEY}\u2026"}, "authorization"),
            ("a pair that is none", ["GET", PATH], {pair: no_pair}, str(pair)),
            ("an empty pair", ["GET", PATH], {pair: ""}, str(pair)),
        ]:
            with self.subTest(name):
                pair.unlink(missing_ok=True)
                for file, text in ({key: f"{KEY}\n"} | files).items():
                    file.write_text(text)
                said = self.call(*args)
                self.assertEqual((said.returncode, said.stdout, self.came), (2, "", []), said.stderr)
                self.assertIn(about, said.stderr)
                self.assertNotRegex(said.stderr, r"(?m)^\s+at |^Node[.]js v")
                for secret in filter(None, [KEY, *(pair.read_text() if pair.exists() else "").split("\n")]):
                    self.assertNotIn(secret, said.stderr)


if __name__ == "__main__":
    unittest.main()
