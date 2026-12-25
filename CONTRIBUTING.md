# Contributing to Weft

Thank you for helping. This page is the short version; [CLAUDE.md](CLAUDE.md) is the working guide,
for people and coding agents alike, and [docs/working](docs/working) the whole of it.

## Before your first pull request

1. **Sign the contributor licence agreement.** Read [CLA.md](CLA.md), then add a line with your GitHub login to
   [`.github/cla-signatures.txt`](.github/cla-signatures.txt) in your pull request. The CLA check on the pull
   request passes once that line is there. Members and collaborators of the repository need no line.
2. **For anything bigger than a fix, open an issue first**, so we can agree on what changes for the user before
   you write code.
3. **Install the tools** listed in [docs/working/commands.md](docs/working/commands.md) (Rust from `rust-toolchain.toml`,
   `cargo-nextest`, `cargo-deny`, `cargo-llvm-cov` with `rustup component add llvm-tools` for coverage; Node and pnpm
   for the web packages), then turn on the git hooks once:
   `git config core.hooksPath .githooks`.

## How a change is made

- **Say what changes for the user first.** A new behaviour starts as a scenario in `specs/features` (Given, When,
  Then, in the user's words). Anything else starts as a failing test. A bug fix starts with a test that fails for
  the bug's reason.
- **Model concurrency before building it.** When two processes can act on the same thing at once, the change
  starts in TLA+ under `specs/tla`.
- **Put the code where it belongs.** `architecture.json` says which layer each crate is in and what it may depend
  on; vendor libraries are used only inside an adapter, behind a port. Files stay under 400 lines.
- **Run the checks of what you changed** before you push: `cargo xtask check` and `cargo nextest run -p <crate>`.
  CI runs every gate your change reaches, and nothing merges unless each one is green. `cargo xtask affected` repeats
  them on your machine; `cargo xtask gates` runs everything.
- **Try it for real.** Run the programs the way a user would ([docs/e2e.md](docs/e2e.md) lists the core
  flows, each a file that says how to run it), write the run down in the flow's file, and say in the commit message what
  you ran and what it showed.
- **Keep the docs true** in the same commit: the README, the guide, CLAUDE.md, the decisions.

## The changelog

A change to what a user can do says so in the message of one of its commits, written for the people who use Weft, on
one line that starts at the line's beginning:

```
Changelog: <what a user can now do, or what no longer goes wrong>
```

One more commit is enough (`git commit --allow-empty -m 'Changelog: ...'`). To put a note right, a later commit has
`Changelog: replaces` on a line of its own, which drops the notes before it, and the right one after it. The gates
refuse a change to a scenario in `specs/features` or to an operation in the contract
(`crates/contracts/src/catalog*.rs`) without a note. Leave [CHANGELOG.md](CHANGELOG.md) alone: a release writes its
section there from these notes, and that section becomes the release's notes.

Beside such a note, a commit says what tries it, on a line of its own: the step of the walk that does, as
`tools/walk/areas/<area>.mjs` names it, or why no machine can. The gates refuse a note with neither:

```
Walk: <area>: <step>
Not walked: <why a machine cannot>
```

## Decisions

When a choice is not obvious (another technology than the PRD names, a trade-off, a question the PRD leaves open),
record it in a file of its own in [docs/decisions/](docs/decisions/): the question, what was decided, what was checked,
and what follows from it.

A new decision takes the number of the issue it is for, in four digits: `0456-weft-gives-up-its-ssh-key.md` for issue
456, with `# 0456` opening its first line. It takes the number of its pull request when there is no issue, when the
issue's number is under 0400, or when that number has a decision already. GitHub gives each number once, to issues and
pull requests together, so two open pull requests never take the same one. Never count on from the last file there:
0270 was the last numbered that way, and those up to it keep their numbers.

## Security

Please do not describe a security problem in a public issue. Open an issue that says only that you have one to
report, and a maintainer will reach you to hear it privately.
