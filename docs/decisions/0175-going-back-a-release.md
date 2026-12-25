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
  - Its migrator runs only the migrations it has and the database does not (changed 25 December 2026, decision 0112;
    before, those numbered after the newest there). It refuses none it does not know.
- **Its servers follow it back on their own.** A control plane names its own release (decision 0069), so every
  server's agent takes the release before as it takes any release:
  - in stages;
  - checked against Weft's key;
  - keeping the newer one to go forward to again.
  
  Each router is handed its sockets by the newer one (decision 0115) where both releases hand over.
- **The apps keep serving what the newer release deployed**, and deploys go on from the release before.
- **Installing again puts a server on the release named, with nobody refused.** It is how a server that cannot update
  itself moves (`weft servers install`), and how a self-hoster moves their own server, forward or back (`self-host.sh`
  with `WEFT_VERSION`). The install script (`crates/application/src/install_router.rs`) does two things:
  - It stops the agent while it lays the release out, then starts it again at once. Otherwise an agent told to take
    the same release could be taking it into the same folder, and its prune removes every folder but `current`'s and
    `previous`'s, the install's half-made one too. A release the agent has taken already, whole and the same as the one
    the install fetched, stays as it is (added 22 December 2026): a self-hoster's control plane names the new release
    before the install has fetched its packages, so on a server where those take a while the agent and the router have
    moved by then. The install used to lay the folder out again under that router, wait 200 seconds for a move that had
    been made, then restart it, refusing the visitors of that moment.
  - It leaves a serving router to hand itself over (decision 0115) and waits 200 seconds at most for that: longer
    than the new router waits for the agent the install has just restarted (150). It restarts the router only when it
    is not running, when its unit as systemd loaded it lacks `NotifyAccess=all`, when its program is of this release and
    was replaced by another build of it (a router looks for a release of another name, so it never moves), or when the
    wait passes with no move.
    A restart would refuse every visitor until the new router listens.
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
- The install's router section runs in bash in `install_router_tests.rs`, with systemd stood in for and real processes
  for the routers: it leaves a router that moves alone, waits for one that moves late, and restarts one that is not
  running, whose unit does not let it hand over, or that has not moved within 200 seconds.
