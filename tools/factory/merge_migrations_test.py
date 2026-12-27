"""When merge.py hands on a pull request because it and main each brought a migration that no CI ran together: over the
real git histories and the stand-in for `cargo` of merge_joined_test.py."""

import sys
import unittest

sys.dont_write_bytecode = True
from merge_history_test import ENV
from merge_joined_test import Joined
from merge_test import said

DIR = "crates/adapters/postgres/migrations"
OURS, MAINS = f"{DIR}/0317_processor_kinds.sql", f"{DIR}/0299_job_kinds.sql"
# The two of the review of #1222: each replaces the same constraint with what it knows of, and passes alone.
WIDENS = (
    "-- Jobs of one more kind.\nALTER TABLE jobs DROP CONSTRAINT jobs_kind_check;\n"
    "ALTER TABLE jobs ADD CONSTRAINT jobs_kind_check CHECK (kind IN ('build', '{}'));\n"
)


class Migrations(Joined):
    """A pull request that may merge and adds a migration, which QA tried."""

    def setUp(self):
        super().setUp()
        self.brings({OURS: WIDENS.format("process")})

    def write(self, files):
        for name in files:
            (self.there / name).parent.mkdir(parents=True, exist_ok=True)
        super().write(files)

    def brings(self, files):
        self.commit(files)
        self.hub.changes(*files, status="added")
        self.passes()

    def passes(self, ci="09:00:00"):
        """The branch as it is has both verdicts, and CI that began then."""
        self.hub.push(sha := self.git("rev-parse", "HEAD"))
        self.hub.comments = [said("TEST VERDICT: PASS", sha, "Migration tested: yes"), said("VERDICT: PASS", sha)]
        self.hub.ci = [{"id": 1, "created_at": f"2026-12-24T{ci}Z", "conclusion": "success"}]

    def main_gets(self, name, at="09:30:00"):
        """Another pull request with this file is merged then."""
        date = ENV["GIT_COMMITTER_DATE"] = f"2026-12-24T{at}Z"
        self.on_main({name: WIDENS.format("run")})
        self.moved(date)


class NotTogether(Migrations):
    def refused(self, runs):
        self.act("repair", runs)
        (told,) = self.reasons
        for part in (MAINS, OURS, "merge main in and push, so that CI runs on the two together"):
            self.assertIn(part, told)
        self.assertEqual(self.hub.changed(), [])

    def test_one_that_main_got_since_that_ci(self):
        self.main_gets(MAINS)
        self.refused(0)

    def test_one_that_ci_saw_or_not_when_nobody_can_tell(self):
        self.main_gets(MAINS, "08:00:00")
        self.main_gets("c.md")
        self.hub.ci = []
        self.refused(0)

    def test_one_that_main_gets_while_the_checks_run(self):
        self.during(lambda: self.main_gets(MAINS))
        self.refused(1)


class AsBefore(Migrations):
    def test_when_the_pull_request_alone_added_one(self):
        for name in ("c.md", f"x/{DIR}/0299_job_kinds.sql", f"{DIR}_old/0299_job_kinds.sql"):
            self.main_gets(name)
        self.act("merged", 1)

    def test_when_main_alone_added_one(self):
        self.git("reset", "-q", "--hard", "HEAD~1")
        self.brings({"a.md": "ours\n"})
        self.main_gets(MAINS)
        self.act("merged", 1)

    def test_when_ci_saw_the_one_of_main(self):
        self.main_gets(MAINS)
        self.passes(ci="10:00:00")
        self.main_gets("c.md", "10:30:00")
        self.act("merged", 1)

    def test_once_the_branch_has_merged_main(self):
        self.main_gets(MAINS)
        self.merge()
        # CI may begin within the minute that `ci_saw` takes off, or be one that nobody can name: then it compiles too.
        for ci, runs in (("10:00:00", 1), ("09:30:30", 1), (None, 2)):
            with self.subTest(ci=ci):
                self.hub.pull |= {"state": "open", "merged": False, "labels": [{"name": "review-pass"}]}
                for ran in self.bin.glob("ran-*"):
                    ran.unlink()
                self.passes(ci or "10:00:00")
                self.hub.ci = self.hub.ci if ci else []
                self.main_gets("c.md", "10:30:00")
                self.act("merged", runs)


if __name__ == "__main__":
    unittest.main()
