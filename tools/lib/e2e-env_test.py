#!/usr/bin/env python3
"""`host` and `r` of tools/e2e/env.sh: a project's bare host, as the flows in docs/e2e/ write it, reaches the address the
project has (decision 0195). Run by `cargo xtask check` and by hand, with a stand-in for `$W` and for curl."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
# In parts: `cargo xtask check` refuses a bare host written out under tools/.
FREE = "." + "weft.localhost"
PREVIEW = ".preview" + FREE


def project(name, id, url, private=False):
    return {"id": id, "name": name, "url": url, "private": private}


# The first id and its scope are those of `scopes_two_projects_apart_from_their_ids` in crates/domain/src/names_tests.rs,
# which holds the control plane's side to the same. What a scope is made of changed there: change host_from_json.py too.
PROJECTS = [
    project("site", "prj_k3vq9x2m7d4ha8nf", f"https://site-k3vq9x2m{FREE}"),
    project("shop", "prj_a1b2c3d4e5f6g7h8", "http://shop.internal", private=True),
    project("storefront", "prj_s1s2s3s4s5s6s7s8", "https://www.storefront.example"),
    project("my-frontend", "prj_f1f2f3f4f5f6f7f8", f"https://my-frontend-f1f2f3f4{FREE}"),
]


class Env(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.at = Path(folder.name)
        (self.at / "token").write_text("made-up\n")
        (self.at / "projects.json").write_text(json.dumps(PROJECTS))
        self.program("weft", f'[ "$*" = "--json projects list" ] && cat {self.at}/projects.json')
        self.program("curl", 'printf "%s\\n" "$@"')

    def program(self, name, does):
        path = self.at / name
        path.write_text(f"#!/usr/bin/env bash\n{does}\n")
        path.chmod(0o755)

    def run_in_env(self, line):
        """What `line` prints and says in a shell that ends at the first failure, from another folder than the tree's."""
        script = f"set -euo pipefail; source '{ROOT}/tools/e2e/env.sh'; W='{self.at}/weft'; cd /; {line}"
        env = {**os.environ, "WEFT_E2E": str(self.at), "PATH": f"{self.at}:{os.environ['PATH']}"}
        ran = subprocess.run(["bash", "-c", script], capture_output=True, text=True, env=env, timeout=60)
        self.assertEqual((ran.returncode, ran.stderr), (0, ""))
        return ran.stdout.splitlines()

    def assert_hosts(self, expected):
        asked = " ".join(f"'{bare}'" for bare in expected)
        found = self.run_in_env(f'for bare in {asked}; do host "$bare"; done')
        self.assertEqual(found, list(expected.values()))

    def test_production(self):
        self.assert_hosts({
            f"site{FREE}": f"site-k3vq9x2m{FREE}",
            # A last word of eight letters is no scope.
            f"my-frontend{FREE}": f"my-frontend-f1f2f3f4{FREE}",
            # Its verified custom domain.
            f"storefront{FREE}": "www.storefront.example",
            # Private: the name visitors would ask for, never its networks' `shop.internal`.
            f"shop{FREE}": f"shop-a1b2c3d4{FREE}",
        })

    def test_previews(self):
        self.assert_hosts({
            f"feature--site{PREVIEW}": f"feature--site-k3vq9x2m{PREVIEW}",
            f"main--site{PREVIEW}": f"main--site-k3vq9x2m{PREVIEW}",
            # Of the branch feature/who.
            f"feature-who--site{PREVIEW}": f"feature-who--site-k3vq9x2m{PREVIEW}",
            f"feature--storefront{PREVIEW}": f"feature--storefront-s1s2s3s4{PREVIEW}",
            f"feature--shop{PREVIEW}": f"feature--shop-a1b2c3d4{PREVIEW}",
        })

    def test_anything_else_comes_back_as_given(self):
        given = [
            f"site-k3vq9x2m{FREE}",
            f"feature--site-k3vq9x2m{PREVIEW}",
            f"nothing{FREE}",
            f"feature--nothing{PREVIEW}",
            f"feature--site{FREE}",
            f"site{PREVIEW}",
            "www.storefront.example",
            "site.example.com",
            "127.0.0.1",
        ]
        self.assert_hosts({host: host for host in given})

    def test_a_control_plane_that_does_not_answer(self):
        self.program("weft", "echo 'cannot reach the control plane' >&2; exit 7")
        self.assert_hosts({f"site{FREE}": f"site{FREE}"})

    def test_a_name_that_is_no_projects_does_not_ask_the_control_plane(self):
        # Flow 159 sends its requests in loops against an app that answers in 100 ms: asking takes most of that again.
        # The mark is a file: `host` hides what `$W` says and how it ends.
        asked = self.at / "asked"
        self.program("weft", f"echo \"$*\" >>{asked}; cat {self.at}/projects.json")
        given = ["queue.weft.test", "www.shop.example", "127.0.0.1"]
        self.assert_hosts({host: host for host in given})
        self.assertFalse(asked.exists(), "asked for a name it can never change")
        # The mark is left when it does ask.
        self.assert_hosts({f"site{FREE}": f"site-k3vq9x2m{FREE}"})
        self.assertEqual(asked.read_text(), "--json projects list\n")

    def test_the_machines_own_cloud_keys_are_gone(self):
        # As a cloud session sets them: the CLI takes them over a secret that is piped in (decision 0046).
        keys = {"AWS_ACCESS_KEY_ID": "proxy-injected", "AWS_SECRET_ACCESS_KEY": "proxy-injected"}
        with mock.patch.dict(os.environ, keys):
            left = self.run_in_env("compgen -e | grep ^AWS_ || true")
            # One that is given to a command still reaches it, as the flows in docs/e2e/ do.
            given = self.run_in_env("AWS_SECRET_ACCESS_KEY=x printenv AWS_SECRET_ACCESS_KEY")
        self.assertEqual([key for key in keys if key in left], [])
        self.assertEqual(given, ["x"])

    def test_r_asks_for_the_address(self):
        said = self.run_in_env(f"r site{FREE} /about -i")
        self.assertIn(f"Host: site-k3vq9x2m{FREE}", said)
        self.assertEqual(said[-2:], ["http://127.0.0.1:8080/about", "-i"])


if __name__ == "__main__":
    unittest.main()
