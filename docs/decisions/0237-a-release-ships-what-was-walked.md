# 0237: A release ships what was walked

Date: 2026-12-22. Status: accepted.

## Question

The maintainer asks that new features are tried end to end on the running app before they are released.
`tools/walk.sh` goes through the whole app and records every answer (docs/e2e.md, "The walk"). Nothing knew whether it
had been run on what a release ships. What makes a release wait for it, without a minute of CI?

## Decision

- **The walk writes down what it walked.** A whole walk with no step failing, of a tree with no uncommitted change,
  writes `tools/walk/recorded/walked`: the commit, and git's ids of `bins/`, `crates/`, `install/`, `web/` and
  `Cargo.lock` in it. It is committed with the recordings.
- **A whole walk builds what it walks**: the four programs, the dashboard and weft.sh, before anything starts. Only the
  builders know what is current. Comparing times of files does not: cargo leaves a program's time as it was when a
  change does not reach it, so a walk of current programs was refused, and nothing says which code a folder of screens
  was made from, so a walk of old ones was accepted. A tree that moves on while it is walked is not written down.
- **The Release workflow's first job reads it** and refuses a commit where any of those ids differs, naming which, and
  how to walk it. It compares ids, not commits: a squash, a guide or a new recording changes the commit and nothing
  that ships. It reads no history and builds nothing, so it takes no time.
- **`unwalked` goes ahead anyway**, with a reason (spaces alone are none), which the release's notes then hold. The heavy suites a release waits
  on (decision 0174) have no such way round, and this gives them none.
- **A rehearsal is not asked**, as it is not for the heavy suites: it publishes nothing.

## What it does not hold

- The control plane, the dashboard and weft.sh go live from a push to `main` (`deploy.yml`), before any release. This
  holds the programs servers and people download. What guards the others is a walk before the merge.
- `Cargo.toml`, `rust-toolchain.toml` and `.cargo/` change what is built too. A change to one that ships nothing else
  new passes; `Cargo.lock` moves with most of them.
- A change to a test in one of those folders refuses the release as a change to its code does. One walk before a
  release answers both.

## Tested

- `tools/walk/walked.test.mjs`, which every walk runs first: a commit that ships what was walked passes whatever else it
  changed; one that does not is refused by name until a reason is given, and the reason is in its notes; a whole walk is
  of the programs and screens its commit builds, whatever was there before; a walk of uncommitted changes, or of a tree
  that moved on meanwhile, is not written down.
- `xtask/src/changelog_tests.rs`: the first job asks, and the notes are written with the reason.
