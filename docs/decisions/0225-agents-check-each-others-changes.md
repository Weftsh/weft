# 0225: Agents check each other's changes, and a status says whether they have

Date: 2026-12-22. Status: accepted. Adds to decisions 0208 (the required check) and 0215 (the pipeline's rules).

## Question

The guide asks for a review by an agent that did not write the change, a design review of what a person sees, and a walk by
hand of what will land (`CLAUDE.md`, "From a feature to main", steps 9 to 11). The agents post from one GitHub account, so
GitHub sees one author and its own review rules cannot tell them apart; and a rule that lives only in a guide is skipped
the day somebody forgets it. What says, on the pull request itself, that a step is missing?

## Decision

- **A verdict has one form, and one place that gives it**: `REVIEW.md`, "How a pull request is reviewed". `VERDICT` for the
  change, `DESIGN VERDICT` for a screen, `TEST VERDICT` for the walk with a line on what was run, each naming the whole
  commit it is about and signed by somebody who did not build it.
- **`agent-gate` reads them** from the description, where the guide keeps them, and from comments and reviews. It posts a
  status by that name on the newest commit: what is missing, a `BLOCK`, or that all is there. `.github/agent-gate.sh` asks
  GitHub and `.github/agent-gate.jq` judges.
- **Only the word of an account that may push here counts**, and GitHub is asked which may: anyone can comment on a public
  repository. A stranger's description counts for nothing either.
- **What is unclear blocks.** A `BLOCK` with no signature or no commit stands, as does a first word that is not `PASS`; a
  verdict with a short commit id, or by a name in `Built by:`, does not pass. When GitHub stops answering half way, the
  run fails and the status says so in place of an earlier success.
- **A verdict outlives a merge of `main`** or a rebase, while the pull request's own change is the same, line for line and
  under the same headings of the files it touches. A change after the verdict is read again, as the guide says.
- **A whole revert of `main`'s last merge waits for nobody**: one commit on `main`'s newest that brings back exactly the
  files `main` had before it.
- **Little waits for the maintainer**: a change by somebody who may not push here, one whose verdict asks for a person, one
  to the gate itself, and one of more files than GitHub lists. The workflow's second job asks him in the `maintainer`
  environment. A run counts as approved only when GitHub lists a person's approval of it, since a job whose environment
  asks nobody runs at once.
- **It blocks nothing by itself.** A ruleset on `main` that requires `agent-gate`, posted by GitHub Actions, makes it do so,
  which is the maintainer's to set, as is a required reviewer for the `maintainer` environment.

## What it leaves out

The first draft had three named teams, one verdict of which had to come from another; levels of how much waits for the
maintainer; a pattern for files that always do, and one for migrations; and a number below which every pull request passed.
The guide has none of these: a reviewer is whoever did not write the change, `cargo xtask check` holds what a migration may
drop (decision 0112), and work already open lands through a pull request that the gate reads like any other. Each was a
setting outside the repository, where no review sees it change. What waits for the maintainer is a line of
`.github/agent-gate.jq` now, and a change to it waits for him.

## What was checked

`xtask`'s tests run the rules over a table of pull requests, and the script against a stand-in for GitHub: a stranger's
verdict and a bot's, the builder's own, a short id, an example in a code block, a `BLOCK` said while it reads, a change
that moved, an approval nobody gave, no answer from GitHub. The script was run against open pull requests of this
repository with its posts printed and not sent. The workflow itself first runs once it is on `main`: GitHub starts a
workflow for comments from there only.

## What follows

- It starts on a comment that holds a verdict and by hand. A comment by somebody nothing of was ever merged takes no runner,
  and no push starts it, so CI waits for nothing new. It runs `main`'s script and no code of a pull request's, reads
  no secret, and may write statuses, which `WRITES` in `xtask/src/workflows_supply.rs` names.
- It catches a step that was forgotten. It cannot tell an agent that signs with another's name, nor stop somebody who may
  push here and sets out to get round it: that is what not giving out that right is for.
- An edit of the description starts nothing: of GitHub's two events for it, one runs the pull request's own copy of the
  workflow and the other is refused here (`pull_request_target`, decision 0215). Whoever changes a verdict there starts
  the gate by hand.
