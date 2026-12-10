# 0175: Going back a release

Date: 2026-12-10. Status: accepted.

## Question

The PRD learns from Coolify's "invasive upgrades": "We gate on expand/contract migrations, tested upgrades from every
supported version, and one-command rollback." Its agent update model promises that "every agent can return to its
previous version". The upgrade test (decision 0116) installs the two releases before this one and upgrades through
them. On the way it starts each release before on the database the next one migrated, and checks that it answers and
writes. Nothing ever put the release before back for good: its control plane in charge again, every server's agent and
router following it back, and the apps serving through it. What is going back, and what holds it?

## Decision

- **Going back is installing the release before, as an upgrade installs the next.** The operator starts the release
  before's control plane on the same database.
  - Its migrations already ran there, and those since are expand-only (decision 0112), so it reads and writes the
    rows the newer one wrote.
  - Its migrator runs only the migrations numbered after the newest the database has. It refuses none it does not
    know.
- **Its servers follow it back on their own.** A control plane names its own release (decision 0069), so every
  server's agent takes the release before as it takes any release:
  - in stages;
  - checked against Weft's key;
  - keeping the newer one to go forward to again.
  
  Each router is handed its sockets by the newer one (decision 0115) where both releases hand over.
- **The apps keep serving what the newer release deployed**, and deploys go on from the release before.
- **It is not the kill switch.** `weft agents halt` sends a rollout's servers back to the release they ran before,
  with the control plane where it is (decision 0069). Going back moves the control plane too.

## Tested

- `tools/upgrade-test.sh` (the second scenario in `specs/features/upgrades.feature`), in the heavy suites, on every
  release (decision 0174). After the upgrade to this tree and a deploy on it, the release before's control plane takes
  over on its database. The test then checks each of these:
  - the agent takes that release back and calls in from it;
  - the router hands back to it;
  - both apps keep serving what this tree deployed;
  - a deploy made after the rollback serves its new answer;
  - every visitor, before the rollback and after it, was answered by the app they asked for.
