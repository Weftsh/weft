# 0255: A label whose agent did not come is put on again, by a script on GitHub

Date: 2026-12-23. Status: accepted. It adds to 0215 and 0242.

## Question

A label starts the next agent, once. When that start is lost the pull request sits, and nothing on it says so. The
coordinator puts such a label on again, but once, and it is an agent itself: it runs every hour and at a merge, and its own
start can be lost too. Who makes up for a lost start, after how long, and what keeps that from doing work twice?

## Decision

`tools/factory/restart.py`, run every ten minutes by `.github/workflows/factory-restarts.yml`. A pull request that has
`needs-qa`, `needs-fix` or `review-pass` for an hour, with no claim since, gets the label taken off and put on again, and so
every hour until an agent claims it. `docs/working/factory.md` says what it leaves alone.

- **It looks at what is there, not at what happened.** It keeps nothing. How often it tried is counted from GitHub's list of
  who put the label on. The next run makes up for one that is late or skipped.
- **An hour.** On 23 December 2026 agents waited up to 35 minutes for their machine, and labels put on again after 15
  started a second tester, which did the first one's work over (#550).
- **A run that is stopped halfway** leaves the label off. The next one sees that the newest thing that happened to the
  label is that this script took it off, and puts it on. What somebody else took off stays off.
- **An agent started** when an account that may write here claimed since. A stranger's reaction holds nothing back, nor does
  a stranger's "Waits for". A script that asked `author_association` would be told wrong (decision 0242).
- **After three tries in a row** one issue with `needs-lundin` names the pull request: then it is no lost start but a routine
  that is off, or a label that starts nobody. The tries go on.

**Why a schedule**, and not `workflow_dispatch` first (`docs/working/gates.md`): #591 asks for one. No event reports what did
not happen. It costs nothing in a public repository, touches no customer, and is turned off without a commit.

## Two accounts, two locks

GitHub keeps one reaction of a kind for each account. The script acts as `github-actions[bot]` and the agents as the
factory's account, so `claim.py`'s lock, a "rocket", would have let both hold it at once. Now each looks for the other's after
putting on its own, and gives way. If both do, the next run tries again.

**A claim looks for a lock too**, and at when the label was put on. An agent that comes late, after the script saw no claim
and before the label is on again, was told `mine`, and the label then ended that claim: the next agent was told `mine` as
well. Now one of the two always sees the other. A claim that GitHub does not let finish is taken back: left there, it would
look like an agent at work. One that cannot be taken back is named in the error, and is the coordinator's to see.

**The coordinator's repeat goes through `claim.py`** (`--to` with the label it has), which refuses within ten minutes of the
label being put on or claimed: either came after the coordinator looked.

The model is `specs/tla/FactoryRestarts.tla`.

## What a workflow may now write

The job `again` may write issues and pull requests (`WRITES` in `xtask/src/workflows_supply.rs`), and nothing else: labels
and reactions on a pull request need both. It runs `main`'s copy of the script and checks out no pull request. Titles and
branches are not read, texts only searched for a number, and `gh` is started without a shell.

What it can do wrong is start an agent. It cannot give `review-pass` to a pull request that did not have it: it puts on only
a label that was on, or that it took off itself.

## Not chosen

- **The coordinator more often.** Every run of an agent costs tokens, and its start can be lost like any other.
- **A token of the factory's account**, so that there is one lock: a secret that may write, for what a second look does.
