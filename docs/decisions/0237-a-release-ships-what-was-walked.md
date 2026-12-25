# 0237: A release ships what was walked

Date: 2026-12-22. Status: accepted.

## Question

The maintainer asks that new features are tried end to end on the running app before they are released.
`tools/walk.sh` goes through the whole app and records every answer (docs/e2e.md, "The walk"). Nothing knew whether it
had been run on what a release ships. What makes a release wait for it, without a minute of CI?

## Decision

- **The walk writes down what it walked.** A whole walk with no step failing, of a tree with no uncommitted change,
  writes `tools/walk/recorded/walked`: the commit, and git's ids of what may ship of it. It is committed with the
  recordings. A walk of another checkout (`WALK_TREE`) is not written down: the recordings are of this one.
- **Whatever writes the record makes all it needs**, its folder included, and a write that fails fails the walk.
- **What was walked is one line**, the commit and all its ids, and a commit ships what was walked when all of its ids are
  those of one line. With a line for each id, git merged two recordings into one that no walk had made: the dashboard of
  one branch beside the programs of the other, with only the commit marked as a conflict, and a release would have
  passed. Git takes a line whole, so two recordings always conflict, and whichever side is kept, or both, each line is
  still a walk there was. A merge of two walked branches is walked again before a release.
- **Everything at the root may ship but what `never` in `tools/walk/walked.sh` names**: the documents, the specs, the
  tools and what checks the code. First it listed what ships, and forgot two files of `skills/weft` that are compiled
  into the programs, so a change to one passed as walked. A path forgotten now asks for a walk too many. `cargo xtask
  check` refuses a program that compiles in a file from under one of those names.
- **A whole walk builds what it walks**: the four programs, the dashboard and weft.sh, before anything starts. Only the
  builders know what is current. Comparing times of files does not: cargo leaves a program's time as it was when a
  change does not reach it, so a walk of current programs was refused, and nothing says which code a folder of screens
  was made from, so a walk of old ones was accepted. A tree that moves on while it is walked is not written down. Under
  sudo they are built as who called it, where the checkout is theirs, so that it stays theirs to build in.
  What is not theirs in `web`, `target` and the folder of recordings is made theirs first: a walk before this decision
  built weft.sh as root, and the first one after it could not build over that.
- **The Release workflow's first job reads it** and refuses a commit where any of those ids differs, naming which, and
  how to walk it. It compares ids, not commits: a squash, a guide or a new recording changes the commit and nothing that
  ships. It reads no history and builds nothing, so it takes no time.
- **`unwalked` goes ahead anyway**, with a reason (spaces alone are none), which the release's notes then hold. The
  heavy suites a release waits on (decision 0174) have no such way round, and this gives them none.
- **The suite's walk of the commit counts as well** (added 2026-12-24, #365): the first job goes on for a commit this
  record does not fit when the job `walk` of the heavy suites succeeded on exactly that commit (decision 0174,
  `tools/lib/release-walk.sh`). A reason in `unwalked` is then not needed, and the notes leave it out.
- **What is new comes with its step** (added 2026-12-25, #366). The walk is of what it has steps for, and nothing said which
  new things it has none for. A change with a `Changelog:` note (decision 0110) names the step that tries it, `Walk:
  <area>: <step>`, or says `Not walked: <why a machine cannot>`, and the gate refuses it otherwise. Whether the line fits
  the note is for the reviewer. It stands in a commit and not in a file: two pull requests never conflict over it, any
  later commit can add it or put it right, and git alone can answer at a release (`tools/walk.sh new <from> <to>`).
- **A rehearsal is not asked**, as it is not for the heavy suites: it publishes nothing.

## What it does not hold

- The control plane, the dashboard and weft.sh go live from a push to `main` (`deploy.yml`), before any release. This
  holds the programs servers and people download. What guards the others is a walk before the merge.
- `.github/` says how a release is built, and weft.sh shows the guides in `docs/`. A change to those alone passes.
- A change to a test beside the code refuses the release as a change to the code does. One walk before a release answers
  both.

## Tested

- `tools/walk/walked.test.mjs`, which every walk runs before it starts anything and xtask's tests run in CI: a commit
  that ships what was walked passes whatever else it changed; one that changes anything else, adds a path nobody thought
  of or takes one away is refused by name until a reason is given, and the reason is in its notes; two walked branches
  merged are refused, whichever recording is kept; a whole walk is of the programs and screens its commit builds,
  whatever was there before; a walk of uncommitted changes, or of a tree that moved on meanwhile, or of another
  checkout, is not written down; what is built is built as who called sudo, over what an earlier walk left to root, and a path without `cargo` or `pnpm` is
  answered with the command that has them. Its made-up tree starts without the folder of recordings, as a fresh clone
  does: with it, a walk that passed and was not written down went unseen.
- `xtask/src/changelog_walk_tests.rs` and `changelog_new_tests.rs`: the gate on what is new, and the list, on made-up
  histories.
- `xtask/src/security/shipped_and_walked.rs`: nothing that is said never to ship is compiled into a program.
- `xtask/src/workflows_first_job_tests.rs`: the first job's own steps, run on a clone one commit deep: refused unwalked,
  released with a reason that its notes hold, or by the suite's walk with notes that say nothing of it, and a rehearsal
  that is not asked.
