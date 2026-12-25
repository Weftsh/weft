# 1000: A server asks which of its builds are gone, and deletes those

Date: 2026-12-25. Status: accepted. Adds to 0258 (when a preview goes), 0185 (the disk floor) and 0036 (a build made
again where it is missing).

## Question

The build of a removed preview may be deleted once production does not keep it (0258). Its server deleted builds only when
its disk was nearly full (0185). Who decides that one goes, and how is none deleted that something uses?

## Decision

- **The server asks, and deletes only what is named.** Every ten minutes it sends the builds it holds and does not use to
  `POST /v1/agent/builds/gone`, a hundred at a time, and the control plane answers those that are gone. Without an answer
  nothing goes, and it asks again in a minute. Told instead by a list in the routing table, every server would read every
  removed deployment every few seconds, for ever.
- **What it uses it knows itself**: what the table it serves names, a build that stands in for one not built yet among them;
  what runs; what a job makes. The control plane does not know which one stands in.
- **It looks again as it deletes**, while no table is on its way, no app is started or stopped, no build is sent to the
  bucket, and no job begins to make one. Gone is for good (`GoneForGood`), so one that cannot go now goes later without
  another question.
- **Anything left of a build counts as held**, not only a whole one, so a deletion that an agent's stop cut short is
  finished by the next.
- **Another team's deployment is left out of the answer as one that does not exist is.** Whose it is comes from the
  server's key.
- **A command begins in a turn no build is deleted in** (`weft run`, or a cron's), and only on a whole build. It runs in a
  copy: made of a build half deleted, a migration that sees some of its files would succeed. So the build stays until the
  command has ended, under the disk floor too, or the command is refused.
- **An hour's wait, as under the disk floor, is not needed**: a build just made is not gone, whatever names it.

`specs/tla/PreviewRemovalServer.tla` finds a fault when the second, third, fourth or sixth is done otherwise, and
`bins/agent/src/gone_builds_tests.rs` and `one_off_tests.rs` hold the agent to it.

## What is accepted

- A folder deployed by a team with no bucket is nowhere else: its preview removed, it is deployed from the folder again.
- A control plane of an earlier release answers 404: its servers delete nothing but under the disk floor, and say nothing.
- What a failed deletion leaves is tried again ten minutes later, and logged each time.
- Old builds of branches that still exist, old production builds and those of deleted projects go only under the disk floor.
