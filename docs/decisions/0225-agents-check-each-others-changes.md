# 0225: Agents check each other's changes, and a gate holds them to it

Date: 2026-12-21. Status: proposed. Adds to decisions 0208 (the required check) and 0215 (the pipeline's rules).

## Question

The guide asks for a review, a design review and a walk by hand before a merge (`CLAUDE.md`, "From a feature to main",
steps 7 to 11). Three teams of agents (Grok, Duet and Muse) write, review, test and merge changes from the maintainer's
one GitHub account. GitHub sees one author, so its own review rules cannot tell them apart, and a rule that lives only
in a guide is skipped the day an agent forgets it. What makes sure that somebody other than the writer has checked a
change, with nobody waiting for the maintainer?

## Decision

- **Verdicts are signed comments.** `VERDICT`, `DESIGN VERDICT` (for a change to a screen) and `TEST VERDICT` (with a
  photo, or a line that says `No screen:`), each `PASS` or `BLOCK`, each naming the commit, each signed with a team and a
  role: `— Grok, Reviewer`. They are the verdicts reviewers here already leave, and a signature.
- **A test is a run by hand, end to end.** The tester runs the whole flow on the real programs, as `docs/e2e.md` sets it
  up, and the verdict's `End to end:` line says what was run. It is the builder's own run (step 7) done again by somebody
  else, and it is done once more live after the deploy.
- **A design verdict comes from another team, with photos.** It asks what `REVIEW.md`, "Design review", asks.
- **`agent-gate` reads them.** `.github/agent-gate.sh` posts the `agent-gate` status, which the ruleset on `main` requires
  beside `gates` and `signed`. It passes when every verdict a change needs is there and none blocks. A builder's
  signature is no verdict, and at least one verdict comes from a team that did not build the change.
- **Only the shared account and named teammates count.** This repository is public, and anyone can comment on it.
- **A verdict outlives a merge of `main`.** It counts for a later commit while the pull request's own change is
  identical, line for line. No merge queue: it would run CI once more for every change.
- **A rollback waits for nobody.** A pull request whose files are exactly those of a recent commit on `main` passes.
- **Some changes still wait for the maintainer**: sign-in, permissions, keys, billing, a migration that drops or rewrites
  data, the gate itself, an outside contributor's pull request, and one whose reviewer asks for a person. He approves in
  the `lundin` environment, which takes a permission the agents' tokens do not have.
- **What was open when it started finishes as it started.** `GATE_FROM` names the first pull request it holds, and is
  cleared once the older ones are merged, since an old one reopened with new code would pass too.

## What follows

- `agent-gate.yml` runs no code from a pull request, checks out `main`'s script only, and may write statuses, which
  `WRITES` in `xtask/src/workflows_supply.rs` names. It adds nothing to a CI run.
- Merging deploys weft.sh (decision 0215), so whoever tested a change watches the deploy and tries it live.
- The gate catches a step that was skipped, not an agent that signs as another. A token that can edit workflow files,
  or approve a deployment, can also get around it, so the agents' tokens should have neither.
