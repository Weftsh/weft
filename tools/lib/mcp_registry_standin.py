"""A stand-in for the official MCP registry, for mcp-registry_test.sh: it signs in who signed the time with the key it
knows, and keeps each version once. It answers as the registry does, whose answers were read on 2026-12-29.

  mcp_registry_standin.py <folder>   the folder holds public.pem and what a test sets; `port` and `asked` are written there
"""

import datetime
import http.server
import json
import pathlib
import subprocess
import sys

HERE = pathlib.Path(sys.argv[1])
SERVER = "/v0.1/servers/sh.weft%2Fweft/versions/"


def signed(ask):
    """Whether weft.sh's key signed this time, and the time is now."""
    (HERE / "time").write_text(ask["timestamp"])
    (HERE / "sig").write_bytes(bytes.fromhex(ask["signed_timestamp"]))
    check = ["openssl", "pkeyutl", "-verify", "-pubin", "-inkey", HERE / "public.pem", "-rawin"]
    good = subprocess.run([*check, "-in", HERE / "time", "-sigfile", HERE / "sig"], capture_output=True, check=False)
    at = datetime.datetime.strptime(ask["timestamp"], "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=datetime.timezone.utc)
    late = abs((datetime.datetime.now(datetime.timezone.utc) - at).total_seconds())
    return ask["domain"] == "weft.sh" and good.returncode == 0 and late < 15


class Registry(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def answer(self, status, body):
        with (HERE / "asked").open("a") as asked:
            asked.write(f"{self.command} {self.path} {status}\n")
        said = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("content-length", str(len(said)))
        self.end_headers()
        self.wfile.write(said)

    def refuse(self, status, why):
        self.answer(status, {"title": "Refused", "status": status, "detail": why})

    def do_GET(self):
        version = self.path[len(SERVER) :]
        if (HERE / "shut").exists():
            self.refuse(403, "not from there")
        elif self.path.startswith(SERVER) and (HERE / f"has-{version}").exists():
            self.answer(200, {"server": {"version": version}})
        else:
            self.refuse(404, "Server not found")

    def do_POST(self):
        ask = json.loads(self.rfile.read(int(self.headers["content-length"])))
        if self.path == "/v0.1/validate":
            issues = [] if ask["version"][0].isdigit() else [{"path": "version", "message": "not a version"}]
            self.answer(200, {"valid": not issues, "issues": issues})
        elif self.path == "/v0.1/auth/dns":
            if signed(ask):
                self.answer(200, {"registry_token": "made-up-token", "expires_at": 0})
            else:
                self.refuse(401, "signature verification failed")
        elif self.headers["authorization"] != "Bearer made-up-token":
            self.refuse(401, "Invalid or expired Registry JWT token")
        elif (HERE / "refuses").exists():
            self.refuse(403, "You do not have permission to publish this server")
        elif (HERE / f"has-{ask['version']}").exists():
            self.refuse(400, "invalid version: cannot publish duplicate version")
        else:
            (HERE / f"has-{ask['version']}").write_text(json.dumps(ask))
            # Kept, and the answer lost on its way.
            if (HERE / "loses").exists():
                self.refuse(504, "gateway timeout")
            else:
                self.answer(200, {"server": ask})


with http.server.HTTPServer(("127.0.0.1", 0), Registry) as server:
    (HERE / "port.new").write_text(str(server.server_port))
    (HERE / "port.new").rename(HERE / "port")
    server.serve_forever()
