#!/usr/bin/env python3
"""tools/e2e/cloud.mjs keeps what it made in the file it is given, so that a stack started again finds the servers and
addresses its database knows. Run by `cargo xtask check` and by hand. On ports of its own."""

import http.client
import json
import os
import shutil
import subprocess
import tempfile
import time
import unittest
from pathlib import Path

CLOUD = Path(__file__).resolve().parents[1] / "e2e/cloud.mjs"
SERVER = {"name": "weft-1", "location": "fsn1", "labels": {"weft": "1"}, "user_data": "the agent's token"}


class Cloud(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp, ignore_errors=True)
        self.file, self.running = self.tmp / "cloud.json", None
        self.addCleanup(self.stop)

    def start(self, *file, **env):
        self.stop()
        self.running = subprocess.Popen(["node", CLOUD, "0", *file], stdout=subprocess.PIPE, text=True, env=os.environ | env)
        self.port = int(self.running.stdout.readline().rsplit(":", 1)[1])

    def stop(self):
        """At once, as a program that is killed: whatever is not in the file by now is lost."""
        if self.running:
            self.running.kill()
            self.running.communicate()

    def ask(self, method, path, body=None, token="e2e"):
        """The status and what was answered, or None when the answer never came."""
        connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=60)
        try:
            connection.request(method, path, body and json.dumps(body), {"authorization": f"Bearer {token}"})
            answer = connection.getresponse()
            said = answer.read()
            return answer.status, json.loads(said) if said else None
        except (http.client.RemoteDisconnected, ConnectionResetError):
            return None
        finally:
            connection.close()

    def names(self, path, what, **more):
        return [one.get("name", one.get("label")) for one in self.ask("GET", path, **more)[1][what]]

    def test_an_address_is_assigned_to_a_server_after_a_restart(self):
        self.start(self.file)
        server = self.ask("POST", "/v1/servers", SERVER)[1]["server"]["id"]
        address = self.ask("POST", "/v1/floating_ips", {"home_location": "fsn1"})[1]["floating_ip"]["id"]
        self.start(self.file)
        self.assertEqual(self.ask("POST", f"/v1/floating_ips/{address}/actions/assign", {"server": server})[0], 201)
        self.start(self.file)
        self.assertEqual(self.ask("GET", f"/v1/floating_ips/{address}")[1]["floating_ip"]["server"], server)
        self.assertGreater(self.ask("POST", "/v1/servers", SERVER)[1]["server"]["id"], address)
        self.assertEqual(self.ask("GET", "/v1/servers", token="another")[1]["servers"], [])
        self.assertEqual(self.file.stat().st_mode & 0o777, 0o600)

    def test_a_server_whose_answer_was_lost_is_kept(self):
        made = {"/v1/servers": ("servers", SERVER), "/v2/droplets": ("droplets", {"name": "weft-1", "region": "fra1"}),
                "/v2/instances": ("instances", {"label": "weft-1", "region": "fra"})}
        for path, (what, body) in made.items():
            with self.subTest(path):
                self.start(self.file)
                self.ask("POST", "/stand-in/next", {"create": "lost"})
                self.assertIsNone(self.ask("POST", path, body))
                self.start(self.file)
                self.assertEqual(self.names(path, what), ["weft-1"])

    def test_what_was_deleted_stays_so_though_the_answer_has_no_body(self):
        self.start(self.file)
        droplet = self.ask("POST", "/v2/droplets", {"name": "weft-1", "region": "fra1"})[1]["droplet"]["id"]
        instance = self.ask("POST", "/v2/instances", {"label": "weft-1", "region": "fra"})[1]["instance"]["id"]
        address = self.ask("POST", "/v1/floating_ips", {"home_location": "fsn1"})[1]["floating_ip"]["id"]
        lists = {"/v2/droplets": droplet, "/v2/instances": instance, "/v1/floating_ips": address}
        for path, made in lists.items():
            with self.subTest(path):
                self.start(self.file)
                self.assertEqual(self.ask("DELETE", f"{path}/{made}"), (204, None))
                self.start(self.file)
                self.assertEqual(self.ask("GET", path)[1][path.rsplit("/", 1)[1]], [])

    def test_a_file_others_could_read_is_theirs_no_more(self):
        self.start(self.file)
        self.file.chmod(0o644)
        self.start(self.file)
        self.assertEqual(self.file.stat().st_mode & 0o777, 0o600)

    def test_without_a_file_nothing_is_kept(self):
        self.start()
        self.assertEqual(self.ask("POST", "/v1/servers", SERVER)[0], 201)
        self.start()
        self.assertEqual(self.ask("GET", "/v1/servers")[1]["servers"], [])

    def test_writes_down_when_it_led_an_address_to_which_server(self):
        """With an `ip` of the test's own, which fails when it is told to. tools/lib/edge_requests.py reads the file."""
        routes, ip = self.tmp / "routes", self.tmp / "ip"
        ip.write_text(f'#!/bin/sh\necho "$@" >> "{self.tmp}/ran"\n[ ! -e "{self.tmp}/fails" ]\n')
        ip.chmod(0o755)
        self.start(PATH=f"{self.tmp}:{os.environ['PATH']}", WEFT_E2E_CLOUD_ROUTES=str(routes))
        made = [self.ask("POST", "/v1/servers", SERVER)[1]["server"] for _ in range(2)]
        address = self.ask("POST", "/v1/floating_ips", {"home_location": "fsn1"})[1]["floating_ip"]
        before = time.time_ns() // 1_000_000
        for server in made:
            self.assertEqual(self.ask("POST", f"/v1/floating_ips/{address['id']}/actions/assign", {"server": server["id"]})[0], 201)
        after = time.time_ns() // 1_000_000
        wrote = [line.split(" ") for line in routes.read_text().splitlines()]
        self.assertEqual([int(server) for _, server in wrote], [server["id"] for server in made])
        self.assertTrue(before <= int(wrote[0][0]) <= int(wrote[1][0]) <= after, wrote)
        to = [server["public_net"]["ipv4"]["ip"] for server in made]
        self.assertEqual((self.tmp / "ran").read_text(), "".join(f"route replace {address['ip']}/32 via {at}\n" for at in to))
        (self.tmp / "fails").touch()
        self.ask("POST", f"/v1/floating_ips/{address['id']}/actions/assign", {"server": made[0]["id"]})
        self.assertEqual(len(routes.read_text().splitlines()), 2, "a route that was not set is not written")


if __name__ == "__main__":
    unittest.main()
