"""What claim.py answers for an issue that is to be `agent-ready` and names a file without its folder under "Where": over
the made-up GitHub of claim_test.py. No network."""

import re
import sys
import time
import unittest

sys.dont_write_bytecode = True
import claim
from claim_test import REPO, Asked, GitHub

ITEM = f"repos/{REPO}/issues/7"
TREE = f"repos/{REPO}/git/trees/main?recursive=1"

# "Where" of the four issues a builder started on for nothing on December 24 and 25, 2026, without the full paths that
# were written there afterwards.
OF_817 = """## Where

- `web/guardrails/src/buttons.ts` (`smallTicks`, which #774 brings, is the check to widen)
- `web/ui/src/button.tsx`, and the `<summary>` lines in `web/dashboard/src` (`deployments.tsx`, `whats-running.tsx`)

After #774. #800 and #795 change some of the same files.

## Where

This replaces the "Where" above.

- `web/guardrails/src/buttons.ts`, `web/guardrails/src/index.ts`
- `web/dashboard/tests/steps/common.ts` (it holds the step)
- `web/ui/src/button.tsx`
- `web/dashboard/src/`: `access.tsx`, `commit-on-row.tsx`, `deployments.tsx`, `whats-running.tsx`
- `web/dashboard/app/not-found.tsx`

## For everyone

"Show description" in `domains.tsx`.
"""
OF_1074 = """## Where

`crates/application/src/nothing_here.rs` (new), `nothing_here_tests.rs` (new), `lib.rs` there (module line and export), \
`placing.rs` (279 of 400 lines; `place_one`, `WhereTo`), `waiting.rs` (only if `Queue` needs a small question more).
"""
OF_1060 = """## Where

`crates/adapters/postgres/src/routing_places.rs` (new) with its tests, `lib.rs` there; \
`bins/control-plane/src/routing_reads.rs` (new: the trait), `bins/control-plane/src/lib.rs` (its module line), \
`stores.rs`; `http/routing_read.rs`; `http/routing_places_teams_tests.rs` (new: the one world), `http/mod.rs` (its module \
line); `http/database_trips_agents_tests.rs`, `database_trips_tests.rs`, `database_trips_routes_tests.rs` (`TABLES`: its \
numbers go down too); `docs/decisions/0265-a-pages-reads-are-joined-in-one-statement.md`.
"""
OF_1102 = """## Where

- `crates/ports/src/logs.rs`
- `crates/application/src/logs.rs`, and `logs_tests.rs` there (new): the file is at 390 of 400 lines
- `crates/adapters/postgres/src/logs.rs`, and `tests_logs.rs` there (new), with its module line in `tests.rs`
- `bins/control-plane/src/http/logs.rs`
- `bins/control-plane/src/http/build_log_tests.rs`
- `database_trips_agents_tests.rs`
"""
HTTP = "bins/control-plane/src/http"
AGENTS = f"{HTTP}/database_trips_agents_tests.rs"
# The files of main at that time that matter to them.
MAIN = [
    "CLAUDE.md",
    "web/guardrails/src/buttons.ts",
    "web/guardrails/src/index.ts",
    "web/ui/src/button.tsx",
    "web/ui/src/CLAUDE.md",
    "web/dashboard/app/not-found.tsx",
    "web/dashboard/tests/steps/common.ts",
    *(f"web/dashboard/src/{name}.tsx" for name in ("access", "commit-on-row", "deployments", "domains", "whats-running")),
    "web/site/src/pages/marketplace/[slug].astro",
    *(f"crates/application/src/{name}.rs" for name in ("lib", "logs", "placing", "waiting")),
    *(f"crates/adapters/postgres/src/{name}.rs" for name in ("lib", "logs", "tests")),
    "crates/ports/src/logs.rs",
    *(f"bins/control-plane/src/{name}.rs" for name in ("lib", "moving", "stores")),
    *(f"{HTTP}/{name}.rs" for name in ("build_log_tests", "logs", "mod", "routing_read")),
    *(f"{HTTP}/database_trips_{name}tests.rs" for name in ("", "agents_", "routes_")),
    "docs/decisions/0265-a-pages-reads-are-joined-in-one-statement.md",
]
# What is refused of each, asked again with the paths of the answer before in place of the names.
REFUSED = {
    OF_817: [
        {f"{name}.tsx": f"web/dashboard/src/{name}.tsx" for name in ("access", "commit-on-row", "deployments", "whats-running")}
    ],
    OF_1074: [{f"{name}.rs": f"crates/application/src/{name}.rs" for name in ("placing", "waiting")}],
    # The folder `http` is not named in full before the first answer.
    OF_1060: [
        {
            "http/database_trips_agents_tests.rs": AGENTS,
            "http/routing_read.rs": f"{HTTP}/routing_read.rs",
            "stores.rs": "bins/control-plane/src/stores.rs",
        },
        {f"database_trips_{name}tests.rs": f"{HTTP}/database_trips_{name}tests.rs" for name in ("", "routes_")},
    ],
    OF_1102: [{"database_trips_agents_tests.rs": AGENTS}],
}
PLACED = [
    None,
    "",
    "## Goal\n\n`placing.rs` beside `crates/application/src/waiting.rs` is slow.",
    "## Where\n\n`crates/application/src/`, `web/dashboard/src`, `.github`.",
    "## Where\n\n`crates/application/src/nothing_here.rs` (new), `crates/application/src/placing.rs`",
    "## Where\n\n`crates/application/src/placing.rs`, `lib.rs` there",
    "## Where\n\n`crates/application/src/placing.rs`: `placing.rs` is at 279 lines.",
    "## Where\n\n`crates/application/src`, `placing.rs`\n\n## Where\n\n`crates/application/src/waiting.rs`",
    # Its folder is not named, so nobody can say which file it is.
    "## Where\n\n`web/ui/src/button.tsx`, `placing.rs`",
    # At the root it is named in full.
    "## Where\n\n`CLAUDE.md`, `web/ui/src/button.tsx`",
    "## Where\n\n`crates/application/src/waiting.rs`\n\n## Read first\n\n`placing.rs`",
    "## Where\n\n`crates/application/src/waiting.rs`, see https://example.com/placing.rs",
]
PLACING = {"placing.rs": "crates/application/src/placing.rs"}
MOVING = {"moving.rs": "bins/control-plane/src/moving.rs"}
OTHERS = {
    "## Where\r\n\r\n- crates/application/src/waiting.rs\r\n- placing.rs.\r\n": PLACING,
    "### Where:\n\n`crates/application/src/`\n\n#### Shared\n\n[placing.rs](https://example.com/x), `placing.rs:12`": PLACING,
    "## Where\n\n`web/site/src/pages/marketplace/`: `[slug].astro`": {
        "[slug].astro": "web/site/src/pages/marketplace/[slug].astro"
    },
    # One of its two files is in full there. Of #1034 and #378: the short name is the other one.
    "## Where\n\n`crates/ports/src/logs.rs`, `crates/application/src/placing.rs` and `logs.rs`": {
        "logs.rs": "crates/application/src/logs.rs"
    },
    "## Where\n\n`crates/ports/src`, `crates/application/src`: `logs.rs`": {
        "logs.rs": "crates/application/src/logs.rs or crates/ports/src/logs.rs"
    },
    "## Where\n\n`bins/control-plane/src/`: `moving.rs`, `$(id).rs`, `\"; id #.rs`, `gone.rs`": MOVING,
}


