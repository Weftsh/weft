# `AgentUpdate.tla`

## What it models

A staged agent update, whose claims are in `AgentUpdateClaims.tla` (decision 0069; `crates/domain/src/rollout.rs`): two
control planes keeping the rollout in one record, each working from what it last read and writing by compare-and-set;
servers told to take the release in the answer to a claim and acting on it later, reporting healthy or not, failing to
start, vanishing, calling in late or never asking for work; the hour each server runs the release before more take it,
and the quiet hour after which others stand in for one that never asks; a server that says within its hour that the
release broke its apps; an unhealthy report, or silence after taking it, holding the release back from that server's own
team, whose servers go back, and unhealthy servers of two teams or the kill switch halting it for everyone, until it has
finished, when only the kill switch does. A good release, a bad one, and one that fails on one team's servers or some of
each, or runs there and breaks the apps, are explored, and control planes out of every server's reach for a while

## What was checked

**Yes**, every CI run that touches a spec: every state of `AgentUpdateMC` (12,229 of them: three servers of two teams,
one first reached by each stage, the last free to vanish, and two control planes), of `AgentUpdateAwayMC` (13,468: the
same servers and one control plane that is out of their reach once), of `AgentUpdateTeamsMC` (32,198: four servers of
two teams, one that may never ask for work, one free to vanish, one that may call in late) and of `AgentUpdateAppsMC`
(8,582: the same four, on some or all of which the release breaks the apps), with halted and held-back servers rolling
back and the release reaching every other server it runs on. Advancing without waiting for health reports, advancing
before the servers a stage reaches have taken the release, or before they have run it for an hour, counting the quiet
hour from the last take, finishing as the last stage begins, writing a stale read over the record, answering "take it"
before the record says so, halting for everyone at one unhealthy server, waiting for one that never asks, passing over
what servers say of their apps, leaving one that says so late on the release, and holding the control planes' absence
against the servers must each break

## What `AgentUpdate` claims

- `BadNeverPassesCanary`: a bad release never passes its current rollout stage.
- `BrokenNeverPassesCanary`: nor does one that runs on every server and breaks the apps there, unless a server that took
  it stopped calling, or no control plane could be reached, before it could say so in its hour.
- `NoStageSkipped`: no stage is passed before as many servers run the release as it reaches, but for those of a team it
  is held back from. They are the very ones it reaches, unless one of those never asks for work or the control planes
  were out of reach: others may stand in then.
- `EachStageLastsItsHour`: no stage is passed while a server it waited for has not run the release for an hour.
- `NobodyBeyondInTheHour`: no server beyond the stage takes the release while one that runs it is in its hour.
- `NotFinishedInTheHour`, `LastStageLastsAnHour`: the rollout has not finished while a server that took the release before
  that is in its hour, nor within an hour of its last stage's beginning.
- `OneTeamDecidesForItself`: one team's servers alone, whatever they say of the release, however many they are and
  whenever they say it, never halt the rollout for another team's servers and never send one back.
- `FinishedStays`: once the rollout has finished, only the kill switch halts it, and a server that then takes the
  release and fails holds it back from nobody, its own team included.
- `AwayIsNobodysFault`: a release that runs on every server, none of which is gone, is never halted or held back but by
  the kill switch, though the control planes are out of reach for a while and servers go back meanwhile.
- `CanAlwaysGoBack`: every server running the release can return to the version it ran before.
- `HaltStopsEverything`: the kill switch halts every stage and stays pressed; once halted, the rollout stays
  halted, no stage advances and no server is told to take the release.
- `HaltedRollsBack`, `HeldBackRollsBack`: a halted rollout ends with every server still calling in back on its
  previous version, one whose answer to take it was on its way included, and one held back from a team with every one
  of that team's: where a control plane has one team, one unhealthy server sends every server back.
- `LateGoesBack`: a server that took the release once the rollout had finished, and said that it broke its apps, ends on
  its previous version too, though the release is held back from nobody. Checked in `AgentUpdateAppsMC` alone: no second
  control plane or absence changes what one server is told.
- `ReachesAllItRunsOn`: a release not halted reaches every server it runs on that asks for work, but for the teams it is
  held back from and the servers that said it broke their apps.

What it does not claim: that no server takes the release once it is halted. An answer to take it may be on its
way as the kill switch is pressed; that server takes it, and is told to go back at its next claim. Nor that a bad
release is caught when the agent's own checks pass it: "bad" is a release that fails them or does not start, and one that breaks apps is caught where the servers say so. Nor how
long anything takes: that a server's hour and the quiet one pass is a step here, and how long they are is the
code's (`SOAK_SECONDS`, `QUIET_SECONDS`). It takes for granted that a server that asks for work does so within an hour of
its stage's beginning while a control plane is there. Nor that two teams whose servers both lie are not
one person: they halt a rollout that has not finished, when they are a quarter of the teams that took it.

`AgentUpdateMC.must-fail.cfg` advances a stage once its servers have the release, without waiting for their
health reports: a bad release gets past the canary. `Rollout::advance` waits for every updated server to
report healthy. `AgentUpdateMC.must-fail-eager.cfg` is the first version of `advance`, which waited only for the
servers that had taken the release: once the canary was healthy, the early stage was passed before any early
server had tried it. `advance` now waits for every server the stage reaches. `AgentUpdateMC.must-fail-no-hour.cfg`
is `advance` before 23 December 2026: a stage moved on as its servers called in. `AgentUpdateMC.must-fail-quiet-from-take.cfg`
adds the hour alone: the quiet hour, counted from the last take, is over before it, so whoever asks takes the release beyond
the stage. `AgentUpdateMC.must-fail-lost.cfg` writes back what a control plane read, changed, over whatever
another wrote since: an advance read before the kill switch is written after it, and the rollout runs on. The
store changes a rollout by compare-and-set. `AgentUpdateMC.must-fail-answer.cfg` tells a server to take the
release whether or not the record took it: the kill switch pressed in between leaves a server on the release that
is never told to go back. A control plane answers "take it" only after its write of that succeeds.
`AgentUpdateAwayMC.must-fail.cfg` holds the control planes' absence against the servers: one that went back as nobody
answered it, or that had no one to call, halts a release that runs everywhere.
`AgentUpdateTeamsMC.must-fail.cfg` is the rule before 21 December 2026: one unhealthy server halted the rollout for
every team's, whenever it took the release, so any team's server could send every other's back from a release they had
long run. `AgentUpdateTeamsMC.must-fail-idle.cfg` waits for a server a stage reaches as long as it calls in: one that
never asks for work keeps the release from everyone. `AgentUpdateTeamsMC.must-fail-finishes-at-once.cfg` lets the quiet
hour in which others stood in for such a server count for the last stage it opens: the first server to take the release
there finishes the rollout, and no failure after it halts anything. `AgentUpdateAppsMC.must-fail-deaf.cfg` is the rule
before 24 December 2026: the hour is waited and nobody listened to, so a release that breaks every app goes on past the
canary. `AgentUpdateAppsMC.must-fail-leaves-late.cfg` sends back only the servers of a halted rollout or a team it is held
back from: one that says so after the rollout finished stays on the release.
