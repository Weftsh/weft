#!/usr/bin/env python3
"""tools/e2e/stripe.mjs gives no id twice, also after it was started again: the control plane's database outlives it, and
takes an event whose id it holds for one already handled. Run by `cargo xtask check` and by hand. On ports of its own."""

import http.client
import http.server
import json
import os
import re
import subprocess
import threading
import unittest
from pathlib import Path
from urllib.parse import urlencode

STRIPE = Path(__file__).resolve().parents[1] / "e2e/stripe.mjs"
ID = re.compile(r"\b[a-z]+_test_\w+")


class Webhook(http.server.BaseHTTPRequestHandler):
    """Weft's side: takes every event and keeps it."""

    def do_POST(self):
        self.server.events.append(json.loads(self.rfile.read(int(self.headers["content-length"]))))
        self.send_response(200)
        self.send_header("content-length", "0")
        self.end_headers()

    def log_message(self, *_):
        pass


class Stripe(unittest.TestCase):
    def setUp(self):
        self.webhook = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Webhook)
        self.addCleanup(self.webhook.server_close)
        threading.Thread(target=self.webhook.serve_forever, daemon=True).start()
        self.addCleanup(self.webhook.shutdown)

    def ask(self, port, method, path, form=None):
        connection = http.client.HTTPConnection("127.0.0.1", port, timeout=20)
        self.addCleanup(connection.close)
        connection.request(method, path, form and urlencode(form),
                           {"authorization": "Bearer sk_test_e2e", "stripe-version": "2025-03-31.basil"})
        answer = connection.getresponse()
        return answer.status, answer.read().decode()

    def a_payment(self):
        """Starts the stand-in, pays at a checkout and stops it: the events it sent, and every id it gave."""
        self.webhook.events = []
        to = f"http://127.0.0.1:{self.webhook.server_port}/"
        with subprocess.Popen(["node", STRIPE, "0", to], stdout=subprocess.PIPE, text=True,
                              env={**os.environ, "STRIPE_WEBHOOK_SECRET": "whsec_made_up"}) as running:
            try:
                port = int(re.search(r"on http://127\.0\.0\.1:(\d+)", running.stdout.readline())[1])
                _, endpoints = self.ask(port, "GET", "/v1/webhook_endpoints")
                status, session = self.ask(port, "POST", "/v1/checkout/sessions", {
                    "mode": "subscription", "line_items[0][price]": "price_weft_plan", "success_url": "http://weft.test/"})
                self.assertEqual(status, 200, session)
                # Its events are sent before it answers.
                self.assertEqual(self.ask(port, "POST", f"/c/pay/{json.loads(session)['id']}")[0], 303)
            finally:
                running.kill()
        return self.webhook.events, set(ID.findall(endpoints + session + json.dumps(self.webhook.events)))

    def test_no_id_comes_back_after_a_restart(self):
        first, ids = self.a_payment()
        second, later = self.a_payment()
        for what, of in {"event": lambda e: e["id"], "customer": lambda e: e["data"]["object"]["customer"]}.items():
            with self.subTest(what):
                self.assertEqual({of(e) for e in first} & {of(e) for e in second}, set())
        self.assertEqual(ids & later, set())
        self.assertEqual(len(first), 3)
        self.assertLessEqual({"cs", "cus", "evt", "in", "si", "sub", "we"}, {one.split("_")[0] for one in ids})
        for one in ids | later:
            self.assertRegex(one, r"^[a-z]+_test_\d+$", "tools/walk/normalise.mjs knows an id by its digits")


if __name__ == "__main__":
    unittest.main()
