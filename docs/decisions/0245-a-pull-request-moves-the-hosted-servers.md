# 0245: A pull request moves the hosted servers to a release

Date: 2026-12-23. Status: accepted. It adds to 0069, 0175 and 0213.

## Question

Servers move to the release their control plane names (`WEFT_RELEASE_VERSION`, decision 0069). The hosted one was told
it only in a file on its own machine, so publishing a release moved no server, nothing in the repository said which
release they run, and nobody could review a change of it. How does a release reach the hosted servers, and how is it
taken back?

## Decision

- **One line in `.github/deploy/control-plane.public.env` names it**: `WEFT_RELEASE_VERSION=<version>`. The control
  plane reads that file last (decision 0213), so the line holds over the machine's own.
- **A release reaches the servers by a pull request that changes that line.** Its merge deploys, the control plane
  starts again and names the release, and the servers take it in the stages of decision 0069, with the same kill switch.
- **It is taken back by reverting that pull request.** The control plane then names the release before, and the servers
  go back to it in the same stages. Only the agents and the routers go back. The control plane stays the one `main`
  built (decision 0175 is about taking that back too), and the root runtime service stays on the newer release, since it
  never goes back to an older one (decision 0132).
- **A bad release is halted first, then reverted.** `weft agents halt` tells every server that took it to go back at
  once, where a revert alone moves them stage by stage, the canary first and each stage an hour after the one before
  (decision 0069): hours, until the last server is back. The revert then keeps the repository true.
- **Without the line nothing changes**: the machine's own setting holds, as before. Reverting the pull request that
  first adds the line comes back to that.
- **What is not there is not named.** `cargo xtask check` refuses a version without its own section in `CHANGELOG.md`.
  The deploy asks GitHub for the release (`.github/deploy/release-published.sh`), in the job that holds no key, before
  anything is changed: one that is missing or a draft is refused, and so is no answer, after three tries.

## Consequences

- While the line is there, a deploy needs GitHub to say that the release is published. When it does not, what is live
  stays, and the deploy is run again.
- A deploy that fails its live check is put back with its settings, so the servers go back with it.
- A release that was halted is tried again by naming the one before and then it again (decision 0069): two pull requests.
- Self-hosting is as it was: `install/self-host.sh` writes the version into the machine's own settings.

## Tested

`xtask/src/deploy_scripts_settings_tests.rs`: which lines are refused, and a file without one is not.
`xtask/src/deploy_scripts_build_tests.rs`: a release that is published, missing, a draft, and no answer; no line, which
asks nothing; and that the deploy asks before the job that changes anything. What control planes that name releases in
any order do to the servers is `specs/tla/AgentRelease.tla`.
