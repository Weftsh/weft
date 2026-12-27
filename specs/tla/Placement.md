# `Placement.tla`

## What it models

Apps placed on servers as agents ask for work (`crates/application/src/placing.rs`), each server and app a team's
(decision 0041): agents asking about their team's builds, choosing from loads that may move between one agent's read and
another's, passing by a server that is at work on a build (decision 0247), recording the placement of one new app at a
time with a compare-and-set, claiming builds of the apps placed on them and ending those

## What was checked

**Yes**, every CI run that touches a spec: every state of `PlacementMC` (2,560 of them: four servers and two apps in two
teams, two builds each, loads that move twice), with every build claimed, and of `PlacementAtWorkMC` (25,968: one team,
three apps, and two servers of which one may be at work for ever), with a build of every app claimed. Five naive
versions must break: recording the placement with a plain write, weighing every team's servers (an app starves), also
asking about every team's builds (another team's server builds it), choosing without asking who is at work, and placing
every waiting app on the server that asks (either way an app waits for a server that never comes back)

## What `Placement` claims

- `OneServerPerApp`: every build of an app is claimed by the same server, so one app runs on one server.
- `BuiltWherePlaced`: and that server is the one the app is placed on.
- `PlacementStays`: a placement, once made, is never changed by agents racing; moving an app is the
  autoscaler's drain.
- `PlacedInTeam` and `BuiltInTeam`: an app is placed on, and built by, only its own team's servers, so no
  other team's server holds its code and variables.
- `EveryBuildClaimed`: every waiting build is claimed, where every job ends (`PlacementMC`).
- `EveryAppBuilt`: every app has had a build claimed, also when one of its team's two servers stays at work for ever
  (`PlacementAtWorkMC`, which claims all of the above but `EveryBuildClaimed`: there the second build of an app on that
  server waits for it). To be placed is not enough: an app can be placed on a server at work and never be built.

With the placement recorded by a plain write, two agents that both read an app as unplaced each record
themselves and each claim a build: `OneServerPerApp` breaks. `PlacementMC.must-fail.cfg` keeps that version.
Weighing every team's servers (`must-fail-teamless`), the loads can point at another team's server, which never
asks about this team's builds, while the app's own servers each leave it to that one: it is never built, and
`EveryBuildClaimed` breaks. Weighing them and asking about every team's builds too (`must-fail-unfiltered`, a
control plane before decision 0041) has another team's server place the app on itself: `PlacedInTeam` breaks.

Two versions of `PlacementAtWorkMC` break `EveryAppBuilt` (decision 0247). When nobody asks who is at work
(`must-fail-busy`, the code before decision 0247), the loads point a new app at the server that never comes back, and the
free one leaves it to that. When the server that asks is given every waiting app it may take (`must-fail-all`), it builds
one for ever and the others are placed behind it.

How far they go: every server has room (the loads stand for memory), and a server whose builds are made elsewhere
(`BuildServers`) counts as one not at work. The loads may point at any server, and when that one is at work any other may
take the app, so a finer order of the servers not at work stays within the model. Placing an app and claiming its build
are one step: the claim that places an app must hand out that app's build and no other. `placing_tests.rs` and
`offers_tests.rs` in `crates/application` hold the code to this, the second with every order in which two servers may ask.

A server that lacks a build of an app placed on it builds it again (decision 0036). Its rebuild job is queued
only for the server the app is placed on, only that server may claim it, and it places nothing. So the model
needs no change: a rebuild is one more build, by the same server, of an app already placed there. A server an
app is moving to builds it again too, before the switch places it there (decision 0071): that is `Moves`'s stage,
which holds room on the target from the booking, places nothing, and runs nothing until the switch.
