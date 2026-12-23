# 0247: A new app goes to a server that is not at work

Date: 2026-12-23. Status: accepted. It changes 0024 and adds to 0094. The code does not do it yet (#322).

## Question

A new app goes to the server with the most free memory (0024), also while that server is in the middle of a long build and
another has nothing to do. And a server that asks for work is given every new app it is the best for, though it builds one at
a time. Which server should a new app go to while others build, and how many may one server take?

## Decision

- **At work** is a server that holds the live lease of a job: a build, a rebuild, a prebuild or a run. It asks for no other
  until that one has ended.
- **The order.** Of the team's servers that take the app and have room, a new app goes to the first of:
  1. those with no work
  2. those that only wait for a prebuild: a deploy of an app placed there waits, and its prebuild is queued or running (0094)
  3. those that hold a job

  Within each, the one with the most free memory. The server that asks holds no job, so the third step only says where an
  app would go when all are at work, as a dry run does. No app is placed on a server while it is at work.
- **One claim places one new app at most**, and hands out that app's build. The other new apps stay without a server, for
  whichever asks next.
- **A placed app stays where it is**, also when its server is at work. Another server may build for it (0094).
- **Moves, failover and promoting choose as they do today**: by label and memory, without asking who is at work.
- **Recording a placement** is the compare-and-set it was.

## Why

- **One at a time.** An agent does one job at a time. A second app placed in the same claim would only queue there, behind a
  build that may take long, while another server could have built it.
- **That app's build, and no other.** Were the claim to place an app and hand out another job, the app would sit behind that
  job on a server that has just gone to work.
- **A server that waits for a prebuild may still be given a new app** when none without work can take it. Its builds are made
  elsewhere, so two build servers can work for it at once. It comes second because it has a deploy to finish: a server with
  nothing to do starts sooner.
- **A placed app stays.** A move stops and starts what visitors use, only to have one build begin sooner.
- **Moves, failover and promoting** place an app that runs already. Where it runs for long matters there, not who can start
  a build this minute.

## What follows

- An app may land on a server with less free memory than another had. If that leaves the servers far apart, the autoscaler
  evens them out (0246).
- When every server that could take a new app is at work, it waits, placed nowhere, and goes to the first that is free.

## The model

`specs/tla/Placement.tla` has servers at work. `PlacementAtWorkMC` gives a team two servers, one of which may never end its
job, and three new apps: each has a build claimed in the end. Two broken versions fail: choosing without asking who is at
work (`must-fail-busy`), and placing every waiting app on the server that asks (`must-fail-all`). `specs/README.md` has the
claims. The model leaves open which of the servers not at work comes first, so the order above stays within it.