class WithFiles(GitHub):
    truncated = False

    def answer(self, method, path, fields):
        if (method, path) != ("GET", TREE):
            return super().answer(method, path, fields)
        folders = {file.rpartition("/")[0] for file in MAIN} - {""}
        tree = [{"path": file, "type": "blob"} for file in MAIN] + [{"path": path, "type": "tree"} for path in folders]
        return 200, {"sha": "1", "tree": tree, "truncated": self.truncated}


class Placed(Asked):
    HUB = WithFiles

    def ready(self, body, label="needs-check"):
        self.hub.item(7, label, body=body)
        self.hub.asked.clear()
        return self.ask(label, 7, "--to", "agent-ready")

    def refused(self, body, label="needs-check"):
        """The names in the answer, each with what it is said to be, after a look that nothing was changed."""
        said = self.ready(body, label)
        names = re.fullmatch(
            r"unplaced 7 nothing was changed: under Where is a file without its folder: (.*)\. Write the full path in place "
            r"of each, and move a file that is only read or copied to Read first",
            said,
        )
        self.assertTrue(names, said)
        self.assertEqual((self.hub.labels(7), self.hub.asked), ([label], [f"GET {ITEM}", f"GET {TREE}"]))
        return dict(name.split(" is ") for name in names[1].split("; "))

    def test_each_of_the_four_is_refused_as_it_was_and_let_through_in_full(self):
        for body, answers in REFUSED.items():
            with self.subTest(body=body):
                for answer in answers:
                    self.assertEqual(self.refused(body), answer)
                    for name, path in answer.items():
                        body = body.replace(f"`{name}`", f"`{path}`")
                self.assertEqual(self.ready(body), "moved 7")
                self.assertEqual(self.hub.labels(7), ["agent-ready"])

    def test_what_names_no_file_of_main_without_its_folder_is_let_through(self):
        for body in PLACED:
            with self.subTest(body=body):
                self.assertEqual(self.ready(body), "moved 7")

    def test_a_name_is_found_however_it_is_written_and_nothing_else_is_said(self):
        for body, answer in OTHERS.items():
            with self.subTest(body=body):
                self.assertEqual(self.refused(body), answer)

    def test_it_holds_from_every_label_but_its_own(self):
        for label in ("needs-check", "needs-plan", "needs-design", "building"):
            with self.subTest(label=label):
                self.refused(OF_1074, label)
        self.assertEqual(self.ready(OF_1074, "agent-ready"), "moved 7")
        self.assertNotIn(f"GET {TREE}", self.hub.asked)

    def test_no_other_label_asks_and_what_is_gone_is_said_first(self):
        self.hub.item(7, "needs-check", body=OF_1074)
        self.assertEqual(self.ask("building", 7, "--to", "agent-ready"), "gone 7")
        self.assertEqual(self.ask("needs-check", 7, "--to", "needs-plan"), "moved 7")
        self.assertNotIn(f"GET {TREE}", self.hub.asked)

    def test_the_files_are_asked_for_once_and_only_where_a_file_is_named(self):
        for body in PLACED[:4]:
            with self.subTest(body=body):
                self.ready(body)
                self.assertNotIn(f"GET {TREE}", self.hub.asked)
        self.ready(PLACED[4])
        self.assertEqual(self.hub.asked.count(f"GET {TREE}"), 1)

    def test_no_whole_answer_is_an_error_and_not_a_yes(self):
        self.hub.truncated = True
        self.assertRegex(self.ready(PLACED[4]), "^error 7 GitHub did not give every file of main")
        self.hub.truncated, self.hub.fails = False, "GET .*/git/trees/"
        self.assertRegex(self.ready(PLACED[4]), "^error 7 GitHub did not answer")
        self.assertEqual((self.hub.labels(7), self.hub.changed()), (["needs-check"], []))

    def test_the_longest_text_github_takes_is_read_at_once(self):
        many = " ".join(f"{number:x}.rs" for number in range(12000))
        for part in (many, "a.rs ", "a", "[", "[a", "a/", ".", "https://", "# where\n", "# where", "#"):
            with self.subTest(part=part):
                began = time.monotonic()
                self.ready("## Where\n" + (part * (65536 // len(part) + 1))[:65536])
                self.assertLess(time.monotonic() - began, 5)


if __name__ == "__main__":
    unittest.main()
