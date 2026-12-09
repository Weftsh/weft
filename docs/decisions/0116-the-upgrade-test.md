# 0116: The upgrade test

Date: 2026-12-07. Status: accepted.

## Question

The PRD's testing strategy asks for an upgrade test on every release candidate: "Install N-2 and N-1, upgrade to N",
covering the agent, the control plane and migrations, and its key Cucumber features promise that "Upgrading from N-1
to N keeps every app serving". Each piece has its own tests: the agent taking a signed release (decision 0069), the
router handing its sockets to the next one (decision 0115), the migration lint that keeps a migration from narrowing
what the release before may do (decision 0112). None runs one release's binaries against another's, or a database
migrated by a newer control plane under an older one, or counts the visitors an upgrade drops. How is that tested,
and where does it run?

## Decision

- **`tools/upgrade-test.sh <ref>...`** builds each ref given, oldest first, and then the working tree, as releases
  (versions 0.0.1, 0.0.2, ...: the version each binary says, `WEFT_VERSION`), with a release key made for the test
  and built into each agent as the Release workflow builds Weft's (`WEFT_RELEASE_PUBLIC_KEY`). Each is published the
  way the Release workflow publishes one (the archive of the agent and router, `SHA256SUMS`, its signature) and served
  over HTTP. Weft then starts at the first release, as a server runs it: a control plane on a throwaway Postgres, an
  agent and a router started from the server's releases folder, the agent started again two seconds after it stops,
  as systemd's `Restart=always` does. That release's CLI deploys a static site and an app (a Procfile's process), and
  visitors ask for both through the router from then on, four at a time, each on a new connection
  (`tools/upgrade-load.py`). Then, for each next release:
  - its control plane starts beside the one before, on the same database, and migrates it. The one before must
    still answer (`projects list`), still write (`projects create`), and start again on the migrated database, as a
    rollback would start it;
  - it takes over, naming its own release; the agent takes that release from it, checks its signature, and stops, to
    be started again from it, its apps handed over as they are (decision 0034);
  - the router moves to the release too, handing its sockets over, when the router running can (decision 0115). One
    that cannot, a release from before that decision, stays as it is, as it does on a server until it next starts.
  On the working tree's release, the app is deployed again from a new commit and must serve its new answer. Any
  visitor not answered with a 200 by the app they asked for fails the test, with when it happened and what they got.
- **The scenario lives in `specs/features/upgrades.feature`**, tagged `@upgrade`, which the features runner leaves
  out, as it leaves `@browser` to Playwright. The script says each of its steps, word for word, as it holds, and a
  test in `weft-features` fails when a step of an `@upgrade` scenario is one the script never says: the scenario
  promises only what the script checks.
- **It runs in the heavy suites** (decision 0114), as the `upgrade` job of `.github/workflows/heavy.yml`, from the
  two newest release tags, or the refs given when the workflow is started (`-f from="<ref> <ref>"`), and with no tag
  and no refs, from what `main` was a week and a day before the run. A ref from before 7cbe262 is refused: its agent
  cannot take a release itself, and only installing it again moves it. By hand, the same command, on its own ports and
  folders, beside the e2e stack.

## Consequences

- The agent runs as a server's agent does, from the releases folder, and takes each release itself; the control
  plane is upgraded the way its operator upgrades it, by starting the new binary. Nothing here installs over SSH or
  runs systemd: those are the install flows' (e2e flows 41 and 52), and the VM matrix's when it comes.
- Apps run in runc's containers where the script runs as root, as on a server, and as plain processes where it does
  not (GitHub's runners, which run it as their own user). The upgrade's claims hold either way: what moves is the
  agent and the router, and the apps they hand over.
- A release that cannot hand its router over keeps its router through the test, so an old router serving routes
  that a newer agent wrote is part of what is checked. Routers hand over from `2ebeafb` on, the commit that made it
  possible.
- Builds go to their own target folder (`target/upgrade`, or `CARGO_TARGET_DIR`), so the working tree's own build is
  never overwritten. Every release is built from one source folder, refilled for it with its files dated now: cargo
  names a workspace crate's artifacts by its place in the workspace, not by the folder the workspace is in, so a
  crate built from a second folder passed for the first one's (2ebeafb's `weft-contracts` was linked against
  07d2d2e's `weft-domain`, and failed to build). Each release's own crates are built again on every run; the
  dependencies from crates.io are built once for them all.
- Its first runs on GitHub's runner, on 9 December 2026, with no release tag yet: run 48289996055 upgraded from one
  release alone (main a week and a day before, ee1835d), green but short of N-2, so the workflow now refuses fewer
  than two; run 48293881021 went from 0.0.1 (7cbe262) and 0.0.2 (abbae46) to this tree in under seven minutes, and
  answered 94,267 visitors on each of the site and the app, none left unanswered.
